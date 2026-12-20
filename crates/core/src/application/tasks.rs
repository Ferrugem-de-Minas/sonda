//! Saved tasks: an export, a backup or a copy between connections, kept with
//! its settings so it can run again with one click, or by itself every so
//! often while the app is open (DBeaver: Database Tasks).

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::application::backup::DumpArg;
use crate::application::transfer::CopyArg;
use crate::domain::export::ExportArg;

/// What the task does; exactly one is set.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskJob {
    pub export: Option<ExportArg>,
    pub backup: Option<DumpArg>,
    pub copy: Option<CopyArg>,
}

impl TaskJob {
    pub fn conn_ids(&self) -> Vec<&str> {
        let mut v = vec![];
        if let Some(e) = &self.export {
            v.push(e.id.as_str());
        }
        if let Some(b) = &self.backup {
            v.push(b.id.as_str());
        }
        if let Some(c) = &self.copy {
            v.push(c.source_id.as_str());
            v.push(c.target_id.as_str());
        }
        v
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub at: u64,
    #[ts(type = "number")]
    pub ms: u64,
    pub ok: bool,
    pub message: String,
    /// The file written, for exports and backups.
    pub file: Option<String>,
    /// Started by the schedule, not by a click.
    #[serde(default)]
    pub scheduled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub name: String,
    pub job: TaskJob,
    /// Folder the file goes to (exports and backups).
    #[serde(default)]
    pub folder: String,
    /// File name; `{data}` and `{hora}` become the date and time of the run.
    #[serde(default)]
    pub file_name: String,
    /// Run by itself every this many minutes while the app is open.
    #[serde(default)]
    pub every_minutes: Option<u32>,
    /// Newest first, at most [`KEEP_RUNS`].
    #[serde(default)]
    pub runs: Vec<TaskRun>,
}

pub const KEEP_RUNS: usize = 20;

pub fn check(t: &Task) -> Result<()> {
    if t.name.trim().is_empty() {
        bail!(
            "{}",
            crate::trf!("Dê um nome à tarefa", "Give the task a name")
        );
    }
    let n = [
        t.job.export.is_some(),
        t.job.backup.is_some(),
        t.job.copy.is_some(),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    if n != 1 {
        bail!(
            "{}",
            crate::trf!(
                "A tarefa precisa fazer uma coisa: exportar, fazer backup ou copiar",
                "The task needs to do something: export, back up or copy"
            )
        );
    }
    if t.job.copy.is_none() {
        if t.folder.trim().is_empty() {
            bail!(
                "{}",
                crate::trf!(
                    "Escolha a pasta onde o arquivo vai ficar",
                    "Choose the folder where the file will go"
                )
            );
        }
        if t.file_name.trim().is_empty() {
            bail!(
                "{}",
                crate::trf!("Dê um nome ao arquivo", "Give the file a name")
            );
        }
    }
    if t.every_minutes == Some(0) {
        bail!(
            "{}",
            crate::trf!(
                "O intervalo precisa ser de pelo menos 1 minuto",
                "The interval must be at least 1 minute"
            )
        );
    }
    Ok(())
}

/// The file name of one run: `{data}` and `{hora}` replaced, characters that
/// file systems refuse taken out. `stamp` is the local `YYYY-MM-DD HH-MM`.
pub fn file_name(pattern: &str, stamp: &str) -> String {
    let (date, time) = stamp.split_once(' ').unwrap_or((stamp, ""));
    let name = pattern.replace("{data}", date).replace("{hora}", time);
    let name: String = name
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    name.trim().to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn export_task(name: &str) -> Task {
        Task {
            id: String::new(),
            name: name.into(),
            job: TaskJob {
                export: Some(ExportArg {
                    id: "c1".into(),
                    sql: "select 1".into(),
                    schema: None,
                    format: crate::domain::export::ExportFormat::Csv,
                    table: None,
                }),
                ..Default::default()
            },
            folder: "/tmp".into(),
            file_name: "vendas-{data}.csv".into(),
            every_minutes: Some(60),
            runs: vec![],
        }
    }

    #[test]
    fn a_task_must_be_complete() {
        let mut bad = export_task(" ");
        assert!(check(&bad).is_err());
        bad.name = "x".into();
        bad.folder = String::new();
        assert!(check(&bad).is_err());
        bad.folder = "/tmp".into();
        bad.job.backup = Some(DumpArg {
            id: "c1".into(),
            options: serde_json::from_value(serde_json::json!({ "schema": "loja" })).unwrap(),
        });
        assert!(check(&bad).is_err(), "two jobs at once");
    }

    #[test]
    fn file_names_get_the_date_and_time() {
        assert_eq!(
            file_name("vendas-{data}_{hora}.csv", "2026-12-18 21-30"),
            "vendas-2026-12-18_21-30.csv"
        );
        assert_eq!(
            file_name("a/b:{data}.sql", "2026-12-18 21-30"),
            "a-b-2026-12-18.sql"
        );
    }
}
