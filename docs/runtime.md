# Integração com VODKA 0.7.0

## O que o host expõe

O VODKA carrega as DLLs de `LARP_MODS_DIR` antes de mapear e iniciar o jogo. O momento do carregamento permite identificar a build do módulo, mas a imagem do jogo ainda não está disponível. O launcher mantém o painel de diagnóstico em seu próprio processo, associado à janela do VODKA. Isso mantém a janela do painel fora da busca do VODKA pela janela de apresentação. [Carregamento do título](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/apps/larp/src/main.rs#L292)

| Subsistema | Evidência no VODKA 0.7.0 | Consequência para a prova de dois jogadores |
| --- | --- | --- |
| Usuário da plataforma | O provedor XUser devolve um único usuário offline e a mesma identidade nas chamadas para adicionar ou procurar usuário. [xuser.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/modules/xuser.rs) | Um segundo controle ou slot XInput não cria uma identidade de gameplay. A identidade do P1 deve continuar disponível ao Modo História. |
| Entrada | O host lê vários controles físicos, mas oferece ao título um gamepad lógico e um teclado. [gameinput.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/modules/gameinput.rs) | Preservar as amostras físicas por dispositivo antes da junção e identificar um consumidor de entrada por personagem. |
| Jogador e câmera | O VODKA usa um ponteiro de jogador local ao decidir quando a entrada de veículos está ativa. O ajuste de FOV altera a lente selecionada na publicação final da câmera. [vehicle.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/vehicle.rs) · [first_person_fov.rs](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/apps/larp/src/first_person_fov.rs) | Investigar se a engine registra controladores de personagem adicionais sem alterar o ponteiro principal. Uma câmera de P2 precisa de contexto próprio e seleção de visibilidade própria. |
| Atualização e apresentação | A função de tick em gameplay envolve entrada, atualização e preparação dos desenhos. O renderer publica um token por frame e compõe os planos da imagem final. [Ganchos do título](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-game/src/hooks.rs) · [Apresentação](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/queue.rs) | Localizar a etapa que pode preparar e desenhar outra vista após a atualização. A prova precisa medir atualizações do mundo além de medir quadros apresentados. |

## Hipóteses

- **Contextos nativos.** Investigar o registro de entidades controláveis na engine. O provedor XUser singular ainda deixa em aberto o suporte a mais de um controlador de personagem na simulação.
- **Contextos do mod.** Guardar estado de entrada, câmera e seleção por jogador quando um subsistema global exigir estado separado. Isso depende de encontrar pontos de aplicação por entidade, com prioridade para movimento e câmera.
- **Integração híbrida.** A direção inicial é manter o contexto narrativo do P1 e usar os sistemas nativos por entidade onde houver evidência de que aceitam um segundo controlador. Estado de interface ou persistência próprio deve ser adicionado quando sua necessidade estiver demonstrada.

O modo `pairs` do LarpCity VR mostra uma técnica para produzir duas perspectivas em iterações sucessivas com o relógio retido na segunda. Para o split-screen, o teste deve observar execução de física, IA e scripts e confirmar a renderização de duas vistas do mesmo estado; relógio estacionário serve apenas como uma dessas observações. [Implementação do VR](https://github.com/BVRMods/larp-vr/blob/ff34545cb264384b3a064347eac0820cd559d490/crates/larp-gpu/src/vr/sixdof.rs)
