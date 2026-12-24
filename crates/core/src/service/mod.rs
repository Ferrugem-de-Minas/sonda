//! The composition root and the single entry point (`Service::call`) shared
//! by the desktop app and the web server. It keeps the saved connections, the
//! open pools and the editor sessions, and hands the work to `application`.

mod args;
mod assistant;
mod connections;
mod files;
mod git;
mod jdbc;
mod native_backup;
mod query;
mod rpc;
mod safe_backup;

pub use args::*;
pub use rpc::rpc_typescript;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::application::{self as app, transfer};
use crate::domain::dbeaver::FoundConnection;
use crate::domain::design;
use crate::domain::edit::{self, SaveResult};
use crate::domain::export::ExportArg;
use crate::domain::model::*;
use crate::domain::sql::split::{self, Dialect};
use crate::domain::sql::statement;
use crate::infrastructure::claude_code as ai;
use crate::infrastructure::db::{self, Connection, Pool};
use crate::infrastructure::download::Progress;
use crate::infrastructure::export;
use crate::infrastructure::extensions::Extensions;
use crate::infrastructure::java::Java;
use crate::infrastructure::jdbc_drivers::JdbcDrivers;
use crate::infrastructure::persistence::connections_file::ConnectionsFile;
use crate::infrastructure::persistence::private_file::write_private;
use crate::infrastructure::persistence::scripts::{Favorite, ScriptInfo, Scripts};
use crate::infrastructure::persistence::tasks_file::Tasks;
use crate::infrastructure::tunnel::{self, Tunnel};
use crate::infrastructure::vault::{self, Vault};
use app::backup::DumpArg;
use app::ports::ExecOptions;
use app::table_edits::{DesignArg, SaveChangesArg};

struct Open {
    pool: Pool,
    config: ConnectionConfig,
    /// Kept alive as long as the pool; dropping one closes its forward. A
    /// joined connection has one per database that needs it.
    _tunnels: Vec<Tunnel>,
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

/// SSH and proxy secrets typed for this run only.
#[derive(Default, Clone)]
struct SshSecrets {
    password: Option<String>,
    passphrase: Option<String>,
    proxy: Option<String>,
}

pub struct Service {
    connections: ConnectionsFile,
    open: Mutex<HashMap<String, Arc<Open>>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Connection>>>>,
    backends: std::sync::Mutex<HashMap<String, i64>>,
    /// Schema each session was last switched to, so the switch runs only on change.
    session_schema: std::sync::Mutex<HashMap<String, String>>,
    /// Passwords typed for this run only (not saved).
    typed_passwords: std::sync::Mutex<HashMap<String, String>>,
    typed_ssh: std::sync::Mutex<HashMap<String, SshSecrets>>,
    typed_jdbc: std::sync::Mutex<HashMap<String, BTreeMap<String, String>>>,
    java: Java,
    drivers: JdbcDrivers,
    progress: Progress,
    /// Where the downloaded drivers and Java are.
    data: PathBuf,
    /// Where saved passwords are kept.
    vault: Vault,
    /// Saved scripts and favourite objects.
    scripts: Scripts,
    /// Made by other people.
    extensions: Extensions,
    /// Assistant settings and each connection's knowledge.
    ai: ai::Store,
    /// Saved exports, backups and copies.
    tasks: Tasks,
    /// PL/pgSQL debugging runs, by id.
    debuggers: std::sync::Mutex<HashMap<String, Arc<Mutex<app::debug::Debugger>>>>,
    /// Sessions with a transaction open (manual commit).
    in_transaction: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Every connection opens read-only (the assistant's database server).
    force_read_only: bool,
    /// `pg_dump` and the like running now, by id.
    safe_jobs: std::sync::Mutex<HashMap<String, Arc<safe_backup::SafeJob>>>,
    backups: crate::infrastructure::persistence::backups_file::Backups,
    native_jobs:
        std::sync::Mutex<HashMap<String, Arc<crate::infrastructure::native_backup::NativeJob>>>,
    /// Assistant conversations running now, by id.
    ai_jobs: std::sync::Mutex<HashMap<String, Arc<std::sync::Mutex<ai::Job>>>>,
    /// How to start the database server the assistant uses: the program and
    /// the arguments before the connection id.
    mcp_command: Option<(PathBuf, Vec<String>)>,
}

impl Service {
    pub fn new(store: Option<PathBuf>) -> Self {
        // Downloads are kept apart from the settings, which people back up.
        let data = match &store {
            Some(s) => s.parent().map(|p| p.join("jdbc")).unwrap_or_default(),
            None => dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("sonda")
                .join("jdbc"),
        };
        let store = store.unwrap_or_else(|| {
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("sonda")
                .join("connections.json")
        });
        let dir = store.parent().unwrap_or(std::path::Path::new("."));
        let scripts = Scripts::new(dir);
        let extensions = Extensions::new(dir);
        let tasks = Tasks::new(dir);
        let backups = crate::infrastructure::persistence::backups_file::Backups::new(dir);
        let ai = ai::Store::new(dir);
        let progress = Progress::default();
        let drivers = JdbcDrivers::new(dir, &data, progress.clone());
        let java = Java::new(data.join("java"), progress.clone());
        Self {
            java,
            drivers,
            progress,
            data,
            typed_jdbc: Default::default(),
            connections: ConnectionsFile::new(store),
            scripts,
            extensions,
            tasks,
            ai,
            debuggers: Default::default(),
            open: Mutex::default(),
            sessions: Mutex::default(),
            backends: Default::default(),
            session_schema: Default::default(),
            typed_passwords: Default::default(),
            typed_ssh: Default::default(),
            vault: Vault::file(),
            in_transaction: Default::default(),
            force_read_only: false,
            safe_jobs: Default::default(),
            backups,
            native_jobs: Default::default(),
            ai_jobs: Default::default(),
            mcp_command: None,
        }
    }

    /// The connections file.
    pub fn store_path(&self) -> &std::path::Path {
        self.connections.path()
    }

    /// Opens every connection read-only, whatever its settings say.
    pub fn read_only_everywhere(mut self) -> Self {
        self.force_read_only = true;
        self
    }

    /// The folder of what came in the installer, Trevo for now.
    pub fn with_bundled(mut self, folder: &std::path::Path) -> Self {
        self.drivers.with_bundled(folder);
        self
    }

    /// How to start the assistant's database server: `program args… <id>`.
    pub fn with_mcp_command(mut self, program: PathBuf, args: Vec<String>) -> Self {
        self.mcp_command = Some((program, args));
        self
    }

    /// Keeps saved passwords in `vault` instead of the connections file, and
    /// moves there any the file still holds.
    pub fn with_vault(mut self, vault: Vault) -> Self {
        self.vault = vault;
        if self.vault.uses_keychain() {
            let raw = self.read_file();
            if raw
                .iter()
                .any(|c| !vault::Secrets::take(&mut c.clone()).is_empty())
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

    fn debugger(&self, id: &str) -> Result<Arc<Mutex<app::debug::Debugger>>> {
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
}
