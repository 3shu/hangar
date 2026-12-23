mod core;
mod features;
mod platform;

use tauri::Manager;
use tauri_specta::{Builder, collect_commands, collect_events};

pub use crate::core::error::{AppError, AppResult};
use crate::core::locale::UiLanguage;
use crate::core::process::ProcessManager;
use crate::features::activity;
use crate::features::config;
use crate::features::repos;
use crate::features::servers;
use crate::features::terminal::{self, TerminalExited, session::Terminals};
use crate::features::transfers::{self, TransferFinished, TransferProgress, runner::Transfers};
use crate::features::tunnels::{self, supervisor::TunnelStatus, supervisor::Tunnels};
use crate::features::vpn::{self, service::Vpn, service::VpnStatus};
use crate::platform::launcher::{self, Launcher};
use crate::platform::windows;

/// Idioma de la interfaz según las preferencias del sistema (ADR-009).
#[tauri::command]
fn system_ui_language() -> UiLanguage {
    crate::core::locale::ui_language(&crate::core::locale::preferred_languages())
}

#[cfg(any(debug_assertions, test))]
const BINDINGS_PATH: &str = "../src/bindings/index.ts";

fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            system_ui_language,
            terminal::terminal_open,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_ack,
            terminal::terminal_attach,
            terminal::terminal_close,
            vpn::vpn_import,
            vpn::vpn_profiles,
            vpn::vpn_status,
            vpn::vpn_connect,
            vpn::vpn_disconnect,
            vpn::vpn_save_credentials_file,
            vpn::vpn_delete,
            vpn::vpn_has_credentials,
            vpn::vpn_forget_credentials,
            servers::server_list,
            servers::server_create,
            servers::server_update,
            servers::server_delete,
            servers::server_effective_config,
            servers::server_ssh_aliases,
            servers::server_check,
            servers::terminal_open_ssh,
            servers::key_list,
            servers::key_check,
            servers::key_register,
            servers::key_delete,
            tunnels::tunnel_list,
            tunnels::tunnel_create,
            tunnels::tunnel_update,
            tunnels::tunnel_delete,
            tunnels::tunnel_start,
            tunnels::tunnel_stop,
            transfers::transfer_list,
            transfers::transfer_start,
            transfers::transfer_cancel,
            repos::repo_list,
            repos::repo_add,
            repos::repo_delete,
            repos::repo_scan,
            repos::repo_status,
            repos::repo_sync,
            repos::repo_open_editor,
            repos::repo_open_terminal,
            windows::window_show_main,
            windows::app_quit,
            windows::terminal_window_open,
            launcher::launcher_hide,
            launcher::settings_shortcut,
            launcher::settings_set_shortcut,
            activity::activity_list,
            activity::activity_clear,
            activity::activity_retention,
            activity::activity_set_retention,
            config::config_export,
            config::config_import,
        ])
        .events(collect_events![
            TerminalExited,
            VpnStatus,
            TunnelStatus,
            TransferProgress,
            TransferFinished
        ])
        .typ::<AppError>()
}

/// Solo en desarrollo y en pruebas: la app compilada no genera código.
#[cfg(any(debug_assertions, test))]
fn export_bindings(builder: &Builder<tauri::Wry>) -> Result<(), Box<dyn std::error::Error>> {
    builder.export(specta_typescript::Typescript::default(), BINDINGS_PATH)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();
    #[cfg(debug_assertions)]
    export_bindings(&builder).expect("no se pudieron exportar los bindings");

    tauri::Builder::default()
        // Primero: un segundo lanzamiento solo muestra la ventana de esta instancia.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            windows::show_main(app)
        }))
        .manage(ProcessManager::default())
        .manage(Terminals::default())
        .plugin(launcher::plugin())
        .manage(Launcher::default())
        .on_window_event(windows::on_window_event)
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app)?;
            let guard = crate::core::logging::init(&app.path().app_log_dir()?)?;
            app.manage(guard);
            let data = app.path().app_data_dir()?;
            app.manage(crate::core::db::Db::open(&data)?);
            app.manage(servers::KeysRoot(data.join("keys")));
            let handle = app.handle().clone();
            let vpn_log = activity::VpnLog::default();
            let vpn = Vpn::new(data.join("vpn"), data.join("vpn-run"), move |s| {
                vpn_log.observe(&handle, &s);
                if let Err(e) = tauri_specta::Event::emit(&s, &handle) {
                    tracing::warn!(error = %e, "no se pudo emitir el estado de la VPN");
                }
            });
            vpn.reconcile();
            vpn.watch_network();
            app.manage(vpn);
            let handle = app.handle().clone();
            let pm = app.state::<ProcessManager>().inner().clone();
            app.manage(Tunnels::new(pm, move |s| {
                if let Some((action, status, detail)) = activity::tunnel_event(&s.state) {
                    let entity = Some(activity::Entity::Tunnel(s.id));
                    activity::record_app(
                        &handle,
                        activity::Module::Tunnel,
                        action,
                        status,
                        entity,
                        detail,
                    );
                }
                if let Err(e) = tauri_specta::Event::emit(&s, &handle) {
                    tracing::warn!(error = %e, "no se pudo emitir el estado del túnel");
                }
            }));
            tunnels::autostart(app.handle());
            transfers::reconcile(&app.state());
            windows::create_tray(app.handle())?;
            launcher::register_stored(app.handle());
            let pm = app.state::<ProcessManager>().inner().clone();
            app.manage(Transfers::new(pm));
            activity::start_pruning(app.handle().clone());
            tracing::info!(version = %app.package_info().version, "Hangar iniciado");
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Clic en el Dock con la ventana principal oculta.
            if let tauri::RunEvent::Reopen { .. } = event {
                windows::show_main(app);
            }
            if let tauri::RunEvent::Exit = event {
                // Antes que shutdown_all: un supervisor vivo relanzaría su ssh.
                if let Some(t) = app.try_state::<Tunnels>() {
                    t.stop_all();
                }
                // Quedan como canceladas en el historial.
                if let Some(t) = app.try_state::<Transfers>() {
                    t.cancel_all();
                }
                app.state::<ProcessManager>().shutdown_all();
                // Salir termina la VPN (spec 6.3): va por el socket, sin privilegios.
                if let Some(vpn) = app.try_state::<Vpn>() {
                    vpn.disconnect();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    /// Regenera `src/bindings`. CI falla si el archivo cambia sin commitear.
    #[test]
    fn export_bindings() {
        super::export_bindings(&super::specta_builder()).unwrap();
    }

    /// ADR-017: un comando fuera de la lista de `build.rs` quedaría rechazado por el
    /// ACL en tiempo de ejecución, sin que nada fallara al compilar.
    #[test]
    fn manifiesto_de_comandos_sincronizado() {
        fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
            let i = s.find(start).unwrap() + start.len();
            &s[i..i + s[i..].find(end).unwrap()]
        }
        let mut registered: Vec<&str> = between(include_str!("lib.rs"), "collect_commands![", "]")
            .split(',')
            .filter_map(|c| c.trim().rsplit("::").next().filter(|c| !c.is_empty()))
            .collect();
        let mut manifest: Vec<&str> = between(include_str!("../build.rs"), "&[\n", "];")
            .split(',')
            .map(|c| c.trim().trim_matches('"'))
            .filter(|c| !c.is_empty())
            .collect();
        registered.sort_unstable();
        manifest.sort_unstable();
        assert!(registered.len() > 50);
        assert_eq!(registered, manifest);
    }
}
