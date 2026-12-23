//! Extensions made by other people: what a manifest (`extension.json`) can bring.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::jdbc::JdbcDriver;

/// The version of the contract between Sonda and the extensions.
pub const API: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionPlace {
    /// Menu of a table or view.
    Table,
    /// Menu of a connection.
    Connection,
    /// Menu of the SQL editor.
    Editor,
    /// Export menu of a result.
    Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionPermission {
    /// Run queries that only read.
    Read,
    /// Ask to run statements that change something; each one waits for the person.
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionCommand {
    pub id: String,
    pub title: String,
    pub on: ExtensionPlace,
    /// Only in these databases: postgres, mysql… or the id of a JDBC driver.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub databases: Vec<String>,
    /// SQL to open in the editor. Without it, the command is in the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sql: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionTheme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub dark: bool,
    /// `#rrggbb` by name.
    pub colors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExtensionSnippet {
    pub prefix: String,
    pub label: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The contract it was made for.
    pub sonda: u32,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<ExtensionPermission>,
    #[serde(default)]
    pub commands: Vec<ExtensionCommand>,
    #[serde(default)]
    pub themes: Vec<ExtensionTheme>,
    #[serde(default)]
    pub snippets: Vec<ExtensionSnippet>,
    #[serde(default)]
    pub drivers: Vec<JdbcDriver>,
    /// The JavaScript file with the commands that have no `sql`.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub main: Option<String>,
}

/// An extension on this computer.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    /// Its folder, also when the manifest can't be read.
    pub id: String,
    pub enabled: bool,
    /// Where it came from: a folder or the address of a repository.
    pub source: String,
    pub manifest: Option<Manifest>,
    /// Why it can't be used.
    pub problem: Option<String>,
}

pub const COLORS: [&str; 18] = [
    "bg",
    "panel",
    "panel2",
    "panel3",
    "line",
    "lineSoft",
    "ink",
    "ink2",
    "muted",
    "faint",
    "accent",
    "accentInk",
    "teal",
    "yellow",
    "red",
    "green",
    "violet",
    "orange",
];

/// Names that also work as a folder in every system.
pub fn valid_id(id: &str) -> bool {
    (2..=60).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.ends_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A file inside the extension's folder.
pub fn valid_file(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && path
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.'))
}

/// Reads a manifest, saying what whoever wrote it has to fix.
pub fn read(text: &str) -> Result<Manifest, String> {
    let mut m: Manifest = serde_json::from_str(text).map_err(|e| format!("extension.json: {e}"))?;
    if m.sonda > API {
        return Err(crate::trf!(
            "{} precisa de um Sonda mais novo.",
            "{} needs a newer Sonda.",
            m.name
        ));
    }
    let bad = |what: &str| Err(format!("extension.json: {what}"));
    if m.sonda == 0 {
        return bad("\"sonda\" must be 1");
    }
    if !valid_id(&m.id) {
        return bad("\"id\" needs lowercase letters, numbers and hyphens");
    }
    if m.name.trim().is_empty() || m.version.trim().is_empty() {
        return bad("\"name\" and \"version\" are empty");
    }
    if let Some(main) = &m.main {
        if !valid_file(main) || !main.ends_with(".js") {
            return bad("\"main\" must be a .js file in the folder");
        }
    }
    let mut ids = vec![];
    for c in &m.commands {
        if !valid_id(&c.id) || c.title.trim().is_empty() {
            return bad(&format!("the command \"{}\" needs an id and a title", c.id));
        }
        if c.sql.is_none() && m.main.is_none() {
            return bad(&format!(
                "the command \"{}\" needs \"sql\", or the extension needs \"main\"",
                c.id
            ));
        }
        if ids.contains(&&c.id) {
            return bad(&format!("there are two commands \"{}\"", c.id));
        }
        ids.push(&c.id);
    }
    for t in &m.themes {
        let color = |v: &String| {
            v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !valid_id(&t.id) || t.name.trim().is_empty() {
            return bad(&format!("the theme \"{}\" needs an id and a name", t.id));
        }
        if let Some(c) = COLORS
            .iter()
            .find(|c| !t.colors.get(**c).is_some_and(color))
        {
            return bad(&format!(
                "the theme \"{}\" needs the color \"{c}\" as #rrggbb",
                t.id
            ));
        }
    }
    for s in &m.snippets {
        if s.prefix.is_empty()
            || !s.prefix.chars().all(|c| c.is_alphanumeric() || c == '_')
            || s.body.is_empty()
        {
            return bad(&format!(
                "the snippet \"{}\" needs a prefix with letters and a body",
                s.prefix
            ));
        }
    }
    for d in &mut m.drivers {
        if !valid_id(&d.id) {
            return bad("each driver needs an id");
        }
        for f in &d.files {
            if f.path.as_deref().is_some_and(|p| !valid_file(p)) {
                return bad(&format!(
                    "the files of the driver \"{}\" must be in the folder",
                    d.id
                ));
            }
        }
        // The same name in two extensions doesn't mix them up.
        d.id = format!("{}.{}", m.id, d.id);
        d.custom = true;
        super::jdbc::check(d)?;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(extra: &str) -> Result<Manifest, String> {
        read(&format!(
            r#"{{ "id": "demo", "name": "Demo", "version": "1.0.0", "sonda": 1 {extra} }}"#
        ))
    }

    #[test]
    fn reads_what_the_example_has() {
        let m = read(include_str!(
            "../../../../docs/example-extension/extension.json"
        ))
        .unwrap();
        assert!(!m.commands.is_empty() && !m.themes.is_empty() && !m.snippets.is_empty());
    }

    #[test]
    fn says_what_is_wrong() {
        assert!(with("").is_ok());
        for (extra, why) in [
            (r#", "main": "../a.js""#, "main"),
            (r#", "main": "a.txt""#, "main"),
            (
                r#", "commands": [{ "id": "a1", "title": "A", "on": "table" }]"#,
                "sql",
            ),
            (
                r#", "commands": [{ "id": "a1", "title": "A", "on": "moon", "sql": "x" }]"#,
                "moon",
            ),
            (r#", "permissions": ["network"]"#, "network"),
            (
                r##", "themes": [{ "id": "t1", "name": "T", "dark": true, "colors": { "bg": "#12345g" } }]"##,
                "bg",
            ),
        ] {
            let e = with(extra).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
        assert!(read(r#"{ "id": "../x", "name": "a", "version": "1", "sonda": 1 }"#).is_err());
        assert!(read(r#"{ "id": "demo", "name": "a", "version": "1", "sonda": 9 }"#).is_err());
    }
}
