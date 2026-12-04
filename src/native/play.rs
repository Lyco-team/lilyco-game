use std::{
    collections::HashMap,
    fs::File,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use super::{
    engine::{Engine, Failure},
    model::{Key, Play, Report, StopReason},
    semantic::{Action, ActionResult, Direction, Observation},
};

type Visits = HashMap<(u32, i32, i32), u32>;

pub fn run(engine: &Engine, database: &Path, input: Play) -> Result<Report, Failure> {
    if !(1..=engine.max_steps()).contains(&input.steps) {
        return Err(Failure::Config(
            "steps exceeds the configured autoplay budget",
        ));
    }
    let guard = engine.lock()?;
    let mut observation: Observation = engine.semantic_locked(&guard, "observe", ())?;
    let start = observation.state.clone();
    let mut report = Report {
        start: start.clone(),
        end: start,
        keys: Vec::new(),
        actions: Vec::new(),
        reason: StopReason::StepLimit,
    };
    let mut visited = Visits::new();
    for _ in 0..input.steps {
        let action = match choose_when_ready(engine, &guard, &mut observation, &mut visited)? {
            Ok(action) => action,
            Err(reason) => {
                report.reason = reason;
                break;
            }
        };
        report.actions.push(action.clone());
        let result: ActionResult = engine.semantic_locked(&guard, "act", action)?;
        observation = result.observation;
        if !result.accepted {
            report.reason = StopReason::InputError;
            break;
        }
    }
    report.end = observation.state;
    store(database, &report)?;
    Ok(report)
}

fn choose_when_ready(
    engine: &Engine,
    guard: &File,
    observation: &mut Observation,
    visited: &mut Visits,
) -> Result<Result<Action, StopReason>, Failure> {
    let deadline = Instant::now() + Duration::from_millis(2_000);
    loop {
        let choice = choose(observation, visited);
        if !matches!(choice, Err(StopReason::WaitingForGame)) || Instant::now() >= deadline {
            return Ok(choice);
        }
        thread::sleep(Duration::from_millis(100));
        *observation = engine.semantic_locked(guard, "observe", ())?;
    }
}

fn choose(observation: &Observation, visited: &mut Visits) -> Result<Action, StopReason> {
    if observation.state.ui.choice {
        return Err(StopReason::Choice);
    }
    if observation
        .actions
        .iter()
        .any(|action| action == "advance_dialogue")
    {
        return Ok(Action::AdvanceDialogue);
    }
    if observation.state.scene == "Scene_Title" {
        let title = observation
            .windows
            .iter()
            .find(|window| window.kind == "Window_TitleCommand");
        let option = title.and_then(|window| {
            window
                .options
                .iter()
                .find(|entry| entry.enabled && entry.code.as_deref() == Some("new_game"))
        });
        return title
            .zip(option)
            .map(|(window, option)| Action::Select {
                window: window.id.clone(),
                option: option.id.clone(),
                overwrite: false,
            })
            .ok_or(StopReason::WaitingForGame);
    }
    let position = observation
        .state
        .player
        .as_ref()
        .ok_or(StopReason::UnsupportedScene)?;
    if !observation.actions.iter().any(|action| action == "move") {
        return Err(StopReason::WaitingForGame);
    }
    *visited
        .entry((position.map_id, position.x, position.y))
        .or_default() += 1;
    position
        .allowed
        .iter()
        .filter_map(map_direction)
        .min_by_key(|(_, dx, dy)| {
            visited
                .get(&(position.map_id, position.x + dx, position.y + dy))
                .copied()
                .unwrap_or(0)
        })
        .map(|(direction, _, _)| Action::Move { direction })
        .ok_or(StopReason::Blocked)
}

fn map_direction(key: &Key) -> Option<(Direction, i32, i32)> {
    match key {
        Key::Up => Some((Direction::Up, 0, -1)),
        Key::Down => Some((Direction::Down, 0, 1)),
        Key::Left => Some((Direction::Left, -1, 0)),
        Key::Right => Some((Direction::Right, 1, 0)),
        Key::Confirm | Key::Cancel => None,
    }
}

fn connect(path: &Path) -> Result<rusqlite::Connection, Failure> {
    let connection = rusqlite::Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(2))?;
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS lgame_runs (id INTEGER PRIMARY KEY, report TEXT NOT NULL);",
    )?;
    Ok(connection)
}

fn store(path: &Path, report: &Report) -> Result<(), Failure> {
    let connection = connect(path)?;
    connection.execute(
        "INSERT INTO lgame_runs (report) VALUES (?1)",
        [serde_json::to_string(report)?],
    )?;
    Ok(())
}

pub fn history(path: &Path) -> Result<Vec<Report>, Failure> {
    let connection = connect(path)?;
    let mut statement =
        connection.prepare("SELECT report FROM lgame_runs ORDER BY id DESC LIMIT 50")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
}
