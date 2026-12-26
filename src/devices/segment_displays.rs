//! Exact packet encoders & init handshakes for non-matrix DeepCool Digital segment displays:
//! AK Series (incl. Digital SE), AG Series, LS Series, LD Series, LQ Series,
//! AK400 Pro, AK500/AK620 Pro, CH Series, CH Gen2 (CH170/270/690), and CH510 Mesh Digital.
//! Byte layouts ported faithfully from Nortank12/deepcool-digital-linux (GPL-3.0).

use crate::config::{AppConfig, TelemetryMetric};
use crate::devices::DeviceSeries;
use crate::monitor::SystemSnapshot;

fn temp_u8(c: f32, fahrenheit: bool) -> u8 {
    let val = if fahrenheit { (c * 9.0 / 5.0) + 32.0 } else { c };
    if val.is_finite() {
        val.round().clamp(0.0, 255.0) as u8
    } else {
        0
    }
}

fn temp_f32_safe(c: f32, fahrenheit: bool) -> f32 {
    let val = if fahrenheit { (c * 9.0 / 5.0) + 32.0 } else { c };
    if val.is_finite() {
        val.clamp(-40.0, 250.0)
    } else {
        0.0
    }
}

fn usage_bar(usage: u8) -> u8 {
    if usage < 15 {
        1
    } else {
        (usage as f32 / 10.0).round().clamp(1.0, 10.0) as u8
    }
}

fn apply_se_shift(mut data: [u8; 64], se_mode: bool) -> [u8; 64] {
    if se_mode {
        data.copy_within(1.., 0);
        data[63] = 0;
    }
    data
}

/// Returns any one-time initialization packets required by the device immediately after opening HID.
pub fn init_packets(series: DeviceSeries, se_mode: bool) -> Vec<Vec<u8>> {
    match series {
        DeviceSeries::AkSeries | DeviceSeries::LsSeries | DeviceSeries::ChSeries => {
            let mut pkt = [0u8; 64];
            pkt[0] = 16;
            pkt[1] = 170;
            vec![apply_se_shift(pkt, se_mode).to_vec()]
        }
        DeviceSeries::LdSeries => {
            let mut p1 = [0u8; 64];
            p1[0] = 16;
            p1[1] = 104;
            p1[2] = 1;
            p1[3] = 1;
            p1[4] = 2;
            p1[5] = 3;
            p1[6] = 1;
            p1[7] = 112;
            p1[8] = 22;

            let mut p2 = p1;
            p2[5] = 2;
            p2[6] = 0;
            p2[7] = 110;
            vec![p1.to_vec(), p2.to_vec()]
        }
        _ => Vec::new(),
    }
}

/// Builds the wire-ready HID payload for the given non-matrix DeepCool series.
pub fn build_payload(
    series: DeviceSeries,
    se_mode: bool,
    snapshot: &SystemSnapshot,
    config: &AppConfig,
) -> Option<Vec<u8>> {
    match series {
        DeviceSeries::AkSeries => Some(apply_se_shift(build_ak_packet(snapshot, config), se_mode).to_vec()),
        DeviceSeries::AgSeries => Some(build_ag_packet(snapshot, config).to_vec()),
        DeviceSeries::LsSeries => Some(build_ls_packet(snapshot, config).to_vec()),
        DeviceSeries::LdSeries => Some(build_ld_packet(snapshot, config).to_vec()),
        DeviceSeries::LqSeries => Some(build_lq_packet(snapshot, config).to_vec()),
        DeviceSeries::Ak400Pro => Some(build_ak400_pro_packet(snapshot, config).to_vec()),
        DeviceSeries::Ak620Pro => Some(build_ak620_pro_packet(snapshot, config).to_vec()),
        DeviceSeries::ChSeries => Some(build_ch_packet(snapshot, config).to_vec()),
        DeviceSeries::ChSeriesGen2 => Some(build_ch_gen2_packet(snapshot, config).to_vec()),
        DeviceSeries::Ch510 => Some(build_ch510_payload(snapshot, config)),
        DeviceSeries::LpSeries | DeviceSeries::Unknown(_) => None,
    }
}

fn build_ak_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;

    let usage = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    let temp = temp_u8(snapshot.cpu_temp_c, config.fahrenheit);
    data[2] = usage_bar(usage);

    match config.primary_metric {
        TelemetryMetric::CpuUsage => {
            data[1] = 76;
            data[3] = usage / 100;
            data[4] = (usage % 100) / 10;
            data[5] = usage % 10;
        }
        _ => {
            data[1] = if config.fahrenheit { 35 } else { 19 };
            data[3] = temp / 100;
            data[4] = (temp % 100) / 10;
            data[5] = temp % 10;
        }
    }

    let limit = if config.fahrenheit { 185 } else { 85 };
    data[6] = (config.alarm_enabled && temp >= limit) as u8;
    data
}

fn build_ag_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;

    let usage = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    // AG Series supports Celsius only and uses a 2-digit display (data[3..=4], alarm at data[5])
    let temp = temp_u8(snapshot.cpu_temp_c, false);

    match config.primary_metric {
        TelemetryMetric::CpuUsage => {
            data[1] = 76;
            data[3] = if usage < 100 { (usage % 100) / 10 } else { 9 };
            data[4] = if usage < 100 { usage % 10 } else { 9 };
        }
        _ => {
            data[1] = 19;
            data[3] = if temp < 100 { (temp % 100) / 10 } else { 9 };
            data[4] = if temp < 100 { temp % 10 } else { 9 };
        }
    }

    data[5] = (config.alarm_enabled && temp >= 85) as u8;
    data
}

fn build_ls_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;

    let usage = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    let power = snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16;
    let temp = temp_u8(snapshot.cpu_temp_c, config.fahrenheit);
    data[2] = usage_bar(usage);

    match config.primary_metric {
        TelemetryMetric::CpuPower => {
            data[1] = 76;
            data[3] = (power / 100) as u8;
            data[4] = ((power % 100) / 10) as u8;
            data[5] = (power % 10) as u8;
        }
        _ => {
            data[1] = if config.fahrenheit { 35 } else { 19 };
            data[3] = temp / 100;
            data[4] = (temp % 100) / 10;
            data[5] = temp % 10;
        }
    }

    let limit = if config.fahrenheit { 185 } else { 85 };
    data[6] = (config.alarm_enabled && temp >= limit) as u8;
    data
}

fn build_ld_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 1;
    data[4] = 11;
    data[5] = 1;
    data[6] = 2;
    data[7] = 5;

    let power = (snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
    data[8] = power[0];
    data[9] = power[1];
    data[10] = if config.fahrenheit { 1 } else { 0 };
    data[11..15].copy_from_slice(&temp_f32_safe(snapshot.cpu_temp_c, config.fahrenheit).to_be_bytes());
    data[15] = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;

    let checksum: u16 = data[1..=15].iter().map(|&x| x as u16).sum();
    data[16] = (checksum % 256) as u8;
    data[17] = 22;
    data
}

fn build_lq_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 8;
    data[4] = 12;
    data[5] = 1;
    data[6] = 2;

    let power = (snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
    data[7] = power[0];
    data[8] = power[1];
    data[9] = if config.fahrenheit { 1 } else { 0 };
    data[10..14].copy_from_slice(&temp_f32_safe(snapshot.cpu_temp_c, config.fahrenheit).to_be_bytes());
    data[14] = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    // Frequency (MHz) bytes 15..16 (0 if unavailable)
    data[15] = 0;
    data[16] = 0;

    let checksum: u16 = data[1..=16].iter().map(|&x| x as u16).sum();
    data[17] = (checksum % 256) as u8;
    data[18] = 22;
    data
}

fn build_ak400_pro_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 2;
    data[4] = 11;
    data[5] = 1;
    data[6] = 2;
    data[7] = 5;

    let power = (snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
    data[8] = power[0];
    data[9] = power[1];
    data[10] = if config.fahrenheit { 1 } else { 0 };
    data[11..15].copy_from_slice(&temp_f32_safe(snapshot.cpu_temp_c, config.fahrenheit).to_be_bytes());
    data[15] = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;

    let checksum: u16 = data[1..=15].iter().map(|&x| x as u16).sum();
    data[16] = (checksum % 256) as u8;
    data[17] = 22;
    data
}

fn build_ak620_pro_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 4;
    data[4] = 13;
    data[5] = 1;
    data[6] = 2;
    data[7] = 8;

    let power = (snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
    data[8] = power[0];
    data[9] = power[1];
    data[10] = if config.fahrenheit { 1 } else { 0 };
    data[11..15].copy_from_slice(&temp_f32_safe(snapshot.cpu_temp_c, config.fahrenheit).to_be_bytes());
    data[15] = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    data[16] = 0;
    data[17] = 0;

    let checksum: u16 = data[1..=17].iter().map(|&x| x as u16).sum();
    data[18] = (checksum % 256) as u8;
    data[19] = 22;
    data
}

fn build_ch_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;

    let unit = if config.fahrenheit { 35 } else { 19 };
    let cpu_temp = temp_u8(snapshot.cpu_temp_c, config.fahrenheit);
    let cpu_usage = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    let gpu_temp = temp_u8(snapshot.gpu_temp_c, config.fahrenheit);
    let gpu_usage = snapshot.gpu_usage_pct.round().clamp(0.0, 100.0) as u8;

    // CPU section (data[1..=5])
    match config.primary_metric {
        TelemetryMetric::CpuUsage => {
            data[1] = 76;
            data[3] = cpu_usage / 100;
            data[4] = (cpu_usage % 100) / 10;
            data[5] = cpu_usage % 10;
        }
        _ => {
            data[1] = unit;
            data[3] = cpu_temp / 100;
            data[4] = (cpu_temp % 100) / 10;
            data[5] = cpu_temp % 10;
        }
    }

    // GPU section (data[6..=10])
    match config.secondary_metric {
        Some(TelemetryMetric::GpuUsage) => {
            data[6] = 76;
            data[8] = gpu_usage / 100;
            data[9] = (gpu_usage % 100) / 10;
            data[10] = gpu_usage % 10;
        }
        _ => {
            data[6] = unit;
            data[8] = gpu_temp / 100;
            data[9] = (gpu_temp % 100) / 10;
            data[10] = gpu_temp % 10;
        }
    }

    // Status bars
    data[2] = usage_bar(cpu_usage);
    data[7] = usage_bar(gpu_usage);
    data
}

fn build_ch_gen2_packet(snapshot: &SystemSnapshot, config: &AppConfig) -> [u8; 64] {
    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 6;
    data[4] = 35;
    data[5] = 1;
    data[9] = if config.fahrenheit { 1 } else { 0 };

    let show_gpu = matches!(
        config.primary_metric,
        TelemetryMetric::GpuTemp | TelemetryMetric::GpuUsage | TelemetryMetric::GpuPower
    );

    if show_gpu {
        data[6] = 4;
        let power = (snapshot.gpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
        data[19] = power[0];
        data[20] = power[1];
        data[21..25].copy_from_slice(&temp_f32_safe(snapshot.gpu_temp_c, config.fahrenheit).to_be_bytes());
        data[25] = snapshot.gpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    } else {
        data[6] = 2;
        let power = (snapshot.cpu_power_w.round().clamp(0.0, 999.0) as u16).to_be_bytes();
        data[7] = power[0];
        data[8] = power[1];
        data[10..14].copy_from_slice(&temp_f32_safe(snapshot.cpu_temp_c, config.fahrenheit).to_be_bytes());
        data[14] = snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8;
    }

    let checksum: u16 = data[1..=39].iter().map(|&x| x as u16).sum();
    data[40] = (checksum % 256) as u8;
    data[41] = 22;
    data
}

fn build_ch510_payload(snapshot: &SystemSnapshot, config: &AppConfig) -> Vec<u8> {
    let unit = if config.fahrenheit { "F" } else { "C" };
    let show_gpu = matches!(
        config.primary_metric,
        TelemetryMetric::GpuTemp | TelemetryMetric::GpuUsage | TelemetryMetric::GpuPower
    );
    let (usage, temp) = if show_gpu {
        (
            snapshot.gpu_usage_pct.round().clamp(0.0, 100.0) as u8,
            temp_u8(snapshot.gpu_temp_c, config.fahrenheit),
        )
    } else {
        (
            snapshot.cpu_usage_pct.round().clamp(0.0, 100.0) as u8,
            temp_u8(snapshot.cpu_temp_c, config.fahrenheit),
        )
    };
    format!("HLXDATA({usage},{temp},0,0,{unit})\r\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_checksums_and_layouts_match_upstream() {
        let snap = SystemSnapshot {
            cpu_temp_c: 65.0,
            cpu_usage_pct: 42.0,
            cpu_power_w: 88.0,
            gpu_temp_c: 54.0,
            gpu_usage_pct: 30.0,
            gpu_power_w: 120.0,
            ..Default::default()
        };
        let cfg = AppConfig::default();

        // AG Series: 2 digits in data[3..4], alarm in data[5]
        let ag = build_payload(DeviceSeries::AgSeries, false, &snap, &cfg).unwrap();
        assert_eq!(ag[1], 19);
        assert_eq!(ag[3], 6);
        assert_eq!(ag[4], 5);
        assert_eq!(ag[5], 0);

        // LQ Series: header [16, 104, 1, 8, 12, 1, 2], checksum at 17, trailer 22 at 18
        let lq = build_payload(DeviceSeries::LqSeries, false, &snap, &cfg).unwrap();
        assert_eq!(&lq[0..7], &[16, 104, 1, 8, 12, 1, 2]);
        assert_eq!(lq[18], 22);
        let sum_lq: u16 = lq[1..=16].iter().map(|&x| x as u16).sum();
        assert_eq!(lq[17], (sum_lq % 256) as u8);

        // AK400 Pro: data[3] == 2
        let ak400 = build_payload(DeviceSeries::Ak400Pro, false, &snap, &cfg).unwrap();
        assert_eq!(ak400[3], 2);
        assert_eq!(ak400[17], 22);

        // AK620 Pro: data[3] == 4, trailer at 19
        let ak620 = build_payload(DeviceSeries::Ak620Pro, false, &snap, &cfg).unwrap();
        assert_eq!(ak620[3], 4);
        assert_eq!(ak620[19], 22);

        // CH Series: GPU in data[6..=10]
        let ch = build_payload(DeviceSeries::ChSeries, false, &snap, &cfg).unwrap();
        assert_eq!(ch[1], 19);
        assert_eq!(ch[6], 19);
        assert_eq!(ch[9], 5);
        assert_eq!(ch[10], 4);

        // CH510 ASCII format
        let ch510 = build_payload(DeviceSeries::Ch510, false, &snap, &cfg).unwrap();
        assert_eq!(String::from_utf8(ch510).unwrap(), "HLXDATA(42,65,0,0,C)\r\n");

        // Init packets exist for AK/LS/CH/LD
        assert_eq!(init_packets(DeviceSeries::AkSeries, false)[0][1], 170);
        assert_eq!(init_packets(DeviceSeries::AkSeries, true)[0][0], 170);
        assert_eq!(init_packets(DeviceSeries::LdSeries, false).len(), 2);
    }
}
