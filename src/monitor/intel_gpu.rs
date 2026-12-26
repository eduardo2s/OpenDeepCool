//! Native Windows Intel Arc / Xe GPU Telemetry via Intel Graphics Control Library (`ControlLib.dll`).
//! Reads GPU name, temperature (°C), utilization (%), and power draw (W) directly from the official
//! Intel graphics driver with zero external software or administrator privileges required.

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const CTL_RESULT_SUCCESS: i32 = 0;
const CTL_IMPL_VERSION: u32 = (1 << 16) | 1;
const CTL_INIT_FLAG_USE_LEVEL_ZERO: u32 = 1 << 0;
const CTL_ADAPTER_FLAG_INTEGRATED: u32 = 1 << 0;
const CTL_DEVICE_TYPE_GRAPHICS: u32 = 1;
const CTL_MAX_DEVICE_NAME_LEN: usize = 100;
const CTL_MAX_RESERVED_SIZE: usize = 112;
const CTL_PSU_COUNT: usize = 5;
const CTL_FAN_COUNT: usize = 5;

const CTL_DATA_TYPE_INT8: i32 = 0;
const CTL_DATA_TYPE_UINT8: i32 = 1;
const CTL_DATA_TYPE_INT16: i32 = 2;
const CTL_DATA_TYPE_UINT16: i32 = 3;
const CTL_DATA_TYPE_INT32: i32 = 4;
const CTL_DATA_TYPE_UINT32: i32 = 5;
const CTL_DATA_TYPE_INT64: i32 = 6;
const CTL_DATA_TYPE_UINT64: i32 = 7;
const CTL_DATA_TYPE_FLOAT: i32 = 8;
const CTL_DATA_TYPE_DOUBLE: i32 = 9;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtlApplicationId {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtlInitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    application_uid: CtlApplicationId,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtlFirmwareVersion {
    major_version: u64,
    minor_version: u64,
    build_number: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtlAdapterBdf {
    bus: u8,
    device: u8,
    function: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CtlDeviceAdapterProperties {
    size: u32,
    version: u8,
    p_device_id: *mut c_void,
    device_id_size: u32,
    device_type: u32,
    supported_subfunction_flags: u32,
    driver_version: u64,
    firmware_version: CtlFirmwareVersion,
    pci_vendor_id: u32,
    pci_device_id: u32,
    rev_id: u32,
    num_eus_per_sub_slice: u32,
    num_sub_slices_per_slice: u32,
    num_slices: u32,
    name: [c_char; CTL_MAX_DEVICE_NAME_LEN],
    graphics_adapter_properties: u32,
    frequency: u32,
    pci_subsys_id: u16,
    pci_subsys_vendor_id: u16,
    adapter_bdf: CtlAdapterBdf,
    num_xe_cores: u32,
    reserved: [u8; CTL_MAX_RESERVED_SIZE],
}

impl Default for CtlDeviceAdapterProperties {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
union CtlDataValue {
    data8: i8,
    datau8: u8,
    data16: i16,
    datau16: u16,
    data32: i32,
    datau32: u32,
    data64: i64,
    datau64: u64,
    datafloat: f32,
    datadouble: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CtlOcTelemetryItem {
    b_supported: bool,
    units: i32,
    data_type: i32,
    value: CtlDataValue,
}

impl CtlOcTelemetryItem {
    fn as_f64(&self) -> Option<f64> {
        if !self.b_supported {
            return None;
        }
        let v = unsafe {
            match self.data_type {
                CTL_DATA_TYPE_INT8 => self.value.data8 as f64,
                CTL_DATA_TYPE_UINT8 => self.value.datau8 as f64,
                CTL_DATA_TYPE_INT16 => self.value.data16 as f64,
                CTL_DATA_TYPE_UINT16 => self.value.datau16 as f64,
                CTL_DATA_TYPE_INT32 => self.value.data32 as f64,
                CTL_DATA_TYPE_UINT32 => self.value.datau32 as f64,
                CTL_DATA_TYPE_INT64 => self.value.data64 as f64,
                CTL_DATA_TYPE_UINT64 => self.value.datau64 as f64,
                CTL_DATA_TYPE_FLOAT => self.value.datafloat as f64,
                CTL_DATA_TYPE_DOUBLE => self.value.datadouble,
                _ => return None,
            }
        };
        if v.is_finite() {
            Some(v)
        } else {
            None
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CtlPsuInfo {
    b_supported: bool,
    psu_type: i32,
    energy_counter: CtlOcTelemetryItem,
    voltage: CtlOcTelemetryItem,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CtlPowerTelemetry {
    size: u32,
    version: u8,
    time_stamp: CtlOcTelemetryItem,
    gpu_energy_counter: CtlOcTelemetryItem,
    gpu_voltage: CtlOcTelemetryItem,
    gpu_current_clock_frequency: CtlOcTelemetryItem,
    gpu_current_temperature: CtlOcTelemetryItem,
    global_activity_counter: CtlOcTelemetryItem,
    render_compute_activity_counter: CtlOcTelemetryItem,
    media_activity_counter: CtlOcTelemetryItem,
    gpu_power_limited: bool,
    gpu_temperature_limited: bool,
    gpu_current_limited: bool,
    gpu_voltage_limited: bool,
    gpu_utilization_limited: bool,
    vram_energy_counter: CtlOcTelemetryItem,
    vram_voltage: CtlOcTelemetryItem,
    vram_current_clock_frequency: CtlOcTelemetryItem,
    vram_current_effective_frequency: CtlOcTelemetryItem,
    vram_read_bandwidth_counter: CtlOcTelemetryItem,
    vram_write_bandwidth_counter: CtlOcTelemetryItem,
    vram_current_temperature: CtlOcTelemetryItem,
    vram_power_limited: bool,
    vram_temperature_limited: bool,
    vram_current_limited: bool,
    vram_voltage_limited: bool,
    vram_utilization_limited: bool,
    total_card_energy_counter: CtlOcTelemetryItem,
    psu: [CtlPsuInfo; CTL_PSU_COUNT],
    fan_speed: [CtlOcTelemetryItem; CTL_FAN_COUNT],
    gpu_vr_temp: CtlOcTelemetryItem,
    vram_vr_temp: CtlOcTelemetryItem,
    sa_vr_temp: CtlOcTelemetryItem,
    gpu_effective_clock: CtlOcTelemetryItem,
    gpu_over_voltage_percent: CtlOcTelemetryItem,
    gpu_power_percent: CtlOcTelemetryItem,
    gpu_temperature_percent: CtlOcTelemetryItem,
    vram_read_bandwidth: CtlOcTelemetryItem,
    vram_write_bandwidth: CtlOcTelemetryItem,
}

impl Default for CtlPowerTelemetry {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

type FnCtlInit = unsafe extern "C" fn(*mut CtlInitArgs, *mut *mut c_void) -> i32;
type FnCtlClose = unsafe extern "C" fn(*mut c_void) -> i32;
type FnCtlEnumerateDevices =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
type FnCtlGetDeviceProperties =
    unsafe extern "C" fn(*mut c_void, *mut CtlDeviceAdapterProperties) -> i32;
type FnCtlPowerTelemetryGet =
    unsafe extern "C" fn(*mut c_void, *mut CtlPowerTelemetry) -> i32;

pub struct IntelGpuMonitor {
    module: HMODULE,
    api_handle: *mut c_void,
    device_handle: *mut c_void,
    fn_close: FnCtlClose,
    fn_telemetry: FnCtlPowerTelemetryGet,
    pub name: String,
    prev_ts: Option<f64>,
    prev_energy: Option<f64>,
    prev_activity: Option<f64>,
}

unsafe impl Send for IntelGpuMonitor {}

impl IntelGpuMonitor {
    pub fn try_open() -> Option<Self> {
        let wide = HSTRING::from("ControlLib.dll");
        let module = unsafe { LoadLibraryW(&wide).ok()? };
        if module.is_invalid() {
            return None;
        }

        unsafe {
            let Some(fn_init) = GetProcAddress(module, PCSTR(b"ctlInit\0".as_ptr())) else {
                let _ = FreeLibrary(module);
                return None;
            };
            let Some(fn_close) = GetProcAddress(module, PCSTR(b"ctlClose\0".as_ptr())) else {
                let _ = FreeLibrary(module);
                return None;
            };
            let Some(fn_enum) = GetProcAddress(module, PCSTR(b"ctlEnumerateDevices\0".as_ptr()))
            else {
                let _ = FreeLibrary(module);
                return None;
            };
            let Some(fn_props) =
                GetProcAddress(module, PCSTR(b"ctlGetDeviceProperties\0".as_ptr()))
            else {
                let _ = FreeLibrary(module);
                return None;
            };
            let Some(fn_telemetry) =
                GetProcAddress(module, PCSTR(b"ctlPowerTelemetryGet\0".as_ptr()))
            else {
                let _ = FreeLibrary(module);
                return None;
            };

            let fn_init: FnCtlInit = std::mem::transmute(fn_init);
            let fn_close: FnCtlClose = std::mem::transmute(fn_close);
            let fn_enum: FnCtlEnumerateDevices = std::mem::transmute(fn_enum);
            let fn_props: FnCtlGetDeviceProperties = std::mem::transmute(fn_props);
            let fn_telemetry: FnCtlPowerTelemetryGet = std::mem::transmute(fn_telemetry);

            let mut init_args = CtlInitArgs {
                size: std::mem::size_of::<CtlInitArgs>() as u32,
                version: 0,
                app_version: CTL_IMPL_VERSION,
                flags: CTL_INIT_FLAG_USE_LEVEL_ZERO,
                supported_version: 0,
                application_uid: CtlApplicationId::default(),
            };
            let mut api_handle: *mut c_void = ptr::null_mut();
            let mut res = fn_init(&mut init_args, &mut api_handle);
            if res != CTL_RESULT_SUCCESS || api_handle.is_null() {
                // Retry without Level Zero flag
                init_args.flags = 0;
                res = fn_init(&mut init_args, &mut api_handle);
                if res != CTL_RESULT_SUCCESS || api_handle.is_null() {
                    let _ = FreeLibrary(module);
                    return None;
                }
            }

            let mut count: u32 = 0;
            if fn_enum(api_handle, &mut count, ptr::null_mut()) != CTL_RESULT_SUCCESS || count == 0 {
                let _ = fn_close(api_handle);
                let _ = FreeLibrary(module);
                return None;
            }
            let count_usize = (count as usize).min(16);
            let mut handles = vec![ptr::null_mut(); count_usize];
            count = count_usize as u32;
            if fn_enum(api_handle, &mut count, handles.as_mut_ptr()) != CTL_RESULT_SUCCESS {
                let _ = fn_close(api_handle);
                let _ = FreeLibrary(module);
                return None;
            }

            // Pick discrete Intel Arc GPU first, fallback to first graphics adapter
            let mut chosen: Option<(*mut c_void, String, bool)> = None;
            for &h in handles.iter().take(count as usize) {
                if h.is_null() {
                    continue;
                }
                let mut props = CtlDeviceAdapterProperties::default();
                props.size = std::mem::size_of::<CtlDeviceAdapterProperties>() as u32;
                props.version = 1;
                if fn_props(h, &mut props) != CTL_RESULT_SUCCESS {
                    continue;
                }
                if props.device_type != CTL_DEVICE_TYPE_GRAPHICS {
                    continue;
                }
                let is_discrete =
                    (props.graphics_adapter_properties & CTL_ADAPTER_FLAG_INTEGRATED) == 0;
                let name = CStr::from_ptr(props.name.as_ptr())
                    .to_string_lossy()
                    .trim()
                    .to_string();
                let name = if name.is_empty() {
                    "Intel Arc GPU".to_string()
                } else {
                    name
                };
                if chosen.is_none() || (is_discrete && !chosen.as_ref().unwrap().2) {
                    chosen = Some((h, name, is_discrete));
                }
            }

            let Some((device_handle, name, _)) = chosen else {
                let _ = fn_close(api_handle);
                let _ = FreeLibrary(module);
                return None;
            };

            let mut mon = Self {
                module,
                api_handle,
                device_handle,
                fn_close,
                fn_telemetry,
                name,
                prev_ts: None,
                prev_energy: None,
                prev_activity: None,
            };
            // Prime delta counters
            let _ = mon.sample();
            log::info!("Intel IGCL: initialized GPU monitor for {}", mon.name);
            Some(mon)
        }
    }

    pub fn sample(&mut self) -> (f32, f32, f32) {
        let mut tel = CtlPowerTelemetry::default();
        tel.size = std::mem::size_of::<CtlPowerTelemetry>() as u32;
        tel.version = 1;

        let mut res = unsafe { (self.fn_telemetry)(self.device_handle, &mut tel) };
        if res != CTL_RESULT_SUCCESS {
            tel.version = 0;
            res = unsafe { (self.fn_telemetry)(self.device_handle, &mut tel) };
            if res != CTL_RESULT_SUCCESS {
                return (0.0, 0.0, 0.0);
            }
        }

        let temp = tel
            .gpu_current_temperature
            .as_f64()
            .unwrap_or(0.0) as f32;

        let ts = tel.time_stamp.as_f64();
        let energy = tel
            .total_card_energy_counter
            .as_f64()
            .filter(|&v| v > 0.0)
            .or_else(|| tel.gpu_energy_counter.as_f64().filter(|&v| v > 0.0))
            .or_else(|| {
                let mut sum = 0.0;
                let mut any = false;
                for p in &tel.psu {
                    if p.b_supported {
                        if let Some(v) = p.energy_counter.as_f64().filter(|&v| v > 0.0) {
                            sum += v;
                            any = true;
                        }
                    }
                }
                if any { Some(sum) } else { None }
            });
        let activity = tel
            .global_activity_counter
            .as_f64()
            .or_else(|| tel.render_compute_activity_counter.as_f64());

        let mut usage = 0.0f32;
        let mut power = 0.0f32;

        if let (Some(cur_ts), Some(prev_ts)) = (ts, self.prev_ts) {
            let dt = cur_ts - prev_ts;
            if dt > 0.05 {
                if let (Some(cur_e), Some(prev_e)) = (energy, self.prev_energy) {
                    if cur_e >= prev_e {
                        power = ((cur_e - prev_e) / dt) as f32;
                    }
                }
                if let (Some(cur_a), Some(prev_a)) = (activity, self.prev_activity) {
                    if cur_a >= prev_a {
                        usage = (((cur_a - prev_a) / dt) * 100.0) as f32;
                    }
                }
            }
        }

        self.prev_ts = ts;
        self.prev_energy = energy;
        self.prev_activity = activity;

        (
            temp.clamp(0.0, 130.0),
            usage.clamp(0.0, 100.0),
            power.clamp(0.0, 800.0),
        )
    }
}

impl Drop for IntelGpuMonitor {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_close)(self.api_handle);
            let _ = FreeLibrary(self.module);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn probe_intel_gpu_live() {
        let mut gpu = IntelGpuMonitor::try_open().expect("Intel IGCL failed to open");
        std::thread::sleep(std::time::Duration::from_millis(600));
        let (temp, usage, power) = gpu.sample();
        println!(
            "Intel IGCL LIVE -> {} | Temp: {:.1} C | Usage: {:.1}% | Power: {:.1} W",
            gpu.name, temp, usage, power
        );
        assert!(temp > 5.0 && temp < 120.0, "Unexpected GPU temp: {temp}");
    }
}
