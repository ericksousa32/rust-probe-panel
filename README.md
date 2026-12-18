# rust-probe-panel

Ferramenta para Linux, escrita em Rust, que reúne **inventário de hardware e software**, **telemetria de sensores em tempo real**, **benchmarks reprodutíveis** e **testes de estresse**, tudo numa interface desktop única.

> **Status: Etapa 1, fundação.** A interface mostra **dados de exemplo (mock)**. Ainda não há leitura real de sensores, benchmarks ou estresse, que virão nas Etapas 2 a 6.

## Arquitetura

O projeto é um workspace Cargo com um crate por responsabilidade. A interface fica separada dos workers, para que uma carga térmica ou de memória não trave a tela.

| Crate | Responsabilidade |
|-------|------------------|
| `model` | Tipos compartilhados em `serde`: inventário, amostras temporais, resultados de teste e formato do relatório. |
| `core-info` | Inventário estático de hardware, kernel, drivers e ambiente gráfico. |
| `telemetry` | Coleta de temperaturas, clocks, tensões, ventoinhas e uso, com histórico circular. |
| `stress` | Orquestrador de cargas (CPU, RAM, GPU, armazenamento) com cancelamento limpo e watchdog. |
| `bench` | Suítes de benchmark (memória, CPU, armazenamento) com estatísticas e metadados do ambiente. |
| `report` | Exportação e comparação de relatórios (JSON agora; Markdown e HTML depois). |
| `ui` | Interface desktop em `egui`/`eframe`, gera o binário `rust-probe-panel`. |

## Roadmap

1. **Fundação do workspace e modelo de dados** (atual): esqueleto, tipos, relatórios e shell da interface.
2. **Inventário estático:** CPU, memória, placa-mãe, armazenamento, PCIe e software.
3. **Telemetria em tempo real:** leitura de `/sys`, `/proc` e `hwmon`, com detecção de throttling.
4. **Benchmarks reprodutíveis:** CPU, largura de banda e latência de memória, e I/O em diretórios de teste explícitos.
5. **Estresse:** CPU, RAM (com verificação de integridade) e GPU, com limite de temperatura e parada automática.
6. **Relatórios e empacotamento:** snapshots, comparação entre execuções, modo CLI e documentação de permissões.

## Como compilar e testar

Os testes rodam em container descartável, sem instalar nada no sistema. A flag `--locked` garante que o `Cargo.lock` seja respeitado:

```sh
podman run --rm -v "$PWD":/src:ro,Z -w /src \
  -e CARGO_TARGET_DIR=/tmp/target \
  docker.io/library/rust:latest \
  sh -c 'rustup component add rustfmt clippy && \
         cargo fmt --all -- --check && \
         cargo clippy --workspace --all-targets --locked -- -D warnings && \
         cargo test --workspace --locked'
```

- A versão mínima do Rust (MSRV) é **1.85**, definida em `rust-version` no `Cargo.toml`.
- O build não exige bibliotecas de desenvolvimento do sistema.

## Como rodar a interface

Para **abrir a janela** no host, é preciso ter estas bibliotecas em tempo de execução:

- `libxkbcommon`
- bibliotecas Wayland (`libwayland-client`)
- `libGL` (driver de OpenGL do sistema)

Depois, no diretório do projeto, com Rust instalado:

```sh
cargo run -p ui --release --locked
```

**Privilégios:** a interface não deve rodar como `root`. Leituras privilegiadas futuras (por exemplo, SMBIOS/DMI ou SMART de NVMe) vão para um helper curto e separado, com permissão limitada (polkit ou capabilities).

## Licença

GPL-3.0-only. Veja [LICENSE](LICENSE).
