use serde::Serialize;

/// Error común serializable hacia el frontend. Cada feature añade variantes
/// (o define su propio `thiserror` y lo convierte aquí) cuando las necesite.
#[derive(Debug, thiserror::Error, Serialize, specta::Type)]
#[serde(tag = "kind", content = "message")]
pub enum AppError {
    #[error("{0}")]
    Internal(String),
    #[error("argumento inválido: {0}")]
    InvalidArgument(String),
    /// La operación necesita que el usuario confirme algo; repetirla con confirmación.
    #[error("requiere confirmación: {0}")]
    NeedsConfirmation(String),
}

pub type AppResult<T> = Result<T, AppError>;
