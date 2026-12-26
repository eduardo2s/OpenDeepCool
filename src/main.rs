#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use opendeepcool::{autostart, daemon, ui};
use std::env;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = env::args().collect();

    // Non-interactive autostart management (used by the Windows installer / scripts)
    if args.iter().any(|a| a == "--enable-autostart") {
        std::process::exit(if autostart::set_enabled(true) { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--disable-autostart") {
        std::process::exit(if autostart::set_enabled(false) { 0 } else { 1 });
    }

    if args.iter().any(|a| a == "--daemon" || a == "--headless") {
        if let Err(e) = daemon::run_daemon() {
            eprintln!("Erro no daemon OpenDeepCool: {e}");
            std::process::exit(1);
        }
        return;
    }

    let start_minimized = args.iter().any(|a| a == "--tray" || a == "--minimized");
    ui::launch_gui(start_minimized);
}
