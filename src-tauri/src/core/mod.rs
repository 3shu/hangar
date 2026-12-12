#[cfg_attr(
    not(test),
    expect(dead_code, reason = "lo usan el PTY y el diagnóstico de Ajustes")
)]
pub mod binaries;
pub mod db;
pub mod error;
pub mod locale;
pub mod logging;
pub mod process;
