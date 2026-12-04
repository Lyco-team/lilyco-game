use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    backend::{Backend, Prepared},
    model::{Key, RgssRuntime, SceneUi, Settings, Snapshot, Step},
    package, platform,
};
use crate::rgss::Version;

const HOOK: &str = include_str!("../../engine/bridge.rb");
const SEMANTIC: &str = include_str!("../../engine/semantic.rb");
const SCENE_CONTROLS: &str = include_str!("../../engine/scene_controls.rb");
const LIVE_HOOK: &str = include_str!("../../engine/live.rb");
const LEASE: &str = include_str!("../../engine/lease.rb");
const COMPAT: &str = include_str!("../../engine/compat.rb");
const BOOTSTRAP: &str = include_str!("../../engine/bootstrap.rb");
const TRAINER: &str = include_str!("../../engine/trainer.rb");
const POLL: Duration = Duration::from_millis(40);

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("The managed game is not running")]
    NotRunning,
    #[error("Another task is controlling the managed game")]
    Busy,
    #[error("Invalid setting: {0}")]
    Config(&'static str),
    /// The engine has no Ruby bridge, so this call has no one to answer it.
    #[error("This engine has no Lilyco bridge")]
    Bridgeless,
    #[error("Game rejected the operation: {0}")]
    Game(String),
    #[error("Native engine timed out. See {0}")]
    Timeout(PathBuf),
    #[error("The native engine exited before it answered. See {0}")]
    Exited(PathBuf),
    #[error("Filesystem or process error: {0}")]
    Io(#[from] io::Error),
    #[error("Engine protocol error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("SQLite error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("RGSS archive error: {0}")]
    Archive(#[from] crate::rgss3a::Error),
}

#[derive(Clone)]
pub struct Engine(Arc<Settings>);

#[derive(Deserialize)]
struct Reply {
    id: String,
    state: Snapshot,
    error: Option<String>,
    value: Option<serde_json::Value>,
}

impl Engine {
    pub fn new(settings: Settings) -> Result<Self, Failure> {
        if settings.limits.max_steps == 0
            || !(1..=120).contains(&settings.limits.hold_frames)
            || settings.limits.input_timeout_ms < 2_500
            || settings.limits.start_timeout_ms == 0
        {
            return Err(Failure::Config("invalid time or frame limits"));
        }
        let game = fs::canonicalize(&settings.game.source)?;
        let session = &settings.session;
        let parent = session.parent().ok_or(Failure::Config("session path"))?;
        if !session.is_absolute() || fs::canonicalize(parent)?.starts_with(&game) {
            return Err(Failure::Config(
                "session must have an existing parent outside the game",
            ));
        }
        if session.exists() {
            let attributes = fs::symlink_metadata(session)?;
            if !attributes.is_dir() || fs::canonicalize(session)?.starts_with(&game) {
                return Err(Failure::Config(
                    "session must be a directory outside the game",
                ));
            }
            platform::check_private(&attributes)?;
        } else {
            platform::private_directory(session)?;
        }
        Ok(Self(Arc::new(settings)))
    }

    pub fn session(&self) -> &Path {
        &self.0.session
    }

    /// Human-readable name of the configured game, for the dashboard header and page title.
    pub fn title(&self) -> String {
        self.0
            .game
            .source
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| "Game".into())
    }

    pub fn max_steps(&self) -> u8 {
        self.0.limits.max_steps
    }

    pub fn catalog_root(&self) -> Result<PathBuf, Failure> {
        let source = fs::canonicalize(&self.0.game.source)?;
        if Version::detect(&source).is_some() && package::archive(&source)?.is_none() {
            return Ok(source);
        }
        let _guard = self.lock()?;
        let game = self.session().join("game");
        package::prepare(&source, &game)?;
        Ok(game)
    }

    /// The runtime package the game borrows shared art and audio from, when one
    /// is configured and reachable.
    pub fn rtp_root(&self) -> Result<PathBuf, Failure> {
        Ok(fs::canonicalize(&self.0.game.rtp)?)
    }

    /// The RGSS generation of the configured game and the file names that follow
    /// from it, detected from its script table.
    pub fn runtime(&self) -> Result<RgssRuntime, Failure> {
        let version = self.version()?;
        let backend = self.backend()?;
        Ok(RgssRuntime {
            version: version.number(),
            engine: version.label().to_string(),
            backend: backend.label().to_string(),
            bridged: backend.bridged(),
            library: version.engine_library().to_string(),
            scripts: version.scripts().to_string(),
            data_extension: version.data_extension().to_string(),
            archive_extension: version.archive_extension().to_string(),
        })
    }

    /// The engine distribution that will run this game.
    pub fn backend(&self) -> Result<Backend, Failure> {
        Backend::discover(&self.0.game.engine)
    }

    pub fn version(&self) -> Result<Version, Failure> {
        let root = self.catalog_root()?;
        Version::detect(&root).ok_or(Failure::Config(
            "expected Data/Scripts.rxdata, Data/Scripts.rvdata or Data/Scripts.rvdata2",
        ))
    }

    /// The RGSS generation, resolved without preparing the game folder, for the
    /// page header and the status line. Falls back to what the data files say.
    pub fn quick_version(&self) -> Option<Version> {
        let source = fs::canonicalize(&self.0.game.source).ok()?;
        Version::detect(&source).or_else(|| {
            Version::detect(&self.session().join("game")).or_else(|| Version::detect_data(&source))
        })
    }

    pub fn lock(&self) -> Result<File, Failure> {
        let guard = platform::private_file()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.session().join("control.lock"))?;
        guard.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => Failure::Busy,
            std::fs::TryLockError::Error(error) => Failure::Io(error),
        })?;
        Ok(guard)
    }

    pub fn status(&self) -> Result<Snapshot, Failure> {
        let state: Snapshot = match read_json(&self.session().join("state.json")) {
            Ok(state) => state,
            // Nothing writes `state.json` without the Ruby bridge, so a running
            // bridgeless engine is only visible through the pid it recorded. A
            // bridged engine that has not written it yet is still starting, and
            // answering with a stand-in snapshot would look like a loaded game.
            Err(Failure::Io(error))
                if error.kind() == io::ErrorKind::NotFound && !self.bridged()? =>
            {
                return self.external_status();
            }
            Err(error) => return Err(error),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        let maximum = u128::from(self.0.limits.input_timeout_ms);
        if now.saturating_sub(u128::from(state.ui.time_ms)) > maximum || !self.is_managed(state.pid)
        {
            return Err(Failure::NotRunning);
        }
        Ok(state)
    }

    pub fn launch(&self) -> Result<Snapshot, Failure> {
        let _guard = self.lock()?;
        if let Ok(state) = self.status() {
            return Ok(state);
        }
        if let Ok(pid) = read_json::<u32>(&self.session().join("pid.json")) {
            if self.is_managed(pid) {
                return Err(Failure::Timeout(self.session().join("engine.log")));
            }
        }
        let prepared = self.prepare()?;
        self.spawn(&prepared)
    }

    pub fn step(&self, input: Step) -> Result<Snapshot, Failure> {
        let _guard = self.lock()?;
        let frames = input.frames.unwrap_or(self.0.limits.hold_frames);
        if !(1..=120).contains(&frames) {
            return Err(Failure::Config("frames must be between 1 and 120"));
        }
        self.send(input.key, frames)
    }

    pub fn stop(&self) -> Result<Snapshot, Failure> {
        let _guard = self.lock()?;
        if !self.backend()?.bridged() {
            return self.terminate();
        }
        match self.request("quit", 1) {
            Err(Failure::NotRunning) => self.terminate(),
            result => result,
        }
    }

    /// Ends an engine that has no bridge to ask politely.
    ///
    /// Backends without Ruby never write `state.json`, so `quit` cannot reach
    /// them; the pid recorded at launch is the only handle left.
    fn terminate(&self) -> Result<Snapshot, Failure> {
        let pid: u32 =
            read_json(&self.session().join("pid.json")).map_err(|error| match error {
                Failure::Io(error) if error.kind() == io::ErrorKind::NotFound => {
                    Failure::NotRunning
                }
                error => error,
            })?;
        if !self.is_managed(pid) {
            return Err(Failure::NotRunning);
        }
        platform::terminate(pid)?;
        match fs::remove_file(self.session().join("pid.json")) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.external_snapshot(pid)
    }

    /// The only thing known about an engine without a bridge: it is running,
    /// under this pid, and it is this backend.
    fn external_status(&self) -> Result<Snapshot, Failure> {
        let pid: u32 =
            read_json(&self.session().join("pid.json")).map_err(|error| match error {
                Failure::Io(error) if error.kind() == io::ErrorKind::NotFound => {
                    Failure::NotRunning
                }
                error => error,
            })?;
        if !self.is_managed(pid) {
            return Err(Failure::NotRunning);
        }
        self.external_snapshot(pid)
    }

    fn external_snapshot(&self, pid: u32) -> Result<Snapshot, Failure> {
        let label = self.backend()?.label().to_string();
        Ok(Snapshot {
            pid,
            semantic_version: 0,
            // A scene name would be a guess: nothing in a bridgeless engine
            // reports one. Say what is actually known instead.
            scene: format!("{label} (no bridge)"),
            player: None,
            ui: SceneUi {
                busy: false,
                choice: false,
                time_ms: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(io::Error::other)?
                    .as_millis() as u64,
                name_limit: None,
            },
        })
    }

    pub fn capture(&self) -> Result<Snapshot, Failure> {
        let _guard = self.lock()?;
        self.require_bridge()?;
        self.request("capture", 1)
    }

    pub fn enter_name(&self, input: String) -> Result<Snapshot, Failure> {
        let name = input.trim();
        if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
            return Err(Failure::Config(
                "enter a name with up to 32 printable characters",
            ));
        }
        let _guard = self.lock()?;
        self.require_bridge()?;
        self.transmit(json!({"key": "name", "text": name}))
    }

    /// Whether the configured engine carries the Ruby bridge.
    fn bridged(&self) -> Result<bool, Failure> {
        Ok(self.backend()?.bridged())
    }

    fn is_managed(&self, pid: u32) -> bool {
        let lock = platform::private_file()
            .read(true)
            .write(true)
            .open(self.session().join("runtime.lock"));
        let held = lock
            .is_ok_and(|file| matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        if held {
            return read_json::<u32>(&self.session().join("pid.json"))
                .is_ok_and(|stored| stored == pid);
        }
        platform::legacy_process(self.session(), pid)
    }

    fn send(&self, key: Key, frames: u8) -> Result<Snapshot, Failure> {
        self.require_bridge()?;
        self.request(key, frames)
    }

    /// Refuses a bridged-only call on an engine that cannot answer it, before
    /// anything is written to the session.
    ///
    /// Waiting for a reply that no one will write would burn `input_timeout_ms`
    /// and report a timeout, which says nothing about the real cause.
    fn require_bridge(&self) -> Result<(), Failure> {
        if self.backend()?.bridged() {
            Ok(())
        } else {
            Err(Failure::Bridgeless)
        }
    }

    pub fn semantic<R: DeserializeOwned>(
        &self,
        key: &str,
        payload: impl Serialize,
    ) -> Result<R, Failure> {
        let guard = self.lock()?;
        self.semantic_locked(&guard, key, payload)
    }

    pub(super) fn semantic_locked<R: DeserializeOwned>(
        &self,
        _guard: &File,
        key: &str,
        payload: impl Serialize,
    ) -> Result<R, Failure> {
        self.require_bridge()?;
        if self.status()?.semantic_version < 3 {
            return Err(Failure::Config(
                "restart the managed game to load its semantic bridge",
            ));
        }
        let result = self.exchange(json!({"key": key, "payload": payload}))?;
        let value = result
            .value
            .ok_or(Failure::Config("expected a semantic bridge reply"))?;
        Ok(serde_json::from_value(value)?)
    }

    fn request(&self, key: impl Serialize, frames: u8) -> Result<Snapshot, Failure> {
        self.transmit(json!({"key": key, "frames": frames}))
    }

    fn transmit(&self, command: serde_json::Value) -> Result<Snapshot, Failure> {
        Ok(self.exchange(command)?.state)
    }

    fn exchange(&self, mut command: serde_json::Value) -> Result<Reply, Failure> {
        let before = self.status()?;
        let id = Uuid::new_v4().to_string();
        command["id"] = json!(&id);
        let request = self.session().join("request.json");
        if request.exists() {
            return Err(Failure::Busy);
        }
        write_json(&request, &command)?;
        let expires = Instant::now() + Duration::from_millis(self.0.limits.input_timeout_ms);
        while Instant::now() < expires {
            if let Ok(reply) = read_json::<Reply>(&self.session().join("reply.json")) {
                if reply.id == id {
                    if let Some(error) = reply.error {
                        return Err(Failure::Game(error));
                    }
                    return Ok(reply);
                }
            }
            if !self.is_managed(before.pid) {
                return Err(Failure::Exited(self.session().join("engine.log")));
            }
            thread::sleep(POLL);
        }
        // An input still queued by a stalled engine must never run on resumption.
        match fs::remove_file(request) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Err(Failure::Timeout(self.session().join("engine.log")))
    }

    fn prepare(&self) -> Result<Prepared, Failure> {
        let source = fs::canonicalize(&self.0.game.source)?;
        let backend = Backend::discover(&self.0.game.engine)?;
        let game = self.session().join("game");
        let version = package::prepare(&source, &game)?;
        backend.validate(version)?;
        for (name, body) in [
            ("lease.rb", LEASE),
            ("compat.rb", COMPAT),
            ("bridge.rb", HOOK),
            ("semantic.rb", SEMANTIC),
            ("scene_controls.rb", SCENE_CONTROLS),
            ("trainer.rb", TRAINER),
            ("live.rb", LIVE_HOOK),
            ("bootstrap.rb", BOOTSTRAP),
        ] {
            fs::write(self.session().join(name), body)?;
        }
        let rtp = fs::canonicalize(&self.0.game.rtp)?;
        backend.configure(self.session(), &game, version, &rtp, &self.data_path_app()?)?;
        for name in [
            "state.json",
            "request.json",
            "reply.json",
            "pid.json",
            "frame.png",
            "live-state.json",
            super::live::FRAME,
        ] {
            match fs::remove_file(self.session().join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        let executable = backend.install(self.session())?;
        Ok(Prepared {
            executable,
            bridged: backend.bridged(),
        })
    }

    /// Stable per-game folder name under the mkxp-z save root.
    ///
    /// mkxp-z stores save data in `<data dir>/<dataPathOrg>/<dataPathApp>`, so the name has to be
    /// stable across launches of the same game and unique across different games on one machine.
    /// It is derived from the game's own directory name instead of being tied to one title.
    fn data_path_app(&self) -> Result<String, Failure> {
        let path = self.session().join("runtime-id.json");
        match read_json(&path) {
            Ok(id) => Ok(id),
            Err(Failure::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                let id = format!("{}-{}", self.game_slug(), Uuid::new_v4().simple());
                write_json(&path, &id)?;
                Ok(id)
            }
            Err(error) => Err(error),
        }
    }

    /// Folder-safe form of the configured game source directory name.
    fn game_slug(&self) -> String {
        let raw = self
            .0
            .game
            .source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("game");
        let slug: String = raw
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug.trim_matches('-').to_string();
        if slug.is_empty() {
            "game".into()
        } else {
            slug
        }
    }

    fn spawn(&self, prepared: &Prepared) -> Result<Snapshot, Failure> {
        let log_path = self.session().join("engine.log");
        let log = File::create(&log_path)?;
        let game_data = self.session().join("xdg-data");
        fs::create_dir_all(&game_data)?;
        let mut child = Command::new(&prepared.executable)
            .current_dir(self.session())
            .env("LILYCO_GAME_SESSION", self.session())
            .env("XDG_DATA_HOME", game_data)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        if let Err(error) = write_json(&self.session().join("pid.json"), &child.id()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if !prepared.bridged {
            // Nothing writes `state.json` without the Ruby bridge, so waiting for
            // it would only end in a timeout that hides the real reason. Give the
            // process a moment to fail loudly, then report it as running: it is.
            thread::sleep(Duration::from_millis(600));
            let pid = child.id();
            return match child.try_wait()? {
                Some(_) => Err(Failure::Exited(log_path)),
                None => {
                    // Nobody else will reap it: the pid file only records the
                    // number, so the child has to be waited on from here.
                    thread::spawn(move || {
                        let _ = child.wait();
                    });
                    self.external_snapshot(pid)
                }
            };
        }
        let deadline = Instant::now() + Duration::from_millis(self.0.limits.start_timeout_ms);
        while Instant::now() < deadline {
            if let Ok(state) = self.status() {
                if state.pid == child.id() {
                    thread::spawn(move || {
                        let _ = child.wait();
                    });
                    return Ok(state);
                }
            }
            if child.try_wait()?.is_some() {
                return Err(Failure::Exited(log_path));
            }
            thread::sleep(POLL);
        }
        let _ = child.kill();
        let _ = child.wait();
        Err(Failure::Timeout(log_path))
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, Failure> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Failure> {
    let scratch = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut disk = platform::private_file()
        .create_new(true)
        .write(true)
        .open(&scratch)?;
    disk.write_all(&serde_json::to_vec(value)?)?;
    drop(disk);
    fs::rename(scratch, path)?;
    Ok(())
}
