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
    pub rtp: PathBuf,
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

/// Which RGSS generation the managed game is written for, plus the file names
/// that follow from it, so a client can tell an XP game from a VX Ace one.
#[derive(Debug, Deserialize, JsonSchema, Serialize)]
pub struct RgssRuntime {
    pub version: u8,
    pub engine: String,
    /// The engine distribution driving the game: `mkxp-z`, `EasyRPG Player`, or
    /// whatever an `lgame-engine.json` calls itself.
    pub backend: String,
    /// Whether that engine carries the Ruby bridge. Without it the game runs but
    /// the scene, semantic and trainer APIs have nothing to talk to.
    pub bridged: bool,
    pub library: String,
    pub scripts: String,
    pub data_extension: String,
    pub archive_extension: String,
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
