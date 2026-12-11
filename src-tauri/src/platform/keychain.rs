//! Secretos en el llavero de inicio de sesión de macOS (spec 8). Solo bytes en
//! memoria: nunca se registran ni se devuelven al frontend.

use security_framework::item::{ItemClass, ItemSearchOptions};
use security_framework::passwords::{
    PasswordOptions, delete_generic_password, generic_password, set_generic_password,
};

/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

#[derive(Debug, thiserror::Error)]
#[error("Keychain: {0}")]
pub struct KeychainError(String);

impl From<security_framework::base::Error> for KeychainError {
    fn from(e: security_framework::base::Error) -> Self {
        // El mensaje del sistema describe el código, nunca el secreto.
        Self(e.to_string())
    }
}

/// Crea o reemplaza el secreto de `account` en `service`.
pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), KeychainError> {
    Ok(set_generic_password(service, account, secret)?)
}

/// `None` si no existe.
pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, KeychainError> {
    match generic_password(PasswordOptions::new_generic_password(service, account)) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Si existe, sin leer el secreto: no pide permiso de acceso al llavero.
pub fn exists(service: &str, account: &str) -> Result<bool, KeychainError> {
    // Sin `load_*`, SecItemCopyMatching solo comprueba la existencia.
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(service)
        .account(account)
        .search();
    match found {
        Ok(_) => Ok(true),
        Err(e) if e.code() == NOT_FOUND => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Borra el secreto; no es error si no existía.
pub fn delete(service: &str, account: &str) -> Result<(), KeychainError> {
    match delete_generic_password(service, account) {
        Err(e) if e.code() != NOT_FOUND => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toca el llavero real (puede mostrar un diálogo): `cargo test -- --ignored keychain`.
    #[test]
    #[ignore]
    fn ida_y_vuelta_en_keychain() {
        let (svc, acc) = ("dev.hangar.app.test", "prueba");
        set(svc, acc, b"CANARIO").unwrap();
        assert!(exists(svc, acc).unwrap());
        assert_eq!(get(svc, acc).unwrap().as_deref(), Some(&b"CANARIO"[..]));
        delete(svc, acc).unwrap();
        assert_eq!(get(svc, acc).unwrap(), None);
        assert!(!exists(svc, acc).unwrap());
        delete(svc, acc).unwrap();
    }
}
