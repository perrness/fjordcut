//! A bounded audio check. Reading an excerpt never adds to project history.
//! The normal response is text only so a client can compare several mixes.
use super::{Server, tools::text};
use crate::{media::Scene, model::Ms, music::Song};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    project: PathBuf,
    song: Option<Song>,
    from_ms: Option<Ms>,
    length_ms: Option<Ms>,
    audio: Option<bool>,
}

fn wav(pcm: &[u8]) -> String {
    let n = pcm.len() as u32;
    let mut buffer = Vec::with_capacity(44 + pcm.len());
    buffer.extend_from_slice(b"RIFF");
    buffer.extend_from_slice(&(36 + n).to_le_bytes());
    buffer.extend_from_slice(b"WAVEfmt ");
    for number in [16u32, 0x0002_0001, 48000, 192000, 0x0010_0004] {
        buffer.extend_from_slice(&number.to_le_bytes());
    }
    buffer.extend_from_slice(b"data");
    buffer.extend_from_slice(&n.to_le_bytes());
    buffer.extend_from_slice(pcm);
    STANDARD.encode(buffer)
}

fn db(x: f64) -> Option<f64> {
    (x > 0.).then(|| (200. * (x / 32768.).log10()).round() / 10.)
}

impl Args {
    pub(super) fn run(self, server: &Server) -> Result<Vec<Value>> {
        let mut snap = server.read(&self.project)?;
        let p = &mut snap.project;
        let mut default_start = 0;
        let placement = if let Some(song) = self.song {
            let id = song.apply(p)?;
            p.validate()?;
            let sound = p.sounds.iter().find(|s| s.id == id).expect("applied song");
            default_start = sound.at_ms;
            Some(json!({"at_ms":sound.at_ms,"duration_ms":sound.duration(),"volume":sound.volume}))
        } else {
            None
        };
        let start = self.from_ms.unwrap_or(default_start);
        ensure!(
            (0..p.duration()).contains(&start),
            "from_ms must be inside the movie"
        );
        let requested = self.length_ms.unwrap_or(3000);
        ensure!((1..=5000).contains(&requested), "Use a length_ms of 1–5000");
        let length = requested.min(p.duration() - start);
        p.check_music(start..start + length)?;
        let pcm = Scene::listen(p, start, length)?;
        let mut peak = 0u16;
        let mut power = 0.;
        let mut full = 0;
        for sample in pcm.chunks_exact(2) {
            let value = i16::from_le_bytes([sample[0], sample[1]]).unsigned_abs();
            peak = peak.max(value);
            power += f64::from(value).powi(2);
            full += usize::from(value >= 32767);
        }
        let mut info = json!({"revision":snap.revision,"from_ms":start,"length_ms":length,
            "peak_dbfs":db(f64::from(peak)), "rms_dbfs":db((power/(pcm.len()/2) as f64).sqrt()), "full_scale_samples":full});
        if let Some(placement) = placement {
            info["trial"] = placement;
        }
        let mut parts = vec![text(info)];
        if self.audio.unwrap_or(false) {
            parts.push(json!({"type":"audio","mimeType":"audio/wav","data":wav(&pcm)}));
        }
        Ok(parts)
    }
}
