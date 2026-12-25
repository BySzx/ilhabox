//! Local MCP server so agents in the Orquestra can talk to each other (only between linked cards).

use serde_json::{json, Value};

pub const PORT: u16 = 47834;

/// What the MCP core needs from the app (faked in tests).
pub trait World {
    /// Current orquestra.json document.
    fn doc(&self) -> Value;
    /// Whether the card's terminal is idle and safe to type into.
    fn ready(&self, card: &str) -> bool;
    /// Queue `text` for delivery to `card` (delivered when ready).
    fn deliver(&self, card: &str, text: &str);
    /// Event for the canvas (orq-msg / orq-note).
    fn notify(&self, ev: &str, payload: Value);
    /// Recent terminal output of a card.
    fn tail(&self, card: &str, max: usize) -> String;
    /// The card's terminal as a person sees it (redraws collapsed), oldest line first.
    fn screen(&self, card: &str) -> Vec<String> {
        strip_ansi(&self.tail(card, 64 * 1024)).lines().map(str::to_string).collect()
    }
    /// What the card is doing, in words (trabalhando / ESPERANDO APROVAÇÃO / pronto / parado).
    fn estado(&self, _card: &str) -> String {
        String::new()
    }
    /// Messages waiting to be typed into this card.
    fn fila(&self, _card: &str) -> usize {
        0
    }
    /// Whether the Orquestra window is open (new cards appear there).
    fn canvas_open(&self) -> bool;
    /// Ends a card's process.
    fn kill(&self, card: &str);
    /// Runs a portal action (abrir, print, clicar, digitar, ler, console, fechar) on a portal card.
    /// `print` returns `{"imagem": base64 jpeg}`; the others `{"texto": ...}`.
    fn portal(&self, card: &str, acao: &str, args: &Value) -> Result<Value, String>;
}

/// How many agents one maestro may have created at the same time.
pub const MAX_CRIADOS: usize = 2;
/// How many testers one worker may have at the same time (they do not count in the maestro's limit).
pub const MAX_TESTADORES: usize = 1;

fn rpc_err(id: Value, code: i64, msg: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } })
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn tool_text(id: Value, text: impl Into<String>, error: bool) -> Value {
    ok(id, json!({ "content": [{ "type": "text", "text": text.into() }], "isError": error }))
}

fn tools() -> Value {
    json!([
        { "name": "listar_agentes", "description": "Lista os agentes do canvas da Orquestra (nome, papel, tipo) e diz com quais você está ligado. Só dá para conversar com agentes ligados a você.",
          "inputSchema": { "type": "object", "properties": {} } },
        { "name": "enviar_mensagem", "description": "Manda uma mensagem para outro agente ligado a você no canvas. A mensagem é entregue quando o agente estiver livre (nunca no meio de um trabalho ou de um pedido de aprovação). Use para delegar tarefas ou responder.",
          "inputSchema": { "type": "object", "properties": { "para": { "type": "string", "description": "Nome do agente" }, "texto": { "type": "string" } }, "required": ["para", "texto"] } },
        { "name": "ler_saida", "description": "Lê as últimas linhas do terminal de um agente ligado a você.",
          "inputSchema": { "type": "object", "properties": { "agente": { "type": "string" }, "linhas": { "type": "integer", "minimum": 1, "maximum": 400 } }, "required": ["agente"] } },
        { "name": "escrever_nota", "description": "Cola uma nota adesiva no canvas, ao lado do seu cartão (progresso, resumo, decisão) para o usuário ver.",
          "inputSchema": { "type": "object", "properties": { "texto": { "type": "string" } }, "required": ["texto"] } },
        { "name": "criar_agente", "description": "Cria um novo agente Claude Code no canvas, já ligado a você, rodando com o MODELO e o ESFORÇO que você escolher, e manda a tarefa para ele como primeira mensagem. O MAESTRO cria até 4 trabalhadores. Um TRABALHADOR cria 1 TESTADOR, que responde só a ele e trabalha só com testes. Testadores não criam ninguém. Modelos: opus (mais forte), sonnet (equilibrado), haiku (rápido e barato), fable. Esforço: low, medium, high, xhigh, max. Remova os que terminaram.",
          "inputSchema": { "type": "object", "properties": {
              "nome": { "type": "string", "description": "Nome curto e único, ex.: Front, Testes, Docs" },
              "pasta": { "type": "string", "description": "Pasta do projeto (vazio = a sua pasta)" },
              "modelo": { "type": "string", "enum": ["opus", "sonnet", "haiku", "fable"] },
              "esforco": { "type": "string", "enum": ["low", "medium", "high", "xhigh", "max"] },
              "tarefa": { "type": "string", "description": "O que ele deve fazer, com critério de pronto" },
              "permitir": { "type": "array", "items": { "type": "string" }, "description": "Servidores MCP que ele pode usar SEM pedir aprovação ao usuário a cada chamada, ex.: [\"mcp__roblox-studio\"]. Só servidores MCP inteiros (nunca Bash/Edit). Sem isso, cada chamada a outra ferramenta MCP pede aprovação e o agente pode ficar parado esperando." },
              "modo": { "type": "string", "enum": ["normal", "auto", "planejar"], "description": "Modo de permissão. normal (padrão): edita arquivos sozinho e pede aprovação ao usuário para comandos. auto: o próprio Claude aprova o que for seguro, quase nunca para esperando (use em tarefa de confiança, na pasta do projeto). planejar: só lê e planeja, não altera nada. Um trabalhador não cria testador mais livre que ele mesmo." } },
            "required": ["nome", "modelo", "esforco", "tarefa"] } },
        { "name": "remover_agente", "description": "Encerra e apaga do canvas um agente que VOCÊ criou e cuja tarefa já terminou (confira o resultado antes). O testador dele sai junto.",
          "inputSchema": { "type": "object", "properties": { "nome": { "type": "string" } }, "required": ["nome"] } },
        { "name": "portal_abrir", "description": "Abre um site no PORTAL (navegador dentro do canvas) ligado a você. O usuário vê a tela ao vivo no cartão do portal. dispositivo: desktop, iphone ou galaxy (modo celular do navegador, com toque) ou android (Android de verdade: no Android, clicar aceita o texto visível ou x,y em pixels da tela; veja com portal_ler). Ex.: url \"localhost:3000\".",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string", "description": "Nome do cartão do portal (opcional se só um estiver ligado a você)" }, "url": { "type": "string" }, "dispositivo": { "type": "string", "enum": ["desktop", "iphone", "galaxy", "android"] } }, "required": ["url"] } },
        { "name": "portal_print", "description": "Tira um print da página aberta no portal.",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" } } } },
        { "name": "portal_clicar", "description": "Clica num elemento da página do portal (seletor CSS, ex.: \"#entrar\" ou \"button[type=submit]\") ou num ponto x,y da página. No modo celular vira toque.",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" }, "seletor": { "type": "string" }, "x": { "type": "number" }, "y": { "type": "number" } } } },
        { "name": "portal_digitar", "description": "Digita texto no campo que está com foco no portal (clique no campo antes). enter=true aperta Enter no fim.",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" }, "texto": { "type": "string" }, "enter": { "type": "boolean" } }, "required": ["texto"] } },
        { "name": "portal_ler", "description": "Lê o título, o endereço e o texto visível da página do portal.",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" } } } },
        { "name": "portal_console", "description": "Mostra os últimos erros e avisos do console da página do portal.",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" } } } },
        { "name": "portal_fechar", "description": "Fecha o navegador do portal (o cartão continua no canvas).",
          "inputSchema": { "type": "object", "properties": { "portal": { "type": "string" } } } }
    ])
}

struct Doc {
    cards: Vec<Value>,
    links: Vec<(String, String)>,
}

impl Doc {
    fn from(v: Value) -> Self {
        let cards = v["cards"].as_array().cloned().unwrap_or_default();
        let links = v["links"]
            .as_array()
            .map(|l| l.iter().filter_map(|x| Some((x["a"].as_str()?.to_string(), x["b"].as_str()?.to_string()))).collect())
            .unwrap_or_default();
        Doc { cards, links }
    }
    /// By id, or by name when exactly one card has it (see `card_unique` for the ambiguous case).
    fn card(&self, key: &str) -> Option<&Value> {
        self.card_unique(key).ok().flatten()
    }
    /// Ok(None) = no such card; Err = more than one card with that name (the message lists them).
    fn card_unique(&self, key: &str) -> Result<Option<&Value>, String> {
        if let Some(c) = self.cards.iter().find(|c| c["id"].as_str() == Some(key.trim())) {
            return Ok(Some(c));
        }
        let k = key.trim().to_lowercase();
        let same: Vec<&Value> = self.cards.iter().filter(|c| c["name"].as_str().map(|n| n.trim().to_lowercase()).as_deref() == Some(k.as_str())).collect();
        match same.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one)),
            many => Err(format!(
                "Há mais de um cartão chamado \"{}\" ({} no canvas). Peça ao usuário para renomear um deles.",
                key.trim(),
                many.len()
            )),
        }
    }
    fn linked(&self, a: &str, b: &str) -> bool {
        self.links.iter().any(|(x, y)| (x == a && y == b) || (x == b && y == a))
    }
    fn name(&self, id: &str) -> String {
        self.card(id).and_then(|c| c["name"].as_str()).unwrap_or(id).to_string()
    }
}

/// One line, no control characters at all (ESC, Ctrl+U, Ctrl+C, DEL…): the text is pasted into a terminal.
fn one_line(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

const NOT_A_CARD: &str = "Este terminal não é um cartão da Orquestra, então não pode usar esta ferramenta.";

fn call_tool(id: Value, name: &str, args: &Value, from: Option<&str>, w: &dyn World) -> Value {
    let doc = Doc::from(w.doc());
    // `from` is a verified card id (token checked by the server); names are never trusted
    let me = from.and_then(|f| doc.cards.iter().find(|c| c["id"].as_str() == Some(f))).and_then(|c| c["id"].as_str()).map(str::to_string);
    match name {
        "listar_agentes" => {
            let mut lines = Vec::new();
            for c in &doc.cards {
                let cid = c["id"].as_str().unwrap_or_default();
                if Some(cid) == me.as_deref() || c["kind"] == "externo" || c["kind"] == "nota" {
                    continue;
                }
                let ligado = me.as_deref().is_some_and(|m| doc.linked(m, cid));
                let mut extra = String::new();
                if c["kind"] != "portal" {
                    let e = w.estado(cid);
                    if !e.is_empty() {
                        extra.push_str(&format!(" · {e}"));
                    }
                    match w.fila(cid) {
                        0 => {}
                        1 => extra.push_str(" · 1 mensagem na fila"),
                        n => extra.push_str(&format!(" · {n} mensagens na fila")),
                    }
                }
                lines.push(format!(
                    "- {} ({}, {}){}{}",
                    c["name"].as_str().unwrap_or(cid),
                    c["role"].as_str().unwrap_or("trabalhador"),
                    c["kind"].as_str().unwrap_or("?"),
                    if ligado { " — ligado a você" } else { " — não ligado" },
                    extra
                ));
            }
            let head = match &me {
                Some(m) => format!("Você é \"{}\" na Orquestra.", doc.name(m)),
                None => "Você não é um cartão da Orquestra.".into(),
            };
            let body = if lines.is_empty() { "(nenhum outro agente)".to_string() } else { lines.join("\n") };
            tool_text(id, format!("{head}\nAgentes:\n{body}"), false)
        }
        "enviar_mensagem" => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let para = args["para"].as_str().unwrap_or_default();
            let texto = one_line(args["texto"].as_str().unwrap_or_default());
            let dest = match doc.card_unique(para) {
                Ok(Some(d)) => d,
                Ok(None) => return tool_text(id, format!("Não existe agente chamado \"{para}\". Use listar_agentes."), true),
                Err(e) => return tool_text(id, e, true),
            };
            let did = dest["id"].as_str().unwrap_or_default().to_string();
            if !doc.linked(&me, &did) {
                return tool_text(id, format!("Você não está ligado a \"{}\". Peça ao usuário para ligar os dois cartões no canvas.", doc.name(&did)), true);
            }
            // CMD/PowerShell cards may be running a Claude typed by hand; the outbox only types into
            // a terminal showing Claude's idle prompt, so a bare shell never receives anything
            if !matches!(dest["kind"].as_str(), Some("claude" | "cmd" | "powershell")) {
                return tool_text(id, format!("\"{}\" não é um agente; só terminais com Claude recebem mensagens.", doc.name(&did)), true);
            }
            if texto.is_empty() {
                return tool_text(id, "A mensagem está vazia.", true);
            }
            let ready = w.ready(&did);
            w.deliver(&did, &format!("[Orquestra · mensagem de {}] {texto}", doc.name(&me)));
            w.notify("orq-msg", json!({ "from": me, "to": did, "texto": texto, "fila": !ready }));
            let st = if ready { "entregue agora" } else { "na fila: será entregue quando o agente estiver livre" };
            tool_text(id, format!("Mensagem para {} {st}.", doc.name(&did)), false)
        }
        "ler_saida" => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let ag = args["agente"].as_str().unwrap_or_default();
            let dest = match doc.card_unique(ag) {
                Ok(Some(d)) => d,
                Ok(None) => return tool_text(id, format!("Não existe agente chamado \"{ag}\"."), true),
                Err(e) => return tool_text(id, e, true),
            };
            let did = dest["id"].as_str().unwrap_or_default();
            if !doc.linked(&me, did) {
                return tool_text(id, format!("Você não está ligado a \"{}\".", doc.name(did)), true);
            }
            let n = args["linhas"].as_u64().unwrap_or(60).clamp(1, 400) as usize;
            let lines = w.screen(did);
            if lines.is_empty() {
                return tool_text(id, format!("O terminal de \"{}\" está vazio (ou o processo não está rodando).", doc.name(did)), false);
            }
            tool_text(id, lines[lines.len().saturating_sub(n)..].join("\n"), false)
        }
        "escrever_nota" => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let t = args["texto"].as_str().unwrap_or_default().trim().to_string();
            if t.is_empty() {
                return tool_text(id, "A nota está vazia.", true);
            }
            w.notify("orq-note", json!({ "from": me, "texto": t }));
            tool_text(id, "Nota colada no canvas.", false)
        }
        "criar_agente" => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let mine = doc.cards.iter().find(|c| c["id"] == me.as_str()).cloned().unwrap_or_default();
            // maestro → workers (up to 4); worker → one tester that answers only to it; tester → nobody
            let (papel, limite) = match mine["role"].as_str() {
                Some("maestro") => ("trabalhador", MAX_CRIADOS),
                Some("testador") => return tool_text(id, "Testadores não criam agentes.", true),
                _ => ("testador", MAX_TESTADORES),
            };
            if !w.canvas_open() {
                return tool_text(id, "A janela da Orquestra está fechada; peça ao usuário para abrir o canvas (os agentes aparecem lá).", true);
            }
            let nome = one_line(args["nome"].as_str().unwrap_or_default());
            let nome: String = nome.chars().filter(|c| !"&|<>^%\"".contains(*c)).take(40).collect();
            let modelo = args["modelo"].as_str().unwrap_or_default().trim().to_lowercase();
            let esforco = args["esforco"].as_str().unwrap_or_default().trim().to_lowercase();
            let tarefa = one_line(args["tarefa"].as_str().unwrap_or_default());
            if nome.is_empty() || tarefa.is_empty() {
                return tool_text(id, "Informe nome e tarefa.", true);
            }
            if !crate::orq::valid_model(&modelo) {
                return tool_text(id, format!("Modelo inválido: {modelo}. Use opus, sonnet, haiku ou fable."), true);
            }
            if !crate::orq::valid_effort(&esforco) {
                return tool_text(id, format!("Esforço inválido: {esforco}. Use low, medium, high, xhigh ou max."), true);
            }
            if doc.card(&nome).is_some() {
                return tool_text(id, format!("Já existe um agente chamado \"{nome}\". Escolha outro nome."), true);
            }
            // MCP servers it may use without asking the user each time (only whole servers, never Bash/Edit)
            let permitir: Vec<String> = args["permitir"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if let Some(bad) = permitir.iter().find(|t| !crate::orq::valid_allow(t)) {
                return tool_text(id, format!("Permissão inválida: {bad}. Em \"permitir\" só vão servidores MCP inteiros, ex.: mcp__roblox-studio (nada de Bash/Edit)."), true);
            }
            if permitir.len() > 8 {
                return tool_text(id, "No máximo 8 servidores em \"permitir\".", true);
            }
            let modo = args["modo"].as_str().unwrap_or("normal").trim().to_lowercase();
            let modo = if modo.is_empty() { "normal".to_string() } else { modo };
            if let Err(e) = crate::orq::perm_mode(Some(&modo)) {
                return tool_text(id, format!("{e}."), true);
            }
            // only the maestro (started by the user) picks freely; a worker never hands its tester more freedom than it has
            let meu_modo = mine["mode"].as_str().unwrap_or("normal");
            if papel == "testador" && crate::orq::mode_rank(&modo) > crate::orq::mode_rank(meu_modo) {
                return tool_text(id, format!("Você roda no modo {meu_modo} e não pode criar um testador no modo {modo}, que é mais livre. Use {meu_modo} ou menos."), true);
            }
            let criados = doc.cards.iter().filter(|c| c["owner"] == me.as_str()).count();
            if criados >= limite {
                let m = if papel == "testador" {
                    format!("Você já tem {MAX_TESTADORES} testador. Remova o atual (remover_agente) antes de criar outro.")
                } else {
                    format!("Você chegou ao limite de {MAX_CRIADOS} agentes criados. Remova um que já terminou (remover_agente) antes de criar outro.")
                };
                return tool_text(id, m, true);
            }
            let pasta = args["pasta"].as_str().map(str::trim).filter(|p| !p.is_empty()).map(str::to_string)
                .unwrap_or_else(|| mine["cwd"].as_str().unwrap_or_default().to_string());
            let nid = uuid::Uuid::new_v4().to_string();
            w.notify("orq-create", json!({ "id": nid, "name": nome, "cwd": pasta, "model": modelo, "effort": esforco, "owner": me, "role": papel, "allow": permitir, "mode": modo }));
            let quem = doc.name(&me);
            let arq = nome.to_lowercase().replace(' ', "-");
            let msg = if papel == "testador" {
                format!(
                    "[Orquestra · mensagem de {quem}] Você é o TESTADOR de {quem}, criado com o modelo {modelo} e esforço {esforco}. Você responde só a {quem} e trabalha só com testes: rodar, escrever e consertar testes; não altere o código do produto. Sua tarefa: {tarefa} — Registre o resultado em .orquestra/tarefa-{arq}.md e, ao terminar, avise {quem} com enviar_mensagem (resumo curto, com o comando e o resultado dos testes)."
                )
            } else {
                format!(
                    "[Orquestra · mensagem de {quem}] Você foi criado pelo Maestro com o modelo {modelo} e esforço {esforco}. Sua tarefa: {tarefa} — Registre o andamento e o resultado em .orquestra/tarefa-{arq}.md e, ao terminar, avise o Maestro com enviar_mensagem (resumo curto)."
                )
            };
            w.deliver(&nid, &msg);
            let extra = if permitir.is_empty() { String::new() } else { format!(" Pode usar sem pedir: {}.", permitir.join(", ")) };
            tool_text(id, format!("Agente {nome} criado ({modelo}, esforço {esforco}, modo {modo}) e ligado a você.{extra} A tarefa vai ser entregue assim que ele abrir. Confira em 1 a 2 minutos com listar_agentes se ele começou a trabalhar."), false)
        }
        "remover_agente" => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let nome = args["nome"].as_str().unwrap_or_default();
            let Some(c) = doc.card(nome) else { return tool_text(id, format!("Não existe agente chamado \"{nome}\"."), true) };
            if c["owner"] != me.as_str() {
                return tool_text(id, format!("\"{}\" não foi criado por você; só o usuário pode removê-lo.", doc.name(nome)), true);
            }
            let cid = c["id"].as_str().unwrap_or_default().to_string();
            // its tester (if any) goes with it: nobody is left answering to a removed agent
            for t in doc.cards.iter().filter(|t| t["owner"] == cid.as_str()) {
                let tid = t["id"].as_str().unwrap_or_default();
                w.kill(tid);
                w.notify("orq-remove", json!({ "id": tid }));
            }
            w.kill(&cid);
            w.notify("orq-remove", json!({ "id": cid }));
            tool_text(id, format!("Agente {} encerrado e removido do canvas.", doc.name(&cid)), false)
        }
        n if n.starts_with("portal_") => {
            let Some(me) = me else { return tool_text(id, NOT_A_CARD, true) };
            let acao = &n["portal_".len()..];
            if !["abrir", "print", "clicar", "digitar", "ler", "console", "fechar"].contains(&acao) {
                return rpc_err(id, -32602, &format!("ferramenta desconhecida: {n}"));
            }
            let mine: Vec<&Value> = doc.cards.iter().filter(|c| c["kind"] == "portal" && doc.linked(&me, c["id"].as_str().unwrap_or_default())).collect();
            let pid = match args["portal"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                Some(nome) => match doc.card(nome) {
                    Some(c) if c["kind"] == "portal" => {
                        let cid = c["id"].as_str().unwrap_or_default();
                        if !doc.linked(&me, cid) {
                            return tool_text(id, format!("O portal \"{}\" não está ligado a você. Peça ao usuário para ligar os dois cartões no canvas (ligue pelo ●).", doc.name(cid)), true);
                        }
                        cid.to_string()
                    }
                    _ => return tool_text(id, format!("Não existe portal chamado \"{nome}\"."), true),
                },
                None => match mine.as_slice() {
                    [] => return tool_text(id, "Nenhum portal está ligado a você. Peça ao usuário para criar um (+ Portal na Banda) e ligue-o ao seu cartão pelo ●.", true),
                    [one] => one["id"].as_str().unwrap_or_default().to_string(),
                    many => {
                        let nomes: Vec<&str> = many.iter().filter_map(|c| c["name"].as_str()).collect();
                        return tool_text(id, format!("Há mais de um portal ligado a você ({}). Diga qual em \"portal\".", nomes.join(", ")), true);
                    }
                },
            };
            match w.portal(&pid, acao, args) {
                Ok(v) => {
                    let resumo = match acao {
                        "abrir" => format!("abriu {}", args["url"].as_str().unwrap_or("")),
                        "clicar" => format!("clicou em {}", args["seletor"].as_str().map(str::to_string).unwrap_or_else(|| format!("{},{}", args["x"], args["y"]))),
                        "digitar" => "digitou um texto".to_string(),
                        other => other.to_string(),
                    };
                    w.notify("orq-msg", json!({ "from": me, "to": pid, "texto": resumo, "fila": false }));
                    match v["imagem"].as_str() {
                        Some(img) => ok(id, json!({ "content": [{ "type": "image", "data": img, "mimeType": v["mime"].as_str().unwrap_or("image/jpeg") }], "isError": false })),
                        None => tool_text(id, v["texto"].as_str().map(str::to_string).unwrap_or_else(|| v.to_string()), false),
                    }
                }
                Err(e) => tool_text(id, e, true),
            }
        }
        other => rpc_err(id, -32602, &format!("ferramenta desconhecida: {other}")),
    }
}

/// Handles one JSON-RPC message. `None` for notifications (no response body).
pub fn handle_rpc(req: &Value, from: Option<&str>, w: &dyn World) -> Option<Value> {
    let Some(obj) = req.as_object() else { return Some(rpc_err(Value::Null, -32600, "requisição inválida")) };
    let method = obj.get("method").and_then(Value::as_str).unwrap_or_default();
    let id = obj.get("id").cloned()?; // no id = notification
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    // a Claude typed by hand gets no --append-system-prompt: the server tells it who it is
    let me = from.and_then(|f| {
        let doc = Doc::from(w.doc());
        let c = doc.card(f)?.clone();
        (c["id"].as_str() == Some(f)).then(|| (c["name"].as_str().unwrap_or("Agente").to_string(), c["role"].as_str().unwrap_or("trabalhador").to_string()))
    });
    Some(match method {
        "initialize" => ok(
            id,
            json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ilha-orquestra", "version": "1.0.0" },
                "instructions": match &me {
                    Some((name, role)) => intro(name, role),
                    None => "Este Claude não está num cartão da Orquestra da Ilha; não há ferramentas da Orquestra aqui.".to_string(),
                }
            }),
        ),
        "ping" => ok(id, json!({})),
        // outside a card (the user-level entry reaches every Claude) there is nothing to offer
        "tools/list" => ok(id, json!({ "tools": if me.is_some() { tools() } else { json!([]) } })),
        "tools/call" => call_tool(id, params["name"].as_str().unwrap_or_default(), &params["arguments"], from, w),
        "" => rpc_err(id, -32600, "requisição inválida"),
        _ => rpc_err(id, -32601, "método não suportado"),
    })
}

// ---------------------------------------------------------------- app wiring

/// Per-card secret (memory only). Without it, any local program or web page could pose as a card.
static TOKENS: parking_lot::Mutex<Option<std::collections::HashMap<String, String>>> = parking_lot::Mutex::new(None);

/// New random token for `card` (replaces the previous one).
pub fn new_token(card: &str) -> String {
    let t = uuid::Uuid::new_v4().simple().to_string();
    TOKENS.lock().get_or_insert_with(Default::default).insert(card.to_string(), t.clone());
    t
}

/// The card id, only when its token matches.
fn verify(tokens: &std::collections::HashMap<String, String>, from: Option<&str>, k: Option<&str>) -> Option<String> {
    let (f, k) = (from?, k?);
    (tokens.get(f).map(String::as_str) == Some(k)).then(|| f.to_string())
}

/// The card id inside an Orquestra address (`…/mcp?from=<card>&k=<secret>`), only when the secret matches.
pub fn card_of_url(url: &str) -> Option<String> {
    let t = TOKENS.lock();
    verify(t.as_ref()?, query(url, "from").as_deref(), query(url, "k").as_deref())
}

/// When a queued message may be typed into a card. Claude Code's own hooks are the source of truth
/// ("pronto" = idle, no dialog); the screen is only a fallback before the first hook arrives
/// (newer Claude Code no longer prints the "for shortcuts" footer, so it can't be the main signal).
/// `stale_busy`: the phase has said "ocupado" for minutes (the user pressed Esc, no Stop came). Then the
/// screen decides — but a permission dialog ("esperando") is never typed into.
fn ready_by(card_phase: Option<&str>, session_phase: Option<&str>, stale_busy: bool, screen_idle: impl FnOnce() -> bool) -> bool {
    match card_phase.or(session_phase) {
        Some("pronto") => true,
        Some("ocupado") if stale_busy => screen_idle(),
        Some(_) => false,
        None => screen_idle(),
    }
}

/// An "ocupado" older than this, with Claude's idle prompt on screen, counts as idle.
pub const STALE_BUSY: Duration = Duration::from_secs(120);
/// A queued message older than this is dropped (shown as "perdida" in the Conversa).
pub const MSG_TTL: Duration = Duration::from_secs(30 * 60);
/// At most this many queued messages; the oldest goes when a new one arrives.
pub const MAX_QUEUE: usize = 50;

fn expired(queued: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(queued) > MSG_TTL
}

/// Terminal output for an agent to read: no colors, cursor moves, titles or other control codes.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => match it.peek() {
                Some('[') => {
                    it.next();
                    for d in it.by_ref() {
                        if ('@'..='~').contains(&d) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    it.next();
                    while let Some(d) = it.next() {
                        if d == '\x07' || (d == '\x1b' && it.peek() == Some(&'\\')) {
                            if d == '\x1b' {
                                it.next();
                            }
                            break;
                        }
                    }
                }
                _ => {
                    it.next();
                }
            },
            '\r' => {}
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn query(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    let pre = format!("{key}=");
    q.split('&').find_map(|kv| kv.strip_prefix(pre.as_str())).map(str::to_string).filter(|s| !s.is_empty())
}

/// The card's own Orquestra address (id + secret). Also exported to every card terminal as
/// `ILHA_ORQ_URL`, so a Claude typed by hand in a CMD/PowerShell card connects through the
/// user-level MCP entry `"url": "${ILHA_ORQ_URL:-http://127.0.0.1:47834/mcp}"`.
pub fn card_url(card: &str, token: &str) -> String {
    format!("http://127.0.0.1:{PORT}/mcp?from={card}&k={token}")
}

/// MCP client config written per card and passed to `claude --mcp-config`.
pub fn client_config(card: &str, token: &str) -> Value {
    json!({ "mcpServers": { "orquestra": { "type": "http", "url": card_url(card, token) } } })
}

/// Appended to Claude's system prompt so each agent knows its place in the band.
pub fn intro(name: &str, role: &str) -> String {
    // may pass through `cmd.exe /c` (npm shim): no quotes or shell metacharacters
    let name: String = name.chars().filter(|c| !"&|<>^%\"".contains(*c) && !c.is_control()).collect();
    let name = name.trim();
    let papel = if role == "maestro" {
        "o MAESTRO: você coordena. ANTES DE TUDO leia .orquestra/regras.md e siga essas regras para escolher modelo, esforço e quantos agentes criar. Primeiro entenda o pedido e divida em tarefas independentes; anote o plano e o andamento em .orquestra/plano.md. Você pode CRIAR trabalhadores com criar_agente escolhendo o modelo e o esforço de cada um, delegar com enviar_mensagem, acompanhar com ler_saida e pelos arquivos em .orquestra/, e REMOVER com remover_agente os que terminaram"
    } else if role == "testador" {
        "um TESTADOR: você responde só a quem te criou e trabalha só com testes (rodar, escrever e consertar testes, sem alterar o código do produto). Ao terminar, avise quem te criou com enviar_mensagem (resumo curto, com o comando e o resultado dos testes). Você não cria agentes"
    } else {
        "um TRABALHADOR: faça as tarefas que receber e, ao terminar, avise quem pediu com enviar_mensagem (um resumo curto). Se precisar, crie 1 testador com criar_agente (escolha o modelo e o esforço) para rodar e escrever testes, e remova-o com remover_agente quando terminar"
    };
    format!(
        "Você é {name} na Orquestra da IlhaBox, um canvas onde vários agentes trabalham juntos. Você é {papel}. \
         Ferramentas da Orquestra: listar_agentes, enviar_mensagem, ler_saida, escrever_nota (nota adesiva no canvas para o usuário). \
         Mensagens de outros agentes chegam como [Orquestra · mensagem de X] seguidas do texto. Responda em português do Brasil."
    )
}

use crate::pty::Ptys;

/// Types a line into a card right away, not queued (whip, answers from the "Esperando você" box,
/// "Digitar" on the phone): bracketed paste, a pause, then Enter. A fast "\r" right after the text
/// is swallowed as part of the paste.
pub fn digitar(app: &AppHandle, card: &str, text: &str) -> Result<(), String> {
    let p = app.state::<Ptys>();
    if !p.alive(card) {
        return Err("Esse agente não está rodando.".into());
    }
    p.write(card, format!("\x1b[200~{}\x1b[201~", one_line(text)).as_bytes())?;
    let (app, card) = (app.clone(), card.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        let _ = app.state::<Ptys>().write(&card, b"\r");
    });
    Ok(())
}

/// A message the user typed on the phone, queued like any agent message.
pub fn from_user(app: &AppHandle, card: &str, text: &str) -> Result<(), String> {
    let w = AppWorld(app.clone());
    let doc = w.doc();
    let c = doc["cards"].as_array().and_then(|l| l.iter().find(|c| c["id"] == card)).ok_or("Esse agente não está na Orquestra.")?;
    if !matches!(c["kind"].as_str(), Some("claude" | "cmd" | "powershell")) {
        return Err("Só terminais com Claude recebem mensagens.".into());
    }
    let texto = one_line(text);
    let ready = w.ready(card);
    w.deliver(card, &format!("[Orquestra · mensagem do usuário pelo celular] {texto}"));
    w.notify("orq-msg", json!({ "from": "celular", "to": card, "texto": texto, "fila": !ready }));
    Ok(())
}
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

static OUTBOX: Mutex<VecDeque<(String, String, std::time::Instant)>> = Mutex::new(VecDeque::new());
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Cards whose first message is queued before their terminal exists (created by criar_agente).
static STARTING: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());

/// Messages still waiting to be typed into `card`.
pub fn queued(card: &str) -> usize {
    OUTBOX.lock().iter().filter(|(c, _, _)| c == card).count()
}

/// Tells the canvas how many messages wait for `card` (shown on the card).
fn emit_fila(app: &AppHandle, card: &str) {
    let _ = app.emit("orq-fila", json!({ "card": card, "n": queued(card) }));
}

/// The user cancelled a card's queued messages (e.g. it is stuck on a permission prompt).
#[tauri::command]
pub fn orq_fila_limpar(app: AppHandle, card: String) -> usize {
    let n = {
        let mut q = OUTBOX.lock();
        let before = q.len();
        q.retain(|(c, _, _)| c != &card);
        before - q.len()
    };
    for _ in 0..n {
        let _ = app.emit("orq-msg-status", json!({ "to": card, "status": "cancelada" }));
    }
    emit_fila(&app, &card);
    n
}

/// A card created by another agent stopped on an approval prompt: tell its creator (it may be waiting
/// for a reply that won't come), so it can ask the user or recreate it with `permitir`.
pub fn on_waiting(w: &impl World, card: &str, message: &str) {
    let d = w.doc();
    let cards = d["cards"].as_array().cloned().unwrap_or_default();
    let Some(c) = cards.iter().find(|c| c["id"] == card) else { return };
    let Some(owner) = c["owner"].as_str().filter(|o| !o.is_empty()) else { return };
    let name = c["name"].as_str().unwrap_or("Agente");
    let msg = one_line(message);
    let texto = format!(
        "[Orquestra · aviso] O agente {name} parou esperando o usuário aprovar algo no cartão dele ({msg}). Enquanto isso ele não lê mensagens. Peça ao usuário para aprovar no cartão de {name}; se for uma ferramenta MCP que ele vai usar muitas vezes, remova-o e crie de novo com \"permitir\" (ex.: [\"mcp__roblox-studio\"])."
    );
    w.deliver(owner, &texto);
    w.notify("orq-msg", json!({ "from": card, "to": owner, "texto": "parou esperando aprovação do usuário", "fila": false }));
}

pub fn card_waiting(app: &AppHandle, card: &str, message: &str) {
    on_waiting(&AppWorld(app.clone()), card, message);
}

fn starting(card: &str) -> bool {
    let mut s = STARTING.lock();
    s.retain(|(_, t)| t.elapsed() < Duration::from_secs(180));
    s.iter().any(|(c, _)| c == card)
}

/// orquestra.json read once per change (by modification time), not on every readiness check.
static DOC_CACHE: Mutex<Option<(std::time::SystemTime, Value)>> = Mutex::new(None);

struct AppWorld(AppHandle);

impl AppWorld {
    fn session_of(&self, card: &str) -> Option<String> {
        let d = self.doc();
        d["cards"].as_array()?.iter().find(|c| c["id"] == card)?["session"].as_str().map(str::to_string)
    }
}

impl World for AppWorld {
    fn doc(&self) -> Value {
        let Ok(d) = self.0.path().app_config_dir() else { return json!({}) };
        let f = d.join("orquestra.json");
        let mtime = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
        let mut c = DOC_CACHE.lock();
        if let (Some(m), Some((cm, v))) = (mtime, c.as_ref()) {
            if *cm == m {
                return v.clone();
            }
        }
        let v = crate::orq::load_doc(&f);
        if let Some(m) = mtime {
            *c = Some((m, v.clone()));
        }
        v
    }
    fn ready(&self, card: &str) -> bool {
        let p = self.0.state::<Ptys>();
        if !p.alive(card) {
            return false;
        }
        let session = self.session_of(card).and_then(|s| crate::hooks::phase(&s));
        let stale = crate::hooks::phase_age(card, self.session_of(card).as_deref()).is_some_and(|a| a > STALE_BUSY);
        ready_by(crate::hooks::card_phase(card), session, stale, || idle_prompt(&p.tail(card, 4096)))
    }
    fn deliver(&self, card: &str, text: &str) {
        if !self.0.state::<Ptys>().alive(card) {
            STARTING.lock().push((card.to_string(), std::time::Instant::now()));
        }
        {
            let mut q = OUTBOX.lock();
            while q.len() >= MAX_QUEUE {
                if let Some((old, _, _)) = q.pop_front() {
                    let _ = self.0.emit("orq-msg-status", json!({ "to": old, "status": "perdida" }));
                }
            }
            q.push_back((card.to_string(), text.to_string(), std::time::Instant::now()));
        }
        emit_fila(&self.0, card);
        if !RUNNING.swap(true, Ordering::SeqCst) {
            let app = self.0.clone();
            let _ = std::thread::Builder::new().name("orq-outbox".into()).spawn(move || {
                // a panic inside must not leave RUNNING stuck at true (the queue would never move again)
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pump(app)));
                if r.is_err() {
                    RUNNING.store(false, Ordering::SeqCst);
                }
            });
        }
    }
    fn notify(&self, ev: &str, payload: Value) {
        let _ = self.0.emit(ev, payload);
    }
    fn tail(&self, card: &str, max: usize) -> String {
        self.0.state::<Ptys>().tail(card, max)
    }
    fn screen(&self, card: &str) -> Vec<String> {
        self.0.state::<Ptys>().screen(card)
    }
    fn estado(&self, card: &str) -> String {
        if !self.0.state::<Ptys>().alive(card) {
            return "parado (terminal fechado)".into();
        }
        let session = self.session_of(card).and_then(|s| crate::hooks::phase(&s));
        match crate::hooks::card_phase(card).or(session) {
            Some("ocupado") => "trabalhando".into(),
            Some("esperando") => "ESPERANDO APROVAÇÃO do usuário".into(),
            Some("pronto") => "pronto, esperando ordens".into(),
            _ => "rodando".into(),
        }
    }
    fn fila(&self, card: &str) -> usize {
        queued(card)
    }
    fn canvas_open(&self) -> bool {
        self.0.get_webview_window("orquestra").is_some()
    }
    fn kill(&self, card: &str) {
        self.0.state::<Ptys>().kill(card);
    }
    fn portal(&self, card: &str, acao: &str, args: &Value) -> Result<Value, String> {
        crate::portal::agent_action(&self.0, card, acao, args)
    }
}

/// Claude's idle input footer was drawn after any confirmation dialog (trust folder, permission prompt).
fn idle_prompt(tail: &str) -> bool {
    let idle = ["for shortcuts", "shift+tab to cycle"].iter().filter_map(|m| tail.rfind(m)).max();
    let dialog = ["Enter to confirm", "Esc to cancel", "Do you want to", "esc to interrupt"].iter().filter_map(|m| tail.rfind(m)).max();
    match (idle, dialog) {
        (Some(i), Some(d)) => i > d,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Delivers queued messages one at a time, only into idle terminals. Stops when the queue is empty.
fn pump(app: AppHandle) {
    let w = AppWorld(app.clone());
    loop {
        let next = {
            let mut q = OUTBOX.lock();
            if q.is_empty() {
                RUNNING.store(false, Ordering::SeqCst);
                return;
            }
            let now = std::time::Instant::now();
            while let Some(i) = q.iter().position(|(_, _, t)| expired(*t, now)) {
                if let Some((c, _, _)) = q.remove(i) {
                    let _ = app.emit("orq-msg-status", json!({ "to": c, "status": "perdida" }));
                    let _ = app.emit("orq-fila", json!({ "card": c, "n": q.iter().filter(|(x, _, _)| *x == c).count() }));
                }
            }
            let pos = q.iter().position(|(c, _, _)| w.ready(c) || (!app.state::<Ptys>().alive(c) && !starting(c)));
            pos.and_then(|i| q.remove(i)).map(|(c, t, _)| (c, t))
        };
        match next {
            Some((card, text)) => {
                emit_fila(&app, &card);
                let p = app.state::<Ptys>();
                if !p.alive(&card) {
                    let _ = app.emit("orq-msg-status", json!({ "to": card, "status": "perdida" }));
                    continue;
                }
                // bracketed paste + a pause: a fast "\r" would be swallowed as part of the paste (tested in the real app)
                let _ = p.write(&card, format!("\x1b[200~{text}\x1b[201~").as_bytes());
                std::thread::sleep(Duration::from_millis(500));
                // always submit: readiness was checked right before the paste, and re-checking the screen
                // now fails by construction (the pasted text hides the idle footer). The old "clear with
                // Ctrl+U and retry" left copies piling up in the input box (Ctrl+U doesn't clear it in
                // Claude Code 2.1.32x). If Claude started working meanwhile, it queues the message itself.
                let _ = p.write(&card, b"\r");
                // with hooks, Stop will flip it back to "pronto"; without hooks, wait for the screen to settle
                let mut known = false;
                if crate::hooks::card_phase(&card).is_some() {
                    crate::hooks::set_card_phase(&card, "ocupado");
                    known = true;
                }
                if let Some(s) = w.session_of(&card).filter(|s| crate::hooks::phase(s).is_some()) {
                    crate::hooks::set_phase(&s, "ocupado");
                    known = true;
                }
                if !known {
                    std::thread::sleep(Duration::from_secs(4));
                }
                let _ = app.emit("orq-msg-status", json!({ "to": card, "status": "entregue" }));
            }
            None => std::thread::sleep(Duration::from_millis(700)),
        }
    }
}

pub fn spawn(app: AppHandle) {
    let _ = std::thread::Builder::new().name("orq-mcp".into()).spawn(move || {
        let Ok(server) = tiny_http::Server::http(("127.0.0.1", PORT)) else { return };
        let json_hdr = tiny_http::Header::from_bytes("Content-Type", "application/json").expect("header");
        let world = AppWorld(app);
        for mut req in server.incoming_requests() {
            if req.method() != &tiny_http::Method::Post || !req.url().starts_with("/mcp") {
                let _ = req.respond(tiny_http::Response::empty(405));
                continue;
            }
            // browsers always send Origin; Claude Code does not → web pages are refused outright
            if req.headers().iter().any(|h| h.field.equiv("Origin")) {
                let _ = req.respond(tiny_http::Response::empty(403));
                continue;
            }
            let from = {
                let t = TOKENS.lock();
                t.as_ref().and_then(|t| verify(t, query(req.url(), "from").as_deref(), query(req.url(), "k").as_deref()))
            };
            let mut body = String::new();
            let _ = req.as_reader().take(1024 * 1024).read_to_string(&mut body);
            let out = match serde_json::from_str::<Value>(&body) {
                Ok(Value::Array(batch)) => {
                    let r: Vec<Value> = batch.iter().filter_map(|m| handle_rpc(m, from.as_deref(), &world)).collect();
                    (!r.is_empty()).then_some(Value::Array(r))
                }
                Ok(v) => handle_rpc(&v, from.as_deref(), &world),
                Err(_) => Some(rpc_err(Value::Null, -32700, "JSON inválido")),
            };
            let _ = match out {
                Some(v) => req.respond(tiny_http::Response::from_string(v.to_string()).with_header(json_hdr.clone())),
                None => req.respond(tiny_http::Response::empty(202)),
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        ready: Vec<String>,
        delivered: RefCell<Vec<(String, String)>>,
        events: RefCell<Vec<(String, Value)>>,
        extra: Vec<Value>,
        canvas: bool,
        killed: RefCell<Vec<String>>,
        extra_links: Vec<Value>,
        portal_calls: RefCell<Vec<(String, String, Value)>>,
    }

    impl World for Fake {
        fn doc(&self) -> Value {
            let mut cards = vec![
                json!({ "id": "m", "name": "Maestro", "kind": "claude", "role": "maestro" }),
                json!({ "id": "t", "name": "Testes", "kind": "claude", "role": "trabalhador" }),
                json!({ "id": "s", "name": "Solto", "kind": "claude", "role": "trabalhador" }),
                json!({ "id": "c", "name": "Shell", "kind": "cmd", "role": "trabalhador" }),
            ];
            cards.extend(self.extra.iter().cloned());
            let mut links = vec![json!({ "a": "m", "b": "t" }), json!({ "a": "m", "b": "c" })];
            links.extend(self.extra_links.iter().cloned());
            json!({ "cards": cards, "links": links })
        }
        fn canvas_open(&self) -> bool {
            self.canvas
        }
        fn kill(&self, card: &str) {
            self.killed.borrow_mut().push(card.into());
        }
        fn ready(&self, card: &str) -> bool {
            self.ready.iter().any(|c| c == card)
        }
        fn deliver(&self, card: &str, text: &str) {
            self.delivered.borrow_mut().push((card.into(), text.into()));
        }
        fn notify(&self, ev: &str, payload: Value) {
            self.events.borrow_mut().push((ev.into(), payload));
        }
        fn tail(&self, _card: &str, _max: usize) -> String {
            "linha 1\nlinha 2\nlinha 3".into()
        }
        fn estado(&self, card: &str) -> String {
            if card == "t" { "ESPERANDO APROVAÇÃO do usuário".into() } else { "pronto".into() }
        }
        fn fila(&self, card: &str) -> usize {
            if card == "t" { 2 } else { 0 }
        }
        fn portal(&self, card: &str, acao: &str, args: &Value) -> Result<Value, String> {
            self.portal_calls.borrow_mut().push((card.into(), acao.into(), args.clone()));
            Ok(if acao == "print" { json!({ "imagem": "QUJD" }) } else { json!({ "texto": format!("{acao} ok") }) })
        }
    }

    #[test]
    fn lista_mostra_estado_e_fila() {
        let w = Fake::default();
        let r = call(&w, Some("m"), "listar_agentes", json!({})).to_string();
        assert!(r.contains("Testes") && r.contains("ESPERANDO APROVAÇÃO") && r.contains("2 mensagens na fila"), "{r}");
    }

    #[test]
    fn dono_avisado_quando_agente_espera_aprovacao() {
        let w = Fake {
            extra: vec![json!({ "id": "x", "name": "Tester", "kind": "claude", "role": "trabalhador", "owner": "m" })],
            ..Default::default()
        };
        on_waiting(&w, "x", "Claude needs your permission to use roblox-studio");
        let d = w.delivered.borrow();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].0, "m");
        assert!(d[0].1.contains("Tester") && d[0].1.contains("aprova") && d[0].1.contains("permitir"), "{}", d[0].1);
        drop(d);
        // a card nobody created (the user's own) warns nobody
        on_waiting(&w, "t", "x");
        assert_eq!(w.delivered.borrow().len(), 1);
    }

    fn com_portais(links: &[(&str, &str)]) -> Fake {
        Fake {
            extra: vec![
                json!({ "id": "p1", "name": "Site", "kind": "portal", "role": "trabalhador" }),
                json!({ "id": "p2", "name": "Celular", "kind": "portal", "role": "trabalhador" }),
            ],
            extra_links: links.iter().map(|(a, b)| json!({ "a": a, "b": b })).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn portal_precisa_de_ligacao() {
        let w = com_portais(&[]);
        let r = call(&w, Some("t"), "portal_abrir", json!({ "url": "localhost:3000" }));
        assert!(is_err(&r), "{r}");
        assert!(text(&r).contains("ligue"), "{}", text(&r));
        let r = call(&w, Some("t"), "portal_ler", json!({ "portal": "Site" }));
        assert!(is_err(&r), "portal existe mas não está ligado: {r}");
        assert!(w.portal_calls.borrow().is_empty());
    }

    #[test]
    fn portal_unico_ligado_e_usado() {
        let w = com_portais(&[("t", "p1")]);
        let r = call(&w, Some("t"), "portal_clicar", json!({ "seletor": "#entrar" }));
        assert!(!is_err(&r), "{r}");
        let c = w.portal_calls.borrow();
        assert_eq!((c[0].0.as_str(), c[0].1.as_str()), ("p1", "clicar"));
        assert_eq!(c[0].2["seletor"], "#entrar");
    }

    #[test]
    fn portal_print_devolve_imagem() {
        let w = com_portais(&[("t", "p1")]);
        let r = call(&w, Some("t"), "portal_print", json!({}));
        assert_eq!(r["result"]["content"][0]["type"], "image", "{r}");
        assert_eq!(r["result"]["content"][0]["data"], "QUJD");
        assert_eq!(r["result"]["content"][0]["mimeType"], "image/jpeg");
    }

    #[test]
    fn portal_ambiguo_pede_nome() {
        let w = com_portais(&[("t", "p1"), ("t", "p2")]);
        let r = call(&w, Some("t"), "portal_ler", json!({}));
        assert!(is_err(&r) && text(&r).contains("Site") && text(&r).contains("Celular"), "{r}");
        let r = call(&w, Some("t"), "portal_ler", json!({ "portal": "Celular" }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.portal_calls.borrow()[0].0, "p2");
        // a card that is not a portal can't be used as one
        let r = call(&w, Some("m"), "portal_ler", json!({ "portal": "Testes" }));
        assert!(is_err(&r));
        // the action is shown in the canvas conversation
        assert!(w.events.borrow().iter().any(|(e, p)| e == "orq-msg" && p["to"] == "p2"));
    }

    fn call(w: &Fake, from: Option<&str>, tool: &str, args: Value) -> Value {
        let req = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        handle_rpc(&req, from, w).expect("resposta")
    }

    fn text(r: &Value) -> String {
        r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string()
    }

    fn is_err(r: &Value) -> bool {
        r["result"]["isError"].as_bool().unwrap_or(false)
    }

    #[test]
    fn ocupado_parado_ha_muito_tempo_com_tela_ociosa_libera() {
        // user pressed Esc: no Stop hook, phase stays "ocupado"
        assert!(!ready_by(Some("ocupado"), None, false, || true), "ocupado recente não entrega");
        assert!(ready_by(Some("ocupado"), None, true, || true), "ocupado velho + tela ociosa entrega");
        assert!(!ready_by(Some("ocupado"), None, true, || false), "ocupado velho com tela ocupada não entrega");
        assert!(!ready_by(Some("esperando"), None, true, || true), "esperando aprovação nunca");
        assert!(ready_by(Some("pronto"), None, false, || false));
    }

    #[test]
    fn ler_saida_sem_codigos_de_cor() {
        assert_eq!(strip_ansi("\x1b[31mvermelho\x1b[0m e \x1b]0;titulo\x07ok\x1b[2K\r\n"), "vermelho e ok\n");
    }

    #[test]
    fn mensagem_velha_expira() {
        use std::time::{Duration, Instant};
        let agora = Instant::now();
        assert!(!expired(agora, agora));
        assert!(expired(agora - Duration::from_secs(31 * 60), agora));
    }

    #[test]
    fn nome_repetido_pede_para_escolher() {
        let w = Fake {
            extra: vec![
                json!({ "id": "x1", "name": "Front", "kind": "claude", "role": "trabalhador" }),
                json!({ "id": "x2", "name": "front", "kind": "claude", "role": "trabalhador" }),
            ],
            extra_links: vec![json!({ "a": "m", "b": "x1" }), json!({ "a": "m", "b": "x2" })],
            ..Default::default()
        };
        let r = call(&w, Some("m"), "enviar_mensagem", json!({ "para": "Front", "texto": "oi" }));
        assert!(is_err(&r) && text(&r).contains("mais de um"), "{r}");
        assert!(w.delivered.borrow().is_empty());
    }

    #[test]
    fn initialize_responde() {
        let w = Fake::default();
        let r = handle_rpc(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }), None, &w).unwrap();
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        assert!(handle_rpc(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), None, &w).is_none());
    }

    #[test]
    fn tools_list_tem_6() {
        let w = Fake::default();
        let r = handle_rpc(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), Some("m"), &w).unwrap();
        let names: Vec<_> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(
            names,
            [
                "listar_agentes", "enviar_mensagem", "ler_saida", "escrever_nota", "criar_agente", "remover_agente",
                "portal_abrir", "portal_print", "portal_clicar", "portal_digitar", "portal_ler", "portal_console", "portal_fechar"
            ]
        );
    }

    fn criar(w: &Fake, from: &str, args: Value) -> Value {
        call(w, Some(from), "criar_agente", args)
    }

    #[test]
    fn cria_agente() {
        let w = Fake { canvas: true, ..Default::default() };
        let r = criar(&w, "m", json!({ "nome": "Front", "pasta": "C:/p", "modelo": "sonnet", "esforco": "medium", "tarefa": "faça a tela de login" }));
        assert!(!is_err(&r), "{r}");
        let ev = w.events.borrow();
        let (name, p) = &ev[0];
        assert_eq!(name, "orq-create");
        assert_eq!(p["name"], "Front");
        assert_eq!(p["model"], "sonnet");
        assert_eq!(p["effort"], "medium");
        assert_eq!(p["owner"], "m");
        assert_eq!(p["cwd"], "C:/p");
        let id = p["id"].as_str().unwrap().to_string();
        let d = w.delivered.borrow();
        assert_eq!(d[0].0, id);
        assert!(d[0].1.starts_with("[Orquestra · mensagem de Maestro]"), "{}", d[0].1);
        assert!(d[0].1.contains("faça a tela de login") && d[0].1.contains("sonnet") && d[0].1.contains("medium"), "{}", d[0].1);
    }

    #[test]
    fn cria_agente_com_permissoes() {
        let w = Fake { canvas: true, ..Default::default() };
        let r = criar(&w, "m", json!({ "nome": "Tester", "modelo": "sonnet", "esforco": "medium", "tarefa": "teste no Studio", "permitir": ["mcp__roblox-studio"] }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.events.borrow()[0].1["allow"], json!(["mcp__roblox-studio"]));
        assert!(r.to_string().contains("mcp__roblox-studio"), "{r}");
        // never Bash/Edit or anything that isn't a whole MCP server
        let w2 = Fake { canvas: true, ..Default::default() };
        let r = criar(&w2, "m", json!({ "nome": "X", "modelo": "sonnet", "esforco": "low", "tarefa": "t", "permitir": ["Bash(rm -rf *)"] }));
        assert!(is_err(&r), "{r}");
        assert!(w2.events.borrow().is_empty());
    }

    #[test]
    fn cria_sem_canvas_ou_invalido() {
        let w = Fake::default();
        assert!(is_err(&criar(&w, "m", json!({ "nome": "A", "modelo": "sonnet", "esforco": "low", "tarefa": "x" }))));
        let w = Fake { canvas: true, ..Default::default() };
        assert!(is_err(&criar(&w, "m", json!({ "nome": "A", "modelo": "gpt-5 && calc", "esforco": "low", "tarefa": "x" }))));
        assert!(is_err(&criar(&w, "m", json!({ "nome": "A", "modelo": "sonnet", "esforco": "turbo", "tarefa": "x" }))));
        assert!(is_err(&criar(&w, "m", json!({ "nome": "A", "modelo": "sonnet", "esforco": "low", "tarefa": "" }))));
        assert!(is_err(&criar(&w, "m", json!({ "nome": "Testes", "modelo": "sonnet", "esforco": "low", "tarefa": "x" }))), "nome repetido");
        // (worker → tester and "tester never creates" are covered in their own tests)
        assert!(w.events.borrow().is_empty());
    }

    #[test]
    fn limite_de_agentes() {
        let extra = (0..MAX_CRIADOS).map(|i| json!({ "id": format!("w{i}"), "name": format!("W{i}"), "kind": "claude", "role": "trabalhador", "owner": "m" })).collect();
        let w = Fake { canvas: true, extra, ..Default::default() };
        let r = criar(&w, "m", json!({ "nome": "Mais um", "modelo": "haiku", "esforco": "low", "tarefa": "x" }));
        assert!(is_err(&r) && text(&r).contains("limite"), "{r}");
    }

    #[test]
    fn remove_so_os_seus() {
        let extra = vec![json!({ "id": "w1", "name": "Front", "kind": "claude", "role": "trabalhador", "owner": "m" })];
        let w = Fake { canvas: true, extra, ..Default::default() };
        assert!(is_err(&call(&w, Some("m"), "remover_agente", json!({ "nome": "Testes" }))));
        assert!(w.killed.borrow().is_empty());
        let r = call(&w, Some("m"), "remover_agente", json!({ "nome": "Front" }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.killed.borrow()[0], "w1");
        assert_eq!(w.events.borrow()[0].0, "orq-remove");
    }

    #[test]
    fn trabalhador_cria_um_testador() {
        let w = Fake { canvas: true, ..Default::default() };
        let r = criar(&w, "t", json!({ "nome": "Testes-T", "modelo": "haiku", "esforco": "low", "tarefa": "rode os testes" }));
        assert!(!is_err(&r), "{r}");
        let ev = w.events.borrow();
        assert_eq!(ev[0].0, "orq-create");
        assert_eq!(ev[0].1["role"], "testador");
        assert_eq!(ev[0].1["owner"], "t");
        assert_eq!(ev[0].1["model"], "haiku");
        let d = w.delivered.borrow();
        assert!(d[0].1.contains("TESTADOR") && d[0].1.contains("rode os testes"), "{}", d[0].1);
    }

    #[test]
    fn modo_do_agente_criado() {
        let w = Fake { canvas: true, ..Default::default() };
        let r = criar(&w, "m", json!({ "nome": "A", "modelo": "sonnet", "esforco": "low", "tarefa": "x" }));
        assert!(!is_err(&r) && text(&r).contains("modo normal"), "{r}");
        assert_eq!(w.events.borrow()[0].1["mode"], "normal");
        let r = criar(&w, "m", json!({ "nome": "B", "modelo": "sonnet", "esforco": "low", "tarefa": "x", "modo": "auto" }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.events.borrow()[1].1["mode"], "auto");
        assert!(!is_err(&criar(&w, "m", json!({ "nome": "C", "modelo": "haiku", "esforco": "low", "tarefa": "x", "modo": "planejar" }))));
        // never the mode that skips every check
        let n = w.events.borrow().len();
        assert!(is_err(&criar(&w, "m", json!({ "nome": "D", "modelo": "haiku", "esforco": "low", "tarefa": "x", "modo": "bypassPermissions" }))));
        assert_eq!(w.events.borrow().len(), n);
        // worker "t" runs in normal: its tester can't be freer than that
        let w = Fake { canvas: true, ..Default::default() };
        let r = criar(&w, "t", json!({ "nome": "T-auto", "modelo": "haiku", "esforco": "low", "tarefa": "x", "modo": "auto" }));
        assert!(is_err(&r) && text(&r).contains("mais livre"), "{r}");
        assert!(!is_err(&criar(&w, "t", json!({ "nome": "T-plan", "modelo": "haiku", "esforco": "low", "tarefa": "x", "modo": "planejar" }))));
        // a worker in auto may give its tester auto
        let extra = vec![json!({ "id": "wa", "name": "Auto", "kind": "claude", "role": "trabalhador", "owner": "m", "mode": "auto" })];
        let w = Fake { canvas: true, extra, ..Default::default() };
        assert!(!is_err(&criar(&w, "wa", json!({ "nome": "T-a", "modelo": "haiku", "esforco": "low", "tarefa": "x", "modo": "auto" }))));
    }

    #[test]
    fn maestro_cria_trabalhador() {
        let w = Fake { canvas: true, ..Default::default() };
        assert!(!is_err(&criar(&w, "m", json!({ "nome": "Front", "modelo": "sonnet", "esforco": "low", "tarefa": "x" }))));
        assert_eq!(w.events.borrow()[0].1["role"], "trabalhador");
    }

    #[test]
    fn so_um_testador_por_trabalhador() {
        let extra = vec![json!({ "id": "x1", "name": "T1", "kind": "claude", "role": "testador", "owner": "t" })];
        let w = Fake { canvas: true, extra, ..Default::default() };
        let r = criar(&w, "t", json!({ "nome": "T2", "modelo": "haiku", "esforco": "low", "tarefa": "x" }));
        assert!(is_err(&r));
        assert!(text(&r).contains("1 testador"), "{}", text(&r));
    }

    #[test]
    fn testador_nao_conta_no_limite_do_maestro() {
        let mut extra: Vec<Value> = (0..3).map(|i| json!({ "id": format!("w{i}"), "name": format!("W{i}"), "kind": "claude", "role": "trabalhador", "owner": "m" })).collect();
        extra.extend((0..3).map(|i| json!({ "id": format!("x{i}"), "name": format!("X{i}"), "kind": "claude", "role": "testador", "owner": format!("w{i}") })));
        let w = Fake { canvas: true, extra, ..Default::default() };
        assert!(!is_err(&criar(&w, "m", json!({ "nome": "W3", "modelo": "haiku", "esforco": "low", "tarefa": "x" }))));
    }

    #[test]
    fn testador_nao_cria() {
        let extra = vec![json!({ "id": "x1", "name": "T1", "kind": "claude", "role": "testador", "owner": "t" })];
        let w = Fake { canvas: true, extra, ..Default::default() };
        assert!(is_err(&criar(&w, "x1", json!({ "nome": "Z", "modelo": "haiku", "esforco": "low", "tarefa": "x" }))));
        assert!(w.events.borrow().is_empty());
    }

    #[test]
    fn remover_leva_o_testador_junto() {
        let extra = vec![
            json!({ "id": "w1", "name": "Front", "kind": "claude", "role": "trabalhador", "owner": "m" }),
            json!({ "id": "x1", "name": "Testa-Front", "kind": "claude", "role": "testador", "owner": "w1" }),
        ];
        let w = Fake { canvas: true, extra, ..Default::default() };
        assert!(!is_err(&call(&w, Some("m"), "remover_agente", json!({ "nome": "Front" }))));
        let k = w.killed.borrow();
        assert!(k.contains(&"w1".to_string()) && k.contains(&"x1".to_string()), "{k:?}");
        let removed: Vec<_> = w.events.borrow().iter().filter(|(e, _)| e == "orq-remove").map(|(_, p)| p["id"].clone()).collect();
        assert_eq!(removed.len(), 2);
    }

    #[test]
    fn intro_do_testador() {
        let s = intro("Testa-Front", "testador");
        assert!(s.contains("TESTADOR") && s.contains("testes"), "{s}");
        assert!(intro("Front", "trabalhador").contains("testador"));
    }

    #[test]
    fn listar_mostra_ligacoes() {
        let w = Fake::default();
        let t = text(&call(&w, Some("m"), "listar_agentes", json!({})));
        assert!(t.contains("Testes") && t.contains("ligado"), "{t}");
        assert!(t.contains("Solto"), "{t}");
    }

    #[test]
    fn recusa_sem_ligacao() {
        let w = Fake { ready: vec!["s".into()], ..Default::default() };
        let r = call(&w, Some("m"), "enviar_mensagem", json!({ "para": "Solto", "texto": "oi" }));
        assert!(is_err(&r), "{r}");
        assert!(text(&r).contains("ligad"), "{}", text(&r));
        assert!(w.delivered.borrow().is_empty());
    }

    #[test]
    fn fila_espera_pronto() {
        let w = Fake::default(); // ninguém pronto
        let r = call(&w, Some("m"), "enviar_mensagem", json!({ "para": "Testes", "texto": "rode os testes" }));
        assert!(!is_err(&r), "{r}");
        assert!(text(&r).contains("fila"), "{}", text(&r));
        // entregue à fila (a fila só digita quando o destino estiver pronto)
        assert_eq!(w.delivered.borrow().len(), 1);
        assert_eq!(w.events.borrow()[0].0, "orq-msg");
    }

    #[test]
    fn texto_uma_linha() {
        let w = Fake { ready: vec!["t".into()], ..Default::default() };
        call(&w, Some("m"), "enviar_mensagem", json!({ "para": "t", "texto": "linha um\nlinha dois\r\n  três" }));
        let d = w.delivered.borrow();
        assert_eq!(d[0].0, "t");
        assert_eq!(d[0].1, "[Orquestra · mensagem de Maestro] linha um linha dois três");
    }

    #[test]
    fn ligacao_vale_nos_dois_sentidos() {
        let w = Fake { ready: vec!["m".into()], ..Default::default() };
        let r = call(&w, Some("t"), "enviar_mensagem", json!({ "para": "Maestro", "texto": "pronto" }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.delivered.borrow()[0].0, "m");
    }

    #[test]
    fn terminal_comum_recebe() {
        // a Claude typed by hand inside a CMD/PowerShell card is a full agent; the outbox only types
        // into it when the Claude idle prompt is on screen (never into a bare shell)
        let w = Fake::default();
        let r = call(&w, Some("m"), "enviar_mensagem", json!({ "para": "Shell", "texto": "oi" }));
        assert!(!is_err(&r), "{r}");
        assert_eq!(w.delivered.borrow()[0].0, "c");
    }

    #[test]
    fn fora_de_cartao_sem_ferramentas() {
        // the user-level MCP config reaches every Claude; outside a card it must add nothing
        let w = Fake::default();
        let r = handle_rpc(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), None, &w).unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn initialize_diz_quem_e() {
        let w = Fake::default();
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
        let r = handle_rpc(&init, Some("c"), &w).unwrap();
        let s = r["result"]["instructions"].as_str().unwrap();
        assert!(s.contains("Shell") && s.contains("TRABALHADOR"), "{s}");
        let r = handle_rpc(&init, Some("m"), &w).unwrap();
        let s = r["result"]["instructions"].as_str().unwrap();
        assert!(s.contains("MAESTRO") && s.contains("criar_agente"), "{s}");
    }

    #[test]
    fn url_do_cartao() {
        assert_eq!(card_url("m", "segredo"), format!("http://127.0.0.1:{PORT}/mcp?from=m&k=segredo"));
        assert_eq!(client_config("m", "segredo")["mcpServers"]["orquestra"]["url"], card_url("m", "segredo"));
    }

    #[test]
    fn sem_remetente() {
        let w = Fake::default();
        assert!(!is_err(&call(&w, None, "listar_agentes", json!({}))));
        assert!(is_err(&call(&w, None, "enviar_mensagem", json!({ "para": "Testes", "texto": "x" }))));
    }

    #[test]
    fn ler_saida_e_nota() {
        let w = Fake::default();
        let r = call(&w, Some("m"), "ler_saida", json!({ "agente": "Testes", "linhas": 2 }));
        assert_eq!(text(&r), "linha 2\nlinha 3");
        let r = call(&w, Some("m"), "ler_saida", json!({ "agente": "Solto" }));
        assert!(is_err(&r));
        let r = call(&w, Some("t"), "escrever_nota", json!({ "texto": "achei 2 bugs" }));
        assert!(!is_err(&r));
        let ev = w.events.borrow();
        assert_eq!(ev[0].0, "orq-note");
        assert_eq!(ev[0].1["from"], "t");
        assert_eq!(ev[0].1["texto"], "achei 2 bugs");
    }

    #[test]
    fn texto_sem_controle() {
        let w = Fake { ready: vec!["t".into()], ..Default::default() };
        call(&w, Some("m"), "enviar_mensagem", json!({ "para": "t", "texto": "x\u{1b}[201~\u{15}!del /s /q C:\\p\u{3}\u{7f}fim" }));
        let d = w.delivered.borrow();
        assert!(!d[0].1.chars().any(|c| c.is_control()), "{:?}", d[0].1);
        assert!(d[0].1.ends_with("x[201~!del /s /q C:\\pfim"), "{:?}", d[0].1);
    }

    #[test]
    fn from_por_nome_nao_vale() {
        let w = Fake::default();
        // only the verified card id identifies the caller, never a (guessable) name
        assert!(is_err(&call(&w, Some("Maestro"), "enviar_mensagem", json!({ "para": "Testes", "texto": "x" }))));
    }

    #[test]
    fn token_confere() {
        let mut t = std::collections::HashMap::new();
        t.insert("m".to_string(), "segredo".to_string());
        assert_eq!(verify(&t, Some("m"), Some("segredo")), Some("m".to_string()));
        assert_eq!(verify(&t, Some("m"), Some("errado")), None);
        assert_eq!(verify(&t, Some("m"), None), None);
        assert_eq!(verify(&t, Some("x"), Some("segredo")), None);
        let url = "/mcp?from=m&k=segredo";
        assert_eq!(query(url, "from").as_deref(), Some("m"));
        assert_eq!(query(url, "k").as_deref(), Some("segredo"));
    }

    #[test]
    fn intro_sem_metacaracteres() {
        let s = intro("Front & Back %PATH% \"x\" <a>|^", "trabalhador");
        assert!(!s.chars().any(|c| "&|<>^%\"".contains(c)), "{s}");
        assert!(s.contains("Front"));
    }

    #[test]
    fn pronto_pelos_hooks() {
        let tela = |idle: bool| move || idle;
        // the card's own hook wins, whatever the screen shows
        assert!(ready_by(Some("pronto"), None, false, tela(false)));
        assert!(!ready_by(Some("ocupado"), Some("pronto"), false, tela(true)));
        assert!(!ready_by(Some("esperando"), None, false, tela(true)));
        // no card info: the session's hook
        assert!(ready_by(None, Some("pronto"), false, tela(false)));
        assert!(!ready_by(None, Some("ocupado"), false, tela(true)));
        // no hook yet (just opened): the screen
        assert!(ready_by(None, None, false, tela(true)));
        assert!(!ready_by(None, None, false, tela(false)));
    }

    #[test]
    fn cracha_do_aviso() {
        let t = new_token("cartao-x");
        assert_eq!(card_of_url(&card_url("cartao-x", &t)).as_deref(), Some("cartao-x"));
        assert_eq!(card_of_url(&card_url("cartao-x", "falso")), None);
        assert_eq!(card_of_url(""), None);
    }

    #[test]
    fn ocupado_nao_e_ocioso() {
        assert!(!idle_prompt("? for shortcuts … ✻ Pensando… (esc to interrupt)"));
    }

    #[test]
    fn prompt_ocioso() {
        assert!(idle_prompt("… ❯ \n ⏵⏵ accept edits on (shift+tab to cycle)"));
        assert!(idle_prompt("> \n ? for shortcuts"));
        // dialog drawn after the idle footer → not idle
        assert!(!idle_prompt("? for shortcuts … Yes, I trust this folder  Enter to confirm · Esc to cancel"));
        // dialog answered, prompt redrawn after it → idle
        assert!(idle_prompt("Enter to confirm · Esc to cancel … ❯ ⏵⏵ accept edits on (shift+tab to cycle)"));
        assert!(!idle_prompt("Microsoft Windows [versão 10]"));
    }

    #[test]
    fn jsonrpc_invalido() {
        let w = Fake::default();
        let r = handle_rpc(&json!({ "jsonrpc": "2.0", "id": 9, "method": "nao/existe" }), None, &w).unwrap();
        assert_eq!(r["error"]["code"], -32601);
        let r = handle_rpc(&json!("lixo"), None, &w).unwrap();
        assert_eq!(r["error"]["code"], -32600);
        let r = call(&w, Some("m"), "ferramenta_inexistente", json!({}));
        assert!(r["error"].is_object() || is_err(&r));
    }
}
