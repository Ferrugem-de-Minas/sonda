//! Exports, backups, copies and the saved tasks that run them.

use super::*;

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

impl Service {
    /// Writes the complete result of `sql` in `format`. `table` names the
    /// target of SQL `INSERT`s.
    pub async fn export<W: std::io::Write + Send>(&self, req: &ExportArg, w: W) -> Result<u64> {
        let open = self.pool(&req.id).await?;
        let dialect = open.pool.dialect();
        if open.config.read_only && statement::is_write(&req.sql, dialect) {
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
            .map_err(super::rpc::plain_error)?;
        sink.finish()?;
        Ok(n)
    }

    /// Writes an SQL copy of a schema that the app can load back.
    pub async fn dump<W: std::io::Write + Send>(
        &self,
        req: &DumpArg,
        w: W,
    ) -> Result<app::backup::DumpSummary> {
        let open = self.pool(&req.id).await?;
        app::backup::dump(&open.pool, &req.options, w)
            .await
            .map_err(super::rpc::plain_error)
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
    ) -> Result<app::tasks::TaskRun> {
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
            Ok(dir.join(app::tasks::file_name(&task.file_name, stamp)))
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
            Ok((message, file)) => app::tasks::TaskRun {
                at,
                ms,
                ok: true,
                message,
                file,
                scheduled,
            },
            Err(e) => app::tasks::TaskRun {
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
}
