//! Engine backends.
//!
//! `game.engine` names a distribution, and what that distribution contains
//! decides which engine family runs the game. Everything engine-specific — the
//! executable name, the signature check, the extra files an engine needs beside
//! the game folder — lives here, so the rest of the native module only sees
//! [`Backend`] and a [`Prepared`] process to spawn.
//!
//! Three families exist today:
//!
//! * [`Kind::MkxpZ`] runs RGSS1/2/3 and carries the Ruby bridge, so the scene
//!   API, the semantic actions, the recollection gallery and the trainer all work.
//! * [`Kind::EasyRpg`] runs RGSS1/2 without Ruby. The game plays, the bridge
//!   does not exist, and the API says so instead of timing out.
//! * [`Kind::External`] launches any other executable unchanged.
//!
//! A distribution can describe itself with `lgame-engine.json` instead of being
//! recognised by its contents, which is how a new engine gets added without
//! touching this file:
//!
//! ```json
//! {"name": "My Engine", "executable": "player", "kind": "external"}
//! ```

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::{
    engine::{read_json, Failure},
    package, platform,
};
use crate::rgss::Version;

/// The engine families this build can drive.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    MkxpZ,
    EasyRpg,
    External,
}

impl Kind {
    /// Whether the engine loads `engine/*.rb` and therefore answers on
    /// `request.json` / `state.json`.
    pub fn bridged(self) -> bool {
        self == Self::MkxpZ
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MkxpZ => "mkxp-z",
            Self::EasyRpg => "EasyRPG Player",
            Self::External => "external executable",
        }
    }
}

/// A resolved engine distribution.
pub struct Backend {
    kind: Kind,
    executable: PathBuf,
    /// The name a manifest asked to be shown under, when it is not a built-in kind.
    name: Option<String>,
    /// Where mkxp-z keeps `stdlib/` and `scripts/preload`; empty for the others.
    resources: Option<PathBuf>,
}

/// The process to spawn once a game folder is ready.
pub struct Prepared {
    pub executable: PathBuf,
    pub bridged: bool,
}

/// `lgame-engine.json`, written by a distribution that cannot be recognised by
/// its layout alone.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    executable: String,
    kind: Kind,
}

impl Backend {
    /// Resolves `path` into an engine, or explains what the folder is missing.
    pub fn discover(path: &Path) -> Result<Self, Failure> {
        let configured = fs::canonicalize(path)?;
        let manifest = if configured.is_dir() {
            read_manifest(&configured)?
        } else {
            None
        };
        if let Some(manifest) = manifest {
            let executable = configured.join(&manifest.executable);
            if !executable.is_file() {
                return Err(Failure::Config(
                    "lgame-engine.json names an executable that does not exist",
                ));
            }
            return Ok(Self {
                kind: manifest.kind,
                executable,
                name: Some(manifest.name),
                resources: None,
            });
        }
        // A path to the executable itself is the common case in a config file,
        // and it can still be mkxp-z: the distribution around it is what
        // decides, not whether the path happens to name a folder.
        let (candidate, base) = if configured.is_file() {
            let base = configured
                .parent()
                .ok_or(Failure::Config("engine executable path"))?
                .to_path_buf();
            (Some(configured.clone()), base)
        } else {
            (find(&configured, candidate_names())?, configured.clone())
        };
        if let Some(executable) = candidate {
            let mut signature = [0; 4];
            File::open(&executable)?.read_exact(&mut signature)?;
            let resources = [base.clone(), base.join("../Resources")]
                .into_iter()
                .find(|path| path.join("scripts/preload").is_dir() && path.join("stdlib").is_dir());
            if let Some(resources) = resources {
                if !platform::native_signature(signature) {
                    return Err(Failure::Config(
                        "mkxp-z executable format does not match the host",
                    ));
                }
                return Ok(Self {
                    kind: Kind::MkxpZ,
                    executable,
                    name: None,
                    resources: Some(resources),
                });
            }
            if configured.is_file() {
                // Nothing around it looks like a distribution, so it is just a
                // program the config pointed at.
                return Ok(Self {
                    kind: Kind::External,
                    executable,
                    name: None,
                    resources: None,
                });
            }
            return Err(Failure::Config(
                "mkxp-z scripts/preload and stdlib are required",
            ));
        }
        if let Some(executable) = find(&configured, easyrpg_names())? {
            return Ok(Self {
                kind: Kind::EasyRpg,
                executable,
                name: None,
                resources: None,
            });
        }
        Err(Failure::Config(
            "no engine found: expected an mkxp-z distribution, EasyRPG Player or an lgame-engine.json",
        ))
    }

    #[cfg(test)]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn bridged(&self) -> bool {
        self.kind.bridged()
    }

    /// The engine's display name: what a manifest asked for, else the family.
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| self.kind.label())
    }

    /// Rejects a game the engine cannot run before anything is copied or spawned.
    pub fn validate(&self, version: Version) -> Result<(), Failure> {
        match self.kind {
            Kind::EasyRpg if version == Version::VxAce => Err(Failure::Config(
                "EasyRPG Player runs RGSS1 and RGSS2 only; use mkxp-z for VX Ace",
            )),
            _ => Ok(()),
        }
    }

    /// Writes whatever the engine needs beside the prepared game folder.
    pub fn configure(
        &self,
        session: &Path,
        game: &Path,
        version: Version,
        rtp: &Path,
        app: &str,
    ) -> Result<(), Failure> {
        if self.kind != Kind::MkxpZ {
            return Ok(());
        }
        let resources = self
            .resources
            .as_deref()
            .ok_or(Failure::Config("mkxp-z resources"))?;
        for name in ["stdlib", "scripts"] {
            let destination = session.join(name);
            if !destination.exists() {
                let stage = tempfile::Builder::new()
                    .prefix(".runtime-")
                    .tempdir_in(session)?;
                let tree = stage.path().join(name);
                package::copy_tree(&resources.join(name), &tree)?;
                fs::rename(tree, destination)?;
            }
        }
        // mkxp-z runs `postloadScript` for RGSS3 only, so the bridge is injected
        // from the preload side on every version: `bootstrap.rb` loads it on the
        // game's first `Input.update`, once the script table is in place.
        let mut preload = vec![session.join("lease.rb")];
        preload.extend(
            ["ruby_classic_wrap.rb", "mkxp_wrap.rb", "win32_wrap.rb"]
                .map(|name| resources.join("scripts/preload").join(name)),
        );
        preload.push(session.join("bootstrap.rb"));
        let preload = preload
            .iter()
            .map(|path| platform::runtime_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        super::engine::write_json(
            &session.join("mkxp.json"),
            &serde_json::json!({
                "gameFolder": platform::runtime_path(game)?, "rgssVersion": version.number(),
                "renderer": 2, "RTP": [platform::runtime_path(rtp)?],
                "preloadScript": preload,
                "dataPathOrg": "Lilyco", "dataPathApp": app
            }),
        )
    }

    /// Copies the engine into the session so the game runs from a private
    /// directory, and returns the executable to spawn.
    pub fn install(&self, session: &Path) -> Result<PathBuf, Failure> {
        let name = if self.kind == Kind::MkxpZ {
            format!("mkxp-z{}", std::env::consts::EXE_SUFFIX)
        } else {
            self.executable
                .file_name()
                .ok_or(Failure::Config("engine executable"))?
                .to_string_lossy()
                .into_owned()
        };
        let executable = session.join(name);
        let parent = self
            .executable
            .parent()
            .ok_or(Failure::Config("engine directory"))?;
        if self.kind == Kind::MkxpZ {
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
        }
        copy_binary(&self.executable, &executable)?;
        Ok(executable)
    }
}

/// Candidate executable names for an mkxp-z distribution on this host.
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

/// Candidate executable names for an EasyRPG Player distribution.
fn easyrpg_names() -> Vec<String> {
    let suffix = std::env::consts::EXE_SUFFIX;
    ["easyrpg-player", "EasyRPG", "easyrpg"]
        .into_iter()
        .map(|name| format!("{name}{suffix}"))
        .collect()
}

fn find(directory: &Path, names: Vec<String>) -> io::Result<Option<PathBuf>> {
    for name in names {
        let path = directory.join(&name);
        if path.is_file() {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn read_manifest(directory: &Path) -> Result<Option<Manifest>, Failure> {
    match read_json::<Manifest>(&directory.join("lgame-engine.json")) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(Failure::Io(error))
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn copy_binary(source: &Path, target: &Path) -> Result<(), Failure> {
    let dir = target
        .parent()
        .ok_or(Failure::Config("missing runtime directory"))?;
    let stage = tempfile::Builder::new()
        .prefix(".binary-")
        .tempdir_in(dir)?;
    let binary = stage.path().join("binary");
    fs::copy(source, &binary)?;
    fs::rename(binary, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{candidate_names, Backend, Kind, Manifest};

    #[test]
    fn reads_a_manifest() {
        let area = tempfile::tempdir().unwrap();
        fs::write(
            area.path().join("lgame-engine.json"),
            r#"{"name":"My Engine","executable":"player","kind":"external"}"#,
        )
        .unwrap();
        let manifest: Manifest = super::read_json(&area.path().join("lgame-engine.json")).unwrap();
        assert_eq!(manifest.name, "My Engine");
        assert_eq!(manifest.executable, "player");
        assert_eq!(manifest.kind, Kind::External);
        assert!(!manifest.kind.bridged());
    }

    #[test]
    fn recognises_mkxp_z_from_its_executable_path() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("mkxp-z");
        fs::create_dir_all(root.join("scripts/preload")).unwrap();
        fs::create_dir_all(root.join("stdlib")).unwrap();
        let executable = root.join(&candidate_names()[0]);
        let mut bytes = vec![0u8; 4];
        bytes.copy_from_slice(if cfg!(windows) {
            b"MZ\0\0"
        } else if cfg!(target_os = "macos") {
            b"\xcf\xfa\xed\xfe"
        } else {
            b"\x7fELF"
        });
        fs::write(&executable, &bytes).unwrap();

        let backend = Backend::discover(&executable).unwrap();
        assert_eq!(backend.kind, Kind::MkxpZ);
        assert!(backend.bridged());
        assert_eq!(
            backend.resources.as_deref(),
            Some(fs::canonicalize(&root).unwrap().as_path())
        );
    }

    #[test]
    fn recognises_a_file_as_an_external_engine() {
        let area = tempfile::tempdir().unwrap();
        let executable = area.path().join("player");
        fs::write(&executable, b"#!/bin/sh\n").unwrap();
        let backend = super::Backend::discover(&executable).unwrap();
        assert_eq!(backend.kind(), Kind::External);
        assert!(!backend.bridged());
    }

    #[test]
    fn explains_a_folder_it_does_not_recognise() {
        let area = tempfile::tempdir().unwrap();
        let error = super::Backend::discover(area.path()).err().unwrap();
        assert!(
            error.to_string().contains("lgame-engine.json"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn easyrpg_rejects_vx_ace() {
        let area = tempfile::tempdir().unwrap();
        let executable = area
            .path()
            .join(format!("easyrpg-player{}", std::env::consts::EXE_SUFFIX));
        fs::write(&executable, b"#!/bin/sh\n").unwrap();
        let backend = super::Backend::discover(area.path()).unwrap();
        assert_eq!(backend.kind(), Kind::EasyRpg);
        assert!(backend.validate(crate::rgss::Version::VxAce).is_err());
        assert!(backend.validate(crate::rgss::Version::Xp).is_ok());
    }
}
