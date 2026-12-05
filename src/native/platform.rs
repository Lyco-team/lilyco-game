use std::{
    fs::{self, DirBuilder, OpenOptions},
    io,
    path::Path,
    process::Child,
};

#[cfg(unix)]
use std::process::Command;

use super::engine::Failure;

pub fn private_directory(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

pub fn check_private(metadata: &fs::Metadata) -> Result<(), Failure> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(Failure::Config(
                "the session directory must be private (0700)",
            ));
        }
    }
    #[cfg(windows)]
    let _ = metadata;
    Ok(())
}

pub fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0x7); // Read, write and delete sharing for the bridge's atomic replacements.
    }
    options
}

pub fn runtime_path(path: &Path) -> Result<String, Failure> {
    let text = path
        .to_str()
        .ok_or(Failure::Config("mkxp-z paths must be UTF-8"))?;
    #[cfg(windows)]
    {
        if let Some(network) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(format!("//{}", network.replace('\\', "/")));
        }
        let text = text.strip_prefix(r"\\?\").unwrap_or(text);
        Ok(text.replace('\\', "/"))
    }
    #[cfg(not(windows))]
    Ok(text.to_owned())
}

pub fn native_signature(bytes: [u8; 4]) -> bool {
    if cfg!(windows) {
        bytes.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        matches!(
            u32::from_be_bytes(bytes),
            0xfeedfacf | 0xcffaedfe | 0xcafebabe | 0xbebafeca | 0xcafebabf | 0xbfbafeca
        )
    } else {
        bytes == *b"\x7fELF"
    }
}

/// Whether `pid` is an engine this session installed, whatever engine that is.
///
/// The lock file is the primary signal; this is the fallback for a session left
/// behind by a build that did not hold one. Both checks are needed: a native
/// executable lives in the session directory, while an interpreted engine (a
/// shell script, a launcher) has its interpreter elsewhere but always runs with
/// the session as its working directory, because that is how it is spawned.
pub fn legacy_process(session: &Path, pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let session = match fs::canonicalize(session) {
            Ok(session) => session,
            Err(_) => return false,
        };
        let executable = fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let working = fs::read_link(format!("/proc/{pid}/cwd")).ok();
        executable.as_deref() == Some(session.as_path())
            || working.as_deref() == Some(session.as_path())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (session, pid);
        false
    }
}

/// Asks a process to exit, escalating to a kill if it ignores the request.
///
/// Only backends without a bridge reach this: everything the Ruby bridge drives
/// is asked to quit over `request.json` first, which lets the game save and shut
/// its own window down.
pub fn terminate(pid: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        let signal = |flag: &str| Command::new("kill").arg(flag).arg(pid.to_string()).status();
        if !signal("-TERM")?.success() {
            return Err(io::Error::other(format!("could not signal pid {pid}")));
        }
        for _ in 0..40 {
            if !alive(pid) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        signal("-KILL")?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        Err(io::Error::other(
            "terminating a bridgeless engine needs a Unix host",
        ))
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // A zombie still answers `kill -0`, so ask the kernel for its state instead.
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|stat| stat.rsplit(')').next().map(str::to_owned))
        .and_then(|rest| rest.split_whitespace().next().map(str::to_owned))
        .is_some_and(|state| state != "Z")
}

/// Stop a directly managed child while its handle still identifies the same process.
pub fn stop_child(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(child.id().to_string())
            .status()?;
        for _ in 0..40 {
            if child.try_wait()?.is_some() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    child.kill()?;
    child.wait()?;
    Ok(())
}
