//! Modelo, validación y SQL de los túneles (spec 7.4).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::features::servers::store::{StoreError, constraint, host_ok};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TunnelKind {
    /// `-L`: puerto local → destino visto desde el servidor.
    Local,
    /// `-R`: puerto del servidor → destino visto desde este equipo.
    Remote,
    /// `-D`: proxy SOCKS local.
    Dynamic,
}

impl TunnelKind {
    fn as_sql(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Remote => "remote",
            Self::Dynamic => "dynamic",
        }
    }

    fn from_sql(s: &str) -> Self {
        match s {
            "remote" => Self::Remote,
            "dynamic" => Self::Dynamic,
            _ => Self::Local, // la columna tiene CHECK
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TunnelInput {
    pub server_id: u32,
    pub name: String,
    pub kind: TunnelKind,
    pub listen_port: u16,
    /// Nulos solo en `Dynamic`.
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Tunnel {
    pub id: u32,
    #[serde(flatten)]
    pub data: TunnelInput,
    /// Estado deseado: los activos se levantan al abrir la app.
    pub enabled: bool,
}

pub fn validate(mut t: TunnelInput) -> Result<TunnelInput, StoreError> {
    use StoreError::Invalid;
    t.name = t.name.trim().to_owned();
    if t.name.is_empty() || t.name.chars().count() > 64 || t.name.chars().any(char::is_control) {
        return Err(Invalid("el nombre debe tener entre 1 y 64 caracteres"));
    }
    // No corremos como root: nada de puertos privilegiados.
    if t.listen_port < 1024 {
        return Err(Invalid(
            "el puerto de escucha debe estar entre 1024 y 65535",
        ));
    }
    if let Some(h) = &mut t.target_host {
        *h = h.trim().to_owned();
    }
    match (t.kind, &t.target_host, t.target_port) {
        (TunnelKind::Dynamic, None, None) => {}
        (TunnelKind::Dynamic, _, _) => return Err(Invalid("un túnel SOCKS no lleva destino")),
        (_, Some(h), Some(p)) => {
            if !host_ok(h) {
                return Err(Invalid("host de destino inválido: nombre DNS, IPv4 o IPv6"));
            }
            if p == 0 {
                return Err(Invalid("el puerto de destino debe estar entre 1 y 65535"));
            }
        }
        _ => return Err(Invalid("faltan el host o el puerto de destino")),
    }
    Ok(t)
}

const COLS: &str = "id, server_id, name, kind, listen_port, target_host, target_port, enabled";

fn from_row(r: &Row) -> rusqlite::Result<Tunnel> {
    Ok(Tunnel {
        id: r.get(0)?,
        data: TunnelInput {
            server_id: r.get(1)?,
            name: r.get(2)?,
            kind: TunnelKind::from_sql(&r.get::<_, String>(3)?),
            listen_port: r.get(4)?,
            target_host: r.get(5)?,
            target_port: r.get(6)?,
        },
        enabled: r.get(7)?,
    })
}

fn map_err(e: rusqlite::Error) -> StoreError {
    use rusqlite::ffi::{SQLITE_CONSTRAINT_FOREIGNKEY, SQLITE_CONSTRAINT_UNIQUE};
    match constraint(&e) {
        Some(SQLITE_CONSTRAINT_UNIQUE) => StoreError::DuplicateName,
        Some(SQLITE_CONSTRAINT_FOREIGNKEY) => StoreError::Invalid("el servidor no existe"),
        _ => e.into(),
    }
}

pub fn list(c: &Connection) -> Result<Vec<Tunnel>, StoreError> {
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM tunnels ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(c: &Connection, id: u32) -> Result<Tunnel, StoreError> {
    c.query_row(
        &format!("SELECT {COLS} FROM tunnels WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

pub fn create(c: &Connection, t: TunnelInput) -> Result<Tunnel, StoreError> {
    let t = validate(t)?;
    c.execute(
        "INSERT INTO tunnels (server_id, name, kind, listen_port, target_host, target_port)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            t.server_id,
            t.name,
            t.kind.as_sql(),
            t.listen_port,
            t.target_host,
            t.target_port
        ],
    )
    .map_err(map_err)?;
    get(c, c.last_insert_rowid() as u32)
}

pub fn update(c: &Connection, id: u32, t: TunnelInput) -> Result<Tunnel, StoreError> {
    let t = validate(t)?;
    let n = c
        .execute(
            "UPDATE tunnels SET server_id = ?2, name = ?3, kind = ?4, listen_port = ?5,
             target_host = ?6, target_port = ?7 WHERE id = ?1",
            params![
                id,
                t.server_id,
                t.name,
                t.kind.as_sql(),
                t.listen_port,
                t.target_host,
                t.target_port
            ],
        )
        .map_err(map_err)?;
    if n == 0 {
        return Err(StoreError::NotFound);
    }
    get(c, id)
}

pub fn delete(c: &Connection, id: u32) -> Result<(), StoreError> {
    match c.execute("DELETE FROM tunnels WHERE id = ?1", [id])? {
        0 => Err(StoreError::NotFound),
        _ => Ok(()),
    }
}

pub fn set_enabled(c: &Connection, id: u32, enabled: bool) -> Result<(), StoreError> {
    match c.execute(
        "UPDATE tunnels SET enabled = ?2 WHERE id = ?1",
        params![id, enabled],
    )? {
        0 => Err(StoreError::NotFound),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;
    use crate::features::servers::store as servers;

    fn setup() -> (Connection, u32) {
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
        (c, s.id)
    }

    fn local(server_id: u32, name: &str) -> TunnelInput {
        TunnelInput {
            server_id,
            name: name.into(),
            kind: TunnelKind::Local,
            listen_port: 15432,
            target_host: Some("db".into()),
            target_port: Some(5432),
        }
    }

    fn invalid(t: TunnelInput) -> bool {
        matches!(validate(t), Err(StoreError::Invalid(_)))
    }

    #[test]
    fn crear_y_listar() {
        let (c, s) = setup();
        let t = create(&c, local(s, " pg ")).unwrap();
        assert_eq!(t.data.name, "pg");
        assert!(!t.enabled);
        assert_eq!(list(&c).unwrap(), std::slice::from_ref(&t));
        let mut d = local(s, "pg");
        d.listen_port = 15433;
        assert_eq!(update(&c, t.id, d).unwrap().data.listen_port, 15433);
        delete(&c, t.id).unwrap();
        assert!(matches!(get(&c, t.id), Err(StoreError::NotFound)));
    }

    #[test]
    fn dynamic_sin_destino() {
        let (_, s) = setup();
        let mut d = local(s, "socks");
        d.kind = TunnelKind::Dynamic;
        assert!(invalid(d.clone()), "dynamic con destino");
        d.target_host = None;
        d.target_port = None;
        assert!(validate(d).is_ok());
        let mut l = local(s, "pg");
        l.target_port = None;
        assert!(invalid(l));
    }

    #[test]
    fn puerto_privilegiado() {
        let (_, s) = setup();
        let mut t = local(s, "pg");
        t.listen_port = 80;
        assert!(invalid(t));
        let mut t = local(s, "pg");
        t.target_port = Some(0);
        assert!(invalid(t));
    }

    #[test]
    fn host_destino_invalido() {
        let (_, s) = setup();
        let with = |h: &str| TunnelInput {
            target_host: Some(h.into()),
            ..local(s, "pg")
        };
        assert!(invalid(with("-oProxyCommand=x")));
        assert!(invalid(with("a b")));
        assert!(validate(with("::1")).is_ok());
        assert!(validate(with("db.internal")).is_ok());
    }

    #[test]
    fn nombre_duplicado() {
        let (c, s) = setup();
        create(&c, local(s, "pg")).unwrap();
        assert!(matches!(
            create(&c, local(s, "pg")),
            Err(StoreError::DuplicateName)
        ));
    }

    #[test]
    fn servidor_inexistente() {
        let (c, _) = setup();
        assert!(matches!(
            create(&c, local(999, "pg")),
            Err(StoreError::Invalid("el servidor no existe"))
        ));
    }

    #[test]
    fn set_enabled_persiste() {
        let (c, s) = setup();
        let t = create(&c, local(s, "pg")).unwrap();
        set_enabled(&c, t.id, true).unwrap();
        assert!(get(&c, t.id).unwrap().enabled);
    }
}
