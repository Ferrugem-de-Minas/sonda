//! Backups by `pg_dump` and `mysqldump`, that go on in the background.

use super::*;
use crate::domain::native_backup::{
    dump_arguments, dump_program, environment, major, mysql_options, restore_arguments,
    restore_program, BackupFile, NativeBackupArg, NativeRestoreArg,
};
use crate::infrastructure::expand_home;
use crate::infrastructure::native_backup::{
    find, kind_of, start, NativeJob, NativeProgress, NativeTool, Run,
};

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeToolsArg {
    pub id: String,
    /// Look only in this folder.
    #[serde(default)]
    pub folder: Option<String>,
}

/// What this computer has to back up and restore a connection.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeTools {
    /// Name of the program that makes the backup; none if the database has none.
    pub program: Option<String>,
    pub dump: Option<NativeTool>,
    pub restore: Option<NativeTool>,
    /// Loads SQL scripts.
    pub script: Option<NativeTool>,
    /// The version of the server, when the program is older than it.
    pub server_newer: Option<u32>,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeStarted {
    pub job_id: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeJobArg {
    pub job_id: String,
}

impl Service {
    /// The connection as the programs reach it, through its tunnel.
    pub(super) async fn outside(&self, id: &str) -> Result<(Arc<Open>, ConnectionConfig)> {
        let open = self.pool(id).await?;
        let mut cfg = match open._tunnels.first() {
            Some(t) => tunnel::through(&open.config, t.local_port),
            None => open.config.clone(),
        };
        if cfg.jdbc.is_some() || dump_program(cfg.driver).is_none() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Só conexões diretas com PostgreSQL e MySQL usam os programas do próprio banco.",
                    "Only direct connections to PostgreSQL and MySQL use the database's own programs."
                )
            ));
        }
        if let Some(ssl) = cfg.ssl.as_mut() {
            for file in [&mut ssl.ca, &mut ssl.cert, &mut ssl.key] {
                if !file.trim().is_empty() {
                    *file = expand_home(file.trim()).display().to_string();
                }
            }
        }
        // `localhost` would be a socket for the MySQL programs.
        if cfg.driver == Dialect::Mysql && cfg.host.trim() == "localhost" {
            cfg.host = "127.0.0.1".into();
        }
        Ok((open, cfg))
    }

    pub(super) async fn native_tools(&self, a: &NativeToolsArg) -> Result<NativeTools> {
        let open = self.pool(&a.id).await?;
        let d = open.config.driver;
        let Some(program) = dump_program(d).filter(|_| open.config.jdbc.is_none()) else {
            return Ok(NativeTools {
                program: None,
                dump: None,
                restore: None,
                script: None,
                server_newer: None,
            });
        };
        let own = a.folder.as_deref();
        let one = |name: Option<&'static str>| async move {
            match name {
                Some(name) => find(name, own).await.into_iter().next(),
                None => None,
            }
        };
        let (dump, restore, script) = tokio::join!(
            one(Some(program)),
            one(restore_program(d, BackupFile::Archive)),
            one(restore_program(d, BackupFile::Script))
        );
        // pg_dump refuses servers newer than itself.
        let server = match d {
            Dialect::Postgres => major(&open.pool.server_info().await?.version),
            _ => None,
        };
        let server_newer = server.filter(|s| dump.as_ref().is_some_and(|t| t.major < *s));
        Ok(NativeTools {
            program: Some(program.into()),
            dump,
            restore,
            script,
            server_newer,
        })
    }

    async fn tool(&self, name: &str, own: Option<&str>) -> Result<NativeTool> {
        find(name, own).await.into_iter().next().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!(
                    "Não achei o {name} neste computador. Instale os programas do banco ou diga em que pasta eles estão.",
                    "Couldn't find {name} in this computer. Install the database's programs or tell in which folder they are."
                )
            )
        })
    }

    pub(super) async fn native_backup(&self, mut a: NativeBackupArg) -> Result<NativeStarted> {
        let (open, cfg) = self.outside(&a.id).await?;
        let path = expand_home(a.path.trim());
        if !path.is_absolute() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Escreva o caminho inteiro do arquivo.",
                    "Write the whole path of the file."
                )
            ));
        }
        if path.exists() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Já existe {}. Escolha outro nome.",
                    "{} already exists. Choose another name.",
                    path.display()
                )
            ));
        }
        a.path = path.display().to_string();
        let tool = self
            .tool(
                dump_program(cfg.driver).unwrap_or_default(),
                a.tools.as_deref(),
            )
            .await?;
        let run = Run {
            program: tool.path.into(),
            arguments: dump_arguments(&cfg, &a, tool.mariadb),
            environment: environment(&cfg),
            options: (cfg.driver == Dialect::Mysql).then(|| mysql_options(&cfg, tool.mariadb)),
            input: None,
            output: Some(path),
        };
        self.native_start(run, open)
    }

    pub(super) async fn native_restore(&self, mut a: NativeRestoreArg) -> Result<NativeStarted> {
        let (open, cfg) = self.outside(&a.id).await?;
        if cfg.read_only {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "A conexão é somente leitura: nada foi carregado.",
                    "The connection is read-only: nothing was loaded."
                )
            ));
        }
        let path = expand_home(a.path.trim());
        let kind = kind_of(&path)?;
        let Some(program) = restore_program(cfg.driver, kind) else {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Este arquivo é de um PostgreSQL.",
                    "This file is from a PostgreSQL."
                )
            ));
        };
        a.path = path.display().to_string();
        let tool = self.tool(program, a.tools.as_deref()).await?;
        let run = Run {
            program: tool.path.into(),
            arguments: restore_arguments(&cfg, &a, kind),
            environment: environment(&cfg),
            options: (cfg.driver == Dialect::Mysql).then(|| mysql_options(&cfg, tool.mariadb)),
            input: (cfg.driver == Dialect::Mysql).then_some(path),
            output: None,
        };
        self.native_start(run, open)
    }

    fn native_start(&self, run: Run, open: Arc<Open>) -> Result<NativeStarted> {
        let job = start(run, open)?;
        let job_id = uuid::Uuid::new_v4().to_string();
        let mut jobs = self.native_jobs.lock().unwrap();
        // The last ones stay, for whoever still has to see how they ended.
        if jobs.len() > 50 {
            jobs.retain(|_, j| j.running());
        }
        jobs.insert(job_id.clone(), Arc::new(job));
        Ok(NativeStarted { job_id })
    }

    pub(super) fn native_job(&self, id: &str) -> Result<Arc<NativeJob>> {
        self.native_jobs
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!("Este backup já terminou.", "This backup is over.")
                )
            })
    }

    pub(super) fn native_progress(&self, id: &str) -> Result<NativeProgress> {
        Ok(self.native_job(id)?.progress())
    }
}
