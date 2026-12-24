# IlhaBox — regras do projeto

- Respostas diretas, em português; código limpo, sem comentários óbvios.
- Nada pessoal aqui (namoro, RAM pessoal, amigos): é o app do PC do trabalho.
- O usuário nunca roda build nem comando: ele só aperta Atualizar (no celular ou nos ajustes).
- Publicar versão nova: subir a versão em package.json, package-lock.json, src-tauri/tauri.conf.json e src-tauri/Cargo.toml, commit e push na main. A mudança no tauri.conf.json dispara o release.yml (assinado, vai pro BySzx/ilhabox-releases como pré-lançamento e pro canal **teste**: só o PC do Alexandre recebe); o instalador-rapido.yml também gera o .exe avulso em BySzx/ilhabox.
- Versão em SemVer (x.y.z), zerando o que fica à direita: **patch** (z) só correção de bug ou desempenho sem mudar o que o app faz; **minor** (y) qualquer função nova ou mudança visível que não quebra nada (ex.: 0.4.10 → 0.5.0); **major** (x) quando algo deixa de ser compatível (dados salvos, app do celular antigo, configurações). Uma versão com função nova e correções junto sobe o minor.
- Mandar pros demais (canal **producao**) só quando o Alexandre pedir: escrever a versão testada em `producao.txt`, commit e push (dispara o promover.yml). Nunca promover por conta própria.
- A cópia em Documentos\IlhaBox do PC de casa só serviu pra primeira configuração (segredos e repositório de instaladores): não mexer nela, senão a Ilha de casa tenta publicar código velho.
- Nunca reiniciar o servidor do adb (`kill-server`) nem usar um adb diferente do SDK quando houver um.
- Mudou algo em `android/`? Suba `android/versao.txt`.
- O celular fica sempre deitado (`sensorLandscape`): desenhe as telas pra paisagem.
- Não guardar senhas, chaves ou tokens em arquivos versionados (exceção consciente: `android/ilhabox.jks`, chave só de sideload do celular de teste, repositório privado).
- Orquestra (portada da Ilha do Gustavo): hooks do Claude Code na porta 47833 e MCP na 47834 (a Ilha de casa usa 47823/47824). Regras do Maestro em `src-tauri/src/orquestra-regras.md` (padrão) e editáveis nos Ajustes; só Claude (sem Codex). O portal Android usa o adb do SDK da IlhaBox e nunca roda `kill-server`.
- Orquestra Remoto (celular pessoal, de qualquer lugar, pelo Tailscale): `remoto.rs` na porta 47835 (a Ilha usa 47825), ouve só no IP do Tailscale e só responde a 100.64.0.0/10; pareamento com código de 6 dígitos nos Ajustes, tokens em `remoto.json` na pasta de config. A página do celular é `remoto.html` (`src/remoto/`), servida pelo próprio PC. O app fica em `remoto-android/` (suba `remoto-android/versao.txt`); o `orquestra-remoto.yml` publica o APK no release fixo `orquestra-remoto` do BySzx/ilhabox-releases (pré-lançamento, nunca vira o "latest" do atualizador).
- Trabalho grande: faça num branch; o `verificar.yml` roda clippy e testes no Windows e compila o APK antes de ir pra main.
