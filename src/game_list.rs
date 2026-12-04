//! `lgame game-list` — 列出白名单根下可运行的 RGSS3 游戏（T0 只读）。

use lilyco::prelude::*;

#[derive(App)]
#[app(
    name = "game-list",
    run = "run_game_list",
    about = "列出白名单游戏根目录下的 RGSS3 游戏（含 Game.exe 或 Game.rgss3a）。只读 (safety T0)。白名单根来自 ~/Games 或 LILYCO_GAME_ROOTS。"
)]
pub struct GameList {}

fn run_game_list(_app: &GameList, ctx: &Context) -> Result<serde_json::Value, AppError> {
    let games = crate::util::list_games();
    let result = serde_json::json!({
        "count": games.len(),
        "games": games,
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_list_runs() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let r = run_game_list(&GameList {}, &Context::new_test(tx)).unwrap();
        assert!(r["count"].is_u64());
    }
}
