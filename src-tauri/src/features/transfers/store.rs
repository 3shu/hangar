//! Historial de transferencias en SQLite (spec 7.5).

use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};

use crate::core::error::Msg;
use crate::features::servers::store::{StoreError, constraint};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Upload,
    Download,
}

/// Sin `queued`: el MVP no tiene cola, cada transferencia arranca al crearse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TransferStatus {
    Running,
    Completed,
    Failed,
    Canceled,
}

impl TransferStatus {
    fn as_sql(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }

    fn from_sql(s: &str) -> Self {
        match s {
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "canceled" => Self::Canceled,
            _ => Self::Running, // la columna tiene CHECK
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TransferInput {
    pub server_id: u32,
    pub direction: Direction,
    /// Absoluta. Con `/` final se copia el contenido de la carpeta (semántica de rsync).
    pub local_path: String,
    /// Relativa al home remoto o absoluta.
    pub remote_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: u32,
    #[serde(flatten)]
    pub data: TransferInput,
    pub status: TransferStatus,
    /// Bytes transferidos: los del último progreso visto.
    #[specta(type = u32)] // `number` en TS: exacto hasta 2^53
    pub bytes: u64,
    pub error: Option<Msg>,
    /// Segundos Unix.
    #[specta(type = u32)] // `number` en TS: exacto hasta 2^53
    pub started_at: i64,
    #[specta(type = Option<u32>)]
    pub finished_at: Option<i64>,
}

const COLS: &str = "id, server_id, direction, local_path, remote_path, status, bytes, error, \
                    started_at, finished_at";
/// Las más recientes primero; el resto queda en la base.
const LIST_LIMIT: u32 = 200;

fn from_row(r: &Row) -> rusqlite::Result<Transfer> {
    Ok(Transfer {
        id: r.get(0)?,
        data: TransferInput {
            server_id: r.get(1)?,
            direction: if r.get::<_, String>(2)? == "download" {
                Direction::Download
            } else {
                Direction::Upload
            },
            local_path: r.get(3)?,
            remote_path: r.get(4)?,
        },
        status: TransferStatus::from_sql(&r.get::<_, String>(5)?),
        bytes: r.get::<_, i64>(6)?.max(0) as u64,
        // JSON de un `Msg` (ADR-012); las filas anteriores guardaban el texto.
        error: r
            .get::<_, Option<String>>(7)?
            .map(|s| serde_json::from_str(&s).unwrap_or(Msg::Raw { text: s })),
        started_at: r.get(8)?,
        finished_at: r.get(9)?,
    })
}

pub fn list(c: &Connection) -> Result<Vec<Transfer>, StoreError> {
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM transfers ORDER BY id DESC LIMIT {LIST_LIMIT}"
    ))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Crea la fila en `running`. Las rutas se validan al construir los argumentos.
pub fn create(c: &Connection, t: &TransferInput) -> Result<Transfer, StoreError> {
    let dir = match t.direction {
        Direction::Upload => "upload",
        Direction::Download => "download",
    };
    c.execute(
        "INSERT INTO transfers (server_id, direction, local_path, remote_path)
         VALUES (?1, ?2, ?3, ?4)",
        params![t.server_id, dir, t.local_path, t.remote_path],
    )
    .map_err(|e| match constraint(&e) {
        Some(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY) => {
            StoreError::Invalid(Msg::ServerMissing)
        }
        _ => e.into(),
    })?;
    let id = c.last_insert_rowid();
    Ok(c.query_row(
        &format!("SELECT {COLS} FROM transfers WHERE id = ?1"),
        [id],
        from_row,
    )?)
}

pub fn finish(
    c: &Connection,
    id: u32,
    status: TransferStatus,
    bytes: u64,
    error: Option<&Msg>,
) -> Result<(), StoreError> {
    let error = error.map(|m| serde_json::to_string(&m.clone().redacted()).unwrap_or_default());
    c.execute(
        "UPDATE transfers SET status = ?2, bytes = ?3, error = ?4, finished_at = unixepoch()
         WHERE id = ?1",
        params![id, status.as_sql(), bytes as i64, error],
    )?;
    Ok(())
}

/// Al arrancar: lo que quedó `running` murió con la app anterior.
pub fn fail_interrupted(c: &Connection) -> Result<usize, StoreError> {
    Ok(c.execute(
        "UPDATE transfers SET status = 'failed', error = ?1,
         finished_at = unixepoch() WHERE status = 'running'",
        [serde_json::to_string(&Msg::TransferInterrupted).unwrap_or_default()],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;
    use crate::features::servers::store as servers;

    fn setup() -> (Connection, TransferInput) {
        let c = test_conn();
        let s = servers::create(
            &c,
            servers::ServerInput {
                name: "web".into(),
                target: servers::Target::Alias {
                    alias: "web".into(),
                },
                environment: servers::Environment::Development,
                favorite: false,
                notes: String::new(),
                key_id: None,
                vpn_profile: None,
            },
        )
        .unwrap();
        let t = TransferInput {
            server_id: s.id,
            direction: Direction::Download,
            local_path: "/tmp/x".into(),
            remote_path: "backup.sql".into(),
        };
        (c, t)
    }

    #[test]
    fn ciclo_de_vida() {
        let (c, t) = setup();
        let a = create(&c, &t).unwrap();
        assert_eq!(
            (a.status, a.bytes, a.finished_at),
            (TransferStatus::Running, 0, None)
        );
        assert_eq!(a.data, t);
        let b = create(&c, &t).unwrap();
        finish(&c, a.id, TransferStatus::Completed, 1234, None).unwrap();
        finish(&c, b.id, TransferStatus::Canceled, 10, None).unwrap();
        let l = list(&c).unwrap();
        assert_eq!(l.iter().map(|x| x.id).collect::<Vec<_>>(), [b.id, a.id]);
        assert_eq!((l[1].status, l[1].bytes), (TransferStatus::Completed, 1234));
        assert!(l[1].finished_at.is_some());
        assert_eq!(l[0].status, TransferStatus::Canceled);
    }

    #[test]
    fn interrumpidas_y_servidor_borrado() {
        let (c, t) = setup();
        let a = create(&c, &t).unwrap();
        let b = create(&c, &t).unwrap();
        finish(&c, b.id, TransferStatus::Completed, 1, None).unwrap();
        assert_eq!(fail_interrupted(&c).unwrap(), 1);
        let l = list(&c).unwrap();
        let a = l.iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(a.status, TransferStatus::Failed);
        assert_eq!(a.error, Some(Msg::TransferInterrupted));
        // Filas anteriores a ADR-012: texto plano.
        c.execute("UPDATE transfers SET error = 'viejo' WHERE id = ?1", [a.id])
            .unwrap();
        let l = list(&c).unwrap();
        let a = l.iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(a.error, Some(Msg::raw("viejo")));

        let bad = TransferInput {
            server_id: 999,
            ..t.clone()
        };
        assert!(matches!(create(&c, &bad), Err(StoreError::Invalid(_))));
        servers::delete(&c, t.server_id).unwrap();
        assert!(list(&c).unwrap().is_empty());
    }
}
