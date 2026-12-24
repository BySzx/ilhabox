//! IlhaBox: the work version of the Ilha. Nothing on the PC screen but a tray icon; the panel runs
//! on the test phone over the USB cable. Personal features of the Ilha are not part of this app.

mod adb;
mod agentes;
mod android;
mod hooks;
mod job;
mod mcp;
mod orq;
mod portal;
mod pty;
mod audio;
mod bus;
mod clima;
mod clima_fontes;
mod cmd;
mod comprovante;
mod config;
mod conversa;
mod diag;
mod fast;
mod lyrics;
mod media;
mod mouse;
mod pc;
mod print;
mod remoto;
mod ponto;
mod server;
mod sys;
mod update;
mod watch;
mod whats;
mod work;

use rand::RngCore;
use std::fs;
use std::path::Path;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

struct Key(String);

/// Up to 0.3.5 the data folder was named after the old app id; copied once, the old one stays as a backup.
fn migrate_from_old_folder(dir: &Path) {
    let Some(old) = dir.parent().map(|p| p.join("dev.alexandre.ilhabox")) else { return };
    if dir.join("config.json").exists() || dir.join("apontamentos.json").exists() || !old.is_dir() {
        return;
    }
    let Ok(files) = fs::read_dir(&old) else { return };
    for f in files.flatten().filter(|f| f.path().is_file()) {
        let _ = fs::copy(f.path(), dir.join(f.file_name()));
    }
}

/// The key the phone and the settings window use on the API; made once, kept in the config folder.
fn load_key(dir: &Path) -> String {
    let path = dir.join("box.key");
    if let Ok(k) = fs::read_to_string(&path) {
        let k = k.trim().to_string();
        if k.len() >= 32 {
            return k;
        }
    }
    let mut b = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut b);
    let k: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let _ = fs::write(&path, &k);
    k
}

fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("ajustes") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The phone panel in a window on the PC, for when the phone is away (dead battery, remote access).
pub fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("painel") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let _ = tauri::WebviewWindowBuilder::new(app, "painel", tauri::WebviewUrl::App("box.html".into()))
        .title("IlhaBox · Painel")
        .inner_size(1120.0, 504.0)
        .min_inner_size(760.0, 360.0)
        .build();
}

/// Opens the PC panel once when the phone has been away for a while; again only after it comes back
/// and leaves once more.
fn watch_phone_away(app: AppHandle) {
    std::thread::spawn(move || {
        let mut away_since: Option<std::time::Instant> = None;
        let mut opened = false;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(10));
            if adb::phone_connected() {
                away_since = None;
                opened = false;
                continue;
            }
            let since = *away_since.get_or_insert_with(std::time::Instant::now);
            if !opened && since.elapsed() > std::time::Duration::from_secs(45) && config::get().painel_pc {
                opened = true;
                let a = app.clone();
                let _ = app.run_on_main_thread(move || show_panel(&a));
            }
        }
    });
}

#[tauri::command]
fn box_key(key: tauri::State<Key>) -> String {
    key.0.clone()
}

#[tauri::command]
fn autostart(app: AppHandle, on: Option<bool>) -> bool {
    let al = app.autolaunch();
    match on {
        Some(true) => {
            let _ = al.enable();
        }
        Some(false) => {
            let _ = al.disable();
        }
        None => {}
    }
    al.is_enabled().unwrap_or(false)
}

#[tauri::command]
fn quit(app: AppHandle) {
    mouse::show_cursor();
    let _ = work::pause_running();
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_settings(app)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            box_key,
            autostart,
            quit,
            orq::orq_load,
            orq::orq_save,
            orq::orquestra_open,
            orq::win_fullscreen,
            orq::orq_hooks,
            orq::pty_spawn,
            orq::pty_attach,
            orq::pty_write,
            orq::pty_resize,
            orq::pty_kill,
            orq::pty_alive,
            orq::pty_exit_code,
            orq::pty_which,
            portal::portal_open,
            portal::portal_detach,
            portal::portal_alive,
            portal::portal_nav,
            portal::portal_input,
            portal::portal_close,
            mcp::orq_fila_limpar,
            android::android_status,
            android::android_open,
            android::android_alive,
            android::android_detach,
            android::android_nav,
            android::android_input,
            android::android_close,
        ])
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            fs::create_dir_all(&dir)?;
            migrate_from_old_folder(&dir);
            diag::init(dir.clone());
            diag::log(&format!("INICIO versao={} config={}", app.package_info().version, dir.display()));

            // First run: an agent the user never sees must come back with Windows by itself.
            let marker = dir.join("primeira-vez.ok");
            if !marker.exists() {
                let _ = app.autolaunch().enable();
                let _ = fs::write(&marker, "");
            }

            let key = load_key(&dir);
            app.manage(Key(key.clone()));
            config::init(dir.clone());
            work::init(dir.clone());
            server::spawn(app.handle().clone(), key.clone());
            fast::spawn(key.clone());
            media::spawn();
            whats::spawn(dir.clone());
            adb::spawn(app.handle().clone(), key);
            mouse::spawn(&config::get().mouse_lado);
            watch::spawn(dir.clone());
            update::spawn(app.handle().clone());
            clima::spawn(&dir);
            ponto::init(&dir);
            sys::spawn();
            print::spawn();
            app.manage(pty::Ptys::default());
            app.manage(portal::Portals::default());
            app.manage(std::sync::Arc::new(android::Android::default()));
            hooks::spawn(app.handle().clone());
            mcp::spawn(app.handle().clone());
            remoto::spawn(app.handle().clone());
            agentes::init(app.handle().clone());

            watch_phone_away(app.handle().clone());
            let open = MenuItem::with_id(app, "open", "Ajustes", true, None::<&str>)?;
            let panel = MenuItem::with_id(app, "panel", "Painel no PC", true, None::<&str>)?;
            let phone = MenuItem::with_id(app, "phone", "Mostrar no celular", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &panel, &phone, &quit])?;
            let mut tray = TrayIconBuilder::with_id("ilhabox")
                .tooltip("IlhaBox")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => show_settings(app),
                    "panel" => show_panel(app),
                    "phone" => {
                        let _ = cmd::run(app, "abrir_ilhabox", serde_json::Value::Null);
                    }
                    "quit" => {
                        mouse::show_cursor();
                        let _ = work::pause_running();
                        app.exit(0)
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        show_settings(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|w, ev| {
            // Closing the settings only hides them: the agent keeps serving the phone.
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar a IlhaBox");
}
