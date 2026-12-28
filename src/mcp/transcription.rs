//! One in-memory transcript per client. Applying by ID needs no transcript
//! text in the conversation and never trusts a timeline supplied by the client.
use super::{Result, Server, Value, json};
use crate::{
    model::Ms,
    speech::{self, Job, State},
};
use anyhow::{Context, ensure};
use schemars::JsonSchema;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    project: PathBuf,
    revision: u64,
    language: Option<String>,
    from_ms: Option<Ms>,
    to_ms: Option<Ms>,
    include_music: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    transcription_id: u64,
    wait_ms: Option<u32>,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    project: PathBuf,
    revision: u64,
    transcription_id: u64,
    replace_existing: Option<bool>,
}

pub(super) struct Session {
    id: u64,
    project: PathBuf,
    job: Job,
}

impl Server {
    pub(super) fn transcribe(&mut self, args: Start) -> Result<Value> {
        ensure!(
            !self
                .transcription
                .as_mut()
                .is_some_and(|t| matches!(t.job.poll(0), State::Running)),
            "Wait for or cancel the current transcription first"
        );
        let project = self.path(&args.project, false)?;
        let snap = self.read(&args.project)?;
        ensure!(
            snap.revision == args.revision,
            "Project changed. Call get_project."
        );
        let range =
            args.from_ms.unwrap_or(0)..args.to_ms.unwrap_or_else(|| snap.project.duration());
        let existing = speech::existing(&snap.project, &range);
        let job = Job::start(
            snap,
            range.clone(),
            args.language.as_deref().unwrap_or("auto"),
            args.include_music.unwrap_or(false),
        )?;
        let id = self.next_job;
        self.next_job += 1;
        self.transcription = Some(Session { id, project, job });
        Ok(
            json!({"transcription_id":id, "revision":args.revision, "from_ms":range.start,
                  "to_ms":range.end, "existing_subtitles":existing, "status":"transcribing"}),
        )
    }

    fn transcription(&mut self, id: u64) -> Result<&mut Session> {
        self.transcription
            .as_mut()
            .filter(|s| s.id == id)
            .context("Unknown transcription")
    }

    pub(super) fn transcription_status(&mut self, args: Status, cancel: bool) -> Result<Value> {
        let wait = args.wait_ms.unwrap_or(0);
        let offset = args.offset.unwrap_or(0);
        let limit = args.limit.unwrap_or(0);
        ensure!(
            wait <= 20_000 && limit <= 100,
            "Use wait_ms 0–20000 and limit 0–100"
        );
        let session = self.transcription(args.transcription_id)?;
        let job = &mut session.job;
        if cancel && matches!(job.poll(0), State::Running) {
            job.cancel();
        }
        let mut info = json!({"transcription_id":session.id, "revision":job.revision});
        info["status"] = match job.poll(wait) {
            State::Running => {
                info["percent"] = json!(job.percent());
                json!("transcribing")
            }
            State::Cancelled => json!("cancelled"),
            State::Failed(error) => {
                info["message"] = json!(error);
                json!("failed")
            }
            State::Complete(transcript) => {
                let total = transcript.cues.len();
                ensure!(offset <= total, "Offset exceeds subtitle count");
                info["count"] = json!(total);
                info["languages"] = json!(transcript.languages);
                if limit > 0 {
                    let end = (offset + limit).min(total);
                    info["cues"] = json!(&transcript.cues[offset..end]);
                    info["next_offset"] = json!((end < total).then_some(end));
                }
                json!("complete")
            }
        };
        Ok(info)
    }

    pub(super) fn add_subtitles(&mut self, args: Apply) -> Result<Value> {
        let store = self.store(&args.project, false)?;
        let mut snap = self.read(&args.project)?;
        let session = self.transcription(args.transcription_id)?;
        ensure!(
            store.path == session.project,
            "Transcription belongs to another project"
        );
        ensure!(
            args.revision == snap.revision,
            "Project changed. Call get_project."
        );
        let before = snap.project.overlays.len();
        let removed = speech::existing(&snap.project, &session.job.range);
        let first = session
            .job
            .apply(&mut snap, args.replace_existing.unwrap_or(false))?;
        let removed = if first.is_some() { removed } else { 0 };
        let added = snap.project.overlays.len() + removed - before;
        let saved = store.save(args.revision, snap.project)?;
        Ok(json!({"revision":saved.revision, "added":added, "replaced":removed, "first_id":first}))
    }
}
