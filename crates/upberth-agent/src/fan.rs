use upberth_protocol::{FanControlCommand, FanControlResponse, FanSensor};

/// Thermal failsafe threshold in Celsius. If any sensor reaches or exceeds this
/// temperature while Upberth holds fans in manual mode, all manual fans are
/// automatically returned to `auto`.
#[allow(dead_code)]
pub const THERMAL_FAILSAFE_CELSIUS: f32 = 85.0;

#[cfg(target_os = "linux")]
mod imp {
    use std::{
        collections::HashSet,
        fs,
        path::{Path, PathBuf},
        sync::{Mutex, OnceLock},
    };

    use tracing::{info, warn};
    use upberth_protocol::{
        FanControlAction, FanControlCommand, FanControlMode, FanControlResponse, FanSensor,
    };

    use super::THERMAL_FAILSAFE_CELSIUS;

    #[derive(Debug, Clone)]
    struct DiscoveredFan {
        sensor: FanSensor,
        pwm_path: Option<PathBuf>,
        enable_path: Option<PathBuf>,
    }

    fn manual_fans() -> &'static Mutex<HashSet<String>> {
        static MANUAL_FANS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
        MANUAL_FANS.get_or_init(|| Mutex::new(HashSet::new()))
    }

    fn read_trimmed(path: &Path) -> Option<String> {
        fs::read_to_string(path)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn is_writable(path: &Path) -> bool {
        fs::OpenOptions::new().write(true).open(path).is_ok()
    }

    fn pwm_to_percent(raw: u8) -> u8 {
        ((raw as u16 * 100 + 127) / 255).min(100) as u8
    }

    fn percent_to_pwm(percent: u8) -> u8 {
        let clamped = percent.min(100) as u16;
        ((clamped * 255 + 50) / 100).min(255) as u8
    }

    fn discover_fans() -> Vec<DiscoveredFan> {
        let hwmon_root = Path::new("/sys/class/hwmon");
        let Ok(entries) = fs::read_dir(hwmon_root) else {
            return Vec::new();
        };

        let mut results = Vec::new();
        let mut hwmon_dirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .collect();
        hwmon_dirs.sort();

        for dir in hwmon_dirs {
            let Some(hwmon_id) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let chip_name = read_trimmed(&dir.join("name")).unwrap_or_else(|| hwmon_id.to_string());

            let Ok(files) = fs::read_dir(&dir) else {
                continue;
            };

            let mut pwm_indices: Vec<u32> = Vec::new();
            let mut fan_indices: Vec<u32> = Vec::new();

            for file in files.flatten() {
                let Some(fname) = file.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if let Some(rest) = fname.strip_prefix("pwm") {
                    if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                        if let Ok(idx) = rest.parse::<u32>() {
                            pwm_indices.push(idx);
                        }
                    }
                } else if let Some(rest) = fname
                    .strip_prefix("fan")
                    .and_then(|s| s.strip_suffix("_input"))
                {
                    if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                        if let Ok(idx) = rest.parse::<u32>() {
                            fan_indices.push(idx);
                        }
                    }
                }
            }

            pwm_indices.sort_unstable();
            fan_indices.sort_unstable();

            let mut covered_fans: HashSet<u32> = HashSet::new();

            for idx in pwm_indices {
                covered_fans.insert(idx);
                let pwm_path = dir.join(format!("pwm{idx}"));
                let enable_path = dir.join(format!("pwm{idx}_enable"));
                let rpm_path = dir.join(format!("fan{idx}_input"));
                let label_path = dir.join(format!("fan{idx}_label"));

                let rpm = read_trimmed(&rpm_path).and_then(|s| s.parse::<u32>().ok());
                let duty_percent = read_trimmed(&pwm_path)
                    .and_then(|s| s.parse::<u8>().ok())
                    .map(pwm_to_percent);
                let mode = match read_trimmed(&enable_path).and_then(|s| s.parse::<u8>().ok()) {
                    Some(1) => FanControlMode::Manual,
                    _ => FanControlMode::Auto,
                };
                let label = read_trimmed(&label_path)
                    .unwrap_or_else(|| format!("{chip_name} Fan {idx}"));
                let controllable = is_writable(&pwm_path)
                    && (!enable_path.exists() || is_writable(&enable_path));

                results.push(DiscoveredFan {
                    sensor: FanSensor {
                        id: format!("{hwmon_id}:pwm{idx}"),
                        label,
                        rpm,
                        duty_percent,
                        mode,
                        controllable,
                    },
                    pwm_path: Some(pwm_path),
                    enable_path: enable_path.exists().then_some(enable_path),
                });
            }

            for idx in fan_indices {
                if covered_fans.contains(&idx) {
                    continue;
                }
                let rpm_path = dir.join(format!("fan{idx}_input"));
                let label_path = dir.join(format!("fan{idx}_label"));
                let rpm = read_trimmed(&rpm_path).and_then(|s| s.parse::<u32>().ok());
                let label = read_trimmed(&label_path)
                    .unwrap_or_else(|| format!("{chip_name} Fan {idx}"));

                results.push(DiscoveredFan {
                    sensor: FanSensor {
                        id: format!("{hwmon_id}:fan{idx}"),
                        label,
                        rpm,
                        duty_percent: None,
                        mode: FanControlMode::Auto,
                        controllable: false,
                    },
                    pwm_path: None,
                    enable_path: None,
                });
            }
        }

        results
    }

    pub fn list_fans() -> Vec<FanSensor> {
        let mut fans: Vec<FanSensor> = discover_fans().into_iter().map(|f| f.sensor).collect();
        fans.extend(crate::ipmi::linux::list_fans());
        fans
    }

    pub fn reset_all_to_auto() -> Result<(), String> {
        let fans = discover_fans();
        let mut errors = Vec::new();
        for fan in fans {
            if !fan.sensor.controllable {
                continue;
            }
            if let Some(enable_path) = &fan.enable_path {
                if let Err(err) = fs::write(enable_path, "2") {
                    errors.push(format!("{}: {err}", fan.sensor.id));
                }
            }
        }
        if let Err(err) = crate::ipmi::linux::reset_to_auto() {
            errors.push(format!("{}: {err}", crate::ipmi::linux::DELL_ALL_FANS_ID));
        }
        if let Ok(mut guard) = manual_fans().lock() {
            guard.clear();
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    pub fn thermal_failsafe(max_temp_celsius: Option<f32>) {
        let Some(temp) = max_temp_celsius else {
            return;
        };
        if temp < THERMAL_FAILSAFE_CELSIUS {
            return;
        }
        let has_manual = manual_fans()
            .lock()
            .map(|g| !g.is_empty())
            .unwrap_or(false);
        if !has_manual {
            return;
        }
        warn!(
            temperature_celsius = temp,
            threshold = THERMAL_FAILSAFE_CELSIUS,
            "Thermal failsafe triggered: restoring all manual fans to auto"
        );
        if let Err(err) = reset_all_to_auto() {
            warn!(error = %err, "Failed to restore some fans during thermal failsafe");
        }
    }

    pub fn control_fans(cmd: FanControlCommand) -> FanControlResponse {
        match cmd.action {
            FanControlAction::Status => {
                let fans = list_fans();
                FanControlResponse {
                    request_id: cmd.request_id,
                    success: true,
                    supported: true,
                    fans,
                    error: None,
                }
            }
            FanControlAction::ResetAll => match reset_all_to_auto() {
                Ok(()) => {
                    info!("Restored all controllable fans to auto mode");
                    FanControlResponse {
                        request_id: cmd.request_id,
                        success: true,
                        supported: true,
                        fans: list_fans(),
                        error: None,
                    }
                }
                Err(err) => FanControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    supported: true,
                    fans: list_fans(),
                    error: Some(err),
                },
            },
            FanControlAction::Set {
                fan_id,
                mode,
                duty_percent,
            } => {
                if crate::ipmi::linux::is_dell_fan_id(&fan_id) {
                    let result = crate::ipmi::linux::set_dell_fan(mode, duty_percent).map(|()| {
                        if let Ok(mut guard) = manual_fans().lock() {
                            match mode {
                                FanControlMode::Auto => {
                                    guard.remove(&fan_id);
                                }
                                FanControlMode::Manual => {
                                    guard.insert(fan_id.clone());
                                }
                            }
                        }
                    });
                    return match result {
                        Ok(()) => FanControlResponse {
                            request_id: cmd.request_id,
                            success: true,
                            supported: true,
                            fans: list_fans(),
                            error: None,
                        },
                        Err(err) => FanControlResponse {
                            request_id: cmd.request_id,
                            success: false,
                            supported: true,
                            fans: list_fans(),
                            error: Some(err),
                        },
                    };
                }

                if fan_id.starts_with("ipmi:fan:") {
                    return FanControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        supported: true,
                        fans: list_fans(),
                        error: Some(format!(
                            "Fan '{fan_id}' is a read-only IPMI tachometer sensor"
                        )),
                    };
                }

                let discovered = discover_fans();
                let Some(target) = discovered.into_iter().find(|f| f.sensor.id == fan_id) else {
                    return FanControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        supported: true,
                        fans: list_fans(),
                        error: Some(format!("Fan '{fan_id}' not found")),
                    };
                };

                if !target.sensor.controllable {
                    return FanControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        supported: true,
                        fans: list_fans(),
                        error: Some(format!(
                            "Fan '{fan_id}' is read-only or requires root/hwmon write permissions"
                        )),
                    };
                }

                let result: Result<(), String> = (|| match mode {
                    FanControlMode::Auto => {
                        if let Some(enable_path) = &target.enable_path {
                            fs::write(enable_path, "2")
                                .map_err(|e| format!("Failed to set auto mode: {e}"))?;
                        }
                        if let Ok(mut guard) = manual_fans().lock() {
                            guard.remove(&fan_id);
                        }
                        Ok(())
                    }
                    FanControlMode::Manual => {
                        let pct = duty_percent
                            .or(target.sensor.duty_percent)
                            .unwrap_or(50)
                            .min(100);
                        let pwm_val = percent_to_pwm(pct);
                        if let Some(enable_path) = &target.enable_path {
                            fs::write(enable_path, "1")
                                .map_err(|e| format!("Failed to enable manual mode: {e}"))?;
                        }
                        if let Some(pwm_path) = &target.pwm_path {
                            fs::write(pwm_path, pwm_val.to_string())
                                .map_err(|e| format!("Failed to write PWM duty: {e}"))?;
                        }
                        if let Ok(mut guard) = manual_fans().lock() {
                            guard.insert(fan_id.clone());
                        }
                        info!(fan_id = %fan_id, duty_percent = pct, pwm = pwm_val, "Updated manual fan speed");
                        Ok(())
                    }
                })();

                match result {
                    Ok(()) => FanControlResponse {
                        request_id: cmd.request_id,
                        success: true,
                        supported: true,
                        fans: list_fans(),
                        error: None,
                    },
                    Err(err) => FanControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        supported: true,
                        fans: list_fans(),
                        error: Some(err),
                    },
                }
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use upberth_protocol::{FanControlAction, FanControlCommand, FanControlResponse, FanSensor};

    pub fn list_fans() -> Vec<FanSensor> {
        Vec::new()
    }

    pub fn reset_all_to_auto() -> Result<(), String> {
        Ok(())
    }

    pub fn thermal_failsafe(_max_temp_celsius: Option<f32>) {}

    pub fn control_fans(cmd: FanControlCommand) -> FanControlResponse {
        let is_status = matches!(cmd.action, FanControlAction::Status);
        FanControlResponse {
            request_id: cmd.request_id,
            success: is_status,
            supported: false,
            fans: Vec::new(),
            error: if is_status {
                None
            } else {
                Some("Fan control via hwmon is only supported on Linux nodes".to_string())
            },
        }
    }
}

pub fn list_fans() -> Vec<FanSensor> {
    imp::list_fans()
}

pub fn thermal_failsafe(max_temp_celsius: Option<f32>) {
    imp::thermal_failsafe(max_temp_celsius);
}

#[allow(dead_code)]
pub fn reset_all_to_auto() -> Result<(), String> {
    imp::reset_all_to_auto()
}

pub fn control_fans(cmd: FanControlCommand) -> FanControlResponse {
    imp::control_fans(cmd)
}
