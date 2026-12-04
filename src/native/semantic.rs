use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    engine::{Engine, Failure},
    model::Snapshot,
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Move {
        direction: Direction,
    },
    Interact {
        event_id: Option<u32>,
    },
    OpenMenu,
    AdvanceDialogue,
    Select {
        window: String,
        option: String,
        #[serde(default)]
        overwrite: bool,
    },
    Cancel {
        window: String,
    },
    SetNumber {
        window: String,
        value: u32,
    },
    EnterText {
        text: String,
    },
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Observation {
    pub state: Snapshot,
    pub actions: Vec<String>,
    pub windows: Vec<WindowState>,
    pub world: Option<World>,
    pub party: Option<Party>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct World {
    pub map_name: String,
    pub facing: Option<Direction>,
    pub running_event: bool,
    pub event_id: Option<u32>,
    pub events: Vec<Event>,
    pub message: String,
    pub choices: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Event {
    pub id: u32,
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
    pub trigger: u8,
    pub distance: u32,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WindowState {
    pub id: String,
    pub kind: String,
    pub selected: Option<i32>,
    pub can_select: bool,
    pub can_cancel: bool,
    pub number: Option<NumberState>,
    pub options: Vec<WindowOption>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct NumberState {
    pub minimum: u32,
    pub maximum: u32,
    pub value: u32,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WindowOption {
    pub id: String,
    pub index: u16,
    pub label: String,
    pub code: Option<String>,
    pub object_id: Option<u32>,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Party {
    pub gold: u64,
    pub members: Vec<Actor>,
    pub inventory: Vec<Item>,
    pub enemies: Vec<Battler>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Battler {
    pub name: String,
    pub hp: i64,
    pub max_hp: i64,
    pub mp: i64,
    pub max_mp: i64,
    pub states: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Actor {
    #[serde(flatten)]
    pub battler: Battler,
    pub id: u32,
    pub level: u32,
    pub skills: Vec<Entry>,
    pub equipment: Vec<Option<Equipment>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Entry {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Equipment {
    #[serde(flatten)]
    pub entry: Entry,
    pub kind: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Item {
    #[serde(flatten)]
    pub equipment: Equipment,
    pub count: u32,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ActionResult {
    pub accepted: bool,
    pub reason: Option<String>,
    pub observation: Observation,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CatalogQuery {
    pub search: Option<String>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct MethodCatalog {
    pub items: Vec<Method>,
    pub total: usize,
    pub next: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Method {
    pub owner: String,
    pub name: String,
    pub singleton: bool,
    pub visibility: String,
    pub parameters: Vec<(String, Option<String>)>,
    pub script: Option<String>,
    pub line: Option<u32>,
}

pub fn observe(engine: &Engine) -> Result<Observation, Failure> {
    engine.semantic("observe", ())
}

pub fn act(engine: &Engine, action: Action) -> Result<ActionResult, Failure> {
    if let Action::EnterText { text } = &action {
        if text.trim().is_empty() || text.chars().count() > 32 || text.chars().any(char::is_control)
        {
            return Err(Failure::Config("enter up to 32 printable characters"));
        }
    }
    engine.semantic("act", action)
}

pub fn catalog(engine: &Engine, query: CatalogQuery) -> Result<MethodCatalog, Failure> {
    engine.semantic("catalog", query)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlagKind {
    Switch,
    Variable,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FlagQuery {
    pub kind: FlagKind,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct FlagPage {
    pub items: Vec<Flag>,
    pub total: usize,
    pub next: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Flag {
    pub id: u32,
    pub name: Option<String>,
    pub value: serde_json::Value,
}

pub fn flags(engine: &Engine, query: FlagQuery) -> Result<FlagPage, Failure> {
    engine.semantic("flags", query)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Destination {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct Route {
    pub map_id: u32,
    pub reachable: bool,
    pub explored: u32,
    pub directions: Vec<Direction>,
}

pub fn route(engine: &Engine, destination: Destination) -> Result<Route, Failure> {
    engine.semantic("route", destination)
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventQuery {
    pub event_id: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EventPage {
    pub map_id: u32,
    pub event_id: u32,
    pub cursor: Option<usize>,
    pub total: usize,
    pub next: Option<usize>,
    pub items: Vec<EventCommand>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EventCommand {
    pub index: usize,
    pub code: u16,
    pub indent: u16,
    pub parameters: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct EventResult {
    pub event: Option<EventPage>,
}

pub fn event(engine: &Engine, query: EventQuery) -> Result<EventResult, Failure> {
    engine.semantic("event", query)
}
