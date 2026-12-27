use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use tokio::process::Command;
use upberth_protocol::{HostListeningPort, HostListeningPortsResponse};
use uuid::Uuid;

pub async fn list_host_listening_ports(request_id: Uuid) -> HostListeningPortsResponse {
    match collect_listening_ports().await {
        Ok(ports) => HostListeningPortsResponse {
            request_id,
            success: true,
            ports,
            error: None,
        },
        Err(err) => HostListeningPortsResponse {
            request_id,
            success: false,
            ports: Vec::new(),
            error: Some(err),
        },
    }
}

#[cfg(target_os = "linux")]
async fn collect_listening_ports() -> Result<Vec<HostListeningPort>, String> {
    if let Ok(ports) = collect_via_ss().await {
        if !ports.is_empty() {
            return Ok(dedupe_ports(ports));
        }
    }
    collect_via_proc_net().await.map(dedupe_ports)
}

#[cfg(target_os = "windows")]
async fn collect_listening_ports() -> Result<Vec<HostListeningPort>, String> {
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new("netstat")
            .args(["-ano"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "netstat -ano timed out".to_string())?
    .map_err(|e| format!("Failed to run netstat: {e}"))?;

    if !out.status.success() {
        return Err(format!("netstat exited with {}", out.status));
    }

    let pid_names = collect_windows_pid_names().await.unwrap_or_default();
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(dedupe_ports(parse_windows_netstat(&stdout, &pid_names)))
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
async fn collect_listening_ports() -> Result<Vec<HostListeningPort>, String> {
    Ok(Vec::new())
}

#[cfg(target_os = "linux")]
async fn collect_via_ss() -> Result<Vec<HostListeningPort>, String> {
    let out = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new("ss")
            .args(["-H", "-tulnp"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "ss timed out".to_string())?
    .map_err(|e| format!("Failed to execute ss: {e}"))?;

    let stdout = if out.status.success() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        let fallback = tokio::time::timeout(
            Duration::from_secs(10),
            Command::new("ss")
                .args(["-H", "-tuln"])
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| "ss fallback timed out".to_string())?
        .map_err(|e| format!("Failed to execute ss fallback: {e}"))?;
        if !fallback.status.success() {
            return Err(format!("ss exited with {}", fallback.status));
        }
        String::from_utf8_lossy(&fallback.stdout).to_string()
    };

    Ok(parse_ss_output(&stdout))
}

#[cfg(target_os = "linux")]
async fn collect_via_proc_net() -> Result<Vec<HostListeningPort>, String> {
    let mut ports = Vec::new();
    for (path, proto, is_v6) in [
        ("/proc/net/tcp", "tcp", false),
        ("/proc/net/tcp6", "tcp", true),
        ("/proc/net/udp", "udp", false),
        ("/proc/net/udp6", "udp", true),
    ] {
        if let Ok(content) = tokio::fs::read_to_string(path).await {
            ports.extend(parse_proc_net(&content, proto, is_v6));
        }
    }
    Ok(ports)
}

#[cfg(target_os = "windows")]
async fn collect_windows_pid_names() -> Option<HashMap<u32, String>> {
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut map = HashMap::new();
    for line in stdout.lines() {
        let mut parts = line.split("\",\"");
        let name = parts.next()?.trim_matches('"').trim();
        let pid_str = parts.next()?.trim_matches('"').trim();
        if let Ok(pid) = pid_str.parse::<u32>() {
            if !name.is_empty() {
                map.insert(pid, name.to_string());
            }
        }
    }
    Some(map)
}

fn split_host_port(addr: &str) -> Option<(String, u16)> {
    let trimmed = addr.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip Linux interface scope suffix like %eth0 or %lo
    let (host_part, port_part) = trimmed.rsplit_once(':')?;
    let port = port_part.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    let cleaned_host = host_part
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split('%')
        .next()
        .unwrap_or("")
        .trim();
    let local_ip = match cleaned_host {
        "" | "*" => "0.0.0.0".to_string(),
        other => other.to_string(),
    };
    Some((local_ip, port))
}

#[cfg(any(target_os = "linux", test))]
fn parse_ss_process(rest: &str) -> (Option<u32>, Option<String>) {
    // Example: users:(("nginx",pid=1234,fd=6),("nginx",pid=1235,fd=6))
    let Some(start) = rest.find("users:((") else {
        return (None, None);
    };
    let slice = &rest[start + 8..];
    let process_name = slice
        .strip_prefix('"')
        .and_then(|s| s.split_once('"'))
        .map(|(name, _)| name.trim().to_string())
        .filter(|s| !s.is_empty());
    let pid = slice.find("pid=").and_then(|idx| {
        let digits: String = slice[idx + 4..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u32>().ok()
    });
    (pid, process_name)
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_ss_output(output: &str) -> Vec<HostListeningPort> {
    let mut results = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let proto_raw = cols[0].to_ascii_lowercase();
        let protocol = if proto_raw.starts_with("tcp") {
            "tcp"
        } else if proto_raw.starts_with("udp") {
            "udp"
        } else {
            continue;
        };
        let state = cols[1].to_ascii_uppercase();
        if protocol == "tcp" && state != "LISTEN" {
            continue;
        }
        if protocol == "udp" && !matches!(state.as_str(), "UNCONN" | "LISTEN") {
            continue;
        }
        let Some((local_ip, port)) = split_host_port(cols[4]) else {
            continue;
        };
        let (pid, process_name) = if cols.len() > 6 {
            parse_ss_process(&cols[6..].join(" "))
        } else {
            (None, None)
        };
        results.push(HostListeningPort {
            protocol: protocol.to_string(),
            local_ip,
            port,
            pid,
            process_name,
        });
    }
    results
}

#[cfg(any(target_os = "linux", test))]
fn decode_proc_ip(hex_ip: &str, is_v6: bool) -> Option<String> {
    if !is_v6 {
        if hex_ip.len() != 8 {
            return None;
        }
        let raw = u32::from_str_radix(hex_ip, 16).ok()?;
        let bytes = raw.to_ne_bytes();
        let ip = std::net::Ipv4Addr::from(bytes);
        return Some(ip.to_string());
    }
    if hex_ip.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for chunk in 0..4 {
        let word = u32::from_str_radix(&hex_ip[chunk * 8..(chunk + 1) * 8], 16).ok()?;
        bytes[chunk * 4..(chunk + 1) * 4].copy_from_slice(&word.to_ne_bytes());
    }
    let ip = std::net::Ipv6Addr::from(bytes);
    if let Some(v4) = ip.to_ipv4_mapped() {
        Some(v4.to_string())
    } else {
        Some(ip.to_string())
    }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_proc_net(content: &str, protocol: &str, is_v6: bool) -> Vec<HostListeningPort> {
    let mut results = Vec::new();
    for line in content.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let state = cols[3].to_ascii_uppercase();
        if protocol == "tcp" && state != "0A" {
            continue;
        }
        if protocol == "udp" && state != "07" {
            continue;
        }
        let Some((hex_ip, hex_port)) = cols[1].split_once(':') else {
            continue;
        };
        let Ok(port) = u16::from_str_radix(hex_port, 16) else {
            continue;
        };
        if port == 0 {
            continue;
        }
        let Some(local_ip) = decode_proc_ip(hex_ip, is_v6) else {
            continue;
        };
        results.push(HostListeningPort {
            protocol: protocol.to_string(),
            local_ip,
            port,
            pid: None,
            process_name: None,
        });
    }
    results
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn parse_windows_netstat(
    output: &str,
    pid_names: &HashMap<u32, String>,
) -> Vec<HostListeningPort> {
    let mut results = Vec::new();
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let proto = cols[0].to_ascii_lowercase();
        if proto != "tcp" && proto != "udp" {
            continue;
        }
        let (local_addr, pid_col) = if proto == "tcp" {
            if cols.len() < 5 || !cols[3].eq_ignore_ascii_case("LISTENING") {
                continue;
            }
            (cols[1], cols[4])
        } else {
            (cols[1], cols[3])
        };
        let Some((local_ip, port)) = split_host_port(local_addr) else {
            continue;
        };
        let pid = pid_col.parse::<u32>().ok().filter(|p| *p > 0);
        let process_name = pid.and_then(|p| pid_names.get(&p).cloned());
        results.push(HostListeningPort {
            protocol: proto,
            local_ip,
            port,
            pid,
            process_name,
        });
    }
    results
}

fn dedupe_ports(ports: Vec<HostListeningPort>) -> Vec<HostListeningPort> {
    // Prefer entries that include process info when deduplicating
    let mut seen: BTreeSet<(String, String, u16)> = BTreeSet::new();
    let mut best: HashMap<(String, String, u16), HostListeningPort> = HashMap::new();
    for p in ports {
        let key = (p.protocol.to_ascii_lowercase(), p.local_ip.clone(), p.port);
        if seen.insert(key.clone()) {
            best.insert(key, p);
        } else if let Some(existing) = best.get_mut(&key) {
            if existing.process_name.is_none() && p.process_name.is_some() {
                *existing = p;
            }
        }
    }
    let mut out: Vec<HostListeningPort> = best.into_values().collect();
    out.sort_by(|a, b| {
        (a.port, a.protocol.as_str(), a.local_ip.as_str()).cmp(&(
            b.port,
            b.protocol.as_str(),
            b.local_ip.as_str(),
        ))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ss_tcp_and_udp_with_process() {
        let sample = r#"
tcp   LISTEN 0      4096         0.0.0.0:22          0.0.0.0:*    users:(("sshd",pid=812,fd=3))
tcp   LISTEN 0      4096       127.0.0.1:5432        0.0.0.0:*    users:(("postgres",pid=1044,fd=6))
tcp   LISTEN 0      4096               *:8080              *:*    users:(("docker-proxy",pid=2200,fd=4))
tcp   LISTEN 0      4096   [fe80::1]%eth0:5355          [::]:*
udp   UNCONN 0      0            0.0.0.0:5353        0.0.0.0:*    users:(("avahi-daemon",pid=555,fd=12))
tcp   ESTAB  0      0          10.0.0.2:443       1.1.1.1:51234
"#;
        let parsed = dedupe_ports(parse_ss_output(sample));
        assert_eq!(parsed.len(), 5);
        assert!(parsed.iter().any(|p| p.port == 22 && p.pid == Some(812) && p.process_name.as_deref() == Some("sshd")));
        assert!(parsed.iter().any(|p| p.port == 5432 && p.local_ip == "127.0.0.1" && p.process_name.as_deref() == Some("postgres")));
        assert!(parsed.iter().any(|p| p.port == 8080 && p.local_ip == "0.0.0.0"));
        assert!(parsed.iter().any(|p| p.port == 5353 && p.protocol == "udp"));
    }

    #[test]
    fn parses_windows_netstat_output() {
        let sample = r#"
  TCP    0.0.0.0:80             0.0.0.0:0              LISTENING       1234
  TCP    127.0.0.1:5432         0.0.0.0:0              LISTENING       4321
  TCP    [::]:3000              [::]:0                 LISTENING       5555
  TCP    192.168.1.5:55123      1.1.1.1:443            ESTABLISHED     9999
  UDP    0.0.0.0:5353           *:*                                    777
"#;
        let mut names = HashMap::new();
        names.insert(4321, "postgres.exe".to_string());
        let parsed = dedupe_ports(parse_windows_netstat(sample, &names));
        assert_eq!(parsed.len(), 4);
        assert!(parsed.iter().any(|p| p.port == 5432 && p.process_name.as_deref() == Some("postgres.exe")));
        assert!(parsed.iter().any(|p| p.port == 3000 && p.local_ip == "::"));
        assert!(parsed.iter().any(|p| p.port == 5353 && p.protocol == "udp" && p.pid == Some(777)));
    }

    #[test]
    fn parses_proc_net_ipv4_listening_tcp() {
        let sample = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 00000000:0050 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12345 1\n   1: 0100007F:1538 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12346 1\n   2: 0100007F:1F90 0100007F:D431 01 00000000:00000000 00:00000000 00000000     0        0 12347 1\n";
        let parsed = parse_proc_net(sample, "tcp", false);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].port, 80);
        assert_eq!(parsed[1].port, 5432);
    }
}
