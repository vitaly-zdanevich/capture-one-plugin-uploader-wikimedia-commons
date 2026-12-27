//! A short-lived, loopback-only review form for exports supplied by Capture One.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod commons;
mod page;
mod photo;
mod store;
mod vault;

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use commons::{Commons, Outcome, Submission};
use page::Rename;
use photo::{Extension, Photo};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, path::PathBuf, process::Command, sync::Arc, time::Duration};
use tokio::sync::{Mutex, Notify};
use tokio_util::io::ReaderStream;

/// The client can only select an index from this immutable list, never a local path.
struct Session {
    photos: Vec<Photo>,
    skipped: Vec<String>,
    http: reqwest::Client,
    root: PathBuf,
    signed_in: Mutex<Option<(reqwest::Client, commons::Auth)>>,
    close: Notify,
    activity: Notify,
}

type Shared = Arc<Session>;
type Reply<T> = Result<T, (StatusCode, String)>;

fn invalid(error: anyhow::Error) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, error.to_string())
}

impl Session {
    /// With no arguments restore interrupted drafts. Opening the same export
    /// from Capture One also restores its draft, identified by exact bytes.
    fn load(paths: impl Iterator<Item = PathBuf>, root: PathBuf) -> Result<Self> {
        let mut photos = Vec::new();
        let mut skipped = Vec::new();
        let mut paths = paths.map(|path| (path, None)).collect::<Vec<_>>();
        if paths.is_empty() {
            paths.extend(
                store::pending(&root)
                    .into_iter()
                    .map(|(p, hash)| (p, Some(hash))),
            );
        }
        for (path, expected) in paths {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            match Photo::read(path) {
                Ok(photo) if expected.is_some_and(|hash| hash != photo.sha1) => skipped.push(
                    format!("{name} — export changed since the draft was saved."),
                ),
                Ok(photo) if photos.iter().any(|p: &Photo| p.sha1 == photo.sha1) => skipped.push(
                    format!("{name} — identical to another export in this batch."),
                ),
                Ok(photo) => photos.push(photo),
                Err(error) => skipped.push(format!("{name} — {error}")),
            }
        }
        if photos.is_empty() && skipped.is_empty() {
            skipped.push(
                "Export a JPEG, PNG or TIFF from Capture One and choose Commons Uploader under Open With."
                    .into(),
            );
        }
        Ok(Self {
            photos,
            skipped,
            root,
            http: commons::client()?,
            signed_in: Mutex::new(None),
            close: Notify::new(),
            activity: Notify::new(),
        })
    }

    fn photo(&self, id: usize) -> Reply<&Photo> {
        self.photos
            .get(id)
            .ok_or((StatusCode::NOT_FOUND, "Unknown export.".into()))
    }

    fn path(&self, photo: &Photo, kind: &str) -> PathBuf {
        self.root.join(format!("{}.{kind}", photo.sha1))
    }

    fn recent(&self) -> Vec<String> {
        store::load(&self.root.join("categories.json")).unwrap_or_default()
    }

    fn remember(&self, names: &[String]) -> Result<()> {
        let mut recent = self.recent();
        for name in names {
            let name = page::category(name);
            recent.retain(|c| !c.eq_ignore_ascii_case(&name));
            recent.insert(0, name);
        }
        recent.truncate(50);
        store::save(&self.root.join("categories.json"), &recent)
    }
}

#[derive(serde::Serialize, Deserialize)]
struct Account {
    username: String,
    bot: bool,
}

async fn list(State(session): State<Shared>) -> Json<Value> {
    let drafts: Vec<_> = session
        .photos
        .iter()
        .map(|p| store::load::<store::Draft>(&session.path(p, "draft")).map(|d| d.page))
        .collect();
    let saved: Option<Account> = store::load(&session.root.join("account.json"));
    let active = session.signed_in.lock().await;
    Json(
        json!({"photos":session.photos,"skipped":session.skipped,"recent":session.recent(),"drafts":drafts,
        "saved":saved, "canRemember":cfg!(any(windows,target_os="macos")),
        "active":active.as_ref().map(|(_, auth)|&auth.account)}),
    )
}

/// Persist editable metadata only. The server supplies the trusted local path.
async fn draft(
    State(s): State<Shared>,
    Path(id): Path<usize>,
    Json(page): Json<page::Page>,
) -> Reply<()> {
    let photo = s.photo(id)?;
    store::save(
        &s.path(photo, "draft"),
        &store::Draft {
            path: photo.path.clone(),
            page,
        },
    )
    .map_err(invalid)
}

async fn discard(State(s): State<Shared>, Path(id): Path<usize>) -> Reply<()> {
    let photo = s.photo(id)?;
    for kind in ["draft", "stash"] {
        store::remove(&s.path(photo, kind)).map_err(invalid)?;
    }
    Ok(())
}

async fn signin(
    State(s): State<Shared>,
    Json(mut login): Json<commons::Login>,
) -> Reply<Json<String>> {
    let mut state = s.signed_in.lock().await;
    login.username = login.username.trim().to_owned();
    if login.username.contains(char::is_control) {
        return Err((StatusCode::BAD_REQUEST, "Check the username.".into()));
    }
    let path = s.root.join("account.json");
    let previous = store::load::<Account>(&path);
    if login.password.is_empty()
        && previous
            .as_ref()
            .is_some_and(|a| a.username == login.username && a.bot == login.bot)
    {
        login.password = vault::read(&login.username)
            .context("Could not read the saved password. Enter it again.")
            .map_err(invalid)?;
    }
    let client = commons::client().map_err(invalid)?;
    let auth = Commons::new(&client).login(&login).await.map_err(invalid)?;
    if login.remember {
        if let Some(old) = previous
            && old.username != login.username
        {
            vault::forget(&old.username).map_err(invalid)?;
        }
        vault::save(&login.username, &login.password)
            .context("Could not save the password. Uncheck Remember me and try again.")
            .map_err(invalid)?;
        store::save(
            &path,
            &Account {
                username: login.username,
                bot: login.bot,
            },
        )
        .map_err(invalid)?;
    }
    let name = auth.account.clone();
    *state = Some((client, auth));
    Ok(Json(name))
}

async fn forget(State(s): State<Shared>) -> Reply<()> {
    *s.signed_in.lock().await = None;
    let path = s.root.join("account.json");
    if let Some(account) = store::load::<Account>(&path) {
        vault::forget(&account.username).map_err(invalid)?;
        store::remove(&path).map_err(invalid)?;
    }
    Ok(())
}

async fn progress(State(s): State<Shared>, Path(id): Path<usize>) -> Reply<Json<u64>> {
    let photo = s.photo(id)?;
    Ok(Json(
        store::load::<store::Stash>(&s.path(photo, "stash")).map_or(0, |saved| saved.offset),
    ))
}

async fn preview(State(session): State<Shared>, Path(id): Path<usize>) -> Reply<Response> {
    let photo = session.photo(id)?;
    let file = photo.open().await.map_err(invalid)?;
    let (mime, body) = match photo.extension {
        Extension::Jpg => ("image/jpeg", Body::from_stream(ReaderStream::new(file))),
        Extension::Png => ("image/png", Body::from_stream(ReaderStream::new(file))),
        Extension::Tif | Extension::Tiff => {
            // Bound memory when switching quickly between large exports.
            static DECODE: Mutex<()> = Mutex::const_new(());
            let _guard = DECODE.lock().await;
            let file = file.into_std().await;
            let bytes = tokio::task::spawn_blocking(move || photo::tiff_preview(file))
                .await
                .context("Could not generate the TIFF preview.")
                .and_then(|result| {
                    result.context("TIFF preview unavailable. Check the original before uploading.")
                })
                .map_err(invalid)?;
            ("image/png", Body::from(bytes))
        }
    };
    Ok(([(header::CONTENT_TYPE, mime)], body).into_response())
}

#[derive(Deserialize)]
struct Batch {
    rename: Rename,
    // A group can be a subset of the queue, e.g. after restoring drafts.
    titles: Vec<(usize, String)>,
}

/// Return per-row issues for immediate feedback before publishing any image.
async fn names(State(session): State<Shared>, Json(batch): Json<Batch>) -> Reply<Json<Vec<Value>>> {
    let rule = batch.rename.compile().map_err(invalid)?;
    let mut rows = Vec::with_capacity(batch.titles.len());
    for (id, title) in batch.titles {
        let photo = session.photo(id)?;
        rows.push(
            match batch.rename.apply(rule.as_ref(), &title, photo.extension) {
                Ok(name) => json!({"name": name}),
                Err(error) => json!({"error": error.to_string()}),
            },
        );
    }
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct Search {
    q: String,
}

async fn categories(
    State(session): State<Shared>,
    Query(search): Query<Search>,
) -> Reply<Json<Vec<String>>> {
    Commons::new(&session.http)
        .categories(&search.q)
        .await
        .map(Json)
        .map_err(invalid)
}

async fn check(
    State(session): State<Shared>,
    Path(id): Path<usize>,
) -> Reply<Json<Option<Outcome>>> {
    Commons::new(&session.http)
        .duplicate(session.photo(id)?)
        .await
        .map(Json)
        .map_err(invalid)
}

async fn publish(
    State(session): State<Shared>,
    Path(id): Path<usize>,
    Json(input): Json<Submission>,
) -> Reply<Json<Outcome>> {
    let state = session
        .signed_in
        .try_lock()
        .map_err(|_| (StatusCode::CONFLICT, "Upload in progress.".into()))?;
    let (client, auth) = state
        .as_ref()
        .ok_or((StatusCode::UNAUTHORIZED, "Sign in first.".into()))?;
    let photo = session.photo(id)?;
    let result = Commons::new(client)
        .publish(photo, &input, auth, &session.path(photo, "stash"))
        .await
        .map_err(invalid)?;
    let _ = store::remove(&session.path(photo, "draft"));
    if !result.duplicate {
        let _ = session.remember(&input.page.categories);
    }
    Ok(Json(result))
}

/// Require an unguessable per-launch header for all local data and mutations.
/// The browser receives it in the URL fragment, which never reaches tile servers.
fn router(session: Shared, host: String, secret: String) -> Router {
    let api = Router::new()
        .route("/photos", get(list))
        .route("/signin", post(signin))
        .route("/forget", post(forget))
        .route("/draft/{id}", post(draft).delete(discard))
        .route("/progress/{id}", get(progress))
        .route("/preview/{id}", get(preview))
        .route("/names", post(names))
        .route("/categories", get(categories))
        .route("/check/{id}", get(check))
        .route("/publish/{id}", post(publish))
        .route(
            "/close",
            post(|State(s): State<Shared>| async move {
                s.close.notify_one();
            }),
        )
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let allowed = request
                .headers()
                .get("x-session")
                .is_some_and(|h| h == secret.as_str());
            async move {
                if !allowed {
                    return StatusCode::FORBIDDEN.into_response();
                }
                next.run(request).await
            }
        }));

    Router::new()
        .route("/", get(|| async { Html(include_str!("../ui/index.html")) }))
        .route("/app.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")],include_str!("../ui/app.js")) }))
        .route("/map.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript")],include_str!("../ui/map.js")) }))
        .route("/style.css", get(|| async { ([(header::CONTENT_TYPE, "text/css")],include_str!("../ui/style.css")) }))
        .nest("/api", api)
        .with_state(session.clone())
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let allowed = request.headers().get(header::HOST).is_some_and(|h| h == host.as_str());
            let session = session.clone();
            async move {
                if !allowed { return StatusCode::FORBIDDEN.into_response() }
                session.activity.notify_one();
                let mut response = next.run(request).await;
                let headers = response.headers_mut();
                headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
                headers.insert(header::REFERRER_POLICY, "strict-origin".parse().unwrap());
                headers.insert(header::CONTENT_SECURITY_POLICY, "default-src 'self'; img-src 'self' blob: https://tile.openstreetmap.org; frame-ancestors 'none'; form-action 'none'; base-uri 'none'; object-src 'none'".parse().unwrap());
                response
            }
        }))
}

/// Use the system URL handler and pass only a generated loopback URL.
fn open_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = Command::new("xdg-open");
    command
        .arg(url)
        .spawn()
        .context("Cannot open the browser.")?;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let session = Arc::new(Session::load(
        env::args_os().skip(1).map(PathBuf::from),
        store::directory()?,
    )?);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let host = listener.local_addr()?.to_string();
    let secret = format!("{:032x}", rand::random::<u128>());
    open_browser(&format!("http://{host}/#{secret}"))?;
    axum::serve(listener, router(session.clone(), host, secret))
        .with_graceful_shutdown(async move {
            loop {
                tokio::select! {
                    _ = session.close.notified() => break,
                    _ = session.activity.notified() => {},
                    _ = tokio::time::sleep(Duration::from_secs(1800)) => break,
                }
            }
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
