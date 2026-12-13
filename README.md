# CoopSplitscreenVodka

Projeto independente de multiplayer local em tela dividida para GTA VI no VODKA. O protótipo experimental de dois jogadores usa o executável original do VODKA 0.7.0 e o ScriptHook VI v0.5.0.

## Launcher

Na primeira execução, `Play-CoopSplitscreenVodka.bat` abre o setup. Informe ou confirme a pasta do VODKA ou seu `vodka.exe`, a pasta do jogo, as pastas de cache, dados e substituições de shader, o preset do console e, se quiser, um arquivo de controles. O setup usa a configuração do VODKA para sugerir valores quando ela estiver disponível. Confirme o cache já utilizado para reaproveitar os pipelines compilados.

O setup salva as escolhas em `runtime/paths.local.json`, ignorado pelo Git. Para refazê-lo, execute `Play-CoopSplitscreenVodka.bat --setup`. Ao terminar, abra o BAT novamente para jogar. Nesse momento, o launcher usa os caminhos salvos, procura os runtimes gráficos opcionais nas instalações selecionadas e carrega a DLL do projeto via `LARP_MODS_DIR`. Cada execução escreve um log próprio em `runtime/logs`.

Use `Play-CoopSplitscreenVodka.bat --check` para conferir executável, argumentos, cache e DLL da build sem abrir o jogo. No teste manual, execute o BAT sem argumentos. O log deve indicar `Mod CoopSplitscreenVodka-<build> loaded` e o caminho da DLL. Esse registro comprova que o VODKA carregou a DLL específica da build. A DLL desta fase exporta um identificador para verificação isolada.

Durante o jogo em janela ou sem bordas, pressione **F11** para abrir ou fechar o painel de diagnóstico. Ele mostra a build, o estado observado do jogador principal e a leitura independente de movimento e botões por jogador. Por padrão, P1 usa o slot XInput 1 e P2 usa o 2. Para alterar as atribuições, execute `Play-CoopSplitscreenVodka.bat --controllers`. Escolha um slot XInput de 1 a 4, digite `teclado` ou use `0` para deixar um jogador sem dispositivo. Cada dispositivo pode ser atribuído uma vez. As escolhas ficam em `runtime/controllers.local.json`, ignorado pelo Git.

Para teclado, WASD alimenta o movimento e as setas alimentam os eixos de câmera. Espaço, C, R, E, Shift, Ctrl e os botões esquerdo e direito do mouse alimentam ações. Controles que o VODKA lê exclusivamente por HID ou SDL podem aparecer desconectados no painel. A DLL já pode consultar as amostras separadas. O VODKA continua usando seu caminho normal de input para movimentar o personagem do jogo.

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
  mods/<build>/CoopSplitscreenVodka-<build>.dll
```

O Cargo gera o executável e `coop_splitscreen_vodka.dll` em `target/release`. Use o nome indicado acima ao preparar a DLL. Cada build tem seu próprio diretório de mods para o launcher selecionar só a versão correspondente.

## Protótipo horizontal

1. Em `Play-CoopSplitscreenVodka.bat --controllers`, atribua um controle XInput ao P1 e `teclado` ao P2. O protótipo desativa o teclado/mouse nativo do VODKA para reservar o teclado ao P2. Use o controle do P1 para entrar no Modo História.
2. Execute `Play-CoopSplitscreenVodka.bat --split` e vá a uma área aberta em exploração livre. Use F12 para inserir ou remover o P2.
3. A metade de cima usa a câmera do P1. A de baixo segue um personagem recém-criado, controlado com WASD e as setas para girar a câmera. O primeiro protótipo alterna as renderizações e mantém a última imagem de cada câmera. Em movimento, as metades podem representar instantes diferentes.

O modo experimental usa um diretório separado e desativa geração de quadros para compor apenas imagens renderizadas pelo jogo. Veja [build e diagnóstico do módulo nativo](docs/split-prototype.md).

## Próximos marcos

O P1 mantém a identidade usada pelo Modo História. Os próximos marcos são verificar o comportamento em jogo, alinhar as duas vistas à mesma atualização do mundo e ampliar o roteamento de controles. Veja o [mapa da integração](docs/runtime.md) para as hipóteses em investigação.

## Créditos

[vyksav](https://github.com/vyksav/4PlayersCoop) e [ToxiCreep](https://github.com/ToxiCreep/4PlayersCoopVodka0.6.0) inspiraram a investigação do cooperativo local. [VODKA](https://github.com/skuza-oss/vodka) fornece a camada de compatibilidade e o carregador nativo. [LarpCity VR](https://github.com/BVRMods/larp-vr) é uma referência para a investigação de múltiplas perspectivas. O código do projeto usa [GPL-3.0-or-later](LICENSE).
