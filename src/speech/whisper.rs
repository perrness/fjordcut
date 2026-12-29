//! Only trusted, bundled programs and model files. The caller supplies a
//! spoken language and a time range, never command lines or filenames.
use super::captions;
use crate::{
    formats::wait_for_child,
    language::tr,
    media::{Activity, Progress, SpeechMix},
    model::{Ms, Project},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    env, fs,
    io::{BufRead, BufReader},
    ops::Range,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
};

const WINDOW: Ms = 300_000;
const LOOK_AHEAD: Ms = 10_000;

// Language codes from g_lang in the bundled whisper.cpp 1.9.6. Its CLI exits
// successfully without a JSON file for unknown codes. Reject those even when
// the audio selection is silent and the CLI will never run.
pub(super) fn language(code: &str) -> Result<String> {
    const CODES: &str = "auto en zh de es ru ko fr ja pt tr pl ca nl ar sv it id hi fi vi he uk el
        ms cs ro da hu ta no th ur hr bg lt la mi ml cy sk te fa lv bn sr az sl kn et mk br eu
        is hy ne mn bs kk sq sw gl mr pa si km sn yo so af oc ka be tg sd gu am yi lo uz fo ht
        ps tk nn mt sa lb my bo tl mg as tt haw ln ha ba jw su yue";
    let lower = code.to_ascii_lowercase();
    let code = match lower.as_str() {
        "nb" | "nb-no" | "no-no" => "no",
        other => other,
    };
    ensure!(
        CODES.split_ascii_whitespace().any(|known| known == code),
        tr(
            "Ukjent språk. Bruk auto eller en Whisper-kode som no for norsk.",
            "Unsupported language. Use auto or a Whisper code such as no for Norwegian."
        )
    );
    Ok(code.to_owned())
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn fc_has_metal() -> bool;
}

#[derive(Deserialize)]
struct Output {
    result: Detection,
    transcription: Vec<captions::Segment>,
}

#[derive(Deserialize)]
struct Detection {
    language: String,
}

pub(super) struct Engine {
    program: PathBuf,
    model: PathBuf,
    detector: PathBuf,
}

#[cfg(windows)]
fn recognizer() -> Result<PathBuf> {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2")
        && std::is_x86_feature_detected!("fma")
        && std::is_x86_feature_detected!("f16c")
        && std::is_x86_feature_detected!("sse4.2")
        && let Ok(fast) = crate::formats::helper("whisper-avx2.exe")
    {
        return Ok(fast);
    }
    crate::formats::helper("whisper-cli.exe")
}

// The MinGW build of whisper-cli gets narrow argv. Paths outside the
// current Windows code page would otherwise arrive with '?' in them.
// Each job runs one directory below these aliases, so even a Unicode
// user profile only needs ASCII arguments. Link once per transcription.
// A different volume or a read-only installation needs a private copy.
#[cfg(windows)]
fn model_argument(source: &std::path::Path, workspace: &std::path::Path) -> Result<PathBuf> {
    if source.as_os_str().as_encoded_bytes().is_ascii() {
        return Ok(source.to_owned());
    }
    let name = source.file_name().context("Missing model filename")?;
    let path = workspace.join(name);
    if source.metadata()?.permissions().readonly() || fs::hard_link(source, &path).is_err() {
        std::io::copy(
            &mut fs::File::open(source)?,
            &mut fs::File::create_new(path)?,
        )?;
    }
    Ok(std::path::Path::new("..").join(name))
}

impl Engine {
    pub fn locate() -> Result<Self> {
        let exe = env::current_exe()?;
        let folder = exe.parent().context("Missing executable directory")?;
        #[cfg(windows)]
        let (program, resources) = (recognizer()?, folder.join("Resources/Speech"));
        #[cfg(not(windows))]
        let parent = folder.parent().context("Missing application directory")?;
        #[cfg(not(windows))]
        let (program, resources) = if matches!(
            folder.file_name().and_then(|s| s.to_str()),
            Some("debug" | "release")
        ) {
            let dev = parent.join("fjord-speech");
            (dev.join("whisper-cli"), dev)
        } else {
            (folder.join("whisper-cli"), parent.join("Resources/Speech"))
        };
        let model = resources.join("ggml-large-v3-turbo-q5_0.bin");
        let detector = resources.join("ggml-silero-v6.2.0.bin");
        ensure!(
            [&program, &model, &detector]
                .iter()
                .all(|f| f.is_file() && !f.is_symlink()),
            tr(
                "Finner ikke Whisper. Installer hele Fjordcut-appen eller kjør scripts/build-speech.sh.",
                "Whisper is missing. Install the complete Fjordcut app or run scripts/build-speech.sh."
            )
        );
        Ok(Self {
            program,
            model,
            detector,
        })
    }

    pub fn run(
        &self,
        p: &Project,
        range: Range<Ms>,
        language: &str,
        progress: &Progress,
    ) -> Result<super::Transcript> {
        let _activity = Activity::analysis();
        let mut transcript = super::Transcript::default();
        let total = range.end - range.start;
        #[cfg(windows)]
        let gpu = false;
        #[cfg(not(windows))]
        let gpu = unsafe { fc_has_metal() };
        let mix = SpeechMix::new(p, range.clone(), progress)?;
        #[cfg(windows)]
        let workspace = tempfile::tempdir()?;
        #[cfg(windows)]
        let (model, detector) = (
            model_argument(&self.model, workspace.path())?,
            model_argument(&self.detector, workspace.path())?,
        );
        #[cfg(not(windows))]
        let (model, detector) = (&self.model, &self.detector);
        for group in &mix.groups {
            let mut start = group.start;
            while start < group.end {
                progress.check()?;
                let end = (start + WINDOW + LOOK_AHEAD).min(group.end);
                let until = if end == group.end {
                    end
                } else {
                    start + WINDOW
                };
                let mut builder = tempfile::Builder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(fs::Permissions::from_mode(0o700));
                }
                builder.prefix("fjordcut-");
                #[cfg(windows)]
                let temp = builder.tempdir_in(workspace.path())?;
                #[cfg(not(windows))]
                let temp = builder.tempdir()?;
                let wav = temp.path().join("audio.wav");
                // A later window may open a different recording minutes
                // after the initial check, especially in a long movie.
                p.check_music(start..end)?;
                mix.write(start..end, &wav, progress)?;
                progress.check()?;
                #[cfg(windows)]
                let mut cmd = crate::files::background(&self.program);
                #[cfg(not(windows))]
                let mut cmd = Command::new(&self.program);
                cmd.current_dir(temp.path())
                    .args([
                        "--no-prints",
                        "--print-progress",
                        "--output-json",
                        "--output-file",
                        "speech",
                    ])
                    .arg("--model")
                    .arg(model.as_os_str())
                    .arg("--vad")
                    .arg("--vad-model")
                    .arg(detector.as_os_str())
                    .args([
                        "--vad-speech-pad-ms",
                        "160",
                        "--vad-min-silence-duration-ms",
                        "500",
                        "--suppress-nst",
                        "--split-on-word",
                        "--max-len",
                    ])
                    .arg((captions::columns(p.aspect) * 3 / 2).to_string())
                    .args(["--language", language, "--file", "audio.wav"]);
                if !gpu {
                    cmd.arg("--no-gpu");
                }
                recognize(cmd, progress, |percent| {
                    let processed = start - range.start + (until - start) * percent / 100;
                    progress.permille.fetch_max(
                        ((processed * 1000 / total).min(999)) as u32,
                        Ordering::Relaxed,
                    );
                })?;
                let json = fs::read(temp.path().join("speech.json")).context(tr(
                    "Whisper ga ikke noe resultat.",
                    "Whisper returned no result.",
                ))?;
                let output: Output = serde_json::from_slice(&json)?;
                if !output.transcription.is_empty()
                    && !transcript.languages.contains(&output.result.language)
                {
                    transcript.languages.push(output.result.language);
                }
                start = captions::append(
                    &mut transcript.cues,
                    output.transcription,
                    start..end,
                    until,
                    p.aspect,
                );
            }
        }
        Ok(transcript)
    }
}

// Never forward recognizer output (including the conversation) to stdio.
// Drain diagnostics while waiting so a full pipe can't block cancellation.
fn recognize(mut cmd: Command, progress: &Progress, report: impl Fn(Ms) + Send) -> Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = child.stderr.take().unwrap();
    let status = thread::scope(|scope| {
        scope.spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some((_, value)) = line.split_once("progress = ")
                    && let Ok(percent) = value.trim().trim_end_matches('%').parse::<Ms>()
                {
                    report(percent.clamp(0, 100));
                }
            }
        });
        wait_for_child(child, progress)
    })?;
    progress.check()?;
    ensure!(
        status.success(),
        "{} ({status})",
        tr(
            "Whisper stoppet. Sjekk valgt språk og prøv igjen.",
            "Whisper stopped. Check the language code and try again."
        )
    );
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn recognizer_can_read_models_through_ascii_arguments() -> Result<()> {
        let install = tempfile::Builder::new().prefix("Ærlig 日本 ").tempdir()?;
        let source = install.path().join("model.bin");
        fs::write(&source, b"model")?;
        {
            let session = tempfile::Builder::new().prefix("用户 ").tempdir()?;
            let work = tempfile::tempdir_in(session.path())?;
            let alias = model_argument(&source, session.path())?;
            assert!(alias.as_os_str().as_encoded_bytes().is_ascii());
            assert_eq!(fs::read(work.path().join(alias))?, b"model");
            let plain = std::path::Path::new(r"C:\Apps\Fjordcut\model.bin");
            assert_eq!(model_argument(plain, session.path())?, plain);
        }
        assert_eq!(fs::read(source)?, b"model");
        Ok(())
    }
}
