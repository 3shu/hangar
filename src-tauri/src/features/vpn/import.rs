//! Importación de perfiles `.ovpn` (spec 7.6): el perfil y sus archivos se copian a
//! un directorio propio (0700, archivos 0600) con rutas absolutas. El original no se
//! toca. El contenido se copia en memoria y nunca se registra.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::profile::{self, Finding, ProfileError, tokenize};

/// Un perfil o un certificado ocupan pocos KiB; el límite evita leer `/dev/zero`.
const MAX_FILE: u64 = 1024 * 1024;
pub const PROFILE_NAME: &str = "profile.ovpn";

/// Credenciales en texto plano: no se copian; OpenVPN las pedirá por la interfaz
/// de gestión y la app las entregará desde Keychain (ADR-001).
const CREDENTIALS: &[&str] = &["auth-user-pass", "askpass"];
/// Archivo de credenciales del proxy: sin soporte en el MVP.
const UNSUPPORTED: &[&str] = &["http-proxy", "socks-proxy"];

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Parse(#[from] ProfileError),
    #[error("el perfil contiene directivas no admitidas")]
    Forbidden(Vec<Finding>),
    #[error("el perfil ejecuta programas: requiere confirmación")]
    NeedsConfirmation(Vec<Finding>),
    #[error("línea {line}: {directive} con archivo de credenciales no está soportado")]
    Unsupported { directive: String, line: usize },
    #[error("{0}: no es un archivo regular")]
    NotFile(PathBuf),
    #[error("{0}: demasiado grande")]
    TooLarge(PathBuf),
    #[error("{path}: {reason}")]
    File { path: PathBuf, reason: String },
    #[error("el perfil no es texto UTF-8")]
    NotUtf8,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug)]
pub struct Imported {
    pub dir: PathBuf,
    /// Directivas de script aceptadas por el usuario (no se ejecutan: ADR-001).
    pub findings: Vec<Finding>,
    /// Archivo de credenciales del original, para ofrecer migrarlo a Keychain.
    pub credentials_file: Option<PathBuf>,
}

/// Importa `src` en un subdirectorio nuevo de `root`. Con scripts, solo si
/// `allow_scripts`. Si algo falla no queda nada a medias en `root`.
pub fn import(src: &Path, root: &Path, allow_scripts: bool) -> Result<Imported, ImportError> {
    let text = String::from_utf8(read_limited(src)?).map_err(|_| ImportError::NotUtf8)?;
    let parsed = profile::parse(&text)?;
    if parsed.is_forbidden() {
        return Err(ImportError::Forbidden(parsed.findings));
    }
    if parsed.has_scripts() && !allow_scripts {
        return Err(ImportError::NeedsConfirmation(parsed.findings));
    }
    if let Some(f) = parsed
        .files
        .iter()
        .find(|f| UNSUPPORTED.contains(&f.directive.as_str()))
    {
        return Err(ImportError::Unsupported {
            directive: f.directive.clone(),
            line: f.line,
        });
    }

    // ponytail: credenciales en línea rechazadas; ofrecer migrarlas a Keychain con el
    // resto de credenciales si algún perfil real las trae.
    if parsed.inline.iter().any(|b| b == "auth-user-pass") {
        return Err(ImportError::Unsupported {
            directive: "<auth-user-pass>".into(),
            line: 0,
        });
    }

    let base = src.parent().unwrap_or(Path::new("."));
    let dir = root.join(dir_name(src));
    let tmp = root.join(format!(".tmp-{}", dir_name(src)));
    mkdir_private(root)?;
    mkdir_private(&tmp)?;
    let result = (|| {
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let mut credentials_file = None;
        let mut used: Vec<String> = vec![PROFILE_NAME.into()];
        for f in &parsed.files {
            let orig = base.join(&f.path);
            let line = &mut lines[f.line - 1];
            if CREDENTIALS.contains(&f.directive.as_str()) {
                credentials_file = Some(orig);
                *line = f.directive.clone();
                continue;
            }
            let name = unique_name(&orig, &mut used);
            write_private(&tmp.join(&name), &read_limited(&orig)?)?;
            *line = rewrite(line, &dir.join(&name));
        }
        let mut out = lines.join("\n");
        out.push('\n');
        write_private(&tmp.join(PROFILE_NAME), out.as_bytes())?;
        fs::rename(&tmp, &dir)?;
        Ok(Imported {
            dir: dir.clone(),
            findings: parsed.findings.clone(),
            credentials_file,
        })
    })();
    if result.is_err() {
        // Solo la copia temporal propia; el original nunca se borra.
        let _ = fs::remove_dir_all(&tmp);
    }
    result
}

fn read_limited(path: &Path) -> Result<Vec<u8>, ImportError> {
    let meta = fs::metadata(path).map_err(|e| ImportError::File {
        path: path.to_owned(),
        reason: e.to_string(),
    })?;
    if !meta.is_file() {
        return Err(ImportError::NotFile(path.to_owned()));
    }
    if meta.len() > MAX_FILE {
        return Err(ImportError::TooLarge(path.to_owned()));
    }
    let mut buf = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut buf)?;
    Ok(buf)
}

fn mkdir_private(p: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(p)
}

fn write_private(p: &Path, data: &[u8]) -> std::io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(p)?
        .write_all(data)
}

/// `<nombre del perfil>-<ms>`, solo con caracteres seguros.
fn dir_name(src: &Path) -> String {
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
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("{stem}-{ms}")
}

/// Nombre de archivo del original, saneado y sin repetir dentro del directorio.
fn unique_name(orig: &Path, used: &mut Vec<String>) -> String {
    let base: String = orig
        .file_name()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || ".-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base = if base.is_empty() || base.starts_with('.') {
        format!("file{base}")
    } else {
        base
    };
    let mut name = base.clone();
    let mut n = 1;
    while used.contains(&name) {
        n += 1;
        name = format!("{n}-{base}");
    }
    used.push(name.clone());
    name
}

/// Sustituye el primer argumento (la ruta) y conserva el resto (p. ej. la dirección
/// de `tls-auth`). Solo se llama con directivas de [`profile::FILE_ARGS`] de índice 0.
fn rewrite(line: &str, path: &Path) -> String {
    let tokens = tokenize(line.trim()).unwrap_or_default();
    let mut out = vec![tokens.first().cloned().unwrap_or_default()];
    out.push(quote(&path.to_string_lossy()));
    out.extend(tokens.iter().skip(2).map(|t| quote(t)));
    out.join(" ")
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "hangar-import-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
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

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    /// Perfil sintético con archivos de texto falsos (no son material real).
    fn fixture(t: &TempDir) -> PathBuf {
        let src = t.0.join("orig");
        fs::create_dir_all(src.join("sub dir")).unwrap();
        fs::write(src.join("ca.crt"), "CA-FALSA").unwrap();
        fs::write(src.join("sub dir/ca.crt"), "OTRA-CA").unwrap();
        fs::write(src.join("ta.bin"), "TA-FALSA").unwrap();
        fs::write(src.join("creds.txt"), "usuario\nCANARIO-SECRETO\n").unwrap();
        let p = src.join("Mi VPN.ovpn");
        fs::write(
            &p,
            "client\nremote vpn.example.test 1194\nca ca.crt\nextra-certs \"sub dir/ca.crt\"\ntls-auth ta.bin 1\nauth-user-pass creds.txt\n",
        )
        .unwrap();
        p
    }

    #[test]
    fn copia_privada_con_rutas_absolutas() {
        let t = TempDir::new("ok");
        let src = fixture(&t);
        let original = fs::read(&src).unwrap();
        let root = t.0.join("data/vpn");
        let imp = import(&src, &root, false).unwrap();

        assert_eq!(mode(&root), 0o700);
        assert_eq!(mode(&imp.dir), 0o700);
        assert!(imp.dir.starts_with(&root));
        let text = fs::read_to_string(imp.dir.join(PROFILE_NAME)).unwrap();
        let p = profile::parse(&text).unwrap();
        let copies: Vec<_> = p.files.iter().map(|f| PathBuf::from(&f.path)).collect();
        assert_eq!(copies.len(), 3, "{text}");
        for c in &copies {
            assert!(c.starts_with(&imp.dir), "{}", c.display());
            assert_eq!(mode(c), 0o600);
        }
        assert_eq!(fs::read(&copies[0]).unwrap(), b"CA-FALSA");
        assert_eq!(
            fs::read(&copies[1]).unwrap(),
            b"OTRA-CA",
            "sin pisar el homónimo"
        );
        assert!(
            text.contains("tls-auth") && text.contains("\" \"1\""),
            "conserva la dirección"
        );
        assert_eq!(mode(&imp.dir.join(PROFILE_NAME)), 0o600);

        // Credenciales: ni se copian ni quedan referenciadas.
        assert_eq!(
            imp.credentials_file,
            Some(src.parent().unwrap().join("creds.txt"))
        );
        assert!(text.contains("\nauth-user-pass\n"));
        for e in fs::read_dir(&imp.dir).unwrap() {
            let data = fs::read(e.unwrap().path()).unwrap();
            assert!(!String::from_utf8_lossy(&data).contains("CANARIO-SECRETO"));
        }

        // El original sigue intacto y moverlo no afecta a la copia.
        assert_eq!(fs::read(&src).unwrap(), original);
        fs::rename(src.parent().unwrap(), t.0.join("movido")).unwrap();
        assert!(copies.iter().all(|c| c.exists()));
    }

    #[test]
    fn scripts_solo_con_confirmacion() {
        let t = TempDir::new("scripts");
        let src = t.0.join("s.ovpn");
        fs::write(&src, "client\nup /x.sh\n").unwrap();
        let root = t.0.join("vpn");
        assert!(matches!(
            import(&src, &root, false),
            Err(ImportError::NeedsConfirmation(f)) if f.len() == 1
        ));
        let imp = import(&src, &root, true).unwrap();
        assert_eq!(imp.findings.len(), 1);
    }

    #[test]
    fn rechazos_sin_dejar_restos() {
        let t = TempDir::new("rechazo");
        let root = t.0.join("vpn");
        let cases = [
            ("prohibido.ovpn", "script-security 2\n"),
            ("falta.ovpn", "ca no-existe.crt\n"),
            ("proxy.ovpn", "http-proxy p 8080 pass.txt\n"),
            ("dir.ovpn", "ca .\n"),
            ("inline.ovpn", "<auth-user-pass>\nu\np\n</auth-user-pass>\n"),
        ];
        for (name, body) in cases {
            let src = t.0.join(name);
            fs::write(&src, body).unwrap();
            assert!(import(&src, &root, true).is_err(), "{name}");
        }
        let left = fs::read_dir(&root).map_or(0, |d| d.count());
        assert_eq!(left, 0, "sin directorios a medias");
    }
}
