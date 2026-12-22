pub mod env;
pub mod session;
pub mod ssh;

use std::ffi::OsStr;
use std::path::Path;

use portable_pty::{CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::core::error::{AppError, AppResult, Msg};
use crate::core::process::ProcessManager;
use session::{Sink, TerminalError, Terminals};

/// Mayor pegado aceptado en una sola llamada; el frontend trocea lo que exceda.
const WRITE_MAX: usize = 1024 * 1024;

impl From<TerminalError> for AppError {
    fn from(e: TerminalError) -> Self {
        AppError::Internal(match e {
            TerminalError::NotFound(_) => Msg::SessionMissing,
            TerminalError::Exited(_) => Msg::SessionExited,
            TerminalError::InputFull(_) => Msg::InputFull,
            e => return AppError::internal(e),
        })
    }
}

/// El proceso de la sesión cerró el PTY. La salida se conserva hasta `terminal_close`.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct TerminalExited {
    pub id: u32,
}

pub(crate) fn size(cols: u16, rows: u16) -> AppResult<PtySize> {
    if !(1..=1000).contains(&cols) || !(1..=1000).contains(&rows) {
        return Err(AppError::internal(format!("tamaño {cols}x{rows}")));
    }
    Ok(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    })
}

/// `program` con el entorno del PTY (spec R3): TERM, locale UTF-8.
pub fn pty_command(program: impl AsRef<OsStr>) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(program);
    let lang = env::pty_lang(
        std::env::var("LANG").ok().as_deref(),
        &crate::core::locale::current_locale_id(),
        Path::new(env::LOCALE_DIR),
    );
    for (k, v) in env::pty_env(lang) {
        cmd.env(k, v);
    }
    cmd
}

/// Avisa al frontend de que la sesión terminó.
pub fn notify_exit(app: AppHandle) -> impl FnOnce(u32) + Send + 'static {
    move |id| {
        if let Err(e) = (TerminalExited { id }).emit(&app) {
            tracing::warn!(id, error = %e, "no se pudo avisar del fin de la sesión");
        }
    }
}

/// Abre la shell de login del usuario en un PTY. La salida llega por `output` como bytes.
#[tauri::command]
pub fn terminal_open(
    app: AppHandle,
    window: tauri::Window,
    pm: State<'_, ProcessManager>,
    terms: State<'_, Terminals>,
    cols: u16,
    rows: u16,
    output: Sink,
) -> AppResult<u32> {
    let size = size(cols, rows)?;
    let mut cmd = pty_command(env::login_shell());
    cmd.arg("-l");
    Ok(terms.open(window.label(), &pm, cmd, size, output, notify_exit(app))?)
}

#[tauri::command]
pub fn terminal_write(
    window: tauri::Window,
    terms: State<'_, Terminals>,
    id: u32,
    data: String,
) -> AppResult<()> {
    if data.len() > WRITE_MAX {
        return Err(AppError::internal(format!("{} bytes", data.len())));
    }
    Ok(terms.write(window.label(), id, data.into_bytes())?)
}

#[tauri::command]
pub fn terminal_resize(
    window: tauri::Window,
    terms: State<'_, Terminals>,
    id: u32,
    cols: u16,
    rows: u16,
) -> AppResult<()> {
    Ok(terms.resize(window.label(), id, size(cols, rows)?)?)
}

/// Bytes ya pintados por xterm.js (callback de `write`), para el control de flujo.
#[tauri::command]
pub fn terminal_ack(
    window: tauri::Window,
    terms: State<'_, Terminals>,
    id: u32,
    bytes: u32,
) -> AppResult<()> {
    Ok(terms.ack(window.label(), id, bytes as usize)?)
}

/// Conecta un Channel nuevo a una sesión viva y reenvía su buffer (ADR-003).
#[tauri::command]
pub fn terminal_attach(
    window: tauri::Window,
    terms: State<'_, Terminals>,
    id: u32,
    output: Sink,
) -> AppResult<()> {
    Ok(terms.attach(window.label(), id, output)?)
}

/// Termina la sesión. Asíncrono: la terminación ordenada puede tardar segundos.
#[tauri::command]
pub async fn terminal_close(app: AppHandle, window: tauri::Window, id: u32) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Terminals>()
            .close(window.label(), id, &app.state::<ProcessManager>())
    })
    .await
    .map_err(AppError::internal)??;
    Ok(())
}
