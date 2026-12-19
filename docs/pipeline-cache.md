# Cache oficial da versão 0.8.1

A build atual usa o executável oficial e o cache do perfil do VODKA. A [implementação do manifesto v2](https://github.com/skuza-oss/vodka/blob/da4549a766325faecbd58d7c0b830b1614d2b44b/crates/larp-gpu/src/pipeline/manifest.rs) mantém um arquivo por identidade. O caminho de mods participa da identidade, portanto as atualizações substituem o conteúdo de `runtime/split/active` e preservam o nome da pasta. O adaptador usa `runtime/host-input`.

Na primeira execução, o Coop pode ter de mapear os binários existentes mesmo quando o launcher oficial já tem um manifesto. Compare `skipped_with_blob`, `loaded_with_blob`, `made_without`, `refused` e `damaged` no log de inicialização. O indicador de progresso sozinho não mede recompilações. A opção `--check` só verifica o caminho e a presença do índice.

## Histórico do patch para 0.7.0

A seção abaixo descreve o port anterior. A integração atual dispensa esse patch.

O VODKA 0.7.0 grava em `warm-manifest-v1.bin` o mapeamento entre as chaves dos pipelines do jogo e os binários D3D12. O arquivo aceita uma única identidade. Quando dois launchers criam identidades diferentes no mesmo cache, a gravação de um substitui o mapa do outro. O VODKA então volta a descrever os pipelines para localizar os binários existentes. [Implementação na versão 0.7.0](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/pipeline/manifest.rs)

O patch grava um manifesto por identidade e deixa o arquivo anterior disponível para a versão original. Os caminhos de descoberta de mods e as opções de entrada podem variar dentro da mesma identidade. A gravação periódica também passa a salvar mapeamentos recuperados de binários existentes, mesmo quando a sessão não gera binários novos.

O cache DXIL de shaders e os binários D3D12 continuam sob `LARP_CACHE_DIR`. O nome de cada binário D3D12 deriva da assinatura raiz, do DXIL e do estado do pipeline. Uma nova build pode precisar reconstruir o mapa e reprocessar traduções. Os binários compatíveis continuam disponíveis pelo nome existente. O VODKA valida o conteúdo do binário ao carregar e aciona a criação sem binário quando o D3D12 rejeita a versão armazenada. [Cache D3D12 da versão 0.7.0](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/pipeline/blobs.rs)

| Variável | Comportamento na versão 0.7.0 |
| --- | --- |
| `LARP_CACHE_DIR` | Raiz do cache. Na ausência de configuração, usa a pasta portátil existente ou cai em `%LOCALAPPDATA%\larp\cache`. |
| `LARP_WARM_MANIFEST` | Ligado por padrão. `0` desliga o manifesto. `verify` recalcula o nome dos binários para conferir os mapeamentos. |
| `LARP_PIPELINE_CACHE_DIR` | Sem implementação nesta versão. O host deriva a pasta de pipelines de `LARP_CACHE_DIR`. |
| `LARP_LAZY_PIPELINES` | Com `1`, reduz a fila inicial aos grupos priorizados pelo VODKA. Use `0` para medir o reaproveitamento com a preparação completa. |

## Compilar e verificar

No Windows com Rust 1.98.1 e MSVC x64, execute a partir da raiz deste projeto.

```powershell
$patch = (Resolve-Path patches/vodka-0.7.0-pipeline-cache.patch).Path
git clone --branch v0.7.0 --depth 1 https://github.com/skuza-oss/vodka.git
Set-Location vodka
git apply --check $patch
git apply $patch
cargo +1.98.1 test --locked -p larp-gpu --lib pipeline::manifest::tests
$env:RUSTFLAGS = '-C target-cpu=x86-64-v3'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '1'
cargo +1.98.1 build --release --locked -p larp --bin vodka --target x86_64-pc-windows-msvc
```

Use `target/x86_64-pc-windows-msvc/release/vodka.exe` com os componentes da instalação 0.7.0. Aponte o launcher para essa instalação e mantenha o caminho absoluto do cache existente. O primeiro início com o executável recompilado pode aquecer os índices novamente.

## Conferir três inicializações

Inicie pelo mesmo launcher, carregue o mesmo save e feche pelo menu entre as três execuções. Mantenha o perfil gráfico, o driver e `LARP_LAZY_PIPELINES` constantes. Registre o tempo do clique até o primeiro comando aceito e leia as linhas abaixo no log.

| Registro | Medida |
| --- | --- |
| `pipeline warm manifest: checked` | Origem do manifesto e entradas lidas |
| `pipelines: startup queue drained` | Total processado, quantos foram pulados por já existir um binário e quantos foram pulados pelo manifesto |
| `pipeline blobs: startup cache results` | PSOs recriados com binário aceito, PSOs criados sem binário fornecido e contagem de ausências, danos e recusas |
| `pipelines: the title's render phases are built` | Espera do jogo pela fila na preparação das fases de renderização |

O percentual de reaproveitamento observado pelo VODKA é a soma de `skipped_with_blob` e `loaded_with_blob`, dividida por essa soma mais `created_without_blob`. `manifest_skipped` já está incluído em `skipped_with_blob`. O driver pode atender uma criação sem binário fornecido usando o cache próprio. A contagem registra a interface D3D12 e a compilação efetiva exige instrumentação do driver.
