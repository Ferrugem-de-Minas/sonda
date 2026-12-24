//! Assistant turns: Claude Code with the read-only database server.

use super::*;

/// The tables of every database that a connection joins, in one question,
/// with the types that the values arrive with.
async fn joined_tables(pool: &db::Pool) -> Result<ai::SchemaTables> {
    let system: Vec<String> = pool
        .schemas()
        .await?
        .into_iter()
        .filter(|s| s.system)
        .map(|s| s.name)
        .collect();
    let mut c: app::ports::Session = app::ports::Database::acquire(pool).await?;
    let rows = c
        .fetch(
            "SELECT table_catalog, table_schema, table_name, column_name, data_type FROM information_schema.columns ORDER BY table_catalog, table_schema, table_name, ordinal_position",
            100_000,
        )
        .await
        .map_err(|e| anyhow!("{}", e.message))?;
    let mut out: ai::SchemaTables = vec![];
    for r in rows {
        let at = |i: usize| app::rows::text(r.get(i));
        let schema = format!("{}.{}", at(0), at(1));
        if system.contains(&schema) || at(1) == "information_schema" {
            continue;
        }
        if out.last().is_none_or(|(s, _)| *s != schema) {
            out.push((schema, vec![]));
        }
        let Some((_, tables)) = out.last_mut() else {
            continue;
        };
        if tables.last().is_none_or(|(t, _)| *t != at(2)) {
            tables.push((at(2), vec![]));
        }
        if let Some((_, columns)) = tables.last_mut() {
            columns.push(format!("{} {}", at(3), ai::sql_type(&at(4))));
        }
    }
    Ok(out)
}

impl Service {
    /// Starts one assistant turn.
    pub(super) async fn ai_ask(&self, a: AiAskArg) -> Result<AiStarted> {
        let config = self.ai.config();
        let claude = self.claude(&config)?;
        let conn = self.find(&a.id)?;
        let driver = serde_json::to_value(conn.driver)?
            .as_str()
            .unwrap_or("postgres")
            .to_string();
        let (joined, knowledge) = self.ai_joined(&conn);
        let mut message = String::new();
        if a.page_only {
            // Everything it needs is in the message.
        } else if a.session_id.is_none() {
            let mut tables: ai::SchemaTables = vec![];
            if let Ok(open) = self.pool(&a.id).await {
                // The question doesn't wait for a slow list: there are tools.
                let limit = std::time::Duration::from_secs(5);
                let list = async {
                    match (&a.schema, joined.is_empty()) {
                        (_, false) => joined_tables(&open.pool).await,
                        (Some(s), true) => {
                            let c = open.pool.completion(s).await?;
                            Ok(vec![(s.clone(), c.into_iter().collect())])
                        }
                        (None, true) => Ok(vec![]),
                    }
                };
                if let Ok(Ok(found)) = tokio::time::timeout(limit, list).await {
                    tables = found;
                }
            }
            message.push_str(&ai::context_block(
                &conn.name,
                &driver,
                &conn.database,
                a.schema.as_deref(),
                &knowledge,
                &joined,
                &tables,
            ));
        } else if let Some(schema) = &a.schema {
            message.push_str(&format!("(Esquema aberto no editor: {schema})\n\n"));
        }
        message.push_str(a.prompt.trim());
        if a.sql_only {
            message.push_str(crate::i18n::tr("\n\nResponda só com um bloco ```sql com o comando pedido, sem explicação. Se precisar avisar algo, use um comentário SQL dentro do bloco.", "\n\nAnswer only with one ```sql block containing the requested command, without an explanation. If you need to point something out, use an SQL comment inside the block."));
        }
        let dir = self.data_dir();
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
            Some((program, args)) if !a.page_only => {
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
            _ => None,
        };
        let turn = ai::Turn {
            claude,
            config,
            workdir,
            knowledge: if a.page_only {
                ai::Knowledge::default()
            } else {
                knowledge
            },
            rules: if a.page_only {
                ai::page_rules()
            } else {
                ai::rules(&conn.name, &driver, &joined)
            },
            no_tools: a.page_only,
            message,
            resume: a.session_id,
            mcp,
        };
        self.ai_start(turn)
    }

    fn claude(&self, config: &ai::AiConfig) -> Result<std::path::PathBuf> {
        ai::find_claude(config).ok_or_else(|| {
            anyhow!("{}", crate::trf!("Não achei o Claude Code neste computador. Instale-o, entre com a sua conta rodando `claude` num terminal e tente de novo.", "Couldn't find Claude Code on this computer. Install it, log in to your account by running `claude` in a terminal and try again."))
        })
    }

    /// A turn that only writes the program that reads a file. It has no tools, and what it writes runs
    /// isolated, in the interface.
    pub(super) fn ai_program(&self, prompt: String) -> Result<AiStarted> {
        let config = self.ai.config();
        let claude = self.claude(&config)?;
        let workdir = self.data_dir().join("assistente").join("planilhas");
        std::fs::create_dir_all(&workdir)?;
        self.ai_start(ai::Turn {
            claude,
            config,
            workdir,
            knowledge: ai::Knowledge::default(),
            rules: ai::program_rules(),
            no_tools: true,
            message: prompt,
            resume: None,
            mcp: None,
        })
    }

    fn ai_start(&self, turn: ai::Turn) -> Result<AiStarted> {
        let job = Arc::new(std::sync::Mutex::new(ai::Job::default()));
        ai::start(turn, job.clone())?;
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

    /// The databases of a joined connection, and what the assistant knows
    /// about it and about each of them.
    fn ai_joined(&self, conn: &ConnectionConfig) -> (Vec<ai::JoinedDatabase>, ai::Knowledge) {
        let mut knowledge = self.ai.knowledge(&conn.id);
        let mut joined = vec![];
        for s in conn.jdbc.iter().flat_map(|j| &j.sources) {
            let Ok(c) = self.find(&s.connection_id) else {
                continue;
            };
            let k = self.ai.knowledge(&s.connection_id);
            for f in k.folders {
                if !knowledge.folders.contains(&f) {
                    knowledge.folders.push(f);
                }
            }
            joined.push(ai::JoinedDatabase {
                alias: s.alias.clone(),
                name: c.name.clone(),
                driver: serde_json::to_value(c.driver)
                    .ok()
                    .and_then(|d| d.as_str().map(str::to_string))
                    .unwrap_or_default(),
                notes: k.notes,
            });
        }
        (joined, knowledge)
    }

    pub(super) fn ai_job(&self, id: &str) -> Result<Arc<std::sync::Mutex<ai::Job>>> {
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
