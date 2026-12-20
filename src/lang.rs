//! Interface language: follows Windows, or the `language` setting.

use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lang {
    En = 1,
    Zh,
    Ja,
}

const UNSET: u8 = 0;
static LANG: AtomicU8 = AtomicU8::new(UNSET);

/// `setting` is the config value: "en", "zh", "ja", or anything else for
/// automatic. The `PRACTICE_TIMER_LANG` environment variable takes precedence.
pub fn init(setting: &str) {
    let choice = std::env::var("PRACTICE_TIMER_LANG").unwrap_or_else(|_| setting.to_string());
    let lang = match choice.as_str() {
        "en" => Lang::En,
        "zh" => Lang::Zh,
        "ja" => Lang::Ja,
        _ => system(),
    };
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if LANG.load(Ordering::Relaxed) == UNSET {
        init("auto");
    }
    match LANG.load(Ordering::Relaxed) {
        x if x == Lang::Zh as u8 => Lang::Zh,
        x if x == Lang::Ja as u8 => Lang::Ja,
        _ => Lang::En,
    }
}

fn system() -> Lang {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3ff;
    match unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE_MASK {
        0x04 => Lang::Zh,
        0x11 => Lang::Ja,
        _ => Lang::En,
    }
}

/// Picks the English, Chinese or Japanese expression. All must have the same type.
#[macro_export]
macro_rules! tr {
    ($en:expr, $zh:expr, $ja:expr $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::En => $en,
            $crate::lang::Lang::Zh => $zh,
            $crate::lang::Lang::Ja => $ja,
        }
    };
}

#[cfg(test)]
pub(crate) fn force_chinese() {
    LANG.store(Lang::Zh as u8, Ordering::Relaxed);
}
