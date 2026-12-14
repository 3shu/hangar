//! Modelo, validación y SQL de los servidores (spec 7.1).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Environment {
    Development,
    Staging,
    Production,
}

impl Environment {
    fn as_sql(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }

    fn from_sql(s: &str) -> Self {
        match s {
            "staging" => Self::Staging,
            "production" => Self::Production,
            _ => Self::Development, // la columna tiene CHECK: no hay otros valores
        }
    }
}

/// Cómo se llega al servidor: un alias de `~/.ssh/config` (la configuración vive
/// allí y se lee con `ssh -G`) o host/puerto/usuario explícitos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Alias {
        alias: String,
    },
    Host {
        host: String,
        port: Option<u16>,
        user: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ServerInput {
    pub name: String,
    pub target: Target,
    pub environment: Environment,
    pub favorite: bool,
    pub notes: String,
    /// Llave del inventario: `-i <ruta> -o IdentitiesOnly=yes`.
    pub key_id: Option<u32>,
    /// Perfil VPN requerido (id de carpeta). Su existencia la comprueba el comando.
    pub vpn_profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: u32,
    #[serde(flatten)]
    pub data: ServerInput,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("ya existe un servidor con ese nombre")]
    DuplicateName,
    #[error("no existe")]
    NotFound,
    #[error("la llave ya está registrada")]
    DuplicateKey,
    #[error("la llave está asignada a un servidor")]
    KeyInUse,
    #[error("el repositorio ya está registrado")]
    DuplicateRepo,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

const NOTES_MAX: usize = 4000;

/// Normaliza (recorta espacios) y valida. Los valores terminan como argumentos de
/// `ssh`: nada que empiece por `-` (se leería como opción) ni espacios.
pub fn validate(mut s: ServerInput) -> Result<ServerInput, StoreError> {
    use StoreError::Invalid;
    s.name = s.name.trim().to_owned();
    if s.name.is_empty() || s.name.chars().count() > 64 || s.name.chars().any(char::is_control) {
        return Err(Invalid("el nombre debe tener entre 1 y 64 caracteres"));
    }
    if let Some(v) = &s.vpn_profile {
        let ok = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        if v.is_empty() || v.len() > 128 || !v.chars().all(ok) {
            return Err(Invalid("perfil VPN inválido"));
        }
    }
    if s.notes.chars().count() > NOTES_MAX {
        return Err(Invalid("las notas superan 4000 caracteres"));
    }
    match &mut s.target {
        Target::Alias { alias } => {
            *alias = alias.trim().to_owned();
            let bad = |c: char| c.is_whitespace() || c.is_control() || "*?!,".contains(c);
            if !arg_ok(alias, 255) || alias.chars().any(bad) {
                return Err(Invalid("alias inválido: sin espacios ni comodines"));
            }
        }
        Target::Host { host, port, user } => {
            *host = host.trim().to_owned();
            if !host_ok(host) {
                return Err(Invalid("host inválido: nombre DNS, IPv4 o IPv6"));
            }
            if *port == Some(0) {
                return Err(Invalid("el puerto debe estar entre 1 y 65535"));
            }
            if let Some(u) = user {
                *u = u.trim().to_owned();
                let ok = |c: char| c.is_ascii_alphanumeric() || "._@-".contains(c);
                if !arg_ok(u, 64) || !u.chars().all(ok) {
                    return Err(Invalid("usuario inválido"));
                }
            }
            // spec 7.6: con llave no se adivina el usuario (ec2-user, ubuntu…).
            if user.is_none() && s.key_id.is_some() {
                return Err(Invalid("el usuario es obligatorio con una llave"));
            }
        }
    }
    Ok(s)
}

/// Nombre DNS, IPv4 o IPv6: nada que `ssh` lea como opción.
pub(crate) fn host_ok(host: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || ".-:".contains(c);
    arg_ok(host, 253) && host.chars().all(ok)
}

fn arg_ok(v: &str, max: usize) -> bool {
    !v.is_empty() && v.len() <= max && !v.starts_with('-')
}

const COLS: &str =
    "id, name, ssh_alias, host, port, user, environment, favorite, notes, key_id, vpn_profile";

fn from_row(r: &Row) -> rusqlite::Result<Server> {
    let alias: Option<String> = r.get(2)?;
    let target = match alias {
        Some(alias) => Target::Alias { alias },
        None => Target::Host {
            host: r.get(3)?,
            port: r.get(4)?,
            user: r.get(5)?,
        },
    };
    Ok(Server {
        id: r.get(0)?,
        data: ServerInput {
            name: r.get(1)?,
            target,
            environment: Environment::from_sql(&r.get::<_, String>(6)?),
            favorite: r.get(7)?,
            notes: r.get(8)?,
            key_id: r.get(9)?,
            vpn_profile: r.get(10)?,
        },
    })
}

/// Columnas `ssh_alias, host, port, user` del destino.
fn target_cols(t: &Target) -> (Option<&str>, Option<&str>, Option<u16>, Option<&str>) {
    match t {
        Target::Alias { alias } => (Some(alias), None, None, None),
        Target::Host { host, port, user } => (None, Some(host), *port, user.as_deref()),
    }
}

/// Código extendido de la restricción violada, si lo es.
pub(crate) fn constraint(e: &rusqlite::Error) -> Option<std::ffi::c_int> {
    e.sqlite_error().map(|f| f.extended_code.get())
}

/// `UNIQUE(name)` → `DuplicateName`; `key_id` sin llave → `Invalid`.
fn map_unique(e: rusqlite::Error) -> StoreError {
    use rusqlite::ffi::{SQLITE_CONSTRAINT_FOREIGNKEY, SQLITE_CONSTRAINT_UNIQUE};
    match constraint(&e) {
        Some(SQLITE_CONSTRAINT_UNIQUE) => StoreError::DuplicateName,
        Some(SQLITE_CONSTRAINT_FOREIGNKEY) => StoreError::Invalid("la llave no existe"),
        _ => e.into(),
    }
}

pub fn list(c: &Connection) -> Result<Vec<Server>, StoreError> {
    let mut st = c.prepare(&format!(
        "SELECT {COLS} FROM servers ORDER BY favorite DESC, name COLLATE NOCASE"
    ))?;
    let rows = st.query_map([], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(c: &Connection, id: u32) -> Result<Server, StoreError> {
    c.query_row(
        &format!("SELECT {COLS} FROM servers WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

pub fn create(c: &Connection, s: ServerInput) -> Result<Server, StoreError> {
    let s = validate(s)?;
    let (alias, host, port, user) = target_cols(&s.target);
    c.execute(
        "INSERT INTO servers
         (name, ssh_alias, host, port, user, environment, favorite, notes, key_id, vpn_profile)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            s.name,
            alias,
            host,
            port,
            user,
            s.environment.as_sql(),
            s.favorite,
            s.notes,
            s.key_id,
            s.vpn_profile
        ],
    )
    .map_err(map_unique)?;
    get(c, c.last_insert_rowid() as u32)
}

pub fn update(c: &Connection, id: u32, s: ServerInput) -> Result<Server, StoreError> {
    let s = validate(s)?;
    let (alias, host, port, user) = target_cols(&s.target);
    let n = c
        .execute(
            "UPDATE servers SET name = ?2, ssh_alias = ?3, host = ?4, port = ?5, user = ?6,
             environment = ?7, favorite = ?8, notes = ?9, key_id = ?10,
             vpn_profile = ?11 WHERE id = ?1",
            params![
                id,
                s.name,
                alias,
                host,
                port,
                user,
                s.environment.as_sql(),
                s.favorite,
                s.notes,
                s.key_id,
                s.vpn_profile
            ],
        )
        .map_err(map_unique)?;
    if n == 0 {
        return Err(StoreError::NotFound);
    }
    get(c, id)
}

/// Solo borra la fila; ningún archivo del usuario (spec 7.6).
pub fn delete(c: &Connection, id: u32) -> Result<(), StoreError> {
    let n = c
        .execute("DELETE FROM servers WHERE id = ?1", [id])
        .map_err(|e| {
            // ON DELETE RESTRICT llega como SQLITE_CONSTRAINT_TRIGGER; la única
            // restricción al borrar un servidor es la FK de tunnels.
            if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                StoreError::Invalid("el servidor tiene túneles; bórralos antes")
            } else {
                e.into()
            }
        })?;
    match n {
        0 => Err(StoreError::NotFound),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;
    use std::path::Path;

    fn alias(name: &str, alias: &str) -> ServerInput {
        ServerInput {
            name: name.into(),
            target: Target::Alias {
                alias: alias.into(),
            },
            environment: Environment::Development,
            favorite: false,
            notes: String::new(),
            key_id: None,
            vpn_profile: None,
        }
    }

    fn host(name: &str, host: &str, port: Option<u16>, user: Option<&str>) -> ServerInput {
        ServerInput {
            target: Target::Host {
                host: host.into(),
                port,
                user: user.map(Into::into),
            },
            ..alias(name, "x")
        }
    }

    #[test]
    fn crud_completo() {
        let c = test_conn();
        let a = create(&c, alias("  web  ", "web-prod")).unwrap();
        assert_eq!(a.data.name, "web", "el nombre se recorta");
        let mut db = host("db", "10.0.0.5", Some(2222), Some("deploy"));
        db.environment = Environment::Production;
        db.favorite = true;
        db.notes = "réplica".into();
        let k =
            crate::features::servers::keys::insert(&c, "k", Path::new("/k/a.pem"), false).unwrap();
        db.key_id = Some(k.id);
        db.vpn_profile = Some("corp-1700000000000".into());
        let b = create(&c, db.clone()).unwrap();
        assert_eq!(b.data, db);
        assert_eq!(
            list(&c).unwrap(),
            [b.clone(), a.clone()],
            "favoritos primero"
        );

        let a2 = update(&c, a.id, host("web", "web.example.com", None, None)).unwrap();
        assert_eq!(get(&c, a.id).unwrap(), a2);
        assert!(matches!(
            a2.data.target,
            Target::Host {
                port: None,
                user: None,
                ..
            }
        ));

        delete(&c, a.id).unwrap();
        assert!(matches!(get(&c, a.id), Err(StoreError::NotFound)));
        assert!(matches!(delete(&c, a.id), Err(StoreError::NotFound)));
        assert!(matches!(
            update(&c, a.id, alias("z", "z")),
            Err(StoreError::NotFound)
        ));
        assert_eq!(list(&c).unwrap(), [b]);
    }

    #[test]
    fn borrar_servidor_con_tuneles() {
        let c = test_conn();
        let s = create(&c, alias("web", "a")).unwrap();
        c.execute(
            "INSERT INTO tunnels (server_id, name, kind, listen_port) VALUES (?1, 't', 'dynamic', 1080)",
            [s.id],
        )
        .unwrap();
        let r = delete(&c, s.id);
        assert!(
            matches!(
                r,
                Err(StoreError::Invalid(
                    "el servidor tiene túneles; bórralos antes"
                ))
            ),
            "{r:?}"
        );
    }

    #[test]
    fn llave_inexistente() {
        let c = test_conn();
        let s = ServerInput {
            key_id: Some(99),
            ..alias("web", "a")
        };
        assert!(matches!(create(&c, s), Err(StoreError::Invalid(_))));
    }

    #[test]
    fn nombre_duplicado() {
        let c = test_conn();
        let a = create(&c, alias("web", "a")).unwrap();
        assert!(matches!(
            create(&c, alias("web", "b")),
            Err(StoreError::DuplicateName)
        ));
        let b = create(&c, alias("api", "b")).unwrap();
        assert!(matches!(
            update(&c, b.id, alias("web", "b")),
            Err(StoreError::DuplicateName)
        ));
        update(&c, a.id, alias("web", "a2")).unwrap(); // su propio nombre sí
    }

    #[test]
    fn validacion() {
        let bad = [
            alias("", "a"),
            alias(&"n".repeat(65), "a"),
            alias("a\nb", "a"),
            alias("x", ""),
            alias("x", "-oProxyCommand=evil"),
            alias("x", "web prod"),
            alias("x", "web-*"),
            host("x", "-oProxyCommand=evil", None, None),
            host("x", "host;rm", None, None),
            host("x", "h", Some(0), None),
            host("x", "h", None, Some("-l")),
            host("x", "h", None, Some("a b")),
            host("x", "h", None, Some("")),
            ServerInput {
                notes: "n".repeat(NOTES_MAX + 1),
                ..alias("x", "a")
            },
            ServerInput {
                key_id: Some(1),
                ..host("x", "h", None, None)
            },
            ServerInput {
                vpn_profile: Some(String::new()),
                ..alias("x", "a")
            },
            ServerInput {
                vpn_profile: Some("../x".into()),
                ..alias("x", "a")
            },
            ServerInput {
                vpn_profile: Some("a b".into()),
                ..alias("x", "a")
            },
        ];
        for s in bad {
            assert!(
                matches!(validate(s.clone()), Err(StoreError::Invalid(_))),
                "{s:?}"
            );
        }
        let good = [
            alias("Prod web ñ", "web.prod"),
            alias("x", "user@bastion"),
            host("x", "fe80::1", Some(65535), Some("ec2-user")),
            host("x", "a.b-c.example.com", None, Some("ana@corp")),
            ServerInput {
                key_id: Some(1),
                ..alias("x", "a")
            },
            ServerInput {
                key_id: Some(1),
                ..host("x", "h", None, Some("ubuntu"))
            },
            ServerInput {
                vpn_profile: Some("corp_vpn-1700000000000".into()),
                ..alias("x", "a")
            },
        ];
        for s in good {
            assert!(validate(s.clone()).is_ok(), "{s:?}");
        }
    }
}
