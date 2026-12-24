//! Backups in one step: it picks how to make them, restores each one into a
//! temporary database to prove that it works, and restores into a new
//! database, never over what exists.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use super::*;
use crate::application::load::{count_rows, load_script};
use crate::application::ports::Session;
use crate::domain::native_backup::{
    dump_arguments, environment, restore_arguments, BackupFile, NativeBackupArg, NativeRestoreArg,
};
use crate::domain::safe_backup::{
    best_version, contents, differences, explain, server_major, without_extensions, BackupKind,
    BackupRecord, BackupTest, Finding, FindingKind, Trouble,
};
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::quote_ident;
use crate::infrastructure::expand_home;
use crate::infrastructure::native_backup::{find, start, NativeState, NativeTool, Run};
use crate::infrastructure::persistence::backups_file::{Backups, Leftover};

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafePlanArg {
    pub id: String,
    /// Folder of the PostgreSQL programs, when they aren't in the usual places.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub tools: Option<String>,
}

/// What a backup of a connection will be like.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafePlan {
    /// The other kinds of database have only the manual ways.
    pub supported: bool,
    /// Where backups go when nobody says otherwise.
    pub folder: String,
    pub extension: String,
    /// The database that is open, or the ones to choose from in MySQL.
    pub databases: Vec<String>,
    /// Why a test on this same server isn't possible.
    pub cannot_test: Option<String>,
    /// Backups of this connection, the newest first.
    pub backups: Vec<BackupRecord>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeBackupArg {
    pub id: String,
    pub path: String,
    /// Which one, in MySQL.
    #[serde(default)]
    pub database: Option<String>,
    /// Restore it into a temporary database and compare.
    pub test: bool,
    /// Folder of the PostgreSQL programs, when they aren't in the usual places.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub tools: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeCheckArg {
    pub id: String,
    pub path: String,
    /// Folder of the PostgreSQL programs, when they aren't in the usual places.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub tools: Option<String>,
}

/// What restoring a file will find.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeCheck {
    pub kind: BackupKind,
    pub database: String,
    pub server: String,
    pub tables: Option<usize>,
    /// When it was made here.
    pub backup: Option<BackupRecord>,
    pub findings: Vec<Finding>,
    /// Give everything to the user that restores.
    pub without_owners: bool,
    pub missing_extensions: Vec<String>,
    /// A new name, or a new file in SQLite.
    pub suggested: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeRestoreArg {
    pub id: String,
    pub path: String,
    /// The new database, that can't exist; a new file in SQLite.
    pub database: String,
    #[serde(default)]
    pub without_owners: bool,
    #[serde(default)]
    pub skip_extensions: Vec<String>,
    /// Folder of the PostgreSQL programs, when they aren't in the usual places.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub tools: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeRestoredArg {
    pub id: String,
    /// The restored database, or file in SQLite.
    pub database: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeSwapArg {
    pub id: String,
    pub database: String,
    /// The name that the current database gets.
    pub old: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum SafeStepId {
    Save,
    Restore,
    Compare,
    Clean,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeStep {
    pub id: SafeStepId,
    pub state: NativeState,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeRestored {
    pub database: String,
    pub tables: usize,
    #[ts(type = "number")]
    pub rows: u64,
    /// Compared with what the backup had when it was made.
    pub compared: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SafeProgress {
    pub state: NativeState,
    /// The ones that started.
    pub steps: Vec<SafeStep>,
    #[ts(type = "number")]
    pub elapsed_ms: u64,
    pub problem: Option<Trouble>,
    pub backup: Option<BackupRecord>,
    pub restored: Option<SafeRestored>,
}

/// A backup or restore running in the background.
pub(super) struct SafeJob {
    now: std::sync::Mutex<SafeProgress>,
    started: Instant,
    stop: tokio::sync::watch::Sender<bool>,
}

const CANCELLED: &str = "\u{1}cancelled";

impl SafeJob {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            now: std::sync::Mutex::new(SafeProgress {
                state: NativeState::Running,
                steps: vec![],
                elapsed_ms: 0,
                problem: None,
                backup: None,
                restored: None,
            }),
            started: Instant::now(),
            stop: tokio::sync::watch::channel(false).0,
        })
    }

    fn step(&self, id: SafeStepId) {
        self.now.lock().unwrap().steps.push(SafeStep {
            id,
            state: NativeState::Running,
            detail: String::new(),
        });
    }

    fn detail(&self, text: String) {
        if let Some(s) = self.now.lock().unwrap().steps.last_mut() {
            s.detail = text;
        }
    }

    fn end_step(&self, state: NativeState) {
        if let Some(s) = self.now.lock().unwrap().steps.last_mut() {
            s.state = state;
        }
    }

    fn end(&self, result: Result<()>) {
        let mut n = self.now.lock().unwrap();
        n.elapsed_ms = self.started.elapsed().as_millis() as u64;
        n.state = match result {
            Ok(()) => NativeState::Done,
            Err(e) if e.to_string() == CANCELLED => NativeState::Cancelled,
            Err(e) => {
                n.problem = Some(explain(&e.to_string()));
                NativeState::Failed
            }
        };
        let state = n.state;
        if let Some(s) = n.steps.iter_mut().find(|s| s.state == NativeState::Running) {
            s.state = state;
        }
    }

    fn progress(&self) -> SafeProgress {
        let mut p = self.now.lock().unwrap().clone();
        if p.state == NativeState::Running {
            p.elapsed_ms = self.started.elapsed().as_millis() as u64;
        }
        p
    }

    /// Does `work` unless the user cancels first.
    async fn unless_cancelled<T>(
        &self,
        work: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut stop = self.stop.subscribe();
        tokio::select! {
            r = work => r,
            _ = stop.wait_for(|s| *s) => Err(anyhow!("{CANCELLED}")),
        }
    }

    /// Runs a program to its end; its last words are the error.
    async fn run(&self, run: Run) -> Result<()> {
        let job = start(run, ())?;
        let result = self
            .unless_cancelled(async {
                loop {
                    let p = job.progress();
                    match p.state {
                        NativeState::Running => {
                            self.detail(megabytes(p.bytes));
                            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                        }
                        NativeState::Done => return Ok(()),
                        _ => return Err(anyhow!("{}", said(&p.log))),
                    }
                }
            })
            .await;
        if result.is_err() {
            job.cancel();
            // What it wrote goes away with it.
            while job.running() {
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        }
        result
    }
}

fn megabytes(bytes: u64) -> String {
    match bytes {
        0 => String::new(),
        b if b < 1024 * 1024 => format!("{} KB", b.div_ceil(1024)),
        b => format!("{:.1} MB", b as f64 / 1024.0 / 1024.0),
    }
}

/// The lines of a program that tell what went wrong.
fn said(log: &[String]) -> String {
    let bad: Vec<&str> = log
        .iter()
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("error")
                || l.contains("fatal")
                || l.contains("aborting")
                || l.contains("detail:")
        })
        .map(String::as_str)
        .collect();
    match bad.is_empty() {
        true => log.last().cloned().unwrap_or_default(),
        false => bad[..bad.len().min(4)].join("\n"),
    }
}

/// Deletes a file unless it was finished.
struct Unfinished(Option<PathBuf>);
impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Everything a job needs, apart from the service.
struct Work {
    open: Arc<Open>,
    /// As the programs reach the server.
    cfg: ConnectionConfig,
    backups: Backups,
    job: Arc<SafeJob>,
    /// Versions of the PostgreSQL programs that are here.
    dump: Vec<NativeTool>,
    restore: Vec<NativeTool>,
    server: u32,
}

fn tool(list: &[NativeTool], server: u32, least: u32) -> Option<&NativeTool> {
    let have: Vec<u32> = list.iter().map(|t| t.major).collect();
    let v = best_version(&have, server, least)?;
    list.iter().find(|t| t.major == v)
}

fn sniff(path: &Path) -> Result<(BackupKind, bool)> {
    use std::io::Read;
    let mut head = vec![];
    std::fs::File::open(path)
        .and_then(|f| f.take(262).read_to_end(&mut head))
        .map_err(|e| {
            anyhow!(
                "{}",
                crate::trf!(
                    "Não consegui abrir {}: {e}",
                    "Couldn't open {}: {e}",
                    path.display()
                )
            )
        })?;
    let packed = head.starts_with(&[0x1f, 0x8b]);
    let kind = if head.starts_with(b"PGDMP") || head.get(257..262) == Some(b"ustar") {
        BackupKind::Archive
    } else if head.starts_with(b"SQLite format 3\0") {
        BackupKind::Sqlite
    } else {
        BackupKind::Script
    };
    Ok((kind, packed))
}

fn reader(path: &Path, packed: bool) -> Result<Box<dyn std::io::Read + Send>> {
    let file = std::io::BufReader::new(std::fs::File::open(path)?);
    Ok(match packed {
        true => Box::new(flate2::read::MultiGzDecoder::new(file)),
        false => Box::new(file),
    })
}

/// What the server says no to, before trying.
async fn cannot_create(conn: &mut Session) -> Option<String> {
    let sql = match conn.dialect() {
        Dialect::Postgres => {
            "SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = current_user AND (rolcreatedb OR rolsuper)"
        }
        // MySQL only tells by trying.
        _ => return None,
    };
    let yes = conn.fetch(sql, 1).await.is_ok_and(|r| !r.is_empty());
    (!yes).then(|| explain("permission denied to create database").title)
}

impl Work {
    fn d(&self) -> Dialect {
        self.cfg.driver
    }

    fn at(&self, database: &str) -> ConnectionConfig {
        let mut cfg = self.cfg.clone();
        match self.d() {
            Dialect::Sqlite => cfg.file = Some(database.into()),
            _ => cfg.database = database.into(),
        }
        cfg.read_only = false;
        // Would run in a database that is still empty.
        cfg.init_sql = String::new();
        cfg
    }

    async fn admin(&self, sql: &str) -> Result<()> {
        let mut c: Session = app::ports::Database::acquire(&self.open.pool).await?;
        let r = c.run_simple(sql).await;
        r.map_err(|e| anyhow!("{}", c.plain_error(&e)))
    }

    /// An empty database with the same alphabet as `like`.
    async fn create(&self, name: &str, like: &str) -> Result<()> {
        let d = self.d();
        let mut c: Session = app::ports::Database::acquire(&self.open.pool).await?;
        let lit = |s: &str| string_literal(s, d);
        let cell = |r: &[Value], i: usize| app::rows::text(r.get(i));
        let sql = if d == Dialect::Postgres {
            let r = c
                .fetch("SELECT pg_catalog.pg_encoding_to_char(encoding)::text, datcollate::text, datctype::text FROM pg_catalog.pg_database WHERE datname = current_database()", 1)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            let r = r.first().cloned().unwrap_or_default();
            format!(
                "CREATE DATABASE {} TEMPLATE template0 ENCODING {} LC_COLLATE {} LC_CTYPE {}",
                quote_ident(name, d),
                lit(&cell(&r, 0)),
                lit(&cell(&r, 1)),
                lit(&cell(&r, 2))
            )
        } else {
            let r = c
                .fetch(
                    &format!("SELECT DEFAULT_CHARACTER_SET_NAME, DEFAULT_COLLATION_NAME FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = {}", lit(like)),
                    1,
                )
                .await
                .unwrap_or_default();
            let as_before = match r.first() {
                Some(r) => format!(" CHARACTER SET {} COLLATE {}", cell(r, 0), cell(r, 1)),
                None => " CHARACTER SET utf8mb4".into(),
            };
            format!("CREATE DATABASE {}{as_before}", quote_ident(name, d))
        };
        let r = c.run_simple(&sql).await;
        r.map_err(|e| anyhow!("{}", c.plain_error(&e)))
    }

    /// Only ever called for databases that this file created.
    async fn drop_created(&self, name: &str) -> Result<()> {
        let force = if self.d() == Dialect::Postgres && self.server >= 13 {
            " WITH (FORCE)"
        } else {
            ""
        };
        self.admin(&format!(
            "DROP DATABASE IF EXISTS {}{force}",
            quote_ident(name, self.d())
        ))
        .await
    }

    // ------------------------------------------------------------ saving

    async fn save(
        &self,
        path: &Path,
        database: &str,
    ) -> Result<(BTreeMap<String, u64>, Vec<String>)> {
        match self.d() {
            Dialect::Sqlite => self.save_sqlite(path).await,
            Dialect::Postgres => match tool(&self.dump, self.server, self.server) {
                Some(t) => self.save_archive(path, t).await,
                None => self.save_script(path, database).await,
            },
            _ => self.save_script(path, database).await,
        }
    }

    async fn save_sqlite(&self, path: &Path) -> Result<(BTreeMap<String, u64>, Vec<String>)> {
        let mut unfinished = Unfinished(Some(path.into()));
        let mut c: Session = app::ports::Database::acquire(&self.open.pool).await?;
        let target = string_literal(&path.display().to_string(), Dialect::Sqlite);
        let r = c.run_simple(&format!("VACUUM INTO {target}")).await;
        r.map_err(|e| anyhow!("{}", c.plain_error(&e)))?;
        unfinished.0 = None;
        let rows = count_rows(&mut c, "").await?;
        Ok((rows, vec![]))
    }

    /// `pg_dump` and the count of the rows see the same moment.
    async fn save_archive(
        &self,
        path: &Path,
        t: &NativeTool,
    ) -> Result<(BTreeMap<String, u64>, Vec<String>)> {
        let mut c: Session = app::ports::Database::acquire(&self.open.pool).await?;
        c.close_on_drop();
        let mut moment = None;
        for sql in [
            "SET idle_in_transaction_session_timeout = 0",
            "SET statement_timeout = 0",
            "SET row_security = off",
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
        ] {
            c.run_simple(sql).await?;
        }
        if let Ok(r) = c
            .fetch("SELECT pg_catalog.pg_export_snapshot()::text", 1)
            .await
        {
            moment = r.first().map(|r| app::rows::text(r.first()));
        }
        let arg: NativeBackupArg = serde_json::from_value(serde_json::json!({
            "id": "", "path": path.display().to_string(), "format": "custom"
        }))?;
        let mut arguments = dump_arguments(&self.cfg, &arg, false);
        if let Some(m) = &moment {
            arguments.insert(0, format!("--snapshot={m}"));
        }
        let run = Run {
            program: t.path.clone().into(),
            arguments,
            environment: environment(&self.cfg),
            options: None,
            input: None,
            output: Some(path.into()),
        };
        let (rows, saved) = tokio::join!(count_rows(&mut c, ""), self.job.run(run));
        saved?;
        let _ = c.run_simple("ROLLBACK").await;
        // Without the same moment the numbers prove nothing.
        Ok(match (moment, rows) {
            (Some(_), Ok(rows)) => (rows, vec![]),
            (_, Err(e)) => (
                BTreeMap::new(),
                vec![crate::trf!(
                    "Não consegui contar as linhas: {e}",
                    "Couldn't count the rows: {e}"
                )],
            ),
            _ => (BTreeMap::new(), vec![]),
        })
    }

    /// Sonda's own copy, that needs no program.
    async fn save_script(
        &self,
        path: &Path,
        database: &str,
    ) -> Result<(BTreeMap<String, u64>, Vec<String>)> {
        let d = self.d();
        let pool: &dyn app::ports::Database = &self.open.pool;
        let mut unfinished = Unfinished(Some(path.into()));
        let mut c = pool.acquire().await?;
        c.close_on_drop();
        c.run_simple(match d {
            Dialect::Postgres => "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            _ => "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ",
        })
        .await?;
        let schemas = match d {
            Dialect::Postgres => pool
                .schemas()
                .await?
                .into_iter()
                .filter(|s| !s.system)
                .map(|s| s.name)
                .collect(),
            _ => {
                c.run_simple("START TRANSACTION WITH CONSISTENT SNAPSHOT")
                    .await?;
                vec![database.to_string()]
            }
        };
        let file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(path)?;
        let written = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut w = flate2::write::GzEncoder::new(
            Counting(std::io::BufWriter::new(file), written.clone()),
            flate2::Compression::fast(),
        );
        let mut rows = BTreeMap::new();
        let mut notes = vec![];
        let job = self.job.clone();
        let ticker = async {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                job.detail(megabytes(
                    written.load(std::sync::atomic::Ordering::Relaxed),
                ));
            }
        };
        let copy = async {
            for schema in &schemas {
                let o: app::backup::DumpOptions =
                    serde_json::from_value(serde_json::json!({ "schema": schema }))?;
                let sum = app::backup::dump_on(pool, &mut c, &o, &mut w).await?;
                notes.extend(sum.notes);
                rows.extend(sum.counts.into_iter().map(|(t, n)| match d {
                    Dialect::Postgres => (format!("{schema}.{t}"), n),
                    _ => (t, n),
                }));
            }
            Ok(())
        };
        self.job
            .unless_cancelled(async {
                tokio::select! { r = copy => r, _ = ticker => unreachable!() }
            })
            .await
            .map_err(super::rpc::plain_error)?;
        let mut inner = w.finish()?;
        std::io::Write::flush(&mut inner)?;
        unfinished.0 = None;
        if d == Dialect::Postgres {
            // Partitions are counted one by one, in the same moment.
            rows = count_rows(&mut c, "").await?;
        }
        Ok((rows, notes))
    }

    // ------------------------------------------------------------ loading

    /// Loads the file into the new `database` and counts what came.
    async fn load(
        &self,
        path: &Path,
        database: &str,
        without_owners: bool,
        skip: &[String],
    ) -> Result<BTreeMap<String, u64>> {
        let (kind, packed) = sniff(path)?;
        let cfg = self.at(database);
        if kind == BackupKind::Archive {
            let (t, list) = self.list(path).await?;
            let arg: NativeRestoreArg = serde_json::from_value(serde_json::json!({
                "id": "", "path": path.display().to_string(), "noOwner": without_owners, "jobs": 2
            }))?;
            let mut arguments = restore_arguments(&cfg, &arg, BackupFile::Archive);
            let mut chosen = Unfinished(None);
            if !skip.is_empty() {
                let file = std::env::temp_dir().join(format!("sonda-{}.lst", uuid::Uuid::new_v4()));
                write_private(&file, &without_extensions(&list, skip))?;
                arguments.insert(0, format!("--use-list={}", file.display()));
                chosen.0 = Some(file);
            }
            let run = Run {
                program: t.path.clone().into(),
                arguments,
                environment: environment(&cfg),
                options: None,
                input: None,
                output: None,
            };
            self.job.run(run).await?;
            drop(chosen);
        }
        let pool = db::connect(&cfg).await?;
        let result = self
            .job
            .unless_cancelled(async {
                let mut c: Session = app::ports::Database::acquire(&pool).await?;
                if kind == BackupKind::Script {
                    c.close_on_drop();
                    let pg = self.d() == Dialect::Postgres;
                    for sql in match pg {
                        true => &["BEGIN"][..],
                        false => &["SET autocommit = 0", "SET unique_checks = 0"][..],
                    } {
                        c.run_simple(sql).await?;
                    }
                    let total = std::sync::atomic::AtomicU64::new(0);
                    load_script(&mut c, reader(path, packed)?, |n| {
                        let sum = total.fetch_add(n, std::sync::atomic::Ordering::Relaxed) + n;
                        self.job.detail(megabytes(sum));
                    })
                    .await?;
                    c.run_simple("COMMIT").await?;
                }
                count_rows(&mut c, database).await
            })
            .await;
        // A connection in use would hold the database.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), pool.close()).await;
        result
    }

    /// The program for this file, and what the file has.
    async fn list(&self, path: &Path) -> Result<(&NativeTool, String)> {
        let mut last = anyhow!(
            "{}",
            crate::trf!(
                "Este backup precisa do pg_restore, que não está neste computador.",
                "This backup needs pg_restore, which isn't on this computer."
            )
        );
        // The closest to the server first; a newer one if it can't read the file.
        let mut least = 0;
        while let Some(t) = tool(&self.restore, self.server, least) {
            match crate::infrastructure::native_backup::list_archive(Path::new(&t.path), path).await
            {
                Ok(list) => return Ok((t, list)),
                Err(e) => last = e,
            }
            least = t.major + 1;
        }
        Err(last)
    }

    // ------------------------------------------------------------ the jobs

    async fn backup(&self, a: &SafeBackupArg, path: PathBuf) -> Result<()> {
        // What a test left when Sonda was closed in the middle.
        for database in self.backups.leftovers(&a.id) {
            if self.drop_created(&database).await.is_ok() {
                let _ = self.backups.forget(&Leftover {
                    conn_id: a.id.clone(),
                    database,
                });
            }
        }
        let c = &self.open.config;
        let database = a
            .database
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| match self.d() {
                Dialect::Sqlite => c.file.clone().unwrap_or_default(),
                _ => c.database.clone(),
            });
        if database.is_empty() && self.d() == Dialect::Mysql {
            return Err(anyhow!(
                "{}",
                crate::trf!("Escolha o banco.", "Choose the database.")
            ));
        }
        self.job.step(SafeStepId::Save);
        let (rows, notes) = self.save(&path, &database).await?;
        self.job.end_step(NativeState::Done);
        let bytes = std::fs::metadata(&path)?.len();
        self.job.detail(megabytes(bytes));
        let mut record = BackupRecord {
            id: uuid::Uuid::new_v4().to_string(),
            conn_id: a.id.clone(),
            conn_name: c.name.clone(),
            driver: self.d(),
            database: database.clone(),
            server: self.open.pool.server_info().await?.version,
            path: path.display().to_string(),
            kind: sniff(&path)?.0,
            bytes,
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            rows,
            test: None,
            notes,
        };
        self.keep(&record)?;
        if a.test {
            let place = match self.d() {
                Dialect::Sqlite => record.path.clone(),
                _ => format!(
                    "sonda_teste_{}",
                    &uuid::Uuid::new_v4().simple().to_string()[..10]
                ),
            };
            let outcome = self.test(&path, &place, &database, &mut record).await;
            let cancelled = matches!(&outcome, Err(e) if e.to_string() == CANCELLED);
            if !cancelled {
                record.test = Some(BackupTest {
                    ok: outcome.is_ok(),
                    place,
                    problem: outcome.err().map(|e| match e.downcast::<Different>() {
                        Ok(d) => d.0,
                        Err(e) => explain(&e.to_string()),
                    }),
                });
                self.keep(&record)?;
            }
        }
        Ok(())
    }

    fn keep(&self, r: &BackupRecord) -> Result<()> {
        self.backups.save(r.clone())?;
        self.job.now.lock().unwrap().backup = Some(r.clone());
        Ok(())
    }

    /// Restores into a database made for this, compares and drops it.
    async fn test(
        &self,
        path: &Path,
        place: &str,
        like: &str,
        record: &mut BackupRecord,
    ) -> Result<()> {
        self.job.step(SafeStepId::Restore);
        if self.d() == Dialect::Sqlite {
            let after = self.open_sqlite(path).await;
            return self.compare(after, record);
        }
        let mine = Leftover {
            conn_id: record.conn_id.clone(),
            database: place.into(),
        };
        // Written down first: closing Sonda now would leave it behind.
        self.backups.remember(mine.clone())?;
        let result = match self.create(place, like).await {
            Ok(()) => {
                let after = self.load(path, place, true, &[]).await;
                let result = self.compare(after, record);
                self.job.step(SafeStepId::Clean);
                result
            }
            Err(e) => {
                self.job.end_step(NativeState::Failed);
                self.backups.forget(&mine)?;
                return Err(e);
            }
        };
        match self.drop_created(place).await {
            Ok(()) => {
                self.backups.forget(&mine)?;
                self.job.end_step(NativeState::Done);
            }
            Err(e) => {
                self.job.end_step(NativeState::Failed);
                record.notes.push(crate::trf!(
                    "O banco temporário {place} ficou no servidor e será apagado no próximo backup: {e}",
                    "The temporary database {place} stayed on the server and will be dropped on the next backup: {e}"
                ));
            }
        }
        result
    }

    fn compare(
        &self,
        after: Result<BTreeMap<String, u64>>,
        record: &mut BackupRecord,
    ) -> Result<()> {
        let after = match after {
            Ok(a) => a,
            Err(e) => {
                self.job.end_step(NativeState::Failed);
                return Err(e);
            }
        };
        self.job.end_step(NativeState::Done);
        self.job.step(SafeStepId::Compare);
        if let Some(d) = differences(&record.rows, &after) {
            self.job.end_step(NativeState::Failed);
            return Err(anyhow::Error::new(Different(d)));
        }
        self.job.end_step(NativeState::Done);
        if record.rows.is_empty() {
            record.rows = after;
        }
        Ok(())
    }

    /// Reads the whole file, looking for damage.
    async fn open_sqlite(&self, path: &Path) -> Result<BTreeMap<String, u64>> {
        let mut cfg = self.at(&path.display().to_string());
        cfg.read_only = true;
        let pool = db::connect(&cfg).await?;
        let result = self
            .job
            .unless_cancelled(async {
                let mut c: Session = app::ports::Database::acquire(&pool).await?;
                let r = c
                    .fetch("PRAGMA integrity_check", 10)
                    .await
                    .map_err(|e| anyhow!("{}", e.message))?;
                let said: Vec<String> = r.iter().map(|r| app::rows::text(r.first())).collect();
                if said != ["ok"] {
                    return Err(anyhow!("{}", said.join("\n")));
                }
                count_rows(&mut c, "").await
            })
            .await;
        pool.close().await;
        result
    }

    async fn restore(&self, a: &SafeRestoreArg, path: PathBuf) -> Result<()> {
        self.job.step(SafeStepId::Restore);
        let known = self
            .backups
            .list()
            .into_iter()
            .find(|b| Path::new(&b.path) == path);
        let after = if self.d() == Dialect::Sqlite {
            let target = expand_home(a.database.trim());
            let mut from = std::fs::File::open(&path)?;
            // Never over a file that exists.
            let mut to = std::fs::File::options()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| {
                    anyhow!(
                        "{}",
                        crate::trf!(
                            "Não consegui criar {}: {e}",
                            "Couldn't create {}: {e}",
                            target.display()
                        )
                    )
                })?;
            let mut unfinished = Unfinished(Some(target.clone()));
            tokio::task::spawn_blocking(move || std::io::copy(&mut from, &mut to)).await??;
            let rows = self.open_sqlite(&target).await?;
            unfinished.0 = None;
            rows
        } else {
            // Fails if it exists: nothing is ever loaded over a database.
            self.create(&a.database, &self.cfg.database).await?;
            let loaded = self
                .load(&path, &a.database, a.without_owners, &a.skip_extensions)
                .await;
            match loaded {
                Ok(rows) => rows,
                Err(e) => {
                    // Half a database is worse than none.
                    let _ = self.drop_created(&a.database).await;
                    return Err(e);
                }
            }
        };
        self.job.end_step(NativeState::Done);
        let before = known.map(|b| b.rows).unwrap_or_default();
        if !before.is_empty() {
            self.job.step(SafeStepId::Compare);
            if let Some(d) = differences(&before, &after) {
                self.job.end_step(NativeState::Failed);
                self.job.now.lock().unwrap().problem = Some(d);
            } else {
                self.job.end_step(NativeState::Done);
            }
        }
        self.job.now.lock().unwrap().restored = Some(SafeRestored {
            database: a.database.clone(),
            tables: after.len(),
            rows: after.values().sum(),
            compared: !before.is_empty(),
        });
        Ok(())
    }
}

/// The copy loaded, but isn't the same.
#[derive(Debug)]
struct Different(Trouble);
impl std::fmt::Display for Different {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.title)
    }
}
impl std::error::Error for Different {}

struct Counting<W>(W, Arc<std::sync::atomic::AtomicU64>);
impl<W: std::io::Write> std::io::Write for Counting<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(buf)?;
        self.1
            .fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl Service {
    /// Direct connections to the databases whose backups Sonda can test.
    async fn safe_work(&self, id: &str, tools: Option<&str>) -> Result<Work> {
        let open = self.pool(id).await?;
        let cfg = match open.config.driver {
            Dialect::Sqlite if open.config.jdbc.is_none() => open.config.clone(),
            _ => self.outside(id).await?.1,
        };
        let (mut dump, mut restore, mut server) = (vec![], vec![], 0);
        if cfg.driver == Dialect::Postgres {
            server = server_major(&open.pool.server_info().await?.version);
            (dump, restore) = tokio::join!(find("pg_dump", tools), find("pg_restore", tools));
        }
        Ok(Work {
            open,
            cfg,
            backups: self.backups.clone(),
            job: SafeJob::new(),
            dump,
            restore,
            server,
        })
    }

    pub(super) async fn safe_plan(&self, a: &SafePlanArg) -> Result<SafePlan> {
        let id = a.id.as_str();
        let open = self.pool(id).await?;
        let c = &open.config;
        let folder = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(crate::i18n::tr("Backups do Sonda", "Sonda backups"));
        let supported = c.jdbc.is_none()
            && matches!(
                c.driver,
                Dialect::Postgres | Dialect::Mysql | Dialect::Sqlite
            );
        let mut plan = SafePlan {
            supported,
            folder: folder.display().to_string(),
            extension: String::new(),
            databases: vec![],
            cannot_test: None,
            backups: self
                .backups
                .list()
                .into_iter()
                .filter(|b| b.conn_id == id)
                .collect(),
        };
        if !supported {
            return Ok(plan);
        }
        let w = self.safe_work(id, a.tools.as_deref()).await?;
        plan.extension = match c.driver {
            Dialect::Sqlite => "sqlite",
            Dialect::Postgres if tool(&w.dump, w.server, w.server).is_some() => "dump",
            _ => "sql.gz",
        }
        .into();
        plan.databases = match c.driver {
            Dialect::Mysql => {
                let mut all: Vec<String> = open
                    .pool
                    .schemas()
                    .await?
                    .into_iter()
                    .filter(|s| !s.system)
                    .map(|s| s.name)
                    .collect();
                // The one of the connection first.
                all.sort_by_key(|s| s != &c.database);
                all
            }
            Dialect::Sqlite => vec![c.file.clone().unwrap_or_default()],
            _ => vec![w.cfg.database.clone()],
        };
        if c.driver != Dialect::Sqlite {
            if c.read_only {
                plan.cannot_test = Some(crate::trf!(
                    "A conexão é somente leitura.",
                    "The connection is read-only."
                ));
            } else {
                let mut s: Session = app::ports::Database::acquire(&open.pool).await?;
                plan.cannot_test = cannot_create(&mut s).await;
            }
        }
        Ok(plan)
    }

    pub(super) async fn safe_backup(
        &self,
        a: SafeBackupArg,
    ) -> Result<super::native_backup::NativeStarted> {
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
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| {
                crate::trf!(
                    "Não deu para usar a pasta {}",
                    "Couldn't use the folder {}",
                    dir.display()
                )
            })?;
        }
        let w = Arc::new(self.safe_work(&a.id, a.tools.as_deref()).await?);
        if a.test && w.cfg.read_only && w.d() != Dialect::Sqlite {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "A conexão é somente leitura: o teste precisa criar um banco temporário.",
                    "The connection is read-only: the test has to create a temporary database."
                )
            ));
        }
        let job = w.job.clone();
        Ok(self.safe_run(job, async move { w.backup(&a, path).await }))
    }

    /// The exam before restoring.
    pub(super) async fn safe_check(&self, a: &SafeCheckArg) -> Result<SafeCheck> {
        let w = self.safe_work(&a.id, a.tools.as_deref()).await?;
        let d = w.d();
        let path = expand_home(a.path.trim());
        let (kind, packed) = sniff(&path)?;
        let backup = self
            .backups
            .list()
            .into_iter()
            .find(|b| Path::new(&b.path) == path);
        let mut out = SafeCheck {
            kind,
            database: backup
                .as_ref()
                .map(|b| b.database.clone())
                .unwrap_or_default(),
            server: backup
                .as_ref()
                .map(|b| b.server.clone())
                .unwrap_or_default(),
            tables: backup.as_ref().map(|b| b.rows.len()).filter(|n| *n > 0),
            backup,
            findings: vec![],
            without_owners: false,
            missing_extensions: vec![],
            suggested: String::new(),
        };
        let blocks =
            |title: String, advice: String| Finding::new(FindingKind::Blocks, title, advice);
        let fits = match kind {
            BackupKind::Archive => d == Dialect::Postgres,
            BackupKind::Sqlite => d == Dialect::Sqlite,
            BackupKind::Script => {
                d != Dialect::Sqlite && out.backup.as_ref().is_none_or(|b| b.driver == d)
            }
        };
        if !fits {
            out.findings.push(blocks(
                crate::trf!(
                    "Este arquivo é de outro tipo de banco.",
                    "This file is from another kind of database."
                ),
                crate::trf!(
                    "Abra uma conexão do mesmo tipo e restaure por ela.",
                    "Open a connection of the same kind and restore through it."
                ),
            ));
            return Ok(out);
        }
        if w.cfg.read_only && d != Dialect::Sqlite {
            out.findings.push(blocks(
                crate::trf!(
                    "A conexão é somente leitura.",
                    "The connection is read-only."
                ),
                crate::trf!(
                    "Desligue isso na conexão, ou use outra.",
                    "Turn that off in the connection, or use another one."
                ),
            ));
        }
        let size = std::fs::metadata(&path)?.len();
        if out.backup.as_ref().is_some_and(|b| b.bytes != size) {
            out.findings.push(blocks(
                crate::trf!(
                    "O arquivo não tem mais o tamanho de quando foi feito.",
                    "The file no longer has the size it was made with."
                ),
                crate::trf!(
                    "Foi mudado ou copiado pela metade: use outro backup.",
                    "It was changed or copied halfway: use another backup."
                ),
            ));
        }
        let mut c: Session = app::ports::Database::acquire(&w.open.pool).await?;
        if let Some(why) = cannot_create(&mut c).await {
            out.findings.push(blocks(
                why,
                explain("permission denied to create database").advice,
            ));
        }
        let mut names: Vec<String> = vec![];
        match kind {
            BackupKind::Archive => {
                let (t, list) = match w.list(&path).await {
                    Ok(x) => x,
                    Err(e) => {
                        let t = explain(&e.to_string());
                        let title = if t.advice.is_empty() { t.raw } else { t.title };
                        let advice = match t.advice.is_empty() {
                            true => crate::trf!(
                                "Instale os programas de cliente do PostgreSQL.",
                                "Install the PostgreSQL client programs."
                            ),
                            false => t.advice,
                        };
                        out.findings.push(blocks(title, advice));
                        return Ok(out);
                    }
                };
                let inside = contents(&list);
                let from = server_major(&inside.server);
                if from > w.server {
                    out.findings.push(Finding::new(
                        FindingKind::Warns,
                        crate::trf!(
                            "O backup é do PostgreSQL {from} e este servidor é o {}.",
                            "The backup is from PostgreSQL {from} and this server is {}.",
                            w.server
                        ),
                        crate::trf!(
                            "Pode falhar se usar algo mais novo. Se falhar, nada fica pela metade.",
                            "It may fail if it uses something newer. If it does, nothing is left half done."
                        ),
                    ));
                }
                if t.major > w.server && w.server < 17 && t.major >= 17 {
                    out.findings.push(Finding::new(
                        FindingKind::Warns,
                        crate::trf!(
                            "O pg_restore daqui ({}) é mais novo que o servidor ({}).",
                            "The pg_restore here ({}) is newer than the server ({}).",
                            t.major,
                            w.server
                        ),
                        crate::trf!(
                            "Se falhar, instale o da versão do servidor.",
                            "If it fails, install the one of the server's version."
                        ),
                    ));
                }
                let known = |r: Result<Vec<Vec<Value>>, DbError>| -> Vec<String> {
                    r.unwrap_or_default()
                        .iter()
                        .map(|r| app::rows::text(r.first()))
                        .collect()
                };
                let roles = known(
                    c.fetch("SELECT rolname::text FROM pg_catalog.pg_roles", 100_000)
                        .await,
                );
                let missing: Vec<&str> = inside
                    .owners
                    .iter()
                    .filter(|o| !roles.contains(o))
                    .map(String::as_str)
                    .collect();
                let all = c
                    .fetch("SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = current_user AND rolsuper", 1)
                    .await
                    .is_ok_and(|r| !r.is_empty());
                if !missing.is_empty() {
                    out.without_owners = true;
                    out.findings.push(Finding::new(
                        FindingKind::Handled,
                        crate::trf!(
                            "Usuários do backup que não existem aqui: {}.",
                            "Users of the backup that don't exist here: {}.",
                            missing.join(", ")
                        ),
                        crate::trf!(
                            "Tudo vai ficar com o seu usuário, sem as permissões antigas.",
                            "Everything will belong to your user, without the old permissions."
                        ),
                    ));
                } else if !all {
                    out.without_owners = true;
                    out.findings.push(Finding::new(
                        FindingKind::Handled,
                        crate::trf!(
                            "Seu usuário não pode dar tabelas a outros usuários.",
                            "Your user can't give tables to other users."
                        ),
                        crate::trf!(
                            "Tudo vai ficar com o seu usuário, sem as permissões antigas.",
                            "Everything will belong to your user, without the old permissions."
                        ),
                    ));
                }
                let available = known(
                    c.fetch(
                        "SELECT name::text FROM pg_catalog.pg_available_extensions",
                        100_000,
                    )
                    .await,
                );
                out.missing_extensions = inside
                    .extensions
                    .iter()
                    .filter(|e| !available.contains(e))
                    .cloned()
                    .collect();
                if !out.missing_extensions.is_empty() {
                    out.findings.push(Finding::new(
                        FindingKind::Handled,
                        crate::trf!(
                            "Extensões que não estão instaladas neste servidor: {}.",
                            "Extensions that aren't installed on this server: {}.",
                            out.missing_extensions.join(", ")
                        ),
                        crate::trf!(
                            "Vou restaurar sem elas. Só falha se alguma tabela depender delas.",
                            "It will be restored without them. It only fails if a table depends on them."
                        ),
                    ));
                }
                out.database = inside.database;
                out.server = format!("PostgreSQL {}", inside.server);
                // What was counted, when it was made here: partitioned tables have no rows of their own.
                out.tables = out.tables.or(Some(inside.tables));
            }
            BackupKind::Script => {
                let mut head = vec![0; 256 * 1024];
                let n = {
                    let mut r = reader(&path, packed)?;
                    let mut n = 0;
                    while n < head.len() {
                        match std::io::Read::read(&mut r, &mut head[n..])? {
                            0 => break,
                            k => n += k,
                        }
                    }
                    n
                };
                let text = String::from_utf8_lossy(&head[..n]);
                if d == Dialect::Postgres && text.contains(" FROM stdin;") {
                    out.findings.push(blocks(
                        crate::trf!(
                            "Este script foi feito pelo pg_dump em texto, e só o psql sabe carregar.",
                            "This script was made by pg_dump as text, and only psql can load it."
                        ),
                        crate::trf!(
                            "Use “Outras opções”, mais abaixo, que carrega com o psql.",
                            "Use “Other options”, below, which loads it with psql."
                        ),
                    ));
                }
                if out.backup.is_none() {
                    out.findings.push(Finding::new(
                        FindingKind::Warns,
                        crate::trf!(
                            "Este script não foi feito pelo Sonda neste computador.",
                            "This script wasn't made by Sonda on this computer."
                        ),
                        crate::trf!(
                            "Carregue só arquivos em que você confia: um script pode rodar qualquer comando no servidor.",
                            "Only load files you trust: a script can run any command on the server."
                        ),
                    ));
                }
            }
            BackupKind::Sqlite => {}
        }
        // A free name, close to the original.
        out.suggested = if d == Dialect::Sqlite {
            let now = PathBuf::from(w.cfg.file.clone().unwrap_or_default());
            let stem = now
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "banco".into());
            let ext = now
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_else(|| ".db".into());
            (1..)
                .map(|n| {
                    let more = if n == 1 {
                        String::new()
                    } else {
                        format!("_{n}")
                    };
                    now.with_file_name(format!("{stem}_{}{more}{ext}", restored_word()))
                })
                .find(|p| !p.exists())
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        } else {
            let sql = match d {
                Dialect::Postgres => "SELECT datname::text FROM pg_catalog.pg_database",
                _ => "SELECT SCHEMA_NAME FROM information_schema.SCHEMATA",
            };
            for r in c.fetch(sql, 100_000).await.unwrap_or_default() {
                names.push(app::rows::text(r.first()).to_lowercase());
            }
            let base = if out.database.is_empty() {
                "banco"
            } else {
                &out.database
            };
            let base: String = base.chars().take(40).collect();
            (1..)
                .map(|n| {
                    let more = if n == 1 {
                        String::new()
                    } else {
                        format!("_{n}")
                    };
                    format!("{base}_{}{more}", restored_word())
                })
                .find(|n| !names.contains(&n.to_lowercase()))
                .unwrap_or_default()
        };
        Ok(out)
    }

    pub(super) async fn safe_restore(
        &self,
        mut a: SafeRestoreArg,
    ) -> Result<super::native_backup::NativeStarted> {
        a.database = a.database.trim().to_string();
        if a.database.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::trf!("Dê um nome ao banco novo.", "Give the new database a name.")
            ));
        }
        let w = Arc::new(self.safe_work(&a.id, a.tools.as_deref()).await?);
        if w.cfg.read_only && w.d() != Dialect::Sqlite {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "A conexão é somente leitura: nada foi restaurado.",
                    "The connection is read-only: nothing was restored."
                )
            ));
        }
        let path = expand_home(a.path.trim());
        let job = w.job.clone();
        Ok(self.safe_run(job, async move { w.restore(&a, path).await }))
    }

    /// A connection to what was restored, like the one it came from.
    pub(super) async fn safe_open(&self, a: &SafeRestoredArg) -> Result<SavedConnection> {
        let mut cfg = self.pool(&a.id).await?.config.clone();
        cfg.id = String::new();
        cfg.name = format!("{} ({})", cfg.name, restored_word());
        match cfg.driver {
            Dialect::Sqlite => cfg.file = Some(expand_home(&a.database).display().to_string()),
            _ => cfg.database = a.database.clone(),
        }
        self.save_connection(cfg)
    }

    /// Puts the restored database in the place of the one in use, which stays
    /// with another name. PostgreSQL only: the others can't rename one.
    pub(super) async fn safe_swap(&self, a: &SafeSwapArg) -> Result<()> {
        let w = self.safe_work(&a.id, None).await?;
        let d = w.d();
        if d != Dialect::Postgres {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Só o PostgreSQL sabe trocar um banco de nome.",
                    "Only PostgreSQL can rename a database."
                )
            ));
        }
        if w.cfg.read_only {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "A conexão é somente leitura.",
                    "The connection is read-only."
                )
            ));
        }
        let current = w.cfg.database.clone();
        let elsewhere = w.at(if current == "postgres" {
            "template1"
        } else {
            "postgres"
        });
        let pool = db::connect(&elsewhere).await?;
        let mut c: Session = app::ports::Database::acquire(&pool).await?;
        // The tunnel stays up while `w` holds it.
        self.close(&a.id).await;
        let q = |s: &str| quote_ident(s, d);
        let result = async {
            let leave = format!(
                "SELECT pg_catalog.pg_terminate_backend(pid) FROM pg_catalog.pg_stat_activity WHERE datname IN ({}, {}) AND pid <> pg_catalog.pg_backend_pid()",
                string_literal(&current, d),
                string_literal(&a.database, d)
            );
            let rename = |from: &str, to: &str| format!("ALTER DATABASE {} RENAME TO {}", q(from), q(to));
            c.run_simple(&leave).await?;
            c.run_simple(&rename(&current, &a.old)).await?;
            c.run_simple(&leave).await?;
            if let Err(e) = c.run_simple(&rename(&a.database, &current)).await {
                // Nobody can be left without the original.
                c.run_simple(&rename(&a.old, &current)).await?;
                return Err(e);
            }
            Ok(())
        }
        .await;
        let result = result.map_err(|e: anyhow::Error| anyhow!("{}", c.plain_error(&e)));
        drop(c);
        pool.close().await;
        result
    }

    fn safe_run(
        &self,
        job: Arc<SafeJob>,
        run: impl std::future::Future<Output = Result<()>> + Send + 'static,
    ) -> super::native_backup::NativeStarted {
        let job_id = uuid::Uuid::new_v4().to_string();
        let mut jobs = self.safe_jobs.lock().unwrap();
        // The last ones stay, for whoever still has to see how they ended.
        if jobs.len() > 50 {
            jobs.retain(|_, j| j.progress().state == NativeState::Running);
        }
        jobs.insert(job_id.clone(), job.clone());
        tokio::spawn(async move { job.end(run.await) });
        super::native_backup::NativeStarted { job_id }
    }

    pub(super) fn safe_progress(&self, id: &str) -> Result<SafeProgress> {
        self.safe_jobs
            .lock()
            .unwrap()
            .get(id)
            .map(|j| j.progress())
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!("Este backup já terminou.", "This backup is over.")
                )
            })
    }

    pub(super) fn safe_cancel(&self, id: &str) {
        if let Some(j) = self.safe_jobs.lock().unwrap().get(id) {
            let _ = j.stop.send(true);
        }
    }
}

fn restored_word() -> &'static str {
    crate::i18n::tr("restaurado", "restored")
}
