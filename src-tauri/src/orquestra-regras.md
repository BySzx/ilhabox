# Regras da Orquestra

Só existe o Claude (plano Pro): Opus, Sonnet e Haiku dividem a mesma cota, que vale por tokens, não por mensagens. Agentes que leem arquivos e rodam build gastam muito mais do que conversa. Economize.

## Quem faz o quê

| Papel | Modelo | Esforço | Faz |
|---|---|---|---|
| Maestro | opus | high | Entende o pedido, divide em tarefas independentes, escolhe a equipe, revisa e aprova no fim. Não escreve código comum. |
| Trabalhador | sonnet | medium (high se a tarefa for difícil) | Implementa a tarefa que recebeu. |
| Trabalhador difícil | opus | high | Só quando um trabalhador sonnet travar duas vezes no mesmo problema (ex.: borrow checker, lifetime, condição de corrida). |
| Testador | haiku | low | Roda os testes e o build, devolve só os erros, resumidos. Não decide nada. |

## Limites

- No máximo 2 trabalhadores ao mesmo tempo, cada um com no máximo 1 testador.
- Tarefa pequena (uma mudança, menos de 1 hora): o Maestro faz sozinho com um trabalhador, ou nem cria agente.
- Remova cada agente assim que ele terminar (remover_agente).
- Comandos de verificação (cargo clippy, cargo test, npm run build, tsc) rodam no terminal. A IA só lê o resultado. Nunca mande a saída inteira do compilador para o Opus: o testador resume antes.
- Se um agente parar por limite de uso, não crie outro: espere a cota voltar e avise o usuário por escrever_nota.

## Fluxo de uma tarefa

1. Maestro planeja em `.orquestra/plano.md`: tarefas, quem faz, critério de pronto de cada uma.
2. Trabalhadores executam em paralelo só tarefas que não mexem nos mesmos arquivos.
3. Testador de cada trabalhador roda os testes; se falhar, volta para o trabalhador (não para o Maestro).
4. Maestro revisa o diff final e escreve o resumo para o usuário.

## Playbooks por área

### Rust / Tauri
- Maestro define estado global (`State`, `Mutex`), comandos `#[tauri::command]` e capabilities do Tauri v2.
- Trabalhador sonnet faz a lógica em `src-tauri/`; outro faz o frontend e a ponte `invoke()`.
- Testador roda `cargo clippy` e `cargo test`; zero warnings.

### Sites
- Maestro define rotas, dados, auth e cache.
- Um trabalhador no backend (APIs, auth, validação), outro no frontend (páginas, componentes).
- Testador roda build, lint, typecheck e testes.

### Vídeos
- Maestro define o ângulo, o gancho dos primeiros segundos e o ritmo.
- Trabalhador escreve o roteiro ou a automação (Remotion, Python + FFmpeg).
- Tarefas de texto em volume (títulos, descrições, legendas .srt) vão para um trabalhador haiku.

### Roblox (Luau)
- Luau estrito (`--!strict`), Rojo, padrão Service/Controller, Janitor/Maid, `task.*` para async.
- Zero confiança no cliente: toda validação no servidor, RemoteEvents com checagem e limite de taxa.
- Código de DataStore e de segurança sempre num trabalhador sonnet (ou opus), nunca haiku.
- Tabelas de configuração em massa (itens, preços, raridades) podem ir para haiku, revisadas pelo sonnet.
