use std::time::Duration;

use chrono::Utc;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub fn sign_webhook_payload(secret: &str, body: &[u8]) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts keys of any length");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

pub fn format_channel_payload(kind: &str, title: &str, message: &str) -> serde_json::Value {
    match kind {
        "discord" => json!({
            "content": format!("**[Upberth] {title}**\n{message}")
        }),
        "slack" => json!({
            "text": format!("*[Upberth] {title}*\n{message}")
        }),
        _ => json!({
            "source": "upberth",
            "title": title,
            "message": message,
            "timestamp": Utc::now().to_rfc3339(),
        }),
    }
}

pub async fn send_notification(
    kind: &str,
    target_url: &str,
    signing_secret: Option<&str>,
    title: &str,
    message: &str,
) -> Result<(), String> {
    let payload = format_channel_payload(kind, title, message);
    let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client
        .post(target_url)
        .header("Content-Type", "application/json")
        .header("X-Upberth-Event", "notification");

    if let Some(secret) = signing_secret.filter(|s| !s.is_empty()) {
        req = req.header("X-Upberth-Signature-256", sign_webhook_payload(secret, &body));
    }

    let resp = req
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Webhook HTTP error: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Webhook endpoint returned HTTP {}", resp.status()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_discord_slack_and_signed_webhook_payloads() {
        let d = format_channel_payload("discord", "Alert", "CPU high");
        assert!(d["content"].as_str().unwrap().contains("CPU high"));

        let s = format_channel_payload("slack", "Alert", "RAM high");
        assert!(s["text"].as_str().unwrap().contains("RAM high"));

        let sig = sign_webhook_payload("secret-key", br#"{"ok":true}"#);
        assert!(sig.starts_with("sha256="));
        assert_eq!(sig.len(), 7 + 64);
    }
}
