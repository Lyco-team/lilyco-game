//! RGSS 版本识别：RGSS1（RPG Maker XP）、RGSS2（VX）、RGSS3（VX Ace）。
//!
//! 三个版本的游戏目录结构只差三个东西：脚本表文件名、数据库文件扩展名、
//! 归档扩展名。mkxp-z 用 `rgssVersion` 1/2/3 选择对应的运行时行为，
//! 这里把那些差异集中成一张表，供打包、导出、数据浏览与启动共用。

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Version {
    /// RPG Maker XP，`Data/Scripts.rxdata`，`.rxdata`，`Game.rgssad`。
    Xp,
    /// RPG Maker VX，`Data/Scripts.rvdata`，`.rvdata`，`Game.rgss2a`。
    Vx,
    /// RPG Maker VX Ace，`Data/Scripts.rvdata2`，`.rvdata2`，`Game.rgss3a`。
    VxAce,
}

impl Version {
    pub const ALL: [Version; 3] = [Version::Xp, Version::Vx, Version::VxAce];

    /// mkxp.json 的 `rgssVersion` 取值。
    pub fn number(self) -> u8 {
        match self {
            Version::Xp => 1,
            Version::Vx => 2,
            Version::VxAce => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Version::Xp => "RGSS1 (RPG Maker XP)",
            Version::Vx => "RGSS2 (RPG Maker VX)",
            Version::VxAce => "RGSS3 (RPG Maker VX Ace)",
        }
    }

    /// `DXRuby`/`Game.ini` 里的引擎库名，仅用于提示信息。
    pub fn engine_library(self) -> &'static str {
        match self {
            Version::Xp => "RGSS104E.dll",
            Version::Vx => "RGSS200E.dll",
            Version::VxAce => "RGSS300.dll",
        }
    }

    /// 脚本表相对路径（解包后游戏目录内）。
    pub fn scripts(self) -> &'static str {
        match self {
            Version::Xp => "Data/Scripts.rxdata",
            Version::Vx => "Data/Scripts.rvdata",
            Version::VxAce => "Data/Scripts.rvdata2",
        }
    }

    /// 数据库文件扩展名（不含点）。
    pub fn data_extension(self) -> &'static str {
        match self {
            Version::Xp => "rxdata",
            Version::Vx => "rvdata",
            Version::VxAce => "rvdata2",
        }
    }

    /// 归档扩展名（不含点），忽略大小写匹配。
    pub fn archive_extension(self) -> &'static str {
        match self {
            Version::Xp => "rgssad",
            Version::Vx => "rgss2a",
            Version::VxAce => "rgss3a",
        }
    }

    /// 任一版本都会接受的数据库扩展名。
    pub fn is_data_extension(extension: &str) -> bool {
        Version::ALL
            .iter()
            .any(|version| extension.eq_ignore_ascii_case(version.data_extension()))
    }

    /// 任一版本都会接受的归档扩展名。
    pub fn is_archive_extension(extension: &str) -> bool {
        Version::ALL
            .iter()
            .any(|version| extension.eq_ignore_ascii_case(version.archive_extension()))
    }

    /// 按脚本表识别解包后的游戏目录。
    pub fn detect(root: &Path) -> Option<Version> {
        Version::ALL
            .into_iter()
            .find(|version| root.join(version.scripts()).is_file())
    }

    /// 按数据库文件扩展名识别，用于脚本表尚未解包的目录。
    pub fn detect_data(root: &Path) -> Option<Version> {
        let entries = std::fs::read_dir(root.join("Data")).ok()?;
        let mut found = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
                continue;
            };
            if let Some(version) = Version::ALL
                .into_iter()
                .find(|version| extension.eq_ignore_ascii_case(version.data_extension()))
            {
                found = Some(version);
            }
        }
        found
    }

    /// 脚本表在 `root` 下的实际文件名，兼容大小写不一致的安装。
    pub fn scripts_path(self, root: &Path) -> Option<PathBuf> {
        let direct = root.join(self.scripts());
        if direct.is_file() {
            return Some(direct);
        }
        let name = Path::new(self.scripts()).file_name()?.to_str()?;
        let entries = std::fs::read_dir(root.join("Data")).ok()?;
        entries.flatten().find_map(|entry| {
            let path = entry.path();
            (path.is_file() && path.file_name()?.eq_ignore_ascii_case(name)).then_some(path)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn recognises_every_script_table() {
        let area = tempfile::tempdir().unwrap();
        for version in Version::ALL {
            let root = area.path().join(version.data_extension());
            fs::create_dir_all(root.join("Data")).unwrap();
            fs::write(root.join(version.scripts()), b"fixture").unwrap();
            assert_eq!(Version::detect(&root), Some(version));
            // The script table alone also matches the data extension of its own
            // generation, so the fallback reports that same generation.
            assert_eq!(Version::detect_data(&root), Some(version));
        }
    }

    #[test]
    fn falls_back_to_data_extensions() {
        let area = tempfile::tempdir().unwrap();
        fs::create_dir_all(area.path().join("Data")).unwrap();
        fs::write(area.path().join("Data/Actors.rvdata"), b"fixture").unwrap();
        assert_eq!(Version::detect(area.path()), None);
        assert_eq!(Version::detect_data(area.path()), Some(Version::Vx));
    }

    #[test]
    fn matches_extensions_case_insensitively() {
        assert!(Version::is_archive_extension("RGSS2A"));
        assert!(Version::is_data_extension("RvData2"));
        assert!(!Version::is_archive_extension("zip"));
    }
}
