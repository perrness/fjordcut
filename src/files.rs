//! File identities change when a project is atomically replaced. Every
//! observer (store, editor and MCP) needs to compare the same identity.
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

pub(crate) fn canonical(path: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        dunce::canonicalize(path)
    }
    #[cfg(not(windows))]
    {
        path.canonicalize()
    }
}

pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

pub(crate) fn regular(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    Ok(file)
}

pub(crate) fn identity(file: &File) -> io::Result<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(file.metadata()?.ino())
    }
    #[cfg(windows)]
    {
        let info = handle_info(file)?;
        Ok((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
    }
}

#[cfg(windows)]
pub(crate) fn handle_info(
    file: &File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file owns the handle for the duration of the synchronous call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

pub(crate) fn identity_at(path: &Path) -> io::Result<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(path.metadata()?.ino())
    }
    #[cfg(windows)]
    {
        identity(&File::open(path)?)
    }
}

#[cfg(windows)]
pub(crate) fn background(exe: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut command = std::process::Command::new(exe);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(windows)]
pub(crate) fn system_root() -> io::Result<PathBuf> {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Missing SystemRoot"))
}

#[cfg(windows)]
pub(crate) fn system_exe(name: &str) -> io::Result<PathBuf> {
    Ok(system_root()?.join("System32").join(name))
}

#[cfg(windows)]
pub(crate) fn subtitle_font() -> io::Result<Vec<u8>> {
    let mut path = std::env::current_exe()?;
    path.pop();
    fs::read(path.join("Resources/Fonts/NotoSansCJKsc-Regular.otf"))
}

// A Mac project can be opened for relinking. Never send "/Volumes/..." to
// Win32, where the name would otherwise be looked up on the current drive.
#[cfg(windows)]
pub(crate) fn mac_reference(path: &Path) -> bool {
    path.to_str().is_some_and(|name| {
        name.strip_prefix('/').is_some_and(|tail| {
            !tail.contains(['\\', ':'])
                && tail.split('/').all(|part| !matches!(part, "" | "." | ".."))
        })
    })
}

#[cfg(windows)]
pub(crate) fn local_source(path: &Path) -> io::Result<()> {
    if path.has_root() && !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            crate::language::tr(
                "Koble prosjektet til de lokale mediefilene.",
                "Relink this project to your local media.",
            ),
        ));
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn unix_paths_are_only_for_relinking() {
        let original = Path::new("/Volumes/Film/Fossen.mov");
        assert!(mac_reference(original));
        assert!(local_source(original).is_err());
        assert!(local_source(Path::new(r"\Volumes\Film\Fossen.mov")).is_err());
        assert!(local_source(Path::new(r"D:\Film\Fossen.mov")).is_ok());
        for name in [
            "Fossen.mov",
            "/../Fossen.mov",
            "//host/share/Fossen.mov",
            "/film/file:stream",
        ] {
            assert!(!mac_reference(Path::new(name)));
        }
    }
}
