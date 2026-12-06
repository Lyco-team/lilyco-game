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
    // Artwork and audio are read-only to the engine and make up most of a game
    // folder, so they are linked rather than duplicated: every session then
    // shares one copy on disk.
    for section in MEDIA_DIRS {
        link_tree(&source.join(section), &stage.path().join(section))?;
    }
    link_tree(&source.join("fonts"), &stage.path().join("Fonts"))?;
    if !cfg!(windows) && !source.join("fonts").is_dir() {
        link_tree(&source.join("Fonts"), &stage.path().join("Fonts"))?;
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

/// Copies `source` into `target`, sharing files instead of duplicating them when
/// both live on the same filesystem.
///
/// RPG Maker games keep their artwork and audio in folders the engine only ever
/// reads, and those folders are most of the install. A session that links them
/// costs a few kilobytes of directory entries instead of gigabytes, so several
/// sessions, several games sharing one resource pack, and a re-prepare after a
/// crash all stay cheap. Anything the link cannot cover (another filesystem, a
/// permission the filesystem refuses) falls back to a real copy, so this is
/// never worse than `copy_tree`.
pub fn link_tree(source: &Path, target: &Path) -> io::Result<()> {
    let kind = match fs::symlink_metadata(source) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if kind.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::hard_link(source, target).is_ok() {
            return Ok(());
        }
        io::copy(&mut File::open(source)?, &mut File::create(target)?)?;
    } else if kind.is_dir() {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            link_tree(&entry.path(), &target.join(entry.file_name()))?;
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

    #[test]
    fn links_media_and_copies_data() {
        let area = tempfile::tempdir().unwrap();
        let source = area.path().join("source");
        let target = area.path().join("target");
        let data = b"scripts".to_vec();
        fs::create_dir_all(source.join("Data")).unwrap();
        fs::write(source.join("Data/Scripts.rvdata2"), &data).unwrap();
        fs::write(source.join("Game.ini"), "Scripts=Data/Scripts.rvdata2").unwrap();
        fs::create_dir_all(source.join("Graphics/Pictures")).unwrap();
        fs::write(source.join("Graphics/Pictures/face.png"), b"art").unwrap();
        fs::create_dir_all(source.join("Audio/BGM")).unwrap();
        fs::write(source.join("Audio/BGM/theme.ogg"), b"music").unwrap();

        assert_eq!(prepare(&source, &target).unwrap(), Version::VxAce);

        let art = target.join("Graphics/Pictures/face.png");
        assert_eq!(fs::read(&art).unwrap(), b"art");
        let source_art = fs::metadata(source.join("Graphics/Pictures/face.png")).unwrap();
        let linked_art = fs::metadata(&art).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(source_art.ino(), linked_art.ino(), "artwork is shared");
            assert_eq!(
                source_art.nlink(),
                2,
                "the game keeps its only other link, so deleting the session cannot lose it"
            );
        }
        #[cfg(not(unix))]
        let _ = (source_art, linked_art);

        // Data is what the engine and the archive unpacker write into, so it
        // stays a private copy.
        let scripts = target.join("Data/Scripts.rvdata2");
        assert_eq!(fs::read(&scripts).unwrap(), data);
        assert_ne!(
            fs::metadata(source.join("Data/Scripts.rvdata2"))
                .unwrap()
                .len(),
            0
        );
        fs::write(&scripts, b"changed").unwrap();
        assert_eq!(
            fs::read(source.join("Data/Scripts.rvdata2")).unwrap(),
            data,
            "writing the session copy must not touch the game folder"
        );
    }
}
