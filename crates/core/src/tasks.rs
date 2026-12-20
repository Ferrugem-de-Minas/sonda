//! Saved tasks: an export, a backup or a copy between connections, kept with
//! its settings so it can run again with one click, or by itself every so
//! often while the app is open (DBeaver: Database Tasks).

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::service::{DumpArg, ExportArg};
use crate::transfer::CopyArg;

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

pub struct Tasks {
    file: PathBuf,
}

impl Tasks {
    pub fn new(dir: &Path) -> Self {
        Self {
            file: dir.join("tasks.json"),
        }
    }

    pub fn list(&self) -> Vec<Task> {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn write(&self, list: &[Task]) -> Result<()> {
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
        std::fs::rename(tmp, &self.file)?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Task> {
        self.list()
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| anyhow!("{}", crate::trf!("Tarefa não encontrada", "Task not found")))
    }

    /// Adds or replaces a task; the run history stays with the saved one.
    pub fn save(&self, mut t: Task) -> Result<Task> {
        check(&t)?;
        let mut list = self.list();
        if t.id.is_empty() {
            t.id = uuid::Uuid::new_v4().to_string();
        }
        match list.iter_mut().find(|x| x.id == t.id) {
            Some(old) => {
                t.runs = std::mem::take(&mut old.runs);
                *old = t.clone();
            }
            None => {
                t.runs.clear();
                list.push(t.clone());
            }
        }
        self.write(&list)?;
        Ok(t)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let mut list = self.list();
        list.retain(|t| t.id != id);
        self.write(&list)
    }

    pub fn record(&self, id: &str, run: TaskRun) -> Result<()> {
        let mut list = self.list();
        if let Some(t) = list.iter_mut().find(|t| t.id == id) {
            t.runs.insert(0, run);
            t.runs.truncate(KEEP_RUNS);
            self.write(&list)?;
        }
        Ok(())
    }

    /// Drops the tasks that use a removed connection.
    pub fn forget_connection(&self, conn_id: &str) -> Result<()> {
        let mut list = self.list();
        let before = list.len();
        list.retain(|t| !t.job.conn_ids().contains(&conn_id));
        if list.len() != before {
            self.write(&list)?;
        }
        Ok(())
    }
}

fn check(t: &Task) -> Result<()> {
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
mod tests {
    use super::*;

    fn export_task(name: &str) -> Task {
        Task {
            id: String::new(),
            name: name.into(),
            job: TaskJob {
                export: Some(ExportArg {
                    id: "c1".into(),
                    sql: "select 1".into(),
                    schema: None,
                    format: crate::export::ExportFormat::Csv,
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
    fn tasks_keep_their_history_when_edited() {
        let dir = std::env::temp_dir().join(format!("sonda-tasks-{}", uuid::Uuid::new_v4()));
        let t = Tasks::new(&dir);
        let saved = t.save(export_task("Vendas")).unwrap();
        assert!(!saved.id.is_empty());
        for i in 0..25 {
            t.record(
                &saved.id,
                TaskRun {
                    at: i,
                    ms: 1,
                    ok: true,
                    message: "ok".into(),
                    file: None,
                    scheduled: false,
                },
            )
            .unwrap();
        }
        let mut edited = saved.clone();
        edited.name = "Vendas do dia".into();
        t.save(edited).unwrap();
        let back = t.get(&saved.id).unwrap();
        assert_eq!(back.name, "Vendas do dia");
        assert_eq!(back.runs.len(), KEEP_RUNS);
        assert_eq!(back.runs[0].at, 24, "newest first");
        t.forget_connection("c1").unwrap();
        assert!(t.list().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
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
