//! The certificate files of a connection, checked before the driver sees
//! them: a wrong file is easier to fix with its name in the message.

use anyhow::{anyhow, Result};

use crate::domain::model::SslFiles;
use crate::infrastructure::expand_home;

#[derive(Default)]
pub struct Pem {
    pub ca: Option<Vec<u8>>,
    /// Certificate and private key.
    pub identity: Option<(Vec<u8>, Vec<u8>)>,
}

fn file(path: &str) -> Result<Option<Vec<u8>>> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    std::fs::read(expand_home(path)).map(Some).map_err(|e| {
        anyhow!(
            "{}",
            crate::trf!(
                "Não consegui ler o arquivo {path}: {e}",
                "Couldn't read the file {path}: {e}"
            )
        )
    })
}

fn has(pem: &[u8], what: &str) -> bool {
    String::from_utf8_lossy(pem)
        .lines()
        .any(|l| l.starts_with("-----BEGIN ") && l.contains(what))
}

fn certificate(path: &str) -> Result<Option<Vec<u8>>> {
    let Some(pem) = file(path)? else {
        return Ok(None);
    };
    if !has(&pem, "CERTIFICATE") {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "{path} não é um certificado em PEM (o texto que começa com -----BEGIN CERTIFICATE-----).",
                "{path} is not a PEM certificate (the text that starts with -----BEGIN CERTIFICATE-----)."
            )
        ));
    }
    Ok(Some(pem))
}

pub fn read(files: &SslFiles) -> Result<Pem> {
    let ca = certificate(&files.ca)?;
    let identity = match (certificate(&files.cert)?, file(&files.key)?) {
        (None, None) => None,
        (Some(cert), Some(key)) => {
            if has(&key, "ENCRYPTED")
                || String::from_utf8_lossy(&key).contains("Proc-Type: 4,ENCRYPTED")
            {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "A chave {0} tem senha. Grave uma cópia sem senha: openssl pkey -in {0} -out chave.pem",
                        "The key {0} has a password. Save a copy without one: openssl pkey -in {0} -out key.pem",
                        files.key
                    )
                ));
            }
            if !has(&key, "PRIVATE KEY") {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "{} não é uma chave privada em PEM.",
                        "{} is not a PEM private key.",
                        files.key
                    )
                ));
            }
            Some((cert, key))
        }
        // The key may be in the same file as the certificate.
        (Some(cert), None) if has(&cert, "PRIVATE KEY") => Some((cert.clone(), cert)),
        _ => {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "O certificado do cliente e a chave privada andam juntos: preencha os dois.",
                    "The client certificate and its private key go together: fill in both."
                )
            ))
        }
    };
    Ok(Pem { ca, identity })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_files_are_named() {
        let dir = std::env::temp_dir().join(format!("sonda-tls-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, text: &str| {
            let p = dir.join(name);
            std::fs::write(&p, text).unwrap();
            p.display().to_string()
        };
        let cert = put(
            "c.pem",
            "-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n",
        );
        let key = put(
            "k.pem",
            "-----BEGIN PRIVATE KEY-----\nAA==\n-----END PRIVATE KEY-----\n",
        );
        let locked = put("l.pem", "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAA==\n");
        let files = |ca: &str, cert: &str, key: &str| SslFiles {
            ca: ca.into(),
            cert: cert.into(),
            key: key.into(),
        };
        assert!(read(&files(&cert, &cert, &key)).unwrap().identity.is_some());
        assert!(read(&files("", "", "")).unwrap().ca.is_none());
        assert!(read(&files(&key, "", "")).is_err());
        assert!(read(&files("", &cert, "")).is_err());
        assert!(read(&files("", &cert, &locked))
            .err()
            .unwrap()
            .to_string()
            .contains("openssl"));
        assert!(read(&files("/nao/existe", "", ""))
            .err()
            .unwrap()
            .to_string()
            .contains("/nao/existe"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
