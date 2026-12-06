use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

use alox_48::Value as Ruby;
use flate2::read::ZlibDecoder;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::rgss::Version;

use super::{
    data::Catalog,
    engine::{Engine, Failure},
    package::{self, MEDIA_DIRS},
    semantic::{self, CatalogQuery, Method, MethodCatalog, Observation, SceneInventory},
};

const SCRIPT_LIMIT: u64 = 16 * 1024 * 1024;
const SCRIPT_TOTAL_LIMIT: u64 = 256 * 1024 * 1024;
const DATABASE_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    include_assets: bool,
    include_scripts: bool,
    include_runtime: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            include_assets: false,
            include_scripts: true,
            include_runtime: false,
        }
    }
}

#[derive(Debug, JsonSchema, Serialize)]
pub struct Export {
    pub directory: String,
    pub database_files: usize,
    pub script_count: usize,
    pub runtime_included: bool,
}

#[derive(Serialize)]
struct Script {
    index: usize,
    name: String,
    path: String,
    bytes: u64,
}

pub fn create(
    engine: &Engine,
    catalog: &Catalog,
    openapi: &Value,
    options: Options,
) -> Result<Export, Failure> {
    let runtime = if options.include_runtime {
        Some(capture(engine)?)
    } else {
        None
    };
    let root = catalog.root();
    let exports = engine.session().join("exports");
    match super::platform::private_directory(&exports) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(&exports)?;
            if !metadata.is_dir() {
                return Err(Failure::Config("exports must be a private directory"));
            }
            super::platform::check_private(&metadata)?;
        }
        Err(error) => return Err(error.into()),
    }
    let stage = tempfile::Builder::new()
        .prefix(".dump-")
        .tempdir_in(&exports)?;
    let path = stage.path();

    package::copy_tree(&root.join("Data"), &path.join("Data"))?;
    package::copy_tree(&root.join("Game.ini"), &path.join("Game.ini"))?;
    let version = Version::detect(root).ok_or(Failure::Config(
        "expected Data/Scripts.rxdata, Data/Scripts.rvdata or Data/Scripts.rvdata2",
    ))?;
    let source_scripts = if options.include_scripts {
        let table = version.scripts_path(root).ok_or(Failure::Config(
            "expected Data/Scripts.rxdata, Data/Scripts.rvdata or Data/Scripts.rvdata2",
        ))?;
        scripts(&table, path)?
    } else {
        Vec::new()
    };
    if options.include_assets {
        for name in MEDIA_DIRS.into_iter().chain(["Fonts", "fonts"]) {
            package::copy_tree(&root.join(name), &path.join(name))?;
        }
    }
    let records = catalog.data()?;
    let destination = exports.join(Uuid::new_v4().simple().to_string());
    let report = Export {
        directory: destination.display().to_string(),
        database_files: records.len(),
        script_count: source_scripts.len(),
        runtime_included: runtime.is_some(),
    };
    write(&path.join("openapi.json"), openapi)?;
    write(
        &path.join("action.schema.json"),
        &schemars::schema_for!(semantic::Action),
    )?;
    write(&path.join("data-index.json"), &records)?;
    if options.include_scripts {
        write(&path.join("script-index.json"), &source_scripts)?;
    }
    if let Some(runtime) = runtime {
        write(&path.join("runtime.json"), &runtime)?;
    }
    write(
        &path.join("manifest.json"),
        &serde_json::json!({
            "format_version": 1, "rgss_version": version.number(),
            "rgss_engine": version.label(),
            "database_files": report.database_files, "script_count": report.script_count,
            "assets_included": options.include_assets, "runtime_included": report.runtime_included
        }),
    )?;
    fs::rename(path, destination)?;
    Ok(report)
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), Failure> {
    let mut file = std::io::BufWriter::new(File::create(path)?);
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    Ok(())
}

fn scripts(file: &Path, target: &Path) -> Result<Vec<Script>, Failure> {
    if fs::metadata(file)?.len() > DATABASE_LIMIT {
        return Err(Failure::Config(
            "RGSS script table exceeds the export limit",
        ));
    }
    let bytes = fs::read(file)?;
    let Ruby::Array(rows) = alox_48::from_bytes::<Ruby>(&bytes)
        .map_err(|_| Failure::Config("invalid RGSS script table"))?
    else {
        return Err(Failure::Config("expected an RGSS script array"));
    };
    fs::create_dir(target.join("scripts"))?;
    let mut index = Vec::with_capacity(rows.len());
    let mut total = 0;
    for (position, row) in rows.into_iter().enumerate() {
        let Ruby::Array(row) = row else {
            return Err(Failure::Config("invalid RGSS script record"));
        };
        let name = row
            .get(1)
            .and_then(script_string)
            .ok_or(Failure::Config("invalid RGSS script name"))?;
        let contents = row
            .get(2)
            .and_then(script_string)
            .ok_or(Failure::Config("invalid RGSS script body"))?;
        let name = String::from_utf8_lossy(name).into_owned();
        let path = format!("scripts/{position:04}.rb");
        let mut output = File::create(target.join(&path))?;
        let mut decoder = ZlibDecoder::new(contents).take(SCRIPT_LIMIT + 1);
        let len = std::io::copy(&mut decoder, &mut output)?;
        total += len;
        if len > SCRIPT_LIMIT || total > SCRIPT_TOTAL_LIMIT {
            return Err(Failure::Config(
                "inflated RGSS scripts exceed the export limit",
            ));
        }
        index.push(Script {
            index: position,
            name,
            path,
            bytes: len,
        });
    }
    Ok(index)
}

fn script_string(value: &Ruby) -> Option<&[u8]> {
    match value {
        Ruby::String(string) => Some(&string.data),
        Ruby::Instance(instance) => script_string(&instance.value),
        _ => None,
    }
}

#[derive(Serialize)]
struct Live {
    scenes: SceneInventory,
    observation: Observation,
    methods: Vec<Method>,
}

fn capture(engine: &Engine) -> Result<Live, Failure> {
    let guard = engine.lock()?;
    let scenes = engine.semantic_locked(&guard, "scenes", ())?;
    let mut methods = Vec::new();
    let mut offset = None;
    loop {
        let page: MethodCatalog = engine.semantic_locked(
            &guard,
            "catalog",
            CatalogQuery {
                search: None,
                offset,
            },
        )?;
        methods.extend(page.items);
        let Some(next) = page.next else { break };
        let next = u32::try_from(next).map_err(|_| Failure::Config("invalid method offset"))?;
        if next <= offset.unwrap_or(0) {
            return Err(Failure::Config("engine method index did not advance"));
        }
        offset = Some(next);
    }
    let observation = engine.semantic_locked(&guard, "observe", ())?;
    Ok(Live {
        scenes,
        observation,
        methods,
    })
}
