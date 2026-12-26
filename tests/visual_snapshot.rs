//! Offscreen GTK4 visual verification test using WidgetPaintable + gsk::CairoRenderer.
//! Supports `OPENDEEPCOOL_SNAPSHOT_LANG=en|pt_br` and `OPENDEEPCOOL_SNAPSHOT_DIR=...`.

use gtk4::gdk::prelude::*;
use gtk4::glib;
use gtk4::gsk;
use gtk4::prelude::*;
use gtk4::{Application, Snapshot, WidgetPaintable};
use opendeepcool::config::{ActiveScene, AnimationKind, AppConfig, Language};
use opendeepcool::devices::HardwareController;
use opendeepcool::monitor::MonitorHub;
use opendeepcool::ui::{build_ui, load_css};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn render_widget_to_png(widget: &impl IsA<gtk4::Widget>, width: i32, height: i32, out: &PathBuf) {
    let paintable = WidgetPaintable::new(Some(widget));
    let snapshot = Snapshot::new();
    paintable.snapshot(&snapshot, width as f64, height as f64);

    let Some(node) = snapshot.to_node() else {
        panic!("Failed to create GSK render node for snapshot");
    };

    let renderer = gsk::CairoRenderer::new();
    renderer.realize(None::<&gtk4::gdk::Surface>).unwrap();
    let texture = renderer.render_texture(
        &node,
        Some(&gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32)),
    );
    renderer.unrealize();
    texture.save_to_png(out).unwrap();
}

#[test]
#[ignore]
fn capture_ui_snapshots() {
    let out_dir = PathBuf::from(
        std::env::var("OPENDEEPCOOL_SNAPSHOT_DIR").unwrap_or_else(|_| "/tmp".to_string()),
    );
    std::fs::create_dir_all(&out_dir).unwrap();

    let lang = match std::env::var("OPENDEEPCOOL_SNAPSHOT_LANG")
        .unwrap_or_else(|_| "en".to_string())
        .to_ascii_lowercase()
        .as_str()
    {
        "pt" | "pt_br" | "pt-br" => Language::PtBr,
        _ => Language::EnUs,
    };

    let app = Application::builder()
        .application_id("io.github.opendeepcool.SnapshotTest")
        .build();

    let out_dir_c = out_dir.clone();
    app.connect_activate(move |app| {
        load_css();
        let mut cfg = AppConfig::default();
        cfg.language = lang;
        cfg.live_output_enabled = false;
        cfg.active_scene = ActiveScene::Telemetry;
        cfg.animation_kind = AnimationKind::SpaceInvader;

        let config = Rc::new(RefCell::new(cfg));
        let hw = Rc::new(RefCell::new(HardwareController::simulated()));
        let monitors = Rc::new(RefCell::new(MonitorHub::start()));
        let tray_rx = Rc::new(RefCell::new(None));

        // start_timers = true so switching active_scene updates the live 14x14 preview!
        let ui = build_ui(app, Rc::clone(&config), hw, Rc::clone(&monitors), true, tray_rx, None);
        ui.window.set_default_size(1140, 720);
        ui.window.present();

        let win = ui.window.clone();
        let stack = ui.stack.clone();
        let app_c = app.clone();
        let dir = out_dir_c.clone();
        let cfg_c = Rc::clone(&config);
        let mon_c = Rc::clone(&monitors);

        glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || {
            // 1. Telemetry view with live CPU/GPU temp matrix
            render_widget_to_png(&win, 1140, 720, &dir.join("01_telemetry.png"));

            // 2. Animations view with live Space Invader glowing in the 14x14 preview!
            {
                let mut c = cfg_c.borrow_mut();
                c.active_scene = ActiveScene::Animation;
                c.animation_kind = AnimationKind::SpaceInvader;
            }
            stack.set_visible_child_name("animations");

            let win2 = win.clone();
            let stack2 = stack.clone();
            let dir2 = dir.clone();
            let app2 = app_c.clone();
            let mon2 = Rc::clone(&mon_c);
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                render_widget_to_png(&win2, 1140, 720, &dir2.join("04_animations.png"));

                // 3. System & Language view
                stack2.set_visible_child_name("system");
                let win3 = win2.clone();
                let dir3 = dir2.clone();
                let app3 = app2.clone();
                let mon3 = Rc::clone(&mon2);
                glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                    render_widget_to_png(&win3, 1140, 720, &dir3.join("06_system_i18n.png"));
                    mon3.borrow().stop();
                    app3.quit();
                });
            });
        });
    });

    app.run_with_args::<&str>(&[]);
}
