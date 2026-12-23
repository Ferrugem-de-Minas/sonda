//! Where saved passwords live: the system keychain (Keychain on macOS,
//! Credential Manager on Windows, Secret Service such as GNOME Keyring or
//! KWallet on Linux), or the connections file when no keychain answers.
//!
//! Each connection gets one keychain entry, service `sonda` and account the
//! connection id, holding its database password and SSH secrets as JSON.
//! The connections file then keeps no secret at all.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::domain::jdbc::secret_property;
use crate::domain::model::ConnectionConfig;

const SERVICE: &str = "sonda";

/// The secrets of one connection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Secrets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_passphrase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_password: Option<String>,
    /// Settings of a JDBC driver that hold a secret, such as a token.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub jdbc: BTreeMap<String, String>,
}

impl Secrets {
    pub fn is_empty(&self) -> bool {
        let none = |s: &Option<String>| s.as_deref().is_none_or(str::is_empty);
        none(&self.password)
            && none(&self.ssh_password)
            && none(&self.ssh_passphrase)
            && none(&self.proxy_password)
            && self.jdbc.is_empty()
    }

    /// Moves the secrets out of a connection, leaving it with none.
    pub fn take(c: &mut ConnectionConfig) -> Self {
        let keep = |s: Option<String>| s.filter(|s| !s.is_empty());
        let mut out = Secrets {
            password: keep(c.password.take()),
            ..Default::default()
        };
        if let Some(ssh) = c.ssh.as_mut() {
            out.ssh_password = keep(ssh.password.take());
            out.ssh_passphrase = keep(ssh.passphrase.take());
        }
        if let Some(proxy) = c.proxy.as_mut() {
            out.proxy_password = keep(proxy.password.take());
        }
        if let Some(jdbc) = c.jdbc.as_mut() {
            // The name stays, so the connection still shows the setting.
            for (name, value) in jdbc
                .properties
                .iter_mut()
                .filter(|(n, _)| secret_property(n))
            {
                if !value.is_empty() {
                    out.jdbc.insert(name.clone(), std::mem::take(value));
                }
            }
        }
        out
    }

    /// Puts the secrets back where the connection keeps none.
    pub fn fill(self, c: &mut ConnectionConfig) {
        let empty = |s: &Option<String>| s.as_deref().is_none_or(str::is_empty);
        if empty(&c.password) {
            c.password = self.password;
        }
        if let Some(ssh) = c.ssh.as_mut() {
            if empty(&ssh.password) {
                ssh.password = self.ssh_password;
            }
            if empty(&ssh.passphrase) {
                ssh.passphrase = self.ssh_passphrase;
            }
        }
        if let Some(proxy) = c.proxy.as_mut().filter(|p| empty(&p.password)) {
            proxy.password = self.proxy_password;
        }
        if let Some(jdbc) = c.jdbc.as_mut() {
            for (name, value) in self.jdbc {
                match jdbc.properties.get_mut(&name) {
                    Some(v) if v.is_empty() => *v = value,
                    _ => {}
                }
            }
        }
    }
}

/// The place the secrets of the saved connections are kept.
pub trait SecretStore: Send + Sync {
    fn get(&self, id: &str) -> Result<Option<Secrets>, String>;
    fn set(&self, id: &str, s: &Secrets) -> Result<(), String>;
    fn delete(&self, id: &str) -> Result<(), String>;
}

/// The operating system's keychain.
pub struct Keychain;

impl Keychain {
    fn entry(id: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, id).map_err(|e| e.to_string())
    }

    /// Whether a keychain answers at all: reading an entry that is not there
    /// must say "no entry", not fail.
    pub fn available() -> bool {
        match Self::entry("__sonda_probe__")
            .and_then(|e| e.get_password().map_err(|e| e.to_string()))
        {
            Ok(_) => true,
            Err(e) => e == keyring::Error::NoEntry.to_string(),
        }
    }
}

impl SecretStore for Keychain {
    fn get(&self, id: &str) -> Result<Option<Secrets>, String> {
        match Self::entry(id)?.get_password() {
            Ok(raw) => Ok(serde_json::from_str(&raw).ok()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn set(&self, id: &str, s: &Secrets) -> Result<(), String> {
        let raw = serde_json::to_string(s).map_err(|e| e.to_string())?;
        Self::entry(id)?
            .set_password(&raw)
            .map_err(|e| e.to_string())
    }

    fn delete(&self, id: &str) -> Result<(), String> {
        match Self::entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Keeps the secrets in memory; for tests.
#[derive(Default)]
pub struct MemoryStore(pub Mutex<HashMap<String, Secrets>>);

impl SecretStore for MemoryStore {
    fn get(&self, id: &str) -> Result<Option<Secrets>, String> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, s: &Secrets) -> Result<(), String> {
        self.0.lock().unwrap().insert(id.into(), s.clone());
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
}

/// A keychain behind a cache, so listing connections does not ask the
/// keychain each time. When the keychain stops answering, secrets go back
/// to the file rather than being lost.
pub struct Vault {
    store: Option<Box<dyn SecretStore>>,
    cache: Mutex<HashMap<String, Secrets>>,
    /// Why the keychain is not being used, when it was meant to be.
    failed: Mutex<Option<String>>,
}

impl Vault {
    /// Secrets stay in the connections file.
    pub fn file() -> Self {
        Self {
            store: None,
            cache: Mutex::default(),
            failed: Mutex::default(),
        }
    }

    pub fn with(store: Box<dyn SecretStore>) -> Self {
        Self {
            store: Some(store),
            ..Self::file()
        }
    }

    /// The system keychain when one answers, otherwise the file.
    pub fn system() -> Self {
        if Keychain::available() {
            Self::with(Box::new(Keychain))
        } else {
            let v = Self::file();
            *v.failed.lock().unwrap() = Some(
                crate::i18n::tr(
                    "nenhum chaveiro do sistema respondeu",
                    "no system keychain responded",
                )
                .into(),
            );
            v
        }
    }

    pub fn uses_keychain(&self) -> bool {
        self.store.is_some() && self.failed.lock().unwrap().is_none()
    }

    pub fn problem(&self) -> Option<String> {
        self.failed.lock().unwrap().clone()
    }

    fn fail(&self, why: String) {
        let mut f = self.failed.lock().unwrap();
        if f.is_none() {
            *f = Some(why);
        }
    }

    /// Fills in the secrets of connections read from the file. A connection
    /// that still has secrets in the file (written before the keychain was
    /// used) keeps them until the next save moves them.
    pub fn fill(&self, list: &mut [ConnectionConfig]) {
        if !self.uses_keychain() {
            return;
        }
        let store = self.store.as_ref().unwrap();
        let mut cache = self.cache.lock().unwrap();
        for c in list.iter_mut() {
            let s = match cache.get(&c.id) {
                Some(s) => s.clone(),
                None => match store.get(&c.id) {
                    Ok(s) => {
                        let s = s.unwrap_or_default();
                        cache.insert(c.id.clone(), s.clone());
                        s
                    }
                    Err(e) => {
                        drop(cache);
                        self.fail(e);
                        return;
                    }
                },
            };
            s.fill(c);
        }
    }

    /// Takes the secrets out of the list about to be written to the file and
    /// puts them in the keychain. Entries of connections no longer in the
    /// list are removed. When the keychain fails, the list keeps its secrets
    /// and goes to the file as before.
    pub fn strip(&self, list: &mut [ConnectionConfig]) {
        if !self.uses_keychain() {
            return;
        }
        let store = self.store.as_ref().unwrap();
        let mut cache = self.cache.lock().unwrap();
        for c in list.iter() {
            let mut copy = c.clone();
            let s = Secrets::take(&mut copy);
            if cache.get(&c.id) != Some(&s) {
                let r = if s.is_empty() {
                    store.delete(&c.id)
                } else {
                    store.set(&c.id, &s)
                };
                if let Err(e) = r {
                    drop(cache);
                    self.fail(e);
                    return;
                }
                cache.insert(c.id.clone(), s);
            }
        }
        let gone: Vec<String> = cache
            .keys()
            .filter(|k| !list.iter().any(|c| &c.id == *k))
            .cloned()
            .collect();
        for id in gone {
            if store.delete(&id).is_ok() {
                cache.remove(&id);
            }
        }
        drop(cache);
        for c in list.iter_mut() {
            Secrets::take(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::SshConfig;
    use std::sync::Arc;

    struct Shared(Arc<MemoryStore>);
    impl SecretStore for Shared {
        fn get(&self, id: &str) -> Result<Option<Secrets>, String> {
            self.0.get(id)
        }
        fn set(&self, id: &str, s: &Secrets) -> Result<(), String> {
            self.0.set(id, s)
        }
        fn delete(&self, id: &str) -> Result<(), String> {
            self.0.delete(id)
        }
    }

    fn conn(id: &str, pw: Option<&str>, ssh: Option<&str>) -> ConnectionConfig {
        ConnectionConfig {
            id: id.into(),
            password: pw.map(Into::into),
            save_password: true,
            ssh: ssh.map(|p| SshConfig {
                host: "h".into(),
                password: Some(p.into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn secrets_move_to_the_keychain_and_come_back() {
        let mem = Arc::new(MemoryStore::default());
        let v = Vault::with(Box::new(Shared(mem.clone())));
        let mut list = vec![conn("a", Some("s1"), Some("t1")), conn("b", None, None)];
        v.strip(&mut list);
        assert!(list[0].password.is_none());
        assert!(list[0].ssh.as_ref().unwrap().password.is_none());
        let on_disk = serde_json::to_string(&list).unwrap();
        assert!(!on_disk.contains("s1") && !on_disk.contains("t1"));
        assert_eq!(
            mem.get("a").unwrap().unwrap().password.as_deref(),
            Some("s1")
        );
        assert!(mem.get("b").unwrap().is_none());

        // A fresh vault (next start) reads them back.
        let v2 = Vault::with(Box::new(Shared(mem.clone())));
        v2.fill(&mut list);
        assert_eq!(list[0].password.as_deref(), Some("s1"));
        assert_eq!(
            list[0].ssh.as_ref().unwrap().password.as_deref(),
            Some("t1")
        );

        // Removing a connection removes its entry.
        let mut rest = vec![list[1].clone()];
        v2.strip(&mut rest);
        assert!(mem.get("a").unwrap().is_none());
    }

    #[test]
    fn a_file_vault_leaves_the_list_alone() {
        let v = Vault::file();
        let mut list = vec![conn("a", Some("s1"), None)];
        v.strip(&mut list);
        assert_eq!(list[0].password.as_deref(), Some("s1"));
        assert!(!v.uses_keychain());
    }

    struct Broken;
    impl SecretStore for Broken {
        fn get(&self, _: &str) -> Result<Option<Secrets>, String> {
            Err("trancado".into())
        }
        fn set(&self, _: &str, _: &Secrets) -> Result<(), String> {
            Err("trancado".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err("trancado".into())
        }
    }

    #[test]
    fn a_failing_keychain_falls_back_to_the_file() {
        let v = Vault::with(Box::new(Broken));
        let mut list = vec![conn("a", Some("s1"), None)];
        v.strip(&mut list);
        assert_eq!(list[0].password.as_deref(), Some("s1"));
        assert!(!v.uses_keychain());
        assert_eq!(v.problem().as_deref(), Some("trancado"));
    }
}
