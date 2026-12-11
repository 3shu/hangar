//! Protocolo de la interfaz de gestión de OpenVPN (ADR-001): mensajes que llegan
//! (`>STATE:`, `>PASSWORD:`…) y comandos que se envían. Sin E/S: se prueba aislado.
//! Las credenciales solo pasan por `credential_cmds`; nunca se registran.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum VpnState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting,
    Error,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// `>HOLD:` OpenVPN espera `hold release`.
    Hold,
    State {
        state: VpnState,
        /// Nombre de OpenVPN (`WAIT`, `AUTH`…) e IP local si la hay; sin secretos.
        detail: String,
    },
    /// `>PASSWORD:Need '<tipo>' …`: `Auth` (usuario y contraseña) o `Private Key`.
    NeedPassword {
        kind: String,
        with_username: bool,
        /// `static-challenge`: la contraseña va con un código (OTP) en formato SCRV1.
        challenge: bool,
    },
    /// `>PASSWORD:Verification Failed: '<tipo>'`.
    AuthFailed(String),
    Fatal(String),
}

/// Interpreta una línea de la interfaz de gestión. `None` si no interesa.
pub fn parse(line: &str) -> Option<Event> {
    let line = line.trim_end();
    if line.starts_with(">HOLD:") {
        return Some(Event::Hold);
    }
    // `>STATE:` en tiempo real, o sin prefijo como respuesta al comando `state`.
    let plain_state = line
        .split(',')
        .next()
        .is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
    if let Some(rest) = line.strip_prefix(">STATE:").or(plain_state.then_some(line)) {
        // timestamp,NOMBRE,descripción,ip_local,ip_remota,…
        let f: Vec<&str> = rest.split(',').collect();
        let name = *f.get(1)?;
        let state = match name {
            "CONNECTED" => VpnState::Connected,
            "RECONNECTING" => VpnState::Reconnecting,
            "EXITING" => VpnState::Disconnected,
            _ => VpnState::Connecting,
        };
        let detail = match f.get(3).filter(|ip| !ip.is_empty()) {
            Some(ip) => format!("{name} {ip}"),
            None => name.to_owned(),
        };
        return Some(Event::State { state, detail });
    }
    if let Some(rest) = line.strip_prefix(">PASSWORD:") {
        let kind = rest.split('\'').nth(1)?.to_owned();
        if rest.starts_with("Verification Failed") {
            return Some(Event::AuthFailed(kind));
        }
        if rest.starts_with("Need") {
            return Some(Event::NeedPassword {
                with_username: rest.contains("username/password"),
                challenge: rest.contains(" SC:"),
                kind,
            });
        }
        return None;
    }
    line.strip_prefix(">FATAL:")
        .map(|m| Event::Fatal(m.to_owned()))
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CredentialError {
    /// Un salto de línea inyectaría comandos en la interfaz de gestión.
    #[error("las credenciales no pueden contener saltos de línea")]
    Newline,
}

/// Comandos `username`/`password` para `kind`, con comillas y escapes del protocolo.
pub fn credential_cmds(
    kind: &str,
    username: Option<&str>,
    password: &str,
) -> Result<String, CredentialError> {
    let mut out = String::new();
    if let Some(u) = username {
        out += &format!("username {} {}\n", quote(kind)?, quote(u)?);
    }
    out += &format!("password {} {}\n", quote(kind)?, quote(password)?);
    Ok(out)
}

/// Respuesta a `static-challenge`: `SCRV1:<base64 contraseña>:<base64 código>`.
pub fn static_challenge(password: &str, code: &str) -> String {
    use base64::Engine;
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    format!("SCRV1:{}:{}", b64(password), b64(code))
}

fn quote(s: &str) -> Result<String, CredentialError> {
    if s.contains(['\n', '\r', '\0']) {
        return Err(CredentialError::Newline);
    }
    Ok(format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estados() {
        let st = |l| match parse(l) {
            Some(Event::State { state, detail }) => (state, detail),
            e => panic!("{e:?}"),
        };
        assert_eq!(
            st(">STATE:1700000000,CONNECTED,SUCCESS,10.8.0.6,203.0.113.1,1194,,"),
            (VpnState::Connected, "CONNECTED 10.8.0.6".into())
        );
        assert_eq!(
            st(">STATE:1700000000,RECONNECTING,ping-restart,,,,,\r\n"),
            (VpnState::Reconnecting, "RECONNECTING".into())
        );
        assert_eq!(st(">STATE:1,WAIT,,,,,,").0, VpnState::Connecting);
        assert_eq!(
            st(">STATE:1,EXITING,SIGTERM,,,,,").0,
            VpnState::Disconnected
        );
        // Respuesta al comando `state`, sin prefijo.
        assert_eq!(
            st("1700000000,CONNECTED,SUCCESS,10.8.0.6,,,,").0,
            VpnState::Connected
        );
        assert_eq!(parse("END"), None);
    }

    #[test]
    fn contrasenas_hold_y_errores() {
        assert_eq!(parse(">HOLD:Waiting for hold release:0"), Some(Event::Hold));
        assert_eq!(
            parse(">PASSWORD:Need 'Auth' username/password"),
            Some(Event::NeedPassword {
                kind: "Auth".into(),
                with_username: true,
                challenge: false
            })
        );
        assert_eq!(
            parse(">PASSWORD:Need 'Auth' username/password SC:1,Enter OTP"),
            Some(Event::NeedPassword {
                kind: "Auth".into(),
                with_username: true,
                challenge: true
            })
        );
        assert_eq!(
            parse(">PASSWORD:Need 'Private Key' password"),
            Some(Event::NeedPassword {
                kind: "Private Key".into(),
                with_username: false,
                challenge: false
            })
        );
        assert_eq!(
            parse(">PASSWORD:Verification Failed: 'Auth'"),
            Some(Event::AuthFailed("Auth".into()))
        );
        assert_eq!(
            parse(">FATAL:Cannot open TUN/TAP dev"),
            Some(Event::Fatal("Cannot open TUN/TAP dev".into()))
        );
        assert_eq!(parse("SUCCESS: hold release succeeded"), None);
        assert_eq!(parse(">INFO:OpenVPN Management Interface"), None);
    }

    #[test]
    fn respuesta_static_challenge() {
        // base64("secreto") = c2VjcmV0bw==, base64("123456") = MTIzNDU2
        assert_eq!(
            static_challenge("secreto", "123456"),
            "SCRV1:c2VjcmV0bw==:MTIzNDU2"
        );
    }

    #[test]
    fn credenciales_escapadas_y_sin_inyeccion() {
        assert_eq!(
            credential_cmds("Auth", Some("ana"), r#"p"a\s"#).unwrap(),
            "username \"Auth\" \"ana\"\npassword \"Auth\" \"p\\\"a\\\\s\"\n"
        );
        assert_eq!(
            credential_cmds("Private Key", None, "x").unwrap(),
            "password \"Private Key\" \"x\"\n"
        );
        assert_eq!(
            credential_cmds("Auth", Some("a"), "x\nsignal SIGTERM"),
            Err(CredentialError::Newline)
        );
    }
}
