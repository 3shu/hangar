//! Launcher y atajo global (ADR-014).

use std::str::FromStr;
use std::sync::Mutex;
use std::time::Instant;

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager, PhysicalPosition, Runtime, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

use super::windows::show_focused;
use crate::core::db::Db;
use crate::core::error::{AppResult, Msg};

pub const LAUNCHER: &str = "launcher";
const KEY: &str = "launcher.shortcut";
const DEFAULT: &str = "CmdOrCtrl+Shift+K";

/// Atajo registrado y momento de la última pulsación (para medir la apertura).
#[derive(Default)]
pub struct Launcher {
    current: Mutex<Option<Shortcut>>,
    pressed_at: Mutex<Option<Instant>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Texto del usuario → atajo. Exige un modificador; sin teclas multimedia, que en
/// macOS necesitarían permiso de Accesibilidad (ADR-014).
pub(crate) fn parse(text: &str) -> Result<Shortcut, Msg> {
    let s = Shortcut::from_str(text.trim()).map_err(|_| Msg::ShortcutInvalid)?;
    let media = matches!(
        s.key,
        Code::MediaPlayPause
            | Code::MediaTrackNext
            | Code::MediaTrackPrevious
            | Code::MediaFastForward
            | Code::MediaRewind
    );
    if s.mods.is_empty() || media {
        return Err(Msg::ShortcutInvalid);
    }
    Ok(s)
}

fn stored(c: &Connection) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |r| {
        r.get(0)
    })
    .optional()
}

fn store(c: &Connection, value: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [KEY, value],
    )
    .map(drop)
}

fn internal(e: impl std::fmt::Display) -> Msg {
    Msg::Internal {
        text: e.to_string(),
    }
}

/// Plugin del atajo: cada pulsación muestra u oculta el launcher.
pub fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app);
            }
        })
        .build()
}

/// Registra el atajo guardado (o el de fábrica). Si falla, la app arranca igual.
pub fn register_stored<R: Runtime>(app: &AppHandle<R>) {
    let text = stored(&app.state::<Db>().conn())
        .inspect_err(|e| tracing::warn!(error = %e, "no se pudo leer el atajo guardado"))
        .ok()
        .flatten()
        .unwrap_or_else(|| DEFAULT.to_owned());
    let Ok(s) = parse(&text) else {
        tracing::warn!(shortcut = %text, "atajo guardado inválido");
        return;
    };
    match app.global_shortcut().register(s) {
        Ok(()) => *lock(&app.state::<Launcher>().current) = Some(s),
        Err(e) => tracing::warn!(error = %e, shortcut = %text, "no se pudo registrar el atajo"),
    }
}

fn toggle<R: Runtime>(app: &AppHandle<R>) {
    let Some(w) = app.get_webview_window(LAUNCHER) else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    *lock(&app.state::<Launcher>().pressed_at) = Some(Instant::now());
    // En la pantalla del cursor, centrado y a un cuarto de la altura.
    if let (Ok(p), Ok(size)) = (app.cursor_position(), w.outer_size())
        && let Ok(Some(m)) = app.monitor_from_point(p.x, p.y)
    {
        let (mp, ms) = (m.position(), m.size());
        let x = mp.x + (ms.width.saturating_sub(size.width) / 2) as i32;
        let y = mp.y + (ms.height / 4) as i32;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    show_focused(w);
}

/// El launcher tomó el foco: registra el tiempo desde el atajo (ADR-014, punto 7).
pub fn opened<R: Runtime>(app: &AppHandle<R>) {
    if let Some(t) = lock(&app.state::<Launcher>().pressed_at).take() {
        tracing::info!(ms = t.elapsed().as_millis() as u64, "launcher abierto");
    }
}

/// Oculta el launcher (Esc o tras ejecutar una acción).
#[tauri::command]
pub fn launcher_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LAUNCHER) {
        let _ = w.hide();
    }
}

#[derive(Debug, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutSetting {
    /// Texto del atajo, p. ej. `shift+super+KeyK`.
    pub shortcut: Option<String>,
    /// `false` si el registro falló al arrancar: el atajo no funciona.
    pub registered: bool,
}

#[tauri::command]
pub fn settings_shortcut(launcher: State<'_, Launcher>) -> ShortcutSetting {
    let current = *lock(&launcher.current);
    ShortcutSetting {
        shortcut: current.map(|s| s.into_string()),
        registered: current.is_some(),
    }
}

/// Cambia el atajo. Registra el nuevo antes de soltar el anterior: si falla, el
/// anterior sigue activo.
#[tauri::command]
pub fn settings_set_shortcut(
    app: AppHandle,
    db: State<'_, Db>,
    launcher: State<'_, Launcher>,
    shortcut: String,
) -> AppResult<ShortcutSetting> {
    let new = parse(&shortcut)?;
    let old = *lock(&launcher.current);
    if old != Some(new) {
        let gs = app.global_shortcut();
        gs.register(new).map_err(|e| Msg::Raw {
            text: e.to_string(),
        })?;
        if let Err(e) = store(&db.conn(), &new.into_string()) {
            let _ = gs.unregister(new);
            return Err(internal(e).into());
        }
        if let Some(old) = old
            && let Err(e) = gs.unregister(old)
        {
            tracing::warn!(error = %e, "no se pudo soltar el atajo anterior");
        }
        *lock(&launcher.current) = Some(new);
    }
    Ok(settings_shortcut(launcher))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;

    #[test]
    fn acepta_atajos_con_modificador() {
        assert!(parse(DEFAULT).is_ok());
        assert!(parse(" Alt+Space ").is_ok());
    }

    #[test]
    fn rechaza_sin_modificador_multimedia_o_mal_escrito() {
        for t in ["K", "Shift+MediaPlayPause", "Cmd+", "Hyper+K", ""] {
            assert!(parse(t).is_err(), "{t}");
        }
    }

    #[test]
    fn el_texto_guardado_vuelve_a_leerse() {
        let s = parse(DEFAULT).unwrap();
        assert_eq!(parse(&s.into_string()).unwrap(), s);
    }

    #[test]
    fn guarda_y_sobrescribe() {
        let c = test_conn();
        assert_eq!(stored(&c).unwrap(), None);
        store(&c, "a").unwrap();
        store(&c, "b").unwrap();
        assert_eq!(stored(&c).unwrap().as_deref(), Some("b"));
    }
}
