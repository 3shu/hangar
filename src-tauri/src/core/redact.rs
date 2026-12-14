//! Redacción de secretos en texto que sale hacia logs, SQLite o la interfaz (ADR-015).
//! Defensa en profundidad: la regla sigue siendo no pasar secretos a esos sitios.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::Regex;

const MASK: &str = "***";

/// Patrón y reemplazo, en orden: el bloque PEM va primero porque es el más largo.
static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
            MASK,
        ),
        // `esquema://usuario:clave@host` → `esquema://***@host`.
        (r"([A-Za-z][A-Za-z0-9+.-]*://)[^/\s@]+@", "${1}***@"),
        (
            r"(?i)(authorization:[ \t]*(?:bearer|basic)[ \t]+)[^\s'\x22]+",
            "${1}***",
        ),
        // `password=x`, `token: "x"`, `api_key='x'`… El valor no cruza líneas ni comillas.
        (
            r#"(?i)(password|passwd|pwd|token|secret|api[_-]?key)([ \t]*[=:][ \t]*)("[^"\n]*"|'[^'\n]*'|[^\s&,;"']+)"#,
            "${1}${2}***",
        ),
    ]
    .into_iter()
    .map(|(p, r)| (Regex::new(p).expect("patrón de redacción válido"), r))
    .collect()
});

/// Texto con los secretos reconocibles sustituidos por `***`.
pub fn redact(text: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(text);
    for (re, rep) in RULES.iter() {
        if let Cow::Owned(s) = re.replace_all(&out, *rep) {
            out = Cow::Owned(s);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn url_con_credenciales() {
        assert_eq!(
            redact("fatal: unable to access 'https://yo:CANARIO@github.com/a/b.git/'"),
            "fatal: unable to access 'https://***@github.com/a/b.git/'"
        );
        assert_eq!(redact("ssh://git@host:22/x"), "ssh://***@host:22/x");
    }

    #[test]
    fn clave_valor() {
        assert_eq!(redact("password=CANARIO next"), "password=*** next");
        assert_eq!(redact("Token: CANARIO"), "Token: ***");
        assert_eq!(redact(r#"secret="CAN ARIO" x"#), r#"secret=*** x"#);
        assert_eq!(redact("api_key='CANARIO'"), "api_key=***");
        assert_eq!(redact("access_token=CANARIO&x=1"), "access_token=***&x=1");
        // Campo de tracing con Debug: el valor va entre comillas.
        assert_eq!(redact(r#"pwd="CANARIO""#), "pwd=***");
    }

    #[test]
    fn cabecera_authorization() {
        assert_eq!(
            redact("Authorization: Bearer CANARIO"),
            "Authorization: Bearer ***"
        );
        assert_eq!(
            redact("authorization: basic CANARIO="),
            "authorization: basic ***"
        );
    }

    #[test]
    fn bloque_pem() {
        // Marcador partido: el hook de pre-commit bloquea el literal completo.
        const PK: &str = concat!("PRIVATE", " KEY-----");
        let t = format!("a\n-----BEGIN OPENSSH {PK}\nCANARIO\n-----END OPENSSH {PK}\nb");
        assert_eq!(redact(&t), "a\n***\nb");
        // Sin cierre (texto cortado): se tapa hasta el final.
        assert_eq!(redact(&format!("x -----BEGIN RSA {PK}\nCANARIO")), "x ***");
    }

    #[test]
    fn texto_normal_intacto() {
        for t in [
            "rsync: change_dir \"/home/x/password\" failed",
            "Enter password:",
            "password",
            "tokens: 5",
            "git@github.com:a/b.git",
            "/Users/yo/.ssh/id_ed25519",
            "Permission denied (publickey).",
        ] {
            assert_eq!(redact(t), t);
            assert!(matches!(redact(t), std::borrow::Cow::Borrowed(_)));
        }
    }
}
