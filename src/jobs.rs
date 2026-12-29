//! Nonblocking exports. Each job renders a frozen project revision.
use crate::language::tr;
use crate::{
    media::{self, Exported, Progress},
    model::*,
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, atomic::Ordering},
    thread,
};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum Status {
    Rendering { percent: f64 },
    Complete { file: Exported },
    Cancelled,
    Failed { message: String },
}

pub struct Job {
    pub(crate) music_credits: Option<String>,
    progress: Arc<Progress>,
    result: Arc<Mutex<Option<Status>>>,
    done: Arc<Condvar>,
}

impl Job {
    pub fn start(
        p: Project,
        resolution: Resolution,
        codec: Codec,
        quality: Quality,
        output: PathBuf,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !p.clips.is_empty(),
            tr("Tidslinjen er tom", "The timeline is empty")
        );
        media::validate_output(codec, quality, &output)?;
        p.check_export_music(codec)?;
        let progress = Arc::new(Progress::default());
        let result = Arc::new(Mutex::new(None));
        let done = Arc::new(Condvar::new());
        let job = Self {
            music_credits: p.music_credits(codec),
            done: done.clone(),
            progress: progress.clone(),
            result: result.clone(),
        };
        thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let export = std::panic::catch_unwind(|| {
                    media::export_with_quality(&p, resolution, codec, quality, &output, &progress)
                });
                *result.lock().unwrap() = Some(match export {
                    Ok(Ok(file)) => Status::Complete { file },
                    _ if progress.cancelled.load(Ordering::Relaxed) => Status::Cancelled,
                    Ok(Err(err)) => Status::Failed {
                        message: format!("{err:#}"),
                    },
                    Err(_) => Status::Failed {
                        message: tr("Eksporten stoppet uventet", "Export stopped unexpectedly")
                            .into(),
                    },
                });
                done.notify_all();
            })?;
        Ok(job)
    }

    pub fn cancel(&self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn status(&self) -> Status {
        self.result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Status::Rendering {
                percent: self.progress.permille.load(Ordering::Relaxed) as f64 / 10.,
            })
    }

    pub fn wait_for_status(&self, ms: u32, cancel: bool) -> anyhow::Result<Status> {
        anyhow::ensure!(ms <= 20000, "wait_ms must be 0–20000");
        if cancel {
            self.cancel();
        }
        if ms > 0 {
            drop(
                self.done
                    .wait_timeout_while(
                        self.result.lock().unwrap(),
                        std::time::Duration::from_millis(ms as u64),
                        |s| s.is_none(),
                    )
                    .unwrap(),
            );
        }
        Ok(self.status())
    }

    pub fn running(&self) -> bool {
        self.result.lock().unwrap().is_none()
    }
}
