//! The versions of the saved scripts, as Git tells them.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum GitChange {
    Added,
    Changed,
    Deleted,
    Renamed,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    /// Relative to the repository, with `/`.
    pub path: String,
    pub change: GitChange,
    /// The name it had before.
    pub old_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    /// Git itself; none when it isn't installed.
    pub version: Option<String>,
    /// The folder with the versions, relative to the scripts; none when there is no repository yet.
    pub folder: Option<String>,
    pub branch: String,
    /// There is at least one version saved.
    pub has_commits: bool,
    /// The branch of the server this one follows.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Address of the server, without the password it may have.
    pub remote: Option<String>,
    /// Who signs the versions: `Name <email>`.
    pub author: Option<String>,
    pub files: Vec<GitFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GitCommit {
    pub id: String,
    pub message: String,
    pub author: String,
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub at: i64,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum GitSync {
    /// Only finds out what is new.
    Fetch,
    Pull,
    Push,
}

/// Whose lines stay when both sides changed the same ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum GitPrefer {
    Mine,
    Theirs,
}

/// Reads `git status --porcelain=v2 --branch -z`.
pub fn read_status(out: &str) -> GitStatus {
    let mut s = GitStatus {
        has_commits: true,
        ..Default::default()
    };
    let mut parts = out.split('\0');
    while let Some(line) = parts.next() {
        if let Some(h) = line.strip_prefix("# branch.") {
            match h.split_once(' ') {
                Some(("oid", "(initial)")) => s.has_commits = false,
                Some(("head", b)) => s.branch = b.into(),
                Some(("upstream", u)) => s.upstream = Some(u.into()),
                Some(("ab", n)) => {
                    let mut n = n.split(' ').map(|x| x[1..].parse().unwrap_or(0));
                    s.ahead = n.next().unwrap_or(0);
                    s.behind = n.next().unwrap_or(0);
                }
                _ => {}
            }
            continue;
        }
        let file = |path: &str, change, old_path| GitFile {
            path: path.into(),
            change,
            old_path,
        };
        // The path is the last field, and may have spaces.
        let last = |n: usize| line.splitn(n, ' ').nth(n - 1).unwrap_or_default();
        match line.as_bytes().first() {
            Some(b'1') => {
                let xy = line.get(2..4).unwrap_or_default();
                let change = if xy.contains('D') {
                    GitChange::Deleted
                } else if xy.contains('A') {
                    GitChange::Added
                } else {
                    GitChange::Changed
                };
                s.files.push(file(last(9), change, None));
            }
            Some(b'2') => {
                let old = parts.next().map(String::from);
                s.files.push(file(last(10), GitChange::Renamed, old));
            }
            Some(b'u') => s.files.push(file(last(11), GitChange::Conflict, None)),
            // A folder is another repository: it has versions of its own.
            Some(b'?') if !line.ends_with('/') => {
                s.files.push(file(last(2), GitChange::Added, None))
            }
            _ => {}
        }
    }
    s.files.sort_by(|a, b| a.path.cmp(&b.path));
    s
}

/// The format `read_log` reads: a record starts with 0x1e and its fields end with 0x1f.
pub const LOG_FORMAT: &str = "--format=%x1e%H%x1f%an%x1f%at%x1f%B%x1f";

pub fn read_log(out: &str) -> Vec<GitCommit> {
    out.split('\u{1e}')
        .filter_map(|r| {
            let mut f = r.split('\u{1f}');
            Some(GitCommit {
                id: f.next().filter(|i| !i.trim().is_empty())?.to_string(),
                author: f.next()?.into(),
                at: f.next()?.parse::<i64>().ok()? * 1000,
                message: f.next()?.trim().into(),
                files: f
                    .next()
                    .unwrap_or_default()
                    .split(['\0', '\n'])
                    .filter(|p| !p.is_empty())
                    .map(String::from)
                    .collect(),
            })
        })
        .collect()
}

/// An address Git can use without running anything else: a server, or a folder of this computer.
pub fn valid_remote(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.starts_with('-') || u.contains(char::is_control) || u.contains("::") {
        return false;
    }
    match u.split_once("://") {
        Some((scheme, rest)) => {
            matches!(scheme, "https" | "http" | "ssh" | "git" | "file")
                && !rest.is_empty()
                && !rest.starts_with('-')
        }
        // `git@server:folder` or a path.
        None => true,
    }
}

/// The address without the password some people keep in it.
pub fn without_password(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.into();
    };
    let host = rest.find('/').unwrap_or(rest.len());
    match rest[..host].rfind('@') {
        Some(at) => {
            let user = rest[..at].split(':').next().unwrap_or_default();
            // A token alone is a secret too.
            if rest[..at].contains(':') || scheme.starts_with("http") {
                format!("{scheme}://{}", &rest[at + 1..])
            } else {
                format!("{scheme}://{user}{}", &rest[at..])
            }
        }
        None => url.into(),
    }
}

/// A branch name Git accepts and that can't be taken for an option.
pub fn valid_branch(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.contains(|c: char| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status() {
        let s = read_status(concat!(
            "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0",
            "1 .M N... 100644 100644 100644 a b Loja/Meu script.sql\0",
            "1 D. N... 100644 000000 000000 a b velho.sql\0",
            "2 R. N... 100644 100644 100644 a b R100 novo.sql\0antigo.sql\0",
            "u UU N... 1 2 3 4 a b c x.sql\0? é novo.sql\0? outro-projeto/\0",
        ));
        assert_eq!(
            (s.branch.as_str(), s.ahead, s.behind, s.has_commits),
            ("main", 2, 1, true)
        );
        let files: Vec<_> = s
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.change))
            .collect();
        assert_eq!(
            files,
            [
                ("Loja/Meu script.sql", GitChange::Changed),
                ("novo.sql", GitChange::Renamed),
                ("velho.sql", GitChange::Deleted),
                ("x.sql", GitChange::Conflict),
                ("é novo.sql", GitChange::Added),
            ]
        );
        assert_eq!(s.files[1].old_path.as_deref(), Some("antigo.sql"));
        assert!(!read_status("# branch.oid (initial)\0# branch.head main\0").has_commits);
    }

    #[test]
    fn reads_the_log() {
        let l = read_log("\u{1e}abc\u{1f}Ana\u{1f}1700000000\u{1f}Primeira\n\nmais\n\u{1f}\0a.sql\0b c.sql\0\u{1e}def\u{1f}Rui\u{1f}1\u{1f}x\u{1f}");
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[0].message.as_str(), l[0].at),
            ("Primeira\n\nmais", 1_700_000_000_000)
        );
        assert_eq!(l[0].files, ["a.sql", "b c.sql"]);
        assert!(l[1].files.is_empty());
    }

    #[test]
    fn addresses_and_branches() {
        for ok in [
            "https://example.com/a.git",
            "git@example.com:a/b.git",
            "ssh://git@example.com/a",
            "/srv/a.git",
        ] {
            assert!(valid_remote(ok), "{ok}");
        }
        for bad in [
            "",
            "--upload-pack=x",
            "ext::sh -c x",
            "ssh://-oProxyCommand=x/a",
            "foo://x",
        ] {
            assert!(!valid_remote(bad), "{bad}");
        }
        assert_eq!(
            without_password("https://ana:s3@example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(
            without_password("https://token@example.com/a@b"),
            "https://example.com/a@b"
        );
        assert_eq!(
            without_password("ssh://git@example.com/a"),
            "ssh://git@example.com/a"
        );
        assert!(
            valid_branch("feature/nova")
                && !valid_branch("-f")
                && !valid_branch("a b")
                && !valid_branch("a..b")
        );
    }
}
