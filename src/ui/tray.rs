//! Cross-platform System Tray with live i18n support:
//! - Linux: StatusNotifierItem via `ksni`
//! - Windows: Native Win32 notification icon via `tray-icon`

use crate::config::{ActiveScene, AnimationKind, Language};
use crate::i18n::{self, Key};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone)]
pub enum TrayCommand {
    ToggleWindow,
    SetScene(ActiveScene),
    SetTempPlusMusic,
    SetAnimation(AnimationKind),
    ToggleUsbOutput,
    Quit,
}

const ICON_SIZE: usize = 64;

/// Generates a crisp 64x64 anti-aliased RGBA8 tray icon matching the 4x4 brand logo.
fn build_tray_icon_rgba() -> Vec<u8> {
    let mut data = vec![0u8; ICON_SIZE * ICON_SIZE * 4];

    let pattern = [
        [1, 1, 0, 1],
        [1, 0, 0, 1],
        [1, 0, 1, 1],
        [0, 1, 1, 0],
    ];

    let half = (ICON_SIZE as f32 - 1.0) * 0.5;
    let outer_r = half - 2.0;
    let corner = 11.0f32;

    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let idx = (y * ICON_SIZE + x) * 4;
            let px = x as f32 - half;
            let py = y as f32 - half;

            let qx = px.abs() - (outer_r - corner);
            let qy = py.abs() - (outer_r - corner);
            let sd = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;

            if sd > 0.8 {
                continue;
            }
            let bg_alpha = (0.8 - sd).clamp(0.0, 1.0);

            let mut r = 11.0f32;
            let mut g = 16.0f32;
            let mut b = 24.0f32;

            if sd > -2.2 {
                r = 28.0;
                g = 110.0;
                b = 88.0;
            }

            let grid_origin = 14.0f32;
            let grid_step = 12.0f32;
            for (row, cols) in pattern.iter().enumerate() {
                for (col, &on) in cols.iter().enumerate() {
                    let cx = grid_origin + col as f32 * grid_step;
                    let cy = grid_origin + row as f32 * grid_step;
                    let d = (x as f32 - cx).hypot(y as f32 - cy);

                    if on == 1 {
                        if d < 6.4 {
                            let halo = ((6.4 - d) / 6.4) * 0.45;
                            r = r * (1.0 - halo) + 16.0 * halo;
                            g = g * (1.0 - halo) + 185.0 * halo;
                            b = b * (1.0 - halo) + 129.0 * halo;
                        }
                        if d < 3.9 {
                            let k = (3.9 - d).clamp(0.0, 1.0);
                            r = r * (1.0 - k) + 34.0 * k;
                            g = g * (1.0 - k) + 211.0 * k;
                            b = b * (1.0 - k) + 153.0 * k;
                        }
                        if d < 1.7 {
                            r = 215.0;
                            g = 252.0;
                            b = 238.0;
                        }
                    } else if d < 3.1 {
                        let k = (3.1 - d).clamp(0.0, 1.0);
                        r = r * (1.0 - k) + 27.0 * k;
                        g = g * (1.0 - k) + 37.0 * k;
                        b = b * (1.0 - k) + 54.0 * k;
                    }
                }
            }

            data[idx] = r.clamp(0.0, 255.0) as u8;
            data[idx + 1] = g.clamp(0.0, 255.0) as u8;
            data[idx + 2] = b.clamp(0.0, 255.0) as u8;
            data[idx + 3] = (bg_alpha * 255.0).round() as u8;
        }
    }

    data
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::menu::{MenuItem, StandardItem};
    use ksni::{Handle, Icon, Tray, TrayService};

    pub struct OpenDeepCoolTray {
        tx: Sender<TrayCommand>,
        icon_pixmap: Vec<Icon>,
        pub lang: Language,
    }

    impl Tray for OpenDeepCoolTray {
        fn id(&self) -> String {
            "opendeepcool".to_string()
        }

        fn title(&self) -> String {
            "OpenDeepCool".to_string()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            self.icon_pixmap.clone()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayCommand::ToggleWindow);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let lang = self.lang;
            vec![
                StandardItem {
                    label: i18n::t(lang, Key::TrayToggleWindow).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::ToggleWindow);
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: i18n::t(lang, Key::TrayTelemetry).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::SetScene(ActiveScene::Telemetry));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::t(lang, Key::TrayTempMusic).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::SetTempPlusMusic);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::fmt_tray_animation(lang, AnimationKind::SpaceInvader),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this
                            .tx
                            .send(TrayCommand::SetAnimation(AnimationKind::SpaceInvader));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::fmt_tray_animation(lang, AnimationKind::Snake),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::SetAnimation(AnimationKind::Snake));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::fmt_tray_animation(lang, AnimationKind::PacMan),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this
                            .tx
                            .send(TrayCommand::SetAnimation(AnimationKind::PacMan));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::t(lang, Key::TrayAutoCycle).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::SetScene(ActiveScene::AutoCycle));
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: i18n::t(lang, Key::TrayToggleUsb).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::ToggleUsbOutput);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: i18n::t(lang, Key::TrayQuit).into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayCommand::Quit);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub struct TrayHandle {
        inner: Handle<OpenDeepCoolTray>,
    }

    impl TrayHandle {
        pub fn set_language(&self, lang: Language) {
            self.inner.update(|tray| {
                tray.lang = lang;
            });
        }
    }

    fn build_tray_icon_argb32() -> Icon {
        let rgba = build_tray_icon_rgba();
        let mut argb = vec![0u8; rgba.len()];
        for chunk in 0..(ICON_SIZE * ICON_SIZE) {
            let idx = chunk * 4;
            argb[idx] = rgba[idx + 3];
            argb[idx + 1] = rgba[idx];
            argb[idx + 2] = rgba[idx + 1];
            argb[idx + 3] = rgba[idx + 2];
        }
        Icon {
            width: ICON_SIZE as i32,
            height: ICON_SIZE as i32,
            data: argb,
        }
    }

    pub fn spawn_tray(tx: Sender<TrayCommand>, lang: Language) -> TrayHandle {
        let icon = build_tray_icon_argb32();
        let tray = OpenDeepCoolTray {
            tx,
            icon_pixmap: vec![icon],
            lang,
        };
        let service = TrayService::new(tray);
        let handle = service.handle();
        service.spawn();
        TrayHandle { inner: handle }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    const ID_TOGGLE: &str = "toggle";
    const ID_TELEMETRY: &str = "telemetry";
    const ID_TEMP_MUSIC: &str = "temp_music";
    const ID_ANIM_INVADER: &str = "anim_invader";
    const ID_ANIM_SNAKE: &str = "anim_snake";
    const ID_ANIM_PACMAN: &str = "anim_pacman";
    const ID_AUTOCYCLE: &str = "autocycle";
    const ID_TOGGLE_USB: &str = "toggle_usb";
    const ID_QUIT: &str = "quit";

    fn build_menu(lang: Language) -> Menu {
        let menu = Menu::new();
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_TOGGLE),
            i18n::t(lang, Key::TrayToggleWindow),
            true,
            None,
        ));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_TELEMETRY),
            i18n::t(lang, Key::TrayTelemetry),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_TEMP_MUSIC),
            i18n::t(lang, Key::TrayTempMusic),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_ANIM_INVADER),
            i18n::fmt_tray_animation(lang, AnimationKind::SpaceInvader),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_ANIM_SNAKE),
            i18n::fmt_tray_animation(lang, AnimationKind::Snake),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_ANIM_PACMAN),
            i18n::fmt_tray_animation(lang, AnimationKind::PacMan),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_AUTOCYCLE),
            i18n::t(lang, Key::TrayAutoCycle),
            true,
            None,
        ));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_TOGGLE_USB),
            i18n::t(lang, Key::TrayToggleUsb),
            true,
            None,
        ));
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_QUIT),
            i18n::t(lang, Key::TrayQuit),
            true,
            None,
        ));
        menu
    }

    pub struct TrayHandle {
        lang_tx: Sender<Language>,
    }

    impl TrayHandle {
        pub fn set_language(&self, lang: Language) {
            let _ = self.lang_tx.send(lang);
        }
    }

    pub fn spawn_tray(tx: Sender<TrayCommand>, initial_lang: Language) -> TrayHandle {
        let (lang_tx, lang_rx) = mpsc::channel::<Language>();

        thread::spawn(move || {
            let rgba = build_tray_icon_rgba();
            let Ok(icon) = Icon::from_rgba(rgba, ICON_SIZE as u32, ICON_SIZE as u32) else {
                log::warn!("Failed to build Windows tray icon");
                return;
            };
            let menu = build_menu(initial_lang);
            let Ok(tray) = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("OpenDeepCool")
                .with_icon(icon)
                .build()
            else {
                log::warn!("Failed to initialize Windows system tray");
                return;
            };

            let menu_rx = MenuEvent::receiver();
            let tray_rx = TrayIconEvent::receiver();

            loop {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                while let Ok(new_lang) = lang_rx.try_recv() {
                    tray.set_menu(Some(Box::new(build_menu(new_lang))));
                }

                while let Ok(ev) = tray_rx.try_recv() {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        let _ = tx.send(TrayCommand::ToggleWindow);
                    }
                }

                while let Ok(ev) = menu_rx.try_recv() {
                    let cmd = match ev.id().0.as_str() {
                        ID_TOGGLE => Some(TrayCommand::ToggleWindow),
                        ID_TELEMETRY => Some(TrayCommand::SetScene(ActiveScene::Telemetry)),
                        ID_TEMP_MUSIC => Some(TrayCommand::SetTempPlusMusic),
                        ID_ANIM_INVADER => {
                            Some(TrayCommand::SetAnimation(AnimationKind::SpaceInvader))
                        }
                        ID_ANIM_SNAKE => Some(TrayCommand::SetAnimation(AnimationKind::Snake)),
                        ID_ANIM_PACMAN => Some(TrayCommand::SetAnimation(AnimationKind::PacMan)),
                        ID_AUTOCYCLE => Some(TrayCommand::SetScene(ActiveScene::AutoCycle)),
                        ID_TOGGLE_USB => Some(TrayCommand::ToggleUsbOutput),
                        ID_QUIT => Some(TrayCommand::Quit),
                        _ => None,
                    };
                    if let Some(cmd) = cmd {
                        let is_quit = matches!(cmd, TrayCommand::Quit);
                        let _ = tx.send(cmd);
                        if is_quit {
                            return;
                        }
                    }
                }

                thread::sleep(Duration::from_millis(25));
            }
        });

        TrayHandle { lang_tx }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    use super::*;

    pub struct TrayHandle;

    impl TrayHandle {
        pub fn set_language(&self, _lang: Language) {}
    }

    pub fn spawn_tray(_tx: Sender<TrayCommand>, _lang: Language) -> TrayHandle {
        TrayHandle
    }
}

pub use imp::{spawn_tray, TrayHandle};
