//! Assistant turns: Claude Code with the read-only database server.

use super::*;

impl Service {
    /// Starts one assistant turn.
    pub(super) async fn ai_ask(&self, a: AiAskArg) -> Result<AiStarted> {
        let config = self.ai.config();
        let claude = ai::find_claude(&config).ok_or_else(|| {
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
            message.push_str(&ai::context_block(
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
        let dir = self
            .connections
            .path()
            .parent()
            .unwrap_or(std::path::Path::new("."));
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
        let turn = ai::Turn {
            claude,
            config,
            workdir,
            knowledge,
            rules: ai::rules(&conn.name, &driver),
            message,
            resume: a.session_id,
            mcp,
        };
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
