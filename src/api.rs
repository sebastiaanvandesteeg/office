//! The local web server: the interface, its API, and the notes server for Claude desks.

use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path as Part, Query, RawQuery, Request, State};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::{Stream, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use crate::desk::{Answer, Engine, Setup, Task};
use crate::office::{GENERAL, Page, Search, Settings, Shared};
use crate::{accounts, added, claude, codex, copilot, files, git, lead, notify, ollama, pages, tools};

pub fn router(office: Shared) -> Router {
    Router::new()
        .route("/", get(window))
        .route("/icon.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], ICON) }))
        .route("/api/pages/{page}", get(agent_page))
        .route("/{file}", get(|Part(file): Part<String>| async move { page(&file).await }))
        .route("/custom.css", get(custom_css))
        .route(
            "/api/ping",
            get(async |State(o): State<Shared>| Json(json!({"office": o.home, "build": crate::build()}))),
        )
        .route("/api/events", get(events))
        .route("/api/models", get(models))
        .route("/api/can-search", get(can_search))
        .route("/api/try-search", post(try_search))
        .route("/api/folders", get(folders))
        .route("/api/choose-folder", post(choose_folder))
        .route("/api/repository", post(repository))
        .route("/api/accounts", post(connect))
        .route("/api/accounts/{id}", delete(disconnect))
        .route("/api/logins/{engine}", post(login_state))
        .route("/api/logins/{engine}/open", post(login))
        .route("/api/settings", post(settings))
        .route("/api/order", post(order))
        .route("/api/notes", post(pass_note))
        .route("/api/front", post(front))
        .route("/api/notice", post(notice))
        .route("/api/startup", get(async || Json(crate::startup::state())))
        .route("/api/startup", post(startup))
        .route("/api/quit", post(quit))
        .route("/api/desks", post(add_desk))
        .route("/api/desks/{id}", post(change_desk))
        .route("/api/desks/{id}", delete(remove_desk))
        .route("/api/desks/{id}/items", get(items))
        .route("/api/desks/{id}/send", post(send).layer(DefaultBodyLimit::max(added::MAX_MESSAGE)))
        .route("/api/desks/{id}/added/{file}", get(added_picture))
        .route("/api/desks/{id}/continue", post(go_on))
        .route("/api/desks/{id}/stop", post(stop))
        .route("/api/desks/{id}/fresh", post(fresh))
        .route("/api/desks/{id}/answer", post(answer))
        .route("/api/desks/{id}/undo", post(undo))
        .route("/api/desks/{id}/look", post(look))
        .route("/api/desks/{id}/tasks", post(tasks))
        .route("/api/desks/{id}/notes/{note}", post(handle_note))
        .route("/api/desks/{id}/files", post(find_files))
        .route("/api/desks/{id}/reveal", post(reveal))
        .route("/api/desks/{id}/git", get(git_page))
        .route("/api/desks/{id}/git", post(git_step))
        .route("/api/desks/{id}/diff", post(git_diff))
        .route("/api/desks/{id}/jobs", post(git_jobs))
        .route("/mcp/{id}", post(notes_server))
        .layer(from_fn_with_state(office.clone(), guard))
        .with_state(office)
}

/// Keeps other websites out. A page in your browser can send requests to 127.0.0.1, and this
/// server can start agents that change files.
async fn guard(State(office): State<Shared>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let value = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let names = [format!("127.0.0.1:{}", office.port), format!("localhost:{}", office.port)];
    let host = value(header::HOST).is_some_and(|h| names.iter().any(|n| n == h));
    let origin =
        value(header::ORIGIN).is_none_or(|o| names.iter().any(|n| o.strip_prefix("http://") == Some(n)));
    // A form on another website can't send JSON, or a DELETE, without a permission we never give.
    let json = request.method() != Method::POST
        || value(header::CONTENT_TYPE).is_some_and(|t| t.starts_with("application/json"));
    // A picture on another website can send a GET. The browser then tells where it comes from.
    let site = value(HeaderName::from_static("sec-fetch-site"));
    let own = site.is_none_or(|site| matches!(site, "same-origin" | "none"));
    if host && origin && json && own {
        next.run(request).await
    } else {
        (StatusCode::FORBIDDEN, "Only the office itself can use this address.").into_response()
    }
}

struct Problem(String);

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        (StatusCode::BAD_REQUEST, Json(json!({"error": self.0}))).into_response()
    }
}

impl From<String> for Problem {
    fn from(text: String) -> Self {
        Self(text)
    }
}

type Reply = Result<Json<Value>, Problem>;

fn done() -> Reply {
    Ok(Json(json!({})))
}

const ICON: &[u8] = include_bytes!("../web/icon.png");

async fn window(State(office): State<Shared>) -> Response {
    ([(header::CONTENT_SECURITY_POLICY, pages::frames(office.port))], page("index.html").await)
        .into_response()
}

/// A page that an agent made. See pages.rs.
async fn agent_page(
    State(office): State<Shared>,
    Part(id): Part<String>,
    Query(light): Query<pages::Light>,
) -> Response {
    let Some(page) = pages::read(&office.home, &id) else {
        return (StatusCode::NOT_FOUND, "This page is gone.").into_response();
    };
    let css = std::fs::read_to_string(office.home.join("custom.css")).unwrap_or_default();
    let kind = if light.save { "attachment" } else { "inline" };
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
        (header::CONTENT_SECURITY_POLICY, pages::rules()),
        (header::CONTENT_DISPOSITION, kind.to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        (header::X_DNS_PREFETCH_CONTROL, "off".to_string()),
        (header::REFERRER_POLICY, "no-referrer".to_string()),
        (header::CACHE_CONTROL, "no-cache".to_string()),
    ];
    (headers, page.to_html(&light, &css)).into_response()
}

async fn page(file: &str) -> Response {
    macro_rules! web {
        ($($name:literal: $kind:literal),* $(,)?) => {
            match file {
                $($name => {
                    // A debug build reads the file again each time, so you only reload the window.
                    #[cfg(debug_assertions)]
                    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/web/", $name))
                        .unwrap_or_default();
                    #[cfg(not(debug_assertions))]
                    let text = include_str!(concat!("../web/", $name));
                    ([(header::CONTENT_TYPE, $kind), (header::CACHE_CONTROL, "no-cache")], text)
                        .into_response()
                })*
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        };
    }
    web! {
        "index.html": "text/html; charset=utf-8",
        "style.css": "text/css; charset=utf-8",
        "app.js": "text/javascript; charset=utf-8",
        "base.js": "text/javascript; charset=utf-8",
        "settings.js": "text/javascript; charset=utf-8",
        "git.js": "text/javascript; charset=utf-8",
        "look.js": "text/javascript; charset=utf-8",
        "added.js": "text/javascript; charset=utf-8",
        "places.js": "text/javascript; charset=utf-8",
        "pictures.js": "text/javascript; charset=utf-8",
        "people.js": "text/javascript; charset=utf-8",
        "icons.js": "text/javascript; charset=utf-8",
        "logos.js": "text/javascript; charset=utf-8",
        "worlds.js": "text/javascript; charset=utf-8",
        "text.js": "text/javascript; charset=utf-8",
    }
}

async fn custom_css(State(office): State<Shared>) -> Response {
    let text = std::fs::read_to_string(office.home.join("custom.css")).unwrap_or_default();
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], text)
        .into_response()
}

/// Counts an open window, until the window closes its connection.
struct Window(Shared, String);

impl Drop for Window {
    fn drop(&mut self) {
        self.0.windows.fetch_sub(1, Ordering::Relaxed);
        self.0.pages.lock().unwrap().remove(&self.1);
    }
}

#[derive(Deserialize)]
struct Front {
    page: String,
    front: bool,
    #[serde(default)]
    desk: String,
}

/// A window tells if you look at it.
async fn front(State(office): State<Shared>, Json(now): Json<Front>) -> Reply {
    if let Some(page) = office.pages.lock().unwrap().get_mut(&now.page) {
        (page.front, page.desk) = (now.front, now.desk);
    }
    if now.front {
        notify::seen(&office);
    }
    done()
}

/// Shows an example of a notification.
async fn notice(State(office): State<Shared>) -> Reply {
    notify::test(&office)?;
    done()
}

/// A window that an older version opened has the old interface, and does not send its number. It gets
/// no events, and then it tells you that the office is closed.
async fn events(office: State<Shared>, RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let page = headers.get(header::ACCEPT).is_some_and(|kind| kind == "text/event-stream");
    if page && query.is_none() {
        return StatusCode::NO_CONTENT.into_response();
    }
    let id = query.as_deref().and_then(|q| q.split('&').find_map(|part| part.strip_prefix("id=")));
    stream_events(office, id.unwrap_or("").to_string()).into_response()
}

fn stream_events(
    State(office): State<Shared>,
    id: String,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (first, events) = office.listen();
    office.windows.fetch_add(1, Ordering::Relaxed);
    office.pages.lock().unwrap().insert(id.clone(), Page::default());
    office.git_changed.notify_one();
    let start: (Option<Arc<str>>, Receiver<Arc<str>>, Window) =
        (Some(first.into()), events, Window(office, id));
    let stream = stream::unfold(start, |(first, mut events, window)| async move {
        let text = match first {
            Some(first) => first,
            // A window that is too slow misses events. End the stream: it connects again and gets
            // the full state.
            None => events.recv().await.ok()?,
        };
        Some((Ok(Event::default().data(&*text)), (None, events, window)))
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn models(State(office): State<Shared>) -> Json<Value> {
    let url = office.settings().ollama_url;
    let (ollama, problem) = match ollama::models(&office, &url).await {
        Ok(list) => (list, None),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    Json(json!({"ollama": ollama, "problem": problem, "claude": claude::is_here(&office.settings())}))
}

/// If the local agents can search the web. See web.rs.
async fn can_search(State(office): State<Shared>) -> Json<bool> {
    Json(crate::web::can_search(&office).await)
}

#[derive(Deserialize)]
struct TrySearch {
    search: Search,
}

/// Does an example of a search, also with a choice that you did not save yet.
async fn try_search(State(office): State<Shared>, Json(ask): Json<TrySearch>) -> Reply {
    let found = crate::web::search(&office, ask.search, "Rust programming language").await?;
    Ok(Json(json!({"count": found.len(), "first": found.first().and_then(|text| text.lines().next())})))
}

#[derive(Deserialize)]
struct FolderQuery {
    #[serde(default)]
    path: String,
}

/// The folders that match what you typed so far.
async fn folders(Query(query): Query<FolderQuery>) -> Json<Vec<String>> {
    let typed = query.path.trim();
    if typed.is_empty() {
        let drives = ('A'..='Z').map(|d| format!("{d}:\\")).filter(|d| Path::new(d).is_dir());
        return Json(if cfg!(windows) { drives.collect() } else { vec!["/".into()] });
    }
    let ends = typed.ends_with(['/', '\\']);
    let path = Path::new(typed);
    let (parent, start) = match path.parent() {
        Some(parent) if !ends => (parent, path.file_name().unwrap_or_default()),
        _ => (path, "".as_ref()),
    };
    let start = start.to_string_lossy().to_lowercase();
    let mut found: Vec<String> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.starts_with(&start) && !name.starts_with(['.', '$'])
        })
        .map(|e| e.path().display().to_string())
        .collect();
    found.sort_by_key(|f| f.to_lowercase());
    found.truncate(40);
    Json(found)
}

#[derive(Deserialize)]
struct Place {
    path: String,
}

/// Opens the dialog of Windows, and waits until you chose a folder.
async fn choose_folder(State(office): State<Shared>, Json(start): Json<Place>) -> Reply {
    let folder = Path::new(start.path.trim()).is_dir().then(|| start.path.trim().to_string());
    let path = files::choose(folder.unwrap_or_default(), office.settings().office_name).await?;
    Ok(Json(json!({"path": path})))
}

/// What Git knows about a folder that you did not save yet.
async fn repository(State(office): State<Shared>, Json(place): Json<Place>) -> Json<Value> {
    Json(json!(git::look(&office, place.path.trim()).await))
}

async fn connect(State(office): State<Shared>, Json(wish): Json<accounts::Wish>) -> Reply {
    let account = accounts::connect(&office, wish).await?;
    Ok(Json(json!(account)))
}

async fn disconnect(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    accounts::disconnect(&office, &id);
    done()
}

/// Tells if you are signed in to an engine that has its own program and login.
async fn login_state(State(office): State<Shared>, Part(engine): Part<Engine>) -> Reply {
    let state = match engine {
        Engine::Copilot => copilot::state(&office).await,
        Engine::OpenAi => codex::state(&office).await,
        Engine::Claude | Engine::Ollama => return Err("This engine has no login here.".to_string().into()),
    };
    Ok(Json(json!(state)))
}

async fn login(State(office): State<Shared>, Part(engine): Part<Engine>) -> Reply {
    match engine {
        Engine::OpenAi => {
            codex::login(&office).await?;
            office.forget_limits();
        }
        Engine::Copilot => copilot::login(&office).await?,
        // The next function has the error for these.
        Engine::Claude | Engine::Ollama => {}
    }
    login_state(State(office), Part(engine)).await
}

async fn settings(State(office): State<Shared>, Json(settings): Json<Settings>) -> Reply {
    office.change_settings(settings)?;
    done()
}

async fn order(State(office): State<Shared>, Json(ids): Json<Vec<String>>) -> Reply {
    office.order(&ids);
    done()
}

async fn add_desk(State(office): State<Shared>, Json(setup): Json<Setup>) -> Reply {
    Ok(Json(json!({"id": office.add_desk(setup)?})))
}

async fn change_desk(
    State(office): State<Shared>,
    Part(id): Part<String>,
    Json(setup): Json<Setup>,
) -> Reply {
    office.change_desk(&id, setup)?;
    done()
}

async fn remove_desk(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    office.remove_desk(&id)?;
    done()
}

async fn items(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    Ok(Json(office.items(&id).ok_or_else(|| crate::office::NO_DESK.to_string())?))
}

#[derive(Deserialize)]
struct Message {
    text: String,
    task: Option<String>,
    #[serde(default)]
    files: Vec<added::New>,
}

async fn send(State(office): State<Shared>, Part(id): Part<String>, Json(message): Json<Message>) -> Reply {
    let Message { text, task, files } = message;
    if files.is_empty() {
        office.send(&id, &text, task.as_deref())?;
        return done();
    }
    // The general chat has no tools for files, and it can't give a file to an agent.
    if id == GENERAL || office.with(&id, |_| ()).is_none() {
        return Err("Only an agent can get files.".to_string().into());
    }
    let (home, desk) = (office.home.clone(), id.clone());
    let files = tokio::task::spawn_blocking(move || added::save(&home, &desk, files));
    let files = files.await.map_err(|e| e.to_string())??;
    office.send_files(&id, &text, files, task.as_deref())?;
    done()
}

/// A picture in a conversation.
async fn added_picture(
    State(office): State<Shared>,
    Part((id, file)): Part<(String, String)>,
) -> Result<Response, StatusCode> {
    let found = office.with(&id, |s| added::picture(s.items(), &file)).flatten();
    let (kind, bytes) = found.ok_or(StatusCode::NOT_FOUND)?;
    let headers = [
        (header::CONTENT_TYPE, kind),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "private, max-age=86400"),
    ];
    Ok((headers, bytes).into_response())
}

#[derive(Deserialize)]
struct Other {
    engine: Engine,
    model: String,
}

/// Another model goes on with the last message.
async fn go_on(State(office): State<Shared>, Part(id): Part<String>, Json(other): Json<Other>) -> Reply {
    office.go_on_with(&id, other.engine, other.model)?;
    done()
}

async fn stop(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    office.stop(&id);
    done()
}

async fn fresh(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    office.new_conversation(&id)?;
    done()
}

#[derive(Deserialize)]
struct Back {
    item: u64,
    undone: bool,
    /// Only tell what the undo would do.
    #[serde(default)]
    check: bool,
}

async fn undo(State(office): State<Shared>, Part(id): Part<String>, Json(ask): Json<Back>) -> Reply {
    Ok(Json(crate::undo::step(&office, &id, ask.item, ask.undone, ask.check).await?))
}

#[derive(Deserialize)]
struct Seen {
    item: u64,
    /// Only this file.
    path: Option<String>,
}

async fn look(State(office): State<Shared>, Part(id): Part<String>, Json(ask): Json<Seen>) -> Reply {
    Ok(Json(crate::undo::look(&office, &id, ask.item, ask.path.as_deref()).await?))
}

#[derive(Deserialize)]
struct Given {
    item: u64,
    answer: Answer,
}

async fn answer(State(office): State<Shared>, Part(id): Part<String>, Json(given): Json<Given>) -> Reply {
    office.answer(&id, given.item, given.answer)?;
    done()
}

async fn tasks(State(office): State<Shared>, Part(id): Part<String>, Json(tasks): Json<Vec<Task>>) -> Reply {
    office.set_tasks(&id, tasks);
    done()
}

#[derive(Deserialize)]
struct NewNote {
    /// The desk where the text comes from. Empty when you wrote it yourself.
    from: Option<String>,
    to: String,
    text: String,
}

async fn pass_note(State(office): State<Shared>, Json(note): Json<NewNote>) -> Reply {
    let name = office.pass_note(note.from.as_deref(), &note.to, &note.text)?;
    Ok(Json(json!({"name": name})))
}

#[derive(Deserialize)]
struct NoteChoice {
    give: bool,
}

async fn handle_note(
    State(office): State<Shared>,
    Part((id, note)): Part<(String, u64)>,
    Json(choice): Json<NoteChoice>,
) -> Reply {
    office.handle_note(&id, note, choice.give)?;
    done()
}

fn folder_of(office: &Shared, id: &str) -> Result<String, Problem> {
    Ok(office.with(id, |s| s.desk.setup.folder.clone()).ok_or_else(|| crate::office::NO_DESK.to_string())?)
}

#[derive(Deserialize)]
struct Names {
    names: Vec<String>,
}

/// Tells which texts of an agent are files, so that the window can mark them.
async fn find_files(State(office): State<Shared>, Part(id): Part<String>, Json(list): Json<Names>) -> Reply {
    let folder = folder_of(&office, &id)?;
    let find = move || {
        let names = list.names.iter().take(300);
        names.filter_map(|name| files::locate(&folder, name)).collect::<Vec<_>>()
    };
    let found = tokio::task::spawn_blocking(find).await.map_err(|e| e.to_string())?;
    Ok(Json(json!(found)))
}

/// Shows a file in Explorer.
async fn reveal(State(office): State<Shared>, Part(id): Part<String>, Json(file): Json<Place>) -> Reply {
    let folder = folder_of(&office, &id)?;
    let found =
        files::locate(&folder, &file.path).ok_or_else(|| format!("This file is not there: {}", file.path))?;
    files::reveal(&found)?;
    done()
}

async fn git_page(State(office): State<Shared>, Part(id): Part<String>) -> Reply {
    Ok(Json(git::page(&office, &id).await?))
}

/// A step that you do yourself, on the page "git".
async fn git_step(
    State(office): State<Shared>,
    Part(id): Part<String>,
    Json(step): Json<git::Step>,
) -> Reply {
    let folder = folder_of(&office, &id)?;
    if step.needs_rest() && office.with(&id, |s| s.is_busy()) == Some(true) {
        return Err("The agent works in this folder now. Wait until it is ready, or stop it."
            .to_string()
            .into());
    }
    let result = git::run(&folder, &step, true).await;
    office.look_again(&id);
    Ok(Json(json!({"text": result?})))
}

async fn git_diff(State(office): State<Shared>, Part(id): Part<String>, Json(file): Json<Place>) -> Reply {
    let folder = folder_of(&office, &id)?;
    Ok(Json(json!({"text": git::diff(&folder, &file.path).await?})))
}

#[derive(Deserialize)]
struct Jobs {
    pipeline: String,
}

async fn git_jobs(State(office): State<Shared>, Part(id): Part<String>, Json(ask): Json<Jobs>) -> Reply {
    Ok(Json(json!(git::jobs(&office, &id, &ask.pipeline).await?)))
}

#[derive(Deserialize)]
struct Startup {
    on: bool,
}

/// Turns the start with Windows on or off.
async fn startup(Json(wish): Json<Startup>) -> Reply {
    Ok(Json(json!(crate::startup::change(wish.on)?)))
}

async fn quit(State(office): State<Shared>) -> Reply {
    tokio::spawn(async move { crate::close(&office).await });
    done()
}

/// A small MCP server. It gives a Claude desk one tool: send_note.
async fn notes_server(
    State(office): State<Shared>,
    Part(id): Part<String>,
    headers: HeaderMap,
    Json(call): Json<Value>,
) -> Response {
    let key = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("");
    let mine = office.with(&id, |s| {
        let setup = &s.desk.setup;
        let repo = !setup.lead && (s.git.is_some() || git::quick(&setup.folder).is_some());
        (key.strip_prefix("Bearer ") == Some(&s.secret)).then_some((setup.notes, setup.lead, repo))
    });
    let Some((notes, lead, repo)) = mine.flatten() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if call["id"].is_null() {
        return StatusCode::ACCEPTED.into_response();
    }
    let input = &call["params"];
    let result = match call["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": input["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "office", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => {
            let page = json!({
                "name": pages::TOOL, "description": pages::about(), "inputSchema": pages::input(),
            });
            let mut list = vec![page];
            if repo {
                list.push(json!({
                    "name": git::PIPELINES,
                    "description": git::pipelines_about(),
                    "inputSchema": git::pipelines_input(),
                }));
            }
            if notes {
                list.push(json!({
                    "name": "send_note",
                    "description": tools::note_description(&office.colleagues(&id)),
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "to": {"type": "string", "description": "Name of the colleague"},
                            "text": {"type": "string", "description": "The note"},
                        },
                        "required": ["to", "text"],
                    },
                }));
            }
            if lead {
                list.extend(lead::tools().into_iter().map(|lead::Tool(name, about, input)| {
                    json!({"name": name, "description": about, "inputSchema": input})
                }));
            }
            json!({"tools": list})
        }
        "tools/call" => {
            let name = input["name"].as_str().unwrap_or("");
            let field = |name: &str| input["arguments"][name].as_str().unwrap_or("").to_string();
            let result = match (name, lead::tool(name)) {
                (pages::TOOL, _) => pages::show(&office, &id, &input["arguments"]),
                (git::PIPELINES, _) if repo => git::pipelines(&office, &id, &input["arguments"]).await,
                ("send_note", _) if notes => {
                    office.pass_note(Some(&id), &field("to"), &field("text")).map(|name| {
                        format!("The note is in the tray of {name}. The user decides if {name} gets it.")
                    })
                }
                (_, Some(tool)) if lead => lead::run(&office, &id, tool, &input["arguments"]).await,
                _ => Err("You can't use this tool.".into()),
            };
            let failed = result.is_err();
            let text = result.unwrap_or_else(|problem| problem);
            json!({"content": [{"type": "text", "text": text}], "isError": failed})
        }
        _ => {
            return Json(json!({
                "jsonrpc": "2.0", "id": call["id"],
                "error": {"code": -32601, "message": "Unknown method"},
            }))
            .into_response();
        }
    };
    Json(json!({"jsonrpc": "2.0", "id": call["id"], "result": result})).into_response()
}
