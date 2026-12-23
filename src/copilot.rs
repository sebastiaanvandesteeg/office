//! A Copilot desk: one GitHub Copilot process that stays alive between messages.
//!
//! We talk the Agent Client Protocol with it: JSON lines over stdin and stdout. The process uses your own
//! Copilot login. See https://agentclientprotocol.com for the messages.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use crate::added::Message;
use crate::desk::{Access, Answer, Body, Desk, Setup, cut, describe, preview};
use crate::office::{Office, Seat, Shared};
use crate::tools::{KillTree, find_program, hide_window};
use crate::{added, git, pages};

/// The model that lets Copilot choose.
pub const AUTO: &str = "auto";
/// The start of the error when you did not sign in. The interface shows a button next to it.
pub const NO_LOGIN: &str = "You are not signed in to GitHub Copilot.";
/// How long Copilot gets to stop by itself.
const STOP_TIME: Duration = Duration::from_secs(6);
/// The code of the protocol for "sign in first".
const LOGIN_CODE: i64 = -32000;
/// The tools of the office that need no approval. You approve each note at the desk that gets it.
pub const FREE: [&str; 3] = [pages::TOOL, "send_note", git::PIPELINES];

static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// Drop it to end the process: stdin closes, and the program stops. Codex uses it too.
pub struct Process {
    pub number: u64,
    pub prompts: mpsc::UnboundedSender<Message>,
    pub stop: Arc<Notify>,
    pub kill: Arc<Notify>,
}

impl Process {
    pub fn send(&self, message: Message) {
        let _ = self.prompts.send(message);
    }

    pub fn interrupt(&self) {
        self.stop.notify_one();
    }

    pub fn kill(&self) {
        self.kill.notify_one();
    }
}

/// Sends a message, and starts Copilot first if it does not run.
pub fn send(office: &Shared, id: &str, message: Message) -> Result<(), String> {
    if office.with(id, |s| s.copilot.is_none()).unwrap_or(false) {
        start(office, id)?;
    }
    office.with(id, |s| s.copilot.as_ref().map(|c| c.send(message)));
    Ok(())
}

/// Finds the program. An installer does not always put it in the PATH.
fn find(office: &Office) -> Result<PathBuf, String> {
    let name = office.settings().copilot_command;
    let places = [
        ("LOCALAPPDATA", "GitHubCopilotCLI\\copilot.exe"),
        ("LOCALAPPDATA", "Microsoft\\WinGet\\Links\\copilot.exe"),
        ("APPDATA", "npm\\copilot.cmd"),
        ("ProgramFiles", "Microsoft VS Code\\bin\\copilot-shim\\copilot.exe"),
        ("LOCALAPPDATA", "Programs\\Microsoft VS Code\\bin\\copilot-shim\\copilot.exe"),
    ];
    find_program(&name)
        .or_else(|| {
            let known = places.iter().filter_map(|(folder, file)| Some(Path::new(&std::env::var_os(folder)?).join(file)));
            known.filter(|_| name.trim() == "copilot").find(|path| path.is_file())
        })
        .ok_or_else(|| {
            format!(
                "Can't find \"{}\". Install GitHub Copilot CLI, or set its path in the settings of the office.",
                name.trim()
            )
        })
}

fn command(office: &Office, arguments: &[String], folder: &Path) -> Result<Child, String> {
    let mut command = std::process::Command::new(find(office)?);
    command.args(arguments).current_dir(folder);
    // With this, Copilot would never ask. The permissions of the agent decide that.
    command.env_remove("COPILOT_ALLOW_ALL");
    hide_window(&mut command);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Can't start Copilot in {}: {e}", folder.display()))
}

/// The names of your own MCP servers, so that an agent without them can turn them off.
fn own_servers(folder: &Path) -> Vec<String> {
    let home = std::env::var_os("COPILOT_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(std::env::home_dir()?.join(".copilot"))).unwrap_or_default();
    let files = [
        home.join("mcp-config.json"),
        folder.join(".mcp.json"),
        folder.join(".github").join("mcp.json"),
        folder.join(".vscode").join("mcp.json"),
    ];
    let read = |path: &PathBuf| serde_json::from_str::<Value>(&std::fs::read_to_string(path).ok()?).ok();
    let mut names = Vec::new();
    for file in files.iter().filter_map(read) {
        let servers = file["mcpServers"].as_object().or(file["servers"].as_object());
        names.extend(servers.into_iter().flatten().map(|(name, _)| name.clone()));
    }
    names.sort();
    names.dedup();
    names
}

fn arguments(setup: &Setup, servers: &[String]) -> Vec<String> {
    let mut list = vec!["--acp".to_string(), "--no-ask-user".into()];
    list.extend(FREE.map(|tool| format!("--allow-tool=office({tool})")));
    if !setup.connectors {
        list.push("--disable-builtin-mcps".into());
        list.extend(servers.iter().map(|name| format!("--disable-mcp-server={name}")));
    }
    if setup.access == Access::Read {
        list.extend(["--deny-tool=write", "--deny-tool=shell"].map(String::from));
    }
    list
}

fn start(office: &Shared, id: &str) -> Result<(), String> {
    let (desk, secret) =
        office.with(id, |s| (s.desk.clone(), s.secret.clone())).ok_or(crate::office::NO_DESK)?;
    office.with(id, |s| s.doing("Starts Copilot"));
    let folder = PathBuf::from(&desk.setup.folder);
    let mut arguments = arguments(&desk.setup, &own_servers(&folder));
    // Copilot can read the files that you add to a message.
    let files = added::folder(&office.home, id);
    let _ = std::fs::create_dir_all(&files);
    arguments.extend(["--add-dir".to_string(), files.display().to_string()]);
    let mut child = command(office, &arguments, &folder)?;
    let (lines, stdout) = connect(&mut child)?;
    let (prompts, inbox) = mpsc::unbounded_channel();
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let process = Process { number, prompts, stop: Arc::new(Notify::new()), kill: Arc::new(Notify::new()) };
    let listener = Listener {
        office: office.clone(),
        id: id.to_string(),
        server: server(office.port, &desk.id, &secret),
        desk,
        number,
        lines,
        calls: 0,
        open: HashMap::new(),
        session: None,
        ready: false,
        fresh: false,
        waiting: VecDeque::new(),
        pictures: false,
        stop: process.stop.clone(),
        kill: process.kill.clone(),
        say: None,
        think: None,
        steps: HashMap::new(),
        shown: HashSet::new(),
        stopping: None,
    };
    office.with(id, |s| s.copilot = Some(process));
    tokio::spawn(listener.listen(child, stdout, inbox));
    Ok(())
}

/// Connects a writer to the input of the process, and gives its output.
pub fn connect(child: &mut Child) -> Result<(mpsc::UnboundedSender<String>, ChildStdout), String> {
    let (lines, mut outbox) = mpsc::unbounded_channel::<String>();
    let mut stdin = child.stdin.take().ok_or("The program has no input.")?;
    tokio::spawn(async move {
        while let Some(line) = outbox.recv().await {
            if stdin.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                break;
            }
            let _ = stdin.flush().await;
        }
    });
    Ok((lines, child.stdout.take().ok_or("The program has no output.")?))
}

/// The tools of the office, for Copilot.
fn server(port: u16, id: &str, secret: &str) -> Value {
    json!({
        "type": "http",
        "name": "office",
        "url": format!("http://127.0.0.1:{port}/mcp/{id}"),
        "headers": [{"name": "Authorization", "value": format!("Bearer {secret}")}],
    })
}

fn hello() -> Value {
    json!({
        "protocolVersion": 1,
        // Copilot uses its own tools for files and commands.
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        "clientInfo": {"name": "office", "title": "The Office", "version": env!("CARGO_PKG_VERSION")},
    })
}

/// What the office asked, so that it knows what an answer is about.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Call {
    Hello,
    New,
    Load,
    Model,
    Prompt,
}

struct Listener {
    office: Shared,
    id: String,
    desk: Desk,
    server: Value,
    number: u64,
    lines: mpsc::UnboundedSender<String>,
    calls: u64,
    open: HashMap<u64, Call>,
    session: Option<String>,
    ready: bool,
    /// The session is new, so the first message tells the agent who it is.
    fresh: bool,
    /// The messages that came before the session was ready.
    waiting: VecDeque<Message>,
    /// This Copilot accepts pictures.
    pictures: bool,
    stop: Arc<Notify>,
    kill: Arc<Notify>,
    /// The items that get the streamed text.
    say: Option<u64>,
    think: Option<u64>,
    /// The tool calls of this turn. An update has only the fields that changed.
    steps: HashMap<String, Value>,
    /// The tool calls that you see in the conversation.
    shown: HashSet<String>,
    /// You pressed Stop. At this time we end the process.
    stopping: Option<Instant>,
}

impl Listener {
    /// Does work on the seat, but only while this process is the one at the desk.
    fn with<R>(&self, work: impl FnOnce(&mut Seat) -> R) -> Option<R> {
        self.office
            .with(&self.id, |s| {
                let mine = s.copilot.as_ref().is_some_and(|c| c.number == self.number);
                mine.then(|| work(s))
            })
            .flatten()
    }

    fn write(&self, message: &Value) {
        let _ = self.lines.send(message.to_string());
    }

    fn call(&mut self, call: Call, method: &str, params: &Value) {
        self.calls += 1;
        self.open.insert(self.calls, call);
        self.write(&json!({"jsonrpc": "2.0", "id": self.calls, "method": method, "params": params}));
    }

    async fn listen(
        mut self,
        mut child: Child,
        stdout: ChildStdout,
        mut inbox: mpsc::UnboundedReceiver<Message>,
    ) {
        let mut tree = KillTree(child.id());
        let stderr = child.stderr.take();
        let errors = tokio::spawn(async move {
            let mut last = Vec::new();
            if let Some(pipe) = stderr {
                let mut lines = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    last.push(line);
                    if last.len() > 12 {
                        last.remove(0);
                    }
                }
            }
            last.join("\n")
        });
        self.call(Call::Hello, "initialize", &hello());
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let deadline = self.stopping.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600));
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => {
                        if let Ok(message) = serde_json::from_str::<Value>(&line) {
                            self.handle(&message);
                        }
                    }
                    _ => break,
                },
                message = inbox.recv() => match message {
                    Some(text) if self.ready => self.prompt(&text),
                    Some(message) => self.waiting.push_back(message),
                    // The desk no longer uses this process.
                    None => break,
                },
                () = self.stop.notified() => self.cancel(),
                () = self.kill.notified() => break,
                () = tokio::time::sleep_until(deadline), if self.stopping.is_some() => break,
            }
        }
        self.lines = mpsc::unbounded_channel().0;
        // Give a process that ends by itself a moment, so its error text is complete.
        if tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_ok() {
            tree.0 = None;
        }
        drop(tree);
        let errors = tokio::time::timeout(Duration::from_secs(1), errors).await;
        let errors = errors.ok().and_then(Result::ok).unwrap_or_default();
        self.ended(&errors);
    }

    /// The process is gone. The next message starts a new one that continues the session.
    fn ended(&self, errors: &str) {
        let turn = self.with(|s| {
            s.copilot = None;
            if !s.is_busy() {
                return None;
            }
            if self.stopping.is_some() {
                s.push(Body::Info { text: "Stopped.".into() });
            } else {
                let cause = if errors.is_empty() { "It gave no reason." } else { errors };
                s.push(Body::Error { text: format!("Copilot stopped.\n{cause}") });
            }
            Some(s.turn)
        });
        if let Some(Some(turn)) = turn {
            self.office.finish(&self.id, turn);
        }
        self.office.save();
    }

    /// You pressed Stop.
    fn cancel(&mut self) {
        if self.waiting.is_empty() {
            self.write(
                &json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}),
            );
            self.stopping = Some(Instant::now() + STOP_TIME);
        } else {
            // Copilot did not get the message yet.
            self.waiting.clear();
            self.finish(Some(Body::Info { text: "Stopped.".into() }));
        }
    }

    fn finish(&mut self, last: Option<Body>) {
        self.stopping = None;
        (self.say, self.think) = (None, None);
        self.steps.clear();
        self.shown.clear();
        let turn = self.with(|s| {
            last.map(|body| s.push(body));
            s.turn
        });
        if let Some(turn) = turn {
            self.office.finish(&self.id, turn);
        }
    }

    fn prompt(&mut self, message: &Message) {
        let text = &message.text;
        // A new session, or a job that changed, needs the description of the agent.
        let stale = self.with(|s| std::mem::take(&mut s.desk.stale_prompt)).unwrap_or(false);
        let text = if std::mem::take(&mut self.fresh) || stale {
            let repo = self.office.with(&self.id, |s| s.git.clone()).flatten();
            let repo = repo.or_else(|| git::quick(&self.desk.setup.folder));
            introduce(&about(&self.desk.setup, repo.as_ref()), text)
        } else {
            text.to_string()
        };
        self.with(|s| s.doing("Thinks"));
        let files = if self.pictures { message.files.as_slice() } else { &[] };
        let picture = |kind: &str, data| json!({"type": "image", "mimeType": kind, "data": data});
        let mut prompt = added::parts(files, picture);
        prompt.push(json!({"type": "text", "text": text}));
        let params = json!({"sessionId": self.session, "prompt": prompt});
        self.call(Call::Prompt, "session/prompt", &params);
    }

    fn handle(&mut self, message: &Value) {
        match message["method"].as_str() {
            Some("session/update") => {
                // While it opens an old session, Copilot repeats the whole conversation.
                if self.ready {
                    self.update(&message["params"]["update"]);
                }
            }
            Some("session/request_permission") => self.question(message),
            Some(_) if !message["id"].is_null() => self.write(&json!({
                "jsonrpc": "2.0", "id": message["id"],
                "error": {"code": -32601, "message": "The office does not support this."},
            })),
            Some(_) => {}
            None => {
                if let Some(call) = message["id"].as_u64().and_then(|id| self.open.remove(&id)) {
                    self.answer(call, message);
                }
            }
        }
    }

    /// Copilot answers something that the office asked.
    fn answer(&mut self, call: Call, message: &Value) {
        let (result, error) = (&message["result"], &message["error"]);
        if call == Call::Prompt {
            self.done(result, error);
            return;
        }
        if error["code"].as_i64() == Some(LOGIN_CODE) && call != Call::Model {
            self.no_login();
            return;
        }
        let new = json!({"cwd": self.desk.setup.folder, "mcpServers": [self.server]});
        if call == Call::Hello {
            self.pictures = result["agentCapabilities"]["promptCapabilities"]["image"] == true;
        }
        match call {
            Call::Hello if error.is_null() => match self.desk.session.clone() {
                Some(session) if result["agentCapabilities"]["loadSession"] == true => {
                    let mut load = new;
                    load["sessionId"] = json!(session);
                    self.session = Some(session);
                    self.call(Call::Load, "session/load", &load);
                }
                old => {
                    if old.is_some() {
                        self.lost();
                    }
                    self.call(Call::New, "session/new", &new);
                }
            },
            Call::Load if !error.is_null() => {
                self.lost();
                self.call(Call::New, "session/new", &new);
            }
            Call::New if error.is_null() && result["sessionId"].is_string() => {
                self.session = result["sessionId"].as_str().map(String::from);
                self.fresh = true;
                let session = self.session.clone();
                self.with(|s| s.desk.session = session);
                self.office.save();
                self.choose_model(result);
            }
            Call::Load => self.choose_model(result),
            Call::Model => {
                if !error.is_null() {
                    let text = format!(
                        "Copilot does not use the model {}, so it chooses one itself. {}",
                        self.desk.setup.model,
                        problem_of(error)
                    );
                    self.with(|s| s.push(Body::Info { text }));
                }
                self.begin();
            }
            _ => self.give_up(format!("Copilot does not start. {}", problem_of(error))),
        }
    }

    /// Sets the model of the agent, when it is not the one that Copilot has already.
    fn choose_model(&mut self, result: &Value) {
        let (models, now, option) = models_of(result);
        if !models.is_empty() {
            *self.office.copilot_models.lock().unwrap() = models;
        }
        let wanted = self.desk.setup.model.clone();
        if wanted == now || wanted == AUTO && option.is_none() {
            self.begin();
            return;
        }
        let session = &self.session;
        match option {
            Some(option) => {
                let params = json!({"sessionId": session, "configId": option, "value": wanted});
                self.call(Call::Model, "session/set_config_option", &params);
            }
            None => {
                let params = json!({"sessionId": session, "modelId": wanted});
                self.call(Call::Model, "session/set_model", &params);
            }
        }
    }

    fn begin(&mut self) {
        self.ready = true;
        for message in std::mem::take(&mut self.waiting) {
            self.prompt(&message);
        }
    }

    fn no_login(&mut self) {
        self.give_up(format!("{NO_LOGIN} Sign in, and send your message again."));
    }

    /// Ends the turn and this process. The next message starts a new one, which has the new login.
    fn give_up(&mut self, text: String) {
        self.waiting.clear();
        let turn = self.with(|s| {
            s.push(Body::Error { text });
            s.copilot = None;
            s.turn
        });
        if let Some(turn) = turn {
            self.office.finish(&self.id, turn);
        }
    }

    fn lost(&mut self) {
        let text = "Copilot no longer has the older part of this conversation. The agent starts again, and knows \
                    only your last message.";
        self.with(|s| {
            s.desk.session = None;
            s.push(Body::Info { text: text.into() });
        });
    }

    /// The turn is ready.
    fn done(&mut self, result: &Value, error: &Value) {
        if error["code"].as_i64() == Some(LOGIN_CODE) {
            self.no_login();
            return;
        }
        let info = |text: &str| Some(Body::Info { text: text.into() });
        let last = if self.stopping.is_some() || result["stopReason"] == "cancelled" {
            info("Stopped.")
        } else if !error.is_null() {
            let text = problem_of(error);
            Some(if is_limit(&text) { Body::Limit { text } } else { Body::Error { text } })
        } else {
            match result["stopReason"].as_str() {
                Some("max_tokens") => {
                    info("The answer is cut, because it is too long. Say \"continue\" to go on.")
                }
                Some("max_turn_requests") => {
                    info("Copilot stopped after the maximum number of steps. Say \"continue\" to go on.")
                }
                Some("refusal") => Some(Body::Error { text: "Copilot does not answer this message.".into() }),
                _ => None,
            }
        };
        self.finish(last);
    }

    fn update(&mut self, update: &Value) {
        match update["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => self.stream(&update["content"], false),
            "agent_thought_chunk" => self.stream(&update["content"], true),
            "tool_call" | "tool_call_update" => self.step(update),
            "config_option_update" => {
                let (models, ..) = models_of(update);
                if !models.is_empty() {
                    *self.office.copilot_models.lock().unwrap() = models;
                }
            }
            _ => {}
        }
    }

    fn stream(&mut self, content: &Value, thought: bool) {
        let Some(more) = content["text"].as_str().filter(|t| !t.is_empty()) else { return };
        // After a thought, the next words are a new answer.
        *(if thought { &mut self.say } else { &mut self.think }) = None;
        let item = if thought { self.think } else { self.say };
        if item.is_none() && more.trim().is_empty() {
            return;
        }
        let item = self.with(|s| match item {
            Some(item) => {
                s.append(item, more);
                item
            }
            None => {
                s.begin_if_idle();
                s.doing(if thought { "Thinks" } else { "Writes" });
                let text = more.trim_start().to_string();
                s.push(if thought { Body::Think { text } } else { Body::Say { text } })
            }
        });
        *(if thought { &mut self.think } else { &mut self.say }) = item;
    }

    fn step(&mut self, update: &Value) {
        (self.say, self.think) = (None, None);
        let id = update["toolCallId"].as_str().unwrap_or("").to_string();
        let call = self.steps.entry(id.clone()).or_insert_with(|| json!({}));
        merge(call, update);
        let call = call.clone();
        // You see the page itself in place of the step.
        if office_tool(&call) == Some(pages::TOOL) {
            self.with(|s| s.doing("Makes a page"));
            return;
        }
        let (title, show) = words_of(&call, &self.desk.setup.folder);
        let new = self.shown.insert(id.clone());
        let status = call["status"].as_str().unwrap_or("").to_string();
        self.with(|s| {
            if new {
                s.push(Body::Tool {
                    call: id.clone(),
                    title: title.clone(),
                    preview: show,
                    output: None,
                    ok: None,
                });
            } else {
                s.change_step(&id, title.clone(), show);
            }
            match status.as_str() {
                "completed" | "failed" => {
                    s.tool_result(&id, &output_of(&call), status == "completed");
                    s.doing("Thinks");
                }
                _ => s.doing(&title),
            }
        });
    }

    /// Copilot asks for permission.
    fn question(&self, message: &Value) {
        let request = message["id"].clone();
        let params = &message["params"];
        // The question can have less than the step that you see already.
        let mut call = params["toolCall"]["toolCallId"]
            .as_str()
            .and_then(|id| self.steps.get(id))
            .cloned()
            .unwrap_or_else(|| json!({}));
        merge(&mut call, &params["toolCall"]);
        let options = params["options"].as_array().cloned().unwrap_or_default();
        let folder = self.desk.setup.folder.clone();
        let (office, id, lines) = (self.office.clone(), self.id.clone(), self.lines.clone());
        tokio::spawn(async move {
            let answer = decide(&office, &id, &call, &folder).await;
            let kinds: &[&str] = match answer {
                // "Always" is a rule of the office. Copilot would save it in its own settings.
                Answer::Yes | Answer::Always => &["allow_once", "allow_always"],
                Answer::No => &["reject_once", "reject_always"],
                Answer::Gone => &[],
            };
            let option = kinds.iter().find_map(|kind| options.iter().find(|o| o["kind"] == *kind));
            let outcome = match option {
                Some(option) => json!({"outcome": "selected", "optionId": option["optionId"]}),
                None => json!({"outcome": "cancelled"}),
            };
            let reply = json!({"jsonrpc": "2.0", "id": request, "result": {"outcome": outcome}});
            let _ = lines.send(reply.to_string());
        });
    }
}

/// Decides about a step with the permissions of the agent, or asks you.
async fn decide(office: &Shared, id: &str, call: &Value, folder: &str) -> Answer {
    if office_tool(call).is_some() {
        return Answer::Yes;
    }
    let key = approval_key(call);
    let Some((access, allowed)) = office.with(id, |s| (s.desk.setup.access, s.allowed.contains(&key))) else {
        return Answer::Gone;
    };
    let only_reads = matches!(call["kind"].as_str(), Some("read" | "search" | "fetch" | "think"));
    match access {
        Access::All => return Answer::Yes,
        Access::Read if !only_reads => return Answer::No,
        Access::Edit if edits_project(call, folder) => return Answer::Yes,
        _ if allowed => return Answer::Yes,
        _ => {}
    }
    let (title, show) = words_of(call, folder);
    let answer = office.ask(id, title, show, true, None).await;
    if answer == Answer::Always {
        office.with(id, |s| s.allowed.insert(key));
    }
    answer
}

/// "Always" is for all changes of files, for all pages of a site, and for exactly the same command.
fn approval_key(call: &Value) -> String {
    let input = &call["rawInput"];
    match call["kind"].as_str().unwrap_or("other") {
        "edit" => "files".into(),
        "execute" => format!("command:{}", command_of(input).unwrap_or_default()),
        "fetch" => {
            let url = input["url"].as_str().unwrap_or("");
            let host = reqwest::Url::parse(url).ok().and_then(|url| url.host_str().map(String::from));
            format!("site:{}", host.unwrap_or_else(|| url.to_string()))
        }
        kind => format!("{kind}:{}:{input}", call["title"].as_str().unwrap_or("")),
    }
}

/// True when the step only changes files in the project, and not the settings of Git.
fn edits_project(call: &Value, folder: &str) -> bool {
    let list = |key: &str| call[key].as_array().cloned().unwrap_or_default();
    let mut paths: Vec<String> =
        list("locations").iter().filter_map(|l| l["path"].as_str().map(String::from)).collect();
    paths.extend(list("content").iter().filter_map(|c| c["path"].as_str().map(String::from)));
    let inside = |path: &String| crate::tools::in_project(Path::new(folder), path).is_ok();
    call["kind"] == "edit" && !paths.is_empty() && paths.iter().all(inside)
}

/// The tool of the office that a call uses, if it is one of the free ones.
fn office_tool(call: &Value) -> Option<&'static str> {
    if matches!(call["kind"].as_str(), Some("edit" | "delete" | "move" | "execute")) {
        return None;
    }
    let names = [&call["name"], &call["title"], &call["rawInput"]["toolName"]];
    let names: Vec<&str> = names.iter().filter_map(|n| n.as_str()).collect();
    FREE.into_iter().find(|tool| {
        names.iter().any(|name| {
            let start = name.trim_end_matches(')').strip_suffix(tool);
            start.is_some_and(|s| {
                let server = s.trim_end_matches(|c: char| !c.is_alphanumeric());
                server == "office" || server == "mcp__office" || s.is_empty() && *tool != git::PIPELINES
            })
        })
    })
}

fn merge(call: &mut Value, update: &Value) {
    for (key, value) in update.as_object().into_iter().flatten() {
        if !value.is_null() && key != "sessionUpdate" {
            call[key.as_str()] = value.clone();
        }
    }
}

fn command_of(input: &Value) -> Option<String> {
    ["command", "cmd", "script"].iter().find_map(|key| input[*key].as_str().map(String::from))
}

/// A step in the words of the office, and what you see of it.
fn words_of(call: &Value, folder: &str) -> (String, Value) {
    let input = &call["rawInput"];
    let path = call["locations"][0]["path"]
        .as_str()
        .or_else(|| ["path", "file_path", "filePath"].iter().find_map(|key| input[*key].as_str()));
    let tell = |tool: &str, input: Value| (describe(tool, &input, folder), preview(tool, &input, folder));
    let change = call["content"].as_array().into_iter().flatten().find(|c| c["type"] == "diff");
    if let Some(change) = change {
        let (path, new) = (&change["path"], change["newText"].as_str().unwrap_or(""));
        return match change["oldText"].as_str() {
            None | Some("") => tell("Write", json!({"file_path": path, "content": new})),
            Some(old) => {
                let (old, new) = only_changes(old, new);
                tell("Edit", json!({"file_path": path, "old_string": old, "new_string": new}))
            }
        };
    }
    let title = call["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Uses a tool");
    match (call["kind"].as_str().unwrap_or(""), path) {
        ("execute", _) if command_of(input).is_some() => tell("Bash", json!({"command": command_of(input)})),
        ("read", Some(path)) => tell("Read", json!({"file_path": path})),
        ("edit", Some(path)) => {
            let (title, _) = tell("Edit", json!({"file_path": path}));
            (title, preview("other", input, folder))
        }
        ("fetch", _) if input["url"].is_string() => tell("WebFetch", json!({"url": input["url"]})),
        _ => {
            let title = title.lines().next().unwrap_or("").chars().take(120).collect::<String>();
            (title, if input.is_null() { json!({}) } else { preview("other", input, folder) })
        }
    }
}

/// The lines that are different, with some lines around them. Copilot can give the whole file.
fn only_changes(old: &str, new: &str) -> (String, String) {
    const AROUND: usize = 2;
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let shorter = old.len().min(new.len());
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count().min(shorter - start);
    let part = |lines: &[&str]| {
        lines[start.saturating_sub(AROUND)..(lines.len() - end + AROUND).min(lines.len())].join("\n")
    };
    (part(&old), part(&new))
}

/// The text that a step gave.
fn output_of(call: &Value) -> String {
    let parts = call["content"].as_array().into_iter().flatten();
    let texts: Vec<&str> = parts.filter_map(|part| part["content"]["text"].as_str()).collect();
    if !texts.is_empty() {
        return texts.join("\n");
    }
    match &call["rawOutput"] {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => ["content", "output", "message"]
            .iter()
            .find_map(|key| other[*key].as_str().map(String::from))
            .unwrap_or_else(|| cut(&serde_json::to_string_pretty(other).unwrap_or_default(), 6000)),
    }
}

pub fn problem_of(error: &Value) -> String {
    let details =
        error["data"]["details"].as_str().or(error["data"]["message"].as_str()).or(error["data"].as_str());
    let message = error["message"].as_str().unwrap_or("The program gave an error.");
    match details {
        Some(details) if details != message => format!("{message}: {details}"),
        _ => message.to_string(),
    }
}

/// Copilot has no code for a limit, so only its words tell it.
fn is_limit(text: &str) -> bool {
    let text = text.to_lowercase();
    ["quota", "rate limit", "usage limit", "premium request", "additional usage"]
        .iter()
        .any(|w| text.contains(w))
}

/// The models in an answer, the model that Copilot uses now, and the option that changes it.
fn models_of(result: &Value) -> (Vec<Model>, String, Option<String>) {
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let options = result["configOptions"].as_array().cloned().unwrap_or_default();
    if let Some(option) = options.iter().find(|o| o["category"] == "model" || o["id"] == "model") {
        // The options can be in groups.
        let entries = option["options"].as_array().cloned().unwrap_or_default();
        let entries = entries.into_iter().flat_map(|entry| match entry["options"].as_array() {
            Some(group) => group.clone(),
            None => vec![entry],
        });
        let models = entries.map(|m| Model { id: text(&m["value"]), name: text(&m["name"]) }).collect();
        return (models, text(&option["currentValue"]), Some(text(&option["id"])));
    }
    let models = result["models"]["availableModels"].as_array().cloned().unwrap_or_default();
    let models = models.iter().map(|m| Model { id: text(&m["modelId"]), name: text(&m["name"]) }).collect();
    (models, text(&result["models"]["currentModelId"]), None)
}

/// The names of the models. Copilot tells them only after the login, so the list can have one name.
pub fn known_models(office: &Office) -> Vec<String> {
    let known = office.copilot_models.lock().unwrap().clone();
    let others = known.into_iter().map(|m| m.id).filter(|id| id != AUTO);
    std::iter::once(AUTO.to_string()).chain(others).collect()
}

/// The protocol has no place for a description of the agent, so it is in the first message.
pub fn introduce(about: &str, text: &str) -> String {
    format!("(About you: {about})\n\nMy message:\n\n{text}")
}

/// Who the agent is.
pub fn about(setup: &Setup, repo: Option<&git::Look>) -> String {
    let mut text = format!(
        "Your name is {}. You work at your own desk in an office with other agents. You work alone \
         on the project in this folder. I read your answers in a small side panel, so keep them short. For a \
         report, a document or an overview, use the tool {} of the server office.",
        setup.name,
        pages::TOOL
    );
    if setup.access == Access::Read {
        text.push_str(" You can only read. When a change is necessary, describe it.");
    }
    if let Some(repo) = repo {
        text.push_str("\n\n");
        text.push_str(&git::rules(repo, setup.access));
    }
    if !setup.role.trim().is_empty() {
        text.push_str("\n\nYour job:\n");
        text.push_str(setup.role.trim());
    }
    text
}

/// If you can use a program: the program itself, the login and the models.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub installed: bool,
    pub signed_in: bool,
    pub models: Vec<Model>,
    pub problem: Option<String>,
}

/// Starts Copilot for a moment and asks it for a session, because only that tells if you are signed in.
pub async fn state(office: &Shared) -> State {
    if let Err(problem) = find(office) {
        return State { problem: Some(problem), ..State::default() };
    }
    match tokio::time::timeout(Duration::from_secs(40), ask(office)).await {
        Ok(Ok(models)) => {
            *office.copilot_models.lock().unwrap() = models.clone();
            State { installed: true, signed_in: true, models, problem: None }
        }
        Ok(Err(problem)) => State { installed: true, problem, ..State::default() },
        Err(_) => {
            State { installed: true, problem: Some("Copilot does not answer.".into()), ..State::default() }
        }
    }
}

/// The models. There is no text in the error when you are not signed in.
async fn ask(office: &Shared) -> Result<Vec<Model>, Option<String>> {
    let folder = office.home.join("copilot");
    std::fs::create_dir_all(&folder).map_err(|e| Some(e.to_string()))?;
    let arguments = arguments(&Setup::default(), &own_servers(&folder));
    let mut child = command(office, &arguments, &folder).map_err(Some)?;
    let _tree = KillTree(child.id());
    let (lines, stdout) = connect(&mut child).map_err(Some)?;
    let send = |id: u64, method: &str, params: Value| {
        let _ =
            lines.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string());
    };
    send(1, "initialize", hello());
    let mut output = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = output.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if message["method"].is_string() {
            continue;
        }
        if message["error"]["code"].as_i64() == Some(LOGIN_CODE) {
            return Err(None);
        }
        if !message["error"].is_null() {
            return Err(Some(problem_of(&message["error"])));
        }
        if message["id"] == 1 {
            send(2, "session/new", json!({"cwd": folder.display().to_string(), "mcpServers": []}));
        } else if message["id"] == 2 {
            return Ok(models_of(&message["result"]).0);
        }
    }
    Err(Some("Copilot stopped before it answered.".into()))
}

/// Opens a window in which you sign in, and waits until you are ready.
pub async fn login(office: &Shared) -> Result<(), String> {
    let program = find(office)?;
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("cmd.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // "start" opens a window of its own, because Copilot asks and tells things there. The second cmd
            // closes that window after the login, and keeps it open when you must read a problem.
            command.raw_arg(format!(
                r#"/s /c "start "Sign in to Copilot" /wait cmd.exe /s /c ""{}" login || pause"""#,
                program.display()
            ));
        }
        command
    } else {
        let mut command = std::process::Command::new(program);
        command.arg("login");
        command
    };
    hide_window(&mut command);
    let time = Duration::from_secs(600);
    let mut child = Command::from(command).kill_on_drop(true).spawn().map_err(|e| e.to_string())?;
    match tokio::time::timeout(time, child.wait()).await {
        Ok(result) => result.map(|_| ()).map_err(|e| e.to_string()),
        Err(_) => Err("The login took too long. Try it again.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_agent_can_not_write_and_has_no_other_servers() {
        let setup = Setup { access: Access::Read, ..Setup::default() };
        let line = arguments(&setup, &["figma".into()]).join(" ");
        assert!(line.starts_with("--acp ") && line.contains("--deny-tool=write --deny-tool=shell"));
        assert!(line.contains("--disable-builtin-mcps --disable-mcp-server=figma"));
        assert!(line.contains("--allow-tool=office(show_page)"));
        let line = arguments(&Setup { connectors: true, ..Setup::default() }, &["figma".into()]).join(" ");
        assert!(!line.contains("figma") && !line.contains("--deny-tool"));
    }

    #[test]
    fn a_step_gets_the_words_of_the_office() {
        let folder = "D:\\Shop";
        let command = json!({"kind": "execute", "title": "Run tests", "rawInput": {"command": "npm test"}});
        assert_eq!(words_of(&command, folder).0, "Runs npm test");
        let read = json!({"kind": "read", "title": "x", "locations": [{"path": "D:\\Shop\\src\\a.ts"}]});
        assert_eq!(words_of(&read, folder).0, "Reads src/a.ts");
        let diff = json!({"type": "diff", "path": "D:\\Shop\\a.ts", "oldText": "1\n2\n3\n4\n5\n6", "newText": "1\n2\n3\n4\n5\n7"});
        let (title, show) = words_of(&json!({"kind": "edit", "title": "x", "content": [diff]}), folder);
        assert_eq!(title, "Edits a.ts");
        assert_eq!((&show["old"], &show["new"]), (&json!("4\n5\n6"), &json!("4\n5\n7")));
        let other = json!({"kind": "other", "title": "github-search", "rawInput": {"q": "x"}});
        assert_eq!(words_of(&other, folder).0, "github-search");
    }

    #[test]
    fn only_the_tools_of_the_office_are_free() {
        let call = |kind: &str, title: &str| json!({"kind": kind, "title": title});
        assert_eq!(office_tool(&call("other", "show_page")), Some("show_page"));
        assert_eq!(office_tool(&call("other", "office-pipelines")), Some("pipelines"));
        assert_eq!(office_tool(&call("other", "mcp__office__send_note")), Some("send_note"));
        assert_eq!(office_tool(&call("other", "office(show_page)")), Some("show_page"));
        assert_eq!(office_tool(&call("other", "azure-pipelines")), None);
        assert_eq!(office_tool(&call("other", "pipelines")), None);
        assert_eq!(office_tool(&call("execute", "show_page")), None);
    }

    #[test]
    fn the_same_text_at_both_ends_stays_out_of_a_change() {
        assert_eq!(only_changes("a\nb", "a\nb"), ("a\nb".into(), "a\nb".into()));
        assert_eq!(only_changes("a\na", "a\na\na"), ("a\na".into(), "a\na\na".into()));
        let old: Vec<String> = (0..50).map(|n| n.to_string()).collect();
        let mut new = old.clone();
        new[25] = "x".into();
        let (old, new) = only_changes(&old.join("\n"), &new.join("\n"));
        assert_eq!((old.as_str(), new.as_str()), ("23\n24\n25\n26\n27", "23\n24\nx\n26\n27"));
    }

    #[test]
    fn the_models_come_from_the_options_or_from_the_older_list() {
        let new = json!({"configOptions": [{"id": "mode", "category": "mode"}, {"id": "model", "category": "model",
            "currentValue": "auto", "options": [{"value": "auto", "name": "Auto"}, {"value": "gpt-5", "name": "GPT-5"}]}]});
        let (models, now, option) = models_of(&new);
        assert_eq!((models.len(), now.as_str(), option.as_deref()), (2, "auto", Some("model")));
        let old =
            json!({"models": {"currentModelId": "a", "availableModels": [{"modelId": "a", "name": "A"}]}});
        assert_eq!(models_of(&old), (vec![Model { id: "a".into(), name: "A".into() }], "a".into(), None));
    }
}
