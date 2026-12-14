# CoopSplitscreenVodka

Projeto independente de multiplayer local em tela dividida para GTA VI no VODKA. O protótipo experimental de dois jogadores usa o executável original do VODKA 0.7.0 e o ScriptHook VI v0.5.0.

## Launcher

Save the game and runtime folders in the official VODKA launcher. Run `Play-CoopSplitscreenVodka.bat --check` to see the executable, release, embedded build and resolved paths without starting the game. Run the BAT without arguments to play. For a portable installation, use `--setup` to select the folder containing its official launcher.

The Coop launcher reads the official profile on each invocation. Changes to the runtime path, game assets, graphics, cache and data settings take effect on the next launch. The Coop launcher keeps its own controller assignments and adds its split module and input overrides. Each session records its runtime provenance under `runtime/logs`.

Use `Play-CoopSplitscreenVodka.bat --check` para conferir executável, argumentos, cache, DLL e ScriptHook sem abrir o jogo. O BAT sem argumentos carrega o protótipo horizontal, mas inicia sem P2. O log deve indicar `Mod CoopSplitscreenVodka-<build> loaded`.

No Modo História, pressione **F8** para abrir o menu do cooperativo dentro da imagem do jogo. Use as setas ou o direcional para navegar e Enter ou A para confirmar. Cada jogador pode usar teclado/mouse ou um dos quatro slots XInput. O menu lista os dispositivos conectados e impede atribuir o mesmo dispositivo aos dois jogadores. As escolhas ficam em `runtime/controllers.local.json`, ignorado pelo Git.

O adaptador apresenta apenas a entrada do P1 ao VODKA. O módulo de história recebe a entrada do P2 separadamente. Controles que o Windows expõe apenas por HID ou SDL precisam aparecer como XInput para serem usados nesta build.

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
  split/<build>/CoopSplitscreenVodka-<build>.dll
  split/<build>/ScriptHookVI.dll
  split/<build>/shvi/ (veja docs/split-prototype.md)
```

O Cargo gera o executável e `coop_splitscreen_vodka.dll` em `target/release`. Copie a DLL com os dois nomes indicados. O diretório `host-input` permanece estável entre builds para evitar variar o caminho do backend na identidade do cache.

## Protótipo horizontal

1. Abra o BAT, entre no Modo História e vá a uma área aberta de exploração livre.
2. Abra **F8**, escolha o dispositivo de cada jogador e selecione **Add player 2**. O menu mostra a criação do P2, a preparação das câmeras e o estado da composição.
3. Feche o menu. A metade superior usa a câmera do P1 e a inferior segue o personagem recém-criado. Use WASD e mouse ou setas no teclado, ou os analógicos no controle.
4. Abra **F8** e selecione **Remove player 2** para voltar à visão única e liberar as atribuições para edição.

O modo experimental desativa geração de quadros. As duas metades usam capturas de quadros alternados e podem mostrar instantes diferentes. Veja o [funcionamento do módulo nativo e as limitações atuais](docs/split-prototype.md).

## Progresso do P2

No F8, selecione em **P2 save slot** o slot que você carregou no Modo História, depois adicione o P2. O menu seleciona automaticamente quando existe um único slot compatível. **Temporary** inicia uma sessão sem gravação. **P2 appearance** permite carregar o visual salvo ou escolher um dos dois visuais.

Com o P2 ativo, salve no mesmo slot e retorne à exploração livre. Cada versão confirmada pelo VODKA recebe um arquivo de progresso do mod ao lado dos dados do título. Ele guarda a carteira, o visual escolhido, as armas do catálogo do mod, a arma selecionada e a munição do P2. O save nativo continua pertencendo ao Modo História do P1.

O fogo amigo fica habilitado durante a sessão. Para o P2, pule com Espaço ou A e use F ou Y para entrar num assento livre de um veículo próximo e sair dele. A direção de veículos pelo P2 segue pendente. Mire com o gatilho esquerdo ou botão direito do mouse e dispare com o gatilho direito ou botão esquerdo. Use LB no controle ou E no teclado para alternar entre as armas disponíveis. A restauração cobre os presets e o catálogo atual do mod. Compras, roupas por peça e inventários de missão do Modo História ainda exigem integração própria.

## Próximos marcos

O P1 mantém a identidade usada pelo Modo História. O próximo marco é validar os dois jogadores dentro do jogo e identificar onde a engine prepara a cena para emparelhar as duas vistas na mesma atualização do mundo. Veja o [mapa da integração](docs/runtime.md).

## Créditos

[vyksav](https://github.com/vyksav/4PlayersCoop) e [ToxiCreep](https://github.com/ToxiCreep/4PlayersCoopVodka0.6.0) inspiraram a investigação do cooperativo local. [VODKA](https://github.com/skuza-oss/vodka) fornece a camada de compatibilidade e o carregador nativo. [LarpCity VR](https://github.com/BVRMods/larp-vr) é uma referência para a investigação de múltiplas perspectivas. O código do projeto usa [GPL-3.0-or-later](LICENSE).
