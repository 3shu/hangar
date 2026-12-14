//! Bandeja, ventana compacta y ventanas de terminal (ADR-013).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, Rect, Runtime, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::core::db::Db;
use crate::core::error::{AppResult, Msg};
use crate::core::process::ProcessManager;
use crate::features::servers;
use crate::features::terminal::session::Terminals;

pub const MAIN: &str = "main";
pub const COMPACT: &str = "compact";
const TERM_PREFIX: &str = "term-";

/// Sesión PTY de cada ventana de terminal: se cierra con la ventana.
#[derive(Default)]
pub struct TermWindows(Mutex<HashMap<String, u32>>);

impl TermWindows {
    /// Liga `term` a la ventana si es una ventana de terminal.
    pub fn bind(&self, window: &str, term: u32) {
        if window.starts_with(TERM_PREFIX) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(window.to_owned(), term);
        }
    }

    fn take(&self, window: &str) -> Option<u32> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(window)
    }
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window(MAIN) {
        // Fallos de AppKit sin consecuencia: la ventana sigue donde estaba.
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Esquina superior izquierda de una ventana de `width` centrada bajo el icono.
fn below_icon(rect: &Rect, width: u32) -> PhysicalPosition<i32> {
    let pos = rect.position.to_physical::<f64>(1.0);
    let size = rect.size.to_physical::<f64>(1.0);
    PhysicalPosition::new(
        (pos.x + size.width / 2.0 - f64::from(width) / 2.0).round() as i32,
        (pos.y + size.height).round() as i32,
    )
}

fn toggle_compact<R: Runtime>(app: &AppHandle<R>, rect: &Rect) {
    let Some(w) = app.get_webview_window(COMPACT) else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    if let Ok(size) = w.outer_size() {
        let _ = w.set_position(below_icon(rect, size.width));
    }
    show_focused(w);
}

/// Muestra la ventana y le da el foco. macOS a veces no activa la app al primer
/// intento (sobre todo al cambiar de pantalla): sin foco no se escribe en ella ni se
/// oculta al perderlo.
/// Con otra app al frente, el primer intento casi siempre falla porque la app aún no
/// está activa; uno a los 15 ms ya funciona (medido con el launcher, ADR-014).
/// ponytail: reintentos por tiempo; un NSPanel no activante si siguen fallando (ADR-013).
pub fn show_focused<R: Runtime>(w: WebviewWindow<R>) {
    let _ = w.show();
    let _ = w.set_focus();
    std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(15));
            if !w.is_visible().unwrap_or(false) || w.is_focused().unwrap_or(true) {
                return;
            }
            tracing::info!(window = w.label(), "la ventana no tomó el foco: reintento");
            let _ = w.set_focus();
        }
    });
}

pub fn create_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id("hangar").tooltip("Hangar");
    // ponytail: icono de la app, no un template monocromo (ADR-013).
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            rect,
            ..
        } = event
        {
            toggle_compact(tray.app_handle(), &rect);
        }
    })
    .build(app)?;
    Ok(())
}

/// Ventana principal: cerrar la oculta. Compacta y launcher: perder el foco las oculta.
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    match (window.label(), event) {
        (MAIN, tauri::WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            let _ = window.hide();
        }
        (COMPACT | super::launcher::LAUNCHER, tauri::WindowEvent::Focused(false)) => {
            let _ = window.hide();
        }
        (super::launcher::LAUNCHER, tauri::WindowEvent::Focused(true)) => {
            super::launcher::opened(window.app_handle());
        }
        (label, tauri::WindowEvent::Destroyed) => {
            let app = window.app_handle();
            if let Some(term) = app.state::<TermWindows>().take(label)
                && let Err(e) = app
                    .state::<Terminals>()
                    .close(term, &app.state::<ProcessManager>())
            {
                tracing::warn!(error = %e, term, "no se pudo cerrar la terminal de la ventana");
            }
        }
        _ => {}
    }
}

/// Muestra la ventana principal (desde la ventana compacta).
#[tauri::command]
pub fn window_show_main(app: AppHandle) {
    show_main(&app);
}

/// Sale de la app por el mismo camino que ⌘Q: cierra procesos y VPN.
#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

/// Abre una ventana con una sesión ssh al servidor `id`.
#[tauri::command]
pub fn terminal_window_open(app: AppHandle, db: State<'_, Db>, id: u32) -> AppResult<()> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let name = servers::store::get(&db.conn(), id)?.data.name;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    // La vista lee el id del servidor de la etiqueta: `term-<id>-<n>`.
    let label = format!("{TERM_PREFIX}{id}-{n}");
    let w: WebviewWindow = WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
        .title(&name)
        .inner_size(820.0, 520.0)
        .min_inner_size(400.0, 240.0)
        .build()
        .map_err(|e| Msg::Internal {
            text: e.to_string(),
        })?;
    let _ = w.set_focus();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{PhysicalSize, Position, Size};

    #[test]
    fn centra_bajo_el_icono() {
        let rect = Rect {
            position: Position::Physical(PhysicalPosition::new(1000, 0)),
            size: Size::Physical(PhysicalSize::new(40, 48)),
        };
        assert_eq!(below_icon(&rect, 320), PhysicalPosition::new(860, 48));
    }

    #[test]
    fn solo_liga_ventanas_de_terminal() {
        let w = TermWindows::default();
        w.bind("main", 1);
        w.bind("term-3-1", 2);
        assert_eq!(w.take("main"), None);
        assert_eq!(w.take("term-3-1"), Some(2));
        assert_eq!(w.take("term-3-1"), None);
    }
}
