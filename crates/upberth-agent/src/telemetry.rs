use std::{
    collections::{BTreeSet, HashSet},
    ffi::OsString,
    net::{IpAddr, SocketAddr, TcpStream, UdpSocket},
    process::Command,
    time::{Duration, Instant},
};

use sysinfo::{Components, Disks, Networks, System};
use upberth_protocol::{GpuSensor, HostMetrics, NodeCapabilities, TemperatureSensor};

pub struct TelemetryCollector {
    sys: System,
    disks: Disks,
    networks: Networks,
    components: Components,
    has_nvidia_smi: bool,
    #[cfg(target_os = "windows")]
    lhm_namespace: Option<&'static str>,
    #[cfg(target_os = "windows")]
    sample_count: u64,
    last_sample_at: Instant,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        let components = Components::new_with_refreshed_list();
        let has_nvidia_smi = command_exists("nvidia-smi", &["--version"]);
        #[cfg(target_os = "windows")]
        let lhm_namespace = detect_lhm_namespace();
        Self {
            sys,
            disks,
            networks,
            components,
            has_nvidia_smi,
            #[cfg(target_os = "windows")]
            lhm_namespace,
            #[cfg(target_os = "windows")]
            sample_count: 0,
            last_sample_at: Instant::now(),
        }
    }

    pub async fn sample(&mut self) -> HostMetrics {
        let now = Instant::now();
        let elapsed_secs = now
            .duration_since(self.last_sample_at)
            .as_secs_f64()
            .max(0.25);
        self.last_sample_at = now;

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.disks.refresh(true);
        self.networks.refresh(true);
        self.components.refresh(true);

        let mut seen_disks: HashSet<OsString> = HashSet::new();
        let mut disk_total_bytes: u64 = 0;
        let mut disk_used_bytes: u64 = 0;
        for disk in self.disks.list() {
            let total = disk.total_space();
            if total == 0 {
                continue;
            }
            let key = if disk.name().is_empty() {
                disk.mount_point().as_os_str().to_os_string()
            } else {
                disk.name().to_os_string()
            };
            if !seen_disks.insert(key) {
                continue;
            }
            disk_total_bytes = disk_total_bytes.saturating_add(total);
            disk_used_bytes =
                disk_used_bytes.saturating_add(total.saturating_sub(disk.available_space()));
        }

        let mut rx_delta: u64 = 0;
        let mut tx_delta: u64 = 0;
        for net in self.networks.values() {
            rx_delta = rx_delta.saturating_add(net.received());
            tx_delta = tx_delta.saturating_add(net.transmitted());
        }
        let network_rx_bytes_per_sec = ((rx_delta as f64) / elapsed_secs).round() as u64;
        let network_tx_bytes_per_sec = ((tx_delta as f64) / elapsed_secs).round() as u64;

        let load = System::load_average();

        let mut temperatures: Vec<TemperatureSensor> = self
            .components
            .iter()
            .filter_map(|c| {
                let temp = c.temperature()?;
                if !temp.is_finite() || temp <= -100.0 || temp >= 200.0 {
                    return None;
                }
                let max_celsius = c
                    .max()
                    .filter(|v| v.is_finite() && *v > -100.0 && *v < 200.0);
                let critical_celsius = c
                    .critical()
                    .filter(|v| v.is_finite() && *v > -100.0 && *v < 200.0);
                Some(TemperatureSensor {
                    label: c.label().to_string(),
                    temperature_celsius: temp,
                    max_celsius,
                    critical_celsius,
                })
            })
            .collect();

        let mut seen_labels: HashSet<String> =
            temperatures.iter().map(|s| s.label.clone()).collect();

        if self.has_nvidia_smi {
            for sensor in read_nvidia_smi_temperatures() {
                if seen_labels.insert(sensor.label.clone()) {
                    temperatures.push(sensor);
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            self.sample_count = self.sample_count.wrapping_add(1);
            if self.lhm_namespace.is_none() && self.sample_count % 12 == 0 {
                self.lhm_namespace = detect_lhm_namespace();
            }
            if let Some(ns) = self.lhm_namespace {
                for sensor in read_lhm_temperatures(ns) {
                    if seen_labels.insert(sensor.label.clone()) {
                        temperatures.push(sensor);
                    }
                }
            }
        }

        temperatures.sort_by(|a, b| a.label.cmp(&b.label));

        let max_temperature_celsius = temperatures
            .iter()
            .map(|s| s.temperature_celsius)
            .reduce(f32::max);

        let gpus = if self.has_nvidia_smi {
            read_nvidia_smi_gpus()
        } else {
            Vec::new()
        };

        crate::fan::thermal_failsafe(max_temperature_celsius);
        let fans = crate::fan::list_fans();
        let lan_ips = collect_lan_ips_from_networks(&self.networks);
        let tailscale = crate::tailscale::detect_status().await;

        HostMetrics {
            cpu_usage_percent: self.sys.global_cpu_usage(),
            memory_used_bytes: self.sys.used_memory(),
            memory_total_bytes: self.sys.total_memory(),
            disk_used_bytes,
            disk_total_bytes,
            network_rx_bytes_per_sec,
            network_tx_bytes_per_sec,
            load_avg_1m: load.one as f32,
            load_avg_5m: load.five as f32,
            load_avg_15m: load.fifteen as f32,
            uptime_secs: System::uptime(),
            running_containers: 0,
            max_temperature_celsius,
            temperatures,
            fans,
            gpus,
            lan_ips,
            tailscale,
        }
    }

    pub fn hostname(&self) -> String {
        System::host_name().unwrap_or_else(|| "unknown-host".into())
    }

    pub fn detect_capabilities() -> NodeCapabilities {
        NodeCapabilities {
            docker: command_exists("docker", &["--version"]),
            compose: command_exists("docker", &["compose", "version"]),
            caddy: command_exists("caddy", &["version"]) || is_caddy_admin_listening(),
            tailscale: command_exists("tailscale", &["version"]),
            service_domains: true,
        }
    }
}

pub fn collect_lan_ips() -> Vec<String> {
    let networks = Networks::new_with_refreshed_list();
    collect_lan_ips_from_networks(&networks)
}

fn collect_lan_ips_from_networks(networks: &Networks) -> Vec<String> {
    let mut ips = BTreeSet::new();
    for net in networks.values() {
        for ip_net in net.ip_networks() {
            if let IpAddr::V4(v4) = ip_net.addr {
                if !v4.is_loopback()
                    && !v4.is_link_local()
                    && !v4.is_unspecified()
                    && !v4.is_broadcast()
                    && !v4.is_multicast()
                {
                    ips.insert(v4.to_string());
                }
            }
        }
    }
    if ips.is_empty() {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("8.8.8.8:80").is_ok() {
                if let Ok(local_addr) = sock.local_addr() {
                    if let IpAddr::V4(v4) = local_addr.ip() {
                        if !v4.is_loopback() && !v4.is_unspecified() {
                            ips.insert(v4.to_string());
                        }
                    }
                }
            }
        }
    }
    ips.into_iter().collect()
}

fn is_caddy_admin_listening() -> bool {
    let addr: SocketAddr = "127.0.0.1:2019".parse().expect("valid loopback addr");
    TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
}

fn command_exists(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn read_nvidia_smi_gpus() -> Vec<GpuSensor> {
    let Ok(output) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=index,name,utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() < 6 {
                return None;
            }
            Some(GpuSensor {
                index: parts[0].parse().ok()?,
                name: parts[1].to_string(),
                utilization_percent: parts[2].parse().ok(),
                memory_used_mb: parts[3].parse().ok(),
                memory_total_mb: parts[4].parse().ok(),
                temperature_celsius: parts[5].parse().ok(),
            })
        })
        .collect()
}

fn read_nvidia_smi_temperatures() -> Vec<TemperatureSensor> {
    let Ok(output) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,temperature.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut sensors = Vec::new();
    for (idx, line) in stdout.lines().enumerate() {
        let Some((name, temp_str)) = line.rsplit_once(',') else {
            continue;
        };
        let Ok(temp) = temp_str.trim().parse::<f32>() else {
            continue;
        };
        if !temp.is_finite() || temp <= -100.0 || temp >= 200.0 {
            continue;
        }
        let gpu_name = name.trim();
        let label = if idx == 0 {
            format!("GPU: {gpu_name}")
        } else {
            format!("GPU {idx}: {gpu_name}")
        };
        sensors.push(TemperatureSensor {
            label,
            temperature_celsius: temp,
            max_celsius: None,
            critical_celsius: None,
        });
    }
    sensors
}

#[cfg(target_os = "windows")]
fn detect_lhm_namespace() -> Option<&'static str> {
    for ns in ["root/LibreHardwareMonitor", "root/OpenHardwareMonitor"] {
        let script = format!(
            "if (Get-CimInstance -Namespace '{ns}' -ClassName Sensor -Filter \"SensorType='Temperature'\" -ErrorAction SilentlyContinue | Select-Object -First 1) {{ exit 0 }} else {{ exit 1 }}"
        );
        if Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(ns);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn read_lhm_temperatures(namespace: &str) -> Vec<TemperatureSensor> {
    let script = format!(
        "Get-CimInstance -Namespace '{namespace}' -ClassName Sensor -Filter \"SensorType='Temperature'\" -ErrorAction SilentlyContinue | ForEach-Object {{ \"$($_.Name)`t$($_.Value)`t$($_.Max)\" }}"
    );
    let Ok(output) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut sensors = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.split('\t');
        let Some(name) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(temp) = parts
            .next()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > -100.0 && *v < 200.0)
        else {
            continue;
        };
        let max_celsius = parts
            .next()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > -100.0 && *v < 200.0);
        sensors.push(TemperatureSensor {
            label: name.to_string(),
            temperature_celsius: temp,
            max_celsius,
            critical_celsius: None,
        });
    }
    sensors
}
