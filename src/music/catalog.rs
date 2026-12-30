//! The public Free To Use v3 API. Only a search term or track UUID ever
//! leaves the machine. Media paths and remote filenames are never arguments.
use super::Credit;
use crate::{
    agents::share::Grant,
    files,
    language::tr,
    media::{self, Progress},
    model::{Kind, Media, Ms, Project},
};
use anyhow::{Context, Result, ensure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
use tempfile::NamedTempFile;

const TRACKS: &str = "https://api.freetouse.com/v3/music/tracks";
const MAX_JSON: u64 = 2 * 1024 * 1024;
const MAX_AUDIO: u64 = 48 * 1024 * 1024;
pub(crate) const LICENSE: &str = "https://freetouse.com/license";
pub(crate) const SOURCE: &str = "https://freetouse.com/music";

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(n, b)| match n {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        valid_id(id),
        tr("Ugyldig låt-ID", "Invalid Free To Use track UUID")
    );
    Ok(())
}

#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    /// English mood, genre, use case, artist or title. Omit to browse new releases.
    pub query: Option<String>,
    /// Track UUID for similar music instead of a query.
    pub related_to: Option<String>,
    /// Pass next_offset, including on pages with no non-premium tracks.
    pub offset: Option<usize>,
    /// 1–30 results before filtering premium tracks. Default 12.
    pub limit: Option<usize>,
}

#[derive(Serialize, Debug)]
pub(crate) struct Page {
    pub tracks: Vec<Track>,
    pub next_offset: Option<usize>,
}

#[derive(Serialize, Debug)]
pub(crate) struct Track {
    #[serde(flatten)]
    pub credit: Credit,
    pub duration_ms: Ms,
    pub genre: String,
    pub tags: Vec<String>,
    #[serde(skip)]
    pub waveform: Vec<f32>,
}

#[derive(Deserialize)]
struct Response<T> {
    ok: bool,
    data: T,
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
struct Pagination {
    count: usize,
    offset: usize,
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
struct Files {
    mp3: String,
}

#[derive(Deserialize)]
struct Record {
    id: String,
    title: String,
    // The index in each pair orders artists, or tags and categories.
    artists: Vec<(usize, Name)>,
    is_premium: bool,
    duration: f64,
    genre: Option<String>,
    tags: Option<Vec<(usize, String)>>,
    categories: Option<Vec<(usize, Name)>>,
    waveform: Option<Vec<f32>>,
    files: Option<Files>,
}

impl Record {
    fn track(mut self) -> Option<Track> {
        if self.is_premium || !(0.001..=3600.).contains(&self.duration) {
            return None;
        }
        self.artists.sort_by_key(|a| a.0);
        let credit = Credit {
            track_id: self.id,
            title: self.title,
            artists: self
                .artists
                .into_iter()
                .map(|(_, a)| a.name)
                .collect::<Vec<_>>()
                .join(", "),
        };
        if !credit.valid() {
            return None;
        }
        let mut tags = self.tags.unwrap_or_default();
        tags.extend(
            self.categories
                .into_iter()
                .flatten()
                .map(|(n, c)| (n, c.name)),
        );
        tags.sort_by_key(|t| t.0);
        Some(Track {
            credit,
            duration_ms: (self.duration * 1000.).round() as Ms,
            genre: self.genre.unwrap_or_default(),
            tags: tags.into_iter().take(12).map(|(_, t)| t).collect(),
            waveform: self
                .waveform
                .unwrap_or_default()
                .into_iter()
                .map(|v| (v / 100.).clamp(0., 1.))
                .collect(),
        })
    }
}

impl Search {
    fn url(&self) -> Result<String> {
        let limit = self.limit.unwrap_or(12);
        let offset = self.offset.unwrap_or(0);
        ensure!(
            (1..=30).contains(&limit) && offset <= 1_000_000,
            "Invalid limit or offset"
        );
        let query = self.query.as_deref().unwrap_or("").trim();
        ensure!(
            query.chars().count() <= 100 && !query.chars().any(char::is_control),
            tr(
                "Søket kan ha opptil 100 tegn",
                "Search for up to 100 characters"
            )
        );
        let page = format!("limit={limit}&offset={offset}");
        if let Some(id) = &self.related_to {
            check_id(id)?;
            ensure!(query.is_empty(), "Choose either query or related_to");
            Ok(format!(
                "{TRACKS}/{}/related?{page}",
                id.to_ascii_lowercase()
            ))
        } else if query.is_empty() {
            Ok(format!("{TRACKS}/all?{page}"))
        } else {
            let term = utf8_percent_encode(query, NON_ALPHANUMERIC);
            Ok(format!("{TRACKS}/search?query={term}&{page}"))
        }
    }

    pub fn run(&self, progress: &Progress, grant: Option<&Grant>) -> Result<Page> {
        let bytes = fetch(&self.url()?, MAX_JSON, progress, grant)?;
        self.page(&bytes)
    }

    fn page(&self, bytes: &[u8]) -> Result<Page> {
        let response: Response<Vec<Record>> = serde_json::from_slice(bytes).context(invalid())?;
        let page = response.pagination.context(invalid())?;
        ensure!(
            response.ok
                && page.offset == self.offset.unwrap_or(0)
                && response.data.len() <= self.limit.unwrap_or(12),
            invalid()
        );
        // Offset counts all API rows, including the ones we do not show.
        let next = page.offset + response.data.len();
        let next_offset = (next > page.offset && next < page.count).then_some(next);
        let tracks = response
            .data
            .into_iter()
            .filter_map(Record::track)
            .collect();
        Ok(Page {
            tracks,
            next_offset,
        })
    }
}

fn invalid() -> &'static str {
    tr(
        "Ugyldig svar fra Free To Use",
        "Invalid response from Free To Use",
    )
}

fn detail(bytes: &[u8], id: &str) -> Result<(Credit, String, Ms)> {
    let mut response: Response<Record> = serde_json::from_slice(bytes).context(invalid())?;
    ensure!(response.ok && response.data.id == id, invalid());
    let url = response.data.files.take().context(invalid())?.mp3;
    let track = response.data.track().context(tr(
        "Låten er ikke tilgjengelig med gratislisensen",
        "This track is unavailable under the free license",
    ))?;
    // A catalogue entry is untrusted. Match the entire regional CDN path,
    // including the requested ID. No arbitrary hosts, ports or redirects.
    let region = url
        .strip_prefix("https://")
        .and_then(|s| {
            s.strip_suffix(&format!(
                ".data.freetouse.com/music/tracks/{id}/file/mp3/file.mp3"
            ))
        })
        .context(invalid())?;
    ensure!(
        !region.is_empty()
            && region
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        invalid()
    );
    Ok((track.credit, url, track.duration_ms))
}

fn check_access(progress: &Progress, grant: Option<&Grant>) -> Result<()> {
    progress.check()?;
    ensure!(
        grant.is_none_or(Grant::music_active),
        tr("Musikkdelingen er avsluttet", "Music sharing stopped")
    );
    Ok(())
}

fn fetch(url: &str, max: u64, progress: &Progress, grant: Option<&Grant>) -> Result<Vec<u8>> {
    let check = || check_access(progress, grant);
    check()?;
    // The opt-in UI smoke test uses a generated tone and two synthetic pages.
    // Production builds have no configurable endpoint or offline override.
    #[cfg(feature = "ui-test")]
    if let Some(dir) = std::env::var_os("FJORDCUT_MUSIC_FIXTURES") {
        let file = match (max, url.contains('?')) {
            (MAX_AUDIO, _) => "song.mp3",
            (_, true) if url.ends_with("&offset=12") => "more.json",
            (_, true) => "tracks.json",
            _ => "detail.json",
        };
        let response = fs::read(Path::new(&dir).join(file))?;
        ensure!(response.len() as u64 <= max, invalid());
        return Ok(response);
    }
    #[cfg(windows)]
    let mut command = files::background(&files::system_exe("curl.exe")?);
    #[cfg(not(windows))]
    let mut command = std::process::Command::new("/usr/bin/curl");
    let error = tr(
        "Kunne ikke hente fra Free To Use. Sjekk nettet og prøv igjen.",
        "Could not reach Free To Use. Check your connection and retry.",
    );
    command
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--user-agent",
            "Fjordcut",
            "--connect-timeout",
            "7",
            "--max-time",
            if max == MAX_JSON { "15" } else { "45" },
            "--max-filesize",
            &max.to_string(),
            "--url",
            url,
        ])
        .stdin(Stdio::null());
    stream(command, check, error, |output| {
        let mut bytes = Vec::new();
        output.take(max + 1).read_to_end(&mut bytes)?;
        ensure!((bytes.len() as u64) <= max, invalid());
        Ok(bytes)
    })
}

// Abort even when the worker is blocked waiting for the first byte.
fn stream<T>(
    mut command: Command,
    check: impl Fn() -> Result<()> + Sync,
    error: &'static str,
    consume: impl FnOnce(ChildStdout) -> Result<T>,
) -> Result<T> {
    check()?;
    let mut child = command
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .context(error)?;
    let output = child.stdout.take().unwrap();
    let failed = AtomicBool::new(false);
    let (result, exit) = thread::scope(|scope| {
        let wait = scope.spawn(|| {
            crate::formats::supervise(&mut child, || {
                failed.load(Ordering::Relaxed) || check().is_err()
            })
        });
        let value = consume(output);
        failed.store(value.is_err(), Ordering::Relaxed);
        (value, wait.join().unwrap())
    });
    check()?;
    let (status, _) = exit?;
    let value = result?;
    ensure!(status.success(), error);
    Ok(value)
}

/// Use the same fixed-point MP3 decoder on both platforms. Different MP3
/// priming and resampling in native decoders can move 10 ms attack windows.
pub(crate) fn read_audio<T>(
    m: &Media,
    range: std::ops::Range<Ms>,
    progress: &Progress,
    consume: impl FnOnce(ChildStdout) -> Result<T>,
) -> Result<T> {
    ensure!(
        m.has_audio && range.start >= 0 && !range.is_empty() && range.end <= m.duration_ms,
        "Invalid audio range"
    );
    let source = m
        .music_source()
        .context("Missing song credit")?
        .open(&m.path)?;
    let samples = (range.end - range.start) * 48;
    let filter = format!(
        "aresample=48000:async=1:first_pts=0,apad=whole_len={samples},atrim=end_sample={samples}"
    );
    let mut cmd = crate::formats::encoder()?;
    cmd.stdin(source).args([
        "-xerror",
        "-protocol_whitelist",
        "fd",
        "-f",
        "mp3",
        "-c:a",
        "mp3",
        "-ss",
        &format!("{}ms", range.start),
        "-i",
        "fd:",
        "-map",
        "0:a:0",
        "-af",
        &filter,
        "-ac",
        "2",
        "-ar",
        "48000",
        "-f",
        "s16le",
        "pipe:1",
    ]);
    stream(
        cmd,
        || progress.check(),
        tr("Kunne ikke lese låten", "Cannot decode song"),
        consume,
    )
}

/// Only a temporary preview until the user explicitly imports it. No
/// playback cache path, external URL or executable filename in the project.
pub(crate) struct Download {
    pub media: Media,
    file: NamedTempFile,
}

impl Download {
    pub fn get(id: &str, progress: &Progress, grant: Option<&Grant>) -> Result<Self> {
        Self::retrieve(id, progress, grant, |url, max| {
            fetch(url, max, progress, grant)
        })
    }

    fn retrieve(
        id: &str,
        progress: &Progress,
        grant: Option<&Grant>,
        mut request: impl FnMut(&str, u64) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        check_id(id)?;
        let bytes = request(&format!("{TRACKS}/{id}"), MAX_JSON)?;
        let (credit, url, duration) = detail(&bytes, id)?;
        check_access(progress, grant)?;
        let data = request(&url, MAX_AUDIO)?;
        check_access(progress, grant)?;
        Self::decode(credit, duration, &data, progress)
    }

    fn decode(credit: Credit, duration: Ms, data: &[u8], progress: &Progress) -> Result<Self> {
        progress.check()?;
        ensure!(
            data.starts_with(b"ID3")
                || (data.len() > 2 && data[0] == 0xff && data[1] & 0xe0 == 0xe0),
            invalid()
        );
        let mut file = tempfile::Builder::new().suffix(".mp3").tempfile()?;
        file.write_all(data)?;
        let mut media = media::probe_with_progress(file.path(), Some(progress))?;
        ensure!(
            media.kind == Kind::Audio
                && media.has_audio
                && media.sample.is_some()
                && media.duration_ms.abs_diff(duration) < 2000,
            tr("Ufullstendig musikkfil", "Incomplete music file")
        );
        media.music = true;
        media.freetouse = Some(credit);
        Ok(Self { media, file })
    }

    pub fn credit(&self) -> &Credit {
        self.media.freetouse.as_ref().expect("downloaded track")
    }

    fn publish(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Missing music folder")?;
        if !dir.try_exists()? {
            fs::create_dir(dir)?;
        }
        ensure!(
            !files::is_link(&dir.symlink_metadata()?) && files::canonical(dir)? == dir,
            tr("Velg en vanlig musikkmappe", "Use a regular music folder")
        );
        if path.try_exists()? {
            // After undo the original is still needed for redo. Reuse only
            // byte-identical files, never overwrite or follow a link.
            let mut existing = files::regular(path, OpenOptions::new().read(true))?;
            let mut audio = self.file.reopen()?;
            let mut a = [0u8; 32768];
            let mut b = [0u8; 32768];
            let conflict = tr(
                "Det finnes allerede en annen fil med dette navnet",
                "Another file already has this name",
            );
            ensure!(
                existing.metadata()?.len() == audio.metadata()?.len(),
                conflict
            );
            loop {
                let n = audio.read(&mut a)?;
                if n == 0 {
                    return Ok(());
                }
                existing.read_exact(&mut b[..n])?;
                ensure!(a[..n] == b[..n], conflict);
            }
        }
        let mut tmp = NamedTempFile::new_in(dir)?;
        std::io::copy(&mut self.file.reopen()?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
        Ok(())
    }

    pub fn save(
        &self,
        store: &crate::store::Store,
        revision: u64,
        original: &Project,
    ) -> Result<crate::store::Snapshot> {
        let root = files::canonical(store.path.parent().context("Missing project folder")?)?;
        let path = download_path(&root.join("Free To Use"), self.credit())?;
        let mut next = original.clone();
        let mut media = self.media.clone();
        media.path.clone_from(&path);
        if let Some(old) = next.media.iter_mut().find(|m| m.path == path) {
            ensure!(
                old.sample.is_some()
                    && old.sample == media.sample
                    && old.duration_ms == media.duration_ms,
                tr("Mediefilen er endret", "Media file changed")
            );
            old.freetouse.clone_from(&media.freetouse);
            old.music = true;
        } else {
            next.import(media);
        }
        store.save_with_media(
            revision,
            Some(original),
            next,
            Some(&|| self.publish(&path)),
        )
    }
}

fn download_path(folder: &Path, credit: &Credit) -> Result<PathBuf> {
    // Keep the UUID for collisions, limit the human part in bytes for both
    // filesystems, and never interpret a title as a path component.
    let mut label = String::new();
    for c in format!("{} - {}", credit.title, credit.artists).chars() {
        if label.len() + c.len_utf8() > 80 {
            break;
        }
        label.push(if c.is_alphanumeric() || " -_()".contains(c) {
            c
        } else {
            '_'
        });
    }
    #[cfg(windows)]
    {
        use std::{
            os::windows::ffi::OsStrExt,
            path::{Component, Prefix},
        };
        use windows_sys::Win32::Foundation::MAX_PATH;
        // dunce keeps the four-unit verbatim prefix on canonical paths
        // longer than MAX_PATH. MCP must see the same drive prefix on the
        // saved media as on its project folder, even after reopening.
        if let Some(Component::Prefix(prefix)) = folder.components().next()
            && matches!(prefix.kind(), Prefix::Disk(_))
        {
            let bare = folder.join(format!("{}.mp3", credit.track_id));
            let spare = (MAX_PATH as usize)
                .checked_sub(4 + bare.as_os_str().encode_wide().count())
                .context(tr(
                    "Filstien er for lang. Flytt prosjektet til en mappe med kortere sti.",
                    "File path too long. Move the project to a folder with a shorter path.",
                ))?;
            // Three units for the space and brackets around the UUID.
            while label.encode_utf16().count() > spare.saturating_sub(3) {
                label.pop();
            }
            if label.trim().is_empty() {
                return Ok(bare);
            }
        }
    }
    Ok(folder.join(format!("{} [{}].mp3", label.trim(), credit.track_id)))
}

pub(crate) fn imported<'a>(p: &'a Project, id: &str) -> Option<&'a Media> {
    p.media
        .iter()
        .find(|m| m.freetouse.as_ref().is_some_and(|c| c.track_id == id))
}

#[cfg(all(test, windows))]
pub(crate) use tests::prepared_song;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const ID: &str = "12345678-beef-4000-8000-123456789012";
    const OTHER: &str = "12345678-beef-4000-8000-123456789013";

    fn record() -> Value {
        json!({
            "id":ID, "title":"Øya / Vår: del 1",
            "artists":[[1,{"name":"José"}],[0,{"name":"Åse"}]],
            "is_premium":false, "duration":123.625, "genre":"Ambient",
            "categories":[[2,{"name":"Travel"}]], "tags":[[1,"Calm"]],
            "waveform":[-1,0,25,100,101],
            "files":{"mp3": format!("https://eu.data.freetouse.com/music/tracks/{ID}/file/mp3/file.mp3")}
        })
    }

    fn parse(record: &Value) -> Result<(Credit, String, Ms)> {
        detail(&serde_json::to_vec(&json!({"ok":true, "data":record}))?, ID)
    }

    pub(crate) fn prepared_song() -> Result<Download> {
        let mut file = NamedTempFile::new()?;
        file.write_all(b"local fixture")?;
        let (credit, _, duration_ms) = parse(&record())?;
        let media = Media {
            id: 0,
            path: file.path().to_owned(),
            kind: Kind::Audio,
            duration_ms,
            width: 0,
            height: 0,
            fps: 0.,
            has_audio: true,
            music: true,
            prepared: false,
            sample: Some(crate::relink::sample(file.path())?),
            freetouse: Some(credit),
        };
        Ok(Download { media, file })
    }

    #[test]
    fn playback_checks_only_recordings_audible_in_the_requested_range() -> Result<()> {
        let song = prepared_song()?;
        let mut movie = Project::new("Tur");
        let id = movie.import(song.media.clone());
        movie.add_sound(id, 1000, 0, Some(2000))?;
        movie.check_music(0..4000)?;
        fs::write(song.file.path(), b"other fixture")?;
        movie.check_music(0..1000)?;
        movie.check_music(3000..4000)?;
        let error = movie.check_music(999..1001).unwrap_err();
        assert!(error.to_string().contains(&song.credit().title));
        movie.sounds[0].volume = 0.;
        movie.check_music(0..4000)?;
        movie.sounds[0].volume = 1.;
        fs::write(song.file.path(), b"local fixture")?;
        movie.check_music(0..4000)?;
        Ok(())
    }

    #[test]
    fn paste_checks_the_recording_after_matching_a_library_entry() -> Result<()> {
        let song = prepared_song()?;
        let mut plain = song.media.clone();
        plain.freetouse = None;
        for (from, to) in [(&plain, &song.media), (&song.media, &plain)] {
            let mut src = Project::new("Kilde");
            let mut dest = Project::new("Mål");
            let id = src.import(from.clone());
            let sound = src.add_sound(id, 0, 0, Some(1500))?;
            let target = dest.import(to.clone());
            let bundle = crate::clipboard::Bundle::capture(&src, &[sound])?;
            let before = dest.clone();
            fs::write(song.file.path(), b"other fixture")?;
            assert!(bundle.paste_in_editor(&mut dest, Some(0), None).is_err());
            assert_eq!(dest, before);
            fs::write(song.file.path(), b"local fixture")?;
            bundle.paste_in_editor(&mut dest, Some(0), None)?;
            assert_eq!(dest.sounds[0].media, target);
            assert_eq!(dest.media(target)?.freetouse.as_ref(), Some(song.credit()));
        }
        Ok(())
    }

    #[test]
    fn pasting_a_title_and_catalogue_song_to_a_layer_is_atomic() -> Result<()> {
        let song = prepared_song()?;
        let mut src = Project::new("Fra");
        let id = src.import(song.media.clone());
        let audio = src.add_sound(id, 0, 0, Some(1500))?;
        let title = src.add_overlay(None, Some("Øya".into()), 100, 1000);
        let bundle = crate::clipboard::Bundle::capture(&src, &[audio, title])?;
        let mut dest = Project::new("Til");
        let row = dest.add_layer();
        let before = dest.clone();
        fs::write(song.file.path(), b"other fixture")?;
        assert!(
            bundle
                .paste_in_editor(&mut dest, Some(0), Some(row))
                .is_err()
        );
        assert_eq!(dest, before);

        fs::write(song.file.path(), b"local fixture")?;
        bundle.paste_in_editor(&mut dest, Some(0), Some(row))?;
        assert_eq!(dest.layers, before.layers);
        assert_eq!(dest.overlays[0].layer_id, row);
        assert_eq!(dest.overlays[0].at_ms, 100);
        let media = dest.media(dest.sounds[0].media)?;
        assert_eq!(media.freetouse.as_ref(), Some(song.credit()));
        Ok(())
    }

    #[test]
    fn pasted_song_uses_the_destinations_own_download_after_source_moves() -> Result<()> {
        let a = prepared_song()?;
        let b = prepared_song()?;
        let mut src = Project::new("Fra");
        let mut dest = Project::new("Til");
        let id = src.import(a.media.clone());
        let sound = src.add_sound(id, 0, 0, Some(1500))?;
        let local = dest.import(b.media.clone());
        let bundle = crate::clipboard::Bundle::capture(&src, &[sound])?;
        bundle.paste_in_editor(&mut dest, Some(0), None)?;
        drop(a);
        assert_eq!(dest.media.len(), 1);
        assert_eq!(dest.sounds[0].media, local);
        dest.check_music(0..1500)
    }

    #[test]
    fn stopping_the_share_after_metadata_prevents_the_mp3_request() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = files::canonical(dir.path())?;
        let path = root.join("Film.fjord");
        let movie = crate::store::Store::new(&path)?.create(Project::new("Film"))?;
        let mut live = Some(crate::agents::share::Share::start_with_music(
            &root.join("state"),
            &path,
            movie.file_id,
            true,
        )?);
        let grant = live.as_ref().unwrap().grant.clone();
        let mut requests = vec![];
        let progress = Progress::default();
        let result = Download::retrieve(ID, &progress, Some(&grant), |url, _| {
            requests.push(url.to_owned());
            drop(live.take());
            Ok(serde_json::to_vec(&json!({"ok":true, "data":record()}))?)
        });
        assert!(result.is_err());
        assert_eq!(requests, [format!("{TRACKS}/{ID}")]);
        assert!(!grant.music_active());
        Ok(())
    }

    #[test]
    fn stopping_a_share_interrupts_a_blocked_response() -> Result<()> {
        use std::{io::pipe, sync::mpsc, time::Duration};
        let dir = tempfile::tempdir()?;
        let root = files::canonical(dir.path())?;
        let path = root.join("Film.fjord");
        let movie = crate::store::Store::new(&path)?.create(Project::new("Film"))?;
        let live = crate::agents::share::Share::start_with_music(
            &root.join("state"),
            &path,
            movie.file_id,
            true,
        )?;
        let grant = live.grant.clone();
        let progress = Progress::default();
        let (input, writer) = pipe()?;
        #[cfg(windows)]
        let mut cmd = {
            let mut cmd = files::background(&files::system_exe("cmd.exe")?);
            cmd.args(["/d", "/c", "set /p waiting="]);
            cmd
        };
        #[cfg(not(windows))]
        let mut cmd = Command::new("/bin/cat");
        cmd.stdin(input);
        let (done, timeout) = mpsc::channel();
        let guard = thread::spawn(move || {
            let stopped = timeout.recv_timeout(Duration::from_secs(5)).is_ok();
            drop(writer);
            stopped
        });
        let result = stream(
            cmd,
            || check_access(&progress, Some(&grant)),
            "fixture",
            |mut output| {
                drop(live);
                output.read_to_end(&mut Vec::new()).map_err(Into::into)
            },
        );
        let _ = done.send(());
        assert!(guard.join().unwrap());
        assert_eq!(
            result.unwrap_err().to_string(),
            check_access(&progress, Some(&grant))
                .unwrap_err()
                .to_string()
        );
        Ok(())
    }

    #[test]
    fn import_checks_the_live_movie_and_never_overwrites_another_file() -> Result<()> {
        use crate::{agents::share::Share, store::Store};
        let temp = tempfile::tempdir()?;
        let root = files::canonical(temp.path())?;
        let store = Store::new(&root.join("Tur til Ålesund.fjord"))?;
        let original = store.create(Project::new("Tur"))?;
        let song = prepared_song()?;
        let folder = root.join("Free To Use");
        let path = download_path(&folder, song.credit())?;
        let share =
            Share::start_with_music(&root.join("state"), &store.path, original.file_id, true)?;
        let live = Store::shared(&share.grant)?;
        drop(share);
        assert!(song.save(&live, 1, &original.project).is_err());
        let second = store.save(1, Project::new("Tur 2"))?;
        assert!(song.save(&store, 1, &original.project).is_err());
        assert!(!folder.exists());
        fs::create_dir(&folder)?;
        fs::write(&path, b"other fixture")?;
        assert!(song.save(&store, 2, &second.project).is_err());
        assert_eq!(fs::read(&path)?, b"other fixture");
        assert_eq!(store.load()?.revision, 2);
        fs::rename(&path, root.join("other.mp3"))?;
        let saved = song.save(&store, 2, &second.project)?;
        assert_eq!(imported(&saved.project, ID).unwrap().path, path);
        let undo = store.history(3, false, |_| Ok(()))?;
        assert_eq!(undo.project, second.project);
        assert_eq!(fs::read(&path)?, b"local fixture");
        let again = song.save(&store, 4, &undo.project)?;
        assert_eq!(saved.project, again.project);
        assert_eq!(fs::read_dir(&folder)?.count(), 1);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn deep_folders_keep_the_uuid_or_reject_an_unusable_path() -> Result<()> {
        let (credit, _, _) = parse(&record())?;
        let folder = |n| Path::new(r"C:\").join("Å".repeat(n)).join("Free To Use");
        // 3 + 200 + 13 + 40 = 256 UTF-16 units before the verbatim prefix.
        assert_eq!(
            download_path(&folder(200), &credit)?,
            folder(200).join(format!("{ID}.mp3"))
        );
        assert!(download_path(&folder(201), &credit).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_route_a_song_outside_the_project() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let elsewhere = tempfile::tempdir()?;
        let store = crate::store::Store::new(&root.path().join("Trip.fjord"))?;
        let original = store.create(Project::new("Trip"))?;
        let song = prepared_song()?;
        symlink(elsewhere.path(), root.path().join("Free To Use"))?;
        assert!(song.save(&store, 1, &original.project).is_err());
        assert_eq!(fs::read_dir(elsewhere.path())?.count(), 0);
        assert_eq!(store.load()?.revision, 1);
        Ok(())
    }

    #[test]
    fn browse_filters_paid_results_and_keeps_the_api_offset() -> Result<()> {
        let mut paid = record();
        paid["is_premium"] = json!(true);
        let search = Search {
            limit: Some(2),
            offset: Some(24),
            ..Search::default()
        };
        let page = |rows: Value| {
            search.page(
                &json!({
                    "ok":true,"data":rows,"pagination":{"count":28,"offset":24}
                })
                .to_string()
                .into_bytes(),
            )
        };
        let results = page(json!([paid, record()]))?;
        assert_eq!(results.next_offset, Some(26));
        assert_eq!(results.tracks.len(), 1);
        let song = &results.tracks[0];
        assert_eq!(song.duration_ms, 123625);
        assert_eq!(song.credit.artists, "Åse, José");
        assert_eq!(song.tags, ["Calm", "Travel"]);
        assert_eq!(song.waveform, [0., 0., 0.25, 1., 1.]);
        let empty = page(json!([paid, paid]))?;
        assert!(empty.tracks.is_empty());
        assert_eq!(empty.next_offset, Some(26));
        assert_eq!(page(json!([]))?.next_offset, None);
        assert!(parse(&paid).is_err());
        paid.as_object_mut().unwrap().remove("is_premium");
        assert!(parse(&paid).is_err() && page(json!([paid])).is_err());
        Ok(())
    }

    #[test]
    fn only_the_requested_free_recording_on_the_music_cdn_is_accepted() -> Result<()> {
        let mut row = record();
        let (credit, url, _) = parse(&row)?;
        assert_eq!(
            download_path(Path::new("Music"), &credit)?,
            Path::new("Music").join(format!("Øya _ Vår_ del 1 - Åse_ José [{ID}].mp3"))
        );
        assert_eq!(
            credit.text(),
            "Music from Free To Use\nhttps://freetouse.com/music\nØya / Vår: del 1 by Åse, José"
        );
        for bad in [
            url.replace("https:", "http:"),
            url.replace(ID, OTHER),
            url.replace("eu.", "eu.evil/"),
            url.replace("eu.", "file@eu."),
            format!("{url}?redirect=1"),
        ] {
            row["files"]["mp3"] = json!(bad);
            assert!(parse(&row).is_err());
        }
        for (key, bad) in [("title", "x\nforged credit"), ("id", OTHER)] {
            let mut row = record();
            row[key] = json!(bad);
            assert!(parse(&row).is_err());
        }
        Ok(())
    }

    #[test]
    fn search_terms_are_data_and_cannot_modify_the_request() -> Result<()> {
        let mut search = Search {
            query: Some(" Æ &offset=8 ".into()),
            ..Search::default()
        };
        assert_eq!(
            search.url()?,
            format!("{TRACKS}/search?query=%C3%86%20%26offset%3D8&limit=12&offset=0")
        );
        search.related_to = Some(ID.to_uppercase());
        assert!(search.url().is_err());
        search.query = None;
        assert_eq!(
            search.url()?,
            format!("{TRACKS}/{ID}/related?limit=12&offset=0")
        );
        search.related_to = Some("../".into());
        assert!(search.url().is_err());
        Ok(())
    }
}
