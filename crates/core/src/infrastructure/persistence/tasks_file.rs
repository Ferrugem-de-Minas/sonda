//! The saved tasks, in `tasks.json` next to the connections file.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};

use crate::application::tasks::{check, Task, TaskRun, KEEP_RUNS};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::tasks::tests::export_task;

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
}
