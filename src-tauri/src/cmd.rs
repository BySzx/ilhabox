//! Every action the phone or the settings window can ask for, by name (POST /api/cmd/{name}).

use crate::{adb, agentes, audio, clima, config, lyrics, media, pc, ponto, sys, update, watch, whats, work};
use serde_json::{json, Value};
use tauri::AppHandle;

fn str_arg(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn atalho(id: &str) -> Result<Value, String> {
    let a = config::get().atalhos.into_iter().find(|a| a.id == id).ok_or("atalho não existe")?;
    match a.tipo.as_str() {
        "texto" => {
            pc::set_clipboard(&fill(&a.valor)?)?;
            if a.colar {
                pc::paste();
            }
        }
        "site" if a.valor.starts_with("https://") || a.valor.starts_with("http://") => open::that(&a.valor).map_err(|e| e.to_string())?,
        "programa" => open::that(&a.valor).map_err(|e| e.to_string())?,
        "celular" => return open_phone_app(&a.valor),
        _ => return Err("tipo de atalho inválido".into()),
    }
    Ok(Value::Null)
}

/// Phrases may carry {nome} and {empresa}, set once in the settings.
fn fill(text: &str) -> Result<String, String> {
    let c = config::get();
    let mut out = text.to_string();
    for (tag, value, label) in [("{nome}", c.nome.trim(), "seu nome"), ("{empresa}", c.empresa.trim(), "a empresa")] {
        if out.contains(tag) {
            if value.is_empty() {
                return Err(format!("Preencha {label} em Ajustes › Atalhos de suporte"));
            }
            out = out.replace(tag, value);
        }
    }
    Ok(out)
}

/// Starts an app on the phone through adb (works whatever Android lets apps see of each other).
fn open_phone_app(package: &str) -> Result<Value, String> {
    if package.is_empty() || !package.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return Err("pacote inválido".into());
    }
    let (exe, serial) = adb::current()?;
    let (ok, out) = pc::run(
        &exe.to_string_lossy(),
        &["-s", &serial, "shell", "monkey", "-p", package, "-c", "android.intent.category.LAUNCHER", "1"],
    )?;
    if ok && !out.contains("No activities found") { Ok(Value::Null) } else { Err(format!("não abriu {package}")) }
}

pub fn run(app: &AppHandle, name: &str, args: Value) -> Result<Value, String> {
    match name {
        "media" => media::control(&str_arg(&args, "action"), args.get("positionMs").and_then(Value::as_i64)).map(|_| Value::Null),
        "lyrics" => {
            let (artist, title, album) = (str_arg(&args, "artist"), str_arg(&args, "title"), str_arg(&args, "album"));
            let dur = args.get("durationS").and_then(Value::as_u64).unwrap_or(0);
            tauri::async_runtime::block_on(lyrics::lyrics(&artist, &title, &album, dur))
        }
        "work_start" => work::start(&args),
        "work_stop" | "work_finish" => work::finish(&args),
        "work_pause" => work::pause(),
        "work_resume" => work::resume(&args),
        "work_update" => work::update(&args),
        "work_add" => work::add(&args),
        "work_reopen" => work::reopen(&args),
        "work_free" => work::free(&args),
        "work_join" => work::join(&args),
        "janela_atual" => {
            let (title, url) = crate::watch::foreground();
            let ticket = url
                .as_deref()
                .and_then(crate::watch::parse_ticket_url)
                .map(|n| (n, crate::watch::foreground_subject().unwrap_or_default()))
                .or_else(|| crate::watch::parse_ticket(&title, &config::get().movidesk_palavra));
            Ok(json!({ "title": title, "url": url, "ticket": ticket }))
        }
        "sugestao_fechar" => crate::watch::dismiss(&str_arg(&args, "id")),
        "work_delete" => work::remove(&args),
        "work_sent" => work::mark_sent(&args),
        "copiar" => pc::set_clipboard(&str_arg(&args, "texto")).map(|_| Value::Null),
        "atalho" => atalho(&str_arg(&args, "id")),
        "whats_abrir" => Ok(json!(whats::focus())),
        "whats_limpar" => whats::clear(&str_arg(&args, "chat")),
        "abrir_celular_app" => open_phone_app(&str_arg(&args, "pacote")),
        "desligar_pc" => {
            let paused = work::pause_running();
            crate::diag::log(&format!("desligar pelo celular; pausado={paused:?}"));
            let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
            let exe = format!("{windir}\\System32\\shutdown.exe");
            pc::run(&exe, &["/s", "/t", "0"]).map(|_| Value::Null)
        }
        "celular_home" => {
            let (exe, serial) = adb::current()?;
            pc::run(&exe.to_string_lossy(), &["-s", &serial, "shell", "input", "keyevent", "KEYCODE_HOME"]).map(|_| Value::Null)
        }
        "abrir_ilhabox" => {
            let (exe, serial) = adb::current()?;
            adb::open_app(&exe, &serial).map(|_| Value::Null)
        }
        "config_set" => {
            let before = config::get();
            let out = config::set(args)?;
            let after = config::get();
            if (before.clima_lat, before.clima_lon) != (after.clima_lat, after.clima_lon) {
                clima::refresh();
            }
            Ok(out)
        }
        "abrir_ticket" => watch::open_ticket(&str_arg(&args, "numero")).map(|_| Value::Null),
        "mixer" => audio::mixer(),
        "print_celular" => crate::print::take(),
        "ponto_comprovantes" => crate::comprovante::open_folder(),
        "ponto_teste_print" => crate::ponto::test_proof(),
        "print_pasta" => crate::print::open_folder(),
        "agente_mensagem" => agentes::message(&str_arg(&args, "cartao"), &str_arg(&args, "texto")),
        "orquestra_abrir" => agentes::open_orquestra(),
        "claude_hooks" => Ok(serde_json::json!({ "ligado": crate::hooks::installed() })),
        "claude_hooks_ligar" => crate::hooks::install().map(|p| serde_json::json!({ "ligado": true, "arquivo": p })),
        "claude_hooks_desligar" => crate::hooks::uninstall().map(|_| serde_json::json!({ "ligado": false })),
        "orquestra_regras" => Ok(serde_json::json!({ "texto": crate::orq::rules(app), "padrao": crate::orq::default_rules() })),
        "orquestra_regras_salvar" => crate::orq::set_rules(app, &str_arg(&args, "texto")).map(|_| serde_json::json!({ "texto": crate::orq::rules(app) })),
        "mixer_set" => audio::mixer_set(&str_arg(&args, "nome"), args.get("volume").and_then(Value::as_f64), args.get("mudo").and_then(Value::as_bool)),
        "visualizador" => audio::want_visualizer(),
        "volume" => sys::set_volume(args.get("nivel").and_then(Value::as_f64), args.get("mudo").and_then(Value::as_bool)),
        "mouse_diag" => adb::mouse_diag().map(|t| json!({ "texto": t })),
        "clima_diag" => {
            use tauri::Manager;
            app.path().app_config_dir().map(|d| json!({ "texto": clima::diagnosis(&d) })).map_err(|e| e.to_string())
        }
        "ponto_salvar" => ponto::save(&str_arg(&args, "matricula"), &str_arg(&args, "senha")),
        "ponto_apagar" => ponto::forget(),
        "ponto_status" => Ok(ponto::status()),
        "bater_ponto" => ponto::punch(),
        "clima_atualizar" => {
            clima::refresh();
            Ok(Value::Null)
        }
        "clima_buscar" => clima::search(&str_arg(&args, "texto")),
        "clima_radar" => {
            let url = match str_arg(&args, "qual").as_str() {
                "simepar" => "https://www.simepar.br/simepar/radar_msc",
                "ipmet" => "http://www.ipmet.unesp.br/index2.php?menu_esq1=&abre=ipmet_html/radar/ppi.php",
                _ => return Err("radar desconhecido".into()),
            };
            open::that(url).map(|_| Value::Null).map_err(|e| e.to_string())
        }
        "abrir_painel_pc" => {
            let a = app.clone();
            app.run_on_main_thread(move || crate::show_panel(&a)).map(|_| Value::Null).map_err(|e| e.to_string())
        }
        "remoto" => Ok(crate::remoto::status()),
        "remoto_ligar" => crate::remoto::set_on(true),
        "remoto_desligar" => crate::remoto::set_on(false),
        "remoto_codigo" => crate::remoto::new_code(),
        "remoto_remover" => crate::remoto::remove(&str_arg(&args, "id")),
        "update_install" => update::install(app.clone()),
        "update_check" => update::check_now(app.clone()),
        _ => Err(format!("comando desconhecido: {name}")),
    }
}
