# Upberth cargo workspace (v0.3.0)

- **Source:** https://github.com/Nxdus/upberth/blob/6c96b18f03fc403358ac1b86c30f776d36fd51fd/Cargo.toml
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** Cargo.toml

```toml
[workspace]
resolver = "2"
members = [
  "crates/upberth-protocol",
  "crates/upberth-server",
  "crates/upberth-agent",
  "crates/upberth-cli",
  "crates/upberth-updater",
]

[workspace.package]
version = "0.3.0"
edition = "2021"
rust-version = "1.85"
license = "AGPL-3.0-only"
repository = "https://github.com/Nxdus/upberth"

[workspace.dependencies]
aes-gcm = "0.10"
argon2 = "0.5"
axum = { version = "0.8", features = ["ws", "macros"] }
axum-extra = { version = "0.10", features = ["cookie"] }
base64 = "0.22"
chrono = { version = "0.4", features = ["serde"] }
futures-util = "0.3"
hex = "0.4"
hkdf = "0.12"
hmac = "0.12"
jsonwebtoken = "9"
rand = "0.8"
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sha2 = "0.10"
sqlx = { version = "0.8", default-features = false, features = ["runtime-tokio", "postgres", "migrate", "macros", "chrono", "uuid", "tls-rustls"] }
subtle = "2.6"
sysinfo = "0.33"
tokio = { version = "1", features = ["full"] }
tokio-stream = { version = "0.1", features = ["sync"] }
tokio-tungstenite = { version = "0.26", features = ["rustls-tls-webpki-roots"] }
tower = { version = "0.5", features = ["util"] }
tower-http = { version = "0.6", features = ["cors", "trace"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
uuid = { version = "1", features = ["serde", "v4"] }
```
