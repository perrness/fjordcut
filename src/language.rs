//! One language for the app and its workers. Only literal UI copy is translated,
//! never project content, source names or paths. MCP identifiers are stable.
use std::sync::atomic::{AtomicBool, Ordering};
static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(enabled: bool) {
    ENGLISH.store(enabled, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn fc_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr(no: &'static str, en: &'static str) -> &'static str {
    if fc_english() { en } else { no }
}

macro_rules! translated {
    ($no:literal,$en:literal $(,$arg:expr)* $(,)?)=>{
        if $crate::language::fc_english() {format!($en $(,$arg)*)}
        else {format!($no $(,$arg)*)}
    }
}
pub(crate) use translated;
