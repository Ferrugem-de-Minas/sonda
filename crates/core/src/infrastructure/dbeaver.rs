//! Finding DBeaver's workspaces on this computer and opening the passwords
//! it saved. Its key is the same in every installation and is part of its
//! public source code; it only keeps the passwords from being read at a
//! glance.

use std::path::{Path, PathBuf};

use aes::cipher::{block_padding::Pkcs7, BlockModeDecrypt, KeyIvInit};
use anyhow::{anyhow, Result};
use serde_json::Value;

const KEY: [u8; 16] = [
    0xba, 0xbb, 0x4a, 0x9f, 0x77, 0x4a, 0xb8, 0x53, 0xc9, 0x6c, 0x2d, 0x65, 0x3d, 0xfe, 0x54, 0x4a,
];

/// Every project folder with connections, in the usual places.
fn projects() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![];
    roots.extend(dirs::data_dir().map(|d| d.join("DBeaverData")));
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join("Library/DBeaverData"));
        roots.push(home.join(".var/app/io.dbeaver.DBeaverCommunity/data/DBeaverData"));
        roots.push(home.join("snap/dbeaver-ce/current/.local/share/DBeaverData"));
        // Versions before 6.1.
        roots.push(home.join(".dbeaver4"));
    }
    let mut out = vec![];
    for root in roots {
        for workspace in folders(&root) {
            for project in folders(&workspace) {
                let place = project.join(".dbeaver");
                if place.join("data-sources.json").is_file() {
                    out.push(place);
                }
            }
            if workspace.join(".dbeaver/data-sources.json").is_file() {
                out.push(workspace.join(".dbeaver"));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn folders(at: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// `data-sources.json` and the passwords beside it.
pub struct Workspace {
    pub folder: String,
    /// Its name, unless it is the project that DBeaver creates by itself.
    pub project: String,
    pub sources: String,
    pub credentials: Option<Value>,
}

/// The workspaces found, or the one in the folder or file given.
pub fn workspaces(given: Option<&str>) -> Result<Vec<Workspace>> {
    let places = match given.map(str::trim).filter(|g| !g.is_empty()) {
        None => projects(),
        Some(g) => {
            let g = Path::new(g);
            let near = [
                g.to_path_buf(),
                g.join(".dbeaver"),
                g.join("General/.dbeaver"),
            ];
            let place = if g.is_file() {
                g.parent().map(Path::to_path_buf)
            } else {
                near.into_iter()
                    .find(|p| p.join("data-sources.json").is_file())
            };
            vec![place.ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::i18n::tr(
                        "Não há conexões do DBeaver aí. Procure a pasta que tem o arquivo data-sources.json.",
                        "There are no DBeaver connections there. Look for the folder with the file data-sources.json."
                    )
                )
            })?]
        }
    };
    places
        .into_iter()
        .map(|place| {
            Ok(Workspace {
                sources: std::fs::read_to_string(place.join("data-sources.json"))?,
                credentials: std::fs::read(place.join("credentials-config.json"))
                    .ok()
                    .and_then(|b| open(&b)),
                project: place
                    .parent()
                    .and_then(Path::file_name)
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|n| place.ends_with(".dbeaver") && n != "General")
                    .unwrap_or_default(),
                folder: place.display().to_string(),
            })
        })
        .collect()
}

/// The first block is the vector, the rest is JSON.
fn open(bytes: &[u8]) -> Option<Value> {
    let (iv, rest) = bytes.split_at_checked(16)?;
    let mut data = rest.to_vec();
    let plain = cbc::Decryptor::<aes::Aes128>::new_from_slices(&KEY, iv)
        .ok()?
        .decrypt_padded::<Pkcs7>(&mut data)
        .ok()?;
    serde_json::from_slice(plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_saved_passwords() {
        // Made with: openssl aes-128-cbc -K <key> -iv 000102…0f
        let file =
            hex::decode(include_str!("../../tests/data/dbeaver-credentials.hex").trim()).unwrap();
        let v = open(&file).unwrap();
        assert_eq!(v["a"]["#connection"]["password"], "çenha");
        assert!(open(b"not it").is_none());
    }
}
