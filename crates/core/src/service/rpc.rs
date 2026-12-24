//! The single entry point (`Service::call`) and the method list the
//! frontend's types are written from.

use super::git::*;
use super::native_backup::{NativeJobArg, NativeStarted, NativeTools, NativeToolsArg};
use super::safe_backup::*;
use super::*;
use crate::domain::extension::Extension;
use crate::domain::git::{GitCommit, GitStatus};
use crate::domain::native_backup::{NativeBackupArg, NativeRestoreArg};
use crate::infrastructure::native_backup::NativeProgress;
use crate::infrastructure::sheet_file;

/// The server's own message, without sqlx's wrapper repeating it.
pub(super) fn plain_error(e: anyhow::Error) -> anyhow::Error {
    if let Some(sqlx::Error::Database(d)) = e.downcast_ref::<sqlx::Error>() {
        return anyhow!("{}", d.message());
    }
    e
}

/// Work on a file, away from the threads that answer the rest.
async fn apart<T: Send + 'static>(
    f: impl FnOnce() -> std::result::Result<T, String> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await?
        .map_err(|e| anyhow!(e))
}

fn parse<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| {
        anyhow!(
            "{}",
            crate::trf!("parâmetros inválidos: {e}", "invalid parameters: {e}")
        )
    })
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
                        // On the heap: together, the methods don't fit the stack of a thread.
                        let run: futures::future::BoxFuture<'_, Result<$R>> = Box::pin(async move { Ok($body) });
                        Ok(serde_json::to_value(run.await?)?)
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
    "jdbcStatus" => |s, _a: NoArgs| -> jdbc::JdbcStatus {
        s.jdbc_status().await?
    }
    "installDriver" => |s, a: IdArg| -> () {
        s.install_driver(&a.id).await?
    }
    "downloadProgress" => |s, a: IdArg| -> Option<jdbc::DownloadProgress> {
        s.download_progress(&a.id)
    }
    "saveDriver" => |s, d: crate::domain::jdbc::JdbcDriver| -> crate::domain::jdbc::JdbcDriver {
        s.drivers.save(d)?
    }
    "deleteDriver" => |s, a: IdArg| -> () {
        s.drivers.delete(&a.id)?
    }
    "removeDriverFiles" => |s, a: IdArg| -> () {
        s.drivers.remove_files(&s.drivers.get(&a.id)?)?
    }
    "dbeaverConnections" => |s, a: DbeaverArg| -> Vec<FoundConnection> {
        s.dbeaver_connections(a.folder.as_deref())?
    }
    "importDbeaver" => |s, a: ImportDbeaverArg| -> Vec<SavedConnection> {
        s.import_dbeaver(&a)?
    }
    "driverClasses" => |s, a: DriverClassesArg| -> Vec<String> {
        s.driver_classes(&a.jars).await?
    }
    "driverProperties" => |s, a: IdArg| -> Vec<jdbc::DriverProperty> {
        s.driver_properties(&a.id).await?
    }
    "secretStorage" => |s, _a: NoArgs| -> SecretStorage {
        s.secret_storage()
    }
    "saveConnection" => |s, cfg: ConnectionConfig| -> SavedConnection {
        s.save_connection(cfg)?
    }
    "aiStatus" => |s, _a: NoArgs| -> ai::AiStatus {
        ai::status(s.ai.config()).await
    }
    "saveAiConfig" => |s, a: ai::AiConfig| -> ai::AiStatus {
        s.ai.set_config(a)?;
        ai::status(s.ai.config()).await
    }
    "aiKnowledge" => |s, a: IdArg| -> ai::Knowledge {
        s.ai.knowledge(&a.id)
    }
    "saveAiKnowledge" => |s, a: AiKnowledgeArg| -> ai::Knowledge {
        s.find(&a.id)?;
        s.ai.set_knowledge(&a.id, a.knowledge)?
    }
    "aiAsk" => |s, a: AiAskArg| -> AiStarted {
        s.ai_ask(a).await?
    }
    // Writes the program that reads a file: no tools, no database.
    "aiProgram" => |s, a: AiProgramArg| -> AiStarted {
        s.ai_program(a.prompt)?
    }
    "aiPoll" => |s, a: AiPollArg| -> ai::AiPoll {
        let job = s.ai_job(&a.job_id)?;
        let j = job.lock().unwrap();
        ai::poll(&j, a.from)
    }
    "nativeTools" => |s, a: NativeToolsArg| -> NativeTools {
        s.native_tools(&a).await?
    }
    "nativeBackup" => |s, a: NativeBackupArg| -> NativeStarted {
        s.native_backup(a).await?
    }
    "nativeRestore" => |s, a: NativeRestoreArg| -> NativeStarted {
        s.native_restore(a).await?
    }
    "nativeProgress" => |s, a: NativeJobArg| -> NativeProgress {
        s.native_progress(&a.job_id)?
    }
    "nativeCancel" => |s, a: NativeJobArg| -> () {
        if let Ok(job) = s.native_job(&a.job_id) {
            job.cancel();
        }
    }
    "safePlan" => |s, a: SafePlanArg| -> SafePlan {
        s.safe_plan(&a).await?
    }
    "safeBackup" => |s, a: SafeBackupArg| -> NativeStarted {
        s.safe_backup(a).await?
    }
    "safeCheck" => |s, a: SafeCheckArg| -> SafeCheck {
        s.safe_check(&a).await?
    }
    "safeRestore" => |s, a: SafeRestoreArg| -> NativeStarted {
        s.safe_restore(a).await?
    }
    "safeProgress" => |s, a: NativeJobArg| -> SafeProgress {
        s.safe_progress(&a.job_id)?
    }
    "safeCancel" => |s, a: NativeJobArg| -> () {
        s.safe_cancel(&a.job_id)
    }
    "safeOpen" => |s, a: SafeRestoredArg| -> SavedConnection {
        s.safe_open(&a).await?
    }
    "safeSwap" => |s, a: SafeSwapArg| -> () {
        s.safe_swap(&a).await?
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
        let (project, folder) = s.find(&a.id).map(|c| (c.project, c.name)).unwrap_or_else(|_| (String::new(), "Scripts".into()));
        s.scripts.create(&a.id, &project, &folder)?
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
    "gitStatus" => |s, a: GitArg| -> GitStatus {
        s.git_status(&a.project).await?
    }
    "gitStart" => |s, a: GitStartArg| -> () {
        s.git_start(&a).await?;
    }
    "gitCommit" => |s, a: GitCommitArg| -> () {
        s.git_commit(&a).await?;
    }
    "gitDiscard" => |s, a: GitPathsArg| -> () {
        s.git_discard(&a).await?;
    }
    "gitLog" => |s, a: GitLogArg| -> Vec<GitCommit> {
        s.git_log(&a).await?
    }
    "gitDiff" => |s, a: GitDiffArg| -> GitTexts {
        s.git_diff(&a).await?
    }
    "gitSetup" => |s, a: GitSetupArg| -> () {
        s.git_setup(&a).await?;
    }
    "gitSync" => |s, a: GitSyncArg| -> () {
        s.git_repo(&a.project)?.sync(a.what, a.prefer).await?;
    }
    "gitBranches" => |s, a: GitArg| -> Vec<String> {
        s.git_repo(&a.project)?.branches().await?
    }
    "gitSwitch" => |s, a: GitBranchArg| -> () {
        s.git_switch(&a).await?;
    }
    "listExtensions" => |s, _a: NoArgs| -> Vec<Extension> {
        s.extensions.list()
    }
    "installExtension" => |s, a: InstallExtensionArg| -> Extension {
        s.extensions.install(&a.source).await?
    }
    "enableExtension" => |s, a: EnableExtensionArg| -> Extension {
        s.extensions.enable(&a.id, a.on)?
    }
    "removeExtension" => |s, a: IdArg| -> () {
        s.extensions.remove(&a.id)?;
    }
    "extensionCode" => |s, a: IdArg| -> String {
        s.extensions.code(&a.id)?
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
        !list.is_empty() && list.iter().all(|s| statement::only_reads(&s.text, a.dialect))
    }
    "wipes" => |_s, a: SplitArg| -> Vec<String> {
        // What these statements reach from end to end.
        let mut names: Vec<String> = vec![];
        for s in split::split(&a.sql, a.dialect) {
            names.extend(statement::wipes(&s.text, a.dialect).filter(|n| !names.contains(n)));
        }
        names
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
    "erModel" => |s, a: ErArg| -> app::er::ErModel {
        let open = s.pool(&a.id).await?;
        app::er::model(&open.pool, &a.schema, a.views).await?
    }
    "serverStats" => |s, a: StatsArg| -> app::server_stats::ServerStats {
        let open = s.pool(&a.id).await?;
        app::server_stats::server_stats(&open.pool, a.live).await.map_err(plain_error)?
    }
    "searchNames" => |s, a: SearchNamesArg| -> app::search::NameResult {
        let open = s.pool(&a.id).await?;
        app::search::names(&open.pool, &a.text, &a.schemas, a.system).await.map_err(plain_error)?
    }
    "searchTable" => |s, a: SearchTableArg| -> app::search::DataHit {
        let open = s.pool(&a.id).await?;
        app::search::in_table(&open.pool, &a.schema, &a.table, &a.text, a.limit.unwrap_or(1000)).await
    }
    "users" => |s, a: IdArg| -> app::users::UserList {
        let open = s.pool(&a.id).await?;
        app::users::users(&open.pool).await.map_err(plain_error)?
    }
    "userPrivileges" => |s, a: UserArg| -> Vec<app::users::Privilege> {
        let open = s.pool(&a.id).await?;
        app::users::privileges(&open.pool, &a.name, a.host.as_deref()).await.map_err(plain_error)?
    }
    "changeUser" => |s, a: ChangeUserArg| -> app::users::UserChangeResult {
        let open = s.pool(&a.id).await?;
        if open.config.read_only && !a.dry_run {
            return Err(anyhow!("{}", crate::trf!("Conexão somente leitura: nada foi mudado.", "Read-only connection: nothing was changed.")));
        }
        app::users::change_user(&open.pool, &a.change, a.dry_run).await.map_err(plain_error)?
    }
    "csvPreview" => |s, a: CsvPreviewArg| -> crate::domain::csv::CsvPreview {
        let d = s.pool(&a.id).await?.pool.dialect();
        crate::domain::csv::preview(&a.text, &a.options, d, 50).map_err(|e| anyhow!(e))?
    }
    "convertImport" => |_s, a: ConvertImportArg| -> crate::infrastructure::import_formats::Converted {
        use crate::infrastructure::import_formats::{from_excel, from_json, SourceFormat};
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
    // A spreadsheet goes to the disk in pieces and comes back in blocks: it is never whole in the memory.
    "sheetUpload" => |s, a: SheetUploadArg| -> String {
        let dir = s.data_dir().to_path_buf();
        apart(move || sheet_file::upload(&dir, a.id.as_deref(), &a.base64)).await?
    }
    "sheetPrepare" => |s, a: SheetPrepareArg| -> sheet_file::SheetInfo {
        let dir = s.data_dir().to_path_buf();
        apart(move || sheet_file::prepare(&dir, &a.id, &a.name, a.sheet.as_deref())).await?
    }
    "sheetRows" => |s, a: SheetRowsArg| -> sheet_file::SheetBlock {
        let dir = s.data_dir().to_path_buf();
        apart(move || sheet_file::rows(&dir, &a.id, a.width, a.from)).await?
    }
    "sheetClose" => |s, a: SheetCloseArg| -> () {
        sheet_file::close(s.data_dir(), &a.id).map_err(|e| anyhow!(e))?
    }
    // Where the files prepared by Claude are kept as tables.
    "sheetsConnection" => |s, a: SheetsConnectionArg| -> SavedConnection {
        s.sheets_connection(&a.project)?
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
    "compareSchemas" => |s, a: app::compare::CompareArg| -> app::compare::SchemaDiff {
        let src = s.pool(&a.source_id).await?;
        let dst = s.pool(&a.target_id).await?;
        app::compare::schemas(&src.pool, &a, &dst.pool).await.map_err(plain_error)?
    }
    "compareData" => |s, a: app::compare::CompareArg| -> app::compare::DataDiff {
        let src = s.pool(&a.source_id).await?;
        let dst = s.pool(&a.target_id).await?;
        app::compare::data(&src.pool, &a, &dst.pool).await.map_err(plain_error)?
    }
    "debugSupport" => |s, a: IdArg| -> app::debug::DebugSupport {
        app::debug::support(&s.pool(&a.id).await?.pool).await?
    }
    "debugTargets" => |s, a: DebugTargetsArg| -> Vec<app::debug::DebugTarget> {
        app::debug::targets(&s.pool(&a.id).await?.pool, &a.schema, &a.name).await?
    }
    "debugStart" => |s, a: DebugStartArg| -> app::debug::DebugState {
        let open = s.pool(&a.id).await?;
        if open.config.read_only {
            return Err(anyhow!("{}", crate::trf!("Conexão somente leitura: o depurador roda a função de verdade.", "Read-only connection: the debugger really runs the function.")));
        }
        let support = app::debug::support(&open.pool).await?;
        if !support.ok {
            return Err(anyhow!("{}", support.missing.join(" ")));
        }
        let t = app::debug::targets(&open.pool, &a.schema, &a.name)
            .await?
            .into_iter()
            .find(|t| t.oid == a.oid)
            .ok_or_else(|| anyhow!("{}", crate::trf!("Função não encontrada", "Function not found")))?;
        let call = app::debug::call_sql(&a.schema, &t, &a.values)?;
        let mut d = app::debug::Debugger::start(&open.pool, call, t.oid, a.keep).await.map_err(plain_error)?;
        let id = uuid::Uuid::new_v4().to_string();
        let state = if d.is_finished() { d.final_state(&id) } else { d.state(&id).await? };
        if !state.finished {
            s.debuggers.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(d)));
        }
        state
    }
    "debugStep" => |s, a: DebugStepArg| -> app::debug::DebugState {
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
    "debugSetValue" => |s, a: DebugSetValueArg| -> app::debug::DebugState {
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
    "listTasks" => |s, _a: NoArgs| -> Vec<app::tasks::Task> {
        s.tasks.list()
    }
    "saveTask" => |s, t: app::tasks::Task| -> app::tasks::Task {
        s.tasks.save(t)?
    }
    "deleteTask" => |s, a: IdArg| -> () {
        s.tasks.delete(&a.id)?
    }
    "runTask" => |s, a: RunTaskArg| -> app::tasks::TaskRun {
        s.run_task(&a.id, &a.stamp, a.scheduled).await?
    }
    "keepAlive" => |s, a: IdArg| -> () {
        s.keep_alive(&a.id).await?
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
    let mut out = String::from("// Gerado pelo Rust (crates/core/src/service/rpc.rs). Não edite: rode `cargo test -p sonda-core`.\n\n");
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
