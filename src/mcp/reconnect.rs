//! Relink without opening a missing or out-of-root original. This is the
//! one diagnostic call that can inspect an otherwise unavailable project.
use super::{Context, PathBuf, Result, Server, Value, ensure, json};
use crate::{model::*, relink};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Link {
    media: Id,
    path: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Relink {
    project: PathBuf,
    revision: Option<u64>,
    links: Option<Vec<Link>>,
    folder: Option<PathBuf>,
    dry_run: Option<bool>,
    offset: Option<usize>,
}

impl Server {
    pub(super) fn reconnect(&self, args: Relink) -> Result<Value> {
        let store = self.store(&args.project, false)?;
        let snap = store.load()?;
        let mut p = snap.project;
        let missing = |m: &&Media| {
            // Use only information from the project for old paths. Resolve
            // a path solely through the same root check as normal imports.
            !m.path
                .strip_prefix(&self.root)
                .ok()
                .and_then(|r| self.path(r, false).ok())
                .is_some_and(|path| path == m.path && relink::available(m))
        };
        let offline = p.media.iter().filter(missing).collect::<Vec<_>>();
        let n = offline.len();
        if args.links.is_none() && args.folder.is_none() {
            let start = args.offset.unwrap_or_default();
            ensure!(start <= n, "Invalid offset");
            let end = (start + 50).min(n);
            let items = offline[start..end]
                .iter()
                .map(|m| json!({"id":m.id,"name":m.name(),"kind":m.kind}))
                .collect::<Vec<_>>();
            return Ok(
                json!({"revision":snap.revision,"missing":n,"items":items,"next_offset":(end<n).then_some(end)}),
            );
        }
        ensure!(
            args.revision == Some(snap.revision),
            "Supply revision {} from relink_media",
            snap.revision
        );
        ensure!(
            args.offset.is_none() && !(args.links.is_some() && args.folder.is_some()),
            "Choose links or folder without offset"
        );
        let matches = if let Some(links) = args.links {
            ensure!((1..=200).contains(&links.len()), "Choose 1–200 links");
            let mut plan = vec![];
            for entry in links {
                let path = self.path(&entry.path, false)?;
                plan.push(relink::Match::probe(p.media(entry.media)?, &path)?);
            }
            plan
        } else {
            let dir = self.path(&args.folder.context("Select a folder")?, false)?;
            relink::folder(&offline, &dir, |file| {
                self.path(file.strip_prefix(&self.root)?, false)
            })?
        };
        relink::apply(&mut p, &matches)?;
        let dry_run = args.dry_run.unwrap_or(false);
        let count = p.media.iter().filter(missing).count();
        for m in &matches {
            let path = self.path(m.after.path.strip_prefix(&self.root)?, false)?;
            ensure!(
                path == m.after.path && path.is_file(),
                "Source changed while reconnecting"
            );
        }
        let revision = if dry_run {
            snap.revision
        } else {
            store.save(snap.revision, p)?.revision
        };
        Ok(
            json!({"revision":revision,"matched":matches.len(),"missing":count,"dry_run":dry_run,
            "media_ids":matches.iter().take(50).map(|m|m.before.id).collect::<Vec<_>>()}),
        )
    }
}
