# Protótipo horizontal

O módulo `CoopSplitscreenStory.asi` usa o SDK do ScriptHook VI v0.5.0, commit `d19b57468378d7272b20da71fdc5cc53b72175fc`. O VODKA carrega o core pelo diretório de mods do launcher padrão. O core aguarda a imagem do jogo e registra o módulo de história e o callback D3D12. Nenhum arquivo do jogo ou executável do VODKA é distribuído por este projeto. [ScriptHook VI v0.5.0](https://github.com/modpapi/scripthook-vi/tree/d19b57468378d7272b20da71fdc5cc53b72175fc)

No Modo História, a opção Add P2 do menu F8 envia um pedido ao módulo para criar uma entidade nova de um modelo próprio do protótipo. O controle usa a entrada do P2 e a orientação de sua câmera. O avatar adicional usa o sistema de tarefas de entidades da engine. Sua identidade, suas tarefas e sua câmera ficam no módulo. O jogador principal segue com seu papel no save nativo e na história.

## Menu e comunicação

F8 abre um overlay Win32 sobre a janela do jogo. O menu permite escolher dispositivos e solicitar adicionar/remover P2. A interface de entrada preserva o tamanho de `InputFrame` (72 bytes): o campo antes reservado de P2 carrega um token de 16 bits, com sequência não nula nos bits 1–15 e estado desejado no bit 0. O script consome cada pedido uma vez, somente com o jogo em foco. Adicionar e remover são comandos explícitos, não alternâncias. Um novo pedido pode ser enviado se a criação falhar. O menu indica pedido enviado, não confirma a existência do personagem. Navegação no menu neutraliza a entrada de P2 no bridge; não intercepta o input nativo de P1.

## Renderização

O protótipo alterna a câmera solicitada, espera a confirmação do jogo e captura vistas em apresentações consecutivas. O compositor só desenha a divisão depois de capturar uma vista confirmada de cada câmera. A faixa superior e a inferior recebem texturas diferentes, com recorte vertical para preservar a proporção. A simulação segue o relógio normal do jogo. Cada região é atualizada em instantes distintos e o HUD nativo ainda pertence ao P1.

## Build

Compile o launcher e a DLL Rust como no README. Compile o ScriptHook VI no commit acima com `SHVI_BUILD_SCRIPT_RUNTIMES=OFF` e `SHVI_BUILD_DOTNET=OFF`, usando o alvo `shvi_core`. A infraestrutura adicional vem dos componentes fixados pelo próprio ScriptHook. Em Windows x64, configure o módulo com o mesmo SDK.

```powershell
cmake -S native -B native-build -A x64 -DSHVI_SDK="<checkout-do-scripthook-vi>/sdk/include"
cmake --build native-build --config Release
ctest --test-dir native-build -C Release --output-on-failure
```

Prepare o diretório de mods do protótipo usado pelo launcher padrão.

```text
runtime/split/<build>/
  CoopSplitscreenVodka-<build>.dll
  ScriptHookVI.dll
  shvi/
    crash_report.off
    natives/1794606036.json
    plugins/CoopSplitscreenStory.asi
```

Use a tabela `nativedb/db/1794606036/native_table_full.json` do mesmo commit, com o nome acima. Consulte as licenças e atribuições fornecidas no [ScriptHook VI](https://github.com/modpapi/scripthook-vi). Antes de iniciar, `Play-CoopSplitscreenVodka.bat --check` verifica os caminhos e os módulos. Selecione os dispositivos no menu F8 após iniciar o jogo. O protótipo exige P1 XInput e P2 teclado; as outras combinações não estão implementadas no host.

Durante a verificação manual, procure em `runtime/split/<build>/shvi/shvi.log` os registros de criação do P2, prontidão da câmera e composição horizontal. Compare a posição dos dois personagens e mova cada câmera. O protótipo fecha a composição quando o título deixa de fornecer quadros confirmados. Testes isolados de matemática ou GPU não comprovam essa integração em jogo.
