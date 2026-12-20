//! The application service: saved connections, open pools, editor sessions
//! and a single JSON entry point (`call`) shared by the desktop app and the
//! web server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::design;
use crate::driver::{self, ExecOptions, Pool, Session};
use crate::edit::{self, RowChange, SaveResult};
use crate::export::{self, ExportFormat};
use crate::model::*;
use crate::scripts::{Favorite, ScriptInfo};
use crate::split::{self, Dialect};
use crate::transfer;

struct Open {
    pool: Pool,
    config: ConnectionConfig,
    /// Kept alive as long as the pool; dropping it closes the forward.
    _tunnel: Option<crate::tunnel::Tunnel>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugTargetsArg {
    pub id: String,
    pub schema: String,
    pub name: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugStartArg {
    pub id: String,
    pub schema: String,
    pub name: String,
    pub oid: u32,
    /// SQL expressions for the input arguments, in order.
    pub values: Vec<String>,
    /// Keep what the function wrote (COMMIT); otherwise it is undone.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub keep: bool,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugIdArg {
    pub debug_id: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugStepArg {
    pub debug_id: String,
    pub step: crate::debug::DebugStep,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugBreakpointArg {
    pub debug_id: String,
    pub line: i32,
    pub on: bool,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugSetValueArg {
    pub debug_id: String,
    pub name: String,
    pub value: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RunTaskArg {
    pub id: String,
    /// Local date and time of the run, `YYYY-MM-DD HH-MM`, for the file name.
    pub stamp: String,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub scheduled: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ConvertImportArg {
    pub format: crate::import_formats::SourceFormat,
    /// JSON text.
    pub text: Option<String>,
    /// Spreadsheet bytes, in base64.
    pub base64: Option<String>,
    pub sheet: Option<String>,
}

/// "1 linha", "1.234 linhas".
fn plural(n: u64, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    format!("{out} {}", if n == 1 { one } else { many })
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ScriptPathArg {
    pub path: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SaveScriptArg {
    pub path: String,
    pub text: String,
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    pub conn_id: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RenameScriptArg {
    pub from: String,
    pub to: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ScriptMetaArg {
    pub path: String,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub favorite: Option<bool>,
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    pub conn_id: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SetFavoriteArg {
    pub favorite: Favorite,
    pub on: bool,
}

/// Where the saved passwords are kept, for the connection dialog.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SecretStorage {
    /// In the system keychain; otherwise in the connections file.
    pub keychain: bool,
    /// Why the keychain is not used, when it was tried.
    pub problem: Option<String>,
}

/// SSH secrets typed for this run only.
#[derive(Default, Clone)]
struct SshSecrets {
    password: Option<String>,
    passphrase: Option<String>,
}

pub struct Service {
    store: PathBuf,
    open: Mutex<HashMap<String, Arc<Open>>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    backends: std::sync::Mutex<HashMap<String, i64>>,
    /// Schema each session was last switched to, so the switch runs only on change.
    session_schema: std::sync::Mutex<HashMap<String, String>>,
    /// Passwords typed for this run only (not saved).
    typed_passwords: std::sync::Mutex<HashMap<String, String>>,
    typed_ssh: std::sync::Mutex<HashMap<String, SshSecrets>>,
    /// Where saved passwords are kept.
    vault: crate::vault::Vault,
    /// Saved scripts and favourite objects.
    scripts: crate::scripts::Scripts,
    /// Assistant settings and each connection's knowledge.
    ai: crate::ai::Store,
    /// Saved exports, backups and copies.
    tasks: crate::tasks::Tasks,
    /// PL/pgSQL debugging runs, by id.
    debuggers: std::sync::Mutex<HashMap<String, Arc<Mutex<crate::debug::Debugger>>>>,
    /// Sessions with a transaction open (manual commit).
    in_transaction: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Every connection opens read-only (the assistant's database server).
    force_read_only: bool,
    /// Assistant conversations running now, by id.
    ai_jobs: std::sync::Mutex<HashMap<String, Arc<std::sync::Mutex<crate::ai::Job>>>>,
    /// How to start the database server the assistant uses: the program and
    /// the arguments before the connection id.
    mcp_command: Option<(PathBuf, Vec<String>)>,
}

// ------------------------------------------------------------ RPC types

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct NoArgs {}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct IdArg {
    pub id: String,
    /// Typed for this run only, when the connection keeps no password.
    pub password: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SchemaArg {
    pub id: String,
    pub schema: String,
    pub name: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SplitArg {
    pub sql: String,
    pub dialect: Dialect,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct QueryArg {
    pub id: String,
    pub session: String,
    pub sql: String,
    /// all | current | exact
    pub mode: String,
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub cursor: usize,
    /// UTF-16 offset of `sql` inside the editor (used for selections).
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub base: usize,
    pub limit: Option<usize>,
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub offset: usize,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub continue_on_error: bool,
    /// Schema picked in the editor's toolbar; unqualified names resolve there.
    #[serde(default)]
    pub schema: Option<String>,
    /// Manual commit: a statement that changes data opens a transaction,
    /// which stays open until `endTransaction`.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub manual_commit: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct EndTransactionArg {
    pub id: String,
    pub session: String,
    pub commit: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SaveChangesArg {
    pub id: String,
    pub schema: String,
    pub table: String,
    /// Columns of the grid, for their kinds (numbers stay unquoted).
    pub columns: Vec<ColumnInfo>,
    pub changes: Vec<RowChange>,
    /// Only build the statements (the "show SQL" preview).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DesignArg {
    pub id: String,
    pub design: design::TableDesign,
    /// Only build the statements.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// What to export. The desktop app adds the file path; the web mode sends
/// the file back as a download.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ExportArg {
    pub id: String,
    pub sql: String,
    pub schema: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<ExportFormat>", optional)]
    pub format: ExportFormat,
    /// Target of `INSERT INTO` in the SQL format, already quoted.
    pub table: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SearchNamesArg {
    pub id: String,
    pub text: String,
    /// Empty means every schema.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub schemas: Vec<String>,
    /// Look in the system schemas too.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub system: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SearchTableArg {
    pub id: String,
    pub schema: String,
    pub table: String,
    pub text: String,
    /// Count up to this many rows (1000 when left out).
    pub limit: Option<usize>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct UserArg {
    pub id: String,
    pub name: String,
    pub host: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ChangeUserArg {
    pub id: String,
    pub change: crate::admin::UserChange,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DumpArg {
    pub id: String,
    #[serde(flatten)]
    pub options: crate::admin::DumpOptions,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ErArg {
    pub id: String,
    pub schema: String,
    /// Draw views too.
    #[serde(default)]
    pub views: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CsvPreviewArg {
    pub id: String,
    pub text: String,
    #[serde(default)]
    #[ts(as = "Option<transfer::CsvOptions>", optional)]
    pub options: transfer::CsvOptions,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SessionArg {
    pub id: String,
    pub session: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub results: Vec<ResultSet>,
    /// The session has a transaction open (manual commit, or BEGIN by hand).
    pub in_transaction: bool,
}

/// The server's own message, without sqlx's wrapper repeating it.
fn plain_error(e: anyhow::Error) -> anyhow::Error {
    if let Some(sqlx::Error::Database(d)) = e.downcast_ref::<sqlx::Error>() {
        return anyhow!("{}", d.message());
    }
    e
}

fn parse<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| {
        anyhow!(
            "{}",
            crate::trf!("parâmetros inválidos: {e}", "invalid parameters: {e}")
        )
    })
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiAskArg {
    pub id: String,
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    pub schema: Option<String>,
    pub prompt: String,
    /// Continue this Claude Code conversation.
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    pub session_id: Option<String>,
    /// Answer with SQL only (the editor's `@ai`).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub sql_only: bool,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiPollArg {
    pub job_id: String,
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub from: usize,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiJobArg {
    pub job_id: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiStarted {
    pub job_id: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiKnowledgeArg {
    pub id: String,
    pub knowledge: crate::ai::Knowledge,
}

impl Service {
    /// Starts one assistant turn.
    async fn ai_ask(&self, a: AiAskArg) -> Result<AiStarted> {
        let config = self.ai.config();
        let claude = crate::ai::find_claude(&config).ok_or_else(|| {
            anyhow!("{}", crate::trf!("Não achei o Claude Code neste computador. Instale-o, entre com a sua conta rodando `claude` num terminal e tente de novo.", "Couldn't find Claude Code on this computer. Install it, log in to your account by running `claude` in a terminal and try again."))
        })?;
        let conn = self.find(&a.id)?;
        let driver = serde_json::to_value(conn.driver)?
            .as_str()
            .unwrap_or("postgres")
            .to_string();
        let knowledge = self.ai.knowledge(&a.id);
        let mut message = String::new();
        if a.session_id.is_none() {
            let mut tables = vec![];
            if let (Ok(open), Some(schema)) = (self.pool(&a.id).await, a.schema.as_deref()) {
                if let Ok(c) = open.pool.completion(schema).await {
                    tables = c.into_iter().collect();
                }
            }
            message.push_str(&crate::ai::context_block(
                &conn.name,
                &driver,
                &conn.database,
                a.schema.as_deref(),
                &knowledge,
                &tables,
            ));
        } else if let Some(schema) = &a.schema {
            message.push_str(&format!("(Esquema aberto no editor: {schema})\n\n"));
        }
        message.push_str(a.prompt.trim());
        if a.sql_only {
            message.push_str(crate::i18n::tr("\n\nResponda só com um bloco ```sql com o comando pedido, sem explicação. Se precisar avisar algo, use um comentário SQL dentro do bloco.", "\n\nAnswer only with one ```sql block containing the requested command, without an explanation. If you need to point something out, use an SQL comment inside the block."));
        }
        let dir = self.store.parent().unwrap_or(std::path::Path::new("."));
        let safe: String =
            a.id.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
        let workdir = dir.join("assistente").join(if safe.is_empty() {
            "conexao".into()
        } else {
            safe
        });
        std::fs::create_dir_all(&workdir)?;
        let mcp = match &self.mcp_command {
            Some((program, args)) => {
                let mut args = args.clone();
                args.push(a.id.clone());
                let mut env = vec![(
                    "SONDA_MCP_KEYCHAIN".to_string(),
                    if self.vault.uses_keychain() { "1" } else { "0" }.to_string(),
                )];
                // A password typed for this run (not saved) goes in a file only
                // this user can read; the database server deletes it on start.
                if let Some(p) = self.typed_passwords.lock().unwrap().get(&a.id).cloned() {
                    let path = workdir.join(format!(".segredo-{}", uuid::Uuid::new_v4()));
                    write_private(&path, &p)?;
                    env.push(("SONDA_MCP_SECRET_FILE".into(), path.display().to_string()));
                }
                Some((program.clone(), args, env))
            }
            None => None,
        };
        let turn = crate::ai::Turn {
            claude,
            config,
            workdir,
            knowledge,
            rules: crate::ai::rules(&conn.name, &driver),
            message,
            resume: a.session_id,
            mcp,
        };
        let job = Arc::new(std::sync::Mutex::new(crate::ai::Job::default()));
        crate::ai::start(turn, job.clone())?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut jobs = self.ai_jobs.lock().unwrap();
        // Forget old finished turns.
        if jobs.len() > 40 {
            let done: Vec<String> = jobs
                .iter()
                .filter(|(_, j)| j.lock().unwrap().done)
                .map(|(k, _)| k.clone())
                .collect();
            for k in done {
                jobs.remove(&k);
            }
        }
        jobs.insert(id.clone(), job);
        Ok(AiStarted { job_id: id })
    }

    fn ai_job(&self, id: &str) -> Result<Arc<std::sync::Mutex<crate::ai::Job>>> {
        self.ai_jobs
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "Essa resposta não existe mais.",
                        "This answer no longer exists."
                    )
                )
            })
    }
}

fn write_private(path: &std::path::Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())?;
    Ok(())
}

impl Service {
    pub fn new(store: Option<PathBuf>) -> Self {
        let store = store.unwrap_or_else(|| {
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("sonda")
                .join("connections.json")
        });
        let scripts =
            crate::scripts::Scripts::new(store.parent().unwrap_or(std::path::Path::new(".")));
        let tasks = crate::tasks::Tasks::new(store.parent().unwrap_or(std::path::Path::new(".")));
        let ai = crate::ai::Store::new(store.parent().unwrap_or(std::path::Path::new(".")));
        Self {
            store,
            scripts,
            tasks,
            ai,
            debuggers: Default::default(),
            open: Mutex::default(),
            sessions: Mutex::default(),
            backends: Default::default(),
            session_schema: Default::default(),
            typed_passwords: Default::default(),
            typed_ssh: Default::default(),
            vault: crate::vault::Vault::file(),
            in_transaction: Default::default(),
            force_read_only: false,
            ai_jobs: Default::default(),
            mcp_command: None,
        }
    }

    /// The connections file.
    pub fn store_path(&self) -> &std::path::Path {
        &self.store
    }

    /// Opens every connection read-only, whatever its settings say.
    pub fn read_only_everywhere(mut self) -> Self {
        self.force_read_only = true;
        self
    }

    /// How to start the assistant's database server: `program args… <id>`.
    pub fn with_mcp_command(mut self, program: PathBuf, args: Vec<String>) -> Self {
        self.mcp_command = Some((program, args));
        self
    }

    /// Keeps saved passwords in `vault` instead of the connections file, and
    /// moves there any the file still holds.
    pub fn with_vault(mut self, vault: crate::vault::Vault) -> Self {
        self.vault = vault;
        if self.vault.uses_keychain() {
            let raw = self.read_file();
            if raw
                .iter()
                .any(|c| !crate::vault::Secrets::take(&mut c.clone()).is_empty())
            {
                let mut list = raw;
                self.vault.fill(&mut list);
                let _ = self.save_all(&list);
            }
        }
        self
    }

    pub fn secret_storage(&self) -> SecretStorage {
        SecretStorage {
            keychain: self.vault.uses_keychain(),
            problem: self.vault.problem(),
        }
    }

    // ------------------------------------------------------------ storage

    fn read_file(&self) -> Vec<ConnectionConfig> {
        std::fs::read_to_string(&self.store)
            .ok()
            .and_then(|s| ConnectionConfig::parse_saved(&s).ok())
            .unwrap_or_default()
    }

    pub fn load(&self) -> Vec<ConnectionConfig> {
        let mut list = self.read_file();
        self.vault.fill(&mut list);
        list
    }

    fn save_all(&self, list: &[ConnectionConfig]) -> Result<()> {
        if let Some(dir) = self.store.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut list = list.to_vec();
        self.vault.strip(&mut list);
        let tmp = self.store.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&list)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, &self.store)?;
        Ok(())
    }

    fn find(&self, id: &str) -> Result<ConnectionConfig> {
        self.load().into_iter().find(|c| c.id == id).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("Conexão não encontrada", "Connection not found")
            )
        })
    }

    fn public(c: &ConnectionConfig) -> SavedConnection {
        let filled = |p: &Option<String>| p.as_deref().is_some_and(|p| !p.is_empty());
        let has_password = filled(&c.password);
        let has_ssh_secret = c
            .ssh
            .as_ref()
            .is_some_and(|s| filled(&s.password) || filled(&s.passphrase));
        SavedConnection {
            config: ConnectionConfig {
                password: None,
                ssh: c.ssh.clone().map(|s| SshConfig {
                    password: None,
                    passphrase: None,
                    ..s
                }),
                ..c.clone()
            },
            has_password,
            has_ssh_secret,
        }
    }

    /// Fills in the SSH secrets saved or typed earlier when these are empty.
    fn fill_ssh_secrets(&self, cfg: &mut ConnectionConfig, saved: Option<&ConnectionConfig>) {
        let Some(ssh) = cfg.ssh.as_mut() else { return };
        let typed = self
            .typed_ssh
            .lock()
            .unwrap()
            .get(&cfg.id)
            .cloned()
            .unwrap_or_default();
        let saved = saved.and_then(|c| c.ssh.clone()).unwrap_or_default();
        let empty = |p: &Option<String>| p.as_deref().unwrap_or("").is_empty();
        if empty(&ssh.password) {
            ssh.password = saved.password.filter(|p| !p.is_empty()).or(typed.password);
        }
        if empty(&ssh.passphrase) {
            ssh.passphrase = saved
                .passphrase
                .filter(|p| !p.is_empty())
                .or(typed.passphrase);
        }
    }

    /// Connects, through the SSH tunnel when the connection has one. The
    /// server key seen the first time is saved with the connection, so a
    /// later change is refused.
    async fn connect(
        &self,
        cfg: &ConnectionConfig,
    ) -> Result<(Pool, Option<crate::tunnel::Tunnel>)> {
        let ssh = cfg
            .ssh
            .as_ref()
            .filter(|s| !s.host.trim().is_empty() && cfg.driver != Dialect::Sqlite);
        let Some(ssh) = ssh else {
            return Ok((driver::connect(cfg).await?, None));
        };
        let tunnel = crate::tunnel::open(ssh, cfg).await?;
        let pool = driver::connect(&crate::tunnel::through(cfg, tunnel.local_port)).await?;
        if ssh.host_key.as_deref().unwrap_or("").is_empty() && !tunnel.host_key.is_empty() {
            let mut list = self.load();
            if let Some(saved) = list.iter_mut().find(|c| c.id == cfg.id) {
                if let Some(s) = saved.ssh.as_mut().filter(|s| s.host == ssh.host) {
                    s.host_key = Some(tunnel.host_key.clone());
                    self.save_all(&list)?;
                }
            }
        }
        Ok((pool, Some(tunnel)))
    }

    // ------------------------------------------------------------ pools

    async fn pool(&self, id: &str) -> Result<Arc<Open>> {
        if let Some(o) = self.open.lock().await.get(id) {
            return Ok(o.clone());
        }
        Err(anyhow!(
            "{}",
            crate::trf!("A conexão não está aberta", "The connection is not open")
        ))
    }

    async fn open(&self, id: &str, password: Option<String>) -> Result<ServerInfo> {
        let mut cfg = self.find(id)?;
        if self.force_read_only {
            cfg.read_only = true;
        }
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            self.typed_passwords
                .lock()
                .unwrap()
                .insert(id.to_string(), p.clone());
            cfg.password = Some(p);
        } else if cfg.password.as_deref().unwrap_or("").is_empty() {
            cfg.password = self.typed_passwords.lock().unwrap().get(id).cloned();
        }
        self.fill_ssh_secrets(&mut cfg, None);
        self.close(id).await;
        let (pool, tunnel) = self.connect(&cfg).await?;
        let info = pool.server_info().await?;
        self.open.lock().await.insert(
            id.to_string(),
            Arc::new(Open {
                pool,
                config: cfg,
                _tunnel: tunnel,
            }),
        );
        Ok(info)
    }

    async fn close(&self, id: &str) {
        let prefix = format!("{id}\u{1}");
        self.sessions
            .lock()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.backends
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        self.session_schema
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        self.in_transaction
            .lock()
            .unwrap()
            .retain(|k| !k.starts_with(&prefix));
        if let Some(o) = self.open.lock().await.remove(id) {
            // Closing waits for borrowed connections to come back; a query that
            // is still running must not hold up the caller.
            tokio::spawn(async move { o.pool.close().await });
        }
    }

    async fn session(&self, id: &str, session: &str) -> Result<Arc<Mutex<Session>>> {
        let key = format!("{id}\u{1}{session}");
        if let Some(s) = self.sessions.lock().await.get(&key) {
            return Ok(s.clone());
        }
        let open = self.pool(id).await?;
        let mut conn = open.pool.acquire().await?;
        if let Some(b) = conn.backend_id().await {
            self.backends.lock().unwrap().insert(key.clone(), b);
        }
        let s = Arc::new(Mutex::new(conn));
        self.sessions.lock().await.insert(key, s.clone());
        Ok(s)
    }

    // ------------------------------------------------------------ query

    pub async fn query(&self, a: QueryArg) -> Result<QueryResult> {
        let open = self.pool(&a.id).await?;
        let dialect = open.pool.dialect();
        let stmts: Vec<split::Statement> = match a.mode.as_str() {
            "exact" => vec![split::Statement {
                text: a.sql.clone(),
                start: 0,
                end: a.sql.encode_utf16().count(),
            }],
            "current" => {
                let all = split::split(&a.sql, dialect);
                split::statement_at(&all, a.cursor)
                    .cloned()
                    .into_iter()
                    .collect()
            }
            _ => split::split(&a.sql, dialect),
        };
        let key = format!("{}\u{1}{}", a.id, a.session);
        if stmts.is_empty() {
            return Ok(QueryResult {
                results: vec![],
                in_transaction: self.in_transaction.lock().unwrap().contains(&key),
            });
        }
        let session = self.session(&a.id, &a.session).await?;
        let mut conn = session.lock().await;
        if let Some(schema) = a.schema.as_deref().filter(|s| !s.is_empty()) {
            let current = self.session_schema.lock().unwrap().get(&key).cloned();
            // A failure (for example inside an aborted transaction) is left
            // for the statement itself to report.
            if current.as_deref() != Some(schema) && conn.use_schema(schema).await {
                self.session_schema
                    .lock()
                    .unwrap()
                    .insert(key.clone(), schema.to_string());
            }
        }
        let mut opts = ExecOptions {
            limit: a.limit.unwrap_or(1000).clamp(1, 1_000_000),
            offset: a.offset,
            read_only: open.config.read_only,
            in_transaction: false,
        };
        let mut out = vec![];
        for s in stmts {
            let mut s = s;
            s.start += a.base;
            s.end += a.base;
            let mut open_txn = self.in_transaction.lock().unwrap().contains(&key);
            if a.manual_commit
                && !open_txn
                && dialect != Dialect::Clickhouse
                && !opts.read_only
                && driver::is_write(&s.text, dialect)
                && driver::transaction_control(&s.text, dialect).is_none()
            {
                if let Err(e) = conn.run_simple(edit::begin(dialect)).await {
                    out.push(ResultSet::failed(
                        &s,
                        crate::trf!(
                            "Não consegui abrir a transação: {e:#}",
                            "Couldn't open the transaction: {e:#}"
                        ),
                    ));
                    break;
                }
                open_txn = true;
            }
            opts.in_transaction = open_txn;
            let rs = conn.execute(&s, &opts).await;
            match driver::transaction_control(&s.text, dialect) {
                Some(begins) if rs.error.is_none() => open_txn = begins,
                _ => {}
            }
            {
                let mut t = self.in_transaction.lock().unwrap();
                if open_txn {
                    t.insert(key.clone());
                } else {
                    t.remove(&key);
                }
            }
            let failed = rs.error.is_some();
            let broken = rs
                .error
                .as_ref()
                .map(|e| e.code.is_none() && looks_broken(&e.message))
                .unwrap_or(false);
            out.push(rs);
            if broken {
                // Drop the dead connection; the next run opens a fresh one.
                drop(conn);
                self.sessions.lock().await.remove(&key);
                self.session_schema.lock().unwrap().remove(&key);
                self.in_transaction.lock().unwrap().remove(&key);
                break;
            }
            if failed && !a.continue_on_error {
                break;
            }
        }
        Ok(QueryResult {
            results: out,
            in_transaction: self.in_transaction.lock().unwrap().contains(&key),
        })
    }

    async fn end_transaction(&self, a: &EndTransactionArg) -> Result<()> {
        let key = format!("{}\u{1}{}", a.id, a.session);
        let session = self.sessions.lock().await.get(&key).cloned();
        let Some(session) = session else {
            self.in_transaction.lock().unwrap().remove(&key);
            return Ok(());
        };
        let mut conn = session.lock().await;
        let r = conn
            .run_simple(if a.commit { "COMMIT" } else { "ROLLBACK" })
            .await;
        if r.is_err() && !a.commit {
            // A connection that can't roll back can't be trusted; start over.
            conn.close_on_drop();
            drop(conn);
            self.sessions.lock().await.remove(&key);
        }
        self.in_transaction.lock().unwrap().remove(&key);
        r.map_err(plain_error)
    }

    /// Saves the grid's changes in one transaction, or only lists the
    /// statements when `dry_run` is set.
    pub async fn save_changes(&self, a: SaveChangesArg) -> Result<SaveResult> {
        let open = self.pool(&a.id).await?;
        let dialect = open.pool.dialect();
        if open.config.read_only {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Conexão somente leitura: as alterações não foram salvas.",
                    "Read-only connection: the changes were not saved."
                )
            ));
        }
        if dialect == Dialect::Clickhouse {
            return Err(anyhow!(
                "{}", crate::trf!("O ClickHouse não altera linhas uma a uma; use INSERT ou ALTER TABLE … UPDATE no editor SQL.", "ClickHouse doesn't change rows one by one; use INSERT or ALTER TABLE … UPDATE in the SQL editor."
            )));
        }
        let table = format!(
            "{}.{}",
            driver::quote_ident(&a.schema, dialect),
            driver::quote_ident(&a.table, dialect)
        );
        let statements = edit::statements(dialect, &table, &a.columns, &a.changes);
        let mut result = SaveResult {
            statements: statements.clone(),
            saved: false,
            error: None,
            failed: None,
        };
        if a.dry_run || statements.is_empty() {
            return Ok(result);
        }
        let mut conn = open.pool.acquire().await?;
        conn.run_simple(edit::begin(dialect)).await?;
        for (i, (sql, change)) in statements.iter().zip(&a.changes).enumerate() {
            let problem = match conn.run_statement(sql).await {
                Err(e) => Some(e),
                Ok(n) if edit::needs_one_row(change) && n != Some(1) => Some(DbError {
                    message: match n.unwrap_or(0) {
                        0 => crate::trf!("A linha da alteração {} não foi encontrada; ela pode ter sido mudada por outra pessoa. Nada foi salvo.", "The row for change {} was not found; someone else may have changed it. Nothing was saved.", i + 1),
                        n => crate::trf!("A alteração {} mudaria {n} linhas em vez de uma, porque a tabela não tem chave que identifique a linha. Nada foi salvo.", "Change {} would affect {n} rows instead of one, because the table has no key that identifies the row. Nothing was saved.", i + 1),
                    },
                    ..Default::default()
                }),
                Ok(_) => None,
            };
            if let Some(e) = problem {
                if conn.run_simple("ROLLBACK").await.is_err() {
                    conn.close_on_drop();
                }
                result.error = Some(e);
                result.failed = Some(i);
                return Ok(result);
            }
        }
        if let Err(e) = conn.run_simple("COMMIT").await {
            conn.close_on_drop();
            result.error = Some(DbError {
                message: format!("{e:#}"),
                ..Default::default()
            });
            return Ok(result);
        }
        result.saved = true;
        Ok(result)
    }

    /// Creates or alters a table to match the editor's design.
    pub async fn design_table(&self, a: DesignArg) -> Result<design::DesignResult> {
        let open = self.pool(&a.id).await?;
        let d = open.pool.dialect();
        if open.config.read_only {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Conexão somente leitura: a tabela não foi alterada.",
                    "Read-only connection: the table was not changed."
                )
            ));
        }
        let plan = match a.design.original.as_deref().filter(|o| !o.is_empty()) {
            Some(orig) => {
                let current = open.pool.table_details(&a.design.schema, orig).await?;
                design::alter(&current, &a.design, d)
            }
            None => design::create(&a.design, d),
        };
        let transactional = matches!(d, Dialect::Postgres | Dialect::Sqlite);
        let mut result = design::DesignResult {
            transactional,
            ..Default::default()
        };
        let plan = match plan {
            Ok(p) => p,
            Err(message) => {
                result.error = Some(DbError {
                    message,
                    ..Default::default()
                });
                return Ok(result);
            }
        };
        result.statements = plan.all();
        result.note = plan.note.clone().or_else(|| {
            (!transactional && plan.statements.len() > 1).then(|| {
                crate::i18n::tr("Este banco aplica cada comando na hora: se um falhar no meio, os anteriores já valeram.", "This database applies each command immediately: if one fails midway, the earlier ones have already taken effect.").to_string()
            })
        });
        if a.dry_run || plan.statements.is_empty() {
            return Ok(result);
        }
        let mut conn = open.pool.acquire().await?;
        let mut i = 0;
        let fail = |e: DbError, i: usize, r: &mut design::DesignResult| {
            r.error = Some(e);
            r.failed = Some(i);
        };
        for sql in &plan.before {
            if let Err(e) = conn.run_statement(sql).await {
                fail(e, i, &mut result);
                return Ok(result);
            }
            i += 1;
        }
        if transactional {
            conn.run_simple(edit::begin(d)).await?;
        }
        let mut ok = true;
        for sql in &plan.statements {
            let r = if sql.contains("foreign_key_check") {
                match conn.fetch(sql, 5).await {
                    Ok(rows) if !rows.is_empty() => Err(DbError {
                        message: crate::i18n::tr("Algumas linhas apontam para registros que não existem nas tabelas de destino das chaves estrangeiras. Nada foi alterado.", "Some rows point to records that don't exist in the foreign keys' target tables. Nothing was changed.").into(),
                        ..Default::default()
                    }),
                    Ok(_) => Ok(None),
                    Err(e) => Err(e),
                }
            } else {
                conn.run_statement(sql).await
            };
            if let Err(e) = r {
                fail(e, i, &mut result);
                ok = false;
                break;
            }
            i += 1;
        }
        if transactional {
            let end = if ok { "COMMIT" } else { "ROLLBACK" };
            if let Err(e) = conn.run_simple(end).await {
                conn.close_on_drop();
                if ok {
                    fail(
                        DbError {
                            message: format!("{e:#}"),
                            ..Default::default()
                        },
                        i,
                        &mut result,
                    );
                    ok = false;
                }
            }
        }
        for sql in &plan.after {
            if conn.run_statement(sql).await.is_err() {
                conn.close_on_drop();
            }
        }
        result.saved = ok;
        Ok(result)
    }

    /// Writes the complete result of `sql` in `format`. `table` names the
    /// target of SQL `INSERT`s.
    pub async fn export<W: std::io::Write + Send>(&self, req: &ExportArg, w: W) -> Result<u64> {
        let open = self.pool(&req.id).await?;
        let dialect = open.pool.dialect();
        if open.config.read_only && driver::is_write(&req.sql, dialect) {
            return Err(anyhow!(
                "{}",
                crate::trf!("Conexão somente leitura", "Read-only connection")
            ));
        }
        let mut conn = open.pool.acquire().await?;
        if let Some(schema) = req.schema.as_deref().filter(|s| !s.is_empty()) {
            // The connection goes back closed, so the switch can't leak into
            // other work that borrows it from the pool.
            conn.close_on_drop();
            conn.use_schema(schema).await;
        }
        let table = req.table.clone().unwrap_or_else(|| "resultado".into());
        let mut sink = export::sink(req.format, w, dialect, &table);
        let n = conn
            .export(&req.sql, &mut *sink)
            .await
            .map_err(plain_error)?;
        sink.finish()?;
        Ok(n)
    }

    /// Writes an SQL copy of a schema that the app can load back.
    pub async fn dump<W: std::io::Write + Send>(
        &self,
        req: &DumpArg,
        w: W,
    ) -> Result<crate::admin::DumpSummary> {
        let open = self.pool(&req.id).await?;
        crate::admin::dump(&open.pool, &req.options, w)
            .await
            .map_err(plain_error)
    }

    fn debugger(&self, id: &str) -> Result<Arc<Mutex<crate::debug::Debugger>>> {
        self.debuggers
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "Essa depuração já terminou.",
                        "This debugging session has already ended."
                    )
                )
            })
    }

    pub async fn copy_tables(
        &self,
        a: &transfer::CopyArg,
    ) -> Result<Vec<transfer::CopyTableResult>> {
        let src = self.pool(&a.source_id).await?;
        let dst = self.pool(&a.target_id).await?;
        if dst.config.read_only && !a.dry_run {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "A conexão de destino é somente leitura: nada foi copiado.",
                    "The target connection is read-only: nothing was copied."
                )
            ));
        }
        let mut out = vec![];
        for t in &a.tables {
            let result = transfer::copy_table(&src.pool, &dst.pool, a, t).await;
            out.push(transfer::CopyTableResult {
                table: t.clone(),
                result,
            });
        }
        Ok(out)
    }

    /// Runs a saved task now and keeps the outcome in its history.
    /// `stamp` is the local date and time, `YYYY-MM-DD HH-MM`.
    pub async fn run_task(
        &self,
        id: &str,
        stamp: &str,
        scheduled: bool,
    ) -> Result<crate::tasks::TaskRun> {
        use std::io::BufWriter;
        let task = self.tasks.get(id)?;
        let started = std::time::Instant::now();
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let target = || -> Result<PathBuf> {
            let dir = PathBuf::from(task.folder.trim());
            std::fs::create_dir_all(&dir).with_context(|| {
                crate::trf!(
                    "Não deu para usar a pasta {}",
                    "Couldn't use the folder {}",
                    dir.display()
                )
            })?;
            Ok(dir.join(crate::tasks::file_name(&task.file_name, stamp)))
        };
        let outcome: Result<(String, Option<String>)> = async {
            if let Some(e) = &task.job.export {
                let path = target()?;
                let f = std::fs::File::create(&path).with_context(|| {
                    crate::trf!(
                        "Não deu para criar {}",
                        "Couldn't create {}",
                        path.display()
                    )
                })?;
                match self.export(e, BufWriter::new(f)).await {
                    Ok(rows) => Ok((
                        crate::trf!(
                            "{} exportadas",
                            "{} exported",
                            plural(
                                rows,
                                crate::i18n::tr("linha", "row"),
                                crate::i18n::tr("linhas", "rows")
                            )
                        ),
                        Some(path.display().to_string()),
                    )),
                    Err(err) => {
                        let _ = std::fs::remove_file(&path);
                        Err(err)
                    }
                }
            } else if let Some(b) = &task.job.backup {
                let path = target()?;
                let f = std::fs::File::create(&path).with_context(|| {
                    crate::trf!(
                        "Não deu para criar {}",
                        "Couldn't create {}",
                        path.display()
                    )
                })?;
                match self.dump(b, BufWriter::new(f)).await {
                    Ok(sum) => {
                        let mut m = format!(
                            "{} e {}",
                            plural(
                                sum.tables as u64,
                                crate::i18n::tr("tabela", "table"),
                                crate::i18n::tr("tabelas", "tables")
                            ),
                            plural(
                                sum.rows,
                                crate::i18n::tr("linha", "row"),
                                crate::i18n::tr("linhas", "rows")
                            )
                        );
                        if !sum.notes.is_empty() {
                            m.push_str(&format!(
                                " ({})",
                                plural(
                                    sum.notes.len() as u64,
                                    crate::i18n::tr("aviso", "warning"),
                                    crate::i18n::tr("avisos", "warnings")
                                )
                            ));
                        }
                        Ok((m, Some(path.display().to_string())))
                    }
                    Err(err) => {
                        let _ = std::fs::remove_file(&path);
                        Err(err)
                    }
                }
            } else if let Some(c) = &task.job.copy {
                let mut c = c.clone();
                c.dry_run = false;
                let results = self.copy_tables(&c).await?;
                let failed: Vec<_> = results
                    .iter()
                    .filter(|r| r.result.error.is_some())
                    .collect();
                let rows: u64 = results.iter().map(|r| r.result.rows).sum();
                if let Some(first) = failed.first() {
                    Err(anyhow!(
                        "{}",
                        crate::trf!(
                            "{} de {} não copiaram; {}: {}",
                            "{} of {} were not copied; {}: {}",
                            failed.len(),
                            plural(
                                results.len() as u64,
                                crate::i18n::tr("tabela", "table"),
                                crate::i18n::tr("tabelas", "tables")
                            ),
                            first.table,
                            first
                                .result
                                .error
                                .as_ref()
                                .map(|e| e.message.as_str())
                                .unwrap_or("")
                        )
                    ))
                } else {
                    Ok((
                        crate::trf!(
                            "{} e {} copiadas",
                            "{} and {} copied",
                            plural(
                                results.len() as u64,
                                crate::i18n::tr("tabela", "table"),
                                crate::i18n::tr("tabelas", "tables")
                            ),
                            plural(
                                rows,
                                crate::i18n::tr("linha", "row"),
                                crate::i18n::tr("linhas", "rows")
                            )
                        ),
                        None,
                    ))
                }
            } else {
                Err(anyhow!(
                    "{}",
                    crate::trf!("Tarefa sem ação", "Task without an action")
                ))
            }
        }
        .await;
        let ms = started.elapsed().as_millis() as u64;
        let run = match outcome {
            Ok((message, file)) => crate::tasks::TaskRun {
                at,
                ms,
                ok: true,
                message,
                file,
                scheduled,
            },
            Err(e) => crate::tasks::TaskRun {
                at,
                ms,
                ok: false,
                message: format!("{e:#}"),
                file: None,
                scheduled,
            },
        };
        self.tasks.record(id, run.clone())?;
        Ok(run)
    }

    // ------------------------------------------------------------ dispatch

    /// Takes care of saving a connection's password as asked.
    fn save_connection(&self, mut cfg: ConnectionConfig) -> Result<SavedConnection> {
        let mut list = self.load();
        if cfg.id.is_empty() {
            cfg.id = uuid::Uuid::new_v4().to_string();
        }
        let previous = list.iter().find(|c| c.id == cfg.id).cloned();
        // An empty password field keeps the saved one.
        if cfg.password.as_deref().unwrap_or("").is_empty() {
            cfg.password = previous.as_ref().and_then(|p| p.password.clone());
        }
        self.fill_ssh_secrets(&mut cfg, previous.as_ref());
        // A key learned for one SSH server says nothing about another.
        let before = previous.as_ref().and_then(|p| p.ssh.as_ref());
        if let Some(ssh) = cfg.ssh.as_mut() {
            if before.is_none_or(|b| b.host != ssh.host || b.port != ssh.port) {
                ssh.host_key = None;
            }
        }
        if !cfg.save_password {
            if let Some(p) = cfg.password.take().filter(|p| !p.is_empty()) {
                self.typed_passwords
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), p);
            }
            if let Some(ssh) = cfg.ssh.as_mut() {
                let secrets = SshSecrets {
                    password: ssh.password.take(),
                    passphrase: ssh.passphrase.take(),
                };
                self.typed_ssh
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), secrets);
            }
        }
        if let Some(i) = list.iter().position(|c| c.id == cfg.id) {
            list[i] = cfg.clone();
        } else {
            list.push(cfg.clone());
        }
        self.save_all(&list)?;
        Ok(Self::public(&cfg))
    }

    async fn test_connection(&self, mut cfg: ConnectionConfig) -> Result<ServerInfo> {
        if cfg.password.as_deref().unwrap_or("").is_empty() && !cfg.id.is_empty() {
            cfg.password = self
                .find(&cfg.id)
                .ok()
                .and_then(|c| c.password)
                .or_else(|| self.typed_passwords.lock().unwrap().get(&cfg.id).cloned());
        }
        let saved = self.find(&cfg.id).ok();
        self.fill_ssh_secrets(&mut cfg, saved.as_ref());
        let (pool, _tunnel) = self.connect(&cfg).await?;
        let info = pool.server_info().await;
        pool.close().await;
        info
    }

    fn forget_session(&self, a: &SessionArg) {
        let key = format!("{}\u{1}{}", a.id, a.session);
        self.backends.lock().unwrap().remove(&key);
        self.session_schema.lock().unwrap().remove(&key);
        self.in_transaction.lock().unwrap().remove(&key);
    }
}

/// Declares every RPC method once. The same list makes `Service::call`, which
/// parses the parameters into `$P` and returns a `$R`, and `rpc_typescript`,
/// which writes those two types per method for the frontend (rpc.ts). So the
/// frontend can only call methods that exist, with the parameters they take.
macro_rules! rpc_methods {
    ($( $name:literal => |$svc:ident, $arg:ident : $P:ty| -> $R:ty $body:block )*) => {
        impl Service {
            /// The single entry point of the desktop app and the web server.
            pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
                match method {
                    $( $name => {
                        let $svc = self;
                        let $arg: $P = parse(params)?;
                        let out: $R = $body;
                        Ok(serde_json::to_value(out)?)
                    } )*
                    other => Err(anyhow!("{}", crate::trf!("método desconhecido: {other}", "unknown method: {other}"))),
                }
            }
        }

        /// `export interface RpcMethods { method: { params; result } }` with
        /// the types `call` really uses.
        pub fn rpc_typescript() -> String {
            let cfg = ts_rs::Config::from_env();
            let methods: Vec<(&str, String, String)> = vec![
                $( ($name, <$P as TS>::name(&cfg), <$R as TS>::name(&cfg)), )*
            ];
            render_rpc(&methods)
        }
    };
}

rpc_methods! {
    "listConnections" => |s, _a: NoArgs| -> Vec<SavedConnection> {
        s.load().iter().map(Service::public).collect()
    }
    "secretStorage" => |s, _a: NoArgs| -> SecretStorage {
        s.secret_storage()
    }
    "saveConnection" => |s, cfg: ConnectionConfig| -> SavedConnection {
        s.save_connection(cfg)?
    }
    "aiStatus" => |s, _a: NoArgs| -> crate::ai::AiStatus {
        crate::ai::status(s.ai.config()).await
    }
    "saveAiConfig" => |s, a: crate::ai::AiConfig| -> crate::ai::AiStatus {
        s.ai.set_config(a)?;
        crate::ai::status(s.ai.config()).await
    }
    "aiKnowledge" => |s, a: IdArg| -> crate::ai::Knowledge {
        s.ai.knowledge(&a.id)
    }
    "saveAiKnowledge" => |s, a: AiKnowledgeArg| -> crate::ai::Knowledge {
        s.find(&a.id)?;
        s.ai.set_knowledge(&a.id, a.knowledge)?
    }
    "aiAsk" => |s, a: AiAskArg| -> AiStarted {
        s.ai_ask(a).await?
    }
    "aiPoll" => |s, a: AiPollArg| -> crate::ai::AiPoll {
        let job = s.ai_job(&a.job_id)?;
        let j = job.lock().unwrap();
        crate::ai::poll(&j, a.from)
    }
    "aiCancel" => |s, a: AiJobArg| -> () {
        if let Ok(job) = s.ai_job(&a.job_id) {
            job.lock().unwrap().cancel();
        }
    }
    "deleteConnection" => |s, a: IdArg| -> () {
        s.close(&a.id).await;
        let list: Vec<_> = s.load().into_iter().filter(|c| c.id != a.id).collect();
        s.save_all(&list)?;
        s.scripts.forget_connection(&a.id)?;
        s.tasks.forget_connection(&a.id)?;
        s.ai.forget_connection(&a.id);
    }
    "listScripts" => |s, _a: NoArgs| -> Vec<ScriptInfo> {
        s.scripts.list()?
    }
    "readScript" => |s, a: ScriptPathArg| -> String {
        s.scripts.read(&a.path)?
    }
    "saveScript" => |s, a: SaveScriptArg| -> ScriptInfo {
        s.scripts.save(&a.path, &a.text, a.conn_id.as_deref())?
    }
    "createScript" => |s, a: IdArg| -> ScriptInfo {
        let folder = s.find(&a.id).map(|c| c.name).unwrap_or_else(|_| "Scripts".into());
        s.scripts.create(&a.id, &folder)?
    }
    "renameScript" => |s, a: RenameScriptArg| -> ScriptInfo {
        s.scripts.rename(&a.from, &a.to)?
    }
    "deleteScript" => |s, a: ScriptPathArg| -> () {
        s.scripts.delete(&a.path)?
    }
    "setScriptMeta" => |s, a: ScriptMetaArg| -> ScriptInfo {
        s.scripts.set_meta(&a.path, a.favorite, a.conn_id.as_deref())?
    }
    "scriptsFolder" => |s, _a: NoArgs| -> String {
        s.scripts.root().display().to_string()
    }
    "listFavorites" => |s, _a: NoArgs| -> Vec<Favorite> {
        s.scripts.favorites()
    }
    "setFavorite" => |s, a: SetFavoriteArg| -> Vec<Favorite> {
        s.scripts.set_favorite(a.favorite, a.on)?
    }
    "testConnection" => |s, cfg: ConnectionConfig| -> ServerInfo {
        s.test_connection(cfg).await?
    }
    "connect" => |s, a: IdArg| -> ServerInfo {
        s.open(&a.id, a.password).await?
    }
    "disconnect" => |s, a: IdArg| -> () {
        s.close(&a.id).await;
    }
    "schemas" => |s, a: IdArg| -> Vec<SchemaInfo> {
        s.pool(&a.id).await?.pool.schemas().await?
    }
    "objects" => |s, a: SchemaArg| -> Vec<ObjectInfo> {
        s.pool(&a.id).await?.pool.objects(&a.schema).await?
    }
    "table" => |s, a: SchemaArg| -> TableDetails {
        let name = a.name.context("name")?;
        s.pool(&a.id).await?.pool.table_details(&a.schema, &name).await?
    }
    "completion" => |s, a: SchemaArg| -> BTreeMap<String, Vec<String>> {
        s.pool(&a.id).await?.pool.completion(&a.schema).await?.into_iter().collect()
    }
    "split" => |_s, a: SplitArg| -> Vec<split::Statement> {
        split::split(&a.sql, a.dialect)
    }
    "onlyReads" => |_s, a: SplitArg| -> bool {
        let list = split::split(&a.sql, a.dialect);
        !list.is_empty() && list.iter().all(|s| driver::only_reads(&s.text, a.dialect))
    }
    "query" => |s, a: QueryArg| -> QueryResult {
        s.query(a).await?
    }
    "endTransaction" => |s, a: EndTransactionArg| -> () {
        s.end_transaction(&a).await?;
    }
    "saveChanges" => |s, a: SaveChangesArg| -> SaveResult {
        s.save_changes(a).await?
    }
    "tableDesign" => |s, a: SchemaArg| -> design::TableDesign {
        let name = a.name.context("name")?;
        let open = s.pool(&a.id).await?;
        let t = open.pool.table_details(&a.schema, &name).await?;
        design::from_details(&t, open.pool.dialect())
    }
    "designTable" => |s, a: DesignArg| -> design::DesignResult {
        s.design_table(a).await?
    }
    "erModel" => |s, a: ErArg| -> crate::er::ErModel {
        let open = s.pool(&a.id).await?;
        crate::er::model(&open.pool, &a.schema, a.views).await?
    }
    "serverStats" => |s, a: IdArg| -> crate::admin::ServerStats {
        let open = s.pool(&a.id).await?;
        crate::admin::server_stats(&open.pool).await.map_err(plain_error)?
    }
    "searchNames" => |s, a: SearchNamesArg| -> crate::search::NameResult {
        let open = s.pool(&a.id).await?;
        crate::search::names(&open.pool, &a.text, &a.schemas, a.system).await.map_err(plain_error)?
    }
    "searchTable" => |s, a: SearchTableArg| -> crate::search::DataHit {
        let open = s.pool(&a.id).await?;
        crate::search::in_table(&open.pool, &a.schema, &a.table, &a.text, a.limit.unwrap_or(1000)).await
    }
    "users" => |s, a: IdArg| -> crate::admin::UserList {
        let open = s.pool(&a.id).await?;
        crate::admin::users(&open.pool).await.map_err(plain_error)?
    }
    "userPrivileges" => |s, a: UserArg| -> Vec<crate::admin::Privilege> {
        let open = s.pool(&a.id).await?;
        crate::admin::privileges(&open.pool, &a.name, a.host.as_deref()).await.map_err(plain_error)?
    }
    "changeUser" => |s, a: ChangeUserArg| -> crate::admin::UserChangeResult {
        let open = s.pool(&a.id).await?;
        if open.config.read_only && !a.dry_run {
            return Err(anyhow!("{}", crate::trf!("Conexão somente leitura: nada foi mudado.", "Read-only connection: nothing was changed.")));
        }
        crate::admin::change_user(&open.pool, &a.change, a.dry_run).await.map_err(plain_error)?
    }
    "csvPreview" => |s, a: CsvPreviewArg| -> transfer::CsvPreview {
        let d = s.pool(&a.id).await?.pool.dialect();
        transfer::preview(&a.text, &a.options, d, 50).map_err(|e| anyhow!(e))?
    }
    "convertImport" => |_s, a: ConvertImportArg| -> crate::import_formats::Converted {
        use crate::import_formats::{from_excel, from_json, SourceFormat};
        match a.format {
            SourceFormat::Json => from_json(a.text.as_deref().unwrap_or("")),
            SourceFormat::Excel => {
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(a.base64.as_deref().unwrap_or(""))
                    .map_err(|e| anyhow!("{}", crate::trf!("Arquivo inválido: {e}", "Invalid file: {e}")))?;
                from_excel(&bytes, a.sheet.as_deref())
            }
        }
        .map_err(|e| anyhow!(e))?
    }
    "importCsv" => |s, a: transfer::ImportArg| -> transfer::TransferResult {
        let open = s.pool(&a.id).await?;
        if open.config.read_only && !a.dry_run {
            return Err(anyhow!("{}", crate::trf!("Conexão somente leitura: nada foi importado.", "Read-only connection: nothing was imported.")));
        }
        transfer::import_csv(&open.pool, &a).await?
    }
    "copyTables" => |s, a: transfer::CopyArg| -> Vec<transfer::CopyTableResult> {
        s.copy_tables(&a).await?
    }
    "compareSchemas" => |s, a: crate::compare::CompareArg| -> crate::compare::SchemaDiff {
        let src = s.pool(&a.source_id).await?;
        let dst = s.pool(&a.target_id).await?;
        crate::compare::schemas(&src.pool, &a, &dst.pool).await.map_err(plain_error)?
    }
    "compareData" => |s, a: crate::compare::CompareArg| -> crate::compare::DataDiff {
        let src = s.pool(&a.source_id).await?;
        let dst = s.pool(&a.target_id).await?;
        crate::compare::data(&src.pool, &a, &dst.pool).await.map_err(plain_error)?
    }
    "debugSupport" => |s, a: IdArg| -> crate::debug::DebugSupport {
        crate::debug::support(&s.pool(&a.id).await?.pool).await?
    }
    "debugTargets" => |s, a: DebugTargetsArg| -> Vec<crate::debug::DebugTarget> {
        crate::debug::targets(&s.pool(&a.id).await?.pool, &a.schema, &a.name).await?
    }
    "debugStart" => |s, a: DebugStartArg| -> crate::debug::DebugState {
        let open = s.pool(&a.id).await?;
        if open.config.read_only {
            return Err(anyhow!("{}", crate::trf!("Conexão somente leitura: o depurador roda a função de verdade.", "Read-only connection: the debugger really runs the function.")));
        }
        let support = crate::debug::support(&open.pool).await?;
        if !support.ok {
            return Err(anyhow!("{}", support.missing.join(" ")));
        }
        let t = crate::debug::targets(&open.pool, &a.schema, &a.name)
            .await?
            .into_iter()
            .find(|t| t.oid == a.oid)
            .ok_or_else(|| anyhow!("{}", crate::trf!("Função não encontrada", "Function not found")))?;
        let call = crate::debug::call_sql(&a.schema, &t, &a.values)?;
        let mut d = crate::debug::Debugger::start(&open.pool, call, t.oid, a.keep).await.map_err(plain_error)?;
        let id = uuid::Uuid::new_v4().to_string();
        let state = if d.is_finished() { d.final_state(&id) } else { d.state(&id).await? };
        if !state.finished {
            s.debuggers.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(d)));
        }
        state
    }
    "debugStep" => |s, a: DebugStepArg| -> crate::debug::DebugState {
        let d = s.debugger(&a.debug_id)?;
        let st = d.lock().await.step(&a.debug_id, a.step).await?;
        if st.finished {
            s.debuggers.lock().unwrap().remove(&a.debug_id);
        }
        st
    }
    "debugBreakpoint" => |s, a: DebugBreakpointArg| -> Vec<i32> {
        let d = s.debugger(&a.debug_id)?;
        let r = d.lock().await.breakpoint(a.line, a.on).await?;
        r
    }
    "debugSetValue" => |s, a: DebugSetValueArg| -> crate::debug::DebugState {
        let d = s.debugger(&a.debug_id)?;
        let mut d = d.lock().await;
        d.set_value(&a.name, &a.value).await?;
        d.state(&a.debug_id).await?
    }
    "debugStop" => |s, a: DebugIdArg| -> () {
        let d = s.debuggers.lock().unwrap().remove(&a.debug_id);
        if let Some(d) = d {
            if let Ok(m) = Arc::try_unwrap(d) {
                m.into_inner().stop().await;
            }
        }
    }
    "listTasks" => |s, _a: NoArgs| -> Vec<crate::tasks::Task> {
        s.tasks.list()
    }
    "saveTask" => |s, t: crate::tasks::Task| -> crate::tasks::Task {
        s.tasks.save(t)?
    }
    "deleteTask" => |s, a: IdArg| -> () {
        s.tasks.delete(&a.id)?
    }
    "runTask" => |s, a: RunTaskArg| -> crate::tasks::TaskRun {
        s.run_task(&a.id, &a.stamp, a.scheduled).await?
    }
    "cancel" => |s, a: SessionArg| -> () {
        let key = format!("{}\u{1}{}", a.id, a.session);
        let backend = s.backends.lock().unwrap().get(&key).copied();
        let backend = backend.ok_or_else(|| anyhow!("{}", crate::trf!("Nada para cancelar", "Nothing to cancel")))?;
        s.pool(&a.id).await?.pool.cancel(backend).await?;
    }
    "closeSession" => |s, a: SessionArg| -> () {
        let key = format!("{}\u{1}{}", a.id, a.session);
        let session = s.sessions.lock().await.remove(&key);
        if s.in_transaction.lock().unwrap().contains(&key) {
            // Closing the tab drops what was not committed.
            if let Some(session) = session {
                let mut conn = session.lock().await;
                if conn.run_simple("ROLLBACK").await.is_err() {
                    conn.close_on_drop();
                }
            }
        }
        s.forget_session(&a);
    }
}

fn render_rpc(methods: &[(&str, String, String)]) -> String {
    let mut names: Vec<String> = vec![];
    for (_, p, r) in methods {
        for word in format!("{p} {r}").split(|c: char| !c.is_alphanumeric() && c != '_') {
            let builtin = matches!(word, "Array" | "Record" | "Partial");
            if word.starts_with(|c: char| c.is_ascii_uppercase())
                && !builtin
                && !names.iter().any(|n| n == word)
            {
                names.push(word.to_string());
            }
        }
    }
    names.sort();
    let mut out = String::from("// Gerado pelo Rust (crates/core/src/service.rs). Não edite: rode `cargo test -p sonda-core`.\n\n");
    for n in &names {
        out.push_str(&format!("import type {{ {n} }} from './{n}';\n"));
    }
    out.push_str("\nexport interface RpcMethods {\n");
    for (name, p, r) in methods {
        out.push_str(&format!("  {name}: {{ params: {p}; result: {r} }};\n"));
    }
    out.push_str("}\n");
    out
}

fn looks_broken(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("broken pipe")
        || m.contains("connection reset")
        || m.contains("connection closed")
        || m.contains("io error")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes rpc.ts next to the types ts-rs exports (`cargo test` runs it).
    #[test]
    fn export_rpc_typescript() {
        let dir = std::env::var("TS_RS_EXPORT_DIR").expect("TS_RS_EXPORT_DIR (.cargo/config.toml)");
        std::fs::create_dir_all(&dir).unwrap();
        let ts = rpc_typescript();
        assert!(ts.contains("  query: { params: QueryArg; result: QueryResult };"));
        assert!(ts.contains("import type { SavedConnection } from './SavedConnection';"));
        std::fs::write(std::path::Path::new(&dir).join("rpc.ts"), ts).unwrap();
    }

    #[tokio::test]
    async fn unknown_methods_and_bad_params_are_refused() {
        let s = Service::new(Some(std::env::temp_dir().join("sonda-rpc-test.json")));
        let e = s.call("nope", Value::Null).await.unwrap_err();
        assert!(e.to_string().contains("método desconhecido"));
        let e = s.call("schemas", serde_json::json!({})).await.unwrap_err();
        assert!(e.to_string().contains("parâmetros inválidos"));
    }
}
