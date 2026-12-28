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

// Only use this with literal labels and the two built-in manuals. Each
// translated label is allocated once. Project text and paths never enter it.
macro_rules! hint {
    ($no:expr, $en:expr $(,)?) => {
        $crate::language::tr($crate::language::hint!($no), $crate::language::hint!($en))
    };
    ($label:expr) => {{
        #[cfg(windows)]
        {
            static LABEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            LABEL
                .get_or_init(|| $crate::language::windows_hint($label))
                .as_str()
        }
        #[cfg(not(windows))]
        {
            $label
        }
    }};
}
pub(crate) use hint;

#[cfg(windows)]
pub(crate) fn windows_hint(text: &'static str) -> String {
    let mut text = text.to_owned();
    // Only the Mac app installs updates via Sparkle. Replace the update
    // instructions in the two bundled manuals before translating labels.
    for (heading, next, instructions) in [
        (
            "### Update Fjordcut",
            "Fjordcut checks GitHub",
            "Click Update available to download the Windows ZIP from GitHub. Quit Fjordcut, extract the entire ZIP into a new folder and open Fjordcut.exe. Projects are stored separately.",
        ),
        (
            "### Oppdater Fjordcut",
            "Fjordcut ser etter oppdateringer",
            "Klikk på Oppdatering tilgjengelig for å laste ned Windows-filen fra GitHub. Avslutt Fjordcut, pakk ut hele ZIP-filen i en ny mappe og åpne Fjordcut.exe. Prosjektene dine ligger separat.",
        ),
    ] {
        if let Some(first) = text.find(heading).map(|i| i + heading.len())
            && let Some(last) = text[first..].find(next)
        {
            text.replace_range(first..first + last, &format!("\n\n{instructions}\n\n"));
        }
    }
    text.replace(
        "⌘ means Command, ⌥ means Option and ⇧ means Shift.",
        "Use the Ctrl, Alt and Shift keys for shortcuts.",
    )
    .replace(
        "⌘ er Kommando, ⌥ er Tilvalg og ⇧ er Skift.",
        "Bruk Ctrl, Alt og Skift til hurtigtastene.",
    )
    .replace(
        "Export uses a temporary uncompressed audio file for retimed camera sound. Allow about 12 MB per minute of retimed material. Playback and export use different methods to preserve pitch. Listen to the result after large speed changes.",
        "When exporting with audio, allow about 12 MB of extra disk space per minute of the entire movie. Fjordcut stores the temporary audio mix on the destination drive. Listen to the result after large speed changes.",
    )
    .replace(
        "Ved eksport behandles kameralyden med endret tempo i en midlertidig, ukomprimert fil. Beregn rundt 12 MB per minutt for den delen av filmen. Avspillingen og eksporten bruker ulike metoder for å bevare tonehøyden. Lytt gjennom resultatet ved store endringer.",
        "Når du eksporterer med lyd, trenger du omtrent 12 MB ekstra plass per minutt av hele filmen. Fjordcut lagrer lydmiksen midlertidig på disken du eksporterer til. Lytt gjennom resultatet ved store tempoendringer.",
    )
    .replace("⌘-", "Ctrl+")
    .replace("⇧-", "Shift+")
    .replace("⇧⌘", "Ctrl+Shift+")
    .replace("⌥⌘", "Ctrl+Alt+")
    .replace("⌥ ", "Alt ")
    .replace('⌘', "Ctrl+")
    .replace('⌥', "Alt+")
    .replace('⇧', "Shift+")
    .replace("fra Finder", "fra Filutforsker")
    .replace("i Finder", "i Filutforsker")
    .replace("Finder", "File Explorer")
    .replace("Macen", "PC-en")
    .replace("your Mac", "your PC")
    .replace("this Mac", "this PC")
    .replace("Terminal", "PowerShell")
    .replace("Fjordcut → Se etter oppdateringer", "Meny → Se etter oppdateringer")
    .replace("Fjordcut → Check for Updates", "Menu → Check for Updates")
    .replace(
        "Fjordcut prøver først å åpne filen direkte. Ved behov kan FFmpeg lage en lokal arbeidskopi. Det kan kreve både tid og diskplass.",
        "Fjordcut leser filen direkte med FFprobe og FFmpeg, som følger med Windows-appen.",
    )
    .replace(
        "Fjordcut first tries to open a file directly. If necessary, FFmpeg can make a local working copy. This takes time and disk space.",
        "Fjordcut reads the file directly with the included FFprobe and FFmpeg programs.",
    )
}
