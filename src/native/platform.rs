use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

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

pub struct Runtime {
    pub executable: PathBuf,
    pub resources: PathBuf,
}

impl Runtime {
    pub fn discover(path: &Path) -> Result<Self, Failure> {
        let configured = fs::canonicalize(path)?;
        let executable = if configured.is_file() {
            configured.clone()
        } else {
            candidate_names()
                .into_iter()
                .map(|name| configured.join(name))
                .find(|path| path.is_file())
                .ok_or(Failure::Config(
                    "mkxp-z executable not found in its distribution",
                ))?
        };
        let mut signature = [0; 4];
        fs::File::open(&executable)?.read_exact(&mut signature)?;
        if !native_signature(signature) {
            return Err(Failure::Config(
                "mkxp-z executable format does not match the host",
            ));
        }
        let root = executable
            .parent()
            .ok_or(Failure::Config("mkxp-z directory"))?;
        let resources = [root.to_path_buf(), root.join("../Resources"), configured]
            .into_iter()
            .find(|path| path.join("scripts/preload").is_dir() && path.join("stdlib").is_dir())
            .ok_or(Failure::Config(
                "mkxp-z scripts/preload and stdlib are required",
            ))?;
        Ok(Self {
            executable,
            resources,
        })
    }

    pub fn install(&self, session: &Path) -> Result<PathBuf, Failure> {
        let name = format!("mkxp-z{}", std::env::consts::EXE_SUFFIX);
        let executable = session.join(name);
        let parent = self
            .executable
            .parent()
            .ok_or(Failure::Config("mkxp-z directory"))?;
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            let filename = entry.file_name();
            let path = entry.path();
            let is_library = path.extension().is_some_and(|ext| {
                (cfg!(windows) && ext.eq_ignore_ascii_case("dll"))
                    || (cfg!(target_os = "macos") && ext == "dylib")
            });
            if is_library && entry.file_type()?.is_file() {
                copy_binary(&path, &session.join(filename))?;
            }
        }
        copy_binary(&self.executable, &executable)?;
        Ok(executable)
    }
}

fn copy_binary(source: &Path, target: &Path) -> io::Result<()> {
    let dir = target
        .parent()
        .ok_or_else(|| io::Error::other("missing runtime directory"))?;
    let stage = tempfile::Builder::new()
        .prefix(".binary-")
        .tempdir_in(dir)?;
    let binary = stage.path().join("binary");
    fs::copy(source, &binary)?;
    fs::rename(binary, target)
}

fn candidate_names() -> Vec<String> {
    let arch = std::env::consts::ARCH;
    if cfg!(windows) {
        return vec![
            format!("mkxp-z.{arch}.exe"),
            "mkxp-z.exe".into(),
            "mkxp-z.x64.exe".into(),
        ];
    }
    vec![
        format!("mkxp-z.{arch}"),
        "mkxp-z.universal".into(),
        "mkxp-z".into(),
    ]
}

fn native_signature(bytes: [u8; 4]) -> bool {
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

pub fn legacy_process(session: &Path, pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .zip(fs::canonicalize(session.join("mkxp-z")).ok())
            .is_some_and(|(actual, expected)| actual == expected)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (session, pid);
        false
    }
}
