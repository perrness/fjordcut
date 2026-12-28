//! Windows review clients are native executables in fixed installation
//! directories. Do not search the project, run a shell or evaluate a shim.
use super::Agent;
use std::{
    env, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    process::Child,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

impl Agent {
    pub fn program(self) -> Option<PathBuf> {
        let home = env::home_dir()?;
        let name = match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        };
        let bin = format!("{name}.exe");
        let mut paths = vec![home.join(".local/bin").join(&bin)];
        if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            paths.push(local.join("Programs").join(name).join(&bin));
        }
        if self == Self::Codex
            && let Some(roaming) = env::var_os("APPDATA").map(PathBuf::from)
        {
            let package = roaming.join("npm/node_modules/@openai/codex");
            let native = "vendor/x86_64-pc-windows-msvc/codex/codex.exe";
            paths.push(
                package
                    .join("node_modules/@openai/codex-win32-x64")
                    .join(native),
            );
            paths.push(package.join(native));
        }
        paths.into_iter().find(|p| p.is_absolute() && p.is_file())
    }
}

/// Closing the editor's last handle also stops any helpers still in the job.
pub(super) fn job(child: &Child) -> io::Result<OwnedHandle> {
    // The unnamed job has a non-inheritable handle owned by this review.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // The job and child both stay alive throughout these synchronous calls.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) == 0
    } {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files;

    #[test]
    fn closing_review_job_stops_the_client() -> io::Result<()> {
        use std::{process::Stdio, time::Duration};
        let mut child = files::background(&files::system_exe("cmd.exe")?)
            .args(["/d", "/c", "set /p waiting="])
            .stdin(Stdio::piped())
            .spawn()?;
        let job = job(&child)?;
        assert!(child.try_wait()?.is_none());
        drop(job);
        for _ in 0..100 {
            if child.try_wait()?.is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("Client still running after the review was cancelled");
    }
}
