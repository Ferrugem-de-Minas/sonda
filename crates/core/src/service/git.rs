//! Versions of the saved scripts, with Git.

use super::*;
use crate::domain::git::*;
use crate::infrastructure::git::{version, Repo};
use crate::infrastructure::persistence::scripts::safe_name;

/// The place of the versions: a project, or empty for the whole scripts folder.
#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitArg {
    pub project: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitStartArg {
    pub project: String,
    /// Bring this repository instead of starting a new one.
    pub url: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitArg {
    pub project: String,
    pub message: String,
    pub paths: Vec<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitPathsArg {
    pub project: String,
    pub paths: Vec<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitLogArg {
    pub project: String,
    pub limit: u32,
    /// Only the versions of this file.
    pub path: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffArg {
    pub project: String,
    pub path: String,
    /// The name it had before, when it changed.
    pub old_path: Option<String>,
    /// What a version changed; none compares the file with the last version.
    pub commit: Option<String>,
}

/// The two sides of a change.
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitTexts {
    pub before: String,
    pub after: String,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitSetupArg {
    pub project: String,
    /// Address of the server; empty takes it away.
    pub remote: Option<String>,
    pub author_name: Option<String>,
    pub author_email: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncArg {
    pub project: String,
    pub what: GitSync,
    /// Whose lines stay in a conflict; without it, a conflict changes nothing.
    pub prefer: Option<GitPrefer>,
}

#[derive(Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchArg {
    pub project: String,
    pub name: String,
    pub create: bool,
}

fn remote(url: &str) -> Result<&str> {
    let url = url.trim();
    if !valid_remote(url) {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "Esse endereço não serve. Use um como https://servidor/projeto.git ou git@servidor:projeto.git.",
                "That address can't be used. Use one like https://server/project.git or git@server:project.git."
            )
        ));
    }
    Ok(url)
}

/// Only names inside the repository, whoever is asking.
fn inside(path: &str) -> Result<&str> {
    let p = std::path::Path::new(path);
    let ok = !path.is_empty()
        && p.components().all(
            |c| matches!(c, std::path::Component::Normal(n) if !n.eq_ignore_ascii_case(".git")),
        );
    if !ok {
        return Err(anyhow!(
            "{}",
            crate::trf!("Caminho inválido: {path}", "Invalid path: {path}")
        ));
    }
    Ok(path)
}

impl Service {
    fn git_place(&self, project: &str) -> PathBuf {
        match project.trim() {
            "" => self.scripts.root().to_path_buf(),
            p => self.scripts.root().join(safe_name(p)),
        }
    }

    /// The repository of the project, or the one of the whole folder that has it.
    pub(super) fn git_repo(&self, project: &str) -> Result<Repo> {
        for at in [self.git_place(project), self.git_place("")] {
            if Repo::exists(&at) {
                return Ok(Repo { at });
            }
        }
        Err(anyhow!(
            "{}",
            crate::trf!(
                "Estes scripts ainda não têm versões.",
                "These scripts have no versions yet."
            )
        ))
    }

    pub(super) async fn git_status(&self, project: &str) -> Result<GitStatus> {
        let Some(version) = version().await else {
            return Ok(GitStatus::default());
        };
        let Ok(repo) = self.git_repo(project) else {
            return Ok(GitStatus {
                version: Some(version),
                ..Default::default()
            });
        };
        let folder = repo
            .at
            .strip_prefix(self.scripts.root())
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Ok(GitStatus {
            version: Some(version),
            folder: Some(folder),
            ..repo.status().await?
        })
    }

    pub(super) async fn git_start(&self, a: &GitStartArg) -> Result<()> {
        let at = self.git_place(&a.project);
        if Repo::exists(&at) {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Estes scripts já têm versões.",
                    "These scripts already have versions."
                )
            ));
        }
        let repo = Repo { at };
        match a.url.as_deref().filter(|u| !u.trim().is_empty()) {
            Some(u) => repo.clone(remote(u)?).await,
            None => repo.init().await,
        }
    }

    pub(super) async fn git_commit(&self, a: &GitCommitArg) -> Result<()> {
        if a.message.trim().is_empty() || a.paths.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Escolha os arquivos e diga o que mudou.",
                    "Choose the files and say what changed."
                )
            ));
        }
        for p in &a.paths {
            inside(p)?;
        }
        self.git_repo(&a.project)?
            .commit(a.message.trim(), &a.paths)
            .await
    }

    pub(super) async fn git_discard(&self, a: &GitPathsArg) -> Result<()> {
        let repo = self.git_repo(&a.project)?;
        // Only what Git itself says that changed.
        let files: Vec<_> = repo
            .status()
            .await?
            .files
            .into_iter()
            .filter(|f| a.paths.contains(&f.path))
            .collect();
        repo.discard(&files).await
    }

    pub(super) async fn git_log(&self, a: &GitLogArg) -> Result<Vec<GitCommit>> {
        let path = a.path.as_deref().map(inside).transpose()?;
        self.git_repo(&a.project)?
            .log(a.limit.clamp(1, 1000), path)
            .await
    }

    pub(super) async fn git_diff(&self, a: &GitDiffArg) -> Result<GitTexts> {
        let repo = self.git_repo(&a.project)?;
        let path = inside(&a.path)?;
        let old = a
            .old_path
            .as_deref()
            .map(inside)
            .transpose()?
            .unwrap_or(path);
        match &a.commit {
            Some(c) if c.len() >= 7 && c.chars().all(|x| x.is_ascii_hexdigit()) => Ok(GitTexts {
                before: repo.text(old, Some(&format!("{c}^"))).await?,
                after: repo.text(path, Some(c)).await?,
            }),
            Some(_) => Err(anyhow!(
                "{}",
                crate::trf!("Versão inválida.", "Invalid version.")
            )),
            None => Ok(GitTexts {
                before: repo.text(old, None).await?,
                after: std::fs::read(repo.at.join(path))
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default(),
            }),
        }
    }

    pub(super) async fn git_setup(&self, a: &GitSetupArg) -> Result<()> {
        let repo = self.git_repo(&a.project)?;
        if let Some(url) = &a.remote {
            let url = if url.trim().is_empty() {
                ""
            } else {
                remote(url)?
            };
            repo.set_remote(url).await?;
        }
        if let (Some(name), Some(mail)) = (&a.author_name, &a.author_email) {
            if name.trim().is_empty() || !mail.contains('@') {
                return Err(anyhow!(
                    "{}",
                    crate::trf!("Escreva seu nome e e-mail.", "Write your name and email.")
                ));
            }
            repo.set_author(name.trim(), mail.trim()).await?;
        }
        Ok(())
    }

    pub(super) async fn git_switch(&self, a: &GitBranchArg) -> Result<()> {
        if !valid_branch(&a.name) {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Esse nome de ramo não serve: {}",
                    "That branch name can't be used: {}",
                    a.name
                )
            ));
        }
        self.git_repo(&a.project)?.switch(&a.name, a.create).await
    }
}
