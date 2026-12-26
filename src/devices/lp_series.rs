//! DeepCool LP-Series (LP240 / LP360) 14x14 Dot-Matrix Protocol & Graphics Engine.
//! HID packet format adapted from Nortank12/deepcool-digital-linux (GPL-3.0).

use crate::config::{
    ActiveScene, AnimationKind, AppConfig, Matrix14, MusicDisplayStyle, TelemetryMetric,
};
use crate::monitor::{MediaState, SystemSnapshot};
use chrono::Local;
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, DynamicImage, GenericImageView};
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

/// Rotates a 14x14 matrix clockwise by 90, 180, or 270 degrees.
pub fn rotate_matrix(matrix: &Matrix14, degrees: u16) -> Matrix14 {
    let mut rotated = [[false; 14]; 14];
    match degrees {
        90 => {
            for i in 0..14 {
                for j in 0..14 {
                    rotated[j][13 - i] = matrix[i][j];
                }
            }
            rotated
        }
        180 => {
            for i in 0..14 {
                for j in 0..14 {
                    rotated[13 - i][13 - j] = matrix[i][j];
                }
            }
            rotated
        }
        270 => {
            for i in 0..14 {
                for j in 0..14 {
                    rotated[13 - j][i] = matrix[i][j];
                }
            }
            rotated
        }
        _ => *matrix,
    }
}

/// Converts a 14x14 boolean pixel matrix into the 28-byte payload expected by LP-Series firmware.
pub fn matrix_to_bytes(matrix: &Matrix14) -> [u8; 28] {
    let mut bytes = [0u8; 28];
    const ROW_VALUES: [u8; 7] = [16, 32, 64, 128, 1, 2, 4];

    for col in 0..14 {
        let mut byte = 0u8;
        for row_id in 0..7 {
            if matrix[row_id * 2][col] {
                byte += ROW_VALUES[row_id];
            }
        }
        bytes[col] = byte;
    }

    for col in 0..14 {
        let mut byte = 0u8;
        for row_id in 0..7 {
            if matrix[row_id * 2 + 1][col] {
                byte += ROW_VALUES[row_id];
            }
        }
        bytes[27 - col] = byte;
    }

    bytes
}

/// Builds the complete 64-byte USB HID output report for DeepCool LP-Series (VID 0x3633, PID 0x000C).
pub fn build_hid_packet(matrix: &Matrix14, rotation: u16) -> [u8; 64] {
    let final_matrix = if rotation > 0 {
        rotate_matrix(matrix, rotation)
    } else {
        *matrix
    };

    let mut data = [0u8; 64];
    data[0] = 16;
    data[1] = 104;
    data[2] = 1;
    data[3] = 5;
    data[4] = 29;
    data[5] = 1;
    data[6..=33].copy_from_slice(&matrix_to_bytes(&final_matrix));

    let checksum: u16 = data[1..=33].iter().map(|&x| x as u16).sum();
    data[34] = (checksum % 256) as u8;
    data[35] = 22;
    data
}

pub enum UnitGlyph {
    Percent,
    Celsius,
    Fahrenheit,
    Watt,
    Empty,
}

impl UnitGlyph {
    pub const fn pattern(self) -> [[bool; 5]; 5] {
        match self {
            Self::Percent => [
                [true, true, false, false, true],
                [true, true, false, true, false],
                [false, false, true, false, false],
                [false, true, false, true, true],
                [true, false, false, true, true],
            ],
            Self::Celsius => [
                [true, false, false, false, false],
                [false, false, true, true, false],
                [false, true, false, false, false],
                [false, true, false, false, false],
                [false, false, true, true, false],
            ],
            Self::Fahrenheit => [
                [true, false, true, true, false],
                [false, false, true, false, false],
                [false, false, true, true, false],
                [false, false, true, false, false],
                [false, false, true, false, false],
            ],
            Self::Watt => [
                [false, false, false, false, false],
                [true, false, true, false, true],
                [true, false, true, false, true],
                [true, false, true, false, true],
                [false, true, false, true, false],
            ],
            Self::Empty => [[false; 5]; 5],
        }
    }
}

/// 3x5 pixel bitmap font for digits, uppercase ASCII letters, and symbols.
pub fn glyph_3x5(ch: char) -> [[bool; 3]; 5] {
    let folded = match ch {
        'á' | 'à' | 'ã' | 'â' | 'ä' | 'Á' | 'À' | 'Ã' | 'Â' | 'Ä' => 'A',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
        'ó' | 'ò' | 'õ' | 'ô' | 'ö' | 'Ó' | 'Ò' | 'Õ' | 'Ô' | 'Ö' => 'O',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'ç' | 'Ç' => 'C',
        'ñ' | 'Ñ' => 'N',
        other => other.to_ascii_uppercase(),
    };

    let rows: [&str; 5] = match folded {
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", ".#.", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", ".#.", ".#.", ".#."],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => [".##", "#..", "#..", "#..", ".##"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => [".##", "#..", "#.#", "#.#", ".##"],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        'J' => ["..#", "..#", "..#", "#.#", ".#."],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#.#", "###", "###", "#.#", "#.#"],
        'N' => ["###", "#.#", "#.#", "#.#", "#.#"],
        'O' => [".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => ["##.", "#.#", "##.", "#..", "#.."],
        'Q' => [".#.", "#.#", "#.#", ".##", "..#"],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => [".##", "#..", ".#.", "..#", "##."],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#.#", "#.#", "###", "###", "#.#"],
        'X' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        ':' => ["...", ".#.", "...", ".#.", "..."],
        '-' => ["...", "...", "###", "...", "..."],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        '.' => ["...", "...", "...", "...", ".#."],
        '!' => [".#.", ".#.", ".#.", "...", ".#."],
        '?' => ["##.", "..#", ".#.", "...", ".#."],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        '%' => ["#.#", "..#", ".#.", "#..", "#.#"],
        '°' => [".#.", "#.#", ".#.", "...", "..."],
        '♪' => ["..#", "..#", ".##", "###", ".#."],
        _ => ["...", "...", "...", "...", "..."],
    };

    let mut out = [[false; 3]; 5];
    for (r, line) in rows.iter().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            out[r][c] = ch == '#';
        }
    }
    out
}

pub fn insert_pattern<const W: usize, const H: usize>(
    matrix: &mut Matrix14,
    pattern: [[bool; W]; H],
    row_pos: usize,
    col_pos: usize,
) {
    let max_rows = (14usize.saturating_sub(row_pos)).min(H);
    let max_cols = (14usize.saturating_sub(col_pos)).min(W);
    for i in 0..max_rows {
        for j in 0..max_cols {
            matrix[row_pos + i][col_pos + j] = pattern[i][j];
        }
    }
}

fn render_metric_row(matrix: &mut Matrix14, row_id: usize, value: u16, unit: UnitGlyph) {
    if value < 100 {
        let tens = (value / 10) as u8;
        let ones = (value % 10) as u8;
        insert_pattern(matrix, glyph_3x5((b'0' + tens) as char), row_id, 1);
        insert_pattern(matrix, glyph_3x5((b'0' + ones) as char), row_id, 5);
        insert_pattern(matrix, unit.pattern(), row_id, 9);
    } else {
        let clamped = value.min(999);
        let hundreds = (clamped / 100) as u8;
        let tens = ((clamped % 100) / 10) as u8;
        let ones = (clamped % 10) as u8;
        insert_pattern(matrix, glyph_3x5((b'0' + hundreds) as char), row_id, 1);
        insert_pattern(matrix, glyph_3x5((b'0' + tens) as char), row_id, 5);
        insert_pattern(matrix, glyph_3x5((b'0' + ones) as char), row_id, 9);
    }
}

fn metric_value_and_unit(
    metric: TelemetryMetric,
    snapshot: &SystemSnapshot,
    fahrenheit: bool,
) -> (u16, UnitGlyph) {
    let to_unit_temp = |c: f32| -> (u16, UnitGlyph) {
        if fahrenheit {
            (((c * 9.0 / 5.0) + 32.0).round().max(0.0) as u16, UnitGlyph::Fahrenheit)
        } else {
            (c.round().max(0.0) as u16, UnitGlyph::Celsius)
        }
    };

    match metric {
        TelemetryMetric::CpuTemp => to_unit_temp(snapshot.cpu_temp_c),
        TelemetryMetric::CpuUsage => (snapshot.cpu_usage_pct.round() as u16, UnitGlyph::Percent),
        TelemetryMetric::CpuPower => (snapshot.cpu_power_w.round() as u16, UnitGlyph::Watt),
        TelemetryMetric::GpuTemp => to_unit_temp(snapshot.gpu_temp_c),
        TelemetryMetric::GpuUsage => (snapshot.gpu_usage_pct.round() as u16, UnitGlyph::Percent),
        TelemetryMetric::GpuPower => (snapshot.gpu_power_w.round() as u16, UnitGlyph::Watt),
        TelemetryMetric::Clock => (0, UnitGlyph::Empty),
    }
}

pub fn render_clock(tick: u64) -> Matrix14 {
    let mut matrix = [[false; 14]; 14];
    let now = Local::now();
    let hour = now.format("%H").to_string();
    let min = now.format("%M").to_string();
    let h_chars: Vec<char> = hour.chars().collect();
    let m_chars: Vec<char> = min.chars().collect();

    if h_chars.len() == 2 && m_chars.len() == 2 {
        insert_pattern(&mut matrix, glyph_3x5(h_chars[0]), 1, 2);
        insert_pattern(&mut matrix, glyph_3x5(h_chars[1]), 1, 6);
        insert_pattern(&mut matrix, glyph_3x5(m_chars[0]), 8, 2);
        insert_pattern(&mut matrix, glyph_3x5(m_chars[1]), 8, 6);
        if (tick / 10) % 2 == 0 {
            matrix[3][11] = true;
            matrix[10][11] = true;
        }
    }
    matrix
}

pub fn render_telemetry(snapshot: &SystemSnapshot, config: &AppConfig, tick: u64) -> Matrix14 {
    // Fixed: selecting Clock as primary renders full HH:MM clock cleanly
    if config.primary_metric == TelemetryMetric::Clock {
        return render_clock(tick);
    }

    let mut matrix = [[false; 14]; 14];
    match config.secondary_metric {
        Some(sec) if sec != TelemetryMetric::Clock => {
            let (v1, u1) = metric_value_and_unit(config.primary_metric, snapshot, config.fahrenheit);
            let (v2, u2) = metric_value_and_unit(sec, snapshot, config.fahrenheit);
            render_metric_row(&mut matrix, 1, v1, u1);
            render_metric_row(&mut matrix, 8, v2, u2);
        }
        _ => {
            let (v1, u1) = metric_value_and_unit(config.primary_metric, snapshot, config.fahrenheit);
            render_metric_row(&mut matrix, 5, v1, u1);
        }
    }
    matrix
}

pub fn render_marquee(
    text: &str,
    scroll_px: usize,
    row_offset: usize,
    base: Option<&Matrix14>,
) -> Matrix14 {
    let mut matrix = base.copied().unwrap_or([[false; 14]; 14]);
    let clean = if text.trim().is_empty() {
        "OPENDEEPCOOL"
    } else {
        text.trim()
    };
    let glyphs: Vec<[[bool; 3]; 5]> = clean.chars().map(glyph_3x5).collect();
    let char_stride = 4usize;
    let total_width = glyphs.len() * char_stride + 14;
    if total_width == 0 {
        return matrix;
    }

    let offset = (scroll_px % total_width) as isize;
    for (idx, glyph) in glyphs.iter().enumerate() {
        let base_col = 14isize + (idx * char_stride) as isize - offset;
        for r in 0..5 {
            let mr = row_offset + r;
            if mr >= 14 {
                continue;
            }
            for c in 0..3 {
                let mc = base_col + c as isize;
                if (0..14).contains(&mc) && glyph[r][c] {
                    matrix[mr][mc as usize] = true;
                }
            }
        }
    }
    matrix
}

pub fn render_audio_spectrum(bands: &[f32; 14]) -> Matrix14 {
    let mut matrix = [[false; 14]; 14];
    for (col, &level) in bands.iter().enumerate() {
        let height = (level.clamp(0.0, 1.0) * 14.0).round() as usize;
        for h in 0..height {
            let row = 13 - h;
            matrix[row][col] = true;
        }
    }
    matrix
}

/// Split-Screen Combo: Temperature on top (rows 0..5) + 14-band Music Equalizer on bottom (rows 7..13).
pub fn render_temp_top_eq_bottom(
    snapshot: &SystemSnapshot,
    bands: &[f32; 14],
    config: &AppConfig,
) -> Matrix14 {
    let mut matrix = [[false; 14]; 14];
    let top_metric = match config.primary_metric {
        TelemetryMetric::Clock => TelemetryMetric::CpuTemp,
        other => other,
    };
    let (v1, u1) = metric_value_and_unit(top_metric, snapshot, config.fahrenheit);
    render_metric_row(&mut matrix, 0, v1, u1);

    // Bottom 7 rows (rows 7..=13) dedicated to 14-band live audio equalizer
    for (col, &level) in bands.iter().enumerate() {
        let height = (level.clamp(0.0, 1.0) * 7.0).round() as usize;
        for h in 0..height {
            let row = 13 - h;
            matrix[row][col] = true;
        }
    }
    matrix
}

/// Split-Screen Combo: Temperature on top (rows 0..5) + Scrolling MPRIS Song Title on bottom (rows 8..12).
pub fn render_temp_top_title_bottom(
    snapshot: &SystemSnapshot,
    media: &MediaState,
    config: &AppConfig,
    tick: u64,
) -> Matrix14 {
    let mut base = [[false; 14]; 14];
    let top_metric = match config.primary_metric {
        TelemetryMetric::Clock => TelemetryMetric::CpuTemp,
        other => other,
    };
    let (v1, u1) = metric_value_and_unit(top_metric, snapshot, config.fahrenheit);
    render_metric_row(&mut base, 0, v1, u1);

    let title = media.display_marquee();
    render_marquee(&title, (tick / 2) as usize, 8, Some(&base))
}

pub fn render_music(
    media: &MediaState,
    bands: &[f32; 14],
    snapshot: &SystemSnapshot,
    config: &AppConfig,
    tick: u64,
) -> Matrix14 {
    let is_playing = media.is_playing || bands.iter().any(|&b| b > 0.08);
    if !is_playing && config.music_fallback_telemetry {
        return render_telemetry(snapshot, config, tick);
    }

    let style = match config.music_style {
        MusicDisplayStyle::AutoSwitch => {
            if (tick / 120) % 2 == 0 {
                MusicDisplayStyle::AudioSpectrum
            } else {
                MusicDisplayStyle::ScrollingTitle
            }
        }
        other => other,
    };

    match style {
        MusicDisplayStyle::TempTopEqBottom => render_temp_top_eq_bottom(snapshot, bands, config),
        MusicDisplayStyle::TempTopTitleBottom => {
            render_temp_top_title_bottom(snapshot, media, config, tick)
        }
        MusicDisplayStyle::AudioSpectrum => render_audio_spectrum(bands),
        MusicDisplayStyle::ScrollingTitle | MusicDisplayStyle::AutoSwitch => {
            let mut header = [[false; 14]; 14];
            for col in 0..14 {
                let h = ((bands[col] * 4.0).round() as usize).min(4);
                for y in 0..h {
                    header[4 - y][col] = true;
                }
            }
            let title = media.display_marquee();
            render_marquee(&title, (tick / 2) as usize, 7, Some(&header))
        }
    }
}

struct CachedLumaFrame {
    pixels: [(u8, u8); 196], // (luma, alpha)
}

pub struct AnimationEngine {
    pub tick: u64,
    anim_accum: f64,
    anim_step: u64,
    rain_cols: [i32; 14],
    ball_x: f32,
    ball_y: f32,
    ball_vx: f32,
    ball_vy: f32,
    // Pong state
    pong_x: f32,
    pong_y: f32,
    pong_vx: f32,
    pong_vy: f32,
    // Snake state
    snake: VecDeque<(i32, i32)>,
    snake_dir: (i32, i32),
    snake_food: (i32, i32),
    // Space Invader laser
    invader_laser_y: i32,
    invader_laser_x: i32,
    // Game of Life
    life: Matrix14,
    // Async GIF/Image luma loader so GTK main thread never blocks
    gif_luma_cache: Vec<CachedLumaFrame>,
    gif_rx: Option<Receiver<Result<Vec<CachedLumaFrame>, String>>>,
    pub last_gif_error: Option<String>,
    pub gif_frames: Vec<Matrix14>,
    pub loaded_gif_path: Option<String>,
    pub loaded_gif_threshold: u8,
    pub loaded_gif_invert: bool,
}

impl AnimationEngine {
    pub fn new() -> Self {
        let mut life = [[false; 14]; 14];
        let coords = [
            (2, 3), (3, 4), (4, 2), (4, 3), (4, 4),
            (8, 8), (8, 9), (8, 10), (9, 7), (9, 8), (9, 9),
        ];
        for (r, c) in coords {
            life[r][c] = true;
        }

        let mut snake = VecDeque::new();
        snake.push_back((7, 4));
        snake.push_back((7, 5));
        snake.push_back((7, 6));
        snake.push_back((7, 7));

        Self {
            tick: 0,
            anim_accum: 0.0,
            anim_step: 0,
            rain_cols: [0, -5, -2, -9, -4, -12, -1, -7, -3, -11, -6, -8, -10, -2],
            ball_x: 3.0,
            ball_y: 5.0,
            ball_vx: 0.65,
            ball_vy: 0.45,
            pong_x: 6.0,
            pong_y: 7.0,
            pong_vx: 0.72,
            pong_vy: 0.48,
            snake,
            snake_dir: (0, 1),
            snake_food: (4, 10),
            invader_laser_y: -1,
            invader_laser_x: 6,
            life,
            gif_luma_cache: Vec::new(),
            gif_rx: None,
            last_gif_error: None,
            gif_frames: Vec::new(),
            loaded_gif_path: None,
            loaded_gif_threshold: 128,
            loaded_gif_invert: false,
        }
    }

    pub fn ensure_gif_loaded(&mut self, config: &AppConfig) {
        // Poll background decode completion
        if let Some(ref rx) = self.gif_rx {
            if let Ok(result) = rx.try_recv() {
                self.gif_rx = None;
                match result {
                    Ok(frames) => {
                        self.gif_luma_cache = frames;
                        self.last_gif_error = None;
                        self.gif_frames = self
                            .gif_luma_cache
                            .iter()
                            .map(|f| quantize_luma_frame(f, config.gif_threshold, config.gif_invert))
                            .collect();
                    }
                    Err(err) => {
                        self.gif_luma_cache.clear();
                        self.gif_frames.clear();
                        self.last_gif_error = Some(err);
                    }
                }
            }
        }

        let path_changed = config.gif_path != self.loaded_gif_path;
        let params_changed = config.gif_threshold != self.loaded_gif_threshold
            || config.gif_invert != self.loaded_gif_invert;

        if path_changed {
            self.loaded_gif_path = config.gif_path.clone();
            self.loaded_gif_threshold = config.gif_threshold;
            self.loaded_gif_invert = config.gif_invert;
            self.gif_luma_cache.clear();
            self.gif_frames.clear();
            self.last_gif_error = None;

            if let Some(ref path_str) = config.gif_path {
                let path_buf = PathBuf::from(path_str);
                let (tx, rx) = mpsc::channel();
                self.gif_rx = Some(rx);
                thread::spawn(move || {
                    let res = load_media_luma_frames(&path_buf).map_err(|e| e.to_string());
                    let _ = tx.send(res);
                });
            }
            return;
        }

        if params_changed {
            self.loaded_gif_threshold = config.gif_threshold;
            self.loaded_gif_invert = config.gif_invert;
            self.gif_frames = self
                .gif_luma_cache
                .iter()
                .map(|f| quantize_luma_frame(f, config.gif_threshold, config.gif_invert))
                .collect();
        }
    }

    pub fn next_frame(
        &mut self,
        config: &AppConfig,
        snapshot: &SystemSnapshot,
        media: &MediaState,
        audio_bands: &[f32; 14],
    ) -> Matrix14 {
        self.tick = self.tick.wrapping_add(1);
        let raw_speed = if config.animation_speed.is_finite() {
            config.animation_speed
        } else {
            0.70
        };
        let speed = raw_speed.clamp(0.20, 2.50) as f64;
        self.anim_accum += speed;
        let steps = if self.anim_accum >= 1.0 {
            let s = self.anim_accum.floor() as u64;
            self.anim_accum -= s as f64;
            s.min(4)
        } else {
            0
        };
        self.ensure_gif_loaded(config);

        let scene = match config.active_scene {
            ActiveScene::AutoCycle => self.pick_cycle_scene(config, media),
            other => CycleTarget::Scene(other),
        };

        match scene {
            CycleTarget::Scene(ActiveScene::Telemetry) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                render_telemetry(snapshot, config, self.tick)
            }
            CycleTarget::Clock => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                render_clock(self.tick)
            }
            CycleTarget::Scene(ActiveScene::PixelArt) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                config.get_custom_matrix()
            }
            CycleTarget::Scene(ActiveScene::MarqueeText) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                render_marquee(&config.marquee_text, (self.anim_step / 2) as usize, 4, None)
            }
            CycleTarget::Scene(ActiveScene::Animation) => {
                if steps == 0 {
                    self.render_procedural(config.animation_kind, false)
                } else {
                    let mut out = [[false; 14]; 14];
                    for _ in 0..steps {
                        self.anim_step = self.anim_step.wrapping_add(1);
                        out = self.render_procedural(config.animation_kind, true);
                    }
                    out
                }
            }
            CycleTarget::Scene(ActiveScene::Music) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                render_music(media, audio_bands, snapshot, config, self.anim_step)
            }
            CycleTarget::Scene(ActiveScene::Gif) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                if self.gif_frames.is_empty() {
                    let msg = if self.last_gif_error.is_some() {
                        "GIF ERRO"
                    } else if self.gif_rx.is_some() {
                        "LOADING..."
                    } else {
                        "IMPORT GIF"
                    };
                    render_marquee(msg, (self.anim_step / 2) as usize, 4, None)
                } else {
                    let idx = ((self.anim_step / 2) as usize) % self.gif_frames.len();
                    self.gif_frames[idx]
                }
            }
            CycleTarget::Scene(ActiveScene::AutoCycle) => {
                self.anim_step = self.anim_step.wrapping_add(steps);
                render_telemetry(snapshot, config, self.tick)
            }
        }
    }

    fn pick_cycle_scene(&self, config: &AppConfig, media: &MediaState) -> CycleTarget {
        let mut list = Vec::new();
        if config.cycle_include_telemetry {
            list.push(CycleTarget::Scene(ActiveScene::Telemetry));
        }
        if config.cycle_include_clock {
            list.push(CycleTarget::Clock);
        }
        if config.cycle_include_music && media.is_playing {
            list.push(CycleTarget::Scene(ActiveScene::Music));
        }
        if config.cycle_include_animation {
            list.push(CycleTarget::Scene(ActiveScene::Animation));
        }
        if config.cycle_include_pixel_art {
            list.push(CycleTarget::Scene(ActiveScene::PixelArt));
        }
        if list.is_empty() {
            return CycleTarget::Scene(ActiveScene::Telemetry);
        }
        let ticks_per_scene = config.cycle_interval_secs.clamp(2, 3600).saturating_mul(20);
        let idx = ((self.tick / ticks_per_scene) as usize) % list.len();
        list[idx]
    }

    fn render_procedural(&mut self, kind: AnimationKind, stepped: bool) -> Matrix14 {
        let mut m = [[false; 14]; 14];
        let step_t = self.anim_step;
        match kind {
            AnimationKind::SpaceInvader => {
                // Classic 11x8 Space Invader marching horizontally & flapping arms + shooting laser!
                let frame_b = (step_t / 6) % 2 == 1;
                let step = ((step_t / 8) % 6) as i32;
                let col_off = match step {
                    0 => 0,
                    1 => 1,
                    2 => 2,
                    3 => 3,
                    4 => 2,
                    _ => 1,
                };
                let row_off = if (step_t / 24) % 2 == 0 { 1 } else { 2 };

                let sprite: [&str; 8] = if !frame_b {
                    [
                        "..#.....#..",
                        "...#...#...",
                        "..#######..",
                        ".##.###.##.",
                        "###########",
                        "#.#######.#",
                        "#.#.....#.#",
                        "...##.##...",
                    ]
                } else {
                    [
                        "..#.....#..",
                        "#..#...#..#",
                        "#.#######.#",
                        "###.###.###",
                        "###########",
                        ".#########.",
                        "..#.....#..",
                        ".#.......#.",
                    ]
                };

                for (r, line) in sprite.iter().enumerate() {
                    for (c, ch) in line.chars().enumerate() {
                        if ch == '#' {
                            let mr = row_off + r as i32;
                            let mc = col_off + c as i32;
                            if (0..14).contains(&mr) && (0..14).contains(&mc) {
                                m[mr as usize][mc as usize] = true;
                            }
                        }
                    }
                }

                // Animated laser bolt
                if stepped && step_t % 2 == 0 {
                    if self.invader_laser_y < 0 {
                        if step_t % 16 == 0 {
                            self.invader_laser_y = row_off + 8;
                            self.invader_laser_x = col_off + 5;
                        }
                    } else {
                        self.invader_laser_y += 1;
                        if self.invader_laser_y >= 14 {
                            self.invader_laser_y = -1;
                        }
                    }
                }
                if (0..14).contains(&self.invader_laser_y)
                    && (0..14).contains(&self.invader_laser_x)
                {
                    m[self.invader_laser_y as usize][self.invader_laser_x as usize] = true;
                    if self.invader_laser_y > 0 {
                        m[(self.invader_laser_y - 1) as usize][self.invader_laser_x as usize] =
                            true;
                    }
                }
            }
            AnimationKind::Snake => {
                // Autonomous AI Snake slithering around the 14x14 grid eating food!
                if stepped && step_t % 3 == 0 {
                    let head = *self.snake.back().unwrap_or(&(7, 7));
                    let dirs = [(-1, 0), (1, 0), (0, -1), (0, 1)];
                    let mut best_dir = self.snake_dir;
                    let mut best_dist = i32::MAX;

                    for &(dr, dc) in &dirs {
                        if dr == -self.snake_dir.0 && dc == -self.snake_dir.1 {
                            continue;
                        }
                        let nr = (head.0 + dr).rem_euclid(14);
                        let nc = (head.1 + dc).rem_euclid(14);
                        if self.snake.iter().any(|&seg| seg == (nr, nc)) {
                            continue;
                        }
                        let dist = (nr - self.snake_food.0).abs() + (nc - self.snake_food.1).abs();
                        if dist < best_dist {
                            best_dist = dist;
                            best_dir = (dr, dc);
                        }
                    }

                    self.snake_dir = best_dir;
                    let next = (
                        (head.0 + best_dir.0).rem_euclid(14),
                        (head.1 + best_dir.1).rem_euclid(14),
                    );

                    if self.snake.iter().any(|&seg| seg == next) || self.snake.len() >= 26 {
                        self.snake.clear();
                        self.snake.push_back((7, 4));
                        self.snake.push_back((7, 5));
                        self.snake.push_back((7, 6));
                        self.snake_dir = (0, 1);
                    } else {
                        self.snake.push_back(next);
                        if next == self.snake_food {
                            let mut cand = (
                                ((step_t as i32 * 5 + 3) % 12) + 1,
                                ((step_t as i32 * 7 + 5) % 12) + 1,
                            );
                            for offset in 0..196 {
                                let r = (cand.0 + offset / 14) % 14;
                                let c = (cand.1 + offset % 14) % 14;
                                if !self.snake.iter().any(|&s| s == (r, c)) {
                                    cand = (r, c);
                                    break;
                                }
                            }
                            self.snake_food = cand;
                        } else {
                            self.snake.pop_front();
                        }
                    }
                }

                for &(r, c) in &self.snake {
                    m[r as usize][c as usize] = true;
                }
                if (step_t / 3) % 2 == 0 {
                    m[self.snake_food.0 as usize][self.snake_food.1 as usize] = true;
                }
            }
            AnimationKind::PacMan => {
                // Classic Pac-Man chomping pellets across the 14x14 display!
                let pos_x = ((step_t / 2) % 22) as i32 - 8;
                let mouth_open = (step_t / 3) % 2 == 0;

                for px in [2, 6, 10, 13] {
                    if px > pos_x + 4 {
                        m[6][px as usize] = true;
                        m[7][px as usize] = true;
                    }
                }

                let sprite: [&str; 9] = if mouth_open {
                    [
                        "..#####..",
                        ".#######.",
                        "########.",
                        "######...",
                        "####.....",
                        "######...",
                        "########.",
                        ".#######.",
                        "..#####..",
                    ]
                } else {
                    [
                        "..#####..",
                        ".#######.",
                        "#########",
                        "#########",
                        "#########",
                        "#########",
                        "#########",
                        ".#######.",
                        "..#####..",
                    ]
                };

                for (r, line) in sprite.iter().enumerate() {
                    for (c, ch) in line.chars().enumerate() {
                        if ch == '#' {
                            let mr = 2 + r;
                            let mc = pos_x + c as i32;
                            if mr < 14 && (0..14).contains(&mc) {
                                m[mr][mc as usize] = true;
                            }
                        }
                    }
                }
            }
            AnimationKind::Pong => {
                if stepped {
                    self.pong_x += self.pong_vx;
                    self.pong_y += self.pong_vy;
                    if self.pong_x <= 1.0 || self.pong_x >= 12.0 {
                        self.pong_vx = -self.pong_vx;
                        self.pong_x = self.pong_x.clamp(1.0, 12.0);
                    }
                    if self.pong_y <= 0.0 || self.pong_y >= 13.0 {
                        self.pong_vy = -self.pong_vy;
                        self.pong_y = self.pong_y.clamp(0.0, 13.0);
                    }
                }
                let left_y = (self.pong_y.round() as i32).clamp(1, 12);
                let right_y = (self.pong_y.round() as i32).clamp(1, 12);
                for dy in -1..=1 {
                    m[(left_y + dy) as usize][0] = true;
                    m[(right_y + dy) as usize][13] = true;
                }
                for r in (0..14).step_by(3) {
                    m[r][7] = true;
                }
                let bx = self.pong_x.round().clamp(1.0, 12.0) as usize;
                let by = self.pong_y.round().clamp(0.0, 13.0) as usize;
                m[by][bx] = true;
            }
            AnimationKind::MatrixRain => {
                if stepped && step_t % 2 == 0 {
                    for (i, head) in self.rain_cols.iter_mut().enumerate() {
                        *head += 1;
                        if *head > 18 + (i as i32 % 5) {
                            *head = -((i as i32 * 3 + step_t as i32) % 9);
                        }
                    }
                }
                for (col, &head) in self.rain_cols.iter().enumerate() {
                    for tail in 0..4 {
                        let r = head - tail;
                        if (0..14).contains(&r) {
                            m[r as usize][col] = true;
                        }
                    }
                }
            }
            AnimationKind::Wave => {
                let phase = step_t as f32 * 0.28;
                for col in 0..14 {
                    let y = (6.5 + (col as f32 * 0.55 + phase).sin() * 5.0).round() as isize;
                    for dy in -1..=1 {
                        let r = y + dy;
                        if (0..14).contains(&r) {
                            m[r as usize][col] = true;
                        }
                    }
                }
            }
            AnimationKind::Heartbeat => {
                let big = (step_t % 16) < 4 || ((step_t % 16) >= 6 && (step_t % 16) < 9);
                m = if big {
                    presets::heart()
                } else {
                    presets::heart_small()
                };
            }
            AnimationKind::Fire => {
                let t = step_t as usize;
                for col in 0..14 {
                    let h = 4 + ((t * 3 + col * 7 + (t / 2 + col) * 5) % 9);
                    for y in 0..h {
                        let row = 13 - y;
                        let flicker = (row + col + t) % 5 != 0 || y < 3;
                        m[row][col] = flicker;
                    }
                }
            }
            AnimationKind::BouncingBall => {
                if stepped {
                    self.ball_x += self.ball_vx;
                    self.ball_y += self.ball_vy;
                    if self.ball_x <= 0.0 || self.ball_x >= 12.0 {
                        self.ball_vx = -self.ball_vx;
                        self.ball_x = self.ball_x.clamp(0.0, 12.0);
                    }
                    if self.ball_y <= 0.0 || self.ball_y >= 12.0 {
                        self.ball_vy = -self.ball_vy;
                        self.ball_y = self.ball_y.clamp(0.0, 12.0);
                    }
                }
                let bx = self.ball_x.round() as usize;
                let by = self.ball_y.round() as usize;
                for r in by..=(by + 1).min(13) {
                    for c in bx..=(bx + 1).min(13) {
                        m[r][c] = true;
                    }
                }
                m[0][0] = true;
                m[0][13] = true;
                m[13][0] = true;
                m[13][13] = true;
            }
            AnimationKind::SpinningFan => {
                let angle = (step_t as f32) * 0.35;
                let cx = 6.5f32;
                let cy = 6.5f32;
                for blade in 0..3 {
                    let a = angle + blade as f32 * (std::f32::consts::TAU / 3.0);
                    for radius in 1..=6 {
                        let x = (cx + a.cos() * radius as f32).round() as isize;
                        let y = (cy + a.sin() * radius as f32).round() as isize;
                        if (0..14).contains(&x) && (0..14).contains(&y) {
                            m[y as usize][x as usize] = true;
                        }
                    }
                }
                m[6][6] = true;
                m[6][7] = true;
                m[7][6] = true;
                m[7][7] = true;
            }
            AnimationKind::Radar => {
                let angle = (step_t as f32) * 0.25;
                let cx = 6.5f32;
                let cy = 6.5f32;
                for step in 0..16 {
                    let a = step as f32 * (std::f32::consts::TAU / 16.0);
                    let x = (cx + a.cos() * 6.2).round() as isize;
                    let y = (cy + a.sin() * 6.2).round() as isize;
                    if (0..14).contains(&x) && (0..14).contains(&y) {
                        m[y as usize][x as usize] = true;
                    }
                }
                for r in 0..=6 {
                    let x = (cx + angle.cos() * r as f32).round() as isize;
                    let y = (cy + angle.sin() * r as f32).round() as isize;
                    if (0..14).contains(&x) && (0..14).contains(&y) {
                        m[y as usize][x as usize] = true;
                    }
                }
                if (step_t / 4) % 3 != 0 {
                    m[4][9] = true;
                    m[10][4] = true;
                }
            }
            AnimationKind::GameOfLife => {
                if stepped && step_t % 4 == 0 {
                    let mut next = [[false; 14]; 14];
                    let mut alive_count = 0usize;
                    for r in 0..14 {
                        for c in 0..14 {
                            let mut n = 0u8;
                            for dr in [-1isize, 0, 1] {
                                for dc in [-1isize, 0, 1] {
                                    if dr == 0 && dc == 0 {
                                        continue;
                                    }
                                    let nr = (r as isize + dr).rem_euclid(14) as usize;
                                    let nc = (c as isize + dc).rem_euclid(14) as usize;
                                    if self.life[nr][nc] {
                                        n += 1;
                                    }
                                }
                            }
                            let alive = match (self.life[r][c], n) {
                                (true, 2 | 3) => true,
                                (false, 3) => true,
                                _ => false,
                            };
                            next[r][c] = alive;
                            if alive {
                                alive_count += 1;
                            }
                        }
                    }
                    if alive_count < 4 || next == self.life {
                        for r in 0..14 {
                            for c in 0..14 {
                                next[r][c] = ((r * 7 + c * 13 + step_t as usize) % 5) == 0;
                            }
                        }
                    }
                    self.life = next;
                }
                m = self.life;
            }
        }
        m
    }
}

#[derive(Clone, Copy)]
enum CycleTarget {
    Scene(ActiveScene),
    Clock,
}

impl From<ActiveScene> for CycleTarget {
    fn from(s: ActiveScene) -> Self {
        Self::Scene(s)
    }
}

const MAX_MEDIA_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_GIF_FRAMES: usize = 300;

fn load_media_luma_frames(path: &Path) -> anyhow::Result<Vec<CachedLumaFrame>> {
    // Security: require regular file and enforce 16 MiB cap to prevent DoS/FIFO hangs
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_MEDIA_FILE_BYTES {
        anyhow::bail!("Arquivo de mídia inválido ou maior que 16 MiB");
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "gif" {
        // Stream frames lazily and downscale immediately to 14x14 so only 1 frame is in RAM
        let file = File::open(path)?;
        let decoder = GifDecoder::new(BufReader::new(file))?;
        let mut out = Vec::new();
        for frame_res in decoder.into_frames().take(MAX_GIF_FRAMES) {
            let frame = frame_res?;
            let dyn_img = DynamicImage::ImageRgba8(frame.into_buffer());
            out.push(image_to_luma(&dyn_img));
        }
        return Ok(out);
    }

    let mut reader = image::ImageReader::open(path)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode()?;
    Ok(vec![image_to_luma(&img)])
}

fn image_to_luma(img: &DynamicImage) -> CachedLumaFrame {
    let resized = img.resize_exact(14, 14, image::imageops::FilterType::Triangle);
    let mut pixels = [(0u8, 0u8); 196];
    for y in 0..14 {
        for x in 0..14 {
            let px = resized.get_pixel(x as u32, y as u32);
            let luma = ((px[0] as u16 * 30 + px[1] as u16 * 59 + px[2] as u16 * 11) / 100) as u8;
            pixels[y * 14 + x] = (luma, px[3]);
        }
    }
    CachedLumaFrame { pixels }
}

fn quantize_luma_frame(frame: &CachedLumaFrame, threshold: u8, invert: bool) -> Matrix14 {
    let mut matrix = [[false; 14]; 14];
    for y in 0..14 {
        for x in 0..14 {
            let (luma, alpha) = frame.pixels[y * 14 + x];
            matrix[y][x] = if alpha < 64 {
                false
            } else if invert {
                luma < threshold
            } else {
                luma >= threshold
            };
        }
    }
    matrix
}

pub mod presets {
    use crate::config::Matrix14;

    pub fn from_art(lines: [&str; 14]) -> Matrix14 {
        let mut m = [[false; 14]; 14];
        for (r, line) in lines.iter().enumerate() {
            for (c, ch) in line.chars().take(14).enumerate() {
                m[r][c] = ch == '#';
            }
        }
        m
    }

    pub fn deepcool_logo() -> Matrix14 {
        from_art([
            "..............",
            "..####..####..",
            "..####..####..",
            "..####..####..",
            "..####..####..",
            "..............",
            "..####..####..",
            "..####..####..",
            "..####..####..",
            "......##......",
            "....######....",
            "....######....",
            "..............",
            "..............",
        ])
    }

    pub fn heart() -> Matrix14 {
        from_art([
            "..............",
            "..###....###..",
            ".#####..#####.",
            "##############",
            "##############",
            "##############",
            ".############.",
            "..##########..",
            "...########...",
            "....######....",
            ".....####.....",
            "......##......",
            "..............",
            "..............",
        ])
    }

    pub fn heart_small() -> Matrix14 {
        from_art([
            "..............",
            "..............",
            "...##....##...",
            "..####..####..",
            "..##########..",
            "..##########..",
            "...########...",
            "....######....",
            ".....####.....",
            "......##......",
            "..............",
            "..............",
            "..............",
            "..............",
        ])
    }

    pub fn space_invader() -> Matrix14 {
        from_art([
            "..............",
            "...#......#...",
            "....#....#....",
            "...########...",
            "..##.####.##..",
            ".############.",
            ".#.########.#.",
            ".#.#......#.#.",
            "....##..##....",
            "..............",
            "..#........#..",
            "...#......#...",
            "..............",
            "..............",
        ])
    }

    pub fn skull() -> Matrix14 {
        from_art([
            "..............",
            "....######....",
            "..##########..",
            ".############.",
            ".##...##...##.",
            ".##...##...##.",
            ".############.",
            "..####..####..",
            "...########...",
            "...#.#..#.#...",
            "...#.#..#.#...",
            "..............",
            "..............",
            "..............",
        ])
    }

    pub fn pacman() -> Matrix14 {
        from_art([
            "..............",
            "....######....",
            "..##########..",
            ".###########..",
            ".#########....",
            ".#######......",
            ".#####....##..",
            ".#######......",
            ".#########....",
            ".###########..",
            "..##########..",
            "....######....",
            "..............",
            "..............",
        ])
    }

    pub fn music_note() -> Matrix14 {
        from_art([
            "..............",
            "......######..",
            "......######..",
            "......#....#..",
            "......#....#..",
            "......#....#..",
            "......#....#..",
            "....###..###..",
            "...####.####..",
            "...####.####..",
            "....##...##...",
            "..............",
            "..............",
            "..............",
        ])
    }

    pub fn bolt() -> Matrix14 {
        from_art([
            "..............",
            ".......###....",
            "......###.....",
            ".....###......",
            "....###.......",
            "...########...",
            "...########...",
            ".......###....",
            "......###.....",
            ".....###......",
            "....###.......",
            "...###........",
            "..............",
            "..............",
        ])
    }

    pub fn all_presets() -> Vec<(&'static str, Matrix14)> {
        vec![
            ("DeepCool", deepcool_logo()),
            ("Coração", heart()),
            ("Invader", space_invader()),
            ("Caveira", skull()),
            ("Pac-Man", pacman()),
            ("Música", music_note()),
            ("Raio", bolt()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lp_packet_checksum_and_header_valid() {
        let m = presets::deepcool_logo();
        let pkt = build_hid_packet(&m, 0);
        assert_eq!(&pkt[0..6], &[16, 104, 1, 5, 29, 1]);
        assert_eq!(pkt[35], 22);
        let sum: u16 = pkt[1..=33].iter().map(|&x| x as u16).sum();
        assert_eq!(pkt[34], (sum % 256) as u8);
    }

    #[test]
    fn rotation_360_identity() {
        let orig = presets::pacman();
        let r90 = rotate_matrix(&orig, 90);
        let r180 = rotate_matrix(&r90, 90);
        let r270 = rotate_matrix(&r180, 90);
        let r360 = rotate_matrix(&r270, 90);
        assert_eq!(orig, r360);
    }

    #[test]
    fn new_animations_and_split_screen_render() {
        let mut engine = AnimationEngine::new();
        let mut cfg = AppConfig::default();
        let snap = SystemSnapshot::default();
        let media = MediaState {
            player: "spotify".into(),
            title: "Test Song".into(),
            artist: "Artist".into(),
            is_playing: true,
        };
        let bands = [0.5f32; 14];

        for kind in [
            AnimationKind::SpaceInvader,
            AnimationKind::Snake,
            AnimationKind::PacMan,
            AnimationKind::Pong,
            AnimationKind::Radar,
        ] {
            cfg.active_scene = ActiveScene::Animation;
            cfg.animation_kind = kind;
            let f = engine.next_frame(&cfg, &snap, &media, &bands);
            assert!(f.iter().flatten().any(|&b| b), "{kind:?} should draw pixels");
        }

        cfg.active_scene = ActiveScene::Music;
        cfg.music_style = MusicDisplayStyle::TempTopEqBottom;
        let combo = engine.next_frame(&cfg, &snap, &media, &bands);
        assert!(combo[0..5].iter().flatten().any(|&b| b));
        assert!(combo[7..14].iter().flatten().any(|&b| b));
    }
}
