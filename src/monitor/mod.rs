pub mod audio;
pub mod cpu;
pub mod gpu;
pub mod media;
#[cfg(target_os = "windows")]
pub mod intel_gpu;
#[cfg(target_os = "windows")]
pub mod pawnio;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub cpu_name: String,
    pub cpu_temp_c: f32,
    pub cpu_usage_pct: f32,
    pub cpu_power_w: f32,
    pub gpu_name: String,
    pub gpu_temp_c: f32,
    pub gpu_usage_pct: f32,
    pub gpu_power_w: f32,
    pub has_gpu: bool,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_name: "Detectando CPU...".to_string(),
            cpu_temp_c: 42.0,
            cpu_usage_pct: 12.0,
            cpu_power_w: 35.0,
            gpu_name: "Detectando GPU...".to_string(),
            gpu_temp_c: 45.0,
            gpu_usage_pct: 8.0,
            gpu_power_w: 28.0,
            has_gpu: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
}

impl MediaState {
    pub fn display_marquee(&self) -> String {
        if !self.title.is_empty() && !self.artist.is_empty() {
            format!("♪ {} - {}   ", self.artist, self.title)
        } else if !self.title.is_empty() {
            format!("♪ {}   ", self.title)
        } else {
            "♪ SEM MIDIA   ".to_string()
        }
    }
}

pub struct MonitorHub {
    pub system: Arc<Mutex<SystemSnapshot>>,
    pub media: Arc<Mutex<MediaState>>,
    pub audio_bands: Arc<Mutex<[f32; 14]>>,
    audio_needed: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
}

impl MonitorHub {
    pub fn start() -> Self {
        let system = Arc::new(Mutex::new(SystemSnapshot::default()));
        let media = Arc::new(Mutex::new(MediaState::default()));
        let audio_bands = Arc::new(Mutex::new([0.0f32; 14]));
        let audio_needed = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::new(AtomicBool::new(false));

        // Thread 1: CPU & GPU telemetry (900ms cadence)
        let sys_clone = Arc::clone(&system);
        let sd1 = Arc::clone(&shutdown);
        thread::spawn(move || {
            let mut cpu_mon = cpu::CpuMonitor::new();
            let mut gpu_mon = gpu::GpuMonitor::new();
            if let Ok(mut s) = sys_clone.lock() {
                s.cpu_name = cpu_mon.name().to_string();
                s.gpu_name = gpu_mon.name().to_string();
                s.has_gpu = gpu_mon.is_available();
            }
            while !sd1.load(Ordering::Relaxed) {
                let (ct, cu, cp) = cpu_mon.sample();
                let (gt, gu, gp) = gpu_mon.sample();
                if let Ok(mut s) = sys_clone.lock() {
                    s.cpu_temp_c = ct;
                    s.cpu_usage_pct = cu;
                    s.cpu_power_w = cp;
                    s.gpu_temp_c = gt;
                    s.gpu_usage_pct = gu;
                    s.gpu_power_w = gp;
                }
                thread::sleep(Duration::from_millis(900));
            }
        });

        // Thread 2: MPRIS Now Playing (1.2s cadence)
        let media_clone = Arc::clone(&media);
        let sd2 = Arc::clone(&shutdown);
        thread::spawn(move || {
            while !sd2.load(Ordering::Relaxed) {
                let state = media::poll_mpris();
                if let Ok(mut m) = media_clone.lock() {
                    *m = state;
                }
                thread::sleep(Duration::from_millis(1200));
            }
        });

        // Thread 3: On-demand 14-band PipeWire/PulseAudio spectrum
        audio::spawn_audio_spectrum_thread(
            Arc::clone(&audio_bands),
            Arc::clone(&audio_needed),
            Arc::clone(&shutdown),
        );

        Self {
            system,
            media,
            audio_bands,
            audio_needed,
            shutdown,
        }
    }

    pub fn set_audio_needed(&self, needed: bool) {
        self.audio_needed.store(needed, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.audio_needed.store(false, Ordering::Relaxed);
        self.shutdown.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> SystemSnapshot {
        self.system.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn media_state(&self) -> MediaState {
        self.media.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn bands(&self) -> [f32; 14] {
        self.audio_bands.lock().map(|g| *g).unwrap_or([0.0; 14])
    }
}

impl Drop for MonitorHub {
    fn drop(&mut self) {
        self.stop();
    }
}
