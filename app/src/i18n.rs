//! The app's language (`[ui] language`: "auto" is the language of Windows' regional format, "en" or
//! "pt-BR"; read once at startup, so a change applies after a restart).
//!
//! - The English text in the code is the key: `t("Quit")` gives the translation of the current
//!   language, or the English when it has none. `tf` fills `{}` in order.
//! - A language is one JSON file in `locales/`, English → translation, compiled in. The settings page
//!   gets the same table (`strings`) and translates its own text with it; the page scripts get their
//!   few texts from Rust as data.

use std::collections::HashMap;
use std::sync::RwLock;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

/// The languages of the app, by tag, with their own name (shown in the settings).
pub const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("pt-BR", "Português (Brasil)")];
const PT_BR: &str = include_str!("../locales/pt-BR.json");

type Language = (&'static str, Option<HashMap<String, String>>);

/// The language in use and its table (`None` for English).
static CURRENT: RwLock<Option<&'static Language>> = RwLock::new(None);

fn current() -> Option<&'static Language> {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

/// Picks the language from the setting; before this (and in tests) everything is English. Called once, or
/// twice when the profile picker (in the last profile's language) comes before the profile's own.
pub fn init(setting: &str) {
    let tag = match setting {
        "en" => "en",
        "pt-BR" => "pt-BR",
        _ if windows_language().as_deref() == Some("pt") => "pt-BR",
        _ => "en",
    };
    if current().is_some_and(|(now, _)| *now == tag) {
        return;
    }
    let table = (tag == "pt-BR").then(|| match serde_json::from_str(PT_BR) {
        Ok(table) => table,
        Err(e) => {
            eprintln!("locales/pt-BR.json: {e}");
            HashMap::new()
        }
    });
    // Never freed: `t` hands out its texts for good.
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(Box::leak(Box::new((tag, table))));
}

/// The language tag in use ("en" or "pt-BR").
pub fn language() -> &'static str {
    current().map_or("en", |(tag, _)| tag)
}

/// The translation table in use, for the settings page; `None` for English.
pub fn strings() -> Option<&'static HashMap<String, String>> {
    current().and_then(|(_, table)| table.as_ref())
}

/// `en` in the current language.
pub fn t(en: &'static str) -> &'static str {
    strings().and_then(|s| s.get(en)).map_or(en, String::as_str)
}

/// `en` in the current language, with each `{}` replaced by the next of `args`.
pub fn tf(en: &'static str, args: &[&str]) -> String {
    let template = t(en);
    let mut parts = template.split("{}");
    let mut out = String::with_capacity(template.len());
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (i, part) in parts.enumerate() {
        out.push_str(args.get(i).copied().unwrap_or("{}"));
        out.push_str(part);
    }
    out
}

/// The language of Windows' regional format (Settings > Time & language), as an ISO 639 code.
pub fn windows_language() -> Option<String> {
    let mut buf = [0u16; 85];
    let mut size = (buf.len() * 2) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\International"),
            w!("LocaleName"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if result.is_err() {
        return None;
    }
    let name = String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]);
    let lang = name.trim_end_matches('\0').split(['-', '_']).next()?.to_ascii_lowercase();
    ((2..=3).contains(&lang.len()) && lang.bytes().all(|b| b.is_ascii_lowercase())).then_some(lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_pass_tf_preserves_braces_in_args() {
        assert_eq!(tf("{} and {}", &["a {} b", "c"]), "a {} b and c");
        assert_eq!(tf("{} -> {}", &["only_one"]), "only_one -> {}");
    }

    #[test]
    fn pt_br_locale_is_valid_json_without_empty_translations() {
        let table: HashMap<String, String> = serde_json::from_str(PT_BR).expect("valid pt-BR.json");
        assert!(!table.is_empty());
        assert!(table.values().all(|v| !v.trim().is_empty()));
    }
}
