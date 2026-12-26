//! Real-time 14-band audio spectrum capture:
//! - Linux: PipeWire / PulseAudio monitor sink (`pactl` + `parec`).
//! - Windows: WASAPI Loopback capture on the default render endpoint.
//! Runs on-demand (only while Music/AutoCycle-Music is active) and cleans up cleanly on exit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const SAMPLE_RATE: f32 = 16000.0;
const CHUNK_SAMPLES: usize = 512;

/// Center frequencies (Hz) for the 14 columns of the DeepCool LP-Series dot matrix.
const BAND_FREQS: [f32; 14] = [
    60.0, 100.0, 160.0, 250.0, 380.0, 560.0, 820.0, 1150.0, 1600.0, 2200.0, 3000.0, 4100.0, 5600.0,
    7200.0,
];

fn build_hann_window() -> [f32; CHUNK_SAMPLES] {
    let mut hann = [0.0f32; CHUNK_SAMPLES];
    for (i, w) in hann.iter_mut().enumerate() {
        *w = 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / CHUNK_SAMPLES as f32).cos());
    }
    hann
}

fn build_goertzel_coeffs() -> [f32; 14] {
    BAND_FREQS.map(|f| {
        let k = (0.5 + (CHUNK_SAMPLES as f32 * f) / SAMPLE_RATE).floor();
        let omega = (std::f32::consts::TAU * k) / CHUNK_SAMPLES as f32;
        2.0 * omega.cos()
    })
}

fn update_spectrum_bands(
    samples: &[f32; CHUNK_SAMPLES],
    coeffs: &[f32; 14],
    smoothed: &mut [f32; 14],
) {
    for (b, &coeff) in coeffs.iter().enumerate() {
        let mut s1 = 0.0f32;
        let mut s2 = 0.0f32;
        for &x in samples {
            let s0 = x + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        let mag = power.sqrt() / (CHUNK_SAMPLES as f32 * 0.14);
        let gain = 1.0 + (b as f32 * 0.14);
        let target = (mag * gain).powf(0.65).clamp(0.0, 1.0);

        if target > smoothed[b] {
            smoothed[b] = smoothed[b] * 0.35 + target * 0.65;
        } else {
            smoothed[b] = smoothed[b] * 0.72 + target * 0.28;
        }
    }
}

pub fn spawn_audio_spectrum_thread(
    shared: Arc<Mutex<[f32; 14]>>,
    audio_needed: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let hann = build_hann_window();
        let coeffs = build_goertzel_coeffs();

        while !shutdown.load(Ordering::Relaxed) {
            if !audio_needed.load(Ordering::Relaxed) {
                if let Ok(mut g) = shared.lock() {
                    *g = [0.0; 14];
                }
                thread::sleep(Duration::from_millis(250));
                continue;
            }

            #[cfg(not(target_os = "windows"))]
            if let Some(source) = linux::find_default_monitor_source() {
                let _ = linux::capture_loop(&source, &shared, &audio_needed, &shutdown, &hann, &coeffs);
            }

            #[cfg(target_os = "windows")]
            {
                let _ = win::capture_loop(&shared, &audio_needed, &shutdown, &hann, &coeffs);
            }

            thread::sleep(Duration::from_millis(800));
        }
    });
}

#[cfg(not(target_os = "windows"))]
mod linux {
    use super::{update_spectrum_bands, CHUNK_SAMPLES};
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    fn resolve_bin(name: &str) -> &'static str {
        match name {
            "pactl" if std::path::Path::new("/usr/bin/pactl").exists() => "/usr/bin/pactl",
            "parec" if std::path::Path::new("/usr/bin/parec").exists() => "/usr/bin/parec",
            _ => match name {
                "pactl" => "pactl",
                _ => "parec",
            },
        }
    }

    pub fn find_default_monitor_source() -> Option<String> {
        let out = Command::new(resolve_bin("pactl"))
            .arg("get-default-sink")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let sink = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if sink.is_empty()
            || sink.starts_with('-')
            || sink.len() > 256
            || !sink
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
        {
            return None;
        }
        Some(format!("{sink}.monitor"))
    }

    pub fn capture_loop(
        source: &str,
        shared: &Arc<Mutex<[f32; 14]>>,
        audio_needed: &Arc<AtomicBool>,
        shutdown: &Arc<AtomicBool>,
        hann: &[f32; CHUNK_SAMPLES],
        coeffs: &[f32; 14],
    ) -> anyhow::Result<()> {
        let device_arg = format!("--device={source}");
        let mut child = Command::new(resolve_bin("parec"))
            .args([
                "--format=s16le",
                "--channels=1",
                "--rate=16000",
                "--latency-msec=40",
                &device_arg,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        };

        let mut raw = vec![0u8; CHUNK_SAMPLES * 2];
        let mut samples = [0.0f32; CHUNK_SAMPLES];
        let mut smoothed = [0.0f32; 14];

        while !shutdown.load(Ordering::Relaxed) && audio_needed.load(Ordering::Relaxed) {
            if stdout.read_exact(&mut raw).is_err() {
                break;
            }
            for i in 0..CHUNK_SAMPLES {
                let s = i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]) as f32 / 32768.0;
                samples[i] = s * hann[i];
            }

            update_spectrum_bands(&samples, coeffs, &mut smoothed);

            if let Ok(mut guard) = shared.lock() {
                *guard = smoothed;
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod win {
    use super::{update_spectrum_bands, CHUNK_SAMPLES};
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use wasapi::{get_default_device, initialize_mta, Direction, SampleType, ShareMode, WaveFormat};

    pub fn capture_loop(
        shared: &Arc<Mutex<[f32; 14]>>,
        audio_needed: &Arc<AtomicBool>,
        shutdown: &Arc<AtomicBool>,
        hann: &[f32; CHUNK_SAMPLES],
        coeffs: &[f32; 14],
    ) -> anyhow::Result<()> {
        let _ = initialize_mta();
        let device = get_default_device(&Direction::Render)
            .map_err(|e| anyhow::anyhow!("WASAPI default render device: {e}"))?;
        let mut audio_client = device
            .get_iaudioclient()
            .map_err(|e| anyhow::anyhow!("WASAPI audio client: {e}"))?;

        let desired_format = WaveFormat::new(32, 32, &SampleType::Float, 16000, 1, None);
        let (_, min_time) = audio_client
            .get_periods()
            .map_err(|e| anyhow::anyhow!("WASAPI periods: {e}"))?;

        audio_client
            .initialize_client(
                &desired_format,
                min_time,
                &Direction::Capture,
                &ShareMode::Shared,
                true,
            )
            .map_err(|e| anyhow::anyhow!("WASAPI initialize loopback: {e}"))?;

        let h_event = audio_client
            .set_get_eventhandle()
            .map_err(|e| anyhow::anyhow!("WASAPI event handle: {e}"))?;
        let capture_client = audio_client
            .get_audiocaptureclient()
            .map_err(|e| anyhow::anyhow!("WASAPI capture client: {e}"))?;

        audio_client
            .start_stream()
            .map_err(|e| anyhow::anyhow!("WASAPI start stream: {e}"))?;

        let mut byte_queue: VecDeque<u8> = VecDeque::with_capacity(CHUNK_SAMPLES * 8);
        let mut samples = [0.0f32; CHUNK_SAMPLES];
        let mut smoothed = [0.0f32; 14];
        let chunk_bytes = CHUNK_SAMPLES * 4;

        while !shutdown.load(Ordering::Relaxed) && audio_needed.load(Ordering::Relaxed) {
            if h_event.wait_for_event(100).is_err() {
                // Silence or timeout: gently decay bars so display doesn't freeze
                for v in smoothed.iter_mut() {
                    *v *= 0.72;
                }
                if let Ok(mut guard) = shared.lock() {
                    *guard = smoothed;
                }
                continue;
            }

            if capture_client.read_from_device_to_deque(&mut byte_queue).is_err() {
                break;
            }

            while byte_queue.len() >= chunk_bytes {
                for i in 0..CHUNK_SAMPLES {
                    let b0 = byte_queue.pop_front().unwrap_or(0);
                    let b1 = byte_queue.pop_front().unwrap_or(0);
                    let b2 = byte_queue.pop_front().unwrap_or(0);
                    let b3 = byte_queue.pop_front().unwrap_or(0);
                    let s = f32::from_le_bytes([b0, b1, b2, b3]);
                    samples[i] = s * hann[i];
                }

                update_spectrum_bands(&samples, coeffs, &mut smoothed);

                if let Ok(mut guard) = shared.lock() {
                    *guard = smoothed;
                }
            }
        }

        let _ = audio_client.stop_stream();
        Ok(())
    }
}
