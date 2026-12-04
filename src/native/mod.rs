mod backend;
mod data;
mod dump;
mod engine;
mod live;
mod model;
mod package;
mod platform;
mod play;
mod semantic;
mod trainer;
mod web;

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use axum::{
    body,
    http::{header, HeaderMap, HeaderValue, Request},
};
use lilyco::{
    prelude::{DenyElevated, GateDecision, GateRequest, Registry, SafetyPolicy, SafetyTier},
    rapid::{ApiError, Config, Operation, RapidApp},
    Backend,
};
use model::{Name, Play, Settings, Step};
use rapid_core::FieldError;
use tower::ServiceExt;
use uuid::Uuid;

use self::{
    data::{Catalog, Page, Records},
    engine::{Engine, Failure},
};

struct NativePolicy;

impl SafetyPolicy for NativePolicy {
    fn check(&self, request: GateRequest<'_>) -> GateDecision {
        if request.tier == SafetyTier::ReadOnly
            || matches!(
                request.command,
                "native-launch"
                    | "native-step"
                    | "native-play"
                    | "native-stop"
                    | "native-capture"
                    | "native-name"
                    | "game-act"
                    | "game-dump"
                    | "game-trainer"
            )
        {
            return GateDecision::Allow;
        }
        DenyElevated.check(request)
    }
}

pub fn run(args: Vec<String>) -> Result<(), Box<dyn Error>> {
    let settings_file = settings_path()?;
    let settings: Settings = toml::from_str(&fs::read_to_string(settings_file)?)?;
    let rapid = Config::load(&settings.rapid)?;
    if !rapid.http.address.ip().is_loopback() {
        return Err("lgame requires a loopback Rapid listener".into());
    }
    let engine = Engine::new(settings)?;
    let rtp = engine.rtp_root().ok();
    let catalog = Catalog::with_rtp(&engine.catalog_root()?, rtp.as_deref())?;
    let state_dir = engine.session().to_path_buf();
    let database = state_dir.join("runs.sqlite3");
    let mut rapid = rapid;
    rapid.storage.path = database.clone();
    let dashboard = args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--dashboard" | "--http"));
    let runtime = tokio::runtime::Runtime::new()?;
    let feed = runtime.block_on(async {
        dashboard
            .then(|| live::Live::start(engine.clone()))
            .transpose()
    })?;
    let schema = Arc::new(OnceLock::new());
    let title = engine.title();
    let rgss = engine
        .quick_version()
        .map(|version| version.label().to_string());
    let api = operations(engine, catalog.clone(), database, schema.clone())?;
    let token = Uuid::new_v4().simple().to_string();
    let application = runtime.block_on(api.connect(&rapid))?;
    let openapi = runtime.block_on(read_openapi(application.router()))?;
    schema
        .set(openapi)
        .map_err(|_| "game OpenAPI already initialized")?;
    let application = application
        .map_router(|router| {
            web::attach(
                router,
                catalog,
                token.clone(),
                &title,
                &rgss.clone().unwrap_or_default(),
                &state_dir,
                feed.clone(),
            )
        })
        .with_credentials(local_headers(&token)?);

    if dashboard {
        return Ok(runtime.block_on(web::serve(
            application.router(),
            rapid.http.address,
            &state_dir,
            &token,
            feed,
        ))?);
    }

    let mut registry = Registry::new().with_policy(Arc::new(NativePolicy));
    application.register_commands(&mut registry)?;
    match lilyco::detect_registry_backend() {
        Backend::Mcp => lilyco::serve_mcp(registry),
        Backend::Web => lilyco::run_web_registry("lgame", registry),
        Backend::Cli => lilyco::run_cli_registry_from("lgame", registry, args),
        _ => lilyco::run_tui_registry("lgame", registry),
    }
    Ok(())
}

async fn read_openapi(router: axum::Router) -> Result<serde_json::Value, Box<dyn Error>> {
    let response = router
        .oneshot(Request::get("/openapi.json").body(body::Body::empty())?)
        .await?;
    if !response.status().is_success() {
        return Err("Rapid OpenAPI is unavailable".into());
    }
    let bytes = body::to_bytes(response.into_body(), 4 * 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn settings_path() -> Result<PathBuf, Box<dyn Error>> {
    if let Some(path) = std::env::var_os("LGAME_CONFIG") {
        return Ok(path.into());
    }
    let platform_root = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
    };
    let root = platform_root
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or("set LGAME_CONFIG to the path of the local game configuration")?;
    let root = root.join("lilyco-game");
    let default = root.join("game.toml");
    if default.exists() {
        return Ok(default);
    }
    // Older installations used a title-specific file name; keep reading it when present.
    let legacy = root.join("blacksouls.toml");
    if legacy.exists() {
        return Ok(legacy);
    }
    Ok(default)
}

fn local_headers(token: &str) -> Result<HeaderMap, axum::http::header::InvalidHeaderValue> {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, HeaderValue::from_static("localhost"));
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}"))?,
    );
    Ok(headers)
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, ApiError> {
    match tokio::task::spawn_blocking(job).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            eprintln!("[lgame] {error}");
            let (field, reason) = match error {
                Failure::NotRunning => ("session", "Start the native game first"),
                Failure::Busy => ("session", "Another task is controlling the game"),
                Failure::Timeout(_) => ("session", "Native engine timed out"),
                Failure::Exited(_) => ("session", "Native engine exited"),
                Failure::Config(reason) => ("input", reason),
                Failure::Game(reason) if reason == "The name is too long for this game" => {
                    ("name", "The name is too long for the current game screen")
                }
                Failure::Game(_) => ("input", "The game rejected that input"),
                // The detail (which engine, which pid) is already on stderr above.
                Failure::Engine(_) => (
                    "engine",
                    "That engine has no Lilyco bridge, so it cannot be driven over the API",
                ),
                Failure::Stopped => (
                    "session",
                    "The engine has no bridge; its process was stopped",
                ),
                _ => ("local", "Local game operation failed. Check the lgame log"),
            };
            Err(ApiError::Invalid(FieldError { field, reason }))
        }
        Err(error) => {
            eprintln!("[lgame] {error}");
            Err(ApiError::Invalid(FieldError {
                field: "local",
                reason: "Local task failed",
            }))
        }
    }
}

fn operations(
    engine: Engine,
    catalog: Catalog,
    database: PathBuf,
    schema: Arc<OnceLock<serde_json::Value>>,
) -> Result<RapidApp, Box<dyn Error>> {
    let mut api = RapidApp::new();
    add_semantic_actions(&mut api, engine.clone())?;
    add_actions(&mut api, engine.clone(), &database)?;
    let export_catalog = catalog.clone();
    api.post_json(
        Operation::new(
            "game-dump",
            "Export local RGSS data, script sources and the complete game API schema",
        ),
        "/api/game/dump",
        move |input: dump::Options| {
            let engine = engine.clone();
            let catalog = export_catalog.clone();
            let schema = schema.clone();
            blocking(move || {
                let openapi = schema
                    .get()
                    .ok_or(Failure::Config("game OpenAPI is unavailable"))?;
                dump::create(&engine, &catalog, openapi, input)
            })
        },
    )?;
    let data = catalog.clone();
    api.get(
        Operation::new("game-data", "List RGSS data files"),
        "/api/data",
        move || {
            let data = data.clone();
            blocking(move || data.data())
        },
    )?;
    let data = catalog.clone();
    api.get_query(
        Operation::new("game-records", "Read records from an RGSS data file"),
        "/api/records",
        move |query: Records| {
            let data = data.clone();
            blocking(move || data.records(query))
        },
    )?;
    api.get_query(
        Operation::new("game-assets", "Search local image, audio and video assets"),
        "/api/assets",
        move |query: Page| {
            let catalog = catalog.clone();
            blocking(move || catalog.assets(query))
        },
    )?;
    let history = database.clone();
    api.get(
        Operation::new("game-history", "Read recent autoplay runs"),
        "/api/history",
        move || {
            let history = history.clone();
            blocking(move || play::history(&history))
        },
    )?;
    Ok(api)
}

fn add_actions(api: &mut RapidApp, engine: Engine, database: &Path) -> Result<(), Box<dyn Error>> {
    let naming = engine.clone();
    api.post_json(
        Operation::new("native-name", "Submit a name at the open name-entry screen"),
        "/api/name",
        move |input: Name| {
            let naming = naming.clone();
            blocking(move || naming.enter_name(input.name))
        },
    )?;
    let action = engine.clone();
    api.post_json(
        Operation::new("native-capture", "Capture the running game frame"),
        "/api/capture",
        move |(): ()| {
            let action = action.clone();
            blocking(move || action.capture())
        },
    )?;
    let action = engine.clone();
    api.get(
        Operation::new("native-status", "Read the running game state"),
        "/api/status",
        move || {
            let action = action.clone();
            blocking(move || action.status())
        },
    )?;
    let runtime = engine.clone();
    api.get(
        Operation::new(
            "game-runtime",
            "Read the RGSS generation of the configured game and the script, data and archive names it uses",
        ),
        "/api/game/runtime",
        move || {
            let runtime = runtime.clone();
            blocking(move || runtime.runtime())
        },
    )?;
    let action = engine.clone();
    api.post_json(
        Operation::new("native-launch", "Start the local game on mkxp-z"),
        "/api/launch",
        move |(): ()| {
            let action = action.clone();
            blocking(move || action.launch())
        },
    )?;
    let action = engine.clone();
    api.post_json(
        Operation::new("native-step", "Send one button to the managed game"),
        "/api/step",
        move |input: Step| {
            let action = action.clone();
            blocking(move || action.step(input))
        },
    )?;
    let action = engine.clone();
    let db = database.to_path_buf();
    api.post_json(
        Operation::new(
            "native-play",
            "Automatically explore until a choice, scene or step limit",
        ),
        "/api/play",
        move |input: Play| {
            let action = action.clone();
            let db = db.clone();
            blocking(move || play::run(&action, &db, input))
        },
    )?;
    api.post_json(
        Operation::new("native-stop", "Close the managed game window"),
        "/api/stop",
        move |(): ()| {
            let engine = engine.clone();
            blocking(move || engine.stop())
        },
    )?;
    Ok(())
}

fn add_semantic_actions(api: &mut RapidApp, engine: Engine) -> Result<(), Box<dyn Error>> {
    let reader = engine.clone();
    api.get(Operation::new("game-observe", "Read live scene, enabled actions, dialogue, nearby events, party and active menu or battle options"), "/api/game/observe", move || {
        let reader = reader.clone();
        blocking(move || semantic::observe(&reader))
    })?;
    let actor = engine.clone();
    api.post_json(Operation::new("game-act", "Execute a native RGSS action using current window, option or control IDs from game-observe"), "/api/game/act", move |input: semantic::Action| {
        let actor = actor.clone();
        blocking(move || semantic::act(&actor, input))
    })?;
    let scenes = engine.clone();
    api.get(
        Operation::new("game-scenes", "List the scenes loaded by the native game"),
        "/api/game/scenes",
        move || {
            let scenes = scenes.clone();
            blocking(move || semantic::scenes(&scenes))
        },
    )?;
    let windows = engine.clone();
    api.get_query(
        Operation::new(
            "game-window",
            "Read a page of options for an active game window",
        ),
        "/api/game/window",
        move |input: semantic::WindowQuery| {
            let windows = windows.clone();
            blocking(move || semantic::window(&windows, input))
        },
    )?;
    let pathfinder = engine.clone();
    api.get_query(
        Operation::new(
            "game-route",
            "Plan a route to a tile on the live map without moving the player",
        ),
        "/api/game/route",
        move |input: semantic::Destination| {
            let engine = pathfinder.clone();
            blocking(move || semantic::route(&engine, input))
        },
    )?;
    let flags = engine.clone();
    api.get_query(
        Operation::new(
            "game-flags",
            "Read game switches or variables with their editor labels",
        ),
        "/api/game/flags",
        move |input: semantic::FlagQuery| {
            let flags = flags.clone();
            blocking(move || semantic::flags(&flags, input))
        },
    )?;
    let events = engine.clone();
    api.get_query(
        Operation::new(
            "game-event",
            "Read RGSS event commands and branch conditions; omit event_id for the running event",
        ),
        "/api/game/event",
        move |input: semantic::EventQuery| {
            let events = events.clone();
            blocking(move || semantic::event(&events, input))
        },
    )?;
    let reporter = engine.clone();
    let gallery = engine.clone();
    let searcher = engine.clone();
    api.get_query(Operation::new("game-engine-api", "Search the live RGSS method index, including custom game scripts; returns signatures and script locations"), "/api/game/engine-api", move |input: semantic::CatalogQuery| {
        let searcher = searcher.clone();
        blocking(move || semantic::catalog(&searcher, input))
    })?;
    let changer = engine.clone();
    api.post_json(
        Operation::new(
            "game-trainer",
            "Change the running game: switches, variables, gold, items, actors, teleport, common events, recollection unlocks, Ruby evaluation and saves",
        ),
        "/api/game/trainer",
        move |input: trainer::Action| {
            let changer = changer.clone();
            blocking(move || trainer::apply(&changer, input))
        },
    )?;
    api.get_query(
        Operation::new(
            "game-trainer-report",
            "Read the recollection rooms, the switches that gate them, party state and the last Ruby result",
        ),
        "/api/game/trainer",
        move |input: trainer::ReportQuery| {
            let reporter = reporter.clone();
            blocking(move || trainer::report(&reporter, input))
        },
    )?;
    api.get_query(
        Operation::new(
            "game-gallery",
            "Read a recollection gallery: every switch-gated entry of the recollection map with the pictures its common event shows",
        ),
        "/api/game/gallery",
        move |input: trainer::GalleryQuery| {
            let gallery = gallery.clone();
            blocking(move || trainer::gallery(&gallery, input))
        },
    )?;
    Ok(())
}
