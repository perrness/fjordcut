//! Local speech recognition for the editor and the MCP server. A job only
//! produces a draft. Applying it rechecks the original project revision.
mod captions;
mod whisper;

use crate::{
    formats::source_key,
    language::tr,
    media::Progress,
    model::{Id, Ms, Project},
    store::Snapshot,
};
use anyhow::{Result, bail, ensure};
use captions::Cue;
pub(crate) use captions::existing;
use std::{
    collections::HashSet,
    ops::Range,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Transcript {
    pub languages: Vec<String>,
    pub cues: Vec<Cue>,
}

pub(crate) enum State {
    Running,
    Complete(Transcript),
    Cancelled,
    Failed(String),
}

pub(crate) struct Job {
    pub revision: u64,
    pub range: Range<Ms>,
    inode: u64,
    recordings: Vec<(Id, u64)>,
    progress: Arc<Progress>,
    state: State,
    receive: Receiver<Result<Transcript>>,
    worker: Option<JoinHandle<()>>,
}

fn dialogue(p: &mut Project, include_music: bool) {
    // Camera audio and audible video layers follow their edits. Drop graphics
    // and titles before preparing the mix, and leave the actual film intact.
    let hidden: HashSet<_> = p.layers.iter().filter(|l| l.hidden).map(|l| l.id).collect();
    p.overlays
        .retain(|o| o.grade.is_some() && o.volume > 0. && !hidden.contains(&o.layer_id));
    p.sounds.retain(|s| {
        s.volume > 0. && (include_music || p.media.iter().any(|m| m.id == s.media && !m.music))
    });
}

fn recordings(p: &Project, range: &Range<Ms>) -> Result<Vec<(Id, u64)>> {
    let mut ids = HashSet::new();
    let mut include = |id, at, duration| {
        if at < range.end && at + duration > range.start {
            ids.insert(id);
        }
    };
    let mut at = 0;
    for c in &p.clips {
        if c.volume > 0. {
            include(c.media, at, c.duration());
        }
        at += c.duration();
    }
    for s in &p.sounds {
        include(s.media, s.at_ms, s.duration());
    }
    for o in &p.overlays {
        if let Some(id) = o.media {
            include(id, o.at_ms, o.duration_ms);
        }
    }
    p.media
        .iter()
        .filter(|m| m.has_audio && ids.contains(&m.id))
        .map(|m| Ok((m.id, source_key(&m.path)?)))
        .collect()
}

impl Job {
    pub fn start(
        snap: Snapshot,
        range: Range<Ms>,
        language: &str,
        include_music: bool,
    ) -> Result<Self> {
        let mut p = snap.project;
        ensure!(
            range.start >= 0 && !range.is_empty() && range.end <= p.duration(),
            tr(
                "Velg et tidsrom i filmen.",
                "Choose a range inside the movie."
            )
        );
        let language = whisper::language(language)?;
        dialogue(&mut p, include_music);
        p.check_music(range.clone())?;
        let recordings = recordings(&p, &range)?;
        let engine = whisper::Engine::locate()?;
        let progress = Arc::new(Progress::default());
        let work = progress.clone();
        let window = range.clone();
        let (send, receive) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("whisper".into())
            .spawn(move || {
                let _ = send.send(engine.run(&p, window, &language, &work));
            })?;
        Ok(Self {
            revision: snap.revision,
            inode: snap.inode,
            recordings,
            range,
            progress,
            state: State::Running,
            receive,
            worker: Some(worker),
        })
    }

    pub fn cancel(&self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn percent(&self) -> u32 {
        self.progress.permille.load(Ordering::Relaxed) / 10
    }

    pub fn poll(&mut self, wait_ms: u32) -> &State {
        if matches!(self.state, State::Running) {
            self.state = match self
                .receive
                .recv_timeout(Duration::from_millis(wait_ms.into()))
            {
                Err(RecvTimeoutError::Timeout) => State::Running,
                _ if self.progress.cancelled.load(Ordering::Relaxed) => State::Cancelled,
                Ok(Ok(transcript)) => State::Complete(transcript),
                Ok(Err(e)) => State::Failed(format!("{e:#}")),
                Err(_) => State::Failed(
                    tr("Whisper stoppet uventet.", "Whisper stopped unexpectedly.").into(),
                ),
            };
        }
        &self.state
    }

    pub fn apply(&mut self, snap: &mut Snapshot, replace: bool) -> Result<Option<Id>> {
        ensure!(
            snap.revision == self.revision && snap.inode == self.inode,
            tr(
                "Prosjektet er endret. Transkriber på nytt.",
                "Project changed. Run transcribe_timeline again."
            )
        );
        for &(id, original) in &self.recordings {
            ensure!(
                source_key(&snap.project.media(id)?.path)? == original,
                tr(
                    "En opptaksfil er endret. Transkriber på nytt.",
                    "A recording changed. Run transcribe_timeline again."
                )
            );
        }
        self.poll(0);
        let State::Complete(transcript) = &self.state else {
            bail!(tr(
                "Ingen ferdig transkribering.",
                "No completed transcription."
            ));
        };
        captions::add(&mut snap.project, &transcript.cues, &self.range, replace)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        // A clean disconnect must also reap the helper and remove its audio.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
