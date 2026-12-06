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
//! * [`Kind::EasyRpg`] runs RPG Maker 2000/2003.
//! * [`Kind::Yuzu`] serves KiriKiri games through the installed yuzu-engine web player.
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
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::{
    engine::{read_json, Failure},
    model::{Format, WebPlayer},
    package, platform,
};
use crate::rgss::Version;

/// The engine families this build can drive.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    MkxpZ,
    EasyRpg,
    Yuzu,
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
            Self::Yuzu => "Yuzu",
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
    pub arguments: Vec<OsString>,
    pub bridged: bool,
    pub player_port: Option<u16>,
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
        let configured_kind = identify_executable(path);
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
            let resources = [base.clone(), base.join("../Resources")]
                .into_iter()
                .find(|path| path.join("scripts/preload").is_dir() && path.join("stdlib").is_dir());
            if let Some(resources) = resources {
                let mut signature = [0; 4];
                File::open(&executable)?.read_exact(&mut signature)?;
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
                    kind: configured_kind
                        .or_else(|| identify_executable(&executable))
                        .unwrap_or(Kind::External),
                    executable,
                    name: None,
                    resources: None,
                });
            }
            return Err(Failure::Config(
                "mkxp-z scripts/preload and stdlib are required",
            ));
        }
        for (kind, names) in [(Kind::EasyRpg, easyrpg_names()), (Kind::Yuzu, yuzu_names())] {
            if let Some(executable) = find(&configured, names)? {
                return Ok(Self {
                    kind,
                    executable,
                    name: None,
                    resources: None,
                });
            }
        }
        Err(Failure::Config(
            "no engine found: expected mkxp-z, EasyRPG Player, Yuzu or an lgame-engine.json",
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

    pub fn format(&self) -> Format {
        match self.kind {
            Kind::MkxpZ => Format::Rgss,
            Kind::EasyRpg => Format::RpgMaker2000Or2003,
            Kind::Yuzu => Format::Kirikiri,
            Kind::External => Format::External,
        }
    }

    pub fn player_port(&self, player: Option<&WebPlayer>) -> Result<Option<u16>, Failure> {
        match (self.kind, player) {
            (Kind::Yuzu, Some(player)) if player.port != 0 => Ok(Some(player.port)),
            (Kind::Yuzu, _) => Err(Failure::Config(
                "set game.web_player with a nonzero loopback port and web_root",
            )),
            (_, Some(_)) => Err(Failure::Config(
                "game.web_player is only available for yuzu-server",
            )),
            (_, None) => Ok(None),
        }
    }

    /// Prepares a local runtime. Arguments always go directly to the executable.
    pub fn external(
        &self,
        source: &Path,
        session: &Path,
        args: Option<&[String]>,
        player: Option<&WebPlayer>,
    ) -> Result<Prepared, Failure> {
        let player_port = self.player_port(player)?;
        let arguments = if let (Some(port), Some(player)) = (player_port, player) {
            if args.is_some() {
                return Err(Failure::Config(
                    "yuzu-server arguments are derived from game.source and game.web_player",
                ));
            }
            yuzu_arguments(source, &player.web_root, port)?
        } else {
            let defaults = self.native_arguments(source, session)?;
            match args {
                Some(args) if args.iter().any(|arg| arg == "{game}") => args
                    .iter()
                    .map(|arg| {
                        if arg == "{game}" {
                            source.as_os_str().to_owned()
                        } else {
                            arg.into()
                        }
                    })
                    .collect(),
                Some(_) => {
                    return Err(Failure::Config(
                        "game.arguments requires a standalone {game} argument",
                    ))
                }
                None => defaults,
            }
        };
        Ok(Prepared {
            executable: self.executable.clone(),
            arguments,
            bridged: false,
            player_port,
        })
    }

    fn native_arguments(&self, source: &Path, session: &Path) -> Result<Vec<OsString>, Failure> {
        let path = source.as_os_str().to_owned();
        match self.kind {
            Kind::EasyRpg => {
                if !has_file(source, "RPG_RT.ldb") || !has_file(source, "RPG_RT.lmt") {
                    return Err(Failure::Config(
                        "EasyRPG requires RPG Maker 2000/2003 data (RPG_RT.ldb and RPG_RT.lmt)",
                    ));
                }
                let saves = session.join("saves");
                fs::create_dir_all(&saves)?;
                Ok(vec![
                    "--project-path".into(),
                    path,
                    "--save-path".into(),
                    saves.into_os_string(),
                ])
            }
            Kind::External => Ok(vec![path]),
            _ => Err(Failure::Config(
                "engine needs a dedicated launch configuration",
            )),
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

    /// The RGSS engine is staged beside `mkxp.json`. External apps run from their installation.
    pub fn install(&self, session: &Path) -> Result<PathBuf, Failure> {
        let executable = session.join(format!("mkxp-z{}", std::env::consts::EXE_SUFFIX));
        let parent = self
            .executable
            .parent()
            .ok_or(Failure::Config("engine directory"))?;
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            let path = entry.path();
            let is_library = path.extension().is_some_and(|ext| {
                (cfg!(windows) && ext.eq_ignore_ascii_case("dll"))
                    || (cfg!(target_os = "macos") && ext == "dylib")
            });
            if is_library && entry.file_type()?.is_file() {
                copy_binary(&path, &session.join(entry.file_name()))?;
            }
        }
        copy_binary(&self.executable, &executable)?;
        Ok(executable)
    }
}

fn yuzu_arguments(source: &Path, web: &Path, port: u16) -> Result<Vec<OsString>, Failure> {
    let xp3_header = b"XP3\r\n \n\x1a\x8b\x67\x01";
    let valid_archive = fs::read_dir(source).is_ok_and(|mut entries| {
        entries.any(|entry| {
            let mut header = [0; 11];
            entry.ok().is_some_and(|entry| {
                let path = entry.path();
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("xp3"))
                    && path.is_file()
                    && File::open(path)
                        .and_then(|mut file| file.read_exact(&mut header))
                        .is_ok()
                    && &header == xp3_header
            })
        })
    });
    if !valid_archive {
        return Err(Failure::Config(
            "yuzu-server requires a directory with KiriKiri XP3 archives",
        ));
    }
    let web = fs::canonicalize(web)?;
    if !web.join("index.html").is_file() {
        return Err(Failure::Config(
            "game.web_player.web_root must contain the Yuzu player index.html",
        ));
    }
    Ok(vec![
        "--data".into(),
        source.as_os_str().to_owned(),
        "--web".into(),
        web.into_os_string(),
        "--addr".into(),
        format!("127.0.0.1:{port}").into(),
    ])
}

fn has_file(directory: &Path, name: &str) -> bool {
    fs::read_dir(directory).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|entry| {
                entry.file_name().eq_ignore_ascii_case(name) && entry.path().is_file()
            })
        })
    })
}

fn identify_executable(path: &Path) -> Option<Kind> {
    let name = path.file_name()?;
    if easyrpg_names()
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return Some(Kind::EasyRpg);
    }
    if yuzu_names()
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
    {
        return Some(Kind::Yuzu);
    }
    None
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

fn yuzu_names() -> Vec<String> {
    ["yuzu-server"]
        .into_iter()
        .map(|name| format!("{name}{}", std::env::consts::EXE_SUFFIX))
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
    fn easyrpg_accepts_lcf_and_rejects_rgss() {
        let area = tempfile::tempdir().unwrap();
        let executable = area
            .path()
            .join(format!("easyrpg-player{}", std::env::consts::EXE_SUFFIX));
        fs::write(&executable, b"fixture").unwrap();
        let backend = Backend::discover(&executable).unwrap();
        assert_eq!(backend.kind(), Kind::EasyRpg);
        assert!(backend
            .external(area.path(), area.path(), None, None)
            .is_err());
        fs::write(area.path().join("rpg_rt.LDB"), b"fixture").unwrap();
        fs::write(area.path().join("RPG_RT.lmt"), b"fixture").unwrap();
        let prepared = backend
            .external(area.path(), area.path(), None, None)
            .unwrap();
        assert_eq!(prepared.arguments[0], "--project-path");
        assert_eq!(prepared.arguments[1], area.path().as_os_str());
        assert!(area.path().join("saves").is_dir());
    }

    #[test]
    fn yuzu_routes_kirikiri_archives_to_its_existing_web_player() {
        let area = tempfile::tempdir().unwrap();
        let executable = area
            .path()
            .join(format!("yuzu-server{}", std::env::consts::EXE_SUFFIX));
        fs::write(&executable, b"fixture").unwrap();
        let backend = Backend::discover(&executable).unwrap();
        assert_eq!(backend.kind(), Kind::Yuzu);
        let web = area.path().join("web");
        fs::create_dir(&web).unwrap();
        fs::write(web.join("index.html"), b"fixture").unwrap();
        let player = super::WebPlayer {
            port: 4302,
            web_root: web,
        };
        assert!(backend
            .external(area.path(), area.path(), None, Some(&player))
            .is_err());
        fs::write(area.path().join("data.XP3"), b"XP3\r\n \n\x1a\x8b\x67\x01").unwrap();
        let prepared = backend
            .external(area.path(), area.path(), None, Some(&player))
            .unwrap();
        assert_eq!(prepared.arguments[0], "--data");
        assert_eq!(prepared.arguments[1], area.path().as_os_str());
        assert_eq!(prepared.arguments.last().unwrap(), "127.0.0.1:4302");
        assert_eq!(prepared.player_port, Some(4302));
    }
}
