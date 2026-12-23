//! An office for your agents. See README.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod added;
mod api;
mod claude;
mod codex;
mod copilot;
mod desk;
mod embed;
mod files;
mod git;
mod hosts;
mod lead;
mod notify;
mod office;
mod ollama;
mod pages;
mod registry;
mod retell;
mod shell;
mod startup;
mod timer;
mod tools;
mod undo;
mod web;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, UNIX_EPOCH};

use office::{Office, Shared};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const FIRST_PORT: u16 = 4517;
/// The name of the folder with your data, in your user folder.
const HOME: &str = ".office";
/// After you sign in, the network and Ollama need some time. The timers wait for that.
const CALM: Duration = Duration::from_secs(30);
/// How long the program stays after you close the last window, when nobody works and no timer is on.
const STAY: Duration = Duration::from_secs(20);
const EXAMPLE: &str = "--accent: #2fa36b;\n  --main: #20262b;\n  --floor: #12181c;";
/// The example of the first version, which had names that no longer exist.
const OLD_EXAMPLE: &str = "--accent: #7a3e9d;\n  --desk-top: #8b5e3c;\n  --desk-front: #6f4a2f;";

fn custom_css(example: &str) -> String {
    format!(
        "/* Your own style for the office. Save this file and reload the window (F5).\n   \
         Remove the comment marks to try an example.\n\n\
         :root {{\n  {example}\n  --font: \"Georgia\", serif;\n}}\n*/\n"
    )
}

struct Options {
    home: PathBuf,
    port: u16,
    window: bool,
    /// Windows starts the office, so no window opens. All other things work as usual.
    background: bool,
}

impl Options {
    /// You started the office yourself, so you see it and can answer.
    fn asks(&self) -> bool {
        self.window && !self.background
    }
}

fn options() -> Result<Options, String> {
    let user = std::env::home_dir().ok_or("Can't find your home folder.")?;
    let mut options = Options { home: user.join(HOME), port: FIRST_PORT, window: true, background: false };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word} needs a value."));
        match word.as_str() {
            "--home" => options.home = std::path::absolute(value()?).map_err(|e| e.to_string())?,
            "--port" => options.port = value()?.parse().map_err(|_| "--port needs a number.")?,
            "--no-window" => options.window = false,
            startup::BACKGROUND => options.background = true,
            other => {
                return Err(format!(
                    "Unknown option {other}. Use --home, --port, --background or --no-window."
                ));
            }
        }
    }
    Ok(options)
}

#[tokio::main]
async fn main() {
    if let Err(problem) = run().await {
        eprintln!("{problem}");
        // The release program has no console, so show the problem in a text file.
        #[cfg(not(debug_assertions))]
        {
            let file = std::env::temp_dir().join("office-error.txt");
            let _ = std::fs::write(&file, &problem);
            let _ = Command::new("notepad.exe").arg(&file).spawn();
        }
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let options = options()?;
    // Read this now. A new build can replace the file while the office is open.
    build();
    let own_home = std::env::home_dir().is_none_or(|user| user.join(HOME) != options.home);
    startup::prepare(
        own_home.then_some(options.home.as_path()),
        (options.port != FIRST_PORT).then_some(options.port),
    );
    let Some((listener, port)) = find_port(&options).await? else { return Ok(()) };
    let office = Office::open(options.home.clone(), port)?;
    let css = options.home.join("custom.css");
    // Your own changes stay. Only a missing file or an old example that nobody changed gets the new one.
    if !css.exists() || std::fs::read_to_string(&css).is_ok_and(|text| text == custom_css(OLD_EXAMPLE)) {
        let _ = std::fs::write(css, custom_css(EXAMPLE));
    }
    web::write_hook(&options.home);
    println!("The office is open at http://127.0.0.1:{port}");
    tokio::spawn(timer::keep_time(office.clone(), if options.background { CALM } else { Duration::ZERO }));
    tokio::spawn(git::keep_looking(office.clone()));
    tokio::spawn(codex::keep_limits(office.clone()));
    added::tidy(&office);
    tokio::spawn(undo::tidy(office.clone()));
    if options.window {
        if !options.background {
            open_window(port, "");
        }
        tokio::spawn(notify::keep_posted(office.clone()));
        tokio::spawn(close_when_empty(office.clone()));
    }
    axum::serve(listener, api::router(office)).await.map_err(|e| e.to_string())
}

/// The time at which this program was built. A higher number is a newer version.
pub fn build() -> u64 {
    static BUILD: OnceLock<u64> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let time = std::env::current_exe().and_then(|exe| exe.metadata()).and_then(|file| file.modified());
        time.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs())
    })
}

/// Takes the first free port. When this office is open already, a newer version takes its place.
/// Returns None when the running program stays: then it gets a new window.
async fn find_port(options: &Options) -> Result<Option<(TcpListener, u16)>, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| e.to_string())?;
    for port in options.port..options.port.saturating_add(20) {
        let address = format!("http://127.0.0.1:{port}");
        // The time at which the older version must be gone, after we told it to stop.
        let mut end: Option<Instant> = None;
        loop {
            // Try the port first. On Windows, a request to an unused port takes two seconds to fail.
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
                return Ok(Some((listener, port)));
            }
            if end.is_some_and(|end| Instant::now() > end) {
                return Err(
                    "The older version of the office does not stop. End office.exe in Task Manager, \
                            and start the office again."
                        .into(),
                );
            }
            let answer = match client.get(format!("{address}/api/ping")).send().await {
                Ok(answer) => answer.json().await.unwrap_or(Value::Null),
                Err(_) => Value::Null,
            };
            if answer["office"].as_str().map(Path::new) == Some(&options.home) {
                // The first versions do not tell when they were built.
                let older = answer["build"].as_u64().unwrap_or(0) < build();
                if !older || end.is_none() && !can_stop(&client, &address, options.asks()).await {
                    println!("The office is open already at {address}");
                    if options.asks() {
                        open_window(port, "");
                    }
                    return Ok(None);
                }
                if end.is_none() {
                    let _ = client.post(format!("{address}/api/quit")).json(&json!({})).send().await;
                    end = Some(Instant::now() + Duration::from_secs(15));
                }
            } else if end.is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Err(format!("No free port from {}. Use --port to choose another one.", options.port))
}

/// An older version can stop when nobody works there, or when you agree.
async fn can_stop(client: &reqwest::Client, address: &str, window: bool) -> bool {
    let Some(state) = first_event(client, address).await else { return false };
    let names = at_work(&state);
    if names.is_empty() {
        return true;
    }
    let names = names.join(", ");
    if !window {
        println!("An older version runs, and these agents are not ready: {names}");
        return false;
    }
    confirm(&format!(
        "An older version of the office is still open. These agents work or wait for your answer: {names}.\n\n\
         Stop their work and open the new version?\n\n\
         The conversations stay, but the open questions go away. Choose No to go back to the older version."
    ))
}

/// The full state, which is the first event that a window gets.
async fn first_event(client: &reqwest::Client, address: &str) -> Option<Value> {
    let mut answer = client.get(format!("{address}/api/events")).send().await.ok()?;
    let mut bytes = Vec::new();
    while !bytes.windows(2).any(|pair| pair == b"\n\n") {
        bytes.extend_from_slice(&answer.chunk().await.ok()??);
    }
    let text = String::from_utf8(bytes).ok()?;
    serde_json::from_str(text.split("\n\n").next()?.strip_prefix("data:")?).ok()
}

/// The names of the agents that work or wait for you.
fn at_work(state: &Value) -> Vec<String> {
    let desks = state["desks"].as_array().into_iter().flatten().chain([&state["general"]]);
    desks.filter(|d| d["status"] != "idle").filter_map(|d| d["name"].as_str().map(String::from)).collect()
}

/// Asks a question in a window of Windows itself, because the office has no window yet.
#[cfg(windows)]
fn confirm(question: &str) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *const u8, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    const YES_NO: u32 = 0x4;
    const QUESTION: u32 = 0x20;
    const START_AT_NO: u32 = 0x100;
    const IN_FRONT: u32 = 0x1_0000;
    const YES: i32 = 6;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(question), wide("The Office"));
    // SAFETY: both texts end with a zero, and they live until the call returns.
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null(),
            text.as_ptr(),
            title.as_ptr(),
            YES_NO | QUESTION | START_AT_NO | IN_FRONT,
        )
    };
    answer == YES
}

#[cfg(not(windows))]
fn confirm(question: &str) -> bool {
    println!("{question}\nStop the agents in the open office first.");
    false
}

/// Opens the office in a window of its own with Edge or Chrome, or else in the default browser. The
/// window goes to the agent with this id, if there is one.
fn open_window(port: u16, id: &str) {
    let url = format!("http://127.0.0.1:{port}/{}{id}", if id.is_empty() { "" } else { "#" });
    let browser = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|folder| {
            ["Microsoft\\Edge\\Application\\msedge.exe", "Google\\Chrome\\Application\\chrome.exe"]
                .map(|program| Path::new(&folder).join(program))
        })
        .find(|path| path.is_file());
    let opened = match browser {
        Some(program) => {
            Command::new(program).arg(format!("--app={url}")).arg("--window-size=1440,900").spawn()
        }
        None if cfg!(windows) => Command::new("explorer.exe").arg(&url).spawn(),
        None if cfg!(target_os = "macos") => Command::new("open").arg(&url).spawn(),
        None => Command::new("xdg-open").arg(&url).spawn(),
    };
    if let Err(problem) = opened {
        eprintln!("Can't open a window: {problem}. Open {url} in your browser.");
    }
}

/// Ends the program when all windows are closed, nobody works, no timer is on, and no notification
/// waits for your answer.
async fn close_when_empty(office: Shared) {
    // A slow computer needs some time to open the first window.
    tokio::time::sleep(Duration::from_secs(40)).await;
    let mut empty = Duration::ZERO;
    let step = Duration::from_secs(2);
    while empty < STAY {
        tokio::time::sleep(step).await;
        let used = office.windows.load(Ordering::Relaxed) > 0
            || office.anyone_busy()
            || office.next_moment().is_some()
            || office.toasts.lock().unwrap().values().any(notify::Toast::needs_program);
        empty = if used { Duration::ZERO } else { empty + step };
    }
    close(&office).await;
}

/// Stops all work, saves, and ends the program.
async fn close(office: &Shared) {
    office.stop_all();
    office.save();
    notify::clear();
    tokio::time::sleep(Duration::from_millis(700)).await;
    // A newer version waits for this one, but not long.
    let _ = tokio::time::timeout(Duration::from_secs(8), undo::close_all(office)).await;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_that_waits_for_you_counts_as_at_work() {
        let state = json!({"desks": [
            {"name": "Robin", "status": "idle"},
            {"name": "Cleo", "status": "waiting"},
            {"name": "Sam", "status": "busy"},
        ], "general": {"name": "General chat", "status": "waiting"}});
        assert_eq!(at_work(&state), ["Cleo", "Sam", "General chat"]);
        assert!(at_work(&json!({"desks": []})).is_empty());
    }
}
