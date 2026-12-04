//! `lgame launch` — 经 Wine 启动白名单游戏（T1 需确认，有副作用）。

use lilyco::prelude::*;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(App)]
#[app(
    name = "launch",
    safety = "t1",
    run = "run_launch",
    about = "Launch a whitelisted RGSS3 game via Wine (play-rpgm). Side-effecting (safety T1): requires human confirmation; MCP automation surface denies it by default. Only game names under ~/Games (or LILYCO_GAME_ROOTS) are accepted — no arbitrary paths. Returns pid and launch command."
)]
pub struct Launch {
    /// 游戏目录名（白名单根下）
    #[arg(about = "Game directory name under a whitelisted root (e.g. blacksouls)")]
    game: String,

    /// Wine 前缀（默认 ~/.wine-rpgm）
    #[arg(about = "WINEPREFIX override (default ~/.wine-rpgm)")]
    wine_prefix: Option<PathBuf>,
}

fn run_launch(app: &Launch, ctx: &Context) -> Result<serde_json::Value, AppError> {
    let game_dir =
        crate::util::resolve_game(&app.game).map_err(|e| AppError::InvalidArg(e.to_string()))?;
    let exe = crate::util::find_exe(&game_dir).map_err(|e| AppError::InvalidArg(e.to_string()))?;
    let prefix = app.wine_prefix.clone().unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".wine-rpgm")
    });

    let child = Command::new("wine")
        .current_dir(exe.parent().unwrap_or(&game_dir))
        .env("WINEPREFIX", &prefix)
        .env("WINEDEBUG", "-all")
        .arg(exe.file_name().unwrap_or_default())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| AppError::InvalidArg(format!("wine 启动失败: {e}")))?;

    let result = serde_json::json!({
        "pid": child.id(),
        "game": app.game,
        "exe": exe.display().to_string(),
        "wine_prefix": prefix.display().to_string(),
        "status": "launched",
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_game_name() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Launch {
            game: "../evil".into(),
            wine_prefix: None,
        };
        assert!(run_launch(&app, &Context::new_test(tx)).is_err());
    }
}
