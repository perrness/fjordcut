//! A user-triggered review is a short-lived, non-interactive process. Keep
//! the prompt out of argv. No shell, project cwd, client configuration from
//! the movie folder or parsing of terminal output as commands.
use super::Agent;
use crate::{
    language::{tr, translated},
    mcp::review::{self, Object, Round},
    media::Progress,
    model::Project,
    store::Store,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
#[cfg(unix)]
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const LIMIT: u64 = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(300);

// Deserialize directly into structs so duplicate status, answer or edit
// fields are rejected before a JSON map can overwrite an earlier value.
#[derive(Deserialize)]
struct ClaudeEvent {
    #[serde(rename = "type")]
    kind: String,
    subtype: Option<String>,
    is_error: Option<bool>,
    structured_output: Option<Object<Round>>,
}

impl Agent {
    /// Finder launches with a minimal PATH. Never search the movie directory.
    #[cfg(unix)]
    pub fn program(self) -> Option<PathBuf> {
        let home = PathBuf::from(env::var_os("HOME")?);
        let bin = match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        };
        let mut paths = vec![
            home.join(".local/bin").join(bin),
            Path::new("/opt/homebrew/bin").join(bin),
            Path::new("/usr/local/bin").join(bin),
            home.join(".npm-global/bin").join(bin),
        ];
        if self == Self::Codex {
            for apps in [PathBuf::from("/Applications"), home.join("Applications")] {
                paths.extend(
                    [
                        "Codex.app/Contents/Resources/codex",
                        "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
                    ]
                    .map(|name| apps.join(name)),
                );
            }
        } else {
            // Claude Desktop installs its local Code runtime after first use.
            // Only consider its fixed slots. Verify the publisher before use.
            let base = home.join("Library/Application Support/Claude/claude-code-fixed");
            for slot in ["a", "b"] {
                paths.push(base.join(slot).join("claude.app/Contents/MacOS/claude"));
            }
        }
        paths.into_iter().find(|p| {
            p.is_absolute()
                && p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }

    #[cfg(unix)]
    fn verify_desktop(self, program: &Path) -> Result<()> {
        if self == Self::Claude && program.ends_with("claude.app/Contents/MacOS/claude") {
            let error = tr(
                "Kunne ikke verifisere Claude Code. Oppdater Claude og prøv igjen.",
                "Could not verify Claude Code. Update Claude and try again.",
            );
            let check=Command::new("/usr/bin/codesign").args(["--verify","--strict",
                r#"-R=anchor apple generic and identifier "com.anthropic.claude-code" and certificate leaf[subject.OU] = "Q6L2SF6YDW""#])
                .arg(program).output().context(error)?;
            ensure!(check.status.success(), error);
        }
        Ok(())
    }

    fn command(self, program: &Path, dir: &Path, sheet: Option<&str>) -> Result<Command> {
        #[cfg(unix)]
        let mut cmd = Command::new(program);
        #[cfg(windows)]
        let mut cmd = crate::files::background(program);
        let mut paths = vec![program.parent().context("Client path")?.to_owned()];
        #[cfg(windows)]
        paths.push(crate::files::system_root()?.join("System32"));
        #[cfg(unix)]
        paths.extend(
            [
                "/usr/bin",
                "/bin",
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/usr/sbin",
            ]
            .map(PathBuf::from),
        );
        cmd.current_dir(dir).env("PATH", env::join_paths(paths)?);
        #[cfg(unix)]
        cmd.process_group(0);
        // Use the user's signed-in client. Do not pass a key accidentally
        // inherited from a developer shell to a paid API.
        for key in [
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
        ] {
            cmd.env_remove(key);
        }
        let schema = review::schema().to_string();
        match self {
            Agent::Codex => {
                fs::write(dir.join("reply.schema.json"), &schema)?;
                cmd.args([
                    "exec",
                    "--ephemeral",
                    "--ignore-user-config",
                    "--skip-git-repo-check",
                    "--sandbox",
                    "read-only",
                    "--web-search",
                    "disabled",
                    "--no-subagents",
                    "--no-read-memories",
                    "--disable",
                    "shell_tool",
                    "--disable",
                    "unified_exec",
                    "--disable",
                    "apps",
                    "--disable",
                    "plugins",
                    "--disable",
                    "computer_use",
                    "--disable",
                    "view_image",
                    "--disable",
                    "goals",
                    "--color",
                    "never",
                    "--output-schema",
                    "reply.schema.json",
                    "--output-last-message",
                    "reply.json",
                ]);
                if let Some(data) = sheet {
                    use base64::{Engine, engine::general_purpose::STANDARD};
                    let file = dir.join("feedback.jpg");
                    fs::write(&file, STANDARD.decode(data)?)?;
                    cmd.arg("--image").arg(file);
                }
                cmd.arg("-");
            }
            Agent::Claude => {
                cmd.args([
                    "--print",
                    "--restricted",
                    "--strict-mcp-config",
                    "--no-session-persistence",
                    "--tools",
                    "",
                    "--disable-slash-commands",
                    "--permission-mode",
                    "dontAsk",
                    "--json-schema",
                    &schema,
                ])
                .env("DISABLE_AUTOUPDATER", "1")
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
                if sheet.is_some() {
                    cmd.args([
                        "--input-format",
                        "stream-json",
                        "--output-format",
                        "stream-json",
                        "--verbose",
                    ]);
                } else {
                    cmd.args(["--output-format", "json"]);
                }
            }
        }
        Ok(cmd)
    }

    fn ask(
        self,
        program: &Path,
        prompt: &str,
        sheet: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Object<Round>> {
        #[cfg(unix)]
        self.verify_desktop(program)?;
        let dir = tempfile::tempdir()?;
        let mut command = self.command(program, dir.path(), sheet)?;
        let mut input = tempfile::tempfile_in(dir.path())?;
        if self == Self::Claude
            && let Some(image) = sheet
        {
            let request = serde_json::json!({"type":"user","message":{"role":"user","content":[
                {"type":"text","text":prompt},
                {"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":image}}
            ]}});
            serde_json::to_writer(&mut input, &request)?;
            input.write_all(b"\n")?;
        } else {
            input.write_all(prompt.as_bytes())?;
        }
        input.rewind()?;
        let out = tempfile::tempfile_in(dir.path())?;
        let err = tempfile::tempfile_in(dir.path())?;
        ensure!(!cancel.load(Ordering::Acquire), cancelled());
        let mut child = Running(
            command
                .stdin(input)
                .stdout(out.try_clone()?)
                .stderr(err.try_clone()?)
                .spawn()
                .context(tr(
                    "Kunne ikke starte klienten",
                    "Could not launch the client",
                ))?,
            #[cfg(windows)]
            None,
        );
        #[cfg(windows)]
        {
            child.1 = Some(super::windows::job(&child.0)?);
        }
        let start = Instant::now();
        let status = loop {
            ensure!(!cancel.load(Ordering::Acquire), cancelled());
            if let Some(status) = child.0.try_wait()? {
                break status;
            }
            ensure!(
                start.elapsed() < TIMEOUT,
                tr("Agenten brukte for lang tid", "The agent timed out")
            );
            ensure!(
                out.metadata()?.len() <= LIMIT && err.metadata()?.len() <= LIMIT,
                bad_output()
            );
            thread::sleep(Duration::from_millis(60));
        };
        ensure!(!cancel.load(Ordering::Acquire), cancelled());
        if !status.success() {
            return Err(failure(self, &contents(err)?, &contents(out)?));
        }
        let bytes = match self {
            Self::Codex => {
                contents(File::open(dir.path().join("reply.json")).context(bad_output())?)?
            }
            Self::Claude => contents(out)?,
        };
        let malformed = |_| anyhow::anyhow!(bad_output());
        if self == Self::Codex {
            return serde_json::from_slice(&bytes).map_err(malformed);
        }
        let Object(value): Object<ClaudeEvent> = if sheet.is_some() {
            // Require exactly one result as the last complete stream event.
            let mut result = None;
            for event in
                serde_json::Deserializer::from_slice(&bytes).into_iter::<Object<ClaudeEvent>>()
            {
                let event = event.map_err(malformed)?;
                ensure!(result.is_none(), bad_output());
                if event.0.kind == "result" {
                    result = Some(event);
                }
            }
            result.context(bad_output())?
        } else {
            serde_json::from_slice(&bytes).map_err(malformed)?
        };
        if value.kind != "result"
            || value.is_error != Some(false)
            || value.subtype.as_deref() != Some("success")
        {
            return Err(failure(self, &[], &bytes));
        }
        value.structured_output.context(bad_output())
    }
}

fn contents(mut file: File) -> Result<Vec<u8>> {
    file.rewind()?;
    let mut body = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut body)?;
    ensure!(body.len() as u64 <= LIMIT, bad_output());
    Ok(body)
}
fn bad_output() -> &'static str {
    tr(
        "Klienten ga ikke et gyldig svar. Prøv på nytt.",
        "The client returned an invalid response. Please retry.",
    )
}
fn cancelled() -> &'static str {
    tr("Avbrutt", "Cancelled")
}

// Never render process logs, which can include tokens and private paths.
fn failure(agent: Agent, stderr: &[u8], stdout: &[u8]) -> anyhow::Error {
    let message = format!(
        "{} {}",
        String::from_utf8_lossy(stderr),
        String::from_utf8_lossy(stdout)
    )
    .to_lowercase();
    let name = agent.name();
    let reason = if ["rate limit", "usage limit", "quota", "credit balance"]
        .iter()
        .any(|s| message.contains(s))
    {
        tr(
            "Sjekk bruksgrensen i klienten.",
            "Check your client's usage limit.",
        )
    } else if [
        "unknown option",
        "unexpected argument",
        "unknown feature",
        "unrecognized",
    ]
    .iter()
    .any(|s| message.contains(s))
    {
        tr(
            "Oppdater klienten og prøv på nytt.",
            "Update your client and try again.",
        )
    } else {
        tr(
            "Sjekk at den lokale klienten er oppdatert, på nett og innlogget.",
            "Check that the local client is up to date, online and signed in.",
        )
    };
    anyhow::anyhow!(translated!(
        "{name} kunne ikke fullføre. {reason}",
        "{name} could not finish. {reason}"
    ))
}

/// The child owns its process group so cancelling a Node launcher also
/// stops the CLI it started. An unreaped child still owns its PID.
struct Running(
    Child,
    #[cfg(windows)] Option<std::os::windows::io::OwnedHandle>,
);
impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

// AVFoundation can block while opening a scene or decoding a frame. Only
// this read-only task may outlive cancellation. It has an immutable snapshot
// and no access to the agent, project store or UI. FFmpeg conversions also
// observe the stop flag and terminate their child before cleaning up.
fn contact_sheet(
    project: Arc<Project>,
    root: PathBuf,
    rows: Vec<serde_json::Value>,
    cancel: &AtomicBool,
) -> Result<Option<String>> {
    let progress = Arc::new(Progress::default());
    let signal = progress.clone();
    let started = Instant::now();
    let worker = thread::Builder::new()
        .name("feedback-frames".into())
        .spawn(move || review::sheet(&project, &root, &rows, &signal))?;
    while !worker.is_finished() {
        if cancel.load(Ordering::Acquire) || started.elapsed() >= TIMEOUT {
            progress.cancelled.store(true, Ordering::Release);
            ensure!(!cancel.load(Ordering::Acquire), cancelled());
            anyhow::bail!(tr(
                "Bildearket tok for lang tid",
                "Preparing the contact sheet timed out"
            ));
        }
        thread::sleep(Duration::from_millis(40));
    }
    ensure!(!cancel.load(Ordering::Acquire), cancelled());
    worker.join().map_err(|_| {
        anyhow::anyhow!(tr(
            "Kunne ikke lage bildearket",
            "Could not prepare the contact sheet"
        ))
    })?
}

pub(crate) struct Proposal {
    pub before: Project,
    pub after: Project,
}

pub(crate) struct Run {
    pub agent: Agent,
    pub revision: u64,
    pub inode: u64,
    stop: Arc<AtomicBool>,
    progress: Arc<AtomicUsize>,
    worker: Option<JoinHandle<Result<Proposal>>>,
}

impl Run {
    pub fn start(
        agent: Agent,
        store: Store,
        project: Project,
        revision: u64,
        inode: u64,
        frame_root: Option<PathBuf>,
    ) -> Result<Self> {
        let name = agent.name();
        let program = agent.program().with_context(|| {
            translated!(
                "Fant ikke {name} på denne maskinen.",
                "Could not find {name} on this computer."
            )
        })?;
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicUsize::new(0));
        let cancel = stop.clone();
        let signal = progress.clone();
        let worker = thread::Builder::new()
            .name("feedback".into())
            .spawn(move || {
                let project = Arc::new(project);
                let after = review::draft(&project, |rows, page, total| {
                    signal.store((page << 32) | total, Ordering::Release);
                    ensure!(!cancel.load(Ordering::Acquire), cancelled());
                    let sheet = if let Some(root) = &frame_root {
                        contact_sheet(project.clone(), root.clone(), rows.to_vec(), &cancel)?
                    } else {
                        None
                    };
                    // A restore can keep the same inode and revision. Do not
                    // spend another request on an obsolete page.
                    let current = store.load()?;
                    ensure!(
                        current.revision == revision
                            && current.inode == inode
                            && current.project == *project,
                        tr(
                            "Prosjektet er endret. Sjekk kommentarene før du prøver igjen.",
                            "The project changed. Check the comments before trying again."
                        )
                    );
                    ensure!(!cancel.load(Ordering::Acquire), cancelled());
                    let prompt = review::prompt(rows, sheet.is_some());
                    agent.ask(&program, &prompt, sheet.as_deref(), &cancel)
                })?;
                Ok(Proposal {
                    before: Arc::unwrap_or_clone(project),
                    after,
                })
            })?;
        Ok(Self {
            agent,
            revision,
            inode,
            stop,
            progress,
            worker: Some(worker),
        })
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn progress(&self) -> (usize, usize) {
        let v = self.progress.load(Ordering::Acquire);
        (v >> 32, v & 0xffff_ffff)
    }
    pub fn result(&mut self) -> Option<Result<Proposal>> {
        self.worker.as_ref()?.is_finished().then(|| {
            self.worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!(bad_output())))
        })
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
