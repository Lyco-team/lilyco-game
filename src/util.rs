//! 域内共享工具：白名单游戏解析、进程管理。
//! 安全：只接受白名单根目录（默认 ~/Games）下的游戏，不执行任意路径。

use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum Error {
    NotFound(String),
    UnsafePath(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotFound(s) => write!(f, "游戏不存在: {s}"),
            Error::UnsafePath(s) => write!(f, "路径不在白名单内: {s}"),
        }
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// 白名单根目录（默认 ~/Games，可用 `LILYCO_GAME_ROOTS` 覆盖，`:` 分隔）。
pub fn allowed_roots() -> Vec<PathBuf> {
    match std::env::var_os("LILYCO_GAME_ROOTS") {
        Some(v) => std::env::split_paths(&v)
            .filter(|p| p.is_absolute())
            .collect(),
        None => std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|h| vec![PathBuf::from(h).join("Games")])
            .unwrap_or_default(),
    }
}

fn within_roots(path: &Path) -> bool {
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    allowed_roots().iter().any(|root| {
        let r = root.canonicalize().unwrap_or_else(|_| root.clone());
        canon.starts_with(&r)
    })
}

/// 把用户给的游戏名解析为白名单内的游戏目录。
pub fn resolve_game(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err(Error::UnsafePath(name.into()));
    }
    for root in allowed_roots() {
        let candidate = root.join(name);
        if candidate.is_dir() && within_roots(&candidate) {
            return Ok(candidate);
        }
    }
    Err(Error::NotFound(name.into()))
}

/// 在游戏目录内找 Game.exe（最多两层），并校验仍在白名单内。
pub fn find_exe(game_dir: &Path) -> Result<PathBuf> {
    if !within_roots(game_dir) {
        return Err(Error::UnsafePath(game_dir.display().to_string()));
    }
    for depth in [game_dir.to_path_buf(), game_dir.join("Game")] {
        let exe = depth.join("Game.exe");
        if exe.is_file() {
            return Ok(exe);
        }
    }
    Err(Error::NotFound(format!(
        "Game.exe in {}",
        game_dir.display()
    )))
}

/// 扫描白名单根下的游戏（含 Game.exe 或任一 RGSS 归档的目录）。
pub fn list_games() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for root in allowed_roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let exe = p.join("Game.exe").is_file();
            let archive = std::fs::read_dir(&p).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(crate::rgss::Version::is_archive_extension)
                })
            });
            if !exe && !archive {
                continue;
            }
            out.push(serde_json::json!({
                "name": e.file_name().to_string_lossy(),
                "path": p.display().to_string(),
                "has_exe": exe,
                "has_archive": archive,
            }));
        }
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_name() {
        assert!(matches!(resolve_game("../evil"), Err(Error::UnsafePath(_))));
        assert!(matches!(resolve_game("a/b"), Err(Error::UnsafePath(_))));
    }
}
