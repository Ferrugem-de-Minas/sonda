//! Parameters and results of the RPC methods.

use super::*;

/// A folder of this computer or the address of a Git repository.
#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct InstallExtensionArg {
    pub source: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EnableExtensionArg {
    pub id: String,
    pub on: bool,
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
    pub step: app::debug::DebugStep,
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
    pub format: crate::infrastructure::import_formats::SourceFormat,
    /// JSON text.
    pub text: Option<String>,
    /// Spreadsheet bytes, in base64.
    pub base64: Option<String>,
    pub sheet: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SheetUploadArg {
    /// What the first piece answered; without it, a new file starts.
    pub id: Option<String>,
    /// The next piece of the file.
    pub base64: String,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SheetPrepareArg {
    pub id: String,
    /// The name of the file: its extension says how to read it.
    pub name: String,
    pub sheet: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SheetRowsArg {
    pub id: String,
    pub width: usize,
    /// Zero, and then the `next` of the block before.
    #[ts(type = "number")]
    pub from: u64,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SheetCloseArg {
    pub id: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AiProgramArg {
    pub prompt: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SheetsConnectionArg {
    /// The project where it is created.
    pub project: String,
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

// ------------------------------------------------------------ RPC types

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DbeaverArg {
    /// A folder of DBeaver, or its `data-sources.json`; none looks in the
    /// usual places.
    pub folder: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ImportDbeaverArg {
    pub folder: Option<String>,
    /// Ids in DBeaver.
    pub ids: Vec<String>,
    pub passwords: bool,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DriverClassesArg {
    /// Files of the driver, on this computer.
    pub jars: Vec<String>,
}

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
pub struct StatsArg {
    pub id: String,
    /// Only what changes all the time: no sizes and no settings.
    #[serde(default)]
    #[ts(optional, as = "Option<bool>")]
    pub live: bool,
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
    pub change: app::users::UserChange,
    #[serde(default)]
    pub dry_run: bool,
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
    #[ts(as = "Option<crate::domain::csv::CsvOptions>", optional)]
    pub options: crate::domain::csv::CsvOptions,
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
    /// Draw a page for queries the person wrote: no tools, so nothing is read from the database.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub page_only: bool,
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
    pub knowledge: ai::Knowledge,
}
