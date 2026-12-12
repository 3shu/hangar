//! Inventario de llaves privadas (spec 7.6). Solo se guardan ruta y metadatos;
//! el contenido de una llave nunca se lee, se guarda ni se registra.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use std::path::Path;

use super::store::{StoreError, constraint};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    pub id: u32,
    pub name: String,
    pub path: String,
    /// Copia propia en el directorio de la app (borrable); si no, referencia.
    pub imported: bool,
}

const COLS: &str = "id, name, path, imported";

fn from_row(r: &Row) -> rusqlite::Result<Key> {
    Ok(Key {
        id: r.get(0)?,
        name: r.get(1)?,
        path: r.get(2)?,
        imported: r.get(3)?,
    })
}

pub fn list(c: &Connection) -> Result<Vec<Key>, StoreError> {
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM keys ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(c: &Connection, id: u32) -> Result<Key, StoreError> {
    c.query_row(
        &format!("SELECT {COLS} FROM keys WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

/// `path` ya validada por el llamador (absoluta).
pub fn insert(c: &Connection, name: &str, path: &Path, imported: bool) -> Result<Key, StoreError> {
    let path = path.to_str().ok_or(StoreError::Invalid("ruta no UTF-8"))?;
    c.execute(
        "INSERT INTO keys (name, path, imported) VALUES (?1, ?2, ?3)",
        params![name, path, imported],
    )
    .map_err(|e| match constraint(&e) {
        Some(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE) => StoreError::DuplicateKey,
        _ => e.into(),
    })?;
    get(c, c.last_insert_rowid() as u32)
}

/// Borra la fila y la devuelve (para borrar la copia importada después).
/// El archivo no se toca aquí.
pub fn remove(c: &Connection, id: u32) -> Result<Key, StoreError> {
    let k = get(c, id)?;
    c.execute("DELETE FROM keys WHERE id = ?1", [id])
        .map_err(|e| {
            // ON DELETE RESTRICT llega como SQLITE_CONSTRAINT_TRIGGER; en `keys` la
            // única restricción al borrar es la FK de servers.
            if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                StoreError::KeyInUse
            } else {
                e.into()
            }
        })?;
    Ok(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;
    use crate::features::servers::store::{self, Environment, ServerInput, Target};

    #[test]
    fn crud_y_unicidad() {
        let c = test_conn();
        let a = insert(&c, "aws", Path::new("/k/aws.pem"), false).unwrap();
        let b = insert(&c, "gcp", Path::new("/k/gcp.pem"), true).unwrap();
        assert_eq!(a.path, "/k/aws.pem");
        assert!(b.imported);
        assert_eq!(get(&c, a.id).unwrap(), a);
        assert_eq!(list(&c).unwrap(), [a.clone(), b]);
        assert!(matches!(
            insert(&c, "otra", Path::new("/k/aws.pem"), false),
            Err(StoreError::DuplicateKey)
        ));
        assert!(matches!(
            insert(&c, "aws", Path::new("/k/x.pem"), false),
            Err(StoreError::DuplicateKey)
        ));
        assert!(matches!(get(&c, 99), Err(StoreError::NotFound)));
        assert!(matches!(remove(&c, 99), Err(StoreError::NotFound)));
    }

    #[test]
    fn borrar_llave_en_uso() {
        let c = test_conn();
        let k = insert(&c, "aws", Path::new("/k/aws.pem"), false).unwrap();
        let mut input = ServerInput {
            name: "web".into(),
            target: Target::Alias {
                alias: "web".into(),
            },
            environment: Environment::Development,
            favorite: false,
            notes: String::new(),
            key_id: Some(k.id),
        };
        let s = store::create(&c, input.clone()).unwrap();
        let r = remove(&c, k.id);
        assert!(matches!(r, Err(StoreError::KeyInUse)), "{r:?}");
        input.key_id = None;
        store::update(&c, s.id, input).unwrap();
        assert_eq!(remove(&c, k.id).unwrap(), k);
        assert!(list(&c).unwrap().is_empty());
    }
}
