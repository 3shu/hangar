//! Inventario de llaves privadas (spec 7.6). Solo se guardan ruta y metadatos;
//! el contenido de una llave nunca se lee, se guarda ni se registra.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Una llave privada ocupa pocos KiB (RSA 4096 ≈ 3,3 KiB).
const MAX_KEY: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum KeyStatus {
    Ok,
    /// Protegida con passphrase (se usará vía ssh-agent; no la guarda la app).
    Passphrase,
    NotAKey,
    Missing,
    /// Permisos amplios: `ssh-keygen` la rechazaría; se comprueba tras corregirlos.
    Unchecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct KeyCheck {
    pub mode: u32,
    /// 0600 o 0400, lo que exige OpenSSH.
    pub perms_ok: bool,
    pub status: KeyStatus,
    /// iCloud Drive, Dropbox u otra carpeta sincronizada (spec 7.6).
    pub synced_folder: bool,
}

/// Estado de la llave en disco. El formato y la passphrase los decide
/// `ssh-keygen -y -P ""`: la app nunca abre el archivo.
pub fn check(keygen: &Path, path: &Path) -> KeyCheck {
    let synced_folder = synced_folder(path);
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => {
            return KeyCheck {
                mode: 0,
                perms_ok: false,
                status: KeyStatus::Missing,
                synced_folder,
            };
        }
    };
    let mode = meta.permissions().mode() & 0o777;
    let perms_ok = mode == 0o600 || mode == 0o400;
    let status = if !meta.is_file() {
        KeyStatus::NotAKey
    } else if !perms_ok {
        KeyStatus::Unchecked
    } else {
        keygen_status(keygen, path)
    };
    KeyCheck {
        mode,
        perms_ok,
        status,
        synced_folder,
    }
}

fn keygen_status(keygen: &Path, path: &Path) -> KeyStatus {
    // stdout es la llave pública: se descarta. `-P ""` evita cualquier prompt.
    let out = Command::new(keygen)
        .args(["-y", "-P", "", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match out {
        Ok(o) if o.status.success() => KeyStatus::Ok,
        Ok(o) if String::from_utf8_lossy(&o.stderr).contains("incorrect passphrase") => {
            KeyStatus::Passphrase
        }
        _ => KeyStatus::NotAKey,
    }
}

/// Por componentes de la ruta; ponytail: lista corta, ampliar si aparece otro servicio.
pub fn synced_folder(path: &Path) -> bool {
    path.components().any(|c| {
        matches!(
            c.as_os_str().to_str(),
            Some("Mobile Documents" | "CloudStorage" | "Dropbox")
        )
    })
}

/// ¿Es una llave privada? Sin modificar el original: con permisos amplios,
/// `ssh-keygen` la rechazaría, así que se comprueba una copia temporal 0600 en
/// `root` que se borra enseguida. Así nunca se pide un chmod sobre algo que no
/// es una llave.
pub fn probe(keygen: &Path, path: &Path, root: &Path) -> io::Result<KeyStatus> {
    let c = check(keygen, path);
    if c.status != KeyStatus::Unchecked {
        return Ok(c.status);
    }
    let tmp = copy_private(path, root)?;
    let status = check(keygen, &tmp).status;
    delete_copy(&tmp, root)?;
    Ok(status)
}

/// Solo con confirmación explícita del usuario (spec 7.6).
pub fn fix_perms(path: &Path) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

/// Copia `src` a un archivo nuevo de `root` (0700) con 0600. El original no se toca.
pub fn copy_private(src: &Path, root: &Path) -> io::Result<PathBuf> {
    DirBuilder::new().recursive(true).mode(0o700).create(root)?;
    let mut data = Vec::new();
    fs::File::open(src)?
        .take(MAX_KEY + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_KEY {
        return Err(io::Error::other(
            "el archivo es demasiado grande para ser una llave",
        ));
    }
    let stem: String = src
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dst = root.join(format!("{stem}-{nanos}"));
    // create_new: nunca sobrescribe otra copia.
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&dst)?;
    if let Err(e) = io::Write::write_all(&mut f, &data) {
        let _ = fs::remove_file(&dst); // solo la copia parcial propia
        return Err(e);
    }
    Ok(dst)
}

/// Borra una copia importada. Se niega a tocar nada fuera de `root`.
pub fn delete_copy(path: &Path, root: &Path) -> io::Result<()> {
    if !path.starts_with(root) || path.components().any(|c| c == Component::ParentDir) {
        return Err(io::Error::other("la ruta no es una copia de Hangar"));
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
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
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hangar-keys-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn keygen() -> Option<PathBuf> {
        crate::core::binaries::resolve("ssh-keygen", &[])
    }

    /// Llave ed25519 generada (nunca un archivo real), 0600.
    fn fixture(keygen: &Path, dir: &Path, name: &str, pass: &str) -> PathBuf {
        let p = dir.join(name);
        let ok = Command::new(keygen)
            .args(["-q", "-t", "ed25519", "-N", pass, "-f"])
            .arg(&p)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        p
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn chmod(p: &Path, m: u32) {
        fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    }

    #[test]
    fn check_llave_sin_passphrase() {
        let Some(kg) = keygen() else { return };
        let t = TempDir::new("plain");
        let k = fixture(&kg, &t.0, "id", "");
        let c = check(&kg, &k);
        assert_eq!((c.mode, c.perms_ok, c.status), (0o600, true, KeyStatus::Ok));
        assert!(!c.synced_folder);
        chmod(&k, 0o400);
        assert_eq!(check(&kg, &k).status, KeyStatus::Ok, "0400 también vale");
        chmod(&k, 0o644);
        let c = check(&kg, &k);
        assert_eq!(
            (c.mode, c.perms_ok, c.status),
            (0o644, false, KeyStatus::Unchecked)
        );
        fix_perms(&k).unwrap();
        assert_eq!(mode(&k), 0o600);
        assert_eq!(check(&kg, &k).status, KeyStatus::Ok);
    }

    #[test]
    fn check_passphrase_y_no_llave() {
        let Some(kg) = keygen() else { return };
        let t = TempDir::new("varias");
        let enc = fixture(&kg, &t.0, "enc", "secreto");
        assert_eq!(check(&kg, &enc).status, KeyStatus::Passphrase);
        let txt = t.0.join("nota.txt");
        fs::write(&txt, "no soy una llave").unwrap();
        chmod(&txt, 0o600);
        assert_eq!(check(&kg, &txt).status, KeyStatus::NotAKey);
        let publ = enc.with_extension("pub");
        chmod(&publ, 0o600);
        assert_eq!(check(&kg, &publ).status, KeyStatus::NotAKey);
        assert_eq!(check(&kg, &t.0).status, KeyStatus::NotAKey, "directorio");
        assert_eq!(
            check(&kg, &t.0.join("no-existe")).status,
            KeyStatus::Missing
        );
    }

    #[test]
    fn probe_con_permisos_amplios_no_toca_el_archivo() {
        let Some(kg) = keygen() else { return };
        let t = TempDir::new("probe");
        let root = t.0.join("keys");
        let k = fixture(&kg, &t.0, "id", "");
        let publ = k.with_extension("pub");
        chmod(&k, 0o644);
        chmod(&publ, 0o644);
        assert_eq!(probe(&kg, &k, &root).unwrap(), KeyStatus::Ok);
        assert_eq!(probe(&kg, &publ, &root).unwrap(), KeyStatus::NotAKey);
        assert_eq!((mode(&k), mode(&publ)), (0o644, 0o644), "sin chmod");
        assert_eq!(
            fs::read_dir(&root).unwrap().count(),
            0,
            "sin copias temporales"
        );
        chmod(&k, 0o600);
        assert_eq!(probe(&kg, &k, &root).unwrap(), KeyStatus::Ok);
        assert_eq!(probe(&kg, &t.0, &root).unwrap(), KeyStatus::NotAKey);
    }

    #[test]
    fn carpeta_sincronizada() {
        for p in [
            "/Users/a/Library/Mobile Documents/com~apple~CloudDocs/k.pem",
            "/Users/a/Library/CloudStorage/GoogleDrive-a/k.pem",
            "/Users/a/Dropbox/k.pem",
        ] {
            assert!(synced_folder(Path::new(p)), "{p}");
        }
        assert!(!synced_folder(Path::new("/Users/a/.ssh/k.pem")));
        assert!(!synced_folder(Path::new("/Users/a/Dropboxes/k.pem")));
    }

    #[test]
    fn copia_privada() {
        let Some(kg) = keygen() else { return };
        let t = TempDir::new("copia");
        let orig = fixture(&kg, &t.0, "aws.pem", "");
        chmod(&orig, 0o644);
        let root = t.0.join("keys");
        let copy = copy_private(&orig, &root).unwrap();
        assert!(copy.starts_with(&root));
        assert_eq!(mode(&root), 0o700);
        assert_eq!(mode(&copy), 0o600);
        assert_eq!(fs::read(&copy).unwrap(), fs::read(&orig).unwrap());
        assert_eq!(mode(&orig), 0o644, "el original no se toca");
        assert_ne!(
            copy_private(&orig, &root).unwrap(),
            copy,
            "otra copia, otro nombre"
        );

        assert!(delete_copy(&orig, &root).is_err(), "fuera de root");
        assert!(orig.exists());
        delete_copy(&copy, &root).unwrap();
        assert!(!copy.exists());
        delete_copy(&copy, &root).unwrap(); // ya no estaba
    }

    #[test]
    fn copia_rechaza_archivos_grandes() {
        let t = TempDir::new("grande");
        let big = t.0.join("big");
        fs::write(&big, vec![b'a'; MAX_KEY as usize + 1]).unwrap();
        let root = t.0.join("keys");
        assert!(copy_private(&big, &root).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0, "sin restos");
    }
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
            vpn_profile: None,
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
