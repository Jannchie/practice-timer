//! Interface language: English, or Chinese on a Chinese system.

use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

const UNSET: u8 = 0;
const ENGLISH: u8 = 1;
const CHINESE: u8 = 2;

static LANG: AtomicU8 = AtomicU8::new(UNSET);

/// `setting` is the config value: "en", "zh", or anything else for automatic.
/// The `PRACTICE_TIMER_LANG` environment variable takes precedence.
pub fn init(setting: &str) {
    let choice = std::env::var("PRACTICE_TIMER_LANG").unwrap_or_else(|_| setting.to_string());
    let chinese = match choice.as_str() {
        "zh" => true,
        "en" => false,
        _ => system_is_chinese(),
    };
    LANG.store(if chinese { CHINESE } else { ENGLISH }, Ordering::Relaxed);
}

pub fn is_zh() -> bool {
    if LANG.load(Ordering::Relaxed) == UNSET {
        init("auto");
    }
    LANG.load(Ordering::Relaxed) == CHINESE
}

fn system_is_chinese() -> bool {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3ff;
    const LANG_CHINESE: u16 = 0x04;
    unsafe { GetUserDefaultUILanguage() & PRIMARY_LANGUAGE_MASK == LANG_CHINESE }
}

/// Picks the English or the Chinese expression. Both must have the same type.
#[macro_export]
macro_rules! tr {
    ($en:expr, $zh:expr $(,)?) => {
        if $crate::lang::is_zh() {
            $zh
        } else {
            $en
        }
    };
}

#[cfg(test)]
pub(crate) fn force_chinese() {
    LANG.store(CHINESE, Ordering::Relaxed);
}
