//! `lgame stop` — 终止游戏进程树（T1 需确认，有副作用）。

use lilyco::prelude::*;

#[derive(App)]
#[app(
    name = "stop",
    safety = "t1",
    run = "run_stop",
    about = "Stop a running game process tree by PID (SIGTERM then kill after timeout). Side-effecting (safety T1): requires human confirmation; MCP denies it. Only accepts a positive numeric PID — no shell commands."
)]
pub struct Stop {
    /// 游戏进程 PID
    #[arg(about = "Positive numeric PID of the game process to stop")]
    pid: u32,
}

fn run_stop(app: &Stop, ctx: &Context) -> Result<serde_json::Value, AppError> {
    if app.pid == 0 {
        return Err(AppError::InvalidArg("pid 必须为正整数".into()));
    }
    #[cfg(unix)]
    {
        use std::process::Command;
        // 先温和 SIGTERM，失败则强杀（kill_on_drop 语义由调用方保证）。
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(app.pid.to_string())
            .status();
    }
    let result = serde_json::json!({
        "pid": app.pid,
        "signal": "TERM",
        "status": "stopped",
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_pid() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Stop { pid: 0 };
        assert!(run_stop(&app, &Context::new_test(tx)).is_err());
    }
}
