//! Select a point in a real source frame, analyze locally, then explicitly
//! commit the completed draft. Nothing is written by a background job.
use super::{Result, Server, Value, json, tools::text};
use crate::{
    model::{Id, Ms, Project},
    store::Snapshot,
    tracking::{Input, Job, State, Target},
};
use anyhow::{Context, ensure};
use schemars::JsonSchema;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    project: PathBuf,
    revision: u64,
    /// Main video clip ID.
    id: Id,
    /// Timeline time within this clip. Defaults to its start.
    at_ms: Option<Ms>,
    /// Point in the upright source, normalized [x,y] from top left. Omit to inspect the original.
    subject: Option<[f64; 2]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    tracking_id: u64,
    wait_ms: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    project: PathBuf,
    revision: u64,
    tracking_id: u64,
}

pub(super) struct Session {
    id: u64,
    project: PathBuf,
    job: Job,
}

pub(super) struct Inspected {
    input: Input,
    times: BTreeSet<Ms>,
}

impl Server {
    pub(super) fn track_subject(&mut self, args: Start) -> Result<Vec<Value>> {
        let snap = self.read(&args.project)?;
        ensure!(
            snap.revision == args.revision,
            "Project changed. Call get_project."
        );
        let project = self.store(&args.project, false)?.path;
        let target = Target::new(&snap, args.id, args.at_ms)?;
        let key = (project.clone(), args.id, args.revision);
        let mut info = json!({"id":args.id, "revision":snap.revision, "at_ms":target.at_ms,
                              "source_ms":target.source_ms, "media":target.clip.media});
        let Some(point) = args.subject else {
            let image = target.frame()?;
            // An agent can compare several frames before choosing one.
            // A replacement invalidates all earlier images of this shot.
            let shown = self
                .inspected_subjects
                .entry(key)
                .or_insert_with(|| Inspected {
                    input: target.input,
                    times: BTreeSet::new(),
                });
            if shown.input != target.input {
                shown.input = target.input;
                shown.times.clear();
            }
            shown.times.insert(target.at_ms);
            info["status"] = json!("select_subject");
            return Ok(vec![
                text(info),
                json!({"type":"image","mimeType":"image/jpeg","data":image}),
            ]);
        };
        ensure!(
            !self
                .tracking
                .as_mut()
                .is_some_and(|s| matches!(s.job.poll(0), State::Running)),
            "Wait for or cancel the current track first"
        );
        // Coordinates from the original frame must not silently transfer
        // to another recording or a same-revision project replacement.
        if let Some(shown) = self.inspected_subjects.get(&key) {
            ensure!(
                shown.input == target.input && shown.times.contains(&target.at_ms),
                "Inspect this frame again with track_subject at the same at_ms without subject."
            );
        }
        let job = Job::start(target, point)?;
        let id = self.next_job;
        self.next_job += 1;
        self.tracking = Some(Session { id, project, job });
        info["tracking_id"] = json!(id);
        info["status"] = json!("tracking");
        Ok(vec![text(info)])
    }

    fn tracking(&mut self, id: u64) -> Result<&mut Session> {
        self.tracking
            .as_mut()
            .filter(|t| t.id == id)
            .context("Unknown subject track")
    }

    pub(super) fn tracking_status(&mut self, args: Status, cancel: bool) -> Result<Value> {
        let wait = args.wait_ms.unwrap_or_default();
        ensure!(wait <= 20_000, "Use wait_ms 0–20000");
        let job = &mut self.tracking(args.tracking_id)?.job;
        if cancel && matches!(job.poll(0), State::Running) {
            job.cancel();
        }
        let mut info = json!({"tracking_id":args.tracking_id, "revision":job.target.input.revision, "id":job.target.clip.id});
        info["status"] = match job.poll(wait) {
            State::Running => {
                info["percent"] = json!(job.percent());
                json!("tracking")
            }
            State::Cancelled => json!("cancelled"),
            State::Failed(message) => {
                info["message"] = json!(message);
                json!("failed")
            }
            State::Complete(track) => {
                info["samples"] = json!(track.samples);
                info["tracking_points"] = json!(track.points.len());
                info["missed_samples"] = json!(track.missed);
                info["first_missed_source_ms"] = json!(track.first_miss_ms);
                info["first_missed_at_ms"] = json!(track.first_missed_at_ms);
                json!("complete")
            }
        };
        Ok(info)
    }

    pub(super) fn tracked_project(
        &mut self,
        path: &Path,
        snap: &Snapshot,
        id: u64,
    ) -> Result<(Id, Project)> {
        let session = self.tracking(id)?;
        ensure!(
            path == session.project,
            "Tracking belongs to another project"
        );
        Ok((session.job.target.clip.id, session.job.apply(snap)?))
    }

    pub(super) fn apply_tracking(&mut self, args: Apply) -> Result<Value> {
        let store = self.store(&args.project, false)?;
        let snap = self.read(&args.project)?;
        ensure!(
            args.revision == snap.revision,
            "Project changed. Call get_project."
        );
        let (id, next) = self.tracked_project(&store.path, &snap, args.tracking_id)?;
        let saved = store.save_from(snap.revision, Some(&snap.project), next)?;
        Ok(
            json!({"revision":saved.revision, "id":id, "duration_ms":saved.project.duration(),
                  "changed":saved.revision != snap.revision}),
        )
    }
}
