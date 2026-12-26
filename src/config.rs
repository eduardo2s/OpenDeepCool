use crate::i18n::{self, Key};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub type Matrix14 = [[bool; 14]; 14];

const MAX_CONFIG_BYTES: u64 = 64 * 1024;
static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Auto,
    EnUs,
    PtBr,
    Es,
    De,
    Fr,
    ZhCn,
    Ja,
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Self::Auto,
        Self::EnUs,
        Self::PtBr,
        Self::Es,
        Self::De,
        Self::Fr,
        Self::ZhCn,
        Self::Ja,
    ];

    pub fn native_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto (System)",
            Self::EnUs => "English",
            Self::PtBr => "Português (BR)",
            Self::Es => "Español",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::ZhCn => "简体中文",
            Self::Ja => "日本語",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelemetryMetric {
    CpuTemp,
    CpuUsage,
    CpuPower,
    GpuTemp,
    GpuUsage,
    GpuPower,
    Clock,
}

impl TelemetryMetric {
    pub const ALL: &'static [TelemetryMetric] = &[
        TelemetryMetric::CpuTemp,
        TelemetryMetric::CpuUsage,
        TelemetryMetric::CpuPower,
        TelemetryMetric::GpuTemp,
        TelemetryMetric::GpuUsage,
        TelemetryMetric::GpuPower,
        TelemetryMetric::Clock,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::CpuTemp => i18n::t(lang, Key::MetricCpuTemp),
            Self::CpuUsage => i18n::t(lang, Key::MetricCpuUsage),
            Self::CpuPower => i18n::t(lang, Key::MetricCpuPower),
            Self::GpuTemp => i18n::t(lang, Key::MetricGpuTemp),
            Self::GpuUsage => i18n::t(lang, Key::MetricGpuUsage),
            Self::GpuPower => i18n::t(lang, Key::MetricGpuPower),
            Self::Clock => i18n::t(lang, Key::MetricClock),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationKind {
    SpaceInvader,
    Snake,
    PacMan,
    Pong,
    MatrixRain,
    Wave,
    Heartbeat,
    Fire,
    BouncingBall,
    SpinningFan,
    Radar,
    GameOfLife,
}

impl AnimationKind {
    pub const ALL: &'static [AnimationKind] = &[
        AnimationKind::SpaceInvader,
        AnimationKind::Snake,
        AnimationKind::PacMan,
        AnimationKind::Pong,
        AnimationKind::MatrixRain,
        AnimationKind::Wave,
        AnimationKind::Heartbeat,
        AnimationKind::Fire,
        AnimationKind::BouncingBall,
        AnimationKind::SpinningFan,
        AnimationKind::Radar,
        AnimationKind::GameOfLife,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::SpaceInvader => i18n::t(lang, Key::AnimSpaceInvader),
            Self::Snake => i18n::t(lang, Key::AnimSnake),
            Self::PacMan => i18n::t(lang, Key::AnimPacMan),
            Self::Pong => i18n::t(lang, Key::AnimPong),
            Self::MatrixRain => i18n::t(lang, Key::AnimMatrixRain),
            Self::Wave => i18n::t(lang, Key::AnimWave),
            Self::Heartbeat => i18n::t(lang, Key::AnimHeartbeat),
            Self::Fire => i18n::t(lang, Key::AnimFire),
            Self::BouncingBall => i18n::t(lang, Key::AnimBouncingBall),
            Self::SpinningFan => i18n::t(lang, Key::AnimSpinningFan),
            Self::Radar => i18n::t(lang, Key::AnimRadar),
            Self::GameOfLife => i18n::t(lang, Key::AnimGameOfLife),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MusicDisplayStyle {
    TempTopEqBottom,
    TempTopTitleBottom,
    AudioSpectrum,
    ScrollingTitle,
    AutoSwitch,
}

impl MusicDisplayStyle {
    pub const ALL: &'static [MusicDisplayStyle] = &[
        MusicDisplayStyle::TempTopEqBottom,
        MusicDisplayStyle::TempTopTitleBottom,
        MusicDisplayStyle::AudioSpectrum,
        MusicDisplayStyle::ScrollingTitle,
        MusicDisplayStyle::AutoSwitch,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::TempTopEqBottom => i18n::t(lang, Key::MusicTempEq),
            Self::TempTopTitleBottom => i18n::t(lang, Key::MusicTempTitle),
            Self::AudioSpectrum => i18n::t(lang, Key::MusicFullEq),
            Self::ScrollingTitle => i18n::t(lang, Key::MusicTitleMiniEq),
            Self::AutoSwitch => i18n::t(lang, Key::MusicAutoSwitch),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveScene {
    Telemetry,
    PixelArt,
    MarqueeText,
    Animation,
    Music,
    Gif,
    AutoCycle,
}

impl ActiveScene {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Telemetry => i18n::t(lang, Key::SceneTelemetry),
            Self::PixelArt => i18n::t(lang, Key::ScenePixelArt),
            Self::MarqueeText => i18n::t(lang, Key::SceneMarquee),
            Self::Animation => i18n::t(lang, Key::SceneAnimation),
            Self::Music => i18n::t(lang, Key::SceneMusic),
            Self::Gif => i18n::t(lang, Key::SceneGif),
            Self::AutoCycle => i18n::t(lang, Key::SceneAutoCycle),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: Language,
    pub active_scene: ActiveScene,
    pub primary_metric: TelemetryMetric,
    pub secondary_metric: Option<TelemetryMetric>,
    pub fahrenheit: bool,
    pub rotation: u16,
    pub alarm_enabled: bool,
    pub marquee_text: String,
    pub marquee_speed_ms: u64,
    pub animation_kind: AnimationKind,
    pub animation_speed: f32,
    pub music_style: MusicDisplayStyle,
    pub music_fallback_telemetry: bool,
    pub minimize_to_tray: bool,
    pub cycle_interval_secs: u64,
    pub cycle_include_telemetry: bool,
    pub cycle_include_music: bool,
    pub cycle_include_clock: bool,
    pub cycle_include_animation: bool,
    pub cycle_include_pixel_art: bool,
    pub custom_matrix: Vec<String>,
    pub gif_path: Option<String>,
    pub gif_threshold: u8,
    pub gif_invert: bool,
    pub live_output_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::Auto,
            active_scene: ActiveScene::Telemetry,
            primary_metric: TelemetryMetric::CpuTemp,
            secondary_metric: Some(TelemetryMetric::CpuUsage),
            fahrenheit: false,
            rotation: 0,
            alarm_enabled: true,
            marquee_text: "OPENDEEPCOOL".to_string(),
            marquee_speed_ms: 110,
            animation_kind: AnimationKind::SpaceInvader,
            animation_speed: 0.70,
            music_style: MusicDisplayStyle::TempTopEqBottom,
            music_fallback_telemetry: true,
            minimize_to_tray: true,
            cycle_interval_secs: 8,
            cycle_include_telemetry: true,
            cycle_include_music: true,
            cycle_include_clock: true,
            cycle_include_animation: true,
            cycle_include_pixel_art: false,
            custom_matrix: matrix_to_strings(&crate::devices::lp_series::presets::deepcool_logo()),
            gif_path: None,
            gif_threshold: 128,
            gif_invert: false,
            live_output_enabled: true,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let mut dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        dir.push("opendeepcool");
        dir.push("config.toml");
        dir
    }

    pub fn sanitize(&mut self) {
        if !self.animation_speed.is_finite() {
            self.animation_speed = 0.70;
        }
        self.animation_speed = self.animation_speed.clamp(0.20, 2.50);
        self.cycle_interval_secs = self.cycle_interval_secs.clamp(2, 3600);
        self.marquee_speed_ms = self.marquee_speed_ms.clamp(30, 1000);
        if !matches!(self.rotation, 0 | 90 | 180 | 270) {
            self.rotation = 0;
        }
        if self.marquee_text.chars().count() > 256 {
            self.marquee_text = self.marquee_text.chars().take(256).collect();
        }
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_file() && meta.len() <= MAX_CONFIG_BYTES {
                if let Ok(content) = fs::read_to_string(&path) {
                    if let Ok(mut cfg) = toml::from_str::<Self>(&content) {
                        cfg.sanitize();
                        return cfg;
                    }
                }
            }
        }
        Self::default()
    }

    /// Hardened atomic save: 0o700 dir, unique 0o600 temp file on Unix, sync_all, atomic rename.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                let mut builder = fs::DirBuilder::new();
                builder.recursive(true);
                #[cfg(unix)]
                builder.mode(0o700);
                builder.create(parent)?;
            }
        }
        let serialized = toml::to_string_pretty(self)?;
        let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!("config.toml.tmp.{}.{}", std::process::id(), seq);
        let tmp_path = path.with_file_name(tmp_name);

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let mut file = opts.open(&tmp_path)?;
        file.write_all(serialized.as_bytes())?;
        let _ = file.sync_all();
        drop(file);

        fs::rename(tmp_path, path)?;
        Ok(())
    }

    pub fn get_custom_matrix(&self) -> Matrix14 {
        strings_to_matrix(&self.custom_matrix)
    }

    pub fn set_custom_matrix(&mut self, matrix: &Matrix14) {
        self.custom_matrix = matrix_to_strings(matrix);
    }

    pub fn needs_audio_capture(&self) -> bool {
        matches!(self.active_scene, ActiveScene::Music)
            || (matches!(self.active_scene, ActiveScene::AutoCycle) && self.cycle_include_music)
    }
}

pub fn matrix_to_strings(matrix: &Matrix14) -> Vec<String> {
    matrix
        .iter()
        .map(|row| row.iter().map(|&b| if b { '#' } else { '.' }).collect())
        .collect()
}

pub fn strings_to_matrix(rows: &[String]) -> Matrix14 {
    let mut matrix = [[false; 14]; 14];
    for (r, line) in rows.iter().take(14).enumerate() {
        for (c, ch) in line.chars().take(14).enumerate() {
            matrix[r][c] = ch == '#' || ch == '1' || ch == 'X';
        }
    }
    matrix
}
