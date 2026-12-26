pub mod lp_series;
pub mod segment_displays;

use crate::config::{AppConfig, Matrix14};
use crate::monitor::SystemSnapshot;
use hidapi::{HidApi, HidDevice};
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const DEEPCOOL_VENDOR_ID: u16 = 0x3633;
pub const CH510_VENDOR_ID: u16 = 0x34D3;
pub const CH510_PRODUCT_ID: u16 = 0x1100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSeries {
    LpSeries,
    AkSeries,
    AgSeries,
    LsSeries,
    LdSeries,
    LqSeries,
    Ak400Pro,
    Ak620Pro,
    ChSeries,
    ChSeriesGen2,
    Ch510,
    Unknown(u16),
}

impl DeviceSeries {
    pub fn from_vid_pid(vid: u16, pid: u16) -> Self {
        if vid == CH510_VENDOR_ID && pid == CH510_PRODUCT_ID {
            return Self::Ch510;
        }
        match pid {
            1..=4 => Self::AkSeries,
            5 | 7 | 21 => Self::ChSeries,
            6 => Self::LsSeries,
            8 => Self::AgSeries,
            10 => Self::LdSeries,
            12 => Self::LpSeries,
            13 | 15 | 31 | 41 | 42 | 43 | 44 => Self::LqSeries,
            16 => Self::Ak400Pro,
            17 | 18 => Self::Ak620Pro,
            19 | 22 | 27 => Self::ChSeriesGen2,
            other => Self::Unknown(other),
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::LpSeries => "DeepCool LP-Series (LP240 / LP360)",
            Self::AkSeries => "DeepCool AK Digital Series",
            Self::AgSeries => "DeepCool AG Digital Series",
            Self::LsSeries => "DeepCool LS Digital Series",
            Self::LdSeries => "DeepCool LD Digital Series",
            Self::LqSeries => "DeepCool LQ / Assassin IV Series",
            Self::Ak400Pro => "DeepCool AK400 Digital Pro",
            Self::Ak620Pro => "DeepCool AK500 / AK620 Digital Pro",
            Self::ChSeries => "DeepCool CH Digital / Morpheus",
            Self::ChSeriesGen2 => "DeepCool CH170 / CH270 / CH690",
            Self::Ch510 => "DeepCool CH510 Mesh Digital",
            Self::Unknown(_) => "DeepCool USB Device",
        }
    }

    pub fn capabilities(self) -> DeviceCapabilities {
        match self {
            Self::LpSeries => DeviceCapabilities {
                has_dot_matrix: true,
                matrix_size: Some((14, 14)),
                supports_secondary: true,
                supports_rotation: true,
                supports_fahrenheit: true,
                supports_alarm: false,
            },
            Self::AkSeries | Self::LsSeries => DeviceCapabilities {
                has_dot_matrix: false,
                matrix_size: None,
                supports_secondary: false,
                supports_rotation: false,
                supports_fahrenheit: true,
                supports_alarm: true,
            },
            Self::AgSeries => DeviceCapabilities {
                has_dot_matrix: false,
                matrix_size: None,
                supports_secondary: false,
                supports_rotation: false,
                supports_fahrenheit: false,
                supports_alarm: true,
            },
            Self::ChSeries => DeviceCapabilities {
                has_dot_matrix: false,
                matrix_size: None,
                supports_secondary: true,
                supports_rotation: false,
                supports_fahrenheit: true,
                supports_alarm: false,
            },
            _ => DeviceCapabilities {
                has_dot_matrix: false,
                matrix_size: None,
                supports_secondary: false,
                supports_rotation: false,
                supports_fahrenheit: true,
                supports_alarm: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DeviceCapabilities {
    pub has_dot_matrix: bool,
    pub matrix_size: Option<(usize, usize)>,
    pub supports_secondary: bool,
    pub supports_rotation: bool,
    pub supports_fahrenheit: bool,
    pub supports_alarm: bool,
}

#[derive(Debug, Clone)]
pub struct DetectedDevice {
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: String,
    pub serial: Option<String>,
    pub series: DeviceSeries,
    pub se_mode: bool,
}

impl DetectedDevice {
    pub fn capabilities(&self) -> DeviceCapabilities {
        self.series.capabilities()
    }
}

fn usb_lock_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p.join("opendeepcool-usb.lock");
        }
    }
    std::env::temp_dir().join("opendeepcool-usb.lock")
}

/// Acquires a non-blocking process-wide exclusive lock so GUI and daemon never write to USB concurrently.
fn try_acquire_usb_lock() -> Option<File> {
    let path = usb_lock_path();
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(_) => None,
    }
}

pub struct HardwareController {
    device: Option<HidDevice>,
    _usb_lock: Option<File>,
    pub owned_by_other_instance: bool,
    pub detected: Option<DetectedDevice>,
    pub last_error: Option<String>,
    last_packet: Option<Vec<u8>>,
    last_write_time: Instant,
}

impl HardwareController {
    /// Offline simulated controller for headless CI / visual snapshot tests (never opens USB).
    pub fn simulated() -> Self {
        Self {
            device: None,
            _usb_lock: None,
            owned_by_other_instance: false,
            detected: Some(DetectedDevice {
                vendor_id: DEEPCOOL_VENDOR_ID,
                product_id: 0x000C,
                product_name: "LP-Series".to_string(),
                serial: None,
                series: DeviceSeries::LpSeries,
                se_mode: false,
            }),
            last_error: None,
            last_packet: None,
            last_write_time: Instant::now(),
        }
    }

    pub fn discover_and_connect() -> Self {
        let api = match HidApi::new() {
            Ok(api) => api,
            Err(e) => {
                return Self {
                    device: None,
                    _usb_lock: None,
                    owned_by_other_instance: false,
                    detected: None,
                    last_error: Some(format!("Falha ao iniciar HIDAPI: {e}")),
                    last_packet: None,
                    last_write_time: Instant::now(),
                };
            }
        };

        for info in api.device_list() {
            let vid = info.vendor_id();
            let pid = info.product_id();
            let is_deepcool = vid == DEEPCOOL_VENDOR_ID
                || (vid == CH510_VENDOR_ID && pid == CH510_PRODUCT_ID);
            if !is_deepcool {
                continue;
            }

            let series = DeviceSeries::from_vid_pid(vid, pid);
            // Security/Hardware safety: never open or write to unrecognized USB devices
            if matches!(series, DeviceSeries::Unknown(_)) {
                continue;
            }

            let product_name = info
                .product_string()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| series.display_name().to_string());
            let serial = info.serial_number().map(|s| s.to_string());
            let se_mode = product_name.to_ascii_uppercase().contains("DIGITAL SE");

            let detected = DetectedDevice {
                vendor_id: vid,
                product_id: pid,
                product_name,
                serial,
                series,
                se_mode,
            };

            // Acquire exclusive cross-process USB lock before opening HID handle
            let Some(lock_file) = try_acquire_usb_lock() else {
                return Self {
                    device: None,
                    _usb_lock: None,
                    owned_by_other_instance: true,
                    detected: Some(detected),
                    last_error: None,
                    last_packet: None,
                    last_write_time: Instant::now(),
                };
            };

            match info.open_device(&api) {
                Ok(dev) => {
                    // Send one-time init handshake packets if required by segment-display models
                    for init_pkt in segment_displays::init_packets(series, se_mode) {
                        let _ = dev.write(&init_pkt);
                    }
                    return Self {
                        device: Some(dev),
                        _usb_lock: Some(lock_file),
                        owned_by_other_instance: false,
                        detected: Some(detected),
                        last_error: None,
                        last_packet: None,
                        last_write_time: Instant::now() - Duration::from_secs(10),
                    };
                }
                Err(e) => {
                    return Self {
                        device: None,
                        _usb_lock: None,
                        owned_by_other_instance: false,
                        detected: Some(detected),
                        last_error: Some(format!(
                            "Dispositivo encontrado ({vid:04x}:{pid:04x}), mas sem permissão HID: {e}"
                        )),
                        last_packet: None,
                        last_write_time: Instant::now(),
                    };
                }
            }
        }

        Self {
            device: None,
            _usb_lock: None,
            owned_by_other_instance: false,
            detected: None,
            last_error: None,
            last_packet: None,
            last_write_time: Instant::now(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.device.is_some()
    }

    /// Sends a pre-rotated 14x14 matrix to LP-Series with dirty-checking and 15 FPS rate-limiting.
    pub fn send_lp_matrix_rotated(&mut self, rotated_matrix: &Matrix14) -> bool {
        let Some(dev) = self.device.as_ref() else {
            return false;
        };
        let packet = lp_series::build_hid_packet(rotated_matrix, 0);

        let elapsed = self.last_write_time.elapsed();
        let keepalive_due = elapsed >= Duration::from_secs(2);
        if !keepalive_due && self.last_packet.as_deref() == Some(&packet[..]) {
            return true;
        }
        if elapsed < Duration::from_millis(66) {
            return true;
        }

        match dev.write(&packet) {
            Ok(_) => {
                self.last_error = None;
                self.last_packet = Some(packet.to_vec());
                self.last_write_time = Instant::now();
                true
            }
            Err(e) => {
                self.last_error = Some(format!("Erro de escrita HID (desconectado): {e}"));
                self.device = None;
                self._usb_lock = None;
                self.last_packet = None;
                false
            }
        }
    }

    pub fn send_lp_matrix(&mut self, matrix: &Matrix14, rotation: u16) -> bool {
        let rotated = if rotation > 0 {
            lp_series::rotate_matrix(matrix, rotation)
        } else {
            *matrix
        };
        self.send_lp_matrix_rotated(&rotated)
    }

    pub fn send_segment_update(&mut self, snapshot: &SystemSnapshot, config: &AppConfig) -> bool {
        let (Some(dev), Some(det)) = (self.device.as_ref(), self.detected.as_ref()) else {
            return false;
        };
        let Some(payload) = segment_displays::build_payload(det.series, det.se_mode, snapshot, config)
        else {
            return false;
        };
        match dev.write(&payload) {
            Ok(_) => {
                self.last_error = None;
                self.last_packet = Some(payload);
                self.last_write_time = Instant::now();
                true
            }
            Err(e) => {
                self.last_error = Some(format!("Erro de escrita HID (desconectado): {e}"));
                self.device = None;
                self._usb_lock = None;
                self.last_packet = None;
                false
            }
        }
    }
}
