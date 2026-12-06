use std::{net::SocketAddr, path::Path, sync::Arc};

use axum::{
    extract::{Path as RoutePath, Request, State},
    http::{header, uri::Authority, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use tower_http::services::ServeFile;

use super::{data::Catalog, engine::write_json, live};

const HTML: &str = include_str!("../../web/index.html");
const SCRIPT: &str = include_str!("../../web/app.js");
const LIVE_JS: &str = include_str!("../../web/live.js");
const FRAMES_JS: &str = include_str!("../../web/frames.js");
const PLAY_JS: &str = include_str!("../../web/play.js");
const PLAY_CSS: &str = include_str!("../../web/play.css");
const STYLE: &str = include_str!("../../web/style.css");

pub fn attach(
    mut router: Router,
    catalog: Catalog,
    token: String,
    title: &str,
    subtitle: &str,
    directory: &Path,
    feed: Option<Arc<live::Live>>,
) -> Router {
    if let Some(feed) = feed {
        router = router.merge(
            Router::new()
                .route("/api/live", get(live::events))
                .route("/live-frame", get(live::frames))
                .with_state(feed),
        );
    }
    let token: Arc<str> = token.into();
    let title = escape(title);
    let page = HTML
        .replace("__CAPABILITY__", &token)
        .replace("__GAME_NAME__", &title)
        .replace("__GAME_RUNTIME__", subtitle);
    let media = Router::new()
        .route("/media/{*path}", get(asset))
        .with_state(catalog);
    router
        .merge(media)
        .route_service("/frame.png", ServeFile::new(directory.join("frame.png")))
        .route(
            "/live.js",
            get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], LIVE_JS) }),
        )
        .route(
            "/frames.js",
            get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], FRAMES_JS) }),
        )
        .route(
            "/play.js",
            get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], PLAY_JS) }),
        )
        .route(
            "/play.css",
            get(|| async { ([(header::CONTENT_TYPE, "text/css")], PLAY_CSS) }),
        )
        .route(
            "/",
            get(move || async move { ([(header::CACHE_CONTROL, "no-store")], Html(page)) }),
        )
        .route(
            "/app.js",
            get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], SCRIPT) }),
        )
        .route(
            "/style.css",
            get(|| async { ([(header::CONTENT_TYPE, "text/css")], STYLE) }),
        )
        .layer(middleware::from_fn_with_state(token, local_only))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn local_only(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<Authority>().ok());
    if !host.is_some_and(|value| matches!(value.host(), "localhost" | "127.0.0.1" | "[::1]")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if request.uri().path().starts_with("/api/") {
        let supplied = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        if supplied != Some(token.as_ref()) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        "nosniff".parse().expect("static header"),
    );
    response.headers_mut().insert(
        header::HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin".parse().expect("static header"),
    );
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'"
            .parse()
            .expect("static header"),
    );
    response
}

async fn asset(
    State(catalog): State<Catalog>,
    RoutePath(path): RoutePath<String>,
    request: Request,
) -> Response {
    let Ok(file) = catalog.asset(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match ServeFile::new(file).try_call(request).await {
        Ok(response) => response.into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn serve(
    router: Router,
    address: SocketAddr,
    directory: &Path,
    token: &str,
    feed: Option<Arc<live::Live>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(address).await?;
    write_json(&directory.join("api-token.json"), &token)?;
    eprintln!(
        "Lilyco Game http://{}  OpenAPI /openapi.json",
        listener.local_addr()?
    );
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            if let Some(feed) = feed {
                feed.close();
            }
        })
        .await?;
    Ok(())
}
