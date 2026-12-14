pub mod import;
pub mod management;
pub mod profile;
pub mod service;

use crate::core::db::Db;
use crate::features::activity::{self as act, Action, Entity, Module, Status};
use std::path::PathBuf;

use tauri::State;

use crate::core::error::{AppError, AppResult, Msg};
use import::ImportError;
use profile::ProfileError;
use service::{Credentials, Vpn, VpnError, VpnStatus};

impl From<VpnError> for AppError {
    fn from(e: VpnError) -> Self {
        match e {
            VpnError::UnknownProfile(_) => Msg::NotFound.into(),
            VpnError::AuthFile => Msg::AuthFile.into(),
            VpnError::InUse => Msg::ProfileInUse.into(),
            VpnError::Busy => AppError::Internal(Msg::VpnBusy),
            VpnError::Forbidden => AppError::Internal(Msg::ProfileForbidden { findings: vec![] }),
            VpnError::NoBinary => AppError::Internal(Msg::BinaryMissing {
                name: "openvpn".into(),
            }),
            VpnError::Profile(e) => e.into(),
            VpnError::Credentials(_) => Msg::CredentialNewline.into(),
            VpnError::Keychain(e) => AppError::Internal(Msg::raw(e.to_string())),
            e => AppError::internal(e),
        }
    }
}

impl From<ImportError> for AppError {
    fn from(e: ImportError) -> Self {
        AppError::InvalidArgument(match e {
            ImportError::NeedsConfirmation(findings) => {
                return AppError::NeedsConfirmation(vec![Msg::ProfileScripts { findings }]);
            }
            ImportError::Forbidden(findings) => Msg::ProfileForbidden { findings },
            ImportError::Parse(e) => return e.into(),
            ImportError::Unsupported { directive, line } => Msg::ProfileUnsupported {
                line: line as u32,
                directive,
            },
            ImportError::NotFile(p) => Msg::PathNotFile {
                path: p.display().to_string(),
            },
            ImportError::TooLarge(p) => Msg::FileTooLarge {
                path: p.display().to_string(),
            },
            ImportError::File { path, reason } => Msg::raw(format!("{}: {reason}", path.display())),
            ImportError::NotUtf8 => Msg::ProfileNotUtf8,
            ImportError::Io(e) => return AppError::internal(e),
        })
    }
}

impl From<ProfileError> for AppError {
    fn from(e: ProfileError) -> Self {
        AppError::InvalidArgument(match e {
            ProfileError::UnclosedBlock { line, name } => Msg::UnclosedBlock {
                line: line as u32,
                name,
            },
            ProfileError::StrayClose { line, name } => Msg::StrayClose {
                line: line as u32,
                name,
            },
            ProfileError::Quote(line) => Msg::UnclosedQuote { line: line as u32 },
        })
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
    db: State<'_, Db>,
    vpn: State<'_, Vpn>,
    path: String,
    allow_scripts: bool,
) -> AppResult<ImportResult> {
    let path = PathBuf::from(path);
    if !path.is_absolute() || path.extension().is_none_or(|e| e != "ovpn") {
        return Err(Msg::OvpnPathExpected.into());
    }
    let imp = import::import(&path, vpn.root(), allow_scripts)?;
    let id = imp
        .dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    tracing::info!(id, scripts = imp.findings.len(), "perfil VPN importado");
    act::record(
        &db,
        Module::Vpn,
        Action::Imported,
        Status::Ok,
        Some(Entity::Name(id.clone())),
        None,
    );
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
        return Err(Msg::PathNotAbsolute.into());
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
pub fn vpn_delete(db: State<'_, Db>, vpn: State<'_, Vpn>, id: String) -> AppResult<()> {
    vpn.delete_profile(&id)?;
    act::record(
        &db,
        Module::Vpn,
        Action::Deleted,
        Status::Info,
        Some(Entity::Name(id)),
        None,
    );
    Ok(())
}
