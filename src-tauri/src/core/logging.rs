use std::io::{self, Write};
use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

use crate::core::redact::redact;

/// Logs a stderr y a archivo diario rotado (14 días) en `log_dir`, ambos redactados.
/// El guard debe vivir mientras viva la app, o se pierden líneas al salir.
pub fn init(log_dir: &Path) -> Result<WorkerGuard, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(log_dir)?; // el appender poda archivos antes de crear el directorio
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("hangar")
        .filename_suffix("log")
        .max_log_files(14)
        .build(log_dir)?;
    let (file, guard) = tracing_appender::non_blocking(appender);

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        // Sin ANSI: los códigos de color separarían `campo` de `=valor` y la redacción fallaría.
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(Redacting(io::stderr)),
        )
        .with(fmt::layer().with_ansi(false).with_writer(Redacting(file)))
        .try_init()?;
    Ok(guard)
}

/// Pasa cada evento por `redact` antes de escribirlo (ADR-015). `fmt` formatea el
/// evento entero y lo escribe con un solo `write_all`, así que ningún patrón se parte.
pub struct Redacting<M>(pub M);

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Redacting<M> {
    type Writer = RedactingWriter<M::Writer>;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter(self.0.make_writer())
    }
}

pub struct RedactingWriter<W>(W);

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .write_all(redact(&String::from_utf8_lossy(buf)).as_bytes())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
