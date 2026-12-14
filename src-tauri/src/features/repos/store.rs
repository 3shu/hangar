//! Repositorios registrados (ADR-011): nombre y ruta raíz, nada más.

use rusqlite::{Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::features::servers::store::{StoreError, constraint};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub id: u32,
    pub name: String,
    /// Raíz del árbol de trabajo (`git rev-parse --show-toplevel`).
    pub path: String,
}

fn from_row(r: &Row) -> rusqlite::Result<Repo> {
    Ok(Repo {
        id: r.get(0)?,
        name: r.get(1)?,
        path: r.get(2)?,
    })
}

pub fn list(c: &Connection) -> Result<Vec<Repo>, StoreError> {
    let mut st =
        c.prepare("SELECT id, name, path FROM repositories ORDER BY name COLLATE NOCASE, path")?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(c: &Connection, id: u32) -> Result<Repo, StoreError> {
    c.query_row(
        "SELECT id, name, path FROM repositories WHERE id = ?1",
        [id],
        from_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

/// `path` ya validado por git; el nombre es el de la carpeta.
pub fn add(c: &Connection, name: &str, path: &str) -> Result<Repo, StoreError> {
    c.execute(
        "INSERT INTO repositories (name, path) VALUES (?1, ?2)",
        [name, path],
    )
    .map_err(|e| match constraint(&e) {
        Some(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE) => StoreError::DuplicateRepo,
        _ => e.into(),
    })?;
    get(c, c.last_insert_rowid() as u32)
}

/// Solo el registro: la carpeta del usuario no se toca.
pub fn delete(c: &Connection, id: u32) -> Result<(), StoreError> {
    match c.execute("DELETE FROM repositories WHERE id = ?1", [id])? {
        0 => Err(StoreError::NotFound),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;

    #[test]
    fn alta_lista_duplicado_y_baja() {
        let c = test_conn();
        let b = add(&c, "beta", "/r/beta").unwrap();
        add(&c, "Alfa", "/r/alfa").unwrap();
        let names: Vec<_> = list(&c).unwrap().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Alfa", "beta"]);
        assert!(matches!(
            add(&c, "otro", "/r/beta"),
            Err(StoreError::DuplicateRepo)
        ));
        delete(&c, b.id).unwrap();
        assert!(matches!(get(&c, b.id), Err(StoreError::NotFound)));
        assert!(matches!(delete(&c, b.id), Err(StoreError::NotFound)));
    }
}
