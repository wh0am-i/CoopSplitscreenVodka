# Protótipo horizontal

O módulo `CoopSplitscreenStory.asi` usa o SDK do ScriptHook VI v0.5.0, commit `d19b57468378d7272b20da71fdc5cc53b72175fc`. O VODKA carrega o core pelo diretório de mods do launcher padrão. O core aguarda a imagem do jogo e registra o módulo de história e o callback D3D12. Nenhum arquivo do jogo ou executável do VODKA é distribuído por este projeto. [ScriptHook VI v0.5.0](https://github.com/modpapi/scripthook-vi/tree/d19b57468378d7272b20da71fdc5cc53b72175fc)

No Modo História, **Split prototype (NPC)** no menu F8 solicita ao módulo uma nova entidade. O movimento usa a entrada do P2 e a orientação de sua câmera. O avatar usa as tarefas de entidades da engine. O P1 mantém a identidade do save e recebe o gamepad lógico do VODKA.

## Menu e comunicação

O módulo carregado pelo jogo recebe F8 e desenha o menu no back buffer D3D12, depois da composição das câmeras. O launcher publica o conteúdo do menu, as entradas e as solicitações na seção compartilhada da sessão. O campo reservado de P2 carrega o token de 16 bits do pedido. O módulo de história devolve esse token junto do estado observado. A indicação de divisão ativa exige que o compositor tenha desenhado as duas vistas. O menu aceita teclado e direcional, neutraliza os dois personagens e espera soltar as teclas ou botões de navegação antes de devolver o controle.

O backend SDL de gamepad do VODKA recebe o adaptador em `runtime/host-input/SDL3.dll` via `LARP_SDL_PATH`. Essa biblioteca implementa a interface de gamepad usada pelo VODKA 0.8.1 e fornece somente um dispositivo virtual, alimentado pelo P1. A leitura paralela de teclado e controle PlayStation pelo VODKA fica desativada durante essa sessão, e o P2 recebe suas amostras diretamente do launcher. O menu exige a confirmação de que o adaptador iniciou para permitir a criação do P2. O teclado/mouse usa o mapeamento do mod e o mouse alimenta os eixos do analógico direito. O protótipo oferece controles XInput e não encaminha vibração.

## Renderização

O protótipo usa o viewport de exploração e alterna entre o quadro original do P1 e um quadro com o ponto de vista do P2. O módulo valida as assinaturas e as chamadas da build antes de alterar as cópias temporárias da pose usadas na preparação da cena, na seleção de objetos visíveis e na publicação do viewport. A câmera usada pela locomoção do P1 permanece a do jogo. O compositor desenha a divisão depois de receber um quadro confirmado para cada jogador. A faixa superior e a inferior recebem texturas diferentes, com recorte vertical para preservar a proporção. A simulação segue o relógio normal do jogo. Cada região é atualizada em instantes distintos e o HUD nativo pertence ao P1. [Referência de viewport do 4PlayersCoop para VODKA](https://github.com/ToxiCreep/4PlayersCoopVodka0.6.0)

Quando o script observa uma pausa, suspende a composição, devolve a câmera ao jogo e conserva o P2 para retomar com novas capturas. A remoção explícita ou a saída da exploração fecha a composição e libera a entidade e a câmera do P2.

A posição da câmera do P2 fica fixa durante cada captura. Quando uma vista deixa de ser confirmada, o módulo devolve temporariamente a câmera ao P1, mantém a entidade do P2 e tenta compor as duas vistas novamente. O menu continua oferecendo a remoção do P2 durante essa recuperação.

If the viewport hooks cannot be installed, the menu reports single-view mode. P2 can still be added, controlled, and removed.

In split screen, the upper view restores the native radar and its blips from P1's full frame. The lower view uses a local radar with a marker for P1. While P1 holds the native weapon wheel, the upper view shows the full frame and the lower view retains its last clean frame. P2 holds Tab on keyboard or the left bumper on a controller to open a separate wheel, selects a slot with the mouse or right stick, and releases the button to equip it.

On supported VODKA upscalers, the mod requests a temporal history reset when rendering switches to or from P2. Both views still share one render timeline. The reset does not isolate the engine's exposure, lighting, or streaming state.

## Save e combate do P2

O launcher enumera os contêineres de história `SARC` do VODKA em modo de leitura. O perfil é associado explicitamente ao slot selecionado e acompanha as versões confirmadas desse contêiner. O módulo grava seus arquivos complementares em uma pasta própria nos dados do título, fora dos contêineres do jogo. Cada versão tem seu próprio perfil para que carregar uma versão anterior recupere o progresso correspondente.

As operações de inventário e carteira recebem a entidade criada para P2. A arma inicial e as armas recuperadas do catálogo usam a interface NativeTask do ScriptHook, e disparam na direção da câmera do P2. O módulo deixa a entidade do P2 receber dano do grupo do P1 e atribui os disparos do P2 ao próprio personagem. Os campos de inventário, roupa e dinheiro de Jason ficam no save do jogo. [API de tarefas do ScriptHook VI](https://github.com/modpapi/scripthook-vi/blob/d19b57468378d7272b20da71fdc5cc53b72175fc/sdk/include/shvi/shvi.h)

O callback público do ScriptHook VI recebe um back buffer já renderizado. Ele permite compor as regiões, mas não fornece uma segunda preparação de cena ou um segundo contexto de câmera no mesmo tick. O modo estéreo do LarpCity VR sintetiza uma segunda perspectiva a partir da profundidade da primeira. Duas posições independentes precisam de visibilidade própria, inclusive objetos fora do campo da câmera do P1. O passo técnico para sincronizar as perspectivas é localizar uma chamada de preparação de vista anterior ao descarte de objetos, verificar que o renderer aceita dois contextos e manter histórico temporal e alvos separados. O streaming para dois pontos e a reutilização de sombras e reflexos ainda precisam de verificação. [Callback do ScriptHook VI](https://github.com/modpapi/scripthook-vi/blob/d19b57468378d7272b20da71fdc5cc53b72175fc/sdk/include/shvi/shvi.h) [Renderização estéreo do LarpCity VR](https://github.com/BVRMods/larp-vr/blob/ff34545cb264384b3a064347eac0820cd559d490/docs/vr.md)

O compositor mantém duas cópias da resolução de apresentação. Em um formato de 4 bytes por pixel, as texturas somam cerca de 16 MiB em 1080p ou 63 MiB em 4K, antes do alinhamento do driver. O tempo entre amostras, o FPS e o streaming a distância entre jogadores precisam ser medidos no jogo.

## Build

Build the launcher and Rust DLL as described in the README. Apply `patches/minhook-avx-resume.patch` to the MinHook revision pinned by ScriptHook VI. The patch limits decoding to instructions copied into the trampoline, so the jump back can resume at an AVX instruction. Configure ScriptHook VI with `-DFETCHCONTENT_SOURCE_DIR_MINHOOK=<minhook-checkout>`, `SHVI_BUILD_SCRIPT_RUNTIMES=OFF`, and `SHVI_BUILD_DOTNET=OFF`, then build the `shvi_core` target. Use the same SDK to build the Windows x64 plugin. [Pinned MinHook revision](https://github.com/TsudaKageyu/minhook/tree/c3fcafdc10146beb5919319d0683e44e3c30d537)

```powershell
cmake -S native -B native-build -A x64 -DSHVI_SDK="<checkout-do-scripthook-vi>/sdk/include"
cmake --build native-build --config Release
ctest --test-dir native-build -C Release --output-on-failure
```

To include the AVX trampoline regression test, configure the plugin with `-DCOOP_MINHOOK_SOURCE=<minhook-checkout>`.

Prepare o diretório de mods do protótipo usado pelo launcher padrão.

```text
runtime/
  host-input/SDL3.dll
  split/active/
    CoopSplitscreenVodka-<build>.dll
    ScriptHookVI.dll
    shvi/
      crash_report.off
      natives/1794606036.json
      plugins/CoopSplitscreenStory.asi
```

Use a tabela `nativedb/db/1794606036/native_table_full.json` do mesmo commit, com o nome acima. `SDL3.dll` é uma segunda cópia da DLL Rust desta build. A instalação do VODKA continua com seus próprios arquivos. Antes de iniciar, `Play-CoopSplitscreenVodka.bat --check` verifica os caminhos e os módulos. Consulte as licenças e atribuições do [ScriptHook VI](https://github.com/modpapi/scripthook-vi).

Durante a verificação manual, procure em `runtime/split/active/shvi/shvi.log` os registros de criação do P2, prontidão da câmera e composição horizontal. Compare a posição dos dois personagens e mova cada câmera. O protótipo fecha a composição quando o título deixa de fornecer quadros confirmados. Testes isolados de matemática ou GPU não comprovam essa integração em jogo.
