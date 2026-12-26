use std::process::{Command, Stdio};

#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use crate::monitor::intel_gpu::IntelGpuMonitor;
#[cfg(target_os = "windows")]
use serde::Deserialize;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
use wmi::{COMLibrary, WMIConnection};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[cfg(target_os = "windows")]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LhmGpuSensor {
    name: String,
    sensor_type: String,
    value: f32,
    identifier: String,
}

fn nvidia_smi_cmd() -> Command {
    let mut cmd = Command::new("nvidia-smi");
    cmd.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

enum GpuBackend {
    Nvidia,
    #[cfg(target_os = "windows")]
    IntelIgcl(IntelGpuMonitor),
    #[cfg(not(target_os = "windows"))]
    SysfsHwmon {
        temp_path: Option<PathBuf>,
        busy_path: Option<PathBuf>,
        power_path: Option<PathBuf>,
    },
    #[cfg(target_os = "windows")]
    LibreHardwareMonitor(WMIConnection),
    None,
}

pub struct GpuMonitor {
    name: String,
    backend: GpuBackend,
}

impl GpuMonitor {
    pub fn new() -> Self {
        // 1. Try NVIDIA via nvidia-smi (works on both Linux and Windows)
        if let Ok(out) = nvidia_smi_cmd()
            .args(["--query-gpu=name", "--format=csv,noheader"])
            .output()
        {
            if out.status.success() {
                let name = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or("NVIDIA GPU")
                    .trim()
                    .to_string();
                if !name.is_empty() {
                    return Self {
                        name,
                        backend: GpuBackend::Nvidia,
                    };
                }
            }
        }

        // 2. Windows: Intel Arc / Xe via native ControlLib.dll (IGCL)
        #[cfg(target_os = "windows")]
        if let Some(igcl) = IntelGpuMonitor::try_open() {
            let name = igcl.name.clone();
            return Self {
                name,
                backend: GpuBackend::IntelIgcl(igcl),
            };
        }

        // 2. Linux: AMD (amdgpu) or Intel Arc (xe / i915) sysfs hwmon (prefer discrete over iGPU)
        #[cfg(not(target_os = "windows"))]
        {
            let mut candidates: Vec<(bool, String, Option<PathBuf>, Option<PathBuf>, Option<PathBuf>)> =
                Vec::new();
            if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    let Ok(name) = fs::read_to_string(dir.join("name")) else {
                        continue;
                    };
                    let drv = name.trim();
                    if matches!(drv, "amdgpu" | "xe" | "i915") {
                        let temp_path = [
                            dir.join("temp1_input"),
                            dir.join("temp2_input"),
                            dir.join("temp3_input"),
                        ]
                        .into_iter()
                        .find(|p| p.exists());
                        let power_path = [dir.join("power1_average"), dir.join("power1_input")]
                            .into_iter()
                            .find(|p| p.exists());
                        let busy_path = dir
                            .join("device/gpu_busy_percent")
                            .canonicalize()
                            .ok()
                            .filter(|p| p.exists());
                        let is_discrete = fs::read_to_string(dir.join("device/boot_vga"))
                            .map(|s| s.trim() == "0")
                            .unwrap_or(false)
                            || dir
                                .join("device")
                                .canonicalize()
                                .ok()
                                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                                .map(|bdf| !bdf.starts_with("0000:00:"))
                                .unwrap_or(false);
                        let label = match drv {
                            "amdgpu" => "AMD Radeon GPU",
                            "xe" => "Intel Arc GPU",
                            _ => "Intel Graphics",
                        };
                        candidates.push((
                            is_discrete,
                            label.to_string(),
                            temp_path,
                            busy_path,
                            power_path,
                        ));
                    }
                }
            }
            candidates.sort_by_key(|(discrete, _, _, _, _)| !*discrete);
            if let Some((_, label, temp_path, busy_path, power_path)) = candidates.into_iter().next() {
                return Self {
                    name: label,
                    backend: GpuBackend::SysfsHwmon {
                        temp_path,
                        busy_path,
                        power_path,
                    },
                };
            }
        }

        // 2. Windows: LibreHardwareMonitor / OpenHardwareMonitor WMI for AMD/Intel/NVIDIA GPUs
        #[cfg(target_os = "windows")]
        {
            let com =
                COMLibrary::new().unwrap_or_else(|_| unsafe { COMLibrary::assume_initialized() });
            if let Ok(conn) =
                WMIConnection::with_namespace_path("root\\LibreHardwareMonitor", com).or_else(|_| {
                    WMIConnection::with_namespace_path("root\\OpenHardwareMonitor", com)
                })
            {
                if let Ok(rows) = conn.raw_query::<LhmGpuSensor>(
                    "SELECT Name, SensorType, Value, Identifier FROM Sensor WHERE SensorType = 'Temperature'",
                ) {
                    if rows
                        .iter()
                        .any(|r| r.identifier.to_ascii_lowercase().contains("gpu"))
                    {
                        return Self {
                            name: "GPU (LibreHardwareMonitor)".to_string(),
                            backend: GpuBackend::LibreHardwareMonitor(conn),
                        };
                    }
                }
            }
        }

        Self {
            name: "Nenhuma GPU detectada".to_string(),
            backend: GpuBackend::None,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_available(&self) -> bool {
        !matches!(self.backend, GpuBackend::None)
    }

    pub fn sample(&mut self) -> (f32, f32, f32) {
        match &mut self.backend {
            GpuBackend::Nvidia => {
                if let Ok(out) = nvidia_smi_cmd()
                    .args([
                        "--query-gpu=temperature.gpu,utilization.gpu,power.draw",
                        "--format=csv,noheader,nounits",
                    ])
                    .output()
                {
                    if out.status.success() {
                        let text = String::from_utf8_lossy(&out.stdout);
                        if let Some(line) = text.lines().next() {
                            let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
                            if parts.len() >= 3 {
                                let t = parts[0].parse::<f32>().unwrap_or(0.0);
                                let u = parts[1].parse::<f32>().unwrap_or(0.0);
                                let p = parts[2].parse::<f32>().unwrap_or(0.0);
                                return (t, u, p);
                            }
                        }
                    }
                }
                (0.0, 0.0, 0.0)
            }
            #[cfg(target_os = "windows")]
            GpuBackend::IntelIgcl(igcl) => igcl.sample(),
            #[cfg(not(target_os = "windows"))]
            GpuBackend::SysfsHwmon {
                temp_path,
                busy_path,
                power_path,
            } => {
                let t = temp_path
                    .as_ref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .map(|m| m / 1000.0)
                    .unwrap_or(0.0);
                let u = busy_path
                    .as_ref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .unwrap_or(0.0);
                let p = power_path
                    .as_ref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .and_then(|s| s.trim().parse::<f32>().ok())
                    .map(|uw| uw / 1_000_000.0)
                    .unwrap_or(0.0);
                (t, u, p)
            }
            #[cfg(target_os = "windows")]
            GpuBackend::LibreHardwareMonitor(conn) => {
                let Ok(rows) = conn.raw_query::<LhmGpuSensor>(
                    "SELECT Name, SensorType, Value, Identifier FROM Sensor WHERE SensorType = 'Temperature' OR SensorType = 'Load' OR SensorType = 'Power'",
                ) else {
                    return (0.0, 0.0, 0.0);
                };
                let mut temp = 0.0f32;
                let mut usage = 0.0f32;
                let mut power = 0.0f32;
                for s in rows {
                    if !s.identifier.to_ascii_lowercase().contains("gpu") {
                        continue;
                    }
                    let n = s.name.to_ascii_lowercase();
                    match s.sensor_type.as_str() {
                        "Temperature" if temp == 0.0 || n.contains("core") => temp = s.value,
                        "Load" if usage == 0.0 || n.contains("core") => usage = s.value,
                        "Power" if power == 0.0 || n.contains("package") || n.contains("total") => {
                            power = s.value
                        }
                        _ => {}
                    }
                }
                (temp.clamp(0.0, 130.0), usage.clamp(0.0, 100.0), power.max(0.0))
            }
            GpuBackend::None => (0.0, 0.0, 0.0),
        }
    }
}
