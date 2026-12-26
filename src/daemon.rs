//! Headless background daemon mode (`opendeepcool --daemon`).
//! Watches `~/.config/opendeepcool/config.toml` for live updates and drives the USB cooler.

use crate::config::AppConfig;
use crate::devices::lp_series::AnimationEngine;
use crate::devices::{DeviceSeries, HardwareController};
use crate::monitor::MonitorHub;
use std::fs;
use std::thread;
use std::time::{Duration, SystemTime};

pub fn run_daemon() -> anyhow::Result<()> {
    log::info!("Iniciando OpenDeepCool em modo daemon...");
    let monitors = MonitorHub::start();
    let mut hw = HardwareController::discover_and_connect();
    let mut config = AppConfig::load();
    monitors.set_audio_needed(config.needs_audio_capture());
    let mut engine = AnimationEngine::new();

    let cfg_path = AppConfig::config_path();
    let mut last_mtime: Option<SystemTime> = fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();

    if let Some(ref dev) = hw.detected {
        log::info!(
            "Dispositivo detectado: {} ({:04x}:{:04x})",
            dev.product_name,
            dev.vendor_id,
            dev.product_id
        );
    } else {
        log::warn!("Nenhum dispositivo DeepCool encontrado ainda; aguardando conexão USB...");
    }

    let mut tick: u64 = 0;
    loop {
        tick = tick.wrapping_add(1);

        // Hot-reload config every ~0.5s
        if tick % 10 == 0 {
            if let Ok(meta) = fs::metadata(&cfg_path) {
                if let Ok(mtime) = meta.modified() {
                    if last_mtime != Some(mtime) {
                        last_mtime = Some(mtime);
                        config = AppConfig::load();
                        monitors.set_audio_needed(config.needs_audio_capture());
                        log::info!("Configuração recarregada: cena {:?}", config.active_scene);
                    }
                }
            }
        }

        // Reconnect USB if disconnected
        if !hw.is_connected() && tick % 40 == 0 {
            hw = HardwareController::discover_and_connect();
        }

        let snap = monitors.snapshot();
        let media = monitors.media_state();
        let bands = monitors.bands();

        if hw.is_connected() && config.live_output_enabled {
            let is_lp = hw
                .detected
                .as_ref()
                .map(|d| d.series == DeviceSeries::LpSeries)
                .unwrap_or(false);

            if is_lp {
                let frame = engine.next_frame(&config, &snap, &media, &bands);
                hw.send_lp_matrix(&frame, config.rotation);
            } else if tick % 18 == 0 {
                hw.send_segment_update(&snap, &config);
            }
        }

        thread::sleep(Duration::from_millis(50));
    }
}
