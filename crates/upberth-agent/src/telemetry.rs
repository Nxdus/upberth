use std::process::Command;

use sysinfo::System;
use upberth_protocol::{HostMetrics, NodeCapabilities};

pub struct TelemetryCollector {
    sys: System,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        Self { sys }
    }

    pub fn sample(&mut self) -> HostMetrics {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();

        HostMetrics {
            cpu_usage_percent: self.sys.global_cpu_usage(),
            memory_used_bytes: self.sys.used_memory(),
            memory_total_bytes: self.sys.total_memory(),
            uptime_secs: System::uptime(),
            running_containers: 0,
        }
    }

    pub fn hostname(&self) -> String {
        System::host_name().unwrap_or_else(|| "unknown-host".into())
    }

    pub fn detect_capabilities() -> NodeCapabilities {
        NodeCapabilities {
            docker: command_exists("docker", &["--version"]),
            compose: command_exists("docker", &["compose", "version"]),
            caddy: command_exists("caddy", &["version"]),
        }
    }
}

fn command_exists(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
