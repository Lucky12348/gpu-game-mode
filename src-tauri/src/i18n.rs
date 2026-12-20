//! Minimal two-language support (English and French) for texts produced on the Rust side:
//! tray menu, tooltip and activity log. The window has its own dictionary in `ui/i18n.js`.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Resolves a setting (`auto`, `en` or `fr`) to a language. `auto` follows the system locale.
pub fn resolve(setting: &str) -> Lang {
    match setting {
        "fr" => Lang::Fr,
        "en" => Lang::En,
        _ => match sys_locale::get_locale() {
            Some(l) if l.to_lowercase().starts_with("fr") => Lang::Fr,
            _ => Lang::En,
        },
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == Lang::Fr as u8 {
        Lang::Fr
    } else {
        Lang::En
    }
}

pub fn code() -> &'static str {
    match current() {
        Lang::En => "en",
        Lang::Fr => "fr",
    }
}

/// Picks the text matching the current language.
pub fn t(en: &'static str, fr: &'static str) -> &'static str {
    match current() {
        Lang::En => en,
        Lang::Fr => fr,
    }
}

/// Messages are built with French spacing (" : ", « »); this fixes them for English.
pub fn punct(s: String) -> String {
    match current() {
        Lang::Fr => s,
        Lang::En => s
            .replace(" : ", ": ")
            .replace("« ", "\"")
            .replace(" »", "\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_settings() {
        assert_eq!(resolve("fr"), Lang::Fr);
        assert_eq!(resolve("en"), Lang::En);
    }

    #[test]
    fn english_punctuation() {
        set(Lang::En);
        assert_eq!(punct("Error : « x » failed".into()), "Error: \"x\" failed");
    }
}
