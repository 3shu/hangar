use std::fmt::Display;

use serde::{Deserialize, Serialize};

use crate::features::vpn::profile::Finding;

/// Texto para el usuario como código y datos; el frontend lo traduce (ADR-012).
/// Una variante nueva necesita sus entradas en `src/i18n/en.ts` y `es.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum Msg {
    /// Salida de otra herramienta (git, ssh, rsync, openvpn, el sistema), tal cual.
    Raw {
        text: String,
    },
    /// Fallo inesperado (SQLite, E/S, un error de programación).
    Internal {
        text: String,
    },
    NotFound,
    BinaryMissing {
        name: String,
    },

    PathInvalid,
    PathNotAbsolute,
    PathMissing,
    FolderMissing,
    PathNotUtf8,
    PathNotFile {
        path: String,
    },
    FileTooLarge {
        path: String,
    },
    NameLength,

    DuplicateServer,
    ServerMissing,
    ServerHasTunnels,
    VpnProfileInvalid,
    VpnProfileMissing,
    NotesTooLong,
    AliasInvalid,
    HostInvalid,
    PortRange,
    UserInvalid,
    UserRequiredWithKey,
    SshConfigFailed {
        text: String,
    },
    KeyMissing,
    DuplicateKey,
    KeyInUse,
    NotAKey,
    /// Confirmación: permisos amplios en una llave (`mode` en octal, p. ej. `0644`).
    KeyPerms {
        path: String,
        mode: String,
    },

    DuplicateRepo,
    NotARepo,
    GitTimeout,
    GitFailed,
    VscodeFailed,

    ListenPortRange,
    SocksNoTarget,
    TargetHostInvalid,
    TargetPortRange,
    TargetMissing,
    TunnelRunning,
    PortInUse,

    RsyncUnsupported,
    RemoteEmpty,
    Quote,
    /// Confirmación: transferencia a un servidor de Production.
    ProductionTransfer {
        server: String,
    },
    /// Confirmación: la descarga sobrescribe algo local.
    Overwrites {
        path: String,
    },
    HostKeyUnknown,
    HostKeyChanged,
    AuthFailed,
    RsyncFailed,
    TransferInterrupted,

    SessionMissing,
    SessionExited,
    InputFull,

    VpnBusy,
    OvpnPathExpected,
    ProfileForbidden {
        findings: Vec<Finding>,
    },
    /// Confirmación: el perfil ejecuta programas (que no se ejecutarán).
    ProfileScripts {
        findings: Vec<Finding>,
    },
    ProfileUnsupported {
        line: u32,
        directive: String,
    },
    ProfileNotUtf8,
    UnclosedBlock {
        line: u32,
        name: String,
    },
    StrayClose {
        line: u32,
        name: String,
    },
    UnclosedQuote {
        line: u32,
    },
    AuthFile,
    ProfileInUse,
    CredentialNewline,
    VpnAwaitingAuth,
    VpnNoNetwork,
    VpnAuthCanceled,
    VpnStartFailed {
        text: String,
    },
    VpnNoManagement {
        text: String,
    },
    VpnMissingCode {
        kind: String,
    },
    VpnMissingCredentials {
        kind: String,
    },
    VpnCredentialsRejected {
        kind: String,
    },
    /// Atajo que no se puede usar: sin modificador, tecla multimedia o mal escrito.
    ShortcutInvalid,
    /// Retención de la actividad fuera de 1 a 3650 días.
    RetentionRange,

    /// El archivo no es una configuración de Hangar en una versión conocida.
    ConfigInvalid,
    ConfigPathExpected,
    /// Avisos de la importación (ADR-016): el elemento se omitió o entró incompleto.
    ImportItemInvalid {
        name: String,
    },
    ImportKeyMissing {
        name: String,
    },
    ImportServerNoKey {
        server: String,
    },
    ImportVpnMissing {
        server: String,
        profile: String,
    },
    ImportRepoMissing {
        path: String,
    },
}

impl Msg {
    /// Salida de otra herramienta, ya redactada (ADR-015).
    pub fn raw(text: impl Into<String>) -> Self {
        Self::Raw { text: text.into() }.redacted()
    }

    /// Copia con el texto libre redactado y cortado a 500 caracteres, para guardarla
    /// (SQLite) o mostrarla. Las demás variantes solo llevan rutas y nombres.
    pub fn redacted(self) -> Self {
        fn clean(t: String) -> String {
            let t = crate::core::redact::redact(&t).into_owned();
            match t.char_indices().nth(500) {
                Some((i, _)) => format!("{}…", &t[..i]),
                None => t,
            }
        }
        match self {
            Self::Raw { text } => Self::Raw { text: clean(text) },
            Self::Internal { text } => Self::Internal { text: clean(text) },
            Self::SshConfigFailed { text } => Self::SshConfigFailed { text: clean(text) },
            Self::VpnStartFailed { text } => Self::VpnStartFailed { text: clean(text) },
            Self::VpnNoManagement { text } => Self::VpnNoManagement { text: clean(text) },
            m => m,
        }
    }
}

/// Error común serializable hacia el frontend.
#[derive(Debug, thiserror::Error, Serialize, specta::Type)]
#[serde(tag = "kind", content = "message")]
pub enum AppError {
    #[error("{0:?}")]
    Internal(Msg),
    #[error("argumento inválido: {0:?}")]
    InvalidArgument(Msg),
    /// La operación necesita que el usuario confirme algo; repetirla con confirmación.
    #[error("requiere confirmación: {0:?}")]
    NeedsConfirmation(Vec<Msg>),
}

impl AppError {
    pub fn internal(e: impl Display) -> Self {
        Self::Internal(Msg::Internal {
            text: e.to_string(),
        })
    }
}

impl From<Msg> for AppError {
    fn from(m: Msg) -> Self {
        Self::InvalidArgument(m)
    }
}

pub type AppResult<T> = Result<T, AppError>;
