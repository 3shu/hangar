# Hangar

App de macOS que une VPN, servidores SSH, terminales, túneles, transferencias y repos Git sobre un solo motor local en Rust. Diseño: [`hangar-spec-v2.md`](hangar-spec-v2.md).

## Requisitos
macOS 13+ en Apple Silicon, Xcode CLT, [Rust](https://rustup.rs) y Node 24 con pnpm.

## Desarrollo
```sh
pnpm install
pnpm run prepare     # activa el hook de pre-commit contra secretos
pnpm tauri dev
```
`pnpm tauri build` firma con un certificado Apple Development ([ADR-008](docs/adr/008-identidad-de-firma.md)); sin él, `pnpm tauri build --no-sign`.

Para conectar la VPN con Touch ID, actívalo una vez para `sudo` ([ADR-019](docs/adr/019-touch-id-vpn.md)); sin eso, se pide la contraseña.

Las reglas del proyecto y los comandos de verificación están en [`CLAUDE.md`](CLAUDE.md). Las decisiones, en [`docs/adr/`](docs/adr/).
