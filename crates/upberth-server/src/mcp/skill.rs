use axum::{
    extract::{Path, Query},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::json;

pub struct SkillFile {
    pub path: &'static str,
    pub section: Option<&'static str>,
    pub title: &'static str,
    pub content: &'static str,
}

pub const SKILL_FILES: &[SkillFile] = &[
    SkillFile {
        path: "upberth/SKILL.md",
        section: None,
        title: "Upberth MCP Operator Skill",
        content: include_str!("../../../../skills/upberth/SKILL.md"),
    },
    SkillFile {
        path: "upberth/references/clients.md",
        section: Some("clients"),
        title: "Client Setup Guides",
        content: include_str!("../../../../skills/upberth/references/clients.md"),
    },
    SkillFile {
        path: "upberth/references/deploy-and-runtime.md",
        section: Some("deploy-and-runtime"),
        title: "Deployments, Compose, Templates, Ports & Runtime Exec",
        content: include_str!("../../../../skills/upberth/references/deploy-and-runtime.md"),
    },
    SkillFile {
        path: "upberth/references/env-and-secrets.md",
        section: Some("env-and-secrets"),
        title: "Environment Variables, Secrets, Service Links & Registries",
        content: include_str!("../../../../skills/upberth/references/env-and-secrets.md"),
    },
    SkillFile {
        path: "upberth/references/domains-and-networking.md",
        section: Some("domains-and-networking"),
        title: "Domains, Caddy Routes, DNS Verification & Tailscale",
        content: include_str!("../../../../skills/upberth/references/domains-and-networking.md"),
    },
    SkillFile {
        path: "upberth/references/ops-backups-and-alerts.md",
        section: Some("ops-backups-and-alerts"),
        title: "Nodes, Host Containers, Cleanup, Backups, Alerts & Updates",
        content: include_str!("../../../../skills/upberth/references/ops-backups-and-alerts.md"),
    },
];

pub fn main_skill_markdown() -> &'static str {
    SKILL_FILES[0].content
}

pub fn reference_markdown(section: &str) -> Option<&'static str> {
    let normalized = section.trim().trim_end_matches(".md");
    SKILL_FILES
        .iter()
        .find(|f| f.section == Some(normalized))
        .map(|f| f.content)
}

#[derive(Debug, Deserialize)]
pub struct SkillQuery {
    pub format: Option<String>,
}

pub async fn get_skill(Query(q): Query<SkillQuery>) -> Response {
    match q.format.as_deref().unwrap_or("markdown") {
        "json" => {
            let files: Vec<_> = SKILL_FILES
                .iter()
                .map(|f| {
                    json!({
                        "path": f.path,
                        "section": f.section,
                        "title": f.title,
                        "content": f.content,
                    })
                })
                .collect();
            Json(json!({
                "name": "upberth",
                "version": env!("CARGO_PKG_VERSION"),
                "files": files,
            }))
            .into_response()
        }
        "zip" => {
            let archive = build_stored_zip(
                SKILL_FILES
                    .iter()
                    .map(|f| (f.path, f.content.as_bytes()))
                    .collect(),
            );
            (
                [
                    (header::CONTENT_TYPE, "application/zip"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"upberth-skill.zip\"",
                    ),
                ],
                archive,
            )
                .into_response()
        }
        _ => (
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            main_skill_markdown(),
        )
            .into_response(),
    }
}

pub async fn get_skill_section(Path(section): Path<String>) -> Response {
    match reference_markdown(&section) {
        Some(content) => (
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            content,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown skill section: {section}") })),
        )
            .into_response(),
    }
}

/// Minimal pure-Rust CRC32 (IEEE 802.3) for uncompressed ZIP archives.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Builds a valid uncompressed (STORE) ZIP archive with zero external crates.
pub fn build_stored_zip(entries: Vec<(&str, &[u8])>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (name, data) in &entries {
        let name_bytes = name.as_bytes();
        let checksum = crc32(data);
        let len = data.len() as u32;
        let offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&0u16.to_le_bytes()); // STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8
        central.extend_from_slice(&0u16.to_le_bytes()); // STORE
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&checksum.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&len.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // int attr
        central.extend_from_slice(&0u32.to_le_bytes()); // ext attr
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
