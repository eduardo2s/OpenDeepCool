//! Native Windows CPU Temperature & Package Power reader using PawnIO (GPL/LGPL open-source signed driver).
//! Supports:
//! - AMD Ryzen / Zen (Family 17h–1Ah: Zen 1 through Zen 5) via `AMDFamily17.bin` (SMN 0x00059800 + RAPL MSRs)
//! - Intel Core / Xeon via `IntelMSR.bin` (IA32_TEMPERATURE_TARGET + IA32_PACKAGE_THERM_STATUS + RAPL MSRs)

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::time::Instant;
use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const AMD_FAMILY17_BIN: &[u8] = include_bytes!("../../assets/pawnio/AMDFamily17.bin");
const INTEL_MSR_BIN: &[u8] = include_bytes!("../../assets/pawnio/IntelMSR.bin");

// AMD Zen registers
const AMD_SMN_THM_TCON_CUR_TMP: u64 = 0x0005_9800;
const AMD_MSR_PWR_UNIT: u64 = 0xC001_0299;
const AMD_MSR_PKG_ENERGY_STAT: u64 = 0xC001_029B;

// Intel Core registers
const INTEL_MSR_TEMPERATURE_TARGET: u64 = 0x0000_01A2;
const INTEL_MSR_PACKAGE_THERM_STATUS: u64 = 0x0000_01B1;
const INTEL_MSR_THERM_STATUS: u64 = 0x0000_019C;
const INTEL_MSR_RAPL_POWER_UNIT: u64 = 0x0000_0606;
const INTEL_MSR_PKG_ENERGY_STATUS: u64 = 0x0000_0611;

type FnPawnioOpen = unsafe extern "system" fn(*mut HANDLE) -> i32;
type FnPawnioLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type FnPawnioExecute = unsafe extern "system" fn(
    HANDLE,
    *const c_char,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
type FnPawnioClose = unsafe extern "system" fn(HANDLE) -> i32;

#[derive(Debug, Clone, Copy, PartialEq)]
enum CpuBackendKind {
    AmdZen,
    Intel { tj_max: f32 },
}

pub struct PawnIoCpuSensor {
    module: HMODULE,
    handle: HANDLE,
    fn_execute: FnPawnioExecute,
    fn_close: FnPawnioClose,
    kind: CpuBackendKind,
    energy_unit: f64,
    prev_energy: u32,
    prev_energy_time: Instant,
    has_energy: bool,
}

unsafe impl Send for PawnIoCpuSensor {}

impl PawnIoCpuSensor {
    pub fn try_open() -> Option<Self> {
        let module = load_pawnio_dll()?;
        unsafe {
            let fn_open: FnPawnioOpen = std::mem::transmute(
                GetProcAddress(module, PCSTR(b"pawnio_open\0".as_ptr()))?,
            );
            let fn_load: FnPawnioLoad = std::mem::transmute(
                GetProcAddress(module, PCSTR(b"pawnio_load\0".as_ptr()))?,
            );
            let fn_execute: FnPawnioExecute = std::mem::transmute(
                GetProcAddress(module, PCSTR(b"pawnio_execute\0".as_ptr()))?,
            );
            let fn_close: FnPawnioClose = std::mem::transmute(
                GetProcAddress(module, PCSTR(b"pawnio_close\0".as_ptr()))?,
            );

            // Try AMD Zen (Family 17h-1Ah) first, then Intel MSR
            if let Some(sensor) = Self::try_init_module(
                module,
                fn_open,
                fn_load,
                fn_execute,
                fn_close,
                AMD_FAMILY17_BIN,
                true,
            ) {
                log::info!("PawnIO: initialized AMD Zen (Family 17h-1Ah) sensor backend");
                return Some(sensor);
            }

            if let Some(sensor) = Self::try_init_module(
                module,
                fn_open,
                fn_load,
                fn_execute,
                fn_close,
                INTEL_MSR_BIN,
                false,
            ) {
                log::info!("PawnIO: initialized Intel MSR sensor backend");
                return Some(sensor);
            }

            let _ = FreeLibrary(module);
            None
        }
    }

    unsafe fn try_init_module(
        module: HMODULE,
        fn_open: FnPawnioOpen,
        fn_load: FnPawnioLoad,
        fn_execute: FnPawnioExecute,
        fn_close: FnPawnioClose,
        blob: &[u8],
        is_amd: bool,
    ) -> Option<Self> {
        let mut handle = HANDLE::default();
        let hr_open = fn_open(&mut handle);
        if hr_open < 0 || handle.is_invalid() {
            log::debug!("PawnIO: pawnio_open failed (HRESULT=0x{:08X})", hr_open as u32);
            return None;
        }

        let hr_load = fn_load(handle, blob.as_ptr(), blob.len());
        if hr_load < 0 {
            log::debug!(
                "PawnIO: pawnio_load ({}) failed (HRESULT=0x{:08X})",
                if is_amd { "AMDFamily17" } else { "IntelMSR" },
                hr_load as u32
            );
            let _ = fn_close(handle);
            return None;
        }

        let kind = if is_amd {
            CpuBackendKind::AmdZen
        } else {
            let tj_max = exec_1_to_1(fn_execute, handle, c"ioctl_read_msr", INTEL_MSR_TEMPERATURE_TARGET)
                .map(|raw| ((raw >> 16) & 0xFF) as f32)
                .filter(|&v| v >= 50.0 && v <= 130.0)
                .unwrap_or(100.0);
            CpuBackendKind::Intel { tj_max }
        };

        let unit_msr = if is_amd {
            AMD_MSR_PWR_UNIT
        } else {
            INTEL_MSR_RAPL_POWER_UNIT
        };
        let energy_msr = if is_amd {
            AMD_MSR_PKG_ENERGY_STAT
        } else {
            INTEL_MSR_PKG_ENERGY_STATUS
        };

        let energy_unit = exec_1_to_1(fn_execute, handle, c"ioctl_read_msr", unit_msr)
            .map(|raw| {
                let esu = ((raw >> 8) & 0x1F) as i32;
                0.5_f64.powi(esu)
            })
            .unwrap_or(0.0);

        let initial_energy = exec_1_to_1(fn_execute, handle, c"ioctl_read_msr", energy_msr);

        Some(Self {
            module,
            handle,
            fn_execute,
            fn_close,
            kind,
            energy_unit,
            prev_energy: initial_energy.map(|v| v as u32).unwrap_or(0),
            prev_energy_time: Instant::now(),
            has_energy: energy_unit > 0.0 && initial_energy.is_some(),
        })
    }

    pub fn sample(&mut self) -> (f32, f32) {
        let temp = match self.kind {
            CpuBackendKind::AmdZen => self.sample_amd_temp(),
            CpuBackendKind::Intel { tj_max } => self.sample_intel_temp(tj_max),
        };
        let power = self.sample_power();
        (temp.clamp(0.0, 130.0), power.clamp(0.0, 500.0))
    }

    fn sample_amd_temp(&self) -> f32 {
        let Some(raw64) = (unsafe {
            exec_1_to_1(
                self.fn_execute,
                self.handle,
                c"ioctl_read_smn",
                AMD_SMN_THM_TCON_CUR_TMP,
            )
        }) else {
            return 0.0;
        };
        let raw = raw64 as u32;
        let mut temp = ((raw >> 21) & 0x7FF) as f32 * 0.125;
        if (raw & (1 << 19)) != 0 {
            temp -= 49.0;
        }
        temp
    }

    fn sample_intel_temp(&self, tj_max: f32) -> f32 {
        let raw = unsafe {
            exec_1_to_1(
                self.fn_execute,
                self.handle,
                c"ioctl_read_msr",
                INTEL_MSR_PACKAGE_THERM_STATUS,
            )
            .or_else(|| {
                exec_1_to_1(
                    self.fn_execute,
                    self.handle,
                    c"ioctl_read_msr",
                    INTEL_MSR_THERM_STATUS,
                )
            })
        };
        let Some(val) = raw else {
            return 0.0;
        };
        let delta = ((val >> 16) & 0x7F) as f32;
        (tj_max - delta).max(0.0)
    }

    fn sample_power(&mut self) -> f32 {
        if !self.has_energy {
            return 0.0;
        }
        let energy_msr = match self.kind {
            CpuBackendKind::AmdZen => AMD_MSR_PKG_ENERGY_STAT,
            CpuBackendKind::Intel { .. } => INTEL_MSR_PKG_ENERGY_STATUS,
        };
        let Some(raw) = (unsafe {
            exec_1_to_1(self.fn_execute, self.handle, c"ioctl_read_msr", energy_msr)
        }) else {
            return 0.0;
        };
        let now = Instant::now();
        let dt = now.duration_since(self.prev_energy_time).as_secs_f64();
        let cur = raw as u32;
        let diff = cur.wrapping_sub(self.prev_energy);
        self.prev_energy = cur;
        self.prev_energy_time = now;

        if dt > 0.05 {
            ((diff as f64 * self.energy_unit) / dt) as f32
        } else {
            0.0
        }
    }
}

impl Drop for PawnIoCpuSensor {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_close)(self.handle);
            let _ = FreeLibrary(self.module);
        }
    }
}

unsafe fn exec_1_to_1(
    fn_execute: FnPawnioExecute,
    handle: HANDLE,
    name: &CStr,
    arg0: u64,
) -> Option<u64> {
    let input = [arg0];
    let mut output = [0u64; 1];
    let mut ret_size: usize = 0;
    let hr = fn_execute(
        handle,
        name.as_ptr(),
        input.as_ptr(),
        1,
        output.as_mut_ptr(),
        1,
        &mut ret_size,
    );
    if hr >= 0 && ret_size >= 1 {
        Some(output[0])
    } else {
        None
    }
}

fn load_pawnio_dll() -> Option<HMODULE> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("PawnIOLib.dll"));
        }
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("PawnIO").join("PawnIOLib.dll"));
    }
    candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
    candidates.push(PathBuf::from("PawnIOLib.dll"));

    for path in candidates {
        let wide = HSTRING::from(path.as_os_str());
        if let Ok(h) = unsafe { LoadLibraryW(&wide) } {
            if !h.is_invalid() {
                return Some(h);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn probe_pawnio_live() {
        let mut sensor = PawnIoCpuSensor::try_open().expect("PawnIO failed to open (run as Admin?)");
        std::thread::sleep(std::time::Duration::from_millis(250));
        let (temp, power) = sensor.sample();
        println!("PawnIO LIVE -> CPU Temp: {temp:.1} C | Package Power: {power:.1} W");
        assert!(temp > 10.0 && temp < 120.0, "Unexpected temp: {temp}");
    }
}
