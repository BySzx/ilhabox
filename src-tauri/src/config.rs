//! Settings shared by the PC window and the phone: shortcuts, the Movidesk text template, the daily
//! goal and how the phone behaves on the cable. Saved in `config.json`; published on "config".

use crate::{bus, diag};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Atalho {
    pub id: String,
    pub nome: String,
    /// "texto" (copies and pastes on the PC), "site", "programa" (on the PC) or "celular" (opens an app on the phone).
    pub tipo: String,
    pub valor: String,
    /// For "texto": also press Ctrl+V in the window in front.
    pub colar: bool,
    pub cor: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Checklist {
    pub nome: String,
    pub itens: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Filled into phrases as {nome} and {empresa}.
    pub nome: String,
    pub empresa: String,
    /// "teste" gets every build, "producao" only the promoted ones.
    pub canal: String,
    /// Weather spot chosen in the settings; None = automatic (Windows location, then internet address).
    pub clima_lat: Option<f64>,
    pub clima_lon: Option<f64>,
    pub clima_nome: String,
    /// Shortcut screen layout: tile ids in order ("sys:…" for the built-in ones) and the hidden ones.
    pub atalhos_ordem: Vec<String>,
    pub atalhos_ocultos: Vec<String>,
    /// Automatic page changes on the phone that are on ("musica", "whats", "reuniao", "ticket", "noite"),
    /// and until when they are paused (ms).
    pub regras: Vec<String>,
    pub regras_pausa_ate: i64,
    pub atalhos: Vec<Atalho>,
    /// Movidesk text of one period (each period is posted separately). Fields: {atividade} {tipo} {ticket} {descricao} {periodos} {inicio} {fim} {duracao} {horas} {data}.
    pub modelo: String,
    /// Kinds of activity offered when starting a time entry; "Ticket" is the one with a number.
    pub tipos: Vec<String>,
    pub meta_min: u32,
    /// Bring the IlhaBox app to the front when the phone is plugged in.
    pub abrir_ao_conectar: bool,
    /// Open the panel in a window on the PC when the phone is away (dead battery, remote access).
    pub painel_pc: bool,
    /// Package of the EasyPac app on the phone; empty = found by name when the phone connects.
    pub easypac_pacote: String,
    pub inicio_turno: String,
    pub fim_turno: String,
    /// Side of the screens where the phone sits, for the mouse bridge: direita, esquerda, baixo, cima, desligado.
    pub mouse_lado: String,
    /// Word that marks a Movidesk window title (ticket detection).
    pub movidesk_palavra: String,
    /// Remind after this many minutes with nothing being timed during the shift (0 = off).
    pub lembrete_min: u32,
    /// Ask "still on it?" after this many minutes in one period (0 = off).
    pub lembrete_longo_min: u32,
    /// Suggest timing WhatsApp after this many minutes with it in front (0 = off).
    pub whats_min: u32,
    /// Pause on Win+L and dim the phone.
    pub pausar_ao_travar: bool,
    pub checklists: Vec<Checklist>,
    /// A pause shorter than this (bathroom, coffee) does not split the activity: continuing joins
    /// the same period.
    pub juntar_pausa_min: u32,
    /// Only gaps at least this long show up as "sem apontamento".
    pub buraco_min: u32,
}

impl Default for Config {
    fn default() -> Self {
        let at = |id: &str, nome: &str, tipo: &str, valor: &str, cor: &str| Atalho {
            id: id.into(),
            nome: nome.into(),
            tipo: tipo.into(),
            valor: valor.into(),
            colar: tipo == "texto",
            cor: cor.into(),
        };
        Self {
            nome: String::new(),
            empresa: "EasyPac".into(),
            canal: String::new(),
            clima_lat: None,
            clima_lon: None,
            clima_nome: String::new(),
            atalhos_ordem: Vec::new(),
            atalhos_ocultos: Vec::new(),
            regras: ["musica", "whats", "reuniao", "ticket", "noite"].map(String::from).to_vec(),
            regras_pausa_ate: 0,
            atalhos: vec![
                at("saudacao", "Saudação", "texto", "Olá! Tudo bem? Sou {nome}, do suporte da {empresa}. Já estou verificando o seu chamado.", "#34d399"),
                at("aguarde", "Pedir um momento", "texto", "Só um momento, por favor, que estou analisando aqui.", "#60a5fa"),
                at("print", "Pedir print", "texto", "Consegue me enviar um print da tela com a mensagem que aparece?", "#f59e0b"),
                at("encerrar", "Encerramento", "texto", "Ficou alguma dúvida? Se precisar de algo mais, é só chamar. Tenha um ótimo dia!", "#a78bfa"),
            ],
            modelo: "{inicio} às {fim} ({duracao}) · {atividade}\n{descricao}".into(),
            tipos: ["Ticket", "WhatsApp", "Reunião", "Curso", "Dúvida interna", "Outro"].map(String::from).to_vec(),
            meta_min: 8 * 60,
            abrir_ao_conectar: true,
            painel_pc: true,
            easypac_pacote: String::new(),
            inicio_turno: "08:00".into(),
            fim_turno: "18:00".into(),
            mouse_lado: "direita".into(),
            movidesk_palavra: "movidesk".into(),
            lembrete_min: 20,
            lembrete_longo_min: 120,
            whats_min: 2,
            pausar_ao_travar: true,
            juntar_pausa_min: 10,
            buraco_min: 15,
            checklists: vec![
                Checklist {
                    nome: "Erro de NF-e".into(),
                    itens: ["Certificado digital válido", "Série e numeração", "Status da SEFAZ", "Dados do destinatário"].map(String::from).to_vec(),
                },
                Checklist {
                    nome: "Sem acesso".into(),
                    itens: ["Usuário ativo", "Senha resetada", "Permissões do perfil", "Testado com o cliente"].map(String::from).to_vec(),
                },
            ],
        }
    }
}

static CFG: Mutex<Option<(PathBuf, Config)>> = Mutex::new(None);

pub fn init(dir: PathBuf) {
    let path = dir.join("config.json");
    let cfg = match fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            // Never overwrite a file we could not read: keep a copy before falling back to defaults.
            diag::log(&format!("config.json invalido ({e}); copia em config.bad.json"));
            let _ = fs::copy(&path, dir.join("config.bad.json"));
            Config::default()
        }),
        Err(_) => Config::default(),
    };
    let mut cfg = cfg;
    if cfg.canal.is_empty() {
        // The original install still has the folder of the old app id; that one is the test PC.
        let original = dir.parent().is_some_and(|p| p.join("dev.alexandre.ilhabox").is_dir());
        cfg.canal = if original { "teste" } else { "producao" }.into();
    }
    bus::send("config", &cfg, true);
    *CFG.lock() = Some((path, cfg));
}

pub fn get() -> Config {
    CFG.lock().as_ref().map(|(_, c)| c.clone()).unwrap_or_default()
}

pub fn set(v: Value) -> Result<Value, String> {
    let cfg: Config = serde_json::from_value(v).map_err(|e| format!("ajustes inválidos: {e}"))?;
    let mut g = CFG.lock();
    let (path, cur) = g.as_mut().ok_or("ajustes não carregados")?;
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?;
    fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, &*path)).map_err(|e| e.to_string())?;
    crate::mouse::set_side(&cfg.mouse_lado);
    *cur = cfg.clone();
    bus::send("config", &cfg, true);
    Ok(Value::Null)
}
