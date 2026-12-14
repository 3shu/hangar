//! Activity Center (ADR-015): eventos que importan al usuario, con retención.
//! Registrar nunca rompe la acción original: un fallo solo deja un `warn`.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult, Msg};
use crate::features::tunnels::supervisor::TunnelState;
use crate::features::vpn::management::VpnState;
use crate::features::vpn::service::VpnStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Module {
    Vpn,
    Ssh,
    Tunnel,
    Transfer,
    Git,
    Server,
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Connected,
    Disconnected,
    Failed,
    Reconnecting,
    Imported,
    Deleted,
    SessionOpened,
    Connectivity,
    Up,
    Down,
    Completed,
    Canceled,
    Fetch,
    Pull,
    Push,
    Created,
    KeyRegistered,
    KeyDeleted,
    Exported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Ok,
    Error,
    Info,
}

/// A qué se refiere el evento. Se guarda su nombre del momento: sobrevive al borrado.
pub enum Entity {
    Server(u32),
    Tunnel(u32),
    Transfer(u32),
    Repo(u32),
    Name(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: u32,
    /// Segundos Unix.
    #[specta(type = u32)] // `number` en TS: exacto hasta 2^53
    pub at: i64,
    pub module: Module,
    pub action: Action,
    pub status: Status,
    pub entity: Option<String>,
    pub detail: Option<Msg>,
}

const RETENTION_KEY: &str = "activity.retention_days";
const DEFAULT_DAYS: u32 = 90;
const MAX_DAYS: u32 = 3650;
const MAX_LIST: u32 = 500;

pub fn record(
    db: &Db,
    module: Module,
    action: Action,
    status: Status,
    entity: Option<Entity>,
    detail: Option<Msg>,
) {
    if let Err(e) = insert(&db.conn(), module, action, status, entity, detail) {
        tracing::warn!(error = %e, ?module, ?action, "no se pudo registrar la actividad");
    }
}

/// `record` desde donde solo hay un `AppHandle` (hilos, cierres de eventos).
pub fn record_app(
    app: &AppHandle,
    module: Module,
    action: Action,
    status: Status,
    entity: Option<Entity>,
    detail: Option<Msg>,
) {
    if let Some(db) = app.try_state::<Db>() {
        record(&db, module, action, status, entity, detail);
    }
}

/// El `Msg` de un error, para guardarlo como detalle.
pub fn detail_of(e: &AppError) -> Option<Msg> {
    match e {
        AppError::Internal(m) | AppError::InvalidArgument(m) => Some(m.clone()),
        AppError::NeedsConfirmation(_) => None,
    }
}

fn insert(
    c: &Connection,
    module: Module,
    action: Action,
    status: Status,
    entity: Option<Entity>,
    detail: Option<Msg>,
) -> rusqlite::Result<()> {
    let entity = entity.map(|e| entity_name(c, e)).transpose()?.flatten();
    let detail = detail.map(|m| serde_json::to_string(&m.redacted()).unwrap_or_default());
    c.execute(
        "INSERT INTO activity_logs (module, action, status, entity, detail)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![code(&module), code(&action), code(&status), entity, detail],
    )?;
    Ok(())
}

fn entity_name(c: &Connection, e: Entity) -> rusqlite::Result<Option<String>> {
    let (sql, id) = match e {
        Entity::Name(n) => return Ok(Some(n)),
        Entity::Server(id) => ("SELECT name FROM servers WHERE id = ?1", id),
        Entity::Tunnel(id) => ("SELECT name FROM tunnels WHERE id = ?1", id),
        Entity::Repo(id) => ("SELECT name FROM repositories WHERE id = ?1", id),
        Entity::Transfer(id) => (
            "SELECT s.name || ':' || t.remote_path FROM transfers t
             JOIN servers s ON s.id = t.server_id WHERE t.id = ?1",
            id,
        ),
    };
    c.query_row(sql, [id], |r| r.get(0)).optional()
}

/// Nombre en camelCase de una variante unitaria, igual que en el JSON.
fn code<T: Serialize>(t: &T) -> String {
    serde_json::to_value(t)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn decode<T: DeserializeOwned>(s: String) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(s)).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into())
    })
}

fn list(c: &Connection, module: Option<Module>, limit: u32) -> rusqlite::Result<Vec<Activity>> {
    let mut st = c.prepare(
        "SELECT id, at, module, action, status, entity, detail FROM activity_logs
         WHERE ?1 IS NULL OR module = ?1 ORDER BY at DESC, id DESC LIMIT ?2",
    )?;
    st.query_map(params![module.map(|m| code(&m)), limit], |r| {
        Ok(Activity {
            id: r.get(0)?,
            at: r.get(1)?,
            module: decode(r.get(2)?)?,
            action: decode(r.get(3)?)?,
            status: decode(r.get(4)?)?,
            entity: r.get(5)?,
            detail: r
                .get::<_, Option<String>>(6)?
                .and_then(|s| serde_json::from_str(&s).ok()),
        })
    })?
    .collect()
}

fn retention(c: &Connection) -> rusqlite::Result<u32> {
    let v: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [RETENTION_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|s| s.parse().ok())
        .filter(|d| (1..=MAX_DAYS).contains(d))
        .unwrap_or(DEFAULT_DAYS))
}

/// Borra lo que supera la retención; devuelve cuántas entradas quitó.
fn prune(c: &Connection, now: i64) -> rusqlite::Result<usize> {
    let days = retention(c)?;
    c.execute(
        "DELETE FROM activity_logs WHERE at < ?1",
        [now - i64::from(days) * 86_400],
    )
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn prune_logged(db: &Db) {
    match prune(&db.conn(), now()) {
        Ok(0) => {}
        Ok(n) => tracing::info!(n, "actividad antigua borrada"),
        Err(e) => tracing::warn!(error = %e, "no se pudo limpiar la actividad"),
    }
}

/// Limpieza al arrancar y cada 24 h.
pub fn start_pruning(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("activity-prune".into())
        .spawn(move || {
            loop {
                if let Some(db) = app.try_state::<Db>() {
                    prune_logged(&db);
                }
                std::thread::sleep(Duration::from_secs(86_400));
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "no se pudo lanzar la limpieza de actividad");
    }
}

/// Evento de un cambio de estado de la VPN; nada si no cambió o está conectando.
fn vpn_event(prev: VpnState, now: VpnState) -> Option<(Action, Status)> {
    if prev == now {
        return None;
    }
    match now {
        VpnState::Connected => Some((Action::Connected, Status::Ok)),
        VpnState::Reconnecting => Some((Action::Reconnecting, Status::Info)),
        VpnState::Error => Some((Action::Failed, Status::Error)),
        VpnState::Disconnected => Some((Action::Disconnected, Status::Info)),
        VpnState::Connecting => None,
    }
}

/// Recuerda el último estado y perfil de la VPN para registrar solo transiciones.
pub struct VpnLog(Mutex<(VpnState, Option<String>)>);

impl Default for VpnLog {
    fn default() -> Self {
        Self(Mutex::new((VpnState::Disconnected, None)))
    }
}

impl VpnLog {
    pub fn observe(&self, app: &AppHandle, s: &VpnStatus) {
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let prev = g.0;
        g.0 = s.state;
        if s.profile.is_some() {
            g.1 = s.profile.clone();
        }
        let profile = g.1.clone();
        drop(g);
        if let Some((action, status)) = vpn_event(prev, s.state) {
            let detail = (status == Status::Error)
                .then(|| s.detail.clone())
                .flatten();
            record_app(
                app,
                Module::Vpn,
                action,
                status,
                profile.map(Entity::Name),
                detail,
            );
        }
    }
}

/// Evento de un estado del túnel; `States::set` ya descarta los repetidos.
pub fn tunnel_event(s: &TunnelState) -> Option<(Action, Status, Option<Msg>)> {
    match s {
        TunnelState::Active => Some((Action::Up, Status::Ok, None)),
        TunnelState::Stopped => Some((Action::Down, Status::Info, None)),
        TunnelState::Failed { error } => Some((Action::Failed, Status::Error, Some(error.clone()))),
        TunnelState::Starting | TunnelState::Retrying { .. } => None,
    }
}

#[tauri::command]
pub fn activity_list(
    db: State<'_, Db>,
    module: Option<Module>,
    limit: u32,
) -> AppResult<Vec<Activity>> {
    list(&db.conn(), module, limit.clamp(1, MAX_LIST)).map_err(AppError::internal)
}

#[tauri::command]
pub fn activity_clear(db: State<'_, Db>) -> AppResult<()> {
    db.conn()
        .execute("DELETE FROM activity_logs", [])
        .map_err(AppError::internal)?;
    tracing::info!("actividad vaciada");
    Ok(())
}

#[tauri::command]
pub fn activity_retention(db: State<'_, Db>) -> AppResult<u32> {
    retention(&db.conn()).map_err(AppError::internal)
}

/// Guarda la retención (1 a 3650 días) y limpia en el acto.
#[tauri::command]
pub fn activity_set_retention(db: State<'_, Db>, days: u32) -> AppResult<u32> {
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(Msg::RetentionRange.into());
    }
    db.conn()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [RETENTION_KEY, &days.to_string()],
        )
        .map_err(AppError::internal)?;
    prune_logged(&db);
    Ok(days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db::test_conn;

    fn add(c: &Connection, module: Module, entity: Option<Entity>, detail: Option<Msg>) {
        insert(c, module, Action::Created, Status::Ok, entity, detail).unwrap();
    }

    #[test]
    fn registra_lista_y_filtra() {
        let c = test_conn();
        c.execute(
            "INSERT INTO servers (name, ssh_alias) VALUES ('web', 'web')",
            [],
        )
        .unwrap();
        add(&c, Module::Server, Some(Entity::Server(1)), None);
        add(&c, Module::Git, Some(Entity::Name("repo".into())), None);
        add(&c, Module::Server, Some(Entity::Server(99)), None); // ya no existe

        let all = list(&c, None, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].entity, None); // la más reciente primero
        assert_eq!(all[2].entity.as_deref(), Some("web"));
        assert_eq!(all[2].action, Action::Created);

        let git = list(&c, Some(Module::Git), 10).unwrap();
        assert_eq!(git.len(), 1);
        assert_eq!(git[0].entity.as_deref(), Some("repo"));
        assert_eq!(list(&c, None, 1).unwrap().len(), 1);
    }

    #[test]
    fn el_detalle_se_guarda_redactado() {
        let c = test_conn();
        let m = Msg::Raw {
            text: "fatal: https://u:CANARIO@host/r.git".into(),
        };
        add(&c, Module::Git, None, Some(m));
        let raw: String = c
            .query_row("SELECT detail FROM activity_logs", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("CANARIO"));
        assert_eq!(
            list(&c, None, 1).unwrap()[0].detail,
            Some(Msg::Raw {
                text: "fatal: https://***@host/r.git".into()
            })
        );
    }

    #[test]
    fn retencion_por_defecto_y_limpieza() {
        let c = test_conn();
        assert_eq!(retention(&c).unwrap(), DEFAULT_DAYS);
        let now = 1_000_000_000;
        for age_days in [0, 2, 100] {
            c.execute(
                "INSERT INTO activity_logs (at, module, action, status) VALUES (?1, 'vpn', 'connected', 'ok')",
                [now - age_days * 86_400 - 1],
            )
            .unwrap();
        }
        assert_eq!(prune(&c, now).unwrap(), 1); // la de 100 días
        c.execute(
            "INSERT INTO settings (key, value) VALUES (?1, '1')",
            [RETENTION_KEY],
        )
        .unwrap();
        assert_eq!(retention(&c).unwrap(), 1);
        assert_eq!(prune(&c, now).unwrap(), 1); // la de 2 días
        assert_eq!(list(&c, None, 10).unwrap().len(), 1);
    }

    /// Spec 8.10 y 14: el canario pasa por los logs, la actividad y el historial de
    /// transferencias, y no aparece en ningún archivo del directorio de datos.
    #[test]
    fn canario_ausente_de_logs_y_base() {
        use crate::core::logging::Redacting;
        use std::fs;

        const CANARIO: &str = "CANARIO-7f3a9c";
        let dir = std::env::temp_dir().join(format!("hangar-canario-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let db = Db::open(&dir).unwrap();

        let log = fs::File::create(dir.join("hangar.log")).unwrap();
        let sub = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Redacting(Mutex::new(log)))
            .finish();
        tracing::subscriber::with_default(sub, || {
            tracing::warn!(password = CANARIO, "campo con nombre sensible");
            tracing::info!(url = %format!("https://u:{CANARIO}@h/r.git"), "url");
            tracing::info!("cabecera Authorization: Bearer {CANARIO}");
        });

        let git = Msg::Raw {
            text: format!("fatal: unable to access 'https://u:{CANARIO}@h/r.git/'"),
        };
        record(
            &db,
            Module::Git,
            Action::Push,
            Status::Error,
            None,
            Some(git),
        );
        {
            let c = db.conn();
            c.execute(
                "INSERT INTO servers (name, ssh_alias) VALUES ('s', 's')",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO transfers (server_id, direction, local_path, remote_path)
                 VALUES (1, 'upload', '/a', '/b')",
                [],
            )
            .unwrap();
            let rsync = Msg::Raw {
                text: format!("rsync: password={CANARIO} rechazada"),
            };
            crate::features::transfers::store::finish(
                &c,
                1,
                crate::features::transfers::store::TransferStatus::Failed,
                0,
                Some(&rsync),
            )
            .unwrap();
            assert_eq!(list(&c, None, 5).unwrap().len(), 1);
        }
        drop(db); // vuelca el WAL

        let mut seen = 0;
        for e in fs::read_dir(&dir).unwrap() {
            let bytes = fs::read(e.unwrap().path()).unwrap();
            assert!(
                !bytes
                    .windows(CANARIO.len())
                    .any(|w| w == CANARIO.as_bytes()),
                "el canario aparece en un archivo"
            );
            seen += 1;
        }
        assert!(seen >= 2); // al menos la base y el log
        let text = fs::read_to_string(dir.join("hangar.log")).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.contains("***"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transiciones_de_la_vpn() {
        use VpnState::*;
        assert_eq!(
            vpn_event(Connecting, Connected),
            Some((Action::Connected, Status::Ok))
        );
        assert_eq!(vpn_event(Connected, Connected), None);
        assert_eq!(vpn_event(Disconnected, Connecting), None);
        assert_eq!(
            vpn_event(Connecting, Error),
            Some((Action::Failed, Status::Error))
        );
        assert_eq!(
            vpn_event(Connected, Disconnected),
            Some((Action::Disconnected, Status::Info))
        );
    }

    #[test]
    fn estados_del_tunel() {
        assert_eq!(tunnel_event(&TunnelState::Starting), None);
        assert_eq!(
            tunnel_event(&TunnelState::Active),
            Some((Action::Up, Status::Ok, None))
        );
        let e = Msg::raw("Connection refused");
        assert_eq!(
            tunnel_event(&TunnelState::Failed { error: e.clone() }),
            Some((Action::Failed, Status::Error, Some(e)))
        );
    }
}
