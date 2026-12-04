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
    model::{Key, Settings, Snapshot, Step},
    package,
    platform::{self, Runtime},
};

const HOOK: &str = include_str!("../../engine/bridge.rb");
const SEMANTIC: &str = include_str!("../../engine/semantic.rb");
const SCENE_CONTROLS: &str = include_str!("../../engine/scene_controls.rb");
const LIVE_HOOK: &str = include_str!("../../engine/live.rb");
const LEASE: &str = include_str!("../../engine/lease.rb");
const POLL: Duration = Duration::from_millis(40);

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error("The managed game is not running")]
    NotRunning,
    #[error("Another task is controlling the managed game")]
    Busy,
    #[error("Invalid setting: {0}")]
    Config(&'static str),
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

    pub fn max_steps(&self) -> u8 {
        self.0.limits.max_steps
    }

    pub fn catalog_root(&self) -> Result<PathBuf, Failure> {
        let source = fs::canonicalize(&self.0.game.source)?;
        if source.join(package::SCRIPTS).is_file() && package::archive(&source)?.is_none() {
            return Ok(source);
        }
        let _guard = self.lock()?;
        let game = self.session().join("game");
        package::prepare(&source, &game)?;
        Ok(game)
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
        let state: Snapshot =
            read_json(&self.session().join("state.json")).map_err(|error| match error {
                Failure::Io(error) if error.kind() == io::ErrorKind::NotFound => {
                    Failure::NotRunning
                }
                error => error,
            })?;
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
        let executable = self.prepare()?;
        self.spawn(&executable)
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
        self.request("quit", 1)
    }

    pub fn capture(&self) -> Result<Snapshot, Failure> {
        let _guard = self.lock()?;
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
        self.transmit(json!({"key": "name", "text": name}))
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
        self.request(key, frames)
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

    fn prepare(&self) -> Result<PathBuf, Failure> {
        let source = fs::canonicalize(&self.0.game.source)?;
        let runtime = Runtime::discover(&self.0.game.engine)?;
        let game = self.session().join("game");
        package::prepare(&source, &game)?;
        for name in ["stdlib", "scripts"] {
            let destination = self.session().join(name);
            if !destination.exists() {
                let stage = tempfile::Builder::new()
                    .prefix(".runtime-")
                    .tempdir_in(self.session())?;
                let tree = stage.path().join(name);
                package::copy_tree(&runtime.resources.join(name), &tree)?;
                fs::rename(tree, destination)?;
            }
        }
        let lease = self.session().join("lease.rb");
        fs::write(&lease, LEASE)?;
        let bridge = self.session().join("bridge.rb");
        fs::write(&bridge, HOOK)?;
        let semantic = self.session().join("semantic.rb");
        fs::write(&semantic, SEMANTIC)?;
        let controls = self.session().join("scene_controls.rb");
        fs::write(&controls, SCENE_CONTROLS)?;
        let live = self.session().join("live.rb");
        fs::write(&live, LIVE_HOOK)?;
        let mut preload = vec![lease];
        preload.extend(
            ["ruby_classic_wrap.rb", "mkxp_wrap.rb", "win32_wrap.rb"]
                .map(|name| runtime.resources.join("scripts/preload").join(name)),
        );
        let rtp = fs::canonicalize(&self.0.game.rtp)?;
        let app = self.data_path_app()?;
        let preload = preload
            .iter()
            .map(|path| platform::runtime_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        let postload = [bridge, semantic, controls, live]
            .iter()
            .map(|path| platform::runtime_path(path))
            .collect::<Result<Vec<_>, _>>()?;
        write_json(
            &self.session().join("mkxp.json"),
            &json!({
                "gameFolder": platform::runtime_path(&game)?, "rgssVersion": 3,
                "renderer": 2, "RTP": [platform::runtime_path(&rtp)?],
                "preloadScript": preload, "postloadScript": postload,
                "dataPathOrg": "Lilyco", "dataPathApp": app
            }),
        )?;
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
        runtime.install(self.session())
    }

    fn data_path_app(&self) -> Result<String, Failure> {
        if cfg!(target_os = "linux") {
            return Ok("BlackSouls".into());
        }
        let path = self.session().join("runtime-id.json");
        match read_json(&path) {
            Ok(id) => Ok(id),
            Err(Failure::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                let id = format!("lgame-{}", Uuid::new_v4().simple());
                write_json(&path, &id)?;
                Ok(id)
            }
            Err(error) => Err(error),
        }
    }

    fn spawn(&self, executable: &Path) -> Result<Snapshot, Failure> {
        let log_path = self.session().join("engine.log");
        let log = File::create(&log_path)?;
        let game_data = self.session().join("xdg-data");
        fs::create_dir_all(&game_data)?;
        let mut child = Command::new(executable)
            .current_dir(self.session())
            .env("LILYCO_BLACKSOULS_SESSION", self.session())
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
