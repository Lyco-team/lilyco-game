use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub game: Game,
    pub session: PathBuf,
    pub rapid: PathBuf,
    pub limits: Limits,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub source: PathBuf,
    pub engine: PathBuf,
    pub rtp: Option<PathBuf>,
    /// Literal process arguments. A standalone `{game}` passes the chosen path as one argument.
    pub arguments: Option<Vec<String>>,
    pub web_player: Option<WebPlayer>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebPlayer {
    pub port: u16,
    pub web_root: PathBuf,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub start_timeout_ms: u64,
    pub input_timeout_ms: u64,
    pub hold_frames: u8,
    pub max_steps: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub key: Key,
    pub frames: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Play {
    pub steps: u8,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Name {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Serialize)]
pub struct Position {
    pub map_id: u32,
    pub x: i32,
    pub y: i32,
    pub allowed: Vec<Key>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Serialize)]
pub struct SceneUi {
    pub busy: bool,
    pub choice: bool,
    pub time_ms: u64,
    pub name_limit: Option<u8>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema, Serialize)]
pub struct Snapshot {
    pub pid: u32,
    #[serde(default)]
    pub semantic_version: u8,
    pub scene: String,
    pub player: Option<Position>,
    pub ui: SceneUi,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Rgss,
    RpgMaker2000Or2003,
    Kirikiri,
    External,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct Capabilities {
    pub native_window: bool,
    pub web_video: bool,
    pub web_audio: bool,
    pub web_input: bool,
    pub semantic: bool,
}

/// Native runtime identity plus metadata for formats with a data catalog.
#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct Runtime {
    pub backend: String,
    pub format: Format,
    pub bridged: bool,
    pub capabilities: Capabilities,
    pub player_url: Option<String>,
    pub engine: String,
    pub version: Option<u8>,
    pub library: Option<String>,
    pub scripts: Option<String>,
    pub data_extension: Option<String>,
    pub archive_extension: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct Report {
    pub start: Snapshot,
    pub end: Snapshot,
    #[serde(default)]
    pub keys: Vec<Key>,
    #[serde(default)]
    pub actions: Vec<super::semantic::Action>,
    pub reason: StopReason,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    StepLimit,
    Choice,
    Blocked,
    UnsupportedScene,
    InputError,
    WaitingForGame,
}
