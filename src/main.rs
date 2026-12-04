//! lgame — 游戏运行域：RGSS3 / Black Souls 本机启动、资源解包、跨平台内核。
//!
//! **「一域一二进制 × 四端」**：同一 `Registry` 渲染 CLI / TUI / Web / MCP。
//!
//! ```bash
//! lgame game-list --root ~/Games/my-game --json
//! lgame unpack --archive Game.rgss3a --out ./extracted          # T0 只读解包
//! lgame launch --game ~/Games/my-game --json                  # T1 需确认（Wine）
//! lgame stop --pid 1234 --json                                   # T1 需确认
//! lgame status --pid 1234 --json
//! lgame --schema / --gui / --tui / --mcp
//! ```
//!
//! 安全分级：
//! - `game-list` / `unpack` / `status` = **T0 只读**
//! - `launch` / `stop` = **T1 需确认**（有副作用），MCP 自动化面默认拒绝
//!
//! 本机 Wine 启动器：`~/bin/play-rpgm`（复用已就绪的 WINEPREFIX + RTP）。

mod game_list;
mod launch;
#[cfg(all(
    feature = "native",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
mod native;
mod rgss;
mod rgss3a;
mod status;
mod stop;
mod unpack;
mod util;

use lilyco::__core::safety::{DenyElevated, Interactive, SafetyPolicy};
use lilyco::prelude::*;
use std::sync::Arc;

pub fn build_registry_with_policy(policy: Arc<dyn SafetyPolicy>) -> Registry {
    let mut reg = Registry::new().with_policy(policy);
    let cmds: Vec<RegisteredCommand> = vec![
        RegisteredCommand::from_app::<game_list::GameList>(),
        RegisteredCommand::from_app::<unpack::Unpack>(),
        RegisteredCommand::from_app::<launch::Launch>(),
        RegisteredCommand::from_app::<stop::Stop>(),
        RegisteredCommand::from_app::<status::Status>(),
    ];
    for c in cmds {
        let name = c.name.clone();
        reg.register(c)
            .unwrap_or_else(|e| panic!("注册命令 `{name}` 失败: {e}"));
    }
    reg
}

pub fn policy_for(backend: lilyco::Backend) -> Arc<dyn SafetyPolicy> {
    match backend {
        lilyco::Backend::Mcp => Arc::new(DenyElevated),
        #[allow(unreachable_patterns)]
        _ => Arc::new(Interactive),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|argument| argument == "--native") {
        #[cfg(all(
            feature = "native",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        ))]
        if let Err(error) = native::run(
            args.into_iter()
                .enumerate()
                .filter_map(|(index, argument)| (index != 1).then_some(argument))
                .collect(),
        ) {
            eprintln!("[lgame] {error}");
            std::process::exit(1);
        }
        #[cfg(not(all(
            feature = "native",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        )))]
        {
            eprintln!("[lgame] --native requires a desktop build with the native feature");
            std::process::exit(1);
        }
        return;
    }
    let backend = lilyco::detect_registry_backend();
    let reg = build_registry_with_policy(policy_for(backend));
    lilyco::run_registry_with("lgame", reg, backend);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_registry() -> Registry {
        build_registry_with_policy(Arc::new(Interactive))
    }

    #[test]
    fn registry_has_expected_commands() {
        let reg = build_registry();
        let names: Vec<String> = reg.iter().map(|c| c.name.clone()).collect();
        for want in ["game-list", "unpack", "launch", "stop", "status"] {
            assert!(
                names.contains(&want.to_string()),
                "missing {want}: {names:?}"
            );
        }
        assert_eq!(reg.iter().count(), 5, "{names:?}");
    }

    #[test]
    fn only_launch_and_stop_are_elevated() {
        use lilyco::__core::safety::SafetyTier;
        let reg = build_registry();
        for c in reg.iter() {
            if c.name == "launch" || c.name == "stop" {
                assert_eq!(c.schema.safety, SafetyTier::Confirm, "{} 必须 T1", c.name);
            } else {
                assert_eq!(c.schema.safety, SafetyTier::ReadOnly, "{} 必须 T0", c.name);
            }
        }
    }

    #[test]
    fn every_command_has_handler_and_tool() {
        let reg = build_registry();
        for c in reg.iter() {
            assert!(c.handler.is_some(), "{} 缺 handler", c.name);
            let t = c.schema.to_openai_tool();
            assert_eq!(t["type"], "function");
            assert_eq!(t["function"]["name"], c.name.as_str());
        }
    }

    #[test]
    fn mcp_denies_t1_but_allows_t0() {
        use lilyco::__core::safety::{GateDecision, GateRequest};
        let reg = build_registry_with_policy(policy_for(lilyco::Backend::Mcp));
        for name in ["launch", "stop"] {
            let c = reg.get(name).unwrap();
            let d = reg.policy().check(GateRequest {
                command: name,
                tier: c.schema.safety,
                args: &serde_json::json!({}),
            });
            assert!(
                matches!(d, GateDecision::Deny(_)),
                "{name} 必须被 MCP 拒绝: {d:?}"
            );
        }
        for name in ["game-list", "status"] {
            let c = reg.get(name).unwrap();
            let d = reg.policy().check(GateRequest {
                command: name,
                tier: c.schema.safety,
                args: &serde_json::json!({}),
            });
            assert_eq!(d, GateDecision::Allow, "{name} 是 T0 必须放行");
        }
    }

    #[test]
    fn registry_manifest_serializable() {
        let reg = build_registry();
        let s = serde_json::to_string(&reg.to_json()).unwrap();
        assert!(s.contains("\"launch\"") && s.contains("\"unpack\""), "{s}");
    }
}
