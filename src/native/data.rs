use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use alox_48::Value as Ruby;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::engine::Failure;
use crate::rgss::Version;

const BROWSE_LIMIT: usize = 100;
const MAX_FILE: u64 = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct Catalog {
    root: PathBuf,
    rtp: Option<PathBuf>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Item {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub search: Option<String>,
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Records {
    pub file: String,
    pub offset: Option<usize>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Slice<T> {
    pub items: Vec<T>,
    pub next: Option<usize>,
    pub total: usize,
}

impl Catalog {
    #[allow(dead_code)]
    pub fn new(root: &Path) -> Result<Self, Failure> {
        Self::with_rtp(root, None)
    }

    /// A game ships its own art and audio but borrows the shared runtime assets
    /// from the engine's package. Those files are addressed with an "rtp/"
    /// prefix, which is resolved against the package instead of the game.
    pub fn with_rtp(root: &Path, rtp: Option<&Path>) -> Result<Self, Failure> {
        Ok(Self {
            root: fs::canonicalize(root)?,
            rtp: rtp.map(fs::canonicalize).transpose()?,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub fn data(&self) -> Result<Vec<Item>, Failure> {
        let mut found = Vec::new();
        self.walk(&self.root.join("Data"), &mut found, |path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(Version::is_data_extension)
        })?;
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found)
    }

    pub fn assets(&self, page: Page) -> Result<Slice<Item>, Failure> {
        let mut found = Vec::new();
        for name in ["Graphics", "Audio", "Movies"] {
            let directory = self.root.join(name);
            if directory.is_dir() {
                self.walk(&directory, &mut found, |path| media_type(path).is_some())?;
            }
        }
        if let Some(search) = page.search {
            let search = search.to_lowercase();
            found.retain(|item| item.path.to_lowercase().contains(&search));
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(slice(found, page.offset.unwrap_or(0)))
    }

    pub fn records(&self, request: Records) -> Result<Slice<Value>, Failure> {
        let file = self.resolve(&request.file)?;
        if !file.starts_with(self.root.join("Data"))
            || !file
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(Version::is_data_extension)
            || fs::metadata(&file)?.len() > MAX_FILE
        {
            return Err(Failure::Config(
                "expected a local RGSS database file under Data",
            ));
        }
        let bytes = fs::read(file)?;
        let value = alox_48::from_bytes::<Ruby>(&bytes)
            .map_err(|_| Failure::Config("could not parse this Ruby Marshal data file"))?;
        let offset = request.offset.unwrap_or(0);
        // Script bodies are compressed byte strings. The records show their metadata.
        let scripts = Path::new(&request.file)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                name.eq_ignore_ascii_case("Scripts.rxdata")
                    || name.eq_ignore_ascii_case("Scripts.rvdata")
                    || name.eq_ignore_ascii_case("Scripts.rvdata2")
            });
        match value {
            Ruby::Array(values) => {
                let total = values.len();
                let items = values.iter().enumerate().skip(offset).take(BROWSE_LIMIT)
                    .map(|(id, value)| json!({"id": id, "value": if scripts { script(value) } else { inspect(value, 0) }}))
                    .collect::<Vec<_>>();
                Ok(Slice {
                    next: (offset + items.len() < total).then_some(offset + items.len()),
                    items,
                    total,
                })
            }
            Ruby::Hash(values) => {
                let total = values.len();
                let items = values
                    .iter()
                    .skip(offset)
                    .take(BROWSE_LIMIT)
                    .map(|(key, value)| json!({"id": inspect(key, 0), "value": inspect(value, 0)}))
                    .collect::<Vec<_>>();
                Ok(Slice {
                    next: (offset + items.len() < total).then_some(offset + items.len()),
                    items,
                    total,
                })
            }
            value => Ok(slice(
                vec![json!({"id": 0, "value": inspect(&value, 0)})],
                offset,
            )),
        }
    }

    pub fn asset(&self, path: &str) -> Result<PathBuf, Failure> {
        let (base, path) = match path.strip_prefix("rtp/") {
            Some(rest) => (
                self.rtp
                    .as_deref()
                    .ok_or(Failure::Config("this game has no runtime package"))?,
                rest,
            ),
            None => (self.root.as_path(), path),
        };
        let file = resolve_in(base, path)?;
        if ["Graphics", "Audio", "Movies"]
            .iter()
            .any(|name| file.starts_with(base.join(name)))
            && media_type(&file).is_some()
        {
            return Ok(file);
        }
        Err(Failure::Config("expected a supported game media file"))
    }

    fn resolve(&self, path: &str) -> Result<PathBuf, Failure> {
        resolve_in(&self.root, path)
    }

    fn walk(
        &self,
        directory: &Path,
        found: &mut Vec<Item>,
        accept: impl Fn(&Path) -> bool + Copy,
    ) -> Result<(), Failure> {
        if fs::symlink_metadata(directory)?.file_type().is_symlink() {
            return Ok(());
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                self.walk(&path, found, accept)?;
            } else if kind.is_file() && accept(&path) {
                let relative = path
                    .strip_prefix(&self.root)
                    .map_err(|_| Failure::Config("game file is outside its root"))?;
                found.push(Item {
                    path: relative
                        .iter()
                        .map(|part| part.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/"),
                    bytes: entry.metadata()?.len(),
                });
            }
        }
        Ok(())
    }
}

fn resolve_in(base: &Path, path: &str) -> Result<PathBuf, Failure> {
    if Path::new(path).components().count() < 2
        || !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(Failure::Config("invalid game file path"));
    }
    let file = fs::canonicalize(base.join(path))?;
    let section = Path::new(path)
        .components()
        .next()
        .ok_or(Failure::Config("missing asset section"))?;
    if !file.starts_with(base.join(section.as_os_str())) || !file.is_file() {
        return Err(Failure::Config("game file is outside its declared section"));
    }
    Ok(file)
}

fn slice<T>(items: Vec<T>, offset: usize) -> Slice<T> {
    let total = items.len();
    let items = items
        .into_iter()
        .skip(offset)
        .take(BROWSE_LIMIT)
        .collect::<Vec<_>>();
    let end = offset + items.len();
    Slice {
        items,
        next: (end < total).then_some(end),
        total,
    }
}

fn media_type(file: &Path) -> Option<()> {
    let extension = file.extension()?.to_str()?.to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ogg"
            | "wav"
            | "mp3"
            | "m4a"
            | "flac"
            | "mp4"
            | "webm"
    )
    .then_some(())
}

fn script(value: &Ruby) -> Value {
    let Ruby::Array(fields) = value else {
        return Value::Null;
    };
    json!({
        "name": fields.get(1).map(|value| inspect(value, 0)),
        "compressed_bytes": fields.get(2).and_then(Ruby::as_string).map(|value| value.data.len())
    })
}

fn inspect(value: &Ruby, depth: u8) -> Value {
    if depth > 6 {
        return json!({"truncated": true});
    }
    let next = depth + 1;
    match value {
        Ruby::Nil => Value::Null,
        Ruby::Bool(value) => json!(value),
        Ruby::Fixnum(value) => json!(i32::from(*value)),
        Ruby::Float(value) => json!(value),
        Ruby::Symbol(value) => json!(value.as_str()),
        Ruby::String(value) => json!(String::from_utf8_lossy(&value.data)),
        Ruby::Array(values) => {
            json!({"total": values.len(), "items": values.iter().take(40).map(|value| inspect(value, next)).collect::<Vec<_>>() })
        }
        Ruby::Hash(values) => {
            json!({"total": values.len(), "entries": values.iter().take(40).map(|(key, value)| (inspect(key, next), inspect(value, next))).collect::<Vec<_>>() })
        }
        Ruby::Object(object) => {
            let fields = object
                .fields
                .iter()
                .map(|(key, value)| (key.as_str().to_owned(), inspect(value, next)))
                .collect::<serde_json::Map<_, _>>();
            json!({"class": object.class.as_str(), "fields": fields})
        }
        Ruby::Instance(instance) => inspect(&instance.value, next),
        Ruby::Userdata(data) => json!({"class": data.class.as_str(), "bytes": data.data.len()}),
        Ruby::UserClass { class, value }
        | Ruby::UserMarshal { class, value }
        | Ruby::Data { class, value } => {
            json!({"class": class.as_str(), "value": inspect(value, next)})
        }
        Ruby::Extended { module, value } => {
            json!({"module": module.as_str(), "value": inspect(value, next)})
        }
        Ruby::Class(value) | Ruby::Module(value) => json!(value.as_str()),
        Ruby::RbStruct(value) => json!({"opaque":"ruby_struct","members":value.fields.len()}),
        Ruby::Regex { flags, .. } => json!({"opaque":"regex","flags":flags}),
        Ruby::Bignum(value) => json!(value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_marshal_data_without_loading_game_scripts() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir(root.join("Data")).unwrap();
        let content = Ruby::Array(vec![Ruby::Nil, Ruby::String("Starter item".into())]);
        fs::write(
            root.join("Data/Items.rvdata2"),
            alox_48::to_bytes(&content).unwrap(),
        )
        .unwrap();
        let catalog = Catalog::new(root).unwrap();
        assert_eq!(catalog.data().unwrap()[0].path, "Data/Items.rvdata2");

        let page = catalog
            .records(Records {
                file: "Data/Items.rvdata2".into(),
                offset: Some(1),
            })
            .unwrap();
        assert_eq!(page.total, 2);
        assert_eq!(page.items[0]["value"], "Starter item");
    }

    #[cfg(unix)]
    #[test]
    fn media_does_not_follow_symlinks_outside_its_section() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        fs::create_dir(root.join("Graphics")).unwrap();
        fs::write(root.join("outside.png"), b"private").unwrap();
        std::os::unix::fs::symlink(root.join("outside.png"), root.join("Graphics/alias.png"))
            .unwrap();
        let catalog = Catalog::new(root).unwrap();
        assert!(catalog.asset("Graphics/alias.png").is_err());
        assert!(catalog.asset("Graphics/../outside.png").is_err());
        assert_eq!(
            catalog
                .assets(Page {
                    search: None,
                    offset: None
                })
                .unwrap()
                .total,
            0
        );
    }
}
