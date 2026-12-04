//! `lgame status` — 查询游戏进程状态（T0 只读）。

use lilyco::prelude::*;

#[derive(App)]
#[app(
    name = "status",
    run = "run_status",
    about = "Check whether a game PID is still running, by reading /proc/<pid> (read-only, safety T0). Returns { pid, running, name, state }."
)]
pub struct Status {
    /// 游戏进程 PID
    #[arg(about = "Positive numeric PID to inspect")]
    pid: u32,
}

fn run_status(app: &Status, ctx: &Context) -> Result<serde_json::Value, AppError> {
    if app.pid == 0 {
        return Err(AppError::InvalidArg("pid 必须为正整数".into()));
    }
    #[cfg(target_os = "linux")]
    let (running, name, state) = {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", app.pid));
        match stat {
            Ok(s) => {
                let parts: Vec<&str> = s.split_whitespace().collect();
                (
                    true,
                    parts.get(1).unwrap_or(&"?").to_string(),
                    parts.get(2).unwrap_or(&"?").to_string(),
                )
            }
            Err(_) => (false, String::new(), String::new()),
        }
    };
    #[cfg(not(target_os = "linux"))]
    let (running, name, state) = (false, String::new(), String::new());

    let result = serde_json::json!({
        "pid": app.pid,
        "running": running,
        "name": name,
        "state": state,
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn self_pid_is_running() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Status {
            pid: std::process::id(),
        };
        let r = run_status(&app, &Context::new_test(tx)).unwrap();
        assert_eq!(r["running"], true, "{r}");
    }

    #[test]
    fn rejects_zero_pid() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Status { pid: 0 };
        assert!(run_status(&app, &Context::new_test(tx)).is_err());
    }
}
