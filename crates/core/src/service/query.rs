//! Running the editor's statements and ending its transactions.

use super::*;

impl Service {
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
                && statement::is_write(&s.text, dialect)
                && statement::transaction_control(&s.text, dialect).is_none()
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
            let mut rs = conn.execute(&s, &opts).await;
            let others = std::mem::take(&mut rs.others);
            match statement::transaction_control(&s.text, dialect) {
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
            out.extend(others);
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

    /// Says something on every quiet connection of the editors, so the network
    /// doesn't cut them. The ones in use are already speaking.
    pub(super) async fn keep_alive(&self, id: &str) -> Result<()> {
        let prefix = format!("{id}\u{1}");
        let sessions: Vec<_> = self
            .sessions
            .lock()
            .await
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(_, s)| s.clone())
            .collect();
        for session in sessions {
            let Ok(mut conn) = session.try_lock() else {
                continue;
            };
            let sql = match conn.dialect() {
                Dialect::Oracle => "SELECT 1 FROM dual",
                // The others are a file, HTTP, or services that charge by query.
                Dialect::Postgres | Dialect::Mysql | Dialect::Sqlserver => "SELECT 1",
                _ => continue,
            };
            // A dead connection is reported, and replaced, by the next statement.
            let _ = conn.run_simple(sql).await;
        }
        Ok(())
    }

    pub(super) async fn end_transaction(&self, a: &EndTransactionArg) -> Result<()> {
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
        r.map_err(super::rpc::plain_error)
    }

    pub async fn save_changes(&self, a: SaveChangesArg) -> Result<SaveResult> {
        let open = self.pool(&a.id).await?;
        app::table_edits::save_changes(&open.pool, open.config.read_only, a).await
    }

    /// Creates or alters a table to match the editor's design.
    pub async fn design_table(&self, a: DesignArg) -> Result<design::DesignResult> {
        let open = self.pool(&a.id).await?;
        app::table_edits::design_table(&open.pool, open.config.read_only, a).await
    }
}

fn looks_broken(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("broken pipe")
        || m.contains("connection reset")
        || m.contains("connection closed")
        || m.contains("io error")
}
