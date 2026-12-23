//! Going out through a proxy: SOCKS5 (RFC 1928 and 1929) and HTTP CONNECT.
//! Names are resolved by the proxy, which often is the only one that knows
//! the servers inside a network.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{anyhow, Result};
use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::domain::model::{ProxyConfig, ProxyKind};

/// Opens a connection to `host:port` through the proxy.
pub async fn dial(p: &ProxyConfig, host: &str, port: u16) -> Result<TcpStream> {
    let at = p.host.trim();
    let default = match p.kind {
        ProxyKind::Socks5 => 1080,
        ProxyKind::Http => 3128,
    };
    let at_port = p.port.unwrap_or(default);
    let steps = async {
        let mut s = TcpStream::connect((at, at_port)).await.map_err(|e| {
            anyhow!(
                "{}",
                crate::trf!(
                    "Não consegui conectar ao proxy {at}:{at_port}: {e}",
                    "Couldn't connect to the proxy {at}:{at_port}: {e}"
                )
            )
        })?;
        let _ = s.set_nodelay(true);
        match p.kind {
            ProxyKind::Socks5 => socks(&mut s, p, host, port).await?,
            ProxyKind::Http => http(&mut s, p, host, port).await?,
        }
        Ok(s)
    };
    tokio::time::timeout(Duration::from_secs(15), steps)
        .await
        .unwrap_or_else(|_| {
            Err(anyhow!(
                "{}",
                crate::trf!(
                    "O proxy {at}:{at_port} não respondeu em 15 segundos.",
                    "The proxy {at}:{at_port} didn't respond within 15 seconds."
                )
            ))
        })
}

fn not_a_proxy(p: &ProxyConfig) -> anyhow::Error {
    let kind = match p.kind {
        ProxyKind::Socks5 => "SOCKS5",
        ProxyKind::Http => "HTTP",
    };
    anyhow!(
        "{}",
        crate::trf!(
            "{} não respondeu como um proxy {kind}. Confira o tipo e a porta.",
            "{} didn't answer as a {kind} proxy. Check the type and the port.",
            p.host.trim()
        )
    )
}

fn refused_account() -> anyhow::Error {
    anyhow!(
        "{}",
        crate::trf!(
            "O proxy recusou o usuário ou a senha.",
            "The proxy refused the user or the password."
        )
    )
}

async fn socks(s: &mut TcpStream, p: &ProxyConfig, host: &str, port: u16) -> Result<()> {
    let password = p.password.as_deref().unwrap_or("");
    let account = !p.user.is_empty();
    s.write_all(if account { &[5, 2, 0, 2] } else { &[5, 1, 0] })
        .await?;
    let mut answer = [0u8; 2];
    s.read_exact(&mut answer)
        .await
        .map_err(|_| not_a_proxy(p))?;
    if answer[0] != 5 {
        return Err(not_a_proxy(p));
    }
    match answer[1] {
        0 => {}
        2 if account => {
            let (u, w) = (p.user.as_bytes(), password.as_bytes());
            if u.len() > 255 || w.len() > 255 {
                return Err(refused_account());
            }
            let mut msg = vec![1, u.len() as u8];
            msg.extend(u);
            msg.push(w.len() as u8);
            msg.extend(w);
            s.write_all(&msg).await?;
            s.read_exact(&mut answer)
                .await
                .map_err(|_| refused_account())?;
            if answer[1] != 0 {
                return Err(refused_account());
            }
        }
        _ if account => return Err(refused_account()),
        _ => {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "O proxy pede usuário e senha.",
                    "The proxy asks for a user and a password."
                )
            ))
        }
    }
    let mut msg = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            msg.push(1);
            msg.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            msg.push(4);
            msg.extend(ip.octets());
        }
        Err(_) => {
            let size = u8::try_from(host.len()).map_err(|_| anyhow!("{host}"))?;
            msg.push(3);
            msg.push(size);
            msg.extend(host.as_bytes());
        }
    }
    msg.extend(port.to_be_bytes());
    s.write_all(&msg).await?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await.map_err(|_| not_a_proxy(p))?;
    if head[1] != 0 {
        let why = match head[1] {
            2 => crate::i18n::tr("as regras dele não permitem", "its rules don't allow it"),
            3 => crate::i18n::tr("rede inalcançável", "network unreachable"),
            4 => crate::i18n::tr("servidor inalcançável", "host unreachable"),
            5 => crate::i18n::tr("conexão recusada", "connection refused"),
            6 => crate::i18n::tr("tempo esgotado", "timed out"),
            _ => crate::i18n::tr("falha geral", "general failure"),
        };
        return Err(no_way(host, port, why));
    }
    // The address it used, which nobody needs.
    let rest = match head[3] {
        1 => 4,
        4 => 16,
        _ => s.read_u8().await? as usize,
    };
    let mut skip = vec![0u8; rest + 2];
    s.read_exact(&mut skip).await?;
    Ok(())
}

fn no_way(host: &str, port: u16, why: &str) -> anyhow::Error {
    anyhow!(
        "{}",
        crate::trf!(
            "O proxy não chegou em {host}:{port}: {why}.",
            "The proxy couldn't reach {host}:{port}: {why}."
        )
    )
}

async fn http(s: &mut TcpStream, p: &ProxyConfig, host: &str, port: u16) -> Result<()> {
    if host.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(anyhow!("{host}"));
    }
    let place = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut ask = format!("CONNECT {place} HTTP/1.1\r\nHost: {place}\r\n");
    if !p.user.is_empty() {
        let account = format!("{}:{}", p.user, p.password.as_deref().unwrap_or(""));
        let account = base64::engine::general_purpose::STANDARD.encode(account);
        ask.push_str(&format!("Proxy-Authorization: Basic {account}\r\n"));
    }
    ask.push_str("\r\n");
    s.write_all(ask.as_bytes()).await?;
    // Byte by byte: what comes after the blank line belongs to the database.
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(not_a_proxy(p));
        }
        head.push(s.read_u8().await.map_err(|_| not_a_proxy(p))?);
    }
    let head = String::from_utf8_lossy(&head);
    let first = head.lines().next().unwrap_or("");
    let mut words = first.splitn(3, ' ');
    if !words.next().unwrap_or("").starts_with("HTTP/") {
        return Err(not_a_proxy(p));
    }
    match words.next().unwrap_or("") {
        c if c.starts_with('2') => Ok(()),
        "407" => Err(refused_account()),
        c => Err(no_way(
            host,
            port,
            format!("{c} {}", words.next().unwrap_or("")).trim(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A proxy with an account that answers with what was asked of it.
    async fn fake(kind: ProxyKind) -> u16 {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                match kind {
                    ProxyKind::Socks5 => {
                        let mut b = [0u8; 4];
                        s.read_exact(&mut b).await.unwrap();
                        s.write_all(&[5, 2]).await.unwrap();
                        let mut b = [0u8; 8]; // 1 3 ana 2 pw
                        s.read_exact(&mut b).await.unwrap();
                        let ok = &b[2..5] == b"ana" && &b[6..8] == b"pw";
                        s.write_all(&[1, !ok as u8]).await.unwrap();
                        if !ok {
                            continue;
                        }
                        let mut b = [0u8; 4];
                        s.read_exact(&mut b).await.unwrap();
                        let n = s.read_u8().await.unwrap() as usize;
                        let mut name = vec![0u8; n + 2];
                        s.read_exact(&mut name).await.unwrap();
                        let code = if name.starts_with(b"no.") { 4 } else { 0 };
                        s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0])
                            .await
                            .unwrap();
                        s.write_all(&name[..n]).await.unwrap();
                    }
                    ProxyKind::Http => {
                        let mut b = vec![];
                        while !b.ends_with(b"\r\n\r\n") {
                            b.push(s.read_u8().await.unwrap());
                        }
                        let text = String::from_utf8(b).unwrap();
                        let answer = if !text.contains("Basic YW5hOnB3") {
                            "407 Proxy Authentication Required"
                        } else if text.contains("CONNECT no.") {
                            "502 Bad Gateway"
                        } else {
                            "200 OK"
                        };
                        s.write_all(
                            format!("HTTP/1.1 {answer}\r\nX: y\r\n\r\ndb.inside").as_bytes(),
                        )
                        .await
                        .unwrap();
                    }
                }
            }
        });
        port
    }

    #[tokio::test]
    async fn both_kinds_reach_the_server_by_name() {
        for kind in [ProxyKind::Socks5, ProxyKind::Http] {
            let port = fake(kind).await;
            let mut p = ProxyConfig {
                kind,
                host: "127.0.0.1".into(),
                port: Some(port),
                user: "ana".into(),
                password: Some("pw".into()),
            };
            let mut s = dial(&p, "db.inside", 5432).await.unwrap();
            let mut b = [0u8; 9];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!(&b, b"db.inside");
            let e = dial(&p, "no.inside", 5432).await.unwrap_err();
            assert!(e.to_string().contains("no.inside:5432"), "{e}");
            p.password = Some("xx".into());
            let e = dial(&p, "db.inside", 5432).await.unwrap_err();
            assert_eq!(e.to_string(), refused_account().to_string());
        }
    }
}
