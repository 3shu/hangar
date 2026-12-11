//! Idioma del sistema (ADR-009).

use objc2_foundation::NSLocale;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    En,
    Es,
}

/// Primer idioma soportado de la lista de preferencias (`es-CR`, `en`, `zh-Hans-CN`…).
pub fn ui_language(preferred: &[String]) -> UiLanguage {
    preferred
        .iter()
        .find_map(|tag| match tag.split(['-', '_']).next()? {
            "es" => Some(UiLanguage::Es),
            "en" => Some(UiLanguage::En),
            _ => None,
        })
        .unwrap_or(UiLanguage::En)
}

/// Idiomas preferidos del usuario, incluida la preferencia por app de Ajustes del Sistema.
pub fn preferred_languages() -> Vec<String> {
    NSLocale::preferredLanguages()
        .to_vec()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Identificador del locale de formato del sistema, p. ej. `en_CR` o `en_US@rg=crzzzz`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "lo usa el backend PTY (tarea 4)")
)]
pub fn current_locale_id() -> String {
    NSLocale::currentLocale().localeIdentifier().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn primer_idioma_soportado() {
        use UiLanguage::*;
        for (pref, want) in [
            (&["en-CR", "es-CR"][..], En),
            (&["es-419", "en"][..], Es),
            (&["zh-Hans-CN", "fr", "es_ES"][..], Es),
            (&["fr", "de"][..], En),
            (&[][..], En),
        ] {
            assert_eq!(ui_language(&langs(pref)), want, "{pref:?}");
        }
    }

    #[test]
    fn lee_el_sistema() {
        assert!(!preferred_languages().is_empty());
        assert!(!current_locale_id().is_empty());
    }
}
