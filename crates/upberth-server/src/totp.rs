use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha1::Sha1;
use subtle::ConstantTimeEq;

type HmacSha1 = Hmac<Sha1>;

pub const TOTP_PERIOD_SECS: u64 = 30;
pub const TOTP_DIGITS: u32 = 6;

pub fn generate_secret_base32() -> String {
    let mut bytes = [0u8; 20];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    BASE32_NOPAD.encode(&bytes)
}

pub fn build_otpauth_uri(issuer: &str, email: &str, secret_base32: &str) -> String {
    let enc_issuer = uri_encode(issuer);
    let enc_account = uri_encode(email);
    format!(
        "otpauth://totp/{enc_issuer}:{enc_account}?secret={secret_base32}&issuer={enc_issuer}&algorithm=SHA1&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECS}"
    )
}

pub fn totp_at(secret_base32: &str, unix_secs: u64) -> Result<String, String> {
    let cleaned = secret_base32
        .trim()
        .replace([' ', '-'], "")
        .to_ascii_uppercase();
    let key = BASE32_NOPAD
        .decode(cleaned.as_bytes())
        .map_err(|e| format!("Invalid TOTP secret: {e}"))?;
    let counter = unix_secs / TOTP_PERIOD_SECS;
    let mut mac = HmacSha1::new_from_slice(&key).map_err(|e| e.to_string())?;
    mac.update(&counter.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = (hash[19] & 0x0f) as usize;
    let binary = ((u32::from(hash[offset]) & 0x7f) << 24)
        | (u32::from(hash[offset + 1]) << 16)
        | (u32::from(hash[offset + 2]) << 8)
        | u32::from(hash[offset + 3]);
    let code = binary % 10u32.pow(TOTP_DIGITS);
    Ok(format!("{code:06}"))
}

pub fn verify_totp_code(secret_base32: &str, code: &str, unix_secs: u64) -> bool {
    let normalized: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if normalized.len() != TOTP_DIGITS as usize {
        return false;
    }
    for delta in [-1i64, 0, 1] {
        let shifted = (unix_secs as i64).saturating_add(delta * TOTP_PERIOD_SECS as i64);
        if shifted < 0 {
            continue;
        }
        if let Ok(expected) = totp_at(secret_base32, shifted as u64) {
            if bool::from(expected.as_bytes().ct_eq(normalized.as_bytes())) {
                return true;
            }
        }
    }
    false
}

pub fn generate_recovery_codes(count: usize) -> Vec<String> {
    let mut codes = Vec::with_capacity(count);
    for _ in 0..count {
        let mut raw = [0u8; 5];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        let hex_str = hex::encode(raw).to_ascii_uppercase();
        codes.push(format!("{}-{}", &hex_str[..5], &hex_str[5..]));
    }
    codes
}

pub fn normalize_recovery_code(raw: &str) -> String {
    raw.trim()
        .replace(['-', ' '], "")
        .to_ascii_uppercase()
}

fn uri_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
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

    #[test]
    fn matches_rfc6238_sha1_vector() {
        // RFC 6238 test secret "12345678901234567890" base32-encoded
        let secret = BASE32_NOPAD.encode(b"12345678901234567890");
        assert_eq!(totp_at(&secret, 59).unwrap(), "287082");
        assert_eq!(totp_at(&secret, 1_111_111_109).unwrap(), "081804");
        assert!(verify_totp_code(&secret, "287082", 59));
        assert!(verify_totp_code(&secret, "287082", 89)); // +1 skew
        assert!(!verify_totp_code(&secret, "287082", 120)); // beyond skew
        assert!(!verify_totp_code(&secret, "000000", 59));
    }

    #[test]
    fn generates_unique_recovery_codes_and_otpauth_uri() {
        let codes = generate_recovery_codes(8);
        assert_eq!(codes.len(), 8);
        assert_eq!(normalize_recovery_code(&codes[0]).len(), 10);
        let uri = build_otpauth_uri("Upberth", "admin@upberth.dev", "JBSWY3DPEHPK3PXP");
        assert!(uri.starts_with("otpauth://totp/Upberth:admin%40upberth.dev?secret=JBSWY3DPEHPK3PXP"));
    }
}
