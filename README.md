# CoopSplitscreenVodka

Projeto experimental de multiplayer local para GTA VI com VODKA 0.8.1 e ScriptHook VI v0.5.0. A versão atual permite testar cada dispositivo no único jogador da História. O protótipo de tela dividida ainda usa um NPC.

## Launcher

O launcher oficial do VODKA 0.8.1 pode abrir o menu com **F8** quando o pacote abaixo está instalado na pasta do port e os mods estão habilitados. Reinicie o jogo após instalar. O executável original e o SDL original ficam intactos.

```text
mods/
  CoopSplitscreen.dll
  CoopSplitscreen/
    SDL3.dll
    coop-splitscreen-vodka-launcher.exe
  ScriptHookVI.dll
  shvi/
    natives/1794606036.json
    plugins/CoopSplitscreenStory.asi
```

Use o SDL do Coop e o executável da mesma build. O mod inicia o leitor de controles em segundo plano quando o jogo pede entrada. Ele encerra junto com a sessão. Nesta instalação, as atribuições e o log ficam em `mods/CoopSplitscreen/controllers.local.json` e `mods/CoopSplitscreen/input.log`. O log do ScriptHook fica em `mods/shvi/shvi.log`. O Coop assume a entrada de teclado e controle e desliga a geração de quadros no processo que carrega o mod. Para desativar essa integração, retire `CoopSplitscreen.dll` e o plugin do Coop com o jogo fechado.

Para verificar a integração offline, copie `official_input_test.exe` ao lado de uma pasta `mods` preparada em um diretório de teste e execute a partir desse diretório. Ele abre e fecha o menu pela interface de eventos do Coop e confere o conteúdo retornado. Execute também com `--external` para verificar a preservação da configuração do BAT.

### Launcher alternativo do Coop

O BAT lê o perfil do launcher oficial, incluindo executável, jogo, shaders, cache, dados e opções de vídeo. Use `Play-CoopSplitscreenVodka.bat --setup` para indicar uma instalação portátil. As antigas opções locais de jogo e de cache ficam ignoradas. O Coop valida o identificador da build antes de iniciar e registra a versão e os caminhos em `runtime/logs`. Confira a configuração sem iniciar o jogo com `Play-CoopSplitscreenVodka.bat --check`.

## Teste nativo em uma tela

Em exploração livre, abra **F8**. Escolha dois dispositivos diferentes e confirme **Test P2 on Story player**. Feche o menu e solte os botões. O dispositivo de P2 controla o protagonista atual da História e usa a mira, o inventário, a interface e as interações desse personagem. As ações têm efeito sobre o mesmo save. Para devolver o controle, selecione **Return Story controls to P1**. Esse teste usa uma entrada por vez. A seleção dura apenas na sessão.

O adaptador fornece um controle virtual ao VODKA. Teclado e mouse seguem o mapeamento de controle do Coop, com o botão direito para mirar, o esquerdo para disparar e Q para LB. O menu salva as atribuições dos dispositivos em `runtime/controllers.local.json`. Consulte a [análise da entrada e do jogador local](docs/native-player-diagnostics.md).

## Compilação

Use Rust 1.98.1 e MSVC x64. Defina `COOP_BUILD_ID` com um identificador curto da árvore fonte, como os primeiros 12 caracteres de `git rev-parse HEAD^{tree}`, e use o mesmo valor nos artefatos.

```powershell
$env:COOP_BUILD_ID = 'seu-id-de-build'
cargo +1.98.1 test --locked
cargo +1.98.1 build --release --locked
```

Monte os arquivos ao lado do BAT como segue.

```text
Play-CoopSplitscreenVodka.bat
runtime/
  coop-splitscreen-vodka-launcher.exe
  host-input/SDL3.dll
  split/active/CoopSplitscreenVodka-<build>.dll
  split/active/ScriptHookVI.dll
  split/active/shvi/ (veja docs/split-prototype.md)
```

O Cargo gera o executável e `coop_splitscreen_vodka.dll` em `target/release`. Copie a DLL com os dois nomes indicados. Mantenha apenas uma build em `split/active`. Os caminhos de `host-input` e `split/active` são estáveis para [preservar o manifesto de pipelines](docs/pipeline-cache.md).

## Protótipo horizontal

1. Abra o BAT, entre no Modo História e vá a uma área aberta de exploração livre.
2. Abra **F8**, escolha o dispositivo de cada jogador e na terceira linha use a seta direita para escolher **Split prototype (NPC)** e confirme. O menu mostra a criação do P2, a preparação das câmeras e o estado da composição.
3. Feche o menu. A metade superior usa a câmera do P1 e a inferior segue o personagem recém-criado. Use WASD e mouse ou setas no teclado, ou os analógicos no controle.
4. Abra **F8** e selecione **Remove player 2** para voltar à visão única e liberar as atribuições para edição.

O modo experimental desativa geração de quadros. As duas metades usam capturas de quadros alternados e podem mostrar instantes diferentes. Veja o [funcionamento do módulo nativo e as limitações atuais](docs/split-prototype.md).

## Progresso do NPC no protótipo

No F8, selecione em **P2 save slot** o slot que você carregou no Modo História, depois adicione o P2. O menu seleciona automaticamente quando existe um único slot compatível. **Temporary** inicia uma sessão sem gravação. **P2 appearance** permite carregar o visual salvo ou escolher um dos dois visuais.

Com o P2 ativo, salve no mesmo slot e retorne à exploração livre. Cada versão confirmada pelo VODKA recebe um arquivo de progresso do mod ao lado dos dados do título. Ele guarda a carteira, o visual escolhido, as armas do catálogo do mod, a arma selecionada e a munição do P2. O save nativo continua pertencendo ao Modo História do P1.

O protótipo tem limitações conhecidas de mira, HUD e estabilidade visual. As câmeras alternadas compartilham o processamento temporal. O jogo ainda precisa de um segundo contexto de ações, câmera e interface para que o segundo jogador seja independente.

## Créditos

[vyksav](https://github.com/vyksav/4PlayersCoop) e [ToxiCreep](https://github.com/ToxiCreep/4PlayersCoopVodka0.6.0) inspiraram a investigação do cooperativo local. [VODKA](https://github.com/skuza-oss/vodka) fornece a camada de compatibilidade e o carregador nativo. [LarpCity VR](https://github.com/BVRMods/larp-vr) é uma referência para a investigação de múltiplas perspectivas. O código do projeto usa [GPL-3.0-or-later](LICENSE).
