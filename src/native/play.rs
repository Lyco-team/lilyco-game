use std::{collections::HashMap, path::Path};

use super::{
    engine::{Engine, Failure},
    model::{Key, Play, Report, Snapshot, StopReason},
};

pub fn run(engine: &Engine, database: &Path, input: Play) -> Result<Report, Failure> {
    if !(1..=engine.max_steps()).contains(&input.steps) {
        return Err(Failure::Config(
            "steps exceeds the configured autoplay budget",
        ));
    }
    let _guard = engine.lock()?;
    let start = engine.status()?;
    let mut report = Report {
        start: start.clone(),
        end: start,
        keys: Vec::new(),
        reason: StopReason::StepLimit,
    };
    let mut visited = HashMap::new();
    for _ in 0..input.steps {
        let key = match choose(&report.end, &mut visited) {
            Ok(key) => key,
            Err(reason) => {
                report.reason = reason;
                break;
            }
        };
        report.keys.push(key);
        match engine.play_step(key) {
            Ok(state) => report.end = state,
            Err(error) => {
                eprintln!("[lgame] input stopped: {error}");
                report.reason = StopReason::InputError;
                break;
            }
        }
    }
    store(database, &report)?;
    Ok(report)
}

fn choose(
    state: &Snapshot,
    visited: &mut HashMap<(u32, i32, i32), u32>,
) -> Result<Key, StopReason> {
    if state.ui.choice {
        return Err(StopReason::Choice);
    }
    if state.ui.busy || state.scene == "Scene_Title" {
        return Ok(Key::Confirm);
    }
    let pos = state.player.as_ref().ok_or(StopReason::UnsupportedScene)?;
    *visited.entry((pos.map_id, pos.x, pos.y)).or_default() += 1;
    pos.allowed
        .iter()
        .copied()
        .min_by_key(|key| {
            let (dx, dy) = match key {
                Key::Up => (0, -1),
                Key::Down => (0, 1),
                Key::Left => (-1, 0),
                Key::Right => (1, 0),
                _ => (0, 0),
            };
            visited
                .get(&(pos.map_id, pos.x + dx, pos.y + dy))
                .copied()
                .unwrap_or(0)
        })
        .ok_or(StopReason::Blocked)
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
