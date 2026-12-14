# Integração com VODKA 0.7.0

## O que o host expõe

O VODKA carrega as DLLs de `LARP_MODS_DIR` antes de mapear e iniciar o jogo. O momento do carregamento permite identificar a build do módulo, mas a imagem do jogo ainda não está disponível. O launcher mantém o painel de diagnóstico em seu próprio processo, associado à janela do VODKA. Isso mantém a janela do painel fora da busca do VODKA pela janela de apresentação. [Carregamento do título](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/apps/larp/src/main.rs#L292)

| Subsistema | Evidência no VODKA 0.7.0 | Consequência para a prova de dois jogadores |
| --- | --- | --- |
| Usuário da plataforma | O provedor XUser devolve um único usuário offline e a mesma identidade nas chamadas para adicionar ou procurar usuário. [xuser.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/modules/xuser.rs) | Um segundo controle ou slot XInput não cria uma identidade de gameplay. A identidade do P1 deve continuar disponível ao Modo História. |
| Entrada | O host lê vários controles físicos, mas oferece ao título um gamepad lógico e um teclado. [gameinput.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/modules/gameinput.rs) | Preservar as amostras físicas por dispositivo antes da junção e identificar um consumidor de entrada por personagem. |
| Jogador e câmera | O VODKA usa um ponteiro de jogador local ao decidir quando a entrada de veículos está ativa. O ajuste de FOV altera a lente selecionada na publicação final da câmera. [vehicle.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/vehicle.rs) · [first_person_fov.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/apps/larp/src/first_person_fov.rs) | Investigar se a engine registra controladores de personagem adicionais sem alterar o ponteiro principal. Uma câmera de P2 precisa de contexto próprio e seleção de visibilidade própria. |
| Atualização e apresentação | A função de tick em gameplay envolve entrada, atualização e preparação dos desenhos. O renderer publica um token por frame e compõe os planos da imagem final. [Ganchos do título](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-game/src/hooks.rs) · [Apresentação](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/queue.rs) | Localizar a etapa que pode preparar e desenhar outra vista após a atualização. A prova precisa medir atualizações do mundo além de medir quadros apresentados. |

O launcher lê o teclado ou os slots XInput atribuídos enquanto o VODKA tem o foco e publica quatro registros independentes em memória compartilhada por sessão. A DLL abre uma vista somente para leitura e expõe `coop_splitscreen_vodka_read_inputs_v1`. O consumidor fornece um buffer com o tamanho de `InputFrame` (72 bytes) e recebe estado neutro se a leitura estiver indisponível ou expirada. O campo `slot` usa 0 para ausência de dispositivo, 1–4 para XInput e 5 para teclado. Quando a janela perde foco, o launcher publica botões, gatilhos e analógicos zerados. A atribuição ainda serve à leitura do mod e ao painel. [Memória compartilhada no Windows](https://learn.microsoft.com/en-us/windows/win32/memory/sharing-files-and-memory)

O painel também observa o P1 em leitura. O endereço registrado pelo VODKA orienta a busca no processo filho. Antes de ler o indicador de P1 e os estados de pausa, o launcher exige o hash da build conhecida, cabeçalho PE compatível e uma assinatura do código de câmera. `P1 present` indica um contexto principal presente com os estados de pausa observados desativados. A observação ainda precisa ser conferida em uma sessão de jogo.

O [protótipo horizontal](split-prototype.md) usa a API `ped_create` do ScriptHook VI para pedir um novo personagem e um contexto de entrada e câmera do módulo. A próxima investigação é preparar duas vistas da mesma atualização do mundo e separar mais rotas físicas no host.

## Hipóteses

- **Contextos nativos.** Investigar o registro de entidades controláveis na engine. O provedor XUser singular ainda deixa em aberto o suporte a mais de um controlador de personagem na simulação.
- **Contextos do mod.** Guardar estado de entrada, câmera e seleção por jogador quando um subsistema global exigir estado separado. Isso depende de encontrar pontos de aplicação por entidade, com prioridade para movimento e câmera.
- **Integração híbrida.** A direção inicial é manter o contexto narrativo do P1 e usar os sistemas nativos por entidade onde houver evidência de que aceitam um segundo controlador. Estado de interface ou persistência próprio deve ser adicionado quando sua necessidade estiver demonstrada.

O modo `pairs` do LarpCity VR mostra uma técnica para produzir duas perspectivas em iterações sucessivas com o relógio retido na segunda. Para o split-screen, o teste deve observar execução de física, IA e scripts e confirmar a renderização de duas vistas do mesmo estado; relógio estacionário serve apenas como uma dessas observações. [Implementação do VR](https://github.com/BVRMods/larp-vr/blob/ff34545cb264384b3a064347eac0820cd559d490/crates/larp-gpu/src/vr/sixdof.rs)
# Official VODKA profile

The BAT uses the runtime selected by the official Windows launcher. It reads the roaming launcher profile by default and uses the portable profile when the selected official launcher folder contains one. The Coop-local profile records only the optional launcher-folder selection for this purpose. Existing legacy fields remain on disk for rollback.

The launch adapter implements the v0.7.3 Play settings contract and accepts the release build marker for commit `8ae22b02f19c`. Review the upstream Play configuration, native input and mod search behavior before adding a release marker. An unsupported executable or a conflicting extra native-mod directory stops startup with a specific error. Mods beside the official executable remain in the runtime's normal discovery path.

For a new official release, verify its tag and Windows archive, then diff its Windows launch contract against the latest accepted release. Check profile discovery, settings and environment mapping, the command-line arguments, native module discovery and the input bridge. When those are compatible, update only `src/official-releases.tsv` and rebuild the Coop launcher. Run its offline tests and read-only launch check against the new release. The embedded marker supplies the release identity, and the check reports the full verified source commit. An unknown build requires review before use. The official updater continues selecting and installing the engine.

`--check` reads the profile, verifies the selected runtime and required files, and prints the command arguments without starting a child process. Updates remain the responsibility of the official launcher. The Coop launch holds the existing installation lock while it supervises the runtime.

## Native validation

Use `--validation --check` to examine a prepared validation installation. It requires a low-integrity launcher token whose mandatory policy prohibits write-up. The launcher, official executable and shader pack must belong to the prepared installation. Its data and cache must be the separate `fixture/data` and `fixture/cache` directories. Reparse points in the validated runtime and scratch paths are refused. The owner uses `--validation` for gameplay only after verifying the asset tree and the save backup.

The validation installation uses Windows Mandatory Integrity Control to protect medium-integrity assets from writes. Only the disposable launcher and the intended writable fixture directories receive low labels. Validate the label behavior with synthetic files and confirm that the actual game tree contains no reparse points or low-integrity objects before using it. Low integrity restricts writes. The test profile and environment select all writable save and cache paths separately.
