pub mod import;
pub mod management;
pub mod profile;
pub mod service;

use std::path::PathBuf;

use tauri::State;

use crate::core::error::{AppError, AppResult};
use import::ImportError;
use service::{Credentials, Vpn, VpnError, VpnStatus};

impl From<VpnError> for AppError {
    fn from(e: VpnError) -> Self {
        match e {
            VpnError::UnknownProfile(_) | VpnError::AuthFile | VpnError::InUse => {
                AppError::InvalidArgument(e.to_string())
            }
            e => AppError::Internal(e.to_string()),
        }
    }
}

impl From<ImportError> for AppError {
    fn from(e: ImportError) -> Self {
        let list = |f: &[profile::Finding]| {
            f.iter()
                .map(|f| format!("línea {}: {}", f.line, f.directive))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match &e {
            ImportError::NeedsConfirmation(f) => AppError::NeedsConfirmation(list(f)),
            ImportError::Forbidden(f) => AppError::InvalidArgument(format!("{e}: {}", list(f))),
            _ => AppError::InvalidArgument(e.to_string()),
        }
    }
}

#[derive(Debug, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub id: String,
    /// Archivo de credenciales en texto plano del original, para ofrecer migrarlo.
    pub credentials_file: Option<String>,
}

/// Importa un `.ovpn`. Si ejecuta programas, falla con `NeedsConfirmation` hasta
/// repetirla con `allowScripts` (los scripts igualmente no se ejecutan: ADR-001).
#[tauri::command]
pub fn vpn_import(
    vpn: State<'_, Vpn>,
    path: String,
    allow_scripts: bool,
) -> AppResult<ImportResult> {
    let path = PathBuf::from(path);
    if !path.is_absolute() || path.extension().is_none_or(|e| e != "ovpn") {
        return Err(AppError::InvalidArgument(
            "se espera la ruta absoluta de un .ovpn".into(),
        ));
    }
    let imp = import::import(&path, vpn.root(), allow_scripts)?;
    let id = imp
        .dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    tracing::info!(id, scripts = imp.findings.len(), "perfil VPN importado");
    Ok(ImportResult {
        id,
        credentials_file: imp.credentials_file.map(|p| p.display().to_string()),
    })
}

#[tauri::command]
pub fn vpn_profiles(vpn: State<'_, Vpn>) -> Vec<String> {
    vpn.profiles()
}

#[tauri::command]
pub fn vpn_status(vpn: State<'_, Vpn>) -> VpnStatus {
    vpn.status()
}

/// Pide la contraseña de administrador (ADR-001). Sin `password` usa la de Keychain;
/// con `remember` la guarda allí. `otp` es para `static-challenge` y nunca se guarda.
#[tauri::command]
pub fn vpn_connect(
    vpn: State<'_, Vpn>,
    id: String,
    username: Option<String>,
    password: Option<String>,
    otp: Option<String>,
    remember: bool,
) -> AppResult<()> {
    let creds = password.map(|password| Credentials {
        username,
        password,
        otp: None,
    });
    Ok(vpn.connect(&id, creds, otp, remember)?)
}

#[tauri::command]
pub fn vpn_disconnect(vpn: State<'_, Vpn>) {
    vpn.disconnect();
}

/// Migra un archivo `auth-user-pass` a Keychain. El original no se toca.
#[tauri::command]
pub fn vpn_save_credentials_file(vpn: State<'_, Vpn>, id: String, path: String) -> AppResult<()> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(AppError::InvalidArgument(
            "se espera una ruta absoluta".into(),
        ));
    }
    Ok(vpn.save_credentials_file(&id, &path)?)
}

/// Si el perfil tiene credenciales en Keychain. Nunca devuelve el secreto.
#[tauri::command]
pub fn vpn_has_credentials(vpn: State<'_, Vpn>, id: String) -> AppResult<bool> {
    Ok(vpn.has_credentials(&id)?)
}

/// Borra de Keychain las credenciales del perfil; el perfil se conserva.
#[tauri::command]
pub fn vpn_forget_credentials(vpn: State<'_, Vpn>, id: String) -> AppResult<()> {
    Ok(vpn.forget_credentials(&id)?)
}

/// Borra la copia importada del perfil y sus credenciales en Keychain.
#[tauri::command]
pub fn vpn_delete(vpn: State<'_, Vpn>, id: String) -> AppResult<()> {
    Ok(vpn.delete_profile(&id)?)
}
