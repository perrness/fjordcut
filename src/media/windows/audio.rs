use super::{decoder::Reader, *};

// Keep a mono source at unity in both speakers. FFmpeg's default
// mono-to-stereo matrix would reduce each channel by 3 dB.
fn stereo(samples: Ms) -> String {
    format!(
        "aresample=48000:async=1:first_pts=0,volume='if(eq(nb_channels,1),sqrt(2),1)',aresample=ochl=stereo,atrim=end_sample={samples}"
    )
}

/// Stream the selected range on the same sample clock as playback.
/// Pad a short audio track to the end of the requested video range.
pub(crate) fn read_audio<T>(
    m: &Media,
    range: Range<Ms>,
    progress: &Progress,
    consume: impl FnOnce(std::process::ChildStdout) -> Result<T>,
) -> Result<T> {
    ensure!(
        m.has_audio && range.start >= 0 && !range.is_empty() && range.end <= m.duration_ms,
        "Invalid audio range"
    );
    progress.check()?;
    let samples = (range.end - range.start) * 48;
    let filter = format!("{},apad=whole_len={samples}", stereo(samples));
    let reader = Reader::start_with_progress(
        &m.path,
        Kind::Audio,
        range.start * 1000,
        None,
        &[
            "-map", "0:a:0", "-af", &filter, "-ar", "48000", "-ac", "2", "-f", "s16le",
        ],
        Some(progress),
        m.music_source().as_ref(),
    )?;
    reader.consume(progress, consume)
}

#[derive(Clone, Deserialize)]
pub(super) struct Track {
    path: PathBuf,
    song: Option<crate::music::MusicSource>,
    at_ms: Ms,
    in_ms: Ms,
    out_ms: Ms,
    duration_ms: Ms,
    volume: f64,
    fade_in_ms: Ms,
    fade_out_ms: Ms,
}

impl Track {
    fn open(&self, from: Ms) -> Result<Reader> {
        let length = self.out_ms - self.in_ms;
        let ratio = length as f64 / self.duration_ms as f64;
        let adjusted = length != self.duration_ms;
        // Give the pitch-preserving stretcher some context on both sides
        // of a short audition without reading hours before the playhead.
        let begin = if adjusted { (from - 250).max(0) } else { from };
        let skipped = (begin * length + self.duration_ms / 2) / self.duration_ms;
        let seek_us = (self.in_ms + skipped) * 1000;
        let mut filter = stereo((length - skipped) * 48);
        if adjusted {
            filter.push_str(",apad=pad_len=8192");
            let steps = ratio.log2().abs().ceil().max(1.) as u32;
            let factor = ratio.powf(1. / f64::from(steps)).clamp(0.5, 2.);
            for _ in 0..steps {
                filter.push_str(&format!(",atempo={factor:.12}"));
            }
        }
        filter.push_str(&format!(
            ",apad,atrim=start_sample={}:end_sample={}",
            (from - begin) * 48,
            (self.duration_ms - begin) * 48
        ));
        Reader::start_with_progress(
            &self.path,
            Kind::Audio,
            seek_us,
            None,
            &[
                "-map", "0:a:0", "-af", &filter, "-ar", "48000", "-ac", "2", "-f", "f32le",
            ],
            None,
            self.song.as_ref(),
        )
    }
}

#[cfg(test)]
fn test_song(folder: &Path) -> Result<Media> {
    let path = folder.join("Øya i juni.mp3");
    let status = formats::encoder()?
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-af",
            "adelay=500:all=1",
            "-c:a",
            "libmp3lame",
            "-metadata",
            "title=TestAudio",
        ])
        .arg(&path)
        .status()?;
    ensure!(status.success(), "Could not generate test MP3");
    crate::media::probe(&path)
}

#[cfg(test)]
fn peak(pcm: &[f32]) -> f32 {
    pcm.iter().map(|s| s.abs()).fold(0f32, f32::max)
}

#[cfg(test)]
#[test]
fn catalogue_preview_seeks_in_the_mp3_without_a_video_track() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let song = test_song(folder.path())?;
    assert!(peak(&Mixer::song(&song, 0).chunk(120)?) < 0.001);
    let pcm = Mixer::song(&song, 750).chunk(120)?;
    assert_eq!(pcm.len(), 120 * 96);
    assert!(
        (0.03..0.09).contains(&peak(&pcm)),
        "Expected half-volume tone"
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn changing_the_second_song_during_playback_stops_at_the_join() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let song = test_song(folder.path())?;
    let mut film = Project::new("Tur");
    let video = folder.path().join("film.mp4");
    std::fs::write(&video, [])?;
    let clip = film.import(Media {
        path: video,
        kind: Kind::Video,
        has_audio: false,
        width: 320,
        height: 180,
        fps: 30.,
        ..song.clone()
    });
    film.append(clip, 0, None)?;
    let first = film.import(song.clone());
    let next = folder.path().join("Ny låt.mp3");
    std::fs::copy(&song.path, &next)?;
    let second = film.import(Media {
        path: next.clone(),
        freetouse: Some(crate::music::Credit {
            track_id: "a8b1287b-292b-48ea-ab9c-000000000001".into(),
            title: "Ny låt".into(),
            artists: "Åse".into(),
        }),
        ..song
    });
    film.add_sound(first, 0, 750, Some(870))?;
    film.add_sound(second, 120, 750, Some(870))?;
    let scene = Scene::new(&film, 480, false)?;
    let mut mixer = Mixer::new(&scene, 0);
    assert!(peak(&mixer.chunk(120)?) > 0.03);
    // Alter only the ID3 metadata. The replacement is still a valid MP3.
    let mut replacement = std::fs::read(&next)?;
    assert!(replacement.starts_with(b"ID3"));
    let tag = replacement
        .windows(9)
        .position(|w| w == b"TestAudio")
        .unwrap();
    replacement[tag] = b'F';
    std::fs::write(&next, replacement)?;
    let err = mixer.chunk(120).err().context("Played a replacement MP3")?;
    assert!(err.to_string().contains("Ny låt"));
    assert!(Mixer::new(&scene, 120).chunk(100).is_err());
    Ok(())
}

/// Bounded streaming mix. Only simultaneously audible tracks need a decoder,
/// and a seek starts them at the original gain envelope's current point.
pub(crate) struct Mixer {
    tracks: Vec<Track>,
    next: usize,
    active: Vec<(usize, Reader)>,
    at: Ms,
}

impl Mixer {
    pub(crate) fn song(m: &Media, from: Ms) -> Self {
        Self::from_tracks(
            vec![Track {
                path: m.path.clone(),
                song: m.music_source(),
                at_ms: 0,
                in_ms: 0,
                out_ms: m.duration_ms,
                duration_ms: m.duration_ms,
                volume: 0.5,
                fade_in_ms: 0,
                fade_out_ms: 0,
            }],
            from,
        )
    }

    pub(crate) fn new(scene: &Scene, start: Ms) -> Self {
        Self::from_tracks(scene.0.edit.audio.clone(), start)
    }

    fn from_tracks(tracks: Vec<Track>, at: Ms) -> Self {
        Self {
            tracks,
            next: 0,
            active: vec![],
            at,
        }
    }

    pub(crate) fn chunk(&mut self, length: Ms) -> Result<Vec<f32>> {
        ensure!((1..=1000).contains(&length), "Invalid audio window");
        let end = self.at + length;
        let mut values = vec![0f32; length as usize * 96];
        let mut buffer = vec![];
        while self.next < self.tracks.len() && self.tracks[self.next].at_ms < end {
            let i = self.next;
            self.next += 1;
            let track = &self.tracks[i];
            if track.at_ms + track.duration_ms > self.at {
                ensure!(self.active.len() < 64, "Too many simultaneous audio tracks");
                self.active
                    .push((i, track.open((self.at - track.at_ms).max(0))?));
            }
        }
        for (i, reader) in &mut self.active {
            let track = &self.tracks[*i];
            let from = self.at.max(track.at_ms);
            let until = end.min(track.at_ms + track.duration_ms);
            let offset = (from - self.at) as usize * 96;
            let count = (until - from) as usize * 96;
            buffer.resize(count * 4, 0);
            reader.fill(&mut buffer)?;
            for (j, sample) in buffer.chunks_exact(4).enumerate() {
                let time = (from - track.at_ms) as f64 + (j / 2) as f64 / 48.;
                let gain = track.volume
                    * fade(time, track.duration_ms, track.fade_in_ms, track.fade_out_ms);
                values[offset + j] += f32::from_le_bytes(sample.try_into().unwrap()) * gain as f32;
            }
        }
        self.active.retain(|(i, _)| {
            let track = &self.tracks[*i];
            track.at_ms + track.duration_ms > end
        });
        self.at = end;
        Ok(values)
    }

    pub(super) fn write(
        &mut self,
        mut out: impl Write,
        duration: Ms,
        progress: &Progress,
        weight: Ms,
    ) -> Result<()> {
        let mut written = 0;
        let mut bytes = Vec::with_capacity(19200);
        while written < duration {
            progress.check()?;
            let length = 100.min(duration - written);
            bytes.clear();
            for v in self.chunk(length)? {
                bytes.extend(((v * 32768.).round() as i16).to_le_bytes());
            }
            out.write_all(&bytes)?;
            written += length;
            progress
                .permille
                .fetch_max((written * weight / duration) as u32, Ordering::Relaxed);
        }
        out.flush()?;
        Ok(())
    }
}

impl SpeechMix {
    pub fn write(&self, range: Range<Ms>, output: &Path, progress: &Progress) -> Result<()> {
        let tracks = self
            .audio
            .iter()
            .filter(|v| super::super::in_window(v, &range))
            .map(|v| serde_json::from_value(v.clone()))
            .collect::<serde_json::Result<Vec<Track>>>()?;
        let mut mixer = Mixer::from_tracks(tracks, range.start);
        formats::speech_wav(output, progress, |pipe| {
            mixer.write(pipe, range.end - range.start, progress, 0)?;
            Ok(0)
        })
    }
}
