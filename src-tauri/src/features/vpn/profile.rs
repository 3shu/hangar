//! Parser y validación de perfiles `.ovpn` (spec R1 y 7.6).
//! El texto puede contener claves en línea: nunca se registra ni se devuelve el
//! contenido de los bloques `<ca>…</ca>`, solo su nombre.

use serde::{Deserialize, Serialize};

/// Directivas que la app fija ella misma, que escriben archivos como root o que
/// cargan código: se rechaza el perfil (ADR-001).
const FORBIDDEN: &[&str] = &[
    "config",
    "cd",
    "chroot",
    "daemon",
    "engine",
    "iproute",
    "log",
    "log-append",
    "management",
    "pkcs11-providers",
    "plugin",
    "providers",
    "replay-persist",
    "script-security",
    "status",
    "tmp-dir",
    "writepid",
];

/// Ganchos que ejecutan programas: requieren confirmación explícita. Con
/// `--script-security 1` OpenVPN no los ejecuta igualmente.
const SCRIPTS: &[&str] = &[
    "auth-user-pass-verify",
    "client-connect",
    "client-disconnect",
    "down",
    "ipchange",
    "learn-address",
    "route-pre-down",
    "route-up",
    "tls-crypt-v2-verify",
    "tls-verify",
    "up",
];

/// Directivas cuyo argumento (índice) es un archivo, y si este es opcional.
const FILE_ARGS: &[(&str, usize, bool)] = &[
    ("ca", 0, false),
    ("cert", 0, false),
    ("key", 0, false),
    ("pkcs12", 0, false),
    ("tls-auth", 0, false),
    ("tls-crypt", 0, false),
    ("tls-crypt-v2", 0, false),
    ("secret", 0, false),
    ("crl-verify", 0, false),
    ("extra-certs", 0, false),
    ("dh", 0, false),
    ("auth-user-pass", 0, true),
    ("askpass", 0, true),
    ("http-proxy", 2, true),
    ("socks-proxy", 2, true),
];

/// Valores que no son archivo: contenido en línea o lectura interactiva.
const NOT_A_FILE: &[&str] = &["[inline]", "stdin", "auto", "auto-nct"];

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ProfileError {
    #[error("línea {line}: el bloque <{name}> no se cierra")]
    UnclosedBlock { line: usize, name: String },
    #[error("línea {line}: </{name}> sin apertura")]
    StrayClose { line: usize, name: String },
    #[error("línea {0}: comillas sin cerrar")]
    Quote(usize),
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileRef {
    pub directive: String,
    pub path: String,
    /// Línea (desde 1) donde aparece, para reescribirla al importar.
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Risk {
    /// La app no lo admite: el perfil se rechaza.
    Forbidden,
    /// Ejecuta un programa: requiere confirmación explícita.
    Script,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub directive: String,
    #[specta(type = u32)]
    pub line: usize,
    pub risk: Risk,
}

#[derive(Debug, Default, PartialEq)]
pub struct Profile {
    pub files: Vec<FileRef>,
    pub findings: Vec<Finding>,
    /// Nombres de los bloques en línea (`ca`, `key`…), sin su contenido.
    pub inline: Vec<String>,
}

impl Profile {
    pub fn is_forbidden(&self) -> bool {
        self.findings.iter().any(|f| f.risk == Risk::Forbidden)
    }

    pub fn has_scripts(&self) -> bool {
        self.findings.iter().any(|f| f.risk == Risk::Script)
    }
}

pub fn parse(text: &str) -> Result<Profile, ProfileError> {
    let mut p = Profile::default();
    let mut block: Option<(usize, String)> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let s = raw.trim();
        if let Some((_, name)) = &block {
            if s.strip_prefix("</").and_then(|r| r.strip_suffix('>')) == Some(name) {
                p.inline.push(name.clone());
                block = None;
            }
            continue;
        }
        if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
            continue;
        }
        if let Some(name) = s.strip_prefix("</").and_then(|r| r.strip_suffix('>')) {
            return Err(ProfileError::StrayClose {
                line,
                name: name.to_owned(),
            });
        }
        if let Some(name) = s.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
            block = Some((line, name.to_ascii_lowercase()));
            continue;
        }
        let tokens = tokenize(s).ok_or(ProfileError::Quote(line))?;
        let Some((first, args)) = tokens.split_first() else {
            continue;
        };
        // OpenVPN acepta `--opción` también en archivos; normalizar es más estricto.
        let name = first.trim_start_matches("--").to_ascii_lowercase();
        let risk = if FORBIDDEN.contains(&name.as_str()) || name.starts_with("management-") {
            Some(Risk::Forbidden)
        } else if SCRIPTS.contains(&name.as_str()) {
            Some(Risk::Script)
        } else {
            None
        };
        if let Some(risk) = risk {
            p.findings.push(Finding {
                directive: name.clone(),
                line,
                risk,
            });
        }
        if let Some(&(_, idx, _)) = FILE_ARGS.iter().find(|(d, ..)| *d == name)
            && let Some(path) = args.get(idx)
            && !NOT_A_FILE.contains(&path.as_str())
        {
            p.files.push(FileRef {
                directive: name,
                path: path.clone(),
                line,
            });
        }
    }
    if let Some((line, name)) = block {
        return Err(ProfileError::UnclosedBlock { line, name });
    }
    Ok(p)
}

/// Separa por espacios respetando comillas dobles (con `\` de escape) y simples,
/// como el lector de configuración de OpenVPN. `None` si hay comillas sin cerrar.
pub(super) fn tokenize(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_token = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => cur.push(chars.next()?),
                        c => cur.push(c),
                    }
                }
            }
            '\'' => {
                in_token = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => cur.push(c),
                    }
                }
            }
            '\\' => {
                in_token = true;
                cur.push(chars.next()?);
            }
            c if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            // Comentario al final de la línea, fuera de comillas.
            '#' | ';' if !in_token => break,
            c => {
                in_token = true;
                cur.push(c);
            }
        }
    }
    if in_token {
        out.push(cur);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fixture sintético: el bloque en línea no es material criptográfico real.
    const BASIC: &str = "\
client
dev tun
remote vpn.example.test 1194 udp
# comentario
; otro comentario
ca ca.crt
cert \"mis certs/client.crt\"
key /abs/client.key
tls-auth ta.key 1
auth-user-pass creds.txt
<ca>
-----BEGIN CERTIFICATE-----
up /no/es/directiva
-----END CERTIFICATE-----
</ca>
";

    fn refs(p: &Profile) -> Vec<(&str, &str, usize)> {
        p.files
            .iter()
            .map(|f| (f.directive.as_str(), f.path.as_str(), f.line))
            .collect()
    }

    #[test]
    fn archivos_referenciados_y_bloques_en_linea() {
        let p = parse(BASIC).unwrap();
        assert_eq!(
            refs(&p),
            [
                ("ca", "ca.crt", 6),
                ("cert", "mis certs/client.crt", 7),
                ("key", "/abs/client.key", 8),
                ("tls-auth", "ta.key", 9),
                ("auth-user-pass", "creds.txt", 10),
            ]
        );
        assert_eq!(p.inline, ["ca"]);
        assert!(
            p.findings.is_empty(),
            "el contenido del bloque no se analiza"
        );
    }

    #[test]
    fn valores_que_no_son_archivo() {
        let p = parse("auth-user-pass\naskpass stdin\nca [inline]\nhttp-proxy p 8080 auto\nhttp-proxy p 8080 pass.txt basic\n").unwrap();
        assert_eq!(refs(&p), [("http-proxy", "pass.txt", 5)]);
    }

    #[test]
    fn directivas_de_script_requieren_confirmacion() {
        let p = parse("up /etc/up.sh\nroute-up 'x y'\n").unwrap();
        assert!(p.has_scripts() && !p.is_forbidden());
        assert_eq!(p.findings.len(), 2);
    }

    #[test]
    fn directivas_prohibidas_rechazan_el_perfil() {
        for d in [
            "script-security 2",
            "plugin /x.so",
            "management 127.0.0.1 7505",
            "management-hold",
            "--config otro.ovpn",
            "LOG /tmp/x",
            "writepid /etc/pid",
        ] {
            let p = parse(d).unwrap();
            assert!(p.is_forbidden(), "{d}");
        }
    }

    #[test]
    fn comillas_escapes_y_comentarios_finales() {
        let p =
            parse("ca \"a\\\"b c.crt\" # final\nkey 'x y.key' ; final\ncert a\\ b.crt\n").unwrap();
        assert_eq!(
            refs(&p),
            [
                ("ca", "a\"b c.crt", 1),
                ("key", "x y.key", 2),
                ("cert", "a b.crt", 3)
            ]
        );
        assert_eq!(parse("ca \"sin cerrar"), Err(ProfileError::Quote(1)));
    }

    #[test]
    fn bloques_mal_formados() {
        assert_eq!(
            parse("client\n<ca>\nxxx\n"),
            Err(ProfileError::UnclosedBlock {
                line: 2,
                name: "ca".into()
            })
        );
        assert!(matches!(
            parse("</key>"),
            Err(ProfileError::StrayClose { line: 1, .. })
        ));
    }
}
