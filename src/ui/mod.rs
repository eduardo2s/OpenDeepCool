pub mod matrix_widget;
pub mod tray;

use crate::config::{
    ActiveScene, AnimationKind, AppConfig, Language, Matrix14, MusicDisplayStyle, TelemetryMetric,
};
use crate::devices::lp_series::{presets, rotate_matrix, AnimationEngine};
use crate::devices::{DeviceSeries, HardwareController};
use crate::i18n::{self, Key};
use crate::monitor::{MediaState, MonitorHub, SystemSnapshot};
use crate::ui::matrix_widget::{rounded_rect, MatrixWidget};
use crate::ui::tray::{spawn_tray, TrayCommand, TrayHandle};
use gtk4::gdk::Display;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, CssProvider,
    DrawingArea, Entry, FileDialog, FileFilter, Label, Orientation, Scale, ScrolledWindow, Stack,
    StackTransitionType, Switch, Widget, STYLE_PROVIDER_PRIORITY_APPLICATION,
};
use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const APP_ID: &str = "io.github.opendeepcool.App";
const STYLE_CSS: &str = include_str!("style.css");

pub fn load_css() {
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
    let provider = CssProvider::new();
    provider.load_from_string(STYLE_CSS);
    if let Some(display) = Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub fn launch_gui(start_minimized: bool) {
    let app = Application::builder().application_id(APP_ID).build();
    let monitors_holder: Rc<RefCell<Option<Rc<RefCell<MonitorHub>>>>> =
        Rc::new(RefCell::new(None));

    {
        let mon_holder = Rc::clone(&monitors_holder);
        app.connect_activate(move |app| {
            // Single-instance guard: if window already exists (even hidden in tray), present it!
            if let Some(existing) = app.windows().first() {
                existing.set_visible(true);
                existing.present();
                return;
            }

            load_css();
            let config = Rc::new(RefCell::new(AppConfig::load()));
            let initial_lang = config.borrow().language;
            // HardwareController uses non-blocking exclusive file lock so GUI & daemon never contend
            let hw = Rc::new(RefCell::new(HardwareController::discover_and_connect()));
            let monitors = Rc::new(RefCell::new(MonitorHub::start()));
            monitors
                .borrow()
                .set_audio_needed(config.borrow().needs_audio_capture());
            *mon_holder.borrow_mut() = Some(Rc::clone(&monitors));

            let (tray_tx, tray_rx) = mpsc::channel::<TrayCommand>();
            let tray_handle = spawn_tray(tray_tx, initial_lang);
            let tray_rx_rc = Rc::new(RefCell::new(Some(tray_rx)));

            let ui = build_ui(
                app,
                config,
                hw,
                monitors,
                true,
                tray_rx_rc,
                Some(tray_handle),
            );
            if start_minimized {
                ui.window.set_visible(false);
            } else {
                ui.window.present();
            }
        });
    }

    {
        let mon_holder = Rc::clone(&monitors_holder);
        app.connect_shutdown(move |_| {
            if let Some(m) = mon_holder.borrow().as_ref() {
                m.borrow().stop();
            }
        });
    }

    app.run_with_args::<&str>(&[]);
}

pub struct AppUi {
    pub window: ApplicationWindow,
    pub stack: Stack,
    pub nav_buttons: Vec<(&'static str, Button)>,
}

struct SharedState {
    app: Application,
    window: ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    hw: Rc<RefCell<HardwareController>>,
    monitors: Rc<RefCell<MonitorHub>>,
    start_timers: bool,
    tray_rx: Rc<RefCell<Option<mpsc::Receiver<TrayCommand>>>>,
    tray_handle: Option<TrayHandle>,
    timer_id: Rc<RefCell<Option<glib::SourceId>>>,
}

pub fn build_ui(
    app: &Application,
    config: Rc<RefCell<AppConfig>>,
    hw: Rc<RefCell<HardwareController>>,
    monitors: Rc<RefCell<MonitorHub>>,
    start_timers: bool,
    tray_rx: Rc<RefCell<Option<mpsc::Receiver<TrayCommand>>>>,
    tray_handle: Option<TrayHandle>,
) -> AppUi {
    let lang = config.borrow().language;
    let window = ApplicationWindow::builder()
        .application(app)
        .title(i18n::t(lang, Key::WindowTitle))
        .icon_name("opendeepcool")
        .default_width(1140)
        .default_height(720)
        .build();
    window.set_size_request(980, 640);
    window.add_css_class("app-canvas");

    #[cfg(target_os = "windows")]
    window.connect_map(|_| {
        apply_windows_window_icon();
    });

    // Minimize to system tray instead of closing when user clicks X
    {
        let cfg_close = Rc::clone(&config);
        window.connect_close_request(move |win| {
            if cfg_close.borrow().minimize_to_tray {
                win.set_visible(false);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }

    let state = Rc::new(SharedState {
        app: app.clone(),
        window: window.clone(),
        config,
        hw,
        monitors,
        start_timers,
        tray_rx,
        tray_handle,
        timer_id: Rc::new(RefCell::new(None)),
    });

    let (stack, nav_buttons) = mount_ui_body(Rc::clone(&state), "telemetry");
    AppUi {
        window,
        stack,
        nav_buttons,
    }
}

fn mount_ui_body(state: Rc<SharedState>, initial_page: &str) -> (Stack, Vec<(&'static str, Button)>) {
    // Cancel any previous render loop before remounting (e.g., on instant language switch)
    if let Some(old_id) = state.timer_id.borrow_mut().take() {
        old_id.remove();
    }

    let lang = state.config.borrow().language;
    state.window.set_title(Some(i18n::t(lang, Key::WindowTitle)));

    let root = GtkBox::new(Orientation::Horizontal, 0);
    state.window.set_child(Some(&root));

    // =========================================================================
    // 1. LEFT SIDEBAR (232px)
    // =========================================================================
    let sidebar = GtkBox::new(Orientation::Vertical, 12);
    sidebar.set_width_request(232);
    sidebar.set_hexpand(false);
    sidebar.add_css_class("sidebar");

    let brand_row = GtkBox::new(Orientation::Horizontal, 10);
    brand_row.set_valign(Align::Center);
    let logo = build_brand_logo();
    let brand_text = GtkBox::new(Orientation::Vertical, 1);
    let brand_title = Label::new(Some("OpenDeepCool"));
    brand_title.set_halign(Align::Start);
    brand_title.add_css_class("brand-title");
    let brand_sub = Label::new(Some(concat!("v", env!("CARGO_PKG_VERSION"), " · Rust + GTK4")));
    brand_sub.set_halign(Align::Start);
    brand_sub.add_css_class("brand-subtitle");
    brand_text.append(&brand_title);
    brand_text.append(&brand_sub);
    brand_row.append(&logo);
    brand_row.append(&brand_text);
    sidebar.append(&brand_row);

    // Detected Device Card
    let dev_card = GtkBox::new(Orientation::Vertical, 4);
    dev_card.add_css_class("device-card");
    let dev_name_lbl = Label::new(None);
    dev_name_lbl.set_halign(Align::Start);
    dev_name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    dev_name_lbl.add_css_class("card-title");

    let dev_meta_lbl = Label::new(None);
    dev_meta_lbl.set_halign(Align::Start);
    dev_meta_lbl.add_css_class("metric-sub");

    let dev_status_chip = Label::new(None);
    dev_status_chip.set_halign(Align::Start);
    dev_status_chip.set_margin_top(4);

    update_device_card(
        &state.hw.borrow(),
        lang,
        &dev_name_lbl,
        &dev_meta_lbl,
        &dev_status_chip,
    );
    dev_card.append(&dev_name_lbl);
    dev_card.append(&dev_meta_lbl);
    dev_card.append(&dev_status_chip);
    sidebar.append(&dev_card);

    // Navigation Section
    let nav_label = Label::new(Some(i18n::t(lang, Key::NavSectionControl)));
    nav_label.set_halign(Align::Start);
    nav_label.set_margin_top(6);
    nav_label.add_css_class("section-label");
    sidebar.append(&nav_label);

    let nav_items: [(&'static str, Key); 5] = [
        ("telemetry", Key::NavTelemetry),
        ("pixel", Key::NavPixelStudio),
        ("animations", Key::NavAnimations),
        ("music", Key::NavMusic),
        ("system", Key::NavSystem),
    ];

    let nav_box = GtkBox::new(Orientation::Vertical, 4);
    let mut nav_buttons: Vec<(&'static str, Button)> = Vec::new();
    for (id, key) in nav_items {
        let btn = Button::with_label(i18n::t(lang, key));
        btn.set_halign(Align::Fill);
        if let Some(child) = btn.child().and_then(|w| w.downcast::<Label>().ok()) {
            child.set_halign(Align::Start);
        }
        btn.add_css_class("nav-btn");
        if id == initial_page {
            btn.add_css_class("active");
        }
        nav_box.append(&btn);
        nav_buttons.push((id, btn));
    }
    sidebar.append(&nav_box);

    let spacer = GtkBox::new(Orientation::Vertical, 0);
    spacer.set_vexpand(true);
    sidebar.append(&spacer);

    // Light Sidebar Footer
    let footer = GtkBox::new(Orientation::Vertical, 4);
    let reconnect_btn = Button::with_label(i18n::t(lang, Key::ReconnectUsb));
    reconnect_btn.set_halign(Align::Start);
    reconnect_btn.add_css_class("ghost-btn");
    reconnect_btn.set_tooltip_text(Some(i18n::t(lang, Key::ReconnectUsb)));
    {
        let hw_c = Rc::clone(&state.hw);
        let dn = dev_name_lbl.clone();
        let dm = dev_meta_lbl.clone();
        let dc = dev_status_chip.clone();
        reconnect_btn.connect_clicked(move |_| {
            *hw_c.borrow_mut() = HardwareController::discover_and_connect();
            update_device_card(&hw_c.borrow(), lang, &dn, &dm, &dc);
        });
    }
    let footer_hint = Label::new(Some("HID 0x3633 · LP / AK / LS / LD / LQ"));
    footer_hint.set_halign(Align::Start);
    footer_hint.add_css_class("metric-sub");
    footer.append(&reconnect_btn);
    footer.append(&footer_hint);
    sidebar.append(&footer);

    root.append(&sidebar);

    // =========================================================================
    // 2. CENTER WORKSPACE (Header + Stack)
    // =========================================================================
    let center = GtkBox::new(Orientation::Vertical, 0);
    center.set_hexpand(true);
    center.set_vexpand(true);

    let header = GtkBox::new(Orientation::Horizontal, 10);
    header.add_css_class("top-header");

    let header_titles = GtkBox::new(Orientation::Vertical, 2);
    header_titles.set_hexpand(true);
    let (init_t, init_s) = page_header_copy(lang, initial_page);
    let page_title = Label::new(Some(init_t));
    page_title.set_halign(Align::Start);
    page_title.add_css_class("page-title");
    let page_subtitle = Label::new(Some(init_s));
    page_subtitle.set_halign(Align::Start);
    page_subtitle.add_css_class("page-subtitle");
    header_titles.append(&page_title);
    header_titles.append(&page_subtitle);

    let autosave_chip = Label::new(Some(i18n::t(lang, Key::AutoSavedChip)));
    autosave_chip.add_css_class("status-chip-muted");
    autosave_chip.set_valign(Align::Center);

    let active_scene_chip = Label::new(Some(state.config.borrow().active_scene.label(lang)));
    active_scene_chip.add_css_class("status-chip");
    active_scene_chip.set_valign(Align::Center);

    header.append(&header_titles);
    header.append(&autosave_chip);
    header.append(&active_scene_chip);
    center.append(&header);

    // Main Stack
    let stack = Stack::new();
    stack.set_transition_type(StackTransitionType::Crossfade);
    stack.set_transition_duration(140);
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    // =========================================================================
    // 3. RIGHT PERSISTENT LIVE HARDWARE PREVIEW PANEL (272px)
    // =========================================================================
    let preview_panel = GtkBox::new(Orientation::Vertical, 14);
    preview_panel.set_width_request(272);
    preview_panel.set_hexpand(false);
    preview_panel.add_css_class("preview-panel");

    let preview_heading = Label::new(Some(i18n::t(lang, Key::LivePreviewHeading)));
    preview_heading.set_halign(Align::Start);
    preview_heading.add_css_class("section-label");
    preview_panel.append(&preview_heading);

    // Render 1 real initial frame from current config so there is zero logo flash on startup
    let initial_matrix = {
        let mut init_eng = AnimationEngine::new();
        let cfg = state.config.borrow().clone();
        let snap = state.monitors.borrow().snapshot();
        let media = state.monitors.borrow().media_state();
        let bands = state.monitors.borrow().bands();
        let f = init_eng.next_frame(&cfg, &snap, &media, &bands);
        if cfg.rotation > 0 {
            rotate_matrix(&f, cfg.rotation)
        } else {
            f
        }
    };
    let live_matrix = MatrixWidget::new_preview(224, initial_matrix);
    preview_panel.append(&live_matrix.area);

    let daemon_active = is_user_daemon_active();

    let out_card = GtkBox::new(Orientation::Vertical, 10);
    out_card.add_css_class("card");

    let out_row = GtkBox::new(Orientation::Horizontal, 8);
    let out_lbl = Label::new(Some(i18n::t(lang, Key::SendToUsbLabel)));
    out_lbl.set_hexpand(true);
    out_lbl.set_halign(Align::Start);
    out_lbl.add_css_class("card-title");
    let out_switch = Switch::new();
    out_switch.set_active(state.config.borrow().live_output_enabled);
    if daemon_active {
        out_switch.set_tooltip_text(Some(i18n::t(lang, Key::ManagedByDaemon)));
    }
    {
        let cfg = Rc::clone(&state.config);
        out_switch.connect_state_set(move |_, active| {
            cfg.borrow_mut().live_output_enabled = active;
            let _ = cfg.borrow().save();
            glib::Propagation::Proceed
        });
    }
    out_row.append(&out_lbl);
    out_row.append(&out_switch);
    out_card.append(&out_row);

    let init_scene_text = i18n::fmt_scene_rotation(
        lang,
        state.config.borrow().active_scene,
        state.config.borrow().rotation,
    );
    let preview_scene_lbl = Label::new(Some(&init_scene_text));
    preview_scene_lbl.set_halign(Align::Start);
    preview_scene_lbl.add_css_class("metric-sub");
    out_card.append(&preview_scene_lbl);

    let quick_cycle_btn = Button::with_label(i18n::t(lang, Key::ActivateAutoCycleBtn));
    quick_cycle_btn.add_css_class("seg-btn");
    out_card.append(&quick_cycle_btn);
    preview_panel.append(&out_card);

    // Quick Scene Switcher Card (with synced active highlight!)
    let quick_card = GtkBox::new(Orientation::Vertical, 7);
    quick_card.add_css_class("card");
    let quick_title = Label::new(Some(i18n::t(lang, Key::QuickShortcutsHeading)));
    quick_title.set_halign(Align::Start);
    quick_title.add_css_class("section-label");
    quick_card.append(&quick_title);

    let combo_btn = Button::with_label(i18n::t(lang, Key::ShortcutTempMusic));
    combo_btn.add_css_class("seg-btn");
    let tel_btn = Button::with_label(ActiveScene::Telemetry.label(lang));
    tel_btn.add_css_class("seg-btn");
    let anim_btn = Button::with_label(ActiveScene::Animation.label(lang));
    anim_btn.add_css_class("seg-btn");
    let pix_btn = Button::with_label(ActiveScene::PixelArt.label(lang));
    pix_btn.add_css_class("seg-btn");

    quick_card.append(&combo_btn);
    quick_card.append(&tel_btn);
    quick_card.append(&anim_btn);
    quick_card.append(&pix_btn);
    preview_panel.append(&quick_card);

    // Shared helper that keeps active_scene_chip + right-panel quick shortcuts in 100% sync
    let sync_scene_ui: Rc<dyn Fn(&AppConfig)> = {
        let chip = active_scene_chip.clone();
        let p_lbl = preview_scene_lbl.clone();
        let b_cyc = quick_cycle_btn.clone();
        let b_com = combo_btn.clone();
        let b_tel = tel_btn.clone();
        let b_ani = anim_btn.clone();
        let b_pix = pix_btn.clone();
        Rc::new(move |cfg: &AppConfig| {
            chip.set_text(cfg.active_scene.label(lang));
            p_lbl.set_text(&i18n::fmt_scene_rotation(lang, cfg.active_scene, cfg.rotation));

            let set_act = |b: &Button, on: bool| {
                if on {
                    b.add_css_class("active");
                } else {
                    b.remove_css_class("active");
                }
            };
            set_act(&b_cyc, cfg.active_scene == ActiveScene::AutoCycle);
            set_act(&b_com, cfg.active_scene == ActiveScene::Music);
            set_act(&b_tel, cfg.active_scene == ActiveScene::Telemetry);
            set_act(&b_ani, cfg.active_scene == ActiveScene::Animation);
            set_act(&b_pix, cfg.active_scene == ActiveScene::PixelArt);
        })
    };
    sync_scene_ui(&state.config.borrow());

    // Wire right-panel shortcuts
    {
        let cfg = Rc::clone(&state.config);
        let sync = Rc::clone(&sync_scene_ui);
        quick_cycle_btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.active_scene = ActiveScene::AutoCycle;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    {
        let cfg = Rc::clone(&state.config);
        let sync = Rc::clone(&sync_scene_ui);
        combo_btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.active_scene = ActiveScene::Music;
                c.music_style = MusicDisplayStyle::TempTopEqBottom;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    for (btn, scene) in [
        (&tel_btn, ActiveScene::Telemetry),
        (&anim_btn, ActiveScene::Animation),
        (&pix_btn, ActiveScene::PixelArt),
    ] {
        let cfg = Rc::clone(&state.config);
        let sync = Rc::clone(&sync_scene_ui);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.active_scene = scene;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }

    // Shared live labels updated by the 20 FPS UI timer
    let cpu_temp_lbl = Label::new(Some("42°C"));
    let cpu_usage_lbl = Label::new(Some("12%"));
    let cpu_power_lbl = Label::new(Some("35 W"));
    let cpu_name_lbl = Label::new(Some("CPU"));
    let gpu_temp_lbl = Label::new(Some("45°C"));
    let gpu_usage_lbl = Label::new(Some("8%"));
    let gpu_power_lbl = Label::new(Some("28 W"));
    let gpu_name_lbl = Label::new(Some("GPU"));
    let mpris_title_lbl = Label::new(Some(i18n::t(lang, Key::NoActiveMedia)));
    let mpris_artist_lbl = Label::new(Some(i18n::t(lang, Key::OpenPlayerHint)));
    let mpris_player_chip = Label::new(Some(i18n::t(lang, Key::WaitingMpris)));

    // --- Page 1: Telemetry & Display ---
    let telemetry_page = build_telemetry_page(
        lang,
        Rc::clone(&state.config),
        Rc::clone(&sync_scene_ui),
        &cpu_temp_lbl,
        &cpu_usage_lbl,
        &cpu_power_lbl,
        &cpu_name_lbl,
        &gpu_temp_lbl,
        &gpu_usage_lbl,
        &gpu_power_lbl,
        &gpu_name_lbl,
    );
    stack.add_named(&wrap_scroll(&telemetry_page), Some("telemetry"));

    // --- Page 2: Pixel Studio 14x14 ---
    let pixel_page =
        build_pixel_studio_page(lang, Rc::clone(&state.config), Rc::clone(&sync_scene_ui));
    stack.add_named(&wrap_scroll(&pixel_page), Some("pixel"));

    // --- Page 3: Animations & GIF ---
    let animations_page = build_animations_page(
        lang,
        &state.window,
        Rc::clone(&state.config),
        Rc::clone(&sync_scene_ui),
    );
    stack.add_named(&wrap_scroll(&animations_page), Some("animations"));

    // --- Page 4: Music & Audio ---
    let music_page = build_music_page(
        lang,
        Rc::clone(&state.config),
        Rc::clone(&sync_scene_ui),
        &mpris_title_lbl,
        &mpris_artist_lbl,
        &mpris_player_chip,
    );
    stack.add_named(&wrap_scroll(&music_page), Some("music"));

    // --- Page 5: System & Daemon (with instant Language switcher!) ---
    let state_for_lang = Rc::clone(&state);
    let system_page = build_system_page(
        lang,
        Rc::clone(&state.config),
        daemon_active,
        move |new_lang| {
            {
                let mut c = state_for_lang.config.borrow_mut();
                c.language = new_lang;
                let _ = c.save();
            }
            if let Some(ref handle) = state_for_lang.tray_handle {
                handle.set_language(new_lang);
            }
            let st = Rc::clone(&state_for_lang);
            glib::idle_add_local_once(move || {
                mount_ui_body(st, "system");
            });
        },
    );
    stack.add_named(&wrap_scroll(&system_page), Some("system"));
    stack.set_visible_child_name(initial_page);

    center.append(&stack);
    root.append(&center);
    root.append(&preview_panel);

    // Single source of truth for header title/subtitle & sidebar active state
    {
        let title_c = page_title.clone();
        let sub_c = page_subtitle.clone();
        let peers = nav_buttons.clone();
        stack.connect_visible_child_name_notify(move |st| {
            if let Some(name) = st.visible_child_name() {
                let id_str = name.as_str();
                let (t_txt, s_txt) = page_header_copy(lang, id_str);
                title_c.set_text(t_txt);
                sub_c.set_text(s_txt);
                for (pid, pbtn) in &peers {
                    if *pid == id_str {
                        pbtn.add_css_class("active");
                    } else {
                        pbtn.remove_css_class("active");
                    }
                }
            }
        });
    }

    for (id, btn) in &nav_buttons {
        let id_val = *id;
        let stack_c = stack.clone();
        btn.connect_clicked(move |_| {
            stack_c.set_visible_child_name(id_val);
        });
    }

    // =========================================================================
    // 4. 20 FPS RENDER + USB DISPATCH + TRAY COMMAND LOOP
    // =========================================================================
    if state.start_timers {
        let engine = Rc::new(RefCell::new(AnimationEngine::new()));
        let cfg_loop = Rc::clone(&state.config);
        let hw_loop = Rc::clone(&state.hw);
        let mon_loop = Rc::clone(&state.monitors);
        let tray_rx_loop = Rc::clone(&state.tray_rx);
        let live_area = live_matrix.area.clone();
        let live_buf = Rc::clone(&live_matrix.matrix);
        let win_loop = state.window.clone();
        let app_loop = state.app.clone();
        let out_sw_loop = out_switch.clone();
        let sync_loop = Rc::clone(&sync_scene_ui);
        let dn_loop = dev_name_lbl.clone();
        let dm_loop = dev_meta_lbl.clone();
        let dc_loop = dev_status_chip.clone();

        let ct_l = cpu_temp_lbl.clone();
        let cu_l = cpu_usage_lbl.clone();
        let cp_l = cpu_power_lbl.clone();
        let cn_l = cpu_name_lbl.clone();
        let gt_l = gpu_temp_lbl.clone();
        let gu_l = gpu_usage_lbl.clone();
        let gp_l = gpu_power_lbl.clone();
        let gn_l = gpu_name_lbl.clone();
        let mt_l = mpris_title_lbl.clone();
        let ma_l = mpris_artist_lbl.clone();
        let mp_l = mpris_player_chip.clone();

        let ui_tick = Rc::new(RefCell::new(0u64));
        let last_rendered = Rc::new(RefCell::new(Some(initial_matrix)));

        let sid = glib::timeout_add_local(Duration::from_millis(50), move || {
            let mut t = ui_tick.borrow_mut();
            *t = t.wrapping_add(1);

            // Drain System Tray commands
            if let Some(ref rx) = *tray_rx_loop.borrow() {
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        TrayCommand::ToggleWindow => {
                            if win_loop.is_visible() {
                                win_loop.set_visible(false);
                            } else {
                                win_loop.set_visible(true);
                                win_loop.present();
                            }
                        }
                        TrayCommand::SetScene(scene) => {
                            {
                                let mut c = cfg_loop.borrow_mut();
                                c.active_scene = scene;
                                let _ = c.save();
                            }
                            sync_loop(&cfg_loop.borrow());
                        }
                        TrayCommand::SetTempPlusMusic => {
                            {
                                let mut c = cfg_loop.borrow_mut();
                                c.active_scene = ActiveScene::Music;
                                c.music_style = MusicDisplayStyle::TempTopEqBottom;
                                let _ = c.save();
                            }
                            sync_loop(&cfg_loop.borrow());
                        }
                        TrayCommand::SetAnimation(kind) => {
                            {
                                let mut c = cfg_loop.borrow_mut();
                                c.active_scene = ActiveScene::Animation;
                                c.animation_kind = kind;
                                let _ = c.save();
                            }
                            sync_loop(&cfg_loop.borrow());
                        }
                        TrayCommand::ToggleUsbOutput => {
                            let next = {
                                let mut c = cfg_loop.borrow_mut();
                                c.live_output_enabled = !c.live_output_enabled;
                                let _ = c.save();
                                c.live_output_enabled
                            };
                            out_sw_loop.set_active(next);
                        }
                        TrayCommand::Quit => {
                            mon_loop.borrow().stop();
                            app_loop.quit();
                            return glib::ControlFlow::Break;
                        }
                    }
                }
            }

            let cfg = cfg_loop.borrow().clone();
            {
                let m = mon_loop.borrow();
                m.set_audio_needed(cfg.needs_audio_capture());
            }

            let (snap, media, bands) = {
                let m = mon_loop.borrow();
                (m.snapshot(), m.media_state(), m.bands())
            };

            let frame = engine.borrow_mut().next_frame(&cfg, &snap, &media, &bands);
            let rotated = if cfg.rotation > 0 {
                rotate_matrix(&frame, cfg.rotation)
            } else {
                frame
            };

            if last_rendered.borrow().as_ref() != Some(&rotated) {
                *last_rendered.borrow_mut() = Some(rotated);
                *live_buf.borrow_mut() = rotated;
                if win_loop.is_visible() {
                    live_area.queue_draw();
                }
            }

            if cfg.live_output_enabled && !daemon_active {
                let mut hw_mut = hw_loop.borrow_mut();
                if !hw_mut.is_connected() && *t % 60 == 0 {
                    *hw_mut = HardwareController::discover_and_connect();
                    update_device_card(&hw_mut, lang, &dn_loop, &dm_loop, &dc_loop);
                }
                if hw_mut.is_connected() {
                    let is_lp = hw_mut
                        .detected
                        .as_ref()
                        .map(|d| d.series == DeviceSeries::LpSeries)
                        .unwrap_or(false);
                    let ok = if is_lp {
                        hw_mut.send_lp_matrix_rotated(&rotated)
                    } else if *t % 18 == 0 {
                        hw_mut.send_segment_update(&snap, &cfg)
                    } else {
                        true
                    };
                    if !ok {
                        update_device_card(&hw_mut, lang, &dn_loop, &dm_loop, &dc_loop);
                    }
                }
            }

            if *t % 10 == 0 && win_loop.is_visible() {
                update_telemetry_labels(
                    &snap,
                    cfg.fahrenheit,
                    &ct_l,
                    &cu_l,
                    &cp_l,
                    &cn_l,
                    &gt_l,
                    &gu_l,
                    &gp_l,
                    &gn_l,
                );
                update_media_labels(lang, &media, &mt_l, &ma_l, &mp_l);
            }

            glib::ControlFlow::Continue
        });
        *state.timer_id.borrow_mut() = Some(sid);
    }

    (stack, nav_buttons)
}

fn page_header_copy(lang: Language, id: &str) -> (&'static str, &'static str) {
    match id {
        "telemetry" => (i18n::t(lang, Key::NavTelemetry), i18n::t(lang, Key::SubTelemetry)),
        "pixel" => (i18n::t(lang, Key::NavPixelStudio), i18n::t(lang, Key::SubPixelStudio)),
        "animations" => (i18n::t(lang, Key::NavAnimations), i18n::t(lang, Key::SubAnimations)),
        "music" => (i18n::t(lang, Key::NavMusic), i18n::t(lang, Key::SubMusic)),
        _ => (i18n::t(lang, Key::NavSystem), i18n::t(lang, Key::SubSystem)),
    }
}

#[cfg(target_os = "linux")]
fn is_user_daemon_active() -> bool {
    let bin = if std::path::Path::new("/usr/bin/systemctl").exists() {
        "/usr/bin/systemctl"
    } else {
        "systemctl"
    };
    Command::new(bin)
        .args(["--user", "is-active", "--quiet", "opendeepcool.service"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn is_user_daemon_active() -> bool {
    false
}

fn wrap_scroll(widget: &impl IsA<Widget>) -> ScrolledWindow {
    let sc = ScrolledWindow::new();
    sc.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    sc.set_child(Some(widget));
    sc.set_hexpand(true);
    sc.set_vexpand(true);
    sc
}

fn build_brand_logo() -> DrawingArea {
    let da = DrawingArea::new();
    da.set_content_width(32);
    da.set_content_height(32);
    da.set_draw_func(|_, cr, w, h| {
        let s = (w.min(h)) as f64;
        rounded_rect(cr, 0.5, 0.5, s - 1.0, s - 1.0, 7.0);
        cr.set_source_rgb(0.055, 0.075, 0.115);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(0.063, 0.725, 0.506, 0.35);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        let pattern = [
            [1, 1, 0, 1],
            [1, 0, 0, 1],
            [1, 0, 1, 1],
            [0, 1, 1, 0],
        ];
        let step = (s - 8.0) / 4.0;
        for (r, row) in pattern.iter().enumerate() {
            for (c, &on) in row.iter().enumerate() {
                let cx = 4.0 + (c as f64 + 0.5) * step;
                let cy = 4.0 + (r as f64 + 0.5) * step;
                if on == 1 {
                    cr.set_source_rgb(0.13, 0.83, 0.60);
                } else {
                    cr.set_source_rgb(0.14, 0.19, 0.27);
                }
                cr.arc(cx, cy, step * 0.34, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
        }
    });
    da
}

fn update_device_card(
    hw: &HardwareController,
    lang: Language,
    name_lbl: &Label,
    meta_lbl: &Label,
    chip_lbl: &Label,
) {
    chip_lbl.remove_css_class("status-chip");
    chip_lbl.remove_css_class("status-chip-warn");
    if let Some(ref det) = hw.detected {
        name_lbl.set_text(&det.product_name);
        meta_lbl.set_text(&i18n::fmt_usb_meta(
            lang,
            det.vendor_id,
            det.product_id,
            det.capabilities().has_dot_matrix,
        ));
        if hw.is_connected() {
            chip_lbl.set_text(i18n::t(lang, Key::DeviceConnected));
            chip_lbl.add_css_class("status-chip");
        } else {
            chip_lbl.set_text(i18n::t(lang, Key::DeviceDisconnected));
            chip_lbl.add_css_class("status-chip-warn");
        }
    } else {
        name_lbl.set_text("DeepCool LP-Series (Sim)");
        meta_lbl.set_text(i18n::t(lang, Key::DeviceNoUsb));
        chip_lbl.set_text(i18n::t(lang, Key::DeviceSimMode));
        chip_lbl.add_css_class("status-chip-warn");
    }
}

#[allow(clippy::too_many_arguments)]
fn update_telemetry_labels(
    snap: &SystemSnapshot,
    fahrenheit: bool,
    ct: &Label,
    cu: &Label,
    cp: &Label,
    cn: &Label,
    gt: &Label,
    gu: &Label,
    gp: &Label,
    gn: &Label,
) {
    let fmt_temp = |c: f32| {
        if fahrenheit {
            format!("{:.0}°F", c * 9.0 / 5.0 + 32.0)
        } else {
            format!("{:.0}°C", c)
        }
    };
    ct.set_text(&fmt_temp(snap.cpu_temp_c));
    cu.set_text(&format!("{:.0}%", snap.cpu_usage_pct));
    cp.set_text(&format!("{:.0} W", snap.cpu_power_w));
    cn.set_text(&snap.cpu_name);

    gt.set_text(&fmt_temp(snap.gpu_temp_c));
    gu.set_text(&format!("{:.0}%", snap.gpu_usage_pct));
    gp.set_text(&format!("{:.0} W", snap.gpu_power_w));
    gn.set_text(&snap.gpu_name);
}

fn update_media_labels(
    lang: Language,
    media: &MediaState,
    title: &Label,
    artist: &Label,
    chip: &Label,
) {
    chip.remove_css_class("status-chip");
    chip.remove_css_class("status-chip-warn");
    if media.is_playing {
        title.set_text(if media.title.is_empty() {
            i18n::t(lang, Key::PlayingMediaFallback)
        } else {
            &media.title
        });
        artist.set_text(if media.artist.is_empty() {
            &media.player
        } else {
            &media.artist
        });
        chip.set_text(&i18n::fmt_playing(lang, &media.player));
        chip.add_css_class("status-chip");
    } else if !media.title.is_empty() {
        title.set_text(&media.title);
        artist.set_text(&media.artist);
        chip.set_text(&i18n::fmt_paused(lang, &media.player));
        chip.add_css_class("status-chip-warn");
    } else {
        title.set_text(i18n::t(lang, Key::NoActiveMedia));
        artist.set_text(i18n::t(lang, Key::OpenPlayerHint));
        chip.set_text(i18n::t(lang, Key::WaitingMpris));
        chip.add_css_class("status-chip-warn");
    }
}

#[allow(clippy::too_many_arguments)]
fn build_telemetry_page(
    lang: Language,
    config: Rc<RefCell<AppConfig>>,
    sync_scene: Rc<dyn Fn(&AppConfig)>,
    cpu_temp_lbl: &Label,
    cpu_usage_lbl: &Label,
    cpu_power_lbl: &Label,
    cpu_name_lbl: &Label,
    gpu_temp_lbl: &Label,
    gpu_usage_lbl: &Label,
    gpu_power_lbl: &Label,
    gpu_name_lbl: &Label,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 16);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);

    let kpi_row = GtkBox::new(Orientation::Horizontal, 14);
    kpi_row.set_homogeneous(true);

    let cpu_card = build_sensor_card(
        lang,
        i18n::t(lang, Key::CpuHeading),
        cpu_name_lbl,
        cpu_temp_lbl,
        cpu_usage_lbl,
        cpu_power_lbl,
    );
    let gpu_card = build_sensor_card(
        lang,
        i18n::t(lang, Key::GpuHeading),
        gpu_name_lbl,
        gpu_temp_lbl,
        gpu_usage_lbl,
        gpu_power_lbl,
    );
    kpi_row.append(&cpu_card);
    kpi_row.append(&gpu_card);
    page.append(&kpi_row);

    let mode_card = GtkBox::new(Orientation::Vertical, 12);
    mode_card.add_css_class("card");

    let mode_hdr = Label::new(Some(i18n::t(lang, Key::DisplayTelemetryHeading)));
    mode_hdr.set_halign(Align::Start);
    mode_hdr.add_css_class("section-label");
    mode_card.append(&mode_hdr);

    let p_lbl = Label::new(Some(i18n::t(lang, Key::PrimaryRowLabel)));
    p_lbl.set_halign(Align::Start);
    p_lbl.add_css_class("card-title");
    mode_card.append(&p_lbl);

    let primary_row = GtkBox::new(Orientation::Horizontal, 6);
    primary_row.set_homogeneous(true);
    let mut p_btns: Vec<(TelemetryMetric, Button)> = Vec::new();
    for &m in TelemetryMetric::ALL {
        let b = Button::with_label(m.label(lang));
        b.add_css_class("seg-btn");
        if config.borrow().primary_metric == m {
            b.add_css_class("active");
        }
        primary_row.append(&b);
        p_btns.push((m, b));
    }
    let p_btns_rc = Rc::new(p_btns);
    for (metric, btn) in p_btns_rc.iter() {
        let m = *metric;
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        let peers = Rc::clone(&p_btns_rc);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.primary_metric = m;
                c.active_scene = ActiveScene::Telemetry;
                let _ = c.save();
            }
            sync(&cfg.borrow());
            for (pm, pb) in peers.iter() {
                if *pm == m {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    mode_card.append(&primary_row);

    let s_lbl = Label::new(Some(i18n::t(lang, Key::SecondaryRowLabel)));
    s_lbl.set_halign(Align::Start);
    s_lbl.set_margin_top(4);
    s_lbl.add_css_class("card-title");
    mode_card.append(&s_lbl);

    let sec_row = GtkBox::new(Orientation::Horizontal, 6);
    sec_row.set_homogeneous(true);
    let sec_options: [Option<TelemetryMetric>; 7] = [
        None,
        Some(TelemetryMetric::CpuTemp),
        Some(TelemetryMetric::CpuUsage),
        Some(TelemetryMetric::CpuPower),
        Some(TelemetryMetric::GpuTemp),
        Some(TelemetryMetric::GpuUsage),
        Some(TelemetryMetric::GpuPower),
    ];
    let mut s_btns: Vec<(Option<TelemetryMetric>, Button)> = Vec::new();
    for opt in sec_options {
        let label = opt
            .map(|m| m.label(lang))
            .unwrap_or_else(|| i18n::t(lang, Key::DisabledOption));
        let b = Button::with_label(label);
        b.add_css_class("seg-btn");
        if config.borrow().secondary_metric == opt {
            b.add_css_class("active");
        }
        sec_row.append(&b);
        s_btns.push((opt, b));
    }
    let s_btns_rc = Rc::new(s_btns);
    for (opt, btn) in s_btns_rc.iter() {
        let o = *opt;
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        let peers = Rc::clone(&s_btns_rc);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.secondary_metric = o;
                c.active_scene = ActiveScene::Telemetry;
                let _ = c.save();
            }
            sync(&cfg.borrow());
            for (po, pb) in peers.iter() {
                if *po == o {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    mode_card.append(&sec_row);

    // Orientation + right-aligned °F toggle
    let opt_row = GtkBox::new(Orientation::Horizontal, 16);
    opt_row.set_margin_top(6);

    let rot_box = GtkBox::new(Orientation::Horizontal, 6);
    let rot_lbl = Label::new(Some(i18n::t(lang, Key::RotationLabel)));
    rot_lbl.add_css_class("metric-sub");
    rot_box.append(&rot_lbl);

    let mut r_btns: Vec<(u16, Button)> = Vec::new();
    for deg in [0u16, 90, 180, 270] {
        let b = Button::with_label(&format!("{deg}°"));
        b.add_css_class("seg-btn");
        if config.borrow().rotation == deg {
            b.add_css_class("active");
        }
        rot_box.append(&b);
        r_btns.push((deg, b));
    }
    let r_btns_rc = Rc::new(r_btns);
    for (deg, btn) in r_btns_rc.iter() {
        let d = *deg;
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        let peers = Rc::clone(&r_btns_rc);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.rotation = d;
                let _ = c.save();
            }
            sync(&cfg.borrow());
            for (pd, pb) in peers.iter() {
                if *pd == d {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    opt_row.append(&rot_box);

    let opt_spacer = GtkBox::new(Orientation::Horizontal, 0);
    opt_spacer.set_hexpand(true);
    opt_row.append(&opt_spacer);

    let f_box = GtkBox::new(Orientation::Horizontal, 8);
    f_box.set_valign(Align::Center);
    let f_lbl = Label::new(Some(i18n::t(lang, Key::FahrenheitLabel)));
    f_lbl.add_css_class("metric-sub");
    let f_switch = Switch::new();
    f_switch.set_active(config.borrow().fahrenheit);
    {
        let cfg = Rc::clone(&config);
        f_switch.connect_state_set(move |_, active| {
            cfg.borrow_mut().fahrenheit = active;
            let _ = cfg.borrow().save();
            glib::Propagation::Proceed
        });
    }
    f_box.append(&f_lbl);
    f_box.append(&f_switch);
    opt_row.append(&f_box);

    mode_card.append(&opt_row);
    page.append(&mode_card);

    // Auto-Cycle Playlist Card (with interval selector!)
    let cycle_card = GtkBox::new(Orientation::Vertical, 10);
    cycle_card.add_css_class("card");

    let cycle_top = GtkBox::new(Orientation::Horizontal, 10);
    let cycle_hdr = Label::new(Some(i18n::t(lang, Key::AutoCycleHeading)));
    cycle_hdr.set_hexpand(true);
    cycle_hdr.set_halign(Align::Start);
    cycle_hdr.add_css_class("section-label");
    cycle_top.append(&cycle_hdr);

    let int_lbl = Label::new(Some(i18n::t(lang, Key::CycleIntervalLabel)));
    int_lbl.add_css_class("metric-sub");
    cycle_top.append(&int_lbl);

    let mut int_btns: Vec<(u64, Button)> = Vec::new();
    for secs in [5u64, 8, 15, 30] {
        let b = Button::with_label(&format!("{secs}s"));
        b.add_css_class("seg-btn");
        if config.borrow().cycle_interval_secs == secs {
            b.add_css_class("active");
        }
        cycle_top.append(&b);
        int_btns.push((secs, b));
    }
    let int_btns_rc = Rc::new(int_btns);
    for (secs, btn) in int_btns_rc.iter() {
        let s = *secs;
        let cfg = Rc::clone(&config);
        let peers = Rc::clone(&int_btns_rc);
        btn.connect_clicked(move |_| {
            cfg.borrow_mut().cycle_interval_secs = s;
            let _ = cfg.borrow().save();
            for (ps, pb) in peers.iter() {
                if *ps == s {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    cycle_card.append(&cycle_top);

    let checks_row = GtkBox::new(Orientation::Horizontal, 14);
    let ck_tel = CheckButton::with_label(ActiveScene::Telemetry.label(lang));
    ck_tel.set_active(config.borrow().cycle_include_telemetry);
    let ck_clk = CheckButton::with_label(TelemetryMetric::Clock.label(lang));
    ck_clk.set_active(config.borrow().cycle_include_clock);
    let ck_mus = CheckButton::with_label(ActiveScene::Music.label(lang));
    ck_mus.set_active(config.borrow().cycle_include_music);
    let ck_ani = CheckButton::with_label(ActiveScene::Animation.label(lang));
    ck_ani.set_active(config.borrow().cycle_include_animation);
    let ck_pix = CheckButton::with_label(ActiveScene::PixelArt.label(lang));
    ck_pix.set_active(config.borrow().cycle_include_pixel_art);

    {
        let cfg = Rc::clone(&config);
        ck_tel.connect_toggled(move |c| {
            cfg.borrow_mut().cycle_include_telemetry = c.is_active();
            let _ = cfg.borrow().save();
        });
    }
    {
        let cfg = Rc::clone(&config);
        ck_clk.connect_toggled(move |c| {
            cfg.borrow_mut().cycle_include_clock = c.is_active();
            let _ = cfg.borrow().save();
        });
    }
    {
        let cfg = Rc::clone(&config);
        ck_mus.connect_toggled(move |c| {
            cfg.borrow_mut().cycle_include_music = c.is_active();
            let _ = cfg.borrow().save();
        });
    }
    {
        let cfg = Rc::clone(&config);
        ck_ani.connect_toggled(move |c| {
            cfg.borrow_mut().cycle_include_animation = c.is_active();
            let _ = cfg.borrow().save();
        });
    }
    {
        let cfg = Rc::clone(&config);
        ck_pix.connect_toggled(move |c| {
            cfg.borrow_mut().cycle_include_pixel_art = c.is_active();
            let _ = cfg.borrow().save();
        });
    }

    checks_row.append(&ck_tel);
    checks_row.append(&ck_clk);
    checks_row.append(&ck_mus);
    checks_row.append(&ck_ani);
    checks_row.append(&ck_pix);
    cycle_card.append(&checks_row);
    page.append(&cycle_card);

    page
}

fn build_sensor_card(
    lang: Language,
    heading: &str,
    name_lbl: &Label,
    temp_lbl: &Label,
    usage_lbl: &Label,
    power_lbl: &Label,
) -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 8);
    card.add_css_class("card");

    let hdr = Label::new(Some(heading));
    hdr.set_halign(Align::Start);
    hdr.add_css_class("section-label");
    card.append(&hdr);

    name_lbl.set_halign(Align::Start);
    name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name_lbl.add_css_class("card-title");
    card.append(name_lbl);

    let vals = GtkBox::new(Orientation::Horizontal, 12);
    vals.set_homogeneous(true);
    vals.set_hexpand(true);
    vals.set_margin_top(4);

    let make_col = |lbl: &Label, caption: &str, accent: bool| {
        let b = GtkBox::new(Orientation::Vertical, 2);
        lbl.set_halign(Align::Start);
        lbl.add_css_class("metric-value");
        if accent {
            lbl.add_css_class("metric-accent");
        }
        let cap = Label::new(Some(caption));
        cap.set_halign(Align::Start);
        cap.add_css_class("metric-sub");
        b.append(lbl);
        b.append(&cap);
        b
    };

    vals.append(&make_col(temp_lbl, i18n::t(lang, Key::TempCaption), true));
    vals.append(&make_col(usage_lbl, i18n::t(lang, Key::UsageCaption), false));
    vals.append(&make_col(power_lbl, i18n::t(lang, Key::PowerCaption), false));
    card.append(&vals);

    card
}

fn build_pixel_studio_page(
    lang: Language,
    config: Rc<RefCell<AppConfig>>,
    sync_scene: Rc<dyn Fn(&AppConfig)>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 16);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);

    let editor_card = GtkBox::new(Orientation::Horizontal, 20);
    editor_card.add_css_class("card");

    let initial = config.borrow().get_custom_matrix();
    let cfg_cb = Rc::clone(&config);
    let sync_cb = Rc::clone(&sync_scene);
    let editor = Rc::new(MatrixWidget::new_editor(
        300,
        initial,
        move |matrix, should_save| {
            {
                let mut c = cfg_cb.borrow_mut();
                c.set_custom_matrix(matrix);
                c.active_scene = ActiveScene::PixelArt;
                if should_save {
                    let _ = c.save();
                }
            }
            sync_cb(&cfg_cb.borrow());
        },
    ));
    editor_card.append(&editor.area);

    let tools_col = GtkBox::new(Orientation::Vertical, 10);
    tools_col.set_hexpand(true);

    let t_hdr = Label::new(Some(i18n::t(lang, Key::CanvasToolsHeading)));
    t_hdr.set_halign(Align::Start);
    t_hdr.add_css_class("section-label");
    tools_col.append(&t_hdr);

    let hint = Label::new(Some(i18n::t(lang, Key::CanvasHint)));
    hint.set_halign(Align::Start);
    hint.set_wrap(true);
    hint.add_css_class("metric-sub");
    tools_col.append(&hint);

    let actions_row = GtkBox::new(Orientation::Horizontal, 8);
    let btn_invert = Button::with_label(i18n::t(lang, Key::InvertBtn));
    btn_invert.add_css_class("pill-secondary");
    let btn_mirror = Button::with_label(i18n::t(lang, Key::MirrorBtn));
    btn_mirror.add_css_class("pill-secondary");
    let btn_rot = Button::with_label(i18n::t(lang, Key::Rotate90Btn));
    btn_rot.add_css_class("pill-secondary");
    let btn_clear = Button::with_label(i18n::t(lang, Key::ClearBtn));
    btn_clear.add_css_class("pill-danger");

    {
        let ed = Rc::clone(&editor);
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        btn_invert.connect_clicked(move |_| {
            let mut m = *ed.matrix.borrow();
            for row in &mut m {
                for px in row {
                    *px = !*px;
                }
            }
            ed.set_matrix(m);
            {
                let mut c = cfg.borrow_mut();
                c.set_custom_matrix(&m);
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    {
        let ed = Rc::clone(&editor);
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        btn_mirror.connect_clicked(move |_| {
            let mut m = *ed.matrix.borrow();
            for row in &mut m {
                row.reverse();
            }
            ed.set_matrix(m);
            {
                let mut c = cfg.borrow_mut();
                c.set_custom_matrix(&m);
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    {
        let ed = Rc::clone(&editor);
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        btn_rot.connect_clicked(move |_| {
            let m = rotate_matrix(&ed.matrix.borrow(), 90);
            ed.set_matrix(m);
            {
                let mut c = cfg.borrow_mut();
                c.set_custom_matrix(&m);
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    {
        let ed = Rc::clone(&editor);
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        btn_clear.connect_clicked(move |_| {
            let m: Matrix14 = [[false; 14]; 14];
            ed.set_matrix(m);
            {
                let mut c = cfg.borrow_mut();
                c.set_custom_matrix(&m);
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }

    actions_row.append(&btn_invert);
    actions_row.append(&btn_mirror);
    actions_row.append(&btn_rot);
    actions_row.append(&btn_clear);
    tools_col.append(&actions_row);

    let p_hdr = Label::new(Some(i18n::t(lang, Key::PresetsHeading)));
    p_hdr.set_halign(Align::Start);
    p_hdr.set_margin_top(10);
    p_hdr.add_css_class("section-label");
    tools_col.append(&p_hdr);

    let localized_presets: [(&str, Matrix14); 7] = [
        ("DeepCool", presets::deepcool_logo()),
        (i18n::t(lang, Key::PresetHeart), presets::heart()),
        ("Invader", presets::space_invader()),
        (i18n::t(lang, Key::PresetSkull), presets::skull()),
        ("Pac-Man", presets::pacman()),
        (i18n::t(lang, Key::PresetMusic), presets::music_note()),
        (i18n::t(lang, Key::PresetBolt), presets::bolt()),
    ];

    let preset_row1 = GtkBox::new(Orientation::Horizontal, 6);
    let preset_row2 = GtkBox::new(Orientation::Horizontal, 6);
    preset_row1.set_homogeneous(true);
    preset_row2.set_homogeneous(true);
    for (idx, (name, art)) in localized_presets.into_iter().enumerate() {
        let b = Button::with_label(name);
        b.add_css_class("seg-btn");
        let ed = Rc::clone(&editor);
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        b.connect_clicked(move |_| {
            ed.set_matrix(art);
            {
                let mut c = cfg.borrow_mut();
                c.set_custom_matrix(&art);
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
        if idx < 4 {
            preset_row1.append(&b);
        } else {
            preset_row2.append(&b);
        }
    }
    tools_col.append(&preset_row1);
    tools_col.append(&preset_row2);

    let apply_btn = Button::with_label(i18n::t(lang, Key::ShowPixelArtBtn));
    apply_btn.add_css_class("pill-primary");
    apply_btn.set_halign(Align::Start);
    apply_btn.set_margin_top(10);
    {
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        apply_btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.active_scene = ActiveScene::PixelArt;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    tools_col.append(&apply_btn);

    editor_card.append(&tools_col);
    page.append(&editor_card);
    page
}

fn build_animations_page(
    lang: Language,
    window: &ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    sync_scene: Rc<dyn Fn(&AppConfig)>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 16);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);

    let anim_card = GtkBox::new(Orientation::Vertical, 10);
    anim_card.add_css_class("card");
    let anim_hdr = Label::new(Some(i18n::t(lang, Key::AnimHeading)));
    anim_hdr.set_halign(Align::Start);
    anim_hdr.add_css_class("section-label");
    anim_card.append(&anim_hdr);

    let row1 = GtkBox::new(Orientation::Horizontal, 8);
    let row2 = GtkBox::new(Orientation::Horizontal, 8);
    let row3 = GtkBox::new(Orientation::Horizontal, 8);
    row1.set_homogeneous(true);
    row2.set_homogeneous(true);
    row3.set_homogeneous(true);

    let mut anim_btns: Vec<(AnimationKind, Button)> = Vec::new();
    for (idx, &kind) in AnimationKind::ALL.iter().enumerate() {
        let b = Button::with_label(kind.label(lang));
        b.add_css_class("seg-btn");
        if config.borrow().animation_kind == kind {
            b.add_css_class("active");
        }
        if idx < 4 {
            row1.append(&b);
        } else if idx < 8 {
            row2.append(&b);
        } else {
            row3.append(&b);
        }
        anim_btns.push((kind, b));
    }
    let anim_btns_rc = Rc::new(anim_btns);
    for (kind, btn) in anim_btns_rc.iter() {
        let k = *kind;
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        let peers = Rc::clone(&anim_btns_rc);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.animation_kind = k;
                c.active_scene = ActiveScene::Animation;
                let _ = c.save();
            }
            sync(&cfg.borrow());
            for (pk, pb) in peers.iter() {
                if *pk == k {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    anim_card.append(&row1);
    anim_card.append(&row2);
    anim_card.append(&row3);

    // Animation Speed Control (0.20x .. 2.50x + synced active preset highlight)
    let speed_box = GtkBox::new(Orientation::Vertical, 8);
    speed_box.set_margin_top(6);

    let speed_top = GtkBox::new(Orientation::Horizontal, 10);
    let speed_lbl = Label::new(Some(i18n::t(lang, Key::AnimSpeedLabel)));
    speed_lbl.set_halign(Align::Start);
    speed_lbl.set_hexpand(true);
    speed_lbl.add_css_class("metric-sub");

    let speed_val_lbl = Label::new(Some(&format!("{:.2}×", config.borrow().animation_speed)));
    speed_val_lbl.add_css_class("status-chip");
    speed_top.append(&speed_lbl);
    speed_top.append(&speed_val_lbl);
    speed_box.append(&speed_top);

    let speed_scale = Scale::with_range(Orientation::Horizontal, 0.20, 2.50, 0.05);
    speed_scale.set_value(config.borrow().animation_speed as f64);
    speed_scale.set_hexpand(true);
    speed_box.append(&speed_scale);

    let presets_row = GtkBox::new(Orientation::Horizontal, 6);
    presets_row.set_homogeneous(true);
    let speed_presets: [(Key, f64); 5] = [
        (Key::SpeedSlow, 0.30),
        (Key::SpeedSmooth, 0.60),
        (Key::SpeedNormal, 1.00),
        (Key::SpeedFast, 1.50),
        (Key::SpeedTurbo, 2.20),
    ];
    let mut sp_btns: Vec<(f64, Button)> = Vec::new();
    for (key, val) in speed_presets {
        let b = Button::with_label(i18n::t(lang, key));
        b.add_css_class("seg-btn");
        if (config.borrow().animation_speed as f64 - val).abs() < 0.04 {
            b.add_css_class("active");
        }
        let sc = speed_scale.clone();
        b.connect_clicked(move |_| {
            sc.set_value(val);
        });
        presets_row.append(&b);
        sp_btns.push((val, b));
    }
    let sp_btns_rc = Rc::new(sp_btns);
    let speed_save_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    {
        let cfg = Rc::clone(&config);
        let val_lbl = speed_val_lbl.clone();
        let peers = Rc::clone(&sp_btns_rc);
        let timer_slot = Rc::clone(&speed_save_timer);
        speed_scale.connect_value_changed(move |s| {
            let v = s.value() as f32;
            val_lbl.set_text(&format!("{v:.2}×"));
            cfg.borrow_mut().animation_speed = v;
            for (pv, pb) in peers.iter() {
                if (v as f64 - *pv).abs() < 0.04 {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
            if let Some(prev) = timer_slot.borrow_mut().take() {
                prev.remove();
            }
            let cfg_s = Rc::clone(&cfg);
            let slot_c = Rc::clone(&timer_slot);
            *timer_slot.borrow_mut() = Some(glib::timeout_add_local_once(
                Duration::from_millis(250),
                move || {
                    *slot_c.borrow_mut() = None;
                    let _ = cfg_s.borrow().save();
                },
            ));
        });
    }
    speed_box.append(&presets_row);
    anim_card.append(&speed_box);
    page.append(&anim_card);

    // 2. Custom Marquee Text Card
    let text_card = GtkBox::new(Orientation::Vertical, 10);
    text_card.add_css_class("card");
    let text_hdr = Label::new(Some(i18n::t(lang, Key::MarqueeHeading)));
    text_hdr.set_halign(Align::Start);
    text_hdr.add_css_class("section-label");
    text_card.append(&text_hdr);

    let entry_row = GtkBox::new(Orientation::Horizontal, 8);
    let entry = Entry::new();
    entry.set_hexpand(true);
    entry.set_text(&config.borrow().marquee_text);
    entry.set_placeholder_text(Some(i18n::t(lang, Key::MarqueePlaceholder)));

    let apply_text_btn = Button::with_label(i18n::t(lang, Key::ShowTextBtn));
    apply_text_btn.add_css_class("pill-primary");
    {
        let cfg = Rc::clone(&config);
        let e = entry.clone();
        let sync = Rc::clone(&sync_scene);
        apply_text_btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.marquee_text = e.text().to_string();
                c.active_scene = ActiveScene::MarqueeText;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    {
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        entry.connect_activate(move |e| {
            {
                let mut c = cfg.borrow_mut();
                c.marquee_text = e.text().to_string();
                c.active_scene = ActiveScene::MarqueeText;
                let _ = c.save();
            }
            sync(&cfg.borrow());
        });
    }
    entry_row.append(&entry);
    entry_row.append(&apply_text_btn);
    text_card.append(&entry_row);
    page.append(&text_card);

    // 3. GIF / Image Importer Card
    let gif_card = GtkBox::new(Orientation::Vertical, 10);
    gif_card.add_css_class("card");
    let gif_hdr = Label::new(Some(i18n::t(lang, Key::GifHeading)));
    gif_hdr.set_halign(Align::Start);
    gif_hdr.add_css_class("section-label");
    gif_card.append(&gif_hdr);

    let gif_path_lbl = Label::new(Some(
        config
            .borrow()
            .gif_path
            .as_deref()
            .unwrap_or_else(|| i18n::t(lang, Key::GifEmptyHint)),
    ));
    gif_path_lbl.set_halign(Align::Start);
    gif_path_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    gif_path_lbl.add_css_class("metric-sub");
    gif_card.append(&gif_path_lbl);

    let gif_controls = GtkBox::new(Orientation::Horizontal, 10);
    let pick_btn = Button::with_label(i18n::t(lang, Key::SelectGifBtn));
    pick_btn.add_css_class("pill-secondary");
    {
        let win = window.clone();
        let cfg = Rc::clone(&config);
        let path_lbl = gif_path_lbl.clone();
        let sync = Rc::clone(&sync_scene);
        pick_btn.connect_clicked(move |_| {
            let filter = FileFilter::new();
            filter.set_name(Some(i18n::t(lang, Key::GifFilterName)));
            filter.add_pattern("*.gif");
            filter.add_pattern("*.png");
            filter.add_pattern("*.jpg");
            filter.add_pattern("*.jpeg");
            filter.add_pattern("*.webp");

            let filters = gtk4::gio::ListStore::new::<FileFilter>();
            filters.append(&filter);

            let dialog = FileDialog::builder()
                .title(i18n::t(lang, Key::GifDialogTitle))
                .filters(&filters)
                .build();

            let cfg_d = Rc::clone(&cfg);
            let lbl_d = path_lbl.clone();
            let sync_d = Rc::clone(&sync);
            dialog.open(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let p_str = path.to_string_lossy().to_string();
                        lbl_d.set_text(&p_str);
                        {
                            let mut c = cfg_d.borrow_mut();
                            c.gif_path = Some(p_str);
                            c.active_scene = ActiveScene::Gif;
                            let _ = c.save();
                        }
                        sync_d(&cfg_d.borrow());
                    }
                }
            });
        });
    }

    let thresh_lbl = Label::new(Some(i18n::t(lang, Key::ThresholdLabel)));
    thresh_lbl.add_css_class("metric-sub");
    let thresh_val_lbl = Label::new(Some(&format!("{}", config.borrow().gif_threshold)));
    thresh_val_lbl.add_css_class("status-chip-muted");
    let thresh_scale = Scale::with_range(Orientation::Horizontal, 20.0, 235.0, 5.0);
    thresh_scale.set_value(config.borrow().gif_threshold as f64);
    thresh_scale.set_width_request(130);
    let thresh_save_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    {
        let cfg = Rc::clone(&config);
        let tv = thresh_val_lbl.clone();
        let timer_slot = Rc::clone(&thresh_save_timer);
        thresh_scale.connect_value_changed(move |s| {
            let val = s.value().round() as u8;
            tv.set_text(&format!("{val}"));
            cfg.borrow_mut().gif_threshold = val;
            if let Some(prev) = timer_slot.borrow_mut().take() {
                prev.remove();
            }
            let cfg_s = Rc::clone(&cfg);
            let slot_c = Rc::clone(&timer_slot);
            *timer_slot.borrow_mut() = Some(glib::timeout_add_local_once(
                Duration::from_millis(250),
                move || {
                    *slot_c.borrow_mut() = None;
                    let _ = cfg_s.borrow().save();
                },
            ));
        });
    }

    let inv_check = CheckButton::with_label(i18n::t(lang, Key::InvertBrightnessLabel));
    inv_check.set_active(config.borrow().gif_invert);
    {
        let cfg = Rc::clone(&config);
        inv_check.connect_toggled(move |c| {
            cfg.borrow_mut().gif_invert = c.is_active();
            let _ = cfg.borrow().save();
        });
    }

    gif_controls.append(&pick_btn);
    gif_controls.append(&thresh_lbl);
    gif_controls.append(&thresh_scale);
    gif_controls.append(&thresh_val_lbl);
    gif_controls.append(&inv_check);
    gif_card.append(&gif_controls);
    page.append(&gif_card);

    page
}

fn build_music_page(
    lang: Language,
    config: Rc<RefCell<AppConfig>>,
    sync_scene: Rc<dyn Fn(&AppConfig)>,
    title_lbl: &Label,
    artist_lbl: &Label,
    player_chip: &Label,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 16);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);

    let np_card = GtkBox::new(Orientation::Vertical, 8);
    np_card.add_css_class("card");

    let top_row = GtkBox::new(Orientation::Horizontal, 10);
    let hdr = Label::new(Some(i18n::t(lang, Key::NowPlayingHeading)));
    hdr.set_hexpand(true);
    hdr.set_halign(Align::Start);
    hdr.add_css_class("section-label");
    player_chip.add_css_class("status-chip-warn");
    top_row.append(&hdr);
    top_row.append(player_chip);
    np_card.append(&top_row);

    title_lbl.set_halign(Align::Start);
    title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_lbl.add_css_class("page-title");
    artist_lbl.set_halign(Align::Start);
    artist_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    artist_lbl.add_css_class("page-subtitle");
    np_card.append(title_lbl);
    np_card.append(artist_lbl);
    page.append(&np_card);

    let style_card = GtkBox::new(Orientation::Vertical, 12);
    style_card.add_css_class("card");
    let s_hdr = Label::new(Some(i18n::t(lang, Key::MusicVisualHeading)));
    s_hdr.set_halign(Align::Start);
    s_hdr.add_css_class("section-label");
    style_card.append(&s_hdr);

    let btn_row = GtkBox::new(Orientation::Vertical, 6);
    let mut s_btns: Vec<(MusicDisplayStyle, Button)> = Vec::new();
    for &st in MusicDisplayStyle::ALL {
        let b = Button::with_label(st.label(lang));
        if let Some(child) = b.child().and_then(|w| w.downcast::<Label>().ok()) {
            child.set_halign(Align::Start);
        }
        b.add_css_class("seg-btn");
        if config.borrow().music_style == st {
            b.add_css_class("active");
        }
        btn_row.append(&b);
        s_btns.push((st, b));
    }
    let s_btns_rc = Rc::new(s_btns);
    for (st, btn) in s_btns_rc.iter() {
        let s = *st;
        let cfg = Rc::clone(&config);
        let sync = Rc::clone(&sync_scene);
        let peers = Rc::clone(&s_btns_rc);
        btn.connect_clicked(move |_| {
            {
                let mut c = cfg.borrow_mut();
                c.music_style = s;
                c.active_scene = ActiveScene::Music;
                let _ = c.save();
            }
            sync(&cfg.borrow());
            for (ps, pb) in peers.iter() {
                if *ps == s {
                    pb.add_css_class("active");
                } else {
                    pb.remove_css_class("active");
                }
            }
        });
    }
    style_card.append(&btn_row);

    let fallback_row = GtkBox::new(Orientation::Horizontal, 10);
    fallback_row.set_margin_top(6);
    let fb_lbl = Label::new(Some(i18n::t(lang, Key::MusicFallbackToggle)));
    fb_lbl.set_hexpand(true);
    fb_lbl.set_halign(Align::Start);
    fb_lbl.set_wrap(true);
    fb_lbl.add_css_class("metric-sub");
    let fb_switch = Switch::new();
    fb_switch.set_active(config.borrow().music_fallback_telemetry);
    {
        let cfg = Rc::clone(&config);
        fb_switch.connect_state_set(move |_, active| {
            cfg.borrow_mut().music_fallback_telemetry = active;
            let _ = cfg.borrow().save();
            glib::Propagation::Proceed
        });
    }
    fallback_row.append(&fb_lbl);
    fallback_row.append(&fb_switch);
    style_card.append(&fallback_row);

    page.append(&style_card);
    page
}

fn build_system_page<F>(
    lang: Language,
    config: Rc<RefCell<AppConfig>>,
    daemon_active: bool,
    on_language_change: F,
) -> GtkBox
where
    F: Fn(Language) + 'static,
{
    let page = GtkBox::new(Orientation::Vertical, 16);
    page.set_margin_top(18);
    page.set_margin_bottom(18);
    page.set_margin_start(20);
    page.set_margin_end(20);

    #[cfg(target_os = "linux")]
    let legacy_active = {
        let sys_bin = if std::path::Path::new("/usr/bin/systemctl").exists() {
            "/usr/bin/systemctl"
        } else {
            "systemctl"
        };
        Command::new(sys_bin)
            .args(["is-active", "--quiet", "deepcool-digital.service"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    #[cfg(not(target_os = "linux"))]
    let legacy_active = false;

    if legacy_active {
        let banner = GtkBox::new(Orientation::Vertical, 4);
        banner.add_css_class("warn-banner");
        let b_title = Label::new(Some(i18n::t(lang, Key::LegacyConflictTitle)));
        b_title.set_halign(Align::Start);
        let b_desc = Label::new(Some(i18n::t(lang, Key::LegacyConflictDesc)));
        b_desc.set_halign(Align::Start);
        b_desc.set_selectable(true);
        banner.append(&b_title);
        banner.append(&b_desc);
        page.append(&banner);
    }

    if daemon_active {
        let banner = GtkBox::new(Orientation::Vertical, 4);
        banner.add_css_class("card");
        let b_title = Label::new(Some(i18n::t(lang, Key::DaemonActiveTitle)));
        b_title.set_halign(Align::Start);
        b_title.add_css_class("card-title");
        let b_desc = Label::new(Some(i18n::t(lang, Key::DaemonActiveDesc)));
        b_desc.set_halign(Align::Start);
        b_desc.set_wrap(true);
        b_desc.add_css_class("metric-sub");
        banner.append(&b_title);
        banner.append(&b_desc);
        page.append(&banner);
    }

    // Language Selector Card (Auto + 7 languages, instant apply!)
    let lang_card = GtkBox::new(Orientation::Vertical, 10);
    lang_card.add_css_class("card");
    let l_hdr = Label::new(Some(i18n::t(lang, Key::LanguageHeading)));
    l_hdr.set_halign(Align::Start);
    l_hdr.add_css_class("section-label");
    lang_card.append(&l_hdr);

    let l_hint = Label::new(Some(i18n::t(lang, Key::LanguageHint)));
    l_hint.set_halign(Align::Start);
    l_hint.add_css_class("metric-sub");
    lang_card.append(&l_hint);

    let on_lang = Rc::new(on_language_change);
    let l_row1 = GtkBox::new(Orientation::Horizontal, 6);
    let l_row2 = GtkBox::new(Orientation::Horizontal, 6);
    l_row1.set_homogeneous(true);
    l_row2.set_homogeneous(true);
    for (idx, &candidate) in Language::ALL.iter().enumerate() {
        let b = Button::with_label(candidate.native_name());
        b.add_css_class("seg-btn");
        if config.borrow().language == candidate {
            b.add_css_class("active");
        }
        let cb = Rc::clone(&on_lang);
        b.connect_clicked(move |_| {
            cb(candidate);
        });
        if idx < 4 {
            l_row1.append(&b);
        } else {
            l_row2.append(&b);
        }
    }
    lang_card.append(&l_row1);
    lang_card.append(&l_row2);
    page.append(&lang_card);

    // Tray & Behavior Card
    let tray_card = GtkBox::new(Orientation::Vertical, 10);
    tray_card.add_css_class("card");
    let t_hdr = Label::new(Some(i18n::t(lang, Key::TrayHeading)));
    t_hdr.set_halign(Align::Start);
    t_hdr.add_css_class("section-label");
    tray_card.append(&t_hdr);

    let tray_row = GtkBox::new(Orientation::Horizontal, 10);
    let tray_lbl = Label::new(Some(i18n::t(lang, Key::TrayMinimizeLabel)));
    tray_lbl.set_hexpand(true);
    tray_lbl.set_halign(Align::Start);
    tray_lbl.set_wrap(true);
    tray_lbl.add_css_class("card-title");
    let tray_switch = Switch::new();
    tray_switch.set_active(config.borrow().minimize_to_tray);
    {
        let cfg = Rc::clone(&config);
        tray_switch.connect_state_set(move |_, active| {
            cfg.borrow_mut().minimize_to_tray = active;
            let _ = cfg.borrow().save();
            glib::Propagation::Proceed
        });
    }
    tray_row.append(&tray_lbl);
    tray_row.append(&tray_switch);
    tray_card.append(&tray_row);

    let auto_row = GtkBox::new(Orientation::Horizontal, 10);
    let auto_lbl = Label::new(Some(i18n::t(lang, Key::AutostartLabel)));
    auto_lbl.set_hexpand(true);
    auto_lbl.set_halign(Align::Start);
    auto_lbl.set_wrap(true);
    auto_lbl.add_css_class("card-title");
    let auto_switch = Switch::new();
    auto_switch.set_active(is_autostart_enabled());
    auto_switch.connect_state_set(move |sw, active| {
        if !set_autostart_enabled(active) {
            sw.set_active(!active);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    auto_row.append(&auto_lbl);
    auto_row.append(&auto_switch);
    tray_card.append(&auto_row);
    page.append(&tray_card);

    // Daemon Card
    let daemon_card = GtkBox::new(Orientation::Vertical, 10);
    daemon_card.add_css_class("card");
    let d_hdr = Label::new(Some(i18n::t(lang, Key::DaemonHeading)));
    d_hdr.set_halign(Align::Start);
    d_hdr.add_css_class("section-label");
    daemon_card.append(&d_hdr);

    let d_desc = Label::new(Some(i18n::t(lang, Key::DaemonDesc)));
    d_desc.set_halign(Align::Start);
    d_desc.set_wrap(true);
    d_desc.add_css_class("metric-sub");
    daemon_card.append(&d_desc);

    let cfg_path_str = AppConfig::config_path().to_string_lossy().to_string();
    let path_lbl = Label::new(Some(&cfg_path_str));
    path_lbl.set_halign(Align::Start);
    path_lbl.set_selectable(true);
    path_lbl.add_css_class("code-block");
    daemon_card.append(&path_lbl);

    #[cfg(not(target_os = "windows"))]
    {
        let install_hint = Label::new(Some(i18n::t(lang, Key::DaemonInstallHint)));
        install_hint.set_halign(Align::Start);
        install_hint.set_selectable(true);
        install_hint.add_css_class("metric-sub");
        daemon_card.append(&install_hint);
    }
    page.append(&daemon_card);

    // Supported Models Card
    let compat_card = GtkBox::new(Orientation::Vertical, 8);
    compat_card.add_css_class("card");
    let c_hdr = Label::new(Some(i18n::t(lang, Key::CompatHeading)));
    c_hdr.set_halign(Align::Start);
    c_hdr.add_css_class("section-label");
    compat_card.append(&c_hdr);

    let models = Label::new(Some(i18n::t(lang, Key::CompatList)));
    models.set_halign(Align::Start);
    models.set_wrap(true);
    models.add_css_class("metric-sub");
    compat_card.append(&models);
    page.append(&compat_card);

    page
}

#[cfg(target_os = "windows")]
fn is_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    Command::new("schtasks.exe")
        .args(["/query", "/tn", "OpenDeepCool"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn set_autostart_enabled(enable: bool) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    if enable {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let tr = format!("\"{}\" --tray", exe.display());
        Command::new("schtasks.exe")
            .args([
                "/create",
                "/tn",
                "OpenDeepCool",
                "/tr",
                &tr,
                "/sc",
                "onlogon",
                "/rl",
                "highest",
                "/f",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        Command::new("schtasks.exe")
            .args(["/delete", "/tn", "OpenDeepCool", "/f"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

#[cfg(not(target_os = "windows"))]
fn linux_autostart_path() -> Option<std::path::PathBuf> {
    let mut dir = dirs::config_dir()?;
    dir.push("autostart");
    dir.push("opendeepcool.desktop");
    Some(dir)
}

#[cfg(not(target_os = "windows"))]
fn is_autostart_enabled() -> bool {
    linux_autostart_path().map(|p| p.exists()).unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
fn set_autostart_enabled(enable: bool) -> bool {
    let Some(path) = linux_autostart_path() else {
        return false;
    };
    if enable {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=OpenDeepCool\nComment=DeepCool Digital & LP-Series Studio\nExec=\"{}\" --tray\nIcon=opendeepcool\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&path, desktop).is_ok()
    } else {
        if path.exists() {
            std::fs::remove_file(&path).is_ok()
        } else {
            true
        }
    }
}

#[cfg(target_os = "windows")]
fn apply_windows_window_icon() {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, IsWindowVisible, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL,
        IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, WM_SETICON,
    };

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd).as_bool() {
            let icons = &*(lparam.0 as *const (isize, isize));
            if icons.0 != 0 {
                SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icons.0));
            }
            if icons.1 != 0 {
                SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icons.1));
            }
        }
        BOOL(1)
    }

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return;
        };
        let big = LoadImageW(
            hinst,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            48,
            48,
            LR_SHARED | LR_DEFAULTSIZE,
        )
        .map(|h| h.0 as isize)
        .unwrap_or(0);
        let small = LoadImageW(
            hinst,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            16,
            16,
            LR_SHARED,
        )
        .map(|h| h.0 as isize)
        .unwrap_or(big);

        if big != 0 || small != 0 {
            let icons = (big, small);
            let _ = EnumThreadWindows(
                GetCurrentThreadId(),
                Some(enum_cb),
                LPARAM(&icons as *const (isize, isize) as isize),
            );
        }
    }
}
