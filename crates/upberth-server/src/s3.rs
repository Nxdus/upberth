use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct S3Credentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    #[serde(default = "default_region")]
    pub region: String,
}

fn default_region() -> String {
    "us-east-1".to_string()
}

impl S3Credentials {
    pub fn from_parts(
        access_key_id: impl Into<String>,
        secret_access_key: impl Into<String>,
        region: Option<String>,
    ) -> Result<Self, String> {
        let access_key_id = access_key_id.into().trim().to_string();
        let secret_access_key = secret_access_key.into().trim().to_string();
        if access_key_id.is_empty() || secret_access_key.is_empty() {
            return Err("Both S3 access key ID and secret access key are required".into());
        }
        let region = region
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .unwrap_or_else(default_region);
        Ok(Self {
            access_key_id,
            secret_access_key,
            region,
        })
    }

    pub fn parse_stored(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if let Ok(parsed) = serde_json::from_str::<S3Credentials>(trimmed) {
            return Self::from_parts(
                parsed.access_key_id,
                parsed.secret_access_key,
                Some(parsed.region),
            );
        }
        if let Some((access_key, secret_key)) = trimmed.split_once(':') {
            return Self::from_parts(access_key, secret_key, None);
        }
        Err("Stored S3 credentials must be JSON {access_key_id, secret_access_key, region} or access_key:secret_key".into())
    }
}

#[derive(Debug, Clone)]
pub struct S3Target<'a> {
    pub endpoint: Option<&'a str>,
    pub bucket: &'a str,
    pub key: &'a str,
    pub creds: &'a S3Credentials,
}

pub fn presign_url(
    method: &str,
    target: &S3Target<'_>,
    expires_secs: u32,
    now: DateTime<Utc>,
) -> Result<String, String> {
    let bucket = target.bucket.trim().trim_matches('/');
    if bucket.is_empty() {
        return Err("S3 bucket cannot be empty".into());
    }
    let key = target.key.trim().trim_start_matches('/');
    if key.is_empty() {
        return Err("S3 object key cannot be empty".into());
    }

    let (scheme, host, base_path) = match target.endpoint.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => parse_endpoint(raw)?,
        None => (
            "https".to_string(),
            format!("s3.{}.amazonaws.com", target.creds.region),
            String::new(),
        ),
    };

    let full_path = if base_path.is_empty() {
        format!("/{bucket}/{key}")
    } else {
        format!("{base_path}/{bucket}/{key}")
    };
    let canonical_uri = aws_uri_encode(&full_path, false);

    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let scope = format!("{date_stamp}/{}/s3/aws4_request", target.creds.region);
    let credential = format!("{}/{scope}", target.creds.access_key_id);
    let expires = expires_secs.clamp(1, 604_800).to_string();

    let mut params = [
        ("X-Amz-Algorithm", "AWS4-HMAC-SHA256".to_string()),
        ("X-Amz-Credential", credential),
        ("X-Amz-Date", amz_date.clone()),
        ("X-Amz-Expires", expires),
        ("X-Amz-SignedHeaders", "host".to_string()),
    ];
    params.sort_by(|a, b| a.0.cmp(b.0));

    let canonical_query = params
        .iter()
        .map(|(k, v)| format!("{}={}", aws_uri_encode(k, true), aws_uri_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&");

    let canonical_headers = format!("host:{host}\n");
    let canonical_request = format!(
        "{}\n{}\n{}\n{}\nhost\nUNSIGNED-PAYLOAD",
        method.to_ascii_uppercase(),
        canonical_uri,
        canonical_query,
        canonical_headers
    );
    let canonical_request_hash = hex::encode(Sha256::digest(canonical_request.as_bytes()));

    let string_to_sign =
        format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{canonical_request_hash}");

    let k_date = hmac_sha256(
        format!("AWS4{}", target.creds.secret_access_key).as_bytes(),
        date_stamp.as_bytes(),
    )?;
    let k_region = hmac_sha256(&k_date, target.creds.region.as_bytes())?;
    let k_service = hmac_sha256(&k_region, b"s3")?;
    let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes())?);

    Ok(format!(
        "{scheme}://{host}{canonical_uri}?{canonical_query}&X-Amz-Signature={signature}"
    ))
}

pub async fn delete_object(target: &S3Target<'_>) -> Result<(), String> {
    let url = presign_url("DELETE", target, 60, Utc::now())?;
    let resp = reqwest::Client::new()
        .delete(url)
        .send()
        .await
        .map_err(|e| format!("S3 DELETE request failed: {e}"))?;
    if resp.status().is_success() || resp.status().as_u16() == 404 {
        return Ok(());
    }
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    Err(format!("S3 DELETE returned HTTP {status}: {body}"))
}

fn parse_endpoint(raw: &str) -> Result<(String, String, String), String> {
    let (scheme, rest) = if let Some(r) = raw.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = raw.strip_prefix("http://") {
        ("http", r)
    } else {
        ("https", raw)
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].trim_end_matches('/')),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err(format!("Invalid S3 endpoint: {raw}"));
    }
    Ok((scheme.to_string(), authority.to_string(), path.to_string()))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac =
        HmacSha256::new_from_slice(key).map_err(|e| format!("HMAC init failed: {e}"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn aws_uri_encode(input: &str, encode_slash: bool) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~')
            || (!encode_slash && byte == b'/');
        if keep {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn presigns_custom_path_style_endpoint() {
        let creds = S3Credentials::from_parts("AKIAEXAMPLE", "secret123", Some("us-east-1".into()))
            .unwrap();
        let target = S3Target {
            endpoint: Some("http://127.0.0.1:18333/"),
            bucket: "upberth-backups",
            key: "upberth-backups/pg-main/20261224T020000Z.dump",
            creds: &creds,
        };
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 2, 0, 0).unwrap();
        let url = presign_url("PUT", &target, 900, now).unwrap();

        assert!(url.starts_with(
            "http://127.0.0.1:18333/upberth-backups/upberth-backups/pg-main/20261224T020000Z.dump?"
        ));
        assert!(url.contains("X-Amz-Algorithm=AWS4-HMAC-SHA256"));
        assert!(url.contains("X-Amz-Credential=AKIAEXAMPLE%2F20261224%2Fus-east-1%2Fs3%2Faws4_request"));
        assert!(url.contains("X-Amz-Date=20261224T020000Z"));
        assert!(url.contains("X-Amz-Expires=900"));
        assert!(url.contains("X-Amz-SignedHeaders=host"));
        assert!(url.contains("&X-Amz-Signature="));
        let sig = url.split("&X-Amz-Signature=").nth(1).unwrap();
        assert_eq!(sig.len(), 64);
    }

    #[test]
    fn presigns_default_aws_endpoint_and_parses_credentials() {
        let creds = S3Credentials::parse_stored("my-key:my-secret").unwrap();
        assert_eq!(creds.access_key_id, "my-key");
        assert_eq!(creds.secret_access_key, "my-secret");
        assert_eq!(creds.region, "us-east-1");

        let json_creds = S3Credentials::parse_stored(
            r#"{"access_key_id":"ak","secret_access_key":"sk","region":"ap-southeast-1"}"#,
        )
        .unwrap();
        let target = S3Target {
            endpoint: None,
            bucket: "prod-bk",
            key: "db/a b.dump",
            creds: &json_creds,
        };
        let now = Utc.with_ymd_and_hms(2026, 12, 24, 2, 0, 0).unwrap();
        let url = presign_url("GET", &target, 300, now).unwrap();
        assert!(url.starts_with("https://s3.ap-southeast-1.amazonaws.com/prod-bk/db/a%20b.dump?"));
        assert!(url.contains("X-Amz-Credential=ak%2F20261224%2Fap-southeast-1%2Fs3%2Faws4_request"));
    }
}
