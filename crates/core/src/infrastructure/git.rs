//! Runs the `git` of this computer in one folder, with the person's own keys and settings.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use tokio::process::Command;

use crate::domain::git::*;

/// A server that doesn't answer can't hold the window forever.
const LIMIT: Duration = Duration::from_secs(120);
/// Text shown on the screen at once.
const MAX_TEXT: usize = 2 << 20;

pub struct Repo {
    pub at: PathBuf,
}

async fn run(at: &Path, args: &[&str]) -> Result<std::process::Output> {
    let mut c = Command::new("git");
    c.arg("-C")
        .arg(at)
        // Names come as they are, and nothing opens an editor or a pager.
        .args([
            "-c",
            "core.quotePath=false",
            "-c",
            "core.pager=cat",
            "-c",
            "core.editor=true",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    // Set when Sonda itself was started from inside another repository.
    for v in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_OBJECT_DIRECTORY",
        "GIT_COMMON_DIR",
    ] {
        c.env_remove(v);
    }
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        // Without a terminal, a question from ssh would never be answered.
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    #[cfg(windows)]
    c.creation_flags(super::NO_WINDOW);
    match tokio::time::timeout(LIMIT, c.output()).await {
        Ok(Ok(o)) => Ok(o),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => bail!(
            "{}",
            crate::trf!(
                "O Git não está instalado neste computador.",
                "Git is not installed on this computer."
            )
        ),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => bail!(
            "{}",
            crate::trf!(
                "O Git não respondeu em 2 minutos.",
                "Git didn't answer in 2 minutes."
            )
        ),
    }
}

/// What Git complained about, without the lines that only decorate it.
fn complaint(o: &std::process::Output) -> String {
    let text = [&o.stderr, &o.stdout]
        .iter()
        .map(|b| String::from_utf8_lossy(b).trim().to_string())
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let useful: Vec<&str> = text.lines().filter(|l| !l.starts_with("hint:")).collect();
    let text = useful.join("\n");
    if text.contains("Permission denied (publickey")
        || text.contains("Host key verification failed")
    {
        return format!(
            "{}\n{text}",
            crate::trf!(
                "O servidor não aceitou a sua chave SSH. Entre uma vez pelo terminal com `git fetch`, ou confira a chave.",
                "The server didn't accept your SSH key. Log in once from the terminal with `git fetch`, or check the key."
            )
        );
    }
    if text.contains("could not read Username")
        || text.contains("Authentication failed")
        || text.contains("terminal prompts disabled")
    {
        return format!(
            "{}\n{text}",
            crate::trf!(
                "O servidor pede usuário e senha. Entre uma vez pelo terminal, para o Git guardar o acesso, ou use um endereço SSH.",
                "The server asks for a user and password. Log in once from the terminal, so Git keeps the access, or use an SSH address."
            )
        );
    }
    text
}

pub async fn version() -> Option<String> {
    let o = run(Path::new("."), &["--version"]).await.ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    Some(text.trim().trim_start_matches("git version ").to_string())
}

impl Repo {
    /// The folder has versions of its own; one above it doesn't count.
    pub fn exists(at: &Path) -> bool {
        at.join(".git").exists()
    }

    async fn git(&self, args: &[&str]) -> Result<String> {
        let o = run(&self.at, args).await?;
        if !o.status.success() {
            return Err(anyhow!("{}", complaint(&o)));
        }
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    }

    /// Which connection each script uses is only for this computer.
    fn keep_out(&self) -> Result<()> {
        let file = self.at.join(".git/info/exclude");
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        if !old.lines().any(|l| l == ".index.json") {
            std::fs::create_dir_all(self.at.join(".git/info"))?;
            std::fs::write(&file, format!("{}\n.index.json\n", old.trim_end()))?;
        }
        Ok(())
    }

    pub async fn init(&self) -> Result<()> {
        std::fs::create_dir_all(&self.at)?;
        self.git(&["init", "-q"]).await?;
        // Before the first version the branch is only a name; `init -b` needs a newer Git.
        self.git(&["symbolic-ref", "HEAD", "refs/heads/main"])
            .await?;
        self.keep_out()
    }

    /// Brings a repository to this folder.
    pub async fn clone(&self, url: &str) -> Result<()> {
        // What is already here stays: files with the same name make Git refuse.
        self.init().await?;
        let joined = self.join(url).await;
        if joined.is_err() {
            // There was no `.git` before: this one was created just now.
            let _ = std::fs::remove_dir_all(self.at.join(".git"));
        }
        joined
    }

    async fn join(&self, url: &str) -> Result<()> {
        self.git(&["remote", "add", "origin", url]).await?;
        self.git(&["fetch", "-q", "origin"]).await?;
        // The branch the server calls the main one; an empty server has none.
        let head = self
            .git(&["ls-remote", "--symref", "origin", "HEAD"])
            .await?;
        let Some(branch) = head
            .lines()
            .find_map(|l| l.strip_prefix("ref: refs/heads/")?.split('\t').next())
        else {
            return Ok(());
        };
        if self
            .git(&[
                "rev-parse",
                "-q",
                "--verify",
                &format!("refs/remotes/origin/{branch}"),
            ])
            .await
            .is_err()
        {
            return Ok(());
        }
        self.git(&[
            "checkout",
            "-q",
            "-B",
            branch,
            "--track",
            &format!("origin/{branch}"),
        ])
        .await?;
        Ok(())
    }

    pub async fn status(&self) -> Result<GitStatus> {
        let out = self
            .git(&[
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ])
            .await?;
        let mut s = read_status(&out);
        s.remote = self
            .git(&["remote", "get-url", "origin"])
            .await
            .ok()
            .map(|u| without_password(u.trim()));
        let name = self.git(&["config", "user.name"]).await.unwrap_or_default();
        let mail = self
            .git(&["config", "user.email"])
            .await
            .unwrap_or_default();
        if !name.trim().is_empty() && !mail.trim().is_empty() {
            s.author = Some(format!("{} <{}>", name.trim(), mail.trim()));
        }
        // A repository made outside Sonda doesn't hide the index yet.
        if s.files
            .iter()
            .any(|f| f.path == ".index.json" && f.change == GitChange::Added)
        {
            self.keep_out()?;
            s.files.retain(|f| f.path != ".index.json");
        }
        Ok(s)
    }

    pub async fn set_author(&self, name: &str, mail: &str) -> Result<()> {
        self.git(&["config", "user.name", name]).await?;
        self.git(&["config", "user.email", mail]).await?;
        Ok(())
    }

    /// Saves a version with only these files, whatever else is waiting.
    pub async fn commit(&self, message: &str, paths: &[String]) -> Result<()> {
        // `--only` below needs new files to be known first.
        let mut add = vec!["--literal-pathspecs", "add", "-A", "--"];
        add.extend(paths.iter().map(String::as_str));
        self.git(&add).await?;
        let mut args = vec![
            "--literal-pathspecs",
            "commit",
            "-q",
            "-m",
            message,
            "--only",
            "--",
        ];
        args.extend(paths.iter().map(String::as_str));
        self.git(&args).await?;
        Ok(())
    }

    pub async fn log(&self, limit: u32, path: Option<&str>) -> Result<Vec<GitCommit>> {
        if self
            .git(&["rev-parse", "-q", "--verify", "HEAD"])
            .await
            .is_err()
        {
            return Ok(vec![]);
        }
        let n = format!("-n{limit}");
        let mut args = vec![
            "--literal-pathspecs",
            "log",
            &n,
            "-z",
            "--name-only",
            LOG_FORMAT,
        ];
        if let Some(p) = path {
            args.extend(["--", p]);
        }
        Ok(read_log(&self.git(&args).await?))
    }

    /// The text of a file in a version (none is the last one) or in the folder.
    pub async fn text(&self, path: &str, version: Option<&str>) -> Result<String> {
        let out = self
            .git(&["show", &format!("{}:{path}", version.unwrap_or("HEAD"))])
            .await
            // It didn't exist in that version.
            .unwrap_or_default();
        Ok(cut(out))
    }

    /// Goes back to the last version saved. New files are deleted.
    pub async fn discard(&self, files: &[GitFile]) -> Result<()> {
        for f in files {
            let old = f.old_path.as_deref().unwrap_or(&f.path);
            if f.change == GitChange::Added || f.old_path.is_some() {
                let _ = self
                    .git(&[
                        "--literal-pathspecs",
                        "rm",
                        "-q",
                        "--cached",
                        "--force",
                        "--",
                        &f.path,
                    ])
                    .await;
                let file = self.at.join(&f.path);
                if file.is_file() {
                    std::fs::remove_file(file)?;
                }
            }
            if f.change != GitChange::Added {
                self.git(&["--literal-pathspecs", "checkout", "-q", "HEAD", "--", old])
                    .await?;
            }
        }
        Ok(())
    }

    /// An empty address takes the server away.
    pub async fn set_remote(&self, url: &str) -> Result<()> {
        let has = self.git(&["remote", "get-url", "origin"]).await.is_ok();
        match (url, has) {
            ("", true) => self.git(&["remote", "remove", "origin"]).await?,
            ("", false) => String::new(),
            (u, true) => self.git(&["remote", "set-url", "origin", u]).await?,
            (u, false) => self.git(&["remote", "add", "origin", u]).await?,
        };
        Ok(())
    }

    pub async fn sync(&self, what: GitSync, prefer: Option<GitPrefer>) -> Result<()> {
        let branch = self.git(&["symbolic-ref", "--short", "HEAD"]).await?;
        let branch = branch.trim();
        match what {
            GitSync::Fetch => {
                self.git(&["fetch", "-q", "--prune", "origin"]).await?;
            }
            GitSync::Push => {
                let o = run(&self.at, &["push", "-q", "-u", "origin", branch]).await?;
                if !o.status.success() {
                    let text = complaint(&o);
                    if text.contains("[rejected]") {
                        bail!(
                            "{}",
                            crate::trf!(
                                "O servidor tem versões que você ainda não recebeu. Receba primeiro e envie de novo.",
                                "The server has versions you haven't received yet. Receive them first and send again."
                            )
                        );
                    }
                    bail!("{text}");
                }
            }
            GitSync::Pull => {
                self.git(&["fetch", "-q", "--prune", "origin"]).await?;
                let theirs = format!("refs/remotes/origin/{branch}");
                if self
                    .git(&["rev-parse", "-q", "--verify", &theirs])
                    .await
                    .is_err()
                {
                    bail!(
                        "{}",
                        crate::trf!(
                            "O servidor ainda não tem o ramo {branch}.",
                            "The server doesn't have the branch {branch} yet."
                        )
                    );
                }
                let mut args = vec!["merge", "-q", "--no-edit", "--allow-unrelated-histories"];
                match prefer {
                    Some(GitPrefer::Mine) => args.extend(["-X", "ours"]),
                    Some(GitPrefer::Theirs) => args.extend(["-X", "theirs"]),
                    None => {}
                }
                args.push(&theirs);
                let o = run(&self.at, &args).await?;
                if !o.status.success() {
                    let clash = self
                        .git(&["diff", "--name-only", "--diff-filter=U"])
                        .await
                        .unwrap_or_default();
                    let clash: Vec<&str> = clash.lines().filter(|l| !l.is_empty()).collect();
                    let why = complaint(&o);
                    if clash.is_empty() {
                        bail!("{why}");
                    }
                    // Scripts never stay with the marks of a conflict inside them.
                    self.git(&["merge", "--abort"]).await?;
                    bail!("conflict: {}", clash.join(", "));
                }
                let _ = self
                    .git(&[
                        "branch",
                        "-q",
                        "--set-upstream-to",
                        &format!("origin/{branch}"),
                    ])
                    .await;
            }
        }
        Ok(())
    }

    pub async fn branches(&self) -> Result<Vec<String>> {
        let out = self
            .git(&[
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes/origin",
            ])
            .await?;
        let mut names: Vec<String> = out
            .lines()
            .filter_map(|l| {
                l.strip_prefix("refs/heads/")
                    .or_else(|| l.strip_prefix("refs/remotes/origin/"))
            })
            .filter(|n| *n != "HEAD")
            .map(String::from)
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    pub async fn switch(&self, name: &str, create: bool) -> Result<()> {
        // Before the first version there is nothing to check out.
        if self
            .git(&["rev-parse", "-q", "--verify", "HEAD"])
            .await
            .is_err()
        {
            self.git(&["symbolic-ref", "HEAD", &format!("refs/heads/{name}")])
                .await?;
            return Ok(());
        }
        let args: &[&str] = if create {
            &["checkout", "-q", "-b", name]
        } else {
            &["checkout", "-q", name, "--"]
        };
        self.git(args).await?;
        Ok(())
    }
}

fn cut(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let mut at = MAX_TEXT;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let at = std::env::temp_dir().join(format!("sonda-git-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&at).unwrap();
            Self(at)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn plain(at: &Path, args: &[&str]) {
        assert!(run(at, args).await.unwrap().status.success(), "{args:?}");
    }

    async fn repo(at: PathBuf) -> Repo {
        let r = Repo { at };
        r.set_author("Ana", "ana@example.com").await.unwrap();
        r
    }

    // Windows doesn't take `*` in a name.
    #[cfg(unix)]
    #[tokio::test]
    async fn two_people_share_their_scripts() {
        if version().await.is_none() {
            return;
        }
        let dir = Folder::new();
        let server = dir.path().join("server.git");
        std::fs::create_dir(&server).unwrap();
        plain(&server, &["init", "-q", "--bare"]).await;
        plain(&server, &["symbolic-ref", "HEAD", "refs/heads/main"]).await;
        let url = server.display().to_string();

        let a = Repo {
            at: dir.path().join("a"),
        };
        a.init().await.unwrap();
        let a = repo(a.at).await;
        std::fs::write(a.at.join(".index.json"), "{}").unwrap();
        std::fs::write(a.at.join("meu relatório.sql"), "SELECT 1;\n").unwrap();
        std::fs::write(a.at.join("*.sql"), "SELECT 2;\n").unwrap();
        let s = a.status().await.unwrap();
        assert_eq!(
            (s.branch.as_str(), s.has_commits, s.files.len()),
            ("main", false, 2),
            "{s:?}"
        );
        // A name with `*` is only itself.
        a.commit("Primeira", &["*.sql".into()]).await.unwrap();
        assert_eq!(a.status().await.unwrap().files.len(), 1);
        a.commit("Segunda\n\ncom detalhes", &["meu relatório.sql".into()])
            .await
            .unwrap();
        let log = a.log(10, None).await.unwrap();
        assert_eq!(
            log.iter().map(|c| c.files.clone()).collect::<Vec<_>>(),
            [["meu relatório.sql"], ["*.sql"]]
        );
        assert_eq!(a.log(10, Some("*.sql")).await.unwrap().len(), 1);
        a.set_remote(&url).await.unwrap();
        a.sync(GitSync::Push, None).await.unwrap();

        // The other person already had a script of their own.
        let b = Repo {
            at: dir.path().join("b"),
        };
        std::fs::create_dir(&b.at).unwrap();
        std::fs::write(b.at.join("meu.sql"), "x").unwrap();
        b.clone(&url).await.unwrap();
        let b = repo(b.at).await;
        assert_eq!(b.status().await.unwrap().files.len(), 1);
        assert_eq!(
            b.text("meu relatório.sql", None).await.unwrap(),
            "SELECT 1;\n"
        );

        // Both change the same line.
        std::fs::write(a.at.join("meu relatório.sql"), "SELECT 'a';\n").unwrap();
        a.commit("a", &["meu relatório.sql".into()]).await.unwrap();
        a.sync(GitSync::Push, None).await.unwrap();
        std::fs::write(b.at.join("meu relatório.sql"), "SELECT 'b';\n").unwrap();
        b.commit("b", &["meu relatório.sql".into()]).await.unwrap();
        assert!(b.sync(GitSync::Push, None).await.is_err());
        let e = b.sync(GitSync::Pull, None).await.unwrap_err().to_string();
        assert_eq!(e, "conflict: meu relatório.sql");
        let read = || std::fs::read_to_string(b.at.join("meu relatório.sql")).unwrap();
        assert_eq!(read(), "SELECT 'b';\n");
        let s = b.status().await.unwrap();
        assert_eq!((s.ahead, s.behind, s.files.len()), (1, 1, 1));
        b.sync(GitSync::Pull, Some(GitPrefer::Theirs))
            .await
            .unwrap();
        assert_eq!(read(), "SELECT 'a';\n");
        b.sync(GitSync::Push, None).await.unwrap();

        b.switch("teste", true).await.unwrap();
        assert_eq!(b.branches().await.unwrap(), ["main", "teste"]);
        b.switch("main", false).await.unwrap();

        // Undoing: a new file goes, a changed one comes back, a deleted one too.
        std::fs::write(b.at.join("meu relatório.sql"), "?").unwrap();
        std::fs::remove_file(b.at.join("*.sql")).unwrap();
        let files = b.status().await.unwrap().files;
        assert_eq!(files.len(), 3);
        b.discard(&files).await.unwrap();
        assert!(b.status().await.unwrap().files.is_empty());
        assert!(!b.at.join("meu.sql").exists() && b.at.join("*.sql").exists());
    }

    #[tokio::test]
    async fn a_clone_that_fails_leaves_nothing() {
        if version().await.is_none() {
            return;
        }
        let dir = Folder::new();
        std::fs::write(dir.path().join("a.sql"), "x").unwrap();
        let r = Repo {
            at: dir.path().to_path_buf(),
        };
        assert!(r.clone("/nowhere/at/all.git").await.is_err());
        assert!(!Repo::exists(dir.path()) && dir.path().join("a.sql").exists());
    }
}
