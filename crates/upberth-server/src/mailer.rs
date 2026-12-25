use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD, Engine};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::warn;

use crate::config::SmtpConfig;

#[allow(deprecated)]
fn tls_connector() -> Result<TlsConnector, String> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS protocol config error: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(cfg)))
}

async fn read_smtp_reply<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0u16;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("SMTP read error: {e}"))?;
        if n == 0 {
            return Err("SMTP connection closed unexpectedly".into());
        }
        let trimmed = line.trim_end();
        if trimmed.len() >= 3 {
            if let Ok(parsed) = trimmed[..3].parse::<u16>() {
                code = parsed;
            }
        }
        full.push_str(trimmed);
        full.push('\n');
        // Multi-line responses use '-' at index 3; final line uses ' ' or ends.
        if trimmed.len() < 4 || trimmed.as_bytes()[3] != b'-' {
            break;
        }
    }
    Ok((code, full))
}

async fn send_cmd<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut BufReader<S>,
    cmd: &str,
) -> Result<(u16, String), String> {
    reader
        .get_mut()
        .write_all(format!("{cmd}\r\n").as_bytes())
        .await
        .map_err(|e| format!("SMTP write error: {e}"))?;
    reader
        .get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP flush error: {e}"))?;
    read_smtp_reply(reader).await
}

fn expect_code(reply: (u16, String), expected_prefix: u16, ctx: &str) -> Result<(), String> {
    if reply.0 / 100 == expected_prefix || reply.0 == expected_prefix {
        Ok(())
    } else {
        Err(format!("SMTP {ctx} rejected ({}): {}", reply.0, reply.1.trim()))
    }
}

fn sanitize_header(input: &str) -> String {
    input.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn build_rfc5322_message(from: &str, to: &str, subject: &str, text_body: &str) -> String {
    let from = sanitize_header(from);
    let to = sanitize_header(to);
    let subject = sanitize_header(subject);
    let safe_body = text_body
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .replace("\r\n.", "\r\n..");
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{safe_body}\r\n.\r\n"
    )
}

async fn run_smtp_session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    cfg: &SmtpConfig,
    to: &str,
    subject: &str,
    text_body: &str,
    already_greeted: bool,
) -> Result<(), String> {
    let mut reader = BufReader::new(stream);
    if !already_greeted {
        expect_code(read_smtp_reply(&mut reader).await?, 2, "greeting")?;
    }
    expect_code(send_cmd(&mut reader, "EHLO upberth.local").await?, 2, "EHLO")?;

    if let (Some(user), Some(pass)) = (
        cfg.username.as_deref().filter(|s| !s.is_empty()),
        cfg.password.as_deref().filter(|s| !s.is_empty()),
    ) {
        let token = STANDARD.encode(format!("\0{user}\0{pass}"));
        let auth_reply = send_cmd(&mut reader, &format!("AUTH PLAIN {token}")).await?;
        expect_code(auth_reply, 235, "AUTH PLAIN")?;
    }

    let envelope_from = cfg
        .from
        .split('<')
        .nth(1)
        .and_then(|s| s.split('>').next())
        .unwrap_or(&cfg.from)
        .trim();
    expect_code(
        send_cmd(&mut reader, &format!("MAIL FROM:<{envelope_from}>")).await?,
        2,
        "MAIL FROM",
    )?;
    expect_code(
        send_cmd(&mut reader, &format!("RCPT TO:<{}>", sanitize_header(to))).await?,
        2,
        "RCPT TO",
    )?;
    expect_code(send_cmd(&mut reader, "DATA").await?, 354, "DATA")?;

    let msg = build_rfc5322_message(&cfg.from, to, subject, text_body);
    reader
        .get_mut()
        .write_all(msg.as_bytes())
        .await
        .map_err(|e| format!("SMTP body write error: {e}"))?;
    reader
        .get_mut()
        .flush()
        .await
        .map_err(|e| format!("SMTP body flush error: {e}"))?;
    expect_code(read_smtp_reply(&mut reader).await?, 2, "message body")?;

    let _ = send_cmd(&mut reader, "QUIT").await;
    Ok(())
}

pub async fn send_email(
    cfg: Option<&SmtpConfig>,
    to: &str,
    subject: &str,
    text_body: &str,
) -> Result<bool, String> {
    let Some(cfg) = cfg else {
        warn!(to = %to, subject = %subject, "SMTP not configured; skipping email delivery");
        return Ok(false);
    };

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let tcp = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("SMTP connect to {addr} failed: {e}"))?;

    match cfg.tls_mode.as_str() {
        "tls" | "implicit" | "smtps" => {
            let connector = tls_connector()?;
            let server_name = rustls::pki_types::ServerName::try_from(cfg.host.clone())
                .map_err(|e| format!("Invalid SMTP TLS server name: {e}"))?;
            let tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(|e| format!("SMTP TLS handshake failed: {e}"))?;
            run_smtp_session(tls, cfg, to, subject, text_body, false).await?;
        }
        "none" | "plain" => {
            run_smtp_session(tcp, cfg, to, subject, text_body, false).await?;
        }
        _ => {
            let mut reader = BufReader::new(tcp);
            expect_code(read_smtp_reply(&mut reader).await?, 2, "greeting")?;
            expect_code(send_cmd(&mut reader, "EHLO upberth.local").await?, 2, "EHLO")?;
            expect_code(send_cmd(&mut reader, "STARTTLS").await?, 220, "STARTTLS")?;
            let tcp = reader.into_inner();
            let connector = tls_connector()?;
            let server_name = rustls::pki_types::ServerName::try_from(cfg.host.clone())
                .map_err(|e| format!("Invalid SMTP TLS server name: {e}"))?;
            let tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(|e| format!("SMTP STARTTLS handshake failed: {e}"))?;
            run_smtp_session(tls, cfg, to, subject, text_body, true).await?;
        }
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_rfc5322_message() {
        let msg = build_rfc5322_message(
            "Upberth <no-reply@example.com>",
            "user@example.com\r\nBcc: evil@example.com",
            "Reset\nPassword",
            "Line 1\n.dot-stuffed\nLine 3",
        );
        assert!(msg.contains("From: Upberth <no-reply@example.com>\r\n"));
        assert!(!msg.contains("\r\nBcc:"));
        assert!(msg.contains("Subject: Reset Password\r\n"));
        assert!(msg.contains("\r\n..dot-stuffed\r\n"));
        assert!(msg.ends_with("\r\n.\r\n"));
    }
}
