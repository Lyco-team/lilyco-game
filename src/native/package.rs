use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
};

use super::engine::Failure;
use crate::rgss::Version;
use crate::rgss3a::Archive;

pub const MEDIA_DIRS: [&str; 3] = ["Graphics", "Audio", "Movies"];

pub fn prepare(source: &Path, target: &Path) -> Result<Version, Failure> {
    if fs::symlink_metadata(target).is_ok() {
        return if target.is_dir() && !target.is_symlink() {
            Version::detect(target).ok_or(Failure::Config("invalid prepared game directory"))
        } else {
            Err(Failure::Config("invalid prepared game directory"))
        };
    }
    let parent = target.parent().ok_or(Failure::Config("game directory"))?;
    let stage = tempfile::Builder::new()
        .prefix(".game-")
        .tempdir_in(parent)?;
    copy_tree(&source.join("Data"), &stage.path().join("Data"))?;
    for section in MEDIA_DIRS {
        copy_tree(&source.join(section), &stage.path().join(section))?;
    }
    copy_tree(&source.join("fonts"), &stage.path().join("Fonts"))?;
    if !cfg!(windows) && !source.join("fonts").is_dir() {
        copy_tree(&source.join("Fonts"), &stage.path().join("Fonts"))?;
    }
    let ini = source.join("Game.ini");
    if !ini.is_file() {
        return Err(Failure::Config(
            "Game.ini is required: it names the game's script table and title",
        ));
    }
    fs::copy(&ini, stage.path().join("Game.ini"))?;
    if let Some(archive) = archive(source)? {
        unpack(&archive, stage.path())?;
    }
    let version = Version::detect(stage.path())
        .ok_or_else(|| Failure::Config(missing_scripts(stage.path())))?;
    fs::rename(stage.path(), target)?;
    Ok(version)
}

/// Names the script table the game is missing, and the database files that are
/// present instead, which is what a half-unpacked or wrong-version install looks
/// like.
fn missing_scripts(root: &Path) -> &'static str {
    match Version::detect_data(root) {
        Some(_) => {
            "the game has RGSS data files but no Data/Scripts.rxdata, \
                    Data/Scripts.rvdata or Data/Scripts.rvdata2"
        }
        None => "expected Data/Scripts.rxdata, Data/Scripts.rvdata or Data/Scripts.rvdata2",
    }
}

pub fn archive(source: &Path) -> Result<Option<std::path::PathBuf>, Failure> {
    let mut archives = Vec::new();
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(Version::is_archive_extension)
        {
            archives.push(entry.path());
        }
    }
    if archives.len() > 1 {
        return Err(Failure::Config("multiple RGSS archives in the game folder"));
    }
    Ok(archives.pop())
}

fn unpack(path: &Path, target: &Path) -> Result<(), Failure> {
    let mut archive = Archive::open(path)?;
    let entries: Vec<_> = archive
        .entries()
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        if !seen.insert(entry.to_lowercase()) {
            return Err(Failure::Config(
                "multiple archive files map to the same path",
            ));
        }
        let output = target.join(&entry);
        if output.is_file() {
            continue; // The loose installation takes precedence.
        }
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)?;
        archive.copy_to(&entry, &mut file)?;
    }
    Ok(())
}

pub fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    let kind = match fs::symlink_metadata(source) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if kind.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        io::copy(&mut File::open(source)?, &mut File::create(target)?)?;
    } else if kind.is_dir() {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_an_archived_installation_and_keeps_loose_assets() {
        let area = tempfile::tempdir().unwrap();
        let source = area.path().join("source");
        fs::create_dir_all(source.join("Graphics")).unwrap();
        fs::write(source.join("Game.ini"), b"[Game]\nTitle=Test").unwrap();
        fs::write(source.join("Graphics/icon.png"), b"local fixture").unwrap();
        let database = vec![7; 33_015];
        crate::rgss3a::write_test_archive(
            &source.join("fixture.rgss3a"),
            Version::VxAce.scripts(),
            &database,
        );
        let target = area.path().join("game");
        assert_eq!(prepare(&source, &target).unwrap(), Version::VxAce);
        assert_eq!(
            fs::read(target.join(Version::VxAce.scripts())).unwrap(),
            database
        );
        assert_eq!(
            fs::read(target.join("Graphics/icon.png")).unwrap(),
            b"local fixture"
        );
        assert!(!source.join("Data").exists());
        prepare(&source, &target).unwrap();
    }
}
