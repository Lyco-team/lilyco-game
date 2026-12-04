use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    engine::{Engine, Failure},
    semantic::Observation,
};

/// Every change the trainer can make to a running game. The variants mirror
/// `engine/trainer.rb`, which owns the actual writes into `$game_switches`,
/// `$game_variables`, the party and the map.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    SetSwitch {
        id: u32,
        value: bool,
    },
    SetVariable {
        id: u32,
        value: Value,
    },
    SetGold {
        value: u32,
    },
    GiveItem {
        kind: ItemKind,
        id: u32,
        #[serde(default = "one")]
        count: u32,
    },
    SetActor {
        id: u32,
        level: Option<u32>,
        hp: Option<i64>,
        mp: Option<i64>,
        #[serde(default)]
        recover: bool,
    },
    HealParty,
    Teleport {
        map_id: u32,
        x: i32,
        y: i32,
    },
    CommonEvent {
        id: u32,
    },
    /// Opens every recollection the gallery gates behind a switch.
    UnlockRecall {
        map_id: Option<u32>,
    },
    /// Runs Ruby inside the game process and keeps the result for the report.
    Eval {
        code: String,
    },
    OpenDebug,
    Save {
        slot: u32,
    },
}

fn one() -> u32 {
    1
}

/// The value types a game variable can hold. `serde_json::Value` would be the
/// obvious choice, but it has no JSON Schema, and every trainer action is part
/// of the published OpenAPI contract.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Item,
    Weapon,
    Armor,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportQuery {
    pub map_id: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Report {
    pub recall_maps: Vec<RecallMap>,
    pub map_id: Option<u32>,
    pub recall_switches: Vec<u32>,
    pub recall_unlocked: bool,
    pub switch_total: u32,
    pub variable_total: u32,
    pub gold: Option<u64>,
    pub party: Vec<TrainerActor>,
    pub debug_scene: bool,
    pub last_result: Option<EvalResult>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RecallMap {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GalleryQuery {
    pub map_id: Option<u32>,
}

/// One recollection entry of a gallery map, together with the pictures its
/// common event shows. The dashboard turns this into a CG grid; the picture
/// path is the media path the browser can load, and stays absent when the game
/// references a picture file that is not installed.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Gallery {
    pub map_id: Option<u32>,
    pub map_name: Option<String>,
    pub entries: Vec<GalleryEntry>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GalleryEntry {
    pub switch: u32,
    pub event_id: u32,
    pub common_events: Vec<u32>,
    pub title: String,
    pub prompt: String,
    pub unlocked: bool,
    pub pictures: Vec<GalleryPicture>,
    pub audio: GalleryAudio,
    pub timeline: Vec<GalleryFrame>,
}

/// The audio a recollection plays, collected across all of its frames so the
/// dashboard can show what a scene sounds like without stepping through it.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GalleryAudio {
    pub bgm: Vec<GallerySound>,
    pub bgs: Vec<GallerySound>,
    pub se: Vec<GallerySound>,
    pub frames: usize,
    pub scored: bool,
    pub pictures: usize,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GallerySound {
    pub name: String,
    pub path: Option<String>,
}

/// One picture of a recollection with the audio that is running when it appears.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GalleryFrame {
    pub name: String,
    pub path: Option<String>,
    /// Seconds the picture stays on screen in the original scene.
    pub hold: f64,
    pub bgm: Option<GallerySound>,
    pub bgs: Option<GallerySound>,
    pub se: Vec<GallerySound>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GalleryPicture {
    pub name: String,
    pub path: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct TrainerActor {
    pub id: u32,
    pub name: String,
    pub level: u32,
    pub hp: i64,
    pub max_hp: i64,
    pub mp: i64,
    pub max_mp: i64,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EvalResult {
    pub value: Option<String>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Outcome {
    pub error: Option<String>,
    pub report: Report,
    pub observation: Option<Observation>,
}

pub fn apply(engine: &Engine, action: Action) -> Result<Outcome, Failure> {
    if let Action::Eval { code } = &action {
        if code.trim().is_empty() || code.chars().count() > 4096 {
            return Err(Failure::Config("evaluate between 1 and 4096 characters"));
        }
    }
    engine.semantic("trainer", action)
}

pub fn report(engine: &Engine, query: ReportQuery) -> Result<Report, Failure> {
    engine.semantic("trainer-report", query)
}

pub fn gallery(engine: &Engine, query: GalleryQuery) -> Result<Gallery, Failure> {
    engine.semantic("gallery", query)
}
