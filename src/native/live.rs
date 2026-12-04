use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
};
use notify::{RecursiveMode, Watcher};
use tokio::sync::watch;

use super::{engine::Engine, platform};

const OBSERVATION: &str = "live-state.json";
pub const FRAME: &str = "live-frame.rgba";
const BOUNDARY: &str = "lgame-frame";
const MAX_PIXELS: usize = 1920 * 1080;

#[derive(Clone, Default)]
struct Changes {
    state: u64,
    frame: u64,
}

#[derive(Default)]
struct Count {
    file: Option<File>,
    users: usize,
}

struct Demand {
    path: PathBuf,
    count: Mutex<Count>,
}

struct Subscription(Arc<Demand>);

impl Demand {
    fn new(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            count: Mutex::new(Count::default()),
        })
    }

    fn subscribe(self: &Arc<Self>) -> io::Result<Subscription> {
        let mut count = self
            .count
            .lock()
            .map_err(|_| io::Error::other("live subscription lock poisoned"))?;
        if count.users == 0 {
            let file = platform::private_file()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&self.path)?;
            file.try_lock().map_err(io::Error::other)?;
            count.file = Some(file);
        }
        count.users += 1;
        Ok(Subscription(self.clone()))
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Ok(mut count) = self.0.count.lock() {
            count.users -= 1;
            if count.users == 0 {
                count.file = None;
            }
        }
    }
}

pub struct Live {
    _watcher: Mutex<notify::RecommendedWatcher>,
    engine: Engine,
    changes: watch::Receiver<Changes>,
    state: Arc<Demand>,
    frames: Arc<Demand>,
    jpeg: watch::Receiver<Option<Bytes>>,
    shutdown: watch::Sender<bool>,
}

impl Live {
    pub fn start(engine: Engine) -> notify::Result<Arc<Self>> {
        let session = engine.session();
        let (sender, changes) = watch::channel(Changes::default());
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                if event.kind.is_access() {
                    return;
                }
                let state = event.paths.iter().any(|path| named(path, OBSERVATION));
                let frame = event.paths.iter().any(|path| named(path, FRAME));
                if state || frame {
                    sender.send_modify(|changes| {
                        if state {
                            changes.state = changes.state.wrapping_add(1);
                        }
                        if frame {
                            changes.frame = changes.frame.wrapping_add(1);
                        }
                    });
                }
            })?;
        watcher.watch(session, RecursiveMode::NonRecursive)?;
        let (encoded, jpeg) = watch::channel(None);
        tokio::spawn(encode_frames(session.join(FRAME), changes.clone(), encoded));
        let state = Demand::new(session.join("live-state.lock"));
        let frames = Demand::new(session.join("live-frame.lock"));
        let (shutdown, _) = watch::channel(false);
        Ok(Arc::new(Self {
            _watcher: Mutex::new(watcher),
            engine,
            changes,
            state,
            frames,
            jpeg,
            shutdown,
        }))
    }

    pub fn close(&self) {
        self.shutdown.send_replace(true);
    }
}

fn named(path: &Path, file: &str) -> bool {
    path.file_name().is_some_and(|name| name == file)
}

pub async fn events(State(live): State<Arc<Live>>) -> Response {
    let Ok(subscription) = live.state.subscribe() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let feed = async_stream::stream! {
        let _demand = subscription;
        let mut changes = live.changes.clone();
        let mut seen = changes.borrow_and_update().state;
        let status = live.engine.status().ok();
        let supported = status.as_ref().is_none_or(|state| state.semantic_version >= 4);
        let hello = serde_json::json!({ "running": status.is_some(), "streaming": supported });
        yield Ok::<_, std::convert::Infallible>(Event::default().event("connection").data(hello.to_string()));
        if !supported { return; }
        let path = live.engine.session().join(OBSERVATION);
        if status.is_some() {
            if let Ok(data) = tokio::fs::read_to_string(&path).await {
                yield Ok(Event::default().event("observation").data(data));
            }
        }
        let mut shutdown = live.shutdown.subscribe();
        while next_change(&mut changes, &mut shutdown).await {
            let current = changes.borrow_and_update().state;
            if current == seen { continue; }
            seen = current;
            match tokio::fs::read_to_string(&path).await {
                Ok(data) => yield Ok(Event::default().event("observation").data(data)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    yield Ok(Event::default().event("connection").data(r#"{ "running": false, "streaming": true }"#));
                }
                Err(_) => {}
            }
        }
    };
    Sse::new(feed)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

async fn encode_frames(
    path: PathBuf,
    mut changes: watch::Receiver<Changes>,
    encoded: watch::Sender<Option<Bytes>>,
) {
    let mut seen = changes.borrow_and_update().frame;
    while changes.changed().await.is_ok() {
        let current = changes.borrow_and_update().frame;
        if current == seen {
            continue;
        }
        seen = current;
        let path = path.clone();
        if let Ok(frame) = tokio::task::spawn_blocking(move || encode_frame(&path)).await {
            encoded.send_replace(frame.ok());
        }
    }
}

fn encode_frame(path: &Path) -> io::Result<Bytes> {
    use std::io::Read;
    let mut file = File::open(path)?;
    let mut header = [0; 4];
    file.read_exact(&mut header)?;
    let width = u16::from_be_bytes([header[0], header[1]]);
    let height = u16::from_be_bytes([header[2], header[3]]);
    let pixels = usize::from(width) * usize::from(height);
    if pixels == 0 || pixels > MAX_PIXELS {
        return Err(io::Error::other("invalid RGBA frame dimensions"));
    }
    let mut rgba = vec![0; pixels * 4];
    file.read_exact(&mut rgba)?;
    let mut buffer = Vec::new();
    jpeg_encoder::Encoder::new(&mut buffer, 83)
        .encode(&rgba, width, height, jpeg_encoder::ColorType::Rgba)
        .map_err(io::Error::other)?;
    let prefix = format!(
        "--{BOUNDARY}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
        buffer.len()
    );
    let mut part = Vec::with_capacity(prefix.len() + buffer.len() + 2);
    part.extend_from_slice(prefix.as_bytes());
    part.extend_from_slice(&buffer);
    part.extend_from_slice(b"\r\n");
    Ok(part.into())
}

pub async fn frames(State(live): State<Arc<Live>>) -> Response {
    if live
        .engine
        .status()
        .is_ok_and(|state| state.semantic_version < 4)
    {
        return StatusCode::CONFLICT.into_response();
    }
    let Ok(subscription) = live.frames.subscribe() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let stream = async_stream::stream! {
        let _demand = subscription;
        let mut updates = live.jpeg.clone();
        let mut shutdown = live.shutdown.subscribe();
        loop {
            let frame = updates.borrow_and_update().clone();
            if let Some(frame) = frame {
                yield Ok::<_, std::convert::Infallible>(frame);
            }
            if !next_change(&mut updates, &mut shutdown).await { break; }
        }
    };
    (
        [(
            header::CONTENT_TYPE,
            format!("multipart/x-mixed-replace; boundary={BOUNDARY}"),
        )],
        Body::from_stream(stream),
    )
        .into_response()
}

async fn next_change<T>(
    update: &mut watch::Receiver<T>,
    shutdown: &mut watch::Receiver<bool>,
) -> bool {
    if *shutdown.borrow_and_update() {
        return false;
    }
    tokio::select! {
        event = update.changed() => event.is_ok(),
        _ = shutdown.changed() => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_framed_jpeg_and_rejects_invalid_sizes() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path();
        let mut frame = vec![0, 2, 0, 1];
        frame.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
        std::fs::write(path, frame).unwrap();
        let body = encode_frame(path).unwrap();
        assert!(body.starts_with(b"--lgame-frame\r\nContent-Type: image/jpeg\r\n"));
        assert!(body.windows(2).any(|bytes| bytes == b"\xff\xd8"));
        assert!(body.ends_with(b"\xff\xd9\r\n"));
        std::fs::write(path, b"\xff\xff\xff\xff").unwrap();
        assert!(encode_frame(path).is_err());
    }

    #[test]
    fn capture_lock_is_held_until_the_last_subscriber_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let demand = Demand::new(dir.path().join("frames.lock"));
        let first = demand.subscribe().unwrap();
        let second = demand.subscribe().unwrap();
        let probe = File::options()
            .read(true)
            .write(true)
            .open(&demand.path)
            .unwrap();
        drop(first);
        assert!(matches!(
            probe.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        drop(second);
        probe.try_lock().unwrap();
    }
}
