//! `lgame unpack` — RGSS3a 资源解包为 Ruby 源码/数据（T0 只读归档）。

use lilyco::prelude::*;
use std::path::PathBuf;

#[derive(App)]
#[app(
    name = "unpack",
    run = "run_unpack",
    about = "解包 RGSS3a 归档内的 rvdata2/图形资源。只读归档、只写输出目录 (safety T0)。archive 必须是白名单根下的 .rgss3a；filter 是可选子串（如 rvdata2 / png）。返回解出文件数、各文件大小与哈希。"
)]
pub struct Unpack {
    /// RGSS3a 归档路径（白名单根下）
    #[arg(about = "Path to a .rgss3a archive under a whitelisted root")]
    archive: PathBuf,

    /// 输出目录
    #[arg(about = "Output directory for extracted files")]
    out: PathBuf,

    /// 名称子串过滤
    #[arg(about = "Optional name substring filter (e.g. rvdata2, png)")]
    filter: Option<String>,
}

fn run_unpack(app: &Unpack, ctx: &Context) -> Result<serde_json::Value, AppError> {
    if !app.archive.is_file() {
        return Err(AppError::InvalidArg(format!(
            "归档不存在: {}",
            app.archive.display()
        )));
    }
    if !crate::util::allowed_roots()
        .iter()
        .any(|r| app.archive.starts_with(r))
    {
        return Err(AppError::InvalidArg("归档不在白名单根下".into()));
    }
    ctx.emit(Progress::Started {
        total: None,
        message: Some(format!("解包 {}", app.archive.display())),
    });

    let mut ar = crate::rgss3a::Archive::open(&app.archive)
        .map_err(|e| AppError::InvalidArg(format!("RGSS3a 解析失败: {e}")))?;

    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let names: Vec<String> = ar
        .entries()
        .iter()
        .map(|e| e.name.clone())
        .filter(|n| app.filter.as_ref().map_or(true, |f| n.contains(f)))
        .collect();
    ctx.emit(Progress::Started {
        total: Some(names.len() as u64),
        message: Some(format!("命中 {} 个条目", names.len())),
    });

    let mut unpacked = Vec::new();
    let mut total_bytes = 0u64;
    for (i, name) in names.iter().enumerate() {
        ctx.tick(i as u64, Some(names.len() as u64), name);
        let data = ar
            .read(name)
            .map_err(|e| AppError::InvalidArg(format!("读取 {name} 失败: {e}")))?;
        let mut h = DefaultHasher::new();
        data.hash(&mut h);
        let hash = format!("{:016x}", h.finish());
        let dest = app.out.join(name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::InvalidArg(format!("建目录失败: {e}")))?;
        }
        std::fs::write(&dest, &data)
            .map_err(|e| AppError::InvalidArg(format!("写入 {name} 失败: {e}")))?;
        total_bytes += data.len() as u64;
        unpacked.push(serde_json::json!({
            "name": name,
            "bytes": data.len(),
            "hash": hash,
        }));
    }

    let result = serde_json::json!({
        "archive": app.archive.display().to_string(),
        "out": app.out.display().to_string(),
        "filter": app.filter,
        "archive_version": ar.version(),
        "entries_total": ar.len(),
        "unpacked": unpacked.len(),
        "total_bytes": total_bytes,
        "files": unpacked,
        "status": "ok",
    });
    ctx.done(result.clone(), 0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_archive(dir: &std::path::Path) -> PathBuf {
        let mut out = Vec::new();
        out.extend_from_slice(b"RGSSAD\0\x03");
        let init: u32 = 0x6343;
        out.extend_from_slice(&init.to_le_bytes());
        let tm = init.wrapping_mul(9).wrapping_add(3);
        let name = b"Data/System.rvdata2";
        let data: &[u8] = &[0x04, 0x08, 0x5b, 0x00, 0x6f, 0x3a, 0xAA];
        let off = (12 + 16 + name.len() + 4) as u32;
        out.extend_from_slice(&(off ^ tm).to_le_bytes());
        out.extend_from_slice(&((data.len() as u32) ^ tm).to_le_bytes());
        out.extend_from_slice(&(0xDEAD_CAFE_u32 ^ tm).to_le_bytes());
        out.extend_from_slice(&((name.len() as u32) ^ tm).to_le_bytes());
        for (i, b) in name.iter().enumerate() {
            out.push(b ^ (tm >> (8 * (i % 4))) as u8);
        }
        out.extend_from_slice(&tm.to_le_bytes());
        let mut m = 0xDEAD_CAFE_u32;
        for chunk in data.chunks(4) {
            let v = u32::from_le_bytes([
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
                chunk.get(3).copied().unwrap_or(0),
            ]);
            let old = m;
            m = m.wrapping_mul(7).wrapping_add(3);
            let enc = v ^ old;
            out.extend_from_slice(&enc.to_le_bytes()[..chunk.len()]);
        }
        let path = dir.join("Game.rgss3a");
        std::fs::write(&path, &out).unwrap();
        path
    }

    #[test]
    fn unpacks_real_archive_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let saved = std::env::var_os("LILYCO_GAME_ROOTS");
        std::env::set_var("LILYCO_GAME_ROOTS", tmp.path());
        let archive = fixture_archive(tmp.path());
        let out = tmp.path().join("out");
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Unpack {
            archive,
            out: out.clone(),
            filter: Some("rvdata2".into()),
        };
        let r = run_unpack(&app, &Context::new_test(tx)).unwrap();
        if let Some(v) = saved {
            std::env::set_var("LILYCO_GAME_ROOTS", v);
        } else {
            std::env::remove_var("LILYCO_GAME_ROOTS");
        }
        assert_eq!(r["status"], "ok");
        assert_eq!(r["unpacked"], 1);
        assert_eq!(r["files"][0]["bytes"], 7);
        assert!(out.join("Data/System.rvdata2").is_file());
    }

    #[test]
    fn rejects_missing_archive() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = Unpack {
            archive: PathBuf::from("/no/such/a.rgss3a"),
            out: PathBuf::from("/tmp/x"),
            filter: None,
        };
        assert!(run_unpack(&app, &Context::new_test(tx)).is_err());
    }
}
