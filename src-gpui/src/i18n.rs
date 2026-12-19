// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Shared locale catalogs from the TypeScript app's `src/locales/`.
//!
//! The JSON files are the single source of truth for UI copy in the web,
//! Android and (now) GPUI builds. Keys use the same `namespace:path.to.key`
//! form as the React app, and `{{name}}` placeholders/plural suffixes mirror
//! i18next. Missing entries fall back to English, then to the key itself.

use std::collections::HashMap;
use std::sync::LazyLock;

use gpui_kit::SharedString;
use serde_json::Value;

pub const SYSTEM_LANGUAGE: &str = "system";

/// Supported interface languages, in the same order as `languages.json`.
pub const LANGUAGES: [(&str, &str); 8] = [
    ("en", "English"),
    ("th", "ไทย"),
    ("zh-CN", "简体中文"),
    ("es", "Español"),
    ("ja", "日本語"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("pt-BR", "Português (Brasil)"),
];

static CATALOGS: LazyLock<HashMap<(&'static str, &'static str), Value>> = LazyLock::new(|| {
    let entries: [(&'static str, &'static str, &'static str); 40] = [
        (
            "en",
            "shell",
            include_str!("../../src/locales/en/shell.json"),
        ),
        (
            "en",
            "editor",
            include_str!("../../src/locales/en/editor.json"),
        ),
        (
            "en",
            "settings",
            include_str!("../../src/locales/en/settings.json"),
        ),
        (
            "en",
            "device",
            include_str!("../../src/locales/en/device.json"),
        ),
        (
            "en",
            "library",
            include_str!("../../src/locales/en/library.json"),
        ),
        (
            "th",
            "shell",
            include_str!("../../src/locales/th/shell.json"),
        ),
        (
            "th",
            "editor",
            include_str!("../../src/locales/th/editor.json"),
        ),
        (
            "th",
            "settings",
            include_str!("../../src/locales/th/settings.json"),
        ),
        (
            "th",
            "device",
            include_str!("../../src/locales/th/device.json"),
        ),
        (
            "th",
            "library",
            include_str!("../../src/locales/th/library.json"),
        ),
        (
            "zh-CN",
            "shell",
            include_str!("../../src/locales/zh-CN/shell.json"),
        ),
        (
            "zh-CN",
            "editor",
            include_str!("../../src/locales/zh-CN/editor.json"),
        ),
        (
            "zh-CN",
            "settings",
            include_str!("../../src/locales/zh-CN/settings.json"),
        ),
        (
            "zh-CN",
            "device",
            include_str!("../../src/locales/zh-CN/device.json"),
        ),
        (
            "zh-CN",
            "library",
            include_str!("../../src/locales/zh-CN/library.json"),
        ),
        (
            "es",
            "shell",
            include_str!("../../src/locales/es/shell.json"),
        ),
        (
            "es",
            "editor",
            include_str!("../../src/locales/es/editor.json"),
        ),
        (
            "es",
            "settings",
            include_str!("../../src/locales/es/settings.json"),
        ),
        (
            "es",
            "device",
            include_str!("../../src/locales/es/device.json"),
        ),
        (
            "es",
            "library",
            include_str!("../../src/locales/es/library.json"),
        ),
        (
            "ja",
            "shell",
            include_str!("../../src/locales/ja/shell.json"),
        ),
        (
            "ja",
            "editor",
            include_str!("../../src/locales/ja/editor.json"),
        ),
        (
            "ja",
            "settings",
            include_str!("../../src/locales/ja/settings.json"),
        ),
        (
            "ja",
            "device",
            include_str!("../../src/locales/ja/device.json"),
        ),
        (
            "ja",
            "library",
            include_str!("../../src/locales/ja/library.json"),
        ),
        (
            "de",
            "shell",
            include_str!("../../src/locales/de/shell.json"),
        ),
        (
            "de",
            "editor",
            include_str!("../../src/locales/de/editor.json"),
        ),
        (
            "de",
            "settings",
            include_str!("../../src/locales/de/settings.json"),
        ),
        (
            "de",
            "device",
            include_str!("../../src/locales/de/device.json"),
        ),
        (
            "de",
            "library",
            include_str!("../../src/locales/de/library.json"),
        ),
        (
            "fr",
            "shell",
            include_str!("../../src/locales/fr/shell.json"),
        ),
        (
            "fr",
            "editor",
            include_str!("../../src/locales/fr/editor.json"),
        ),
        (
            "fr",
            "settings",
            include_str!("../../src/locales/fr/settings.json"),
        ),
        (
            "fr",
            "device",
            include_str!("../../src/locales/fr/device.json"),
        ),
        (
            "fr",
            "library",
            include_str!("../../src/locales/fr/library.json"),
        ),
        (
            "pt-BR",
            "shell",
            include_str!("../../src/locales/pt-BR/shell.json"),
        ),
        (
            "pt-BR",
            "editor",
            include_str!("../../src/locales/pt-BR/editor.json"),
        ),
        (
            "pt-BR",
            "settings",
            include_str!("../../src/locales/pt-BR/settings.json"),
        ),
        (
            "pt-BR",
            "device",
            include_str!("../../src/locales/pt-BR/device.json"),
        ),
        (
            "pt-BR",
            "library",
            include_str!("../../src/locales/pt-BR/library.json"),
        ),
    ];
    entries
        .into_iter()
        .map(|(lang, namespace, raw)| {
            let value = serde_json::from_str(raw)
                .unwrap_or_else(|error| panic!("invalid {lang}/{namespace}.json: {error}"));
            ((lang, namespace), value)
        })
        .collect()
});

fn is_language_preference(value: &str) -> bool {
    value == SYSTEM_LANGUAGE || LANGUAGES.iter().any(|(code, _)| *code == value)
}

/// Resolve a saved preference (or `system`) to a supported locale code.
#[allow(dead_code)]
pub fn language_options() -> &'static [(&'static str, &'static str)] {
    &LANGUAGES
}

pub fn resolve_language(preference: &str) -> String {
    if preference != SYSTEM_LANGUAGE && is_language_preference(preference) {
        return preference.to_string();
    }
    system_language()
}

fn system_language() -> String {
    // Match a few common environment-locale spellings (`de_DE.UTF-8`,
    // `pt_BR`, `zh_CN`, `ja`). GPUI has no browser navigator here.
    for variable in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        let Ok(raw) = std::env::var(variable) else {
            continue;
        };
        if raw.is_empty() || raw == "C" || raw == "POSIX" {
            continue;
        }
        let tag = raw
            .split('.')
            .next()
            .unwrap_or("")
            .split('@')
            .next()
            .unwrap_or("");
        let mut parts = tag.split(['_', '-']);
        let language = parts.next().unwrap_or("").to_ascii_lowercase();
        let region = parts.next().unwrap_or("").to_ascii_uppercase();
        if language.is_empty() {
            continue;
        }
        let matched = if language == "zh" {
            Some("zh-CN".to_string())
        } else if language == "pt" {
            Some("pt-BR".to_string())
        } else if !region.is_empty() {
            LANGUAGES
                .iter()
                .find(|(code, _)| code.eq_ignore_ascii_case(&format!("{language}-{region}")))
                .map(|(code, _)| (*code).to_string())
                .or_else(|| {
                    LANGUAGES
                        .iter()
                        .find(|(code, _)| *code == language)
                        .map(|(code, _)| (*code).to_string())
                })
        } else {
            LANGUAGES
                .iter()
                .find(|(code, _)| *code == language)
                .map(|(code, _)| (*code).to_string())
        };
        if let Some(code) = matched {
            return code;
        }
    }
    "en".to_string()
}

/// Language preference + translator state. Callers keep one of these in the
/// app view; changing the preference resolves immediately.
#[derive(Clone, Debug)]
pub struct Translator {
    preference: String,
    language: String,
}

impl Translator {
    pub fn new(preference: &str) -> Self {
        let preference = if is_language_preference(preference) {
            preference
        } else {
            SYSTEM_LANGUAGE
        };
        Self {
            preference: preference.to_string(),
            language: resolve_language(preference),
        }
    }

    pub fn preference(&self) -> &str {
        &self.preference
    }

    #[allow(dead_code)]
    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn set_preference(&mut self, preference: &str) -> bool {
        if !is_language_preference(preference) {
            return false;
        }
        self.preference = preference.to_string();
        self.language = resolve_language(preference);
        true
    }

    /// `GLACIER_LANGUAGE` overrides the persisted preference for tests and
    /// smoke runs; otherwise use the saved preference (`system` by default).
    pub fn from_preference_or_env(preference: &str) -> Self {
        match std::env::var("GLACIER_LANGUAGE") {
            Ok(value) if is_language_preference(&value) => Self::new(&value),
            _ => Self::new(preference),
        }
    }

    /// Translate `namespace:key` without interpolation.
    pub fn t(&self, key: &str) -> SharedString {
        SharedString::from(self.text(key, &[]))
    }

    /// Translate `namespace:key` and substitute `{{name}}` placeholders.
    /// `count` also selects i18next-style `_one`/`_other` plural keys.
    pub fn text(&self, key: &str, args: &[(&str, &str)]) -> String {
        let (namespace, path) = key.split_once(':').unwrap_or(("shell", key));

        if let Some(template) = lookup(&self.language, namespace, path) {
            return interpolate(&template, args, &self.language);
        }
        if let Some(count) = plural_count(args) {
            let one = plural_suffix(&self.language, count) == "one";
            let preferred = if one { "_one" } else { "_other" };
            let fallback = if one { "_other" } else { "" };
            if let Some(template) = lookup(&self.language, namespace, &format!("{path}{preferred}"))
                .or_else(|| {
                    (!fallback.is_empty())
                        .then(|| lookup(&self.language, namespace, &format!("{path}{fallback}")))
                        .flatten()
                })
            {
                return interpolate(&template, args, &self.language);
            }
            let english_one = plural_suffix("en", count) == "one";
            let english_preferred = if english_one { "_one" } else { "_other" };
            if let Some(template) = lookup("en", namespace, &format!("{path}{english_preferred}"))
                .or_else(|| lookup("en", namespace, &format!("{path}_other")))
            {
                return interpolate(&template, args, "en");
            }
        }
        if let Some(template) = lookup("en", namespace, path) {
            return interpolate(&template, args, "en");
        }
        key.to_string()
    }
}

fn plural_count(args: &[(&str, &str)]) -> Option<f64> {
    args.iter()
        .find(|(name, _)| *name == "count")
        .and_then(|(_, value)| value.parse().ok())
}

/// The plural category for the handful of CLDR languages the app ships.
/// Thai, Japanese and Simplified Chinese only use `other`; French and
/// Brazilian Portuguese treat zero as singular like one.
fn plural_suffix(language: &str, count: f64) -> &'static str {
    match language {
        "ja" | "th" | "zh-CN" => "other",
        "fr" | "pt-BR" => {
            if count == 0.0 || count == 1.0 {
                "one"
            } else {
                "other"
            }
        }
        _ => {
            if count == 1.0 {
                "one"
            } else {
                "other"
            }
        }
    }
}

fn lookup(language: &str, namespace: &str, path: &str) -> Option<String> {
    let catalog = CATALOGS
        .get(&(language, namespace))
        .or_else(|| CATALOGS.get(&("en", namespace)))?;
    let mut current = catalog;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    current.as_str().map(str::to_owned)
}

fn interpolate(template: &str, args: &[(&str, &str)], language: &str) -> String {
    let mut text = template.to_string();
    for (name, value) in args {
        text = text.replace(&format!("{{{{{name}}}}}"), value);
        // i18next ICU number format, e.g. {{count, number}}.
        let formatted = format_number(value, language).unwrap_or_else(|| value.to_string());
        text = text.replace(&format!("{{{{{name}, number}}}}"), &formatted);
        text = text.replace(&format!("{{{{{name},number}}}}"), &formatted);
    }
    text
}

/// Format a numeric argument the way Intl.NumberFormat(language) would for
/// the integer/fraction values this app passes (curve counts).
fn format_number(value: &str, language: &str) -> Option<String> {
    let number: f64 = value.trim().parse().ok()?;
    if !number.is_finite() {
        return None;
    }
    let (group_sep, decimal_sep): (&str, &str) = match language {
        "de" | "es" => (".", ","),
        "fr" => ("\u{202f}", ","),
        "pt-BR" => (".", ","),
        _ => (",", "."),
    };
    let sign = if number < 0.0 { "-" } else { "" };
    let magnitude = number.abs();
    let mut int_part = magnitude.trunc() as u128;
    let grouped = if int_part == 0 {
        "0".to_string()
    } else {
        let mut groups: Vec<String> = Vec::new();
        while int_part > 0 {
            groups.push((int_part % 1000).to_string());
            int_part /= 1000;
        }
        groups.reverse();
        groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                if index == 0 {
                    group.clone()
                } else {
                    format!("{group:0>3}")
                }
            })
            .collect::<Vec<_>>()
            .join(group_sep)
    };
    let fraction = magnitude.fract();
    if fraction == 0.0 {
        return Some(format!("{sign}{grouped}"));
    }
    let mut frac = format!("{fraction:.3}")[2..]
        .trim_end_matches('0')
        .to_string();
    if frac.is_empty() {
        return Some(format!("{sign}{grouped}"));
    }
    frac = frac.to_string();
    Some(format!("{sign}{grouped}{decimal_sep}{frac}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icu_number_placeholders_format() {
        // {{count, number}} as used by library curveCount_one/_other.
        let english = Translator::new("en");
        assert_eq!(
            english.text("library:addTraceModal.curveCount", &[("count", "1234")]),
            "1,234 curves"
        );
        assert_eq!(
            english.text("library:addTraceModal.curveCount", &[("count", "1")]),
            "1 curve"
        );
        let german = Translator::new("de");
        assert!(
            german
                .text("library:addTraceModal.curveCount", &[("count", "1234")])
                .contains("1.234")
        );
    }

    #[test]
    fn catalogs_translate_and_interpolate() {
        let german = Translator::new("de");
        assert_eq!(german.text("editor:bands.title", &[]), "Filterbänder");
        assert_eq!(
            german.text("shell:number.decrease", &[("label", "Band 1 Frequenz")]),
            "Band 1 Frequenz verringern"
        );
        assert_eq!(
            german.text(
                "editor:bands.limit",
                &[("count", "10"), ("types", "Glocke, Low shelf")]
            ),
            "Bis zu 10 Bänder: Glocke, Low shelf"
        );
    }

    #[test]
    fn plural_forms_and_english_fallback_work() {
        let english = Translator::new("en");
        assert_eq!(
            english.text("editor:curves.shown", &[("count", "1")]),
            "1 curve shown"
        );
        assert_eq!(
            english.text("editor:curves.shown", &[("count", "0")]),
            "0 curves shown"
        );
        let japanese = Translator::new("ja");
        assert_eq!(
            japanese.text("editor:bands.limit", &[("count", "10"), ("types", "Bell")]),
            "最大10バンド: Bell"
        );
        assert_eq!(
            japanese.text("editor:bands.limit", &[("count", "1"), ("types", "Bell")]),
            "最大1バンド: Bell"
        );
        assert_eq!(japanese.text("editor:bands.title", &[]), "フィルターバンド");
        let french = Translator::new("fr");
        assert_eq!(
            french.text("editor:curves.shown", &[("count", "0")]),
            "0 courbe affichée"
        );
    }

    #[test]
    fn unknown_preferences_fall_back_to_system_or_english() {
        assert_eq!(resolve_language("de"), "de");
        let translator = Translator::new("en");
        assert_eq!(translator.text("missing:key", &[]), "missing:key");
    }
}
