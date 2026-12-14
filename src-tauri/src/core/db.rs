//! SQLite local con migraciones por `PRAGMA user_version` (ADR-005).

use rusqlite::Connection;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Migraciones en orden; la N-ésima deja `user_version = N`. Solo se añaden al final.
const MIGRATIONS: &[&str] = &[
    // 1: servidores (spec 7.1). Alias de ~/.ssh/config **o** host/puerto/usuario.
    "CREATE TABLE servers (
        id          INTEGER PRIMARY KEY,
        name        TEXT NOT NULL UNIQUE,
        ssh_alias   TEXT,
        host        TEXT,
        port        INTEGER CHECK (port BETWEEN 1 AND 65535),
        user        TEXT,
        environment TEXT NOT NULL DEFAULT 'development'
                    CHECK (environment IN ('development', 'staging', 'production')),
        favorite    INTEGER NOT NULL DEFAULT 0,
        notes       TEXT NOT NULL DEFAULT '',
        created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
        CHECK ((ssh_alias IS NULL) <> (host IS NULL))
    ) STRICT;",
    // 2: llaves privadas (spec 7.6): solo ruta y metadatos, nunca el contenido.
    "CREATE TABLE keys (
        id       INTEGER PRIMARY KEY,
        name     TEXT NOT NULL UNIQUE,
        path     TEXT NOT NULL UNIQUE,
        imported INTEGER NOT NULL DEFAULT 0
    ) STRICT;
    ALTER TABLE servers ADD COLUMN key_id INTEGER REFERENCES keys(id) ON DELETE RESTRICT;",
    // 3: VPN requerida (spec 7.3): id de carpeta del perfil; los perfiles no viven en SQLite.
    "ALTER TABLE servers ADD COLUMN vpn_profile TEXT;",
    // 4: túneles (spec 7.4). `enabled` es el estado deseado.
    "CREATE TABLE tunnels (
        id          INTEGER PRIMARY KEY,
        server_id   INTEGER NOT NULL REFERENCES servers(id) ON DELETE RESTRICT,
        name        TEXT NOT NULL UNIQUE,
        kind        TEXT NOT NULL CHECK (kind IN ('local', 'remote', 'dynamic')),
        listen_port INTEGER NOT NULL CHECK (listen_port BETWEEN 1024 AND 65535),
        target_host TEXT,
        target_port INTEGER CHECK (target_port BETWEEN 1 AND 65535),
        enabled     INTEGER NOT NULL DEFAULT 0,
        CHECK ((kind = 'dynamic') = (target_host IS NULL AND target_port IS NULL))
    ) STRICT;",
    // 5: historial de transferencias rsync (spec 7.5). Se va con su servidor.
    "CREATE TABLE transfers (
        id          INTEGER PRIMARY KEY,
        server_id   INTEGER NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
        direction   TEXT NOT NULL CHECK (direction IN ('upload', 'download')),
        local_path  TEXT NOT NULL,
        remote_path TEXT NOT NULL,
        status      TEXT NOT NULL DEFAULT 'running'
                    CHECK (status IN ('running', 'completed', 'failed', 'canceled')),
        bytes       INTEGER NOT NULL DEFAULT 0,
        error       TEXT,
        started_at  INTEGER NOT NULL DEFAULT (unixepoch()),
        finished_at INTEGER
    ) STRICT;",
    // 6: repositorios Git (ADR-011). Sin URL del remote: puede llevar un token.
    "CREATE TABLE repositories (
        id         INTEGER PRIMARY KEY,
        name       TEXT NOT NULL,
        path       TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL DEFAULT (unixepoch())
    ) STRICT;",
    // 7: preferencias clave-valor (ADR-014). Nunca secretos (spec 8).
    "CREATE TABLE settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) STRICT;",
    // 8: Activity Center (ADR-015). `entity` es el nombre en ese momento; `detail`,
    // un `Msg` en JSON ya redactado.
    "CREATE TABLE activity_logs (
        id     INTEGER PRIMARY KEY,
        at     INTEGER NOT NULL DEFAULT (unixepoch()),
        module TEXT NOT NULL
               CHECK (module IN ('vpn', 'ssh', 'tunnel', 'transfer', 'git', 'server')),
        action TEXT NOT NULL,
        status TEXT NOT NULL CHECK (status IN ('ok', 'error', 'info')),
        entity TEXT,
        detail TEXT
    ) STRICT;
    CREATE INDEX activity_logs_at ON activity_logs(at);",
    // 9: módulo `config` en la actividad (ADR-016). SQLite no altera un CHECK: se
    // recrea la tabla con los mismos datos.
    "CREATE TABLE activity_logs_new (
        id     INTEGER PRIMARY KEY,
        at     INTEGER NOT NULL DEFAULT (unixepoch()),
        module TEXT NOT NULL
               CHECK (module IN ('vpn', 'ssh', 'tunnel', 'transfer', 'git', 'server', 'config')),
        action TEXT NOT NULL,
        status TEXT NOT NULL CHECK (status IN ('ok', 'error', 'info')),
        entity TEXT,
        detail TEXT
    ) STRICT;
    INSERT INTO activity_logs_new SELECT * FROM activity_logs;
    DROP TABLE activity_logs;
    ALTER TABLE activity_logs_new RENAME TO activity_logs;
    CREATE INDEX activity_logs_at ON activity_logs(at);",
];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct Db(Mutex<Connection>);

impl Db {
    /// Abre (o crea) `dir/hangar.db` y aplica las migraciones pendientes.
    pub fn open(dir: &Path) -> Result<Self, DbError> {
        open_with(dir, MIGRATIONS).map(|c| Self(Mutex::new(c)))
    }

    /// Un solo escritor (ADR-005). Un pánico con la conexión tomada no la corrompe:
    /// SQLite revierte la transacción abierta, así que el envenenamiento se ignora.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Base en memoria con todas las migraciones, para las pruebas de otros módulos.
#[cfg(test)]
pub fn test_conn() -> Connection {
    let mut c = Connection::open_in_memory().unwrap();
    c.pragma_update(None, "foreign_keys", true).unwrap();
    migrate(&mut c, MIGRATIONS, 0).unwrap();
    c
}

fn open_with(dir: &Path, migrations: &[&str]) -> Result<Connection, DbError> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let path = dir.join("hangar.db");
    // SQLite crea -wal y -shm con los permisos de la base.
    create_private(&path)?;
    let mut c = Connection::open(&path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", true)?;
    let _: String = c.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;

    let current: u32 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let current = current as usize;
    if current >= migrations.len() {
        return Ok(c);
    }
    if current > 0 {
        let bak = dir.join(format!("hangar.db.bak-v{current}"));
        let _ = fs::remove_file(&bak); // de un intento anterior en la misma versión
        create_private(&bak)?; // VACUUM INTO admite un archivo vacío
        let bak = bak
            .to_str()
            .ok_or_else(|| io::Error::other("ruta no UTF-8"))?;
        c.execute("VACUUM INTO ?1", [bak])?;
    }
    migrate(&mut c, migrations, current)?;
    tracing::info!(
        from = current,
        to = migrations.len(),
        "base de datos migrada"
    );
    Ok(c)
}

/// Todas en una transacción: si una falla, la base queda en `current`.
fn migrate(c: &mut Connection, migrations: &[&str], current: usize) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    for (i, m) in migrations.iter().enumerate().skip(current) {
        tx.execute_batch(m)?;
        tx.pragma_update(None, "user_version", (i + 1) as u32)?;
    }
    tx.commit()
}

/// Crea el archivo con 0600 si no existe y corrige los permisos si ya existía.
fn create_private(path: &Path) -> io::Result<()> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hangar-db-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            Self(p) // sin crear: open() debe crear el directorio
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn version(c: &Connection) -> u32 {
        c.pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    fn baks(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.contains(".bak"))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn base_nueva_aplica_migraciones_sin_copia() {
        let t = TempDir::new("nueva");
        let c = open_with(&t.0, MIGRATIONS).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as u32);
        c.execute(
            "INSERT INTO servers (name, ssh_alias) VALUES ('a', 'a')",
            [],
        )
        .unwrap();
        assert!(baks(&t.0).is_empty());
    }

    #[test]
    fn reabrir_no_migra_ni_copia() {
        let t = TempDir::new("reabrir");
        drop(open_with(&t.0, MIGRATIONS).unwrap());
        let c = open_with(&t.0, MIGRATIONS).unwrap();
        assert_eq!(version(&c), MIGRATIONS.len() as u32);
        assert!(baks(&t.0).is_empty());
    }

    #[test]
    fn migracion_fallida_conserva_version_y_deja_copia() {
        let t = TempDir::new("fallida");
        drop(open_with(&t.0, &["CREATE TABLE a (x INTEGER);"]).unwrap());
        let m = [
            "CREATE TABLE a (x INTEGER);",
            "CREATE TABLE b (y);",
            "NO ES SQL",
        ];
        assert!(open_with(&t.0, &m).is_err());
        let c = open_with(&t.0, &m[..1]).unwrap();
        assert_eq!(version(&c), 1);
        let b: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'b'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(b, 0, "la migración 2 debe revertirse junto con la 3");
        assert_eq!(baks(&t.0), ["hangar.db.bak-v1"]);
        let mode = fs::metadata(t.0.join("hangar.db.bak-v1"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn permisos_0600_y_wal() {
        let t = TempDir::new("permisos");
        let c = open_with(&t.0, MIGRATIONS).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&t.0), 0o700);
        assert_eq!(mode(&t.0.join("hangar.db")), 0o600);
        assert_eq!(mode(&t.0.join("hangar.db-wal")), 0o600);
        let j: String = c
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap();
        assert_eq!(j, "wal");
        let fk: i64 = c
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn servidor_exige_alias_o_host_pero_no_ambos() {
        let t = TempDir::new("check");
        let c = open_with(&t.0, MIGRATIONS).unwrap();
        let ins = |sql: &str| c.execute(sql, []);
        assert!(ins("INSERT INTO servers (name) VALUES ('x')").is_err());
        assert!(ins("INSERT INTO servers (name, ssh_alias, host) VALUES ('x', 'a', 'h')").is_err());
        assert!(
            ins("INSERT INTO servers (name, host, environment) VALUES ('x', 'h', 'prod')").is_err()
        );
        assert!(ins("INSERT INTO servers (name, host, port) VALUES ('x', 'h', 0)").is_err());
        assert!(
            ins("INSERT INTO servers (name, host, port, user) VALUES ('x', 'h', 22, 'u')").is_ok()
        );
    }
}
