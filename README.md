# CoopSplitscreenVodka

Projeto independente de multiplayer local em tela dividida para GTA VI no VODKA. O protótipo experimental de dois jogadores usa o executável original do VODKA 0.7.0 e o ScriptHook VI v0.5.0.

## Launcher

Na primeira execução, `Play-CoopSplitscreenVodka.bat` pede apenas a pasta do VODKA e a pasta do jogo. Depois de salvar, continua a mesma execução. Nas próximas, usa e exibe os caminhos salvos sem perguntar novamente. Para alterar as duas pastas explicitamente, execute `Play-CoopSplitscreenVodka.bat --setup`.

As escolhas ficam em `runtime/paths.local.json`, ignorado pelo Git. O launcher resolve cache, dados, shaders e opções a partir da configuração local do VODKA quando ela corresponde à mesma instalação. Configurações locais antigas são preservadas para a mesma instalação. Se não houver cache ou dados configurados, usa `runtime/cache` e `runtime/data`. Shaders e bindings são opcionais. Cada execução escreve um log em `runtime/logs`. Nenhum caminho particular, log, save ou arquivo de configuração local deve ser versionado.

Use `Play-CoopSplitscreenVodka.bat --check` para conferir executável, argumentos, cache, DLL e ScriptHook sem abrir o jogo. O BAT sem argumentos carrega o protótipo horizontal, mas inicia sem P2. O log deve indicar `Mod CoopSplitscreenVodka-<build> loaded`.

No jogo em janela ou sem bordas, pressione **F8** para abrir o menu do cooperativo. Use as setas para navegar e escolher os dispositivos e Enter para confirmar uma ação. As atribuições de dispositivos ficam em `runtime/controllers.local.json`, ignorado pelo Git. F11 mantém o painel de diagnóstico separado.

O menu oferece XInput 1–4 e teclado para seleção, sem duplicar um dispositivo. A ativação de P2 ainda exige P1 em um único controle XInput conectado e P2 no teclado. O host continua combinando gamepads físicos e o teclado/mouse nativo permanece desativado neste protótipo; os outros arranjos são bloqueados no momento de adicionar P2, até implementar isolamento no host. Não confunda seleção de dispositivo com roteamento nativo concluído.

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
  split/<build>/CoopSplitscreenVodka-<build>.dll
  split/<build>/ScriptHookVI.dll
  split/<build>/shvi/ (veja docs/split-prototype.md)
```

O Cargo gera o executável e `coop_splitscreen_vodka.dll` em `target/release`. Use o nome indicado acima ao preparar a DLL. Cada build tem seu próprio diretório de mods para o launcher selecionar só a versão correspondente.

## Protótipo horizontal

1. Execute o BAT normalmente, entre no Modo História com o controle do P1 e vá a uma área aberta de exploração livre.
2. Abra F8. Selecione um controle XInput para P1 e teclado para P2; desconecte outros controles. Escolha **Add P2 / horizontal split-screen** e pressione Enter. O menu envia um pedido explícito; a confirmação da criação vem do jogo e do log do ScriptHook.
3. A metade superior usa a câmera do P1 e a inferior segue o personagem recém-criado. Controle P2 com WASD e gire sua câmera com as setas. O protótipo alterna renderizações e mantém a última imagem de cada câmera; as metades podem mostrar instantes diferentes.
4. Para remover P2, abra F8 e escolha **Remove P2 / restore single view**. Confirme o retorno à visão única antes de mudar dispositivos. Não é necessário F12 nem argumentos de lançamento adicionais.

O modo experimental desativa geração de quadros. O menu é um overlay Win32 não ativável associado à janela do jogo, não uma interface nativa da engine; seu comportamento em jogo e a criação/remoção ainda precisam de validação manual. Veja [build e diagnóstico do módulo nativo](docs/split-prototype.md).

## Próximos marcos

O P1 mantém a identidade usada pelo Modo História. Os próximos marcos são verificar o comportamento em jogo, alinhar as duas vistas à mesma atualização do mundo e ampliar o roteamento de controles. Veja o [mapa da integração](docs/runtime.md) para as hipóteses em investigação.

## Créditos

[vyksav](https://github.com/vyksav/4PlayersCoop) e [ToxiCreep](https://github.com/ToxiCreep/4PlayersCoopVodka0.6.0) inspiraram a investigação do cooperativo local. [VODKA](https://github.com/skuza-oss/vodka) fornece a camada de compatibilidade e o carregador nativo. [LarpCity VR](https://github.com/BVRMods/larp-vr) é uma referência para a investigação de múltiplas perspectivas. O código do projeto usa [GPL-3.0-or-later](LICENSE).
