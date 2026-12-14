//! Exportación e importación de configuración (ADR-016): JSON con versión, sin
//! secretos ni historial. Las relaciones van por nombre; importar fusiona sin pisar.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult, Msg};
use crate::features::activity::{self as act, Action, Entity, Module, Status};
use crate::features::repos::{expand_home, store as repos};
use crate::features::servers::keys;
use crate::features::servers::store::{
    self as servers, Environment, ServerInput, StoreError, Target,
};
use crate::features::tunnels::store::{self as tunnels, TunnelInput, TunnelKind};
use crate::features::vpn::service::Vpn;

const FORMAT: &str = "hangar-config";
const VERSION: u32 = 1;
const MAX_BYTES: u64 = 5 * 1024 * 1024;
const SHORTCUT_KEY: &str = "launcher.shortcut";
const RETENTION_KEY: &str = "activity.retention_days";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigFile {
    format: String,
    version: u32,
    exported_at: i64,
    servers: Vec<ServerX>,
    keys: Vec<KeyX>,
    tunnels: Vec<TunnelX>,
    repositories: Vec<RepoX>,
    settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerX {
    name: String,
    target: Target,
    environment: Environment,
    favorite: bool,
    notes: String,
    key: Option<String>,
    vpn_profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct KeyX {
    name: String,
    path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TunnelX {
    name: String,
    server: String,
    kind: TunnelKind,
    listen_port: u16,
    target_host: Option<String>,
    target_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RepoX {
    name: String,
    path: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub servers: u32,
    pub keys: u32,
    pub tunnels: u32,
    pub repositories: u32,
    pub settings: u32,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub added: Counts,
    pub skipped: Counts,
    pub warnings: Vec<Msg>,
}

fn export(c: &Connection, now: i64) -> Result<ConfigFile, StoreError> {
    let keys = keys::list(c)?;
    let key_name = |id: Option<u32>| {
        id.and_then(|id| keys.iter().find(|k| k.id == id).map(|k| k.name.clone()))
    };
    let srv = servers::list(c)?;
    let server_name = |id: u32| srv.iter().find(|s| s.id == id).map(|s| s.data.name.clone());
    let mut settings = BTreeMap::new();
    for k in [SHORTCUT_KEY, RETENTION_KEY] {
        let v: Option<String> = c
            .query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(v) = v {
            settings.insert(k.to_owned(), v);
        }
    }
    Ok(ConfigFile {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: now,
        servers: srv
            .iter()
            .map(|s| ServerX {
                name: s.data.name.clone(),
                target: s.data.target.clone(),
                environment: s.data.environment,
                favorite: s.data.favorite,
                notes: s.data.notes.clone(),
                key: key_name(s.data.key_id),
                vpn_profile: s.data.vpn_profile.clone(),
            })
            .collect(),
        keys: keys
            .iter()
            .map(|k| KeyX {
                name: k.name.clone(),
                path: k.path.clone(),
            })
            .collect(),
        tunnels: tunnels::list(c)?
            .into_iter()
            .filter_map(|t| {
                Some(TunnelX {
                    server: server_name(t.data.server_id)?,
                    name: t.data.name,
                    kind: t.data.kind,
                    listen_port: t.data.listen_port,
                    target_host: t.data.target_host,
                    target_port: t.data.target_port,
                })
            })
            .collect(),
        repositories: repos::list(c)?
            .into_iter()
            .map(|r| RepoX {
                name: r.name,
                path: r.path,
            })
            .collect(),
        settings,
    })
}

/// Lo que importar consulta fuera de SQLite; en las pruebas se sustituye.
struct Env<'a> {
    file_exists: &'a dyn Fn(&Path) -> bool,
    is_repo: &'a dyn Fn(&Path) -> bool,
    vpn_profiles: &'a [String],
}

fn id_by_name(c: &Connection, table: &str, name: &str) -> rusqlite::Result<Option<u32>> {
    // `table` es siempre un literal de este módulo, nunca un dato del archivo.
    c.query_row(
        &format!("SELECT id FROM {table} WHERE name = ?1"),
        [name],
        |r| r.get(0),
    )
    .optional()
}

/// Añadido, omitido por duplicado, o error de validación (aviso) o de SQLite (aborta).
enum Outcome {
    Added,
    Skipped,
}

fn classify<T>(
    r: Result<T, StoreError>,
    name: &str,
    warn: &mut Vec<Msg>,
) -> Result<Outcome, StoreError> {
    match r {
        Ok(_) => Ok(Outcome::Added),
        Err(StoreError::DuplicateName | StoreError::DuplicateKey | StoreError::DuplicateRepo) => {
            Ok(Outcome::Skipped)
        }
        Err(StoreError::Invalid(_) | StoreError::NotFound) => {
            warn.push(Msg::ImportItemInvalid { name: name.into() });
            Ok(Outcome::Skipped)
        }
        Err(e) => Err(e),
    }
}

fn count(o: Outcome, added: &mut u32, skipped: &mut u32) {
    match o {
        Outcome::Added => *added += 1,
        Outcome::Skipped => *skipped += 1,
    }
}

fn import(c: &Connection, f: &ConfigFile, env: &Env) -> Result<ImportSummary, StoreError> {
    let mut s = ImportSummary::default();
    let w = &mut s.warnings;

    for k in &f.keys {
        let p = Path::new(&k.path);
        let o = if id_by_name(c, "keys", &k.name)?.is_some() {
            Outcome::Skipped
        } else if !p.is_absolute() || !(env.file_exists)(p) {
            w.push(Msg::ImportKeyMissing {
                name: k.name.clone(),
            });
            Outcome::Skipped
        } else {
            // Siempre como referencia: la copia del otro equipo no viaja.
            classify(keys::insert(c, &k.name, p, false), &k.name, w)?
        };
        count(o, &mut s.added.keys, &mut s.skipped.keys);
    }

    for x in &f.servers {
        if id_by_name(c, "servers", &x.name)?.is_some() {
            s.skipped.servers += 1;
            continue;
        }
        let key_id = match &x.key {
            Some(k) => {
                let id = id_by_name(c, "keys", k)?;
                if id.is_none() {
                    w.push(Msg::ImportServerNoKey {
                        server: x.name.clone(),
                    });
                }
                id
            }
            None => None,
        };
        if let Some(p) = &x.vpn_profile
            && !env.vpn_profiles.contains(p)
        {
            w.push(Msg::ImportVpnMissing {
                server: x.name.clone(),
                profile: p.clone(),
            });
        }
        let input = ServerInput {
            name: x.name.clone(),
            target: x.target.clone(),
            environment: x.environment,
            favorite: x.favorite,
            notes: x.notes.clone(),
            key_id,
            vpn_profile: x.vpn_profile.clone(),
        };
        let o = classify(servers::create(c, input), &x.name, w)?;
        count(o, &mut s.added.servers, &mut s.skipped.servers);
    }

    for t in &f.tunnels {
        let o = if id_by_name(c, "tunnels", &t.name)?.is_some() {
            Outcome::Skipped
        } else if let Some(server_id) = id_by_name(c, "servers", &t.server)? {
            // `create` deja `enabled = 0`: nada se levanta solo al arrancar.
            let input = TunnelInput {
                server_id,
                name: t.name.clone(),
                kind: t.kind,
                listen_port: t.listen_port,
                target_host: t.target_host.clone(),
                target_port: t.target_port,
            };
            classify(tunnels::create(c, input), &t.name, w)?
        } else {
            w.push(Msg::ImportItemInvalid {
                name: t.name.clone(),
            });
            Outcome::Skipped
        };
        count(o, &mut s.added.tunnels, &mut s.skipped.tunnels);
    }

    for r in &f.repositories {
        let p = Path::new(&r.path);
        let exists: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM repositories WHERE path = ?1)",
            [&r.path],
            |row| row.get(0),
        )?;
        let o = if exists {
            Outcome::Skipped
        } else if !p.is_absolute() || !(env.is_repo)(p) {
            w.push(Msg::ImportRepoMissing {
                path: r.path.clone(),
            });
            Outcome::Skipped
        } else {
            classify(repos::add(c, &r.name, &r.path), &r.name, w)?
        };
        count(o, &mut s.added.repositories, &mut s.skipped.repositories);
    }

    for (k, v) in &f.settings {
        let valid = match k.as_str() {
            SHORTCUT_KEY => crate::platform::launcher::parse(v).is_ok(),
            RETENTION_KEY => v.parse::<u32>().is_ok_and(|d| (1..=3650).contains(&d)),
            _ => false, // clave desconocida: no se escribe
        };
        if !valid {
            w.push(Msg::ImportItemInvalid { name: k.clone() });
            s.skipped.settings += 1;
            continue;
        }
        // Solo las que faltan: la preferencia local gana.
        let n = c.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO NOTHING",
            [k, v],
        )?;
        count(
            if n == 1 {
                Outcome::Added
            } else {
                Outcome::Skipped
            },
            &mut s.added.settings,
            &mut s.skipped.settings,
        );
    }
    Ok(s)
}

/// Ruta absoluta a un `.json`, con `~` expandido.
fn json_path(p: &str) -> AppResult<PathBuf> {
    if p.len() > 4096 || p.chars().any(char::is_control) {
        return Err(Msg::PathInvalid.into());
    }
    let p = expand_home(p.trim(), std::env::home_dir().as_deref());
    if !p.is_absolute() || p.extension().is_none_or(|e| e != "json") {
        return Err(Msg::ConfigPathExpected.into());
    }
    Ok(p)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn store_err(e: StoreError) -> AppError {
    AppError::from(e)
}

/// Escribe el archivo con 0600. Si ya existe, pide confirmación (`overwrite`).
fn write_private(path: &Path, bytes: &[u8], overwrite: bool) -> AppResult<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Err(Msg::PathInvalid.into()), // ni enlaces ni carpetas
        Ok(_) if !overwrite => {
            return Err(AppError::NeedsConfirmation(vec![Msg::Overwrites {
                path: path.display().to_string(),
            }]));
        }
        _ => {}
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(AppError::internal)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))
        .and_then(|()| f.write_all(bytes))
        .map_err(AppError::internal)
}

fn read_config(path: &Path) -> AppResult<ConfigFile> {
    let m = fs::metadata(path).map_err(|_| Msg::PathMissing)?;
    if !m.is_file() {
        return Err(Msg::PathNotFile {
            path: path.display().to_string(),
        }
        .into());
    }
    if m.len() > MAX_BYTES {
        return Err(Msg::FileTooLarge {
            path: path.display().to_string(),
        }
        .into());
    }
    let text = fs::read_to_string(path).map_err(|_| Msg::ConfigInvalid)?;
    parse(&text)
}

fn parse(text: &str) -> AppResult<ConfigFile> {
    let f: ConfigFile = serde_json::from_str(text).map_err(|_| Msg::ConfigInvalid)?;
    if f.format != FORMAT || f.version != VERSION {
        return Err(Msg::ConfigInvalid.into());
    }
    Ok(f)
}

#[tauri::command]
pub fn config_export(db: State<'_, Db>, path: String, overwrite: bool) -> AppResult<()> {
    let p = json_path(&path)?;
    let f = export(&db.conn(), now()).map_err(store_err)?;
    let json = serde_json::to_vec_pretty(&f).map_err(AppError::internal)?;
    let res = write_private(&p, &json, overwrite);
    if !matches!(res, Err(AppError::NeedsConfirmation(_))) {
        let (status, detail) = match &res {
            Ok(()) => (Status::Ok, None),
            Err(e) => (Status::Error, act::detail_of(e)),
        };
        let entity = Some(Entity::Name(p.display().to_string()));
        act::record(
            &db,
            Module::Config,
            Action::Exported,
            status,
            entity,
            detail,
        );
    }
    res?;
    tracing::info!(servers = f.servers.len(), "configuración exportada");
    Ok(())
}

/// Fusiona el archivo en una transacción; los avisos no la abortan.
#[tauri::command]
pub fn config_import(
    db: State<'_, Db>,
    vpn: State<'_, Vpn>,
    path: String,
) -> AppResult<ImportSummary> {
    let p = json_path(&path)?;
    let f = read_config(&p)?;
    let profiles = vpn.profiles();
    let env = Env {
        file_exists: &|p| p.is_file(),
        // `.git` es carpeta en un clon y archivo en un worktree.
        is_repo: &|p| p.join(".git").exists(),
        vpn_profiles: &profiles,
    };
    let summary = {
        let mut c = db.conn();
        let tx = c.transaction().map_err(AppError::internal)?;
        let s = import(&tx, &f, &env).map_err(store_err)?;
        tx.commit().map_err(AppError::internal)?;
        s
    };
    let status = if summary.warnings.is_empty() {
        Status::Ok
    } else {
        Status::Info
    };
    let entity = Some(Entity::Name(p.display().to_string()));
    act::record(&db, Module::Config, Action::Imported, status, entity, None);
    tracing::info!(warnings = summary.warnings.len(), "configuración importada");
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;

    fn seed(c: &Connection) {
        c.execute_batch(
            "INSERT INTO keys (name, path, imported) VALUES ('k', '/llaves/k', 0);
             INSERT INTO servers (name, host, port, user, environment, key_id, vpn_profile)
               VALUES ('web', 'web.example.com', 2222, 'deploy', 'production', 1, 'oficina');
             INSERT INTO servers (name, ssh_alias) VALUES ('db', 'db');
             INSERT INTO tunnels (server_id, name, kind, listen_port, target_host, target_port, enabled)
               VALUES (2, 'pg', 'local', 15432, 'localhost', 5432, 1);
             INSERT INTO repositories (name, path) VALUES ('app', '/code/app');
             INSERT INTO settings (key, value) VALUES ('activity.retention_days', '30');
             INSERT INTO transfers (server_id, direction, local_path, remote_path)
               VALUES (1, 'upload', '/a', '/b');
             INSERT INTO activity_logs (module, action, status) VALUES ('vpn', 'connected', 'ok');",
        )
        .unwrap();
    }

    fn env_all<'a>(profiles: &'a [String]) -> Env<'a> {
        Env {
            file_exists: &|_| true,
            is_repo: &|_| true,
            vpn_profiles: profiles,
        }
    }

    #[test]
    fn ida_y_vuelta_en_base_vacia() {
        let a = test_conn();
        seed(&a);
        let f = export(&a, 7).unwrap();
        // Sin historial ni actividad en el archivo.
        let json = serde_json::to_string(&f).unwrap();
        assert!(!json.contains("transfers") && !json.contains("activity_logs"));
        assert!(!json.contains("\"imported\""));

        let b = test_conn();
        let profiles = ["oficina".to_owned()];
        let s = import(&b, &parse(&json).unwrap(), &env_all(&profiles)).unwrap();
        assert_eq!(
            s.added,
            Counts {
                servers: 2,
                keys: 1,
                tunnels: 1,
                repositories: 1,
                settings: 1
            }
        );
        assert!(s.warnings.is_empty(), "{:?}", s.warnings);
        assert_eq!(export(&b, 7).unwrap(), f);
        let enabled: bool = b
            .query_row("SELECT enabled FROM tunnels", [], |r| r.get(0))
            .unwrap();
        assert!(!enabled, "los túneles entran desactivados");
    }

    #[test]
    fn importar_dos_veces_no_duplica() {
        let a = test_conn();
        seed(&a);
        let f = export(&a, 0).unwrap();
        let b = test_conn();
        let profiles = ["oficina".to_owned()];
        import(&b, &f, &env_all(&profiles)).unwrap();
        let s = import(&b, &f, &env_all(&profiles)).unwrap();
        assert_eq!(s.added, Counts::default());
        assert_eq!(s.skipped.servers, 2);
        assert_eq!(s.skipped.tunnels, 1);
        assert!(s.warnings.is_empty());
    }

    #[test]
    fn faltantes_dan_avisos_y_no_errores() {
        let a = test_conn();
        seed(&a);
        let f = export(&a, 0).unwrap();
        let b = test_conn();
        // Este equipo no tiene la llave, ni el repo, ni el perfil VPN.
        let env = Env {
            file_exists: &|_| false,
            is_repo: &|_| false,
            vpn_profiles: &[],
        };
        let s = import(&b, &f, &env).unwrap();
        assert_eq!(s.added.servers, 2);
        assert_eq!(s.added.keys, 0);
        assert_eq!(s.added.repositories, 0);
        assert!(
            s.warnings
                .contains(&Msg::ImportKeyMissing { name: "k".into() })
        );
        assert!(s.warnings.contains(&Msg::ImportServerNoKey {
            server: "web".into()
        }));
        assert!(s.warnings.contains(&Msg::ImportVpnMissing {
            server: "web".into(),
            profile: "oficina".into()
        }));
        assert!(s.warnings.contains(&Msg::ImportRepoMissing {
            path: "/code/app".into()
        }));
        let key: Option<u32> = b
            .query_row("SELECT key_id FROM servers WHERE name = 'web'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(key, None);
    }

    #[test]
    fn elementos_invalidos_se_omiten_con_aviso() {
        let mut f = export(&test_conn(), 0).unwrap();
        f.servers.push(ServerX {
            name: "malo".into(),
            target: Target::Alias {
                alias: "-oProxyCommand=x".into(),
            },
            environment: Environment::Development,
            favorite: false,
            notes: String::new(),
            key: None,
            vpn_profile: None,
        });
        f.settings
            .insert("activity.retention_days".into(), "0".into());
        f.settings.insert("otra.cosa".into(), "x".into());
        let b = test_conn();
        let s = import(&b, &f, &env_all(&[])).unwrap();
        assert_eq!(s.added, Counts::default());
        assert_eq!(s.warnings.len(), 3);
    }

    #[test]
    fn rechaza_formato_y_version() {
        assert!(parse("no es json").is_err());
        assert!(parse(r#"{"format":"otro"}"#).is_err());
        let mut f = export(&test_conn(), 0).unwrap();
        f.version = 2;
        assert!(parse(&serde_json::to_string(&f).unwrap()).is_err());
        f.version = 1;
        assert!(parse(&serde_json::to_string(&f).unwrap()).is_ok());
    }

    #[test]
    fn exportar_pide_confirmacion_y_escribe_0600() {
        let dir = std::env::temp_dir().join(format!("hangar-config-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.json");
        write_private(&p, b"{}", false).unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(matches!(
            write_private(&p, b"[]", false),
            Err(AppError::NeedsConfirmation(_))
        ));
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&p, b"[]", true).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"[]");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let link = dir.join("l.json");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        assert!(write_private(&link, b"x", true).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rutas_de_configuracion() {
        assert!(json_path("/tmp/c.json").is_ok());
        assert!(json_path("c.json").is_err());
        assert!(json_path("/tmp/c.txt").is_err());
        assert!(json_path("/tmp/\u{7}.json").is_err());
    }
}
