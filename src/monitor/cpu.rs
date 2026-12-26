#[cfg(not(target_os = "windows"))]
mod imp {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Instant;

    pub struct CpuMonitor {
        name: String,
        temp_path: Option<PathBuf>,
        rapl_path: Option<PathBuf>,
        hwmon_power_path: Option<PathBuf>,
        prev_total: u64,
        prev_idle: u64,
        prev_energy_uj: u64,
        prev_energy_time: Instant,
    }

    impl CpuMonitor {
        pub fn new() -> Self {
            let name = read_cpu_name().unwrap_or_else(|| "CPU Linux".to_string());
            let (temp_path, hwmon_power_path) = find_cpu_hwmon();
            let rapl_path = [
                "/sys/class/powercap/intel-rapl:0/energy_uj",
                "/sys/class/powercap/intel-rapl/intel-rapl:0/energy_uj",
            ]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.exists());

            let (prev_total, prev_idle) = read_proc_stat().unwrap_or((0, 0));
            let prev_energy_uj = rapl_path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);

            Self {
                name,
                temp_path,
                rapl_path,
                hwmon_power_path,
                prev_total,
                prev_idle,
                prev_energy_uj,
                prev_energy_time: Instant::now(),
            }
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub fn sample(&mut self) -> (f32, f32, f32) {
            let temp = self
                .temp_path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|s| s.trim().parse::<f32>().ok())
                .map(|millideg| millideg / 1000.0)
                .unwrap_or(0.0);

            let usage = if let Some((total, idle)) = read_proc_stat() {
                let dt = total.saturating_sub(self.prev_total);
                let di = idle.saturating_sub(self.prev_idle);
                self.prev_total = total;
                self.prev_idle = idle;
                if dt > 0 {
                    ((dt.saturating_sub(di)) as f32 / dt as f32) * 100.0
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let power = if let Some(ref p) = self.hwmon_power_path {
                fs::read_to_string(p)
                    .ok()
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .map(|uw| uw / 1_000_000.0)
                    .unwrap_or(0.0)
            } else if let Some(ref p) = self.rapl_path {
                let now = Instant::now();
                let dt = now.duration_since(self.prev_energy_time).as_secs_f32();
                self.prev_energy_time = now;
                if let Some(cur) = fs::read_to_string(p)
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                {
                    let diff = cur.saturating_sub(self.prev_energy_uj);
                    self.prev_energy_uj = cur;
                    if dt > 0.05 {
                        (diff as f32 / 1_000_000.0) / dt
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            };

            (temp, usage.clamp(0.0, 100.0), power.max(0.0))
        }
    }

    fn read_cpu_name() -> Option<String> {
        let content = fs::read_to_string("/proc/cpuinfo").ok()?;
        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some((_, val)) = rest.split_once(':') {
                    return Some(val.trim().to_string());
                }
            }
        }
        None
    }

    fn read_proc_stat() -> Option<(u64, u64)> {
        use std::io::{BufRead, BufReader};
        let file = fs::File::open("/proc/stat").ok()?;
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let mut parts = line.split_whitespace();
        if parts.next()? != "cpu" {
            return None;
        }
        let vals: Vec<u64> = parts.filter_map(|p| p.parse::<u64>().ok()).collect();
        if vals.len() < 4 {
            return None;
        }
        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
        let total: u64 = vals.iter().sum();
        Some((total, idle))
    }

    fn find_cpu_hwmon() -> (Option<PathBuf>, Option<PathBuf>) {
        let preferred = ["k10temp", "zenpower", "coretemp", "cpu_thermal", "acpitz"];
        let mut found_temp: Option<(usize, PathBuf)> = None;
        let mut found_power: Option<PathBuf> = None;

        let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
            return (None, None);
        };

        for entry in entries.flatten() {
            let dir = entry.path();
            let Ok(name) = fs::read_to_string(dir.join("name")) else {
                continue;
            };
            let name = name.trim();
            if let Some(prio) = preferred.iter().position(|&p| p == name) {
                let t1 = dir.join("temp1_input");
                if t1.exists() {
                    if found_temp.as_ref().map(|(p, _)| prio < *p).unwrap_or(true) {
                        found_temp = Some((prio, t1));
                    }
                }
                let p1 = dir.join("power1_input");
                if p1.exists() && found_power.is_none() {
                    found_power = Some(p1);
                }
            }
        }

        (found_temp.map(|(_, p)| p), found_power)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use crate::monitor::pawnio::PawnIoCpuSensor;
    use serde::Deserialize;
    use sysinfo::{CpuRefreshKind, RefreshKind, System};
    use wmi::{COMLibrary, WMIConnection};

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct LhmSensor {
        name: String,
        sensor_type: String,
        value: f32,
        identifier: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct AcpiThermal {
        current_temperature: u32,
    }

    pub struct CpuMonitor {
        name: String,
        sys: System,
        pawnio: Option<PawnIoCpuSensor>,
        lhm_wmi: Option<WMIConnection>,
        acpi_wmi: Option<WMIConnection>,
    }

    impl CpuMonitor {
        pub fn new() -> Self {
            let mut sys = System::new_with_specifics(
                RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()),
            );
            sys.refresh_cpu_usage();
            let name = sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Windows CPU".to_string());

            let pawnio = PawnIoCpuSensor::try_open();

            let com =
                COMLibrary::new().unwrap_or_else(|_| unsafe { COMLibrary::assume_initialized() });
            let lhm_wmi = WMIConnection::with_namespace_path("root\\LibreHardwareMonitor", com)
                .or_else(|_| WMIConnection::with_namespace_path("root\\OpenHardwareMonitor", com))
                .ok();
            let acpi_wmi = WMIConnection::with_namespace_path("root\\WMI", com).ok();

            Self {
                name,
                sys,
                pawnio,
                lhm_wmi,
                acpi_wmi,
            }
        }

        pub fn name(&self) -> &str {
            &self.name
        }

        pub fn sample(&mut self) -> (f32, f32, f32) {
            self.sys.refresh_cpu_usage();
            let usage = self.sys.global_cpu_usage().clamp(0.0, 100.0);

            if let Some(ref mut pio) = self.pawnio {
                let (temp, power) = pio.sample();
                if temp > 0.0 {
                    return (temp.clamp(0.0, 130.0), usage, power.max(0.0));
                }
            }

            let (mut temp, mut power) = self.query_lhm_cpu();
            if temp <= 0.0 {
                temp = self.query_acpi_temp();
            }
            if !power.is_finite() || power < 0.0 {
                power = 0.0;
            }
            (temp.clamp(0.0, 130.0), usage, power)
        }

        fn query_lhm_cpu(&self) -> (f32, f32) {
            let Some(ref conn) = self.lhm_wmi else {
                return (0.0, 0.0);
            };
            let Ok(rows) = conn.raw_query::<LhmSensor>(
                "SELECT Name, SensorType, Value, Identifier FROM Sensor WHERE SensorType = 'Temperature' OR SensorType = 'Power'",
            ) else {
                return (0.0, 0.0);
            };

            let mut best_temp: Option<(u8, f32)> = None;
            let mut best_power: Option<(u8, f32)> = None;

            for s in rows {
                let id_l = s.identifier.to_ascii_lowercase();
                if !id_l.contains("cpu") {
                    continue;
                }
                let name_l = s.name.to_ascii_lowercase();
                if s.sensor_type == "Temperature" && s.value > 0.0 && s.value < 130.0 {
                    let prio = if name_l.contains("package") || name_l.contains("tctl") || name_l.contains("tdie") {
                        0
                    } else if name_l.contains("average") || name_l.contains("core max") {
                        1
                    } else {
                        2
                    };
                    if best_temp.map(|(p, _)| prio < p).unwrap_or(true) {
                        best_temp = Some((prio, s.value));
                    }
                } else if s.sensor_type == "Power" && s.value >= 0.0 {
                    let prio = if name_l.contains("package") { 0 } else { 1 };
                    if best_power.map(|(p, _)| prio < p).unwrap_or(true) {
                        best_power = Some((prio, s.value));
                    }
                }
            }

            (
                best_temp.map(|(_, v)| v).unwrap_or(0.0),
                best_power.map(|(_, v)| v).unwrap_or(0.0),
            )
        }

        fn query_acpi_temp(&self) -> f32 {
            let Some(ref conn) = self.acpi_wmi else {
                return 0.0;
            };
            let Ok(rows) = conn.raw_query::<AcpiThermal>(
                "SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature",
            ) else {
                return 0.0;
            };
            for r in rows {
                let c = (r.current_temperature as f32 / 10.0) - 273.15;
                if c > 5.0 && c < 120.0 {
                    return c;
                }
            }
            0.0
        }
    }
}

pub use imp::CpuMonitor;
