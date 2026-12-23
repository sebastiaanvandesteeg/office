//! An OpenAI desk: one Codex process that stays alive between messages.
//!
//! We talk the app-server protocol with it: JSON lines over stdin and stdout. The process uses your own
//! ChatGPT login. `codex app-server generate-ts --out <folder>` writes all messages of the protocol.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::{Mutex, Notify, mpsc};
use tokio::time::Instant;

use crate::added::Message;
use crate::copilot::{AUTO, FREE, Model, Process, State, about, connect, introduce, problem_of};
use crate::desk::{Access, Answer, Body, Desk, cut, describe, preview};
use crate::office::{Office, Seat, Shared, now};
use crate::tools::{KillTree, find_program, hide_window, in_project};
use crate::{added, git, lead, pages, shell};

/// The start of the error when you did not sign in. The interface shows a button next to it.
pub const NO_LOGIN: &str = "You are not signed in to OpenAI.";
/// How long Codex gets to stop by itself.
const STOP_TIME: Duration = Duration::from_secs(6);
/// What the agent must know about commands. See shell.rs.
const READING: &str = "To read files, use simple commands, such as Get-Content, Get-ChildItem, Select-String, \
    rg, git status and git diff, without variables, blocks and redirection. The office approves these at once.";
/// The parts of Codex that the general chat does not get.
const LEAD_OFF: [&str; 8] = [
    "shell_tool",
    "unified_exec",
    "view_image",
    "goals",
    "image_generation",
    "hooks",
    "sleep_tool",
    "multi_agent",
];

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Sends a message, and starts Codex first if it does not run.
pub fn send(office: &Shared, id: &str, message: Message) -> Result<(), String> {
    if office.with(id, |s| s.codex.is_none()).unwrap_or(false) {
        start(office, id)?;
    }
    office.with(id, |s| s.codex.as_ref().map(|c| c.send(message)));
    Ok(())
}

/// Finds the program. The ChatGPT extension of Visual Studio Code has it too.
fn find(office: &Office) -> Result<PathBuf, String> {
    let name = office.settings().codex_command;
    let known = || {
        let places = [("LOCALAPPDATA", "Microsoft\\WinGet\\Links\\codex.exe"), ("APPDATA", "npm\\codex.cmd")];
        let mut places =
            places.iter().filter_map(|(folder, file)| Some(Path::new(&std::env::var_os(folder)?).join(file)));
        places.find(|path| path.is_file()).or_else(in_extension)
    };
    find_program(&name).or_else(|| (name.trim() == "codex").then(known).flatten()).ok_or_else(|| {
        format!(
            "Can't find \"{}\". Install Codex, or the ChatGPT extension of Visual Studio Code. You can also set \
             the path of Codex in the settings of the office.",
            name.trim()
        )
    })
}

/// The program in the newest ChatGPT extension.
fn in_extension() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let folders =
        [".vscode", ".vscode-insiders", ".cursor"].map(|editor| home.join(editor).join("extensions"));
    let all = folders.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten();
    let programs = all.filter_map(|entry| {
        let version = version_of(&entry.file_name().to_string_lossy())?;
        let program = entry.path().join("bin").join("windows-x86_64").join("codex.exe");
        program.is_file().then_some((version, program))
    });
    programs.max().map(|(_, program)| program)
}

fn version_of(folder: &str) -> Option<Vec<u64>> {
    let version = folder.strip_prefix("openai.chatgpt-")?.split('-').next()?;
    version.split('.').map(|part| part.parse().ok()).collect()
}

fn command(office: &Office, folder: &Path) -> Result<Child, String> {
    let mut command = std::process::Command::new(find(office)?);
    command.arg("app-server").current_dir(folder).env("NO_COLOR", "1");
    hide_window(&mut command);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Can't start Codex in {}: {e}", folder.display()))
}

fn start(office: &Shared, id: &str) -> Result<(), String> {
    let (desk, secret, alone) = office
        .with(id, |s| (s.desk.clone(), s.secret.clone(), s.codex_alone.clone()))
        .ok_or(crate::office::NO_DESK)?;
    office.with(id, |s| s.doing("Starts Codex"));
    let mut child = command(office, Path::new(&desk.setup.folder))?;
    let (lines, stdout) = connect(&mut child)?;
    let (prompts, inbox) = mpsc::unbounded_channel();
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let process = Process { number, prompts, stop: Arc::new(Notify::new()), kill: Arc::new(Notify::new()) };
    let listener = Listener {
        office: office.clone(),
        id: id.to_string(),
        secret,
        desk,
        number,
        lines,
        calls: 0,
        open: HashMap::new(),
        thread: None,
        turn: None,
        ready: false,
        waiting: VecDeque::new(),
        stop: process.stop.clone(),
        kill: process.kill.clone(),
        say: None,
        think: None,
        steps: HashMap::new(),
        shown: HashSet::new(),
        stopping: None,
        over: false,
    };
    office.with(id, |s| s.codex = Some(process));
    tokio::spawn(listener.listen(child, stdout, inbox, alone));
    Ok(())
}

fn hello() -> Value {
    json!({
        "clientInfo": {"name": "office", "title": "The Office", "version": env!("CARGO_PKG_VERSION")},
        "capabilities": null,
    })
}

/// What the office asked, so that it knows what an answer is about.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Call {
    Hello,
    Account,
    Config,
    New,
    Load,
    Prompt,
    Stop,
}

struct Listener {
    office: Shared,
    id: String,
    desk: Desk,
    secret: String,
    number: u64,
    lines: mpsc::UnboundedSender<String>,
    calls: u64,
    open: HashMap<u64, Call>,
    /// The conversation in Codex. A helper of the agent has a thread of its own.
    thread: Option<String>,
    turn: Option<String>,
    ready: bool,
    /// The messages that came before the thread was ready.
    waiting: VecDeque<Message>,
    stop: Arc<Notify>,
    kill: Arc<Notify>,
    /// The parts of Codex that stream now, with the items that get the text.
    say: Option<(String, u64)>,
    think: Option<(String, u64)>,
    /// The commands and changes of this turn. A question has only the id of a change.
    steps: HashMap<String, Value>,
    /// The steps that you see in the conversation.
    shown: HashSet<String>,
    /// You pressed Stop. At this time we end the process.
    stopping: Option<Instant>,
    /// The office no longer needs this process.
    over: bool,
}

impl Listener {
    /// Does work on the seat, but only while this process is the one at the desk.
    fn with<R>(&self, work: impl FnOnce(&mut Seat) -> R) -> Option<R> {
        self.office
            .with(&self.id, |s| {
                let mine = s.codex.as_ref().is_some_and(|c| c.number == self.number);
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
        self.write(&json!({"id": self.calls, "method": method, "params": params}));
    }

    async fn listen(
        mut self,
        mut child: Child,
        stdout: ChildStdout,
        mut inbox: mpsc::UnboundedReceiver<Message>,
        alone: Arc<Mutex<()>>,
    ) {
        let tree = KillTree(child.id());
        let stderr = child.stderr.take();
        let errors = tokio::spawn(async move {
            let mut last = VecDeque::new();
            if let Some(pipe) = stderr {
                let mut lines = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    last.push_back(line);
                    if last.len() > 12 {
                        last.pop_front();
                    }
                }
            }
            Vec::from(last).join("\n")
        });
        // The older process of this agent keeps the thread locked until it is gone.
        let _alone = alone.lock_owned().await;
        self.call(Call::Hello, "initialize", &hello());
        let mut lines = BufReader::new(stdout).lines();
        while !self.over {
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
        // Codex starts commands that can go on without it, so all of them end here together.
        drop(tree);
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
        let errors = tokio::time::timeout(Duration::from_secs(1), errors).await;
        self.ended(&errors.ok().and_then(Result::ok).unwrap_or_default());
    }

    /// The process is gone. The next message starts a new one that continues the thread.
    fn ended(&self, errors: &str) {
        let turn = self.with(|s| {
            s.codex = None;
            if !s.is_busy() {
                return None;
            }
            if self.stopping.is_some() {
                s.push(Body::Info { text: "Stopped.".into() });
            } else {
                let cause = if errors.is_empty() { "It gave no reason." } else { errors };
                s.push(Body::Error { text: format!("Codex stopped.\n{cause}") });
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
            self.stopping = Some(Instant::now() + STOP_TIME);
            self.interrupt();
        } else {
            // Codex did not get the message yet.
            self.waiting.clear();
            self.finish(Some(Body::Info { text: "Stopped.".into() }));
        }
    }

    fn interrupt(&mut self) {
        if let (Some(thread), Some(turn)) = (&self.thread, &self.turn) {
            let params = json!({"threadId": thread, "turnId": turn});
            self.call(Call::Stop, "turn/interrupt", &params);
        }
    }

    fn finish(&mut self, last: Option<Body>) {
        self.stopping = None;
        self.turn = None;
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

    /// Ends the turn and this process. The next message starts a new one.
    fn leave(&mut self, last: Body) {
        self.waiting.clear();
        self.over = true;
        let turn = self.with(|s| {
            s.push(last);
            s.codex = None;
            s.turn
        });
        if let Some(turn) = turn {
            self.office.finish(&self.id, turn);
        }
    }

    fn no_login(&mut self) {
        // The new process has the new login.
        self.leave(Body::Error { text: format!("{NO_LOGIN} Sign in, and send your message again.") });
    }

    fn about(&self) -> String {
        if self.desk.setup.lead {
            return lead::job(&self.desk.setup.name);
        }
        let repo = self.office.with(&self.id, |s| s.git.clone()).flatten();
        let repo = repo.or_else(|| git::quick(&self.desk.setup.folder));
        let mut text = about(&self.desk.setup, repo.as_ref());
        text.push_str("\n\n");
        text.push_str(READING);
        if self.desk.setup.access == Access::Read {
            text.push_str(" It refuses all other commands.");
        }
        text
    }

    fn prompt(&mut self, message: &Message) {
        let text = &message.text;
        // Codex keeps the first description in the thread, so a job that changed goes with the message.
        let stale = self.with(|s| std::mem::take(&mut s.desk.stale_prompt)).unwrap_or(false);
        let text = if stale { introduce(&self.about(), text) } else { text.to_string() };
        self.with(|s| s.doing("Thinks"));
        let pictures = message.files.iter().filter(|file| Path::new(&file.path).exists());
        let mut input: Vec<Value> =
            pictures.map(|file| json!({"type": "localImage", "path": file.path})).collect();
        input.push(json!({"type": "text", "text": text, "text_elements": []}));
        self.call(Call::Prompt, "turn/start", &json!({"threadId": self.thread, "input": input}));
    }

    fn handle(&mut self, message: &Value) {
        let params = &message["params"];
        match message["method"].as_str() {
            Some(method) if !message["id"].is_null() => self.question(method, &message["id"], params),
            // This is about your plan, and not about a thread.
            Some("account/rateLimits/updated") => {
                self.office.set_chatgpt(windows_of(&params["rateLimits"]), false);
            }
            Some(method) => {
                let item = &params["item"];
                if let (Some(id), Some("commandExecution" | "fileChange")) =
                    (item["id"].as_str(), item["type"].as_str())
                {
                    self.steps.insert(id.into(), item.clone());
                }
                // You see the work of the agent, and not that of its helpers.
                if self.ready && params["threadId"].as_str() == self.thread.as_deref() {
                    self.news(method, params);
                }
            }
            None => {
                if let Some(call) = message["id"].as_u64().and_then(|id| self.open.remove(&id)) {
                    self.answer(call, &message["result"], &message["error"]);
                }
            }
        }
    }

    /// Codex answers something that the office asked.
    fn answer(&mut self, call: Call, result: &Value, error: &Value) {
        match call {
            Call::Hello if error.is_null() => {
                self.write(&json!({"method": "initialized"}));
                self.call(Call::Account, "account/read", &json!({}));
            }
            Call::Account if signed_out(result) => self.no_login(),
            Call::Account if error.is_null() => {
                let params = json!({"includeLayers": false, "cwd": self.desk.setup.folder});
                self.call(Call::Config, "config/read", &params);
            }
            Call::Config if error.is_null() => {
                let servers = result["config"]["mcp_servers"].as_object();
                let servers: Vec<String> =
                    servers.into_iter().flatten().map(|(name, _)| name.clone()).collect();
                let mut params =
                    settings(&self.desk, self.office.port, &self.secret, &servers, &self.about());
                match self.desk.session.clone() {
                    Some(session) => {
                        params["threadId"] = json!(session);
                        params["excludeTurns"] = json!(true);
                        self.call(Call::Load, "thread/resume", &params);
                    }
                    None => self.call(Call::New, "thread/start", &params),
                }
            }
            Call::New | Call::Load if error.is_null() && result["thread"]["id"].is_string() => {
                self.thread = result["thread"]["id"].as_str().map(String::from);
                let thread = self.thread.clone();
                self.with(|s| {
                    // A new thread has the newest description.
                    s.desk.stale_prompt &= call == Call::Load;
                    s.desk.session = thread;
                });
                self.office.save();
                self.ready = true;
                for message in std::mem::take(&mut self.waiting) {
                    self.prompt(&message);
                }
            }
            Call::Load if is_lost(error) => {
                let text = "Codex no longer has the older part of this conversation. The agent starts again, and \
                            knows only your last message.";
                self.desk.session = None;
                self.with(|s| {
                    s.desk.session = None;
                    s.push(Body::Info { text: text.into() });
                });
                self.answer(Call::Hello, &json!({}), &Value::Null);
            }
            Call::Prompt if error.is_null() => {
                self.turn = result["turn"]["id"].as_str().map(String::from);
                if self.stopping.is_some() {
                    self.interrupt();
                }
            }
            Call::Load => {
                let text = format!(
                    "Codex can't open this conversation now. Send your message again, or start a new conversation. {}",
                    problem_of(error)
                );
                self.leave(Body::Error { text });
            }
            Call::Prompt => self.finish(Some(Body::Error { text: problem_of(error) })),
            Call::Stop => {}
            _ => {
                let text = format!("Codex does not start. {}", problem_of(error));
                self.leave(Body::Error { text });
            }
        }
    }

    fn news(&mut self, method: &str, params: &Value) {
        let text = params["delta"].as_str().unwrap_or("");
        let id = params["itemId"].as_str().unwrap_or("");
        match method {
            "item/agentMessage/delta" => self.stream(id, text, false),
            "item/reasoning/summaryTextDelta" => {
                self.stream(&format!("{id} {}", params["summaryIndex"]), text, true);
            }
            "item/started" => self.item(&params["item"], false),
            "item/completed" => self.item(&params["item"], true),
            "turn/started" => {
                self.turn = params["turn"]["id"].as_str().map(String::from);
                self.with(Seat::begin_if_idle);
            }
            "turn/completed" => self.done(&params["turn"]),
            "error" if params["willRetry"] == true => _ = self.with(|s| s.doing("Connects again")),
            _ => {}
        }
    }

    /// The turn is ready.
    fn done(&mut self, turn: &Value) {
        let error = &turn["error"];
        let info = &error["codexErrorInfo"];
        let status = info.as_object().and_then(|o| o.values().next()).map(|v| v["httpStatusCode"].clone());
        if self.stopping.is_some() || turn["status"] == "interrupted" {
            self.leave(Body::Info { text: "Stopped.".into() });
        } else if info == "unauthorized" || status == Some(json!(401)) {
            self.no_login();
        } else if turn["status"] == "failed" {
            let text = problem_of(error);
            let limit = info.as_str().is_some_and(|info| LIMITS.contains(&info));
            self.finish(Some(if limit { Body::Limit { text } } else { Body::Error { text } }));
        } else {
            self.finish(None);
        }
    }

    fn stream(&mut self, id: &str, more: &str, thought: bool) {
        // After a thought, the next words are a new answer.
        *(if thought { &mut self.say } else { &mut self.think }) = None;
        let place = if thought { &self.think } else { &self.say };
        let item = place.as_ref().filter(|(open, _)| open == id).map(|(_, item)| *item);
        if more.is_empty() || item.is_none() && more.trim().is_empty() {
            return;
        }
        let item = self.with(|s| match item {
            Some(item) => {
                s.append(item, more);
                item
            }
            None => {
                s.doing(if thought { "Thinks" } else { "Writes" });
                let text = more.trim_start().to_string();
                s.push(if thought { Body::Think { text } } else { Body::Say { text } })
            }
        });
        *(if thought { &mut self.think } else { &mut self.say }) = item.map(|item| (id.to_string(), item));
    }

    /// A part of the answer starts, or is ready.
    fn item(&mut self, item: &Value, ready: bool) {
        let id = item["id"].as_str().unwrap_or("");
        match item["type"].as_str().unwrap_or("") {
            "agentMessage" if ready => {
                if self.say.as_ref().is_none_or(|(open, _)| open != id) {
                    self.stream(id, item["text"].as_str().unwrap_or(""), false);
                }
                let questions = questions_of(item);
                self.stream(&format!("{id} questions"), &questions, false);
            }
            "commandExecution" | "fileChange" | "mcpToolCall" | "webSearch" | "imageView" => {
                self.step(id, item, ready);
            }
            "collabAgentToolCall" | "subAgentActivity" => _ = self.with(|s| s.doing("Works with a helper")),
            "contextCompaction" => _ = self.with(|s| s.doing("Makes the conversation shorter")),
            _ => {}
        }
    }

    fn step(&mut self, id: &str, item: &Value, ready: bool) {
        (self.say, self.think) = (None, None);
        // You see the page itself in place of the step.
        if item["server"] == "office" && item["tool"] == pages::TOOL {
            self.with(|s| s.doing("Makes a page"));
            return;
        }
        let (title, show) = words_of(item, &self.desk.setup.folder);
        let new = self.shown.insert(id.to_string());
        let output = output_of(item, self.desk.setup.access);
        self.with(|s| {
            if new {
                let (call, title) = (id.to_string(), title.clone());
                s.push(Body::Tool { call, title, preview: show, output: None, ok: None });
            } else {
                s.change_step(id, title.clone(), show);
            }
            if ready {
                let good = item["status"].as_str().is_none_or(|status| status == "completed");
                s.tool_result(id, &output, good);
                s.doing("Thinks");
            } else {
                s.doing(&title);
            }
        });
    }

    /// Codex asks for permission for the general chat, which has only the tools of the office.
    fn lead_question(&self, method: &str, request: &Value, params: &Value) {
        if method != "mcpServer/elicitation/request" {
            let answer = json!({"id": request, "result": {"decision": "decline"}});
            self.write(&answer);
            return;
        }
        let (office, id, lines) = (self.office.clone(), self.id.clone(), self.lines.clone());
        let (request, call) = (request.clone(), lead_call(params));
        tokio::spawn(async move {
            let answer = match call {
                None => Answer::No,
                Some((pages::TOOL, _)) => Answer::Yes,
                // A step that can't work gives no question. It goes on, and gives the problem to the agent.
                Some((tool, input)) => {
                    lead::permit(&office, &id, tool, &input, None).await.unwrap_or(Answer::Yes)
                }
            };
            let _ = lines.send(json!({"id": request, "result": tool_answer(answer)}).to_string());
        });
    }

    /// Codex asks for permission, for the agent or for one of its helpers.
    fn question(&self, method: &str, request: &Value, params: &Value) {
        if self.desk.setup.lead {
            self.lead_question(method, request, params);
            return;
        }
        let folder = self.desk.setup.folder.clone();
        let (step, tool) = match method {
            "item/commandExecution/requestApproval" => {
                (command_step(params, &folder, &added::folder(&self.office.home, &self.id)), false)
            }
            "item/fileChange/requestApproval" => {
                let change = params["itemId"].as_str().and_then(|id| self.steps.get(id));
                (change_step(change, params, &folder), false)
            }
            "mcpServer/elicitation/request" if params["_meta"]["codex_approval_kind"] == "mcp_tool_call" => {
                (tool_step(params, &folder), true)
            }
            "mcpServer/elicitation/request" => {
                let no = json!({"action": "decline", "content": null, "_meta": null});
                self.write(&json!({"id": request, "result": no}));
                return;
            }
            _ => {
                let error = json!({"code": -32601, "message": "The office does not support this."});
                self.write(&json!({"id": request, "error": error}));
                return;
            }
        };
        let (office, id, lines) = (self.office.clone(), self.id.clone(), self.lines.clone());
        let request = request.clone();
        tokio::spawn(async move {
            let answer = decide(&office, &id, step).await;
            let result = if tool { tool_answer(answer) } else { json!({"decision": word_of(answer)}) };
            let _ = lines.send(json!({"id": request, "result": result}).to_string());
        });
    }
}

/// The settings of a thread. "servers" are your own MCP servers.
fn settings(desk: &Desk, port: u16, secret: &str, servers: &[String], about: &str) -> Value {
    let setup = &desk.setup;
    let mut list: Map<String, Value> = Map::new();
    // The memories of Codex go from one project to the other.
    // In a terminal, an agent can type in a command that you approved, without a new question.
    let mut features = json!({"memories": false, "unified_exec_tty": false});
    if !setup.connectors {
        list.extend(servers.iter().map(|name| (name.clone(), json!({"enabled": false}))));
        (features["apps"], features["plugins"]) = (json!(false), json!(false));
    }
    let mut office = json!({
        "url": format!("http://127.0.0.1:{port}/mcp/{}", desk.id),
        "http_headers": {"Authorization": format!("Bearer {secret}")},
    });
    let mut config = json!({});
    if setup.lead {
        // The general chat has no files, no commands, no web and no helpers. Codex has a switch for each of
        // them, but not for changes of files. It asks for those, and the office refuses them.
        for name in LEAD_OFF {
            features[name] = json!(false);
        }
        config["web_search"] = json!("disabled");
        config["agents"] = json!({"enabled": false});
        config["skills"] = json!({"include_instructions": false, "bundled": {"enabled": false}});
        // Without this, the model must first search for the tools, and a call does not wait for your answer.
        office["omit_tools_from"] = json!(["code_mode", "deferred"]);
    } else {
        // You approve each note at the desk that gets it. The other tools change nothing.
        office["default_tools_approval_mode"] = json!("approve");
    }
    list.insert("office".into(), office);
    (config["mcp_servers"], config["features"]) = (json!(list), features);
    let reads = setup.lead || setup.access == Access::Read;
    let mut params = json!({
        "cwd": setup.folder,
        // With this, Codex asks for each command and each change. The office decides.
        "approvalPolicy": "untrusted",
        "approvalsReviewer": "user",
        "sandbox": if reads { "read-only" } else { "danger-full-access" },
        "config": config,
    });
    // The general chat does no work on a project, so it does not get the instructions of Codex for that.
    params[if setup.lead { "baseInstructions" } else { "developerInstructions" }] = json!(about);
    if setup.model != AUTO {
        params["model"] = json!(setup.model);
    }
    params
}

/// Your answer in the words of Codex. "Always" is a rule of the office, and Codex does not get it.
fn word_of(answer: Answer) -> &'static str {
    match answer {
        Answer::Yes | Answer::Always => "accept",
        Answer::No => "decline",
        Answer::Gone => "cancel",
    }
}

fn tool_answer(answer: Answer) -> Value {
    let word = word_of(answer);
    json!({"action": word, "content": if word == "accept" { json!({}) } else { Value::Null }, "_meta": null})
}

/// The tool of the office that the general chat wants to use, with its input.
fn lead_call(params: &Value) -> Option<(&'static str, Value)> {
    let about = &params["_meta"];
    let ours = about["codex_approval_kind"] == "mcp_tool_call" && params["serverName"] == "office";
    let name = about["tool_name"].as_str().filter(|_| ours)?;
    let tool = if name == pages::TOOL { Some(pages::TOOL) } else { lead::tool(name) };
    tool.map(|tool| (tool, about["tool_params"].clone()))
}

/// A step that needs a decision.
struct Step {
    title: String,
    show: Value,
    /// It only reads files in the project, or it is a tool of the office.
    free: bool,
    /// It only changes files in the project.
    edits: bool,
    /// What "Always" is for. Without it, you can't choose "Always".
    key: Option<String>,
}

/// Decides about a step with the permissions of the agent, or asks you.
async fn decide(office: &Shared, id: &str, step: Step) -> Answer {
    let known = |s: &mut Seat| step.key.as_ref().is_some_and(|key| s.allowed.contains(key));
    let Some((access, allowed)) = office.with(id, |s| (s.desk.setup.access, known(s))) else {
        return Answer::Gone;
    };
    match access {
        _ if step.free => return Answer::Yes,
        Access::All => return Answer::Yes,
        Access::Read => return Answer::No,
        Access::Edit if step.edits => return Answer::Yes,
        _ if allowed => return Answer::Yes,
        _ => {}
    }
    let answer = office.ask(id, step.title, step.show, step.key.is_some(), None).await;
    if let (Answer::Always, Some(key)) = (answer, step.key) {
        office.with(id, |s| s.allowed.insert(key));
    }
    answer
}

/// The question for a command. "Always" is for exactly the same command in the same folder.
fn command_step(params: &Value, folder: &str, added: &Path) -> Step {
    let line = params["command"].as_str().unwrap_or("");
    let place = params["cwd"].as_str().unwrap_or("");
    let script = shell::script(line);
    let text = script.clone().unwrap_or_else(|| line.to_string());
    let same = Path::new(place) == Path::new(folder);
    let plain = params["kind"].as_str().is_none_or(|kind| kind == "command")
        && params["networkApprovalContext"].is_null()
        && !line.is_empty();
    let input = json!({"command": text});
    let mut show = preview("Bash", &input, folder);
    let mut title = describe("Bash", &input, folder);
    if !same && !place.is_empty() {
        show["text"] = json!(format!("{}\n\nIn the folder {place}", show["text"].as_str().unwrap_or("")));
    }
    if !plain {
        title = "Does more with a command that runs".into();
        let reason = params["reason"].as_str().unwrap_or("");
        let host = params["networkApprovalContext"]["host"].as_str();
        let host = host.map(|host| format!("Connects to {host}")).unwrap_or_default();
        show["text"] = json!(format!("{text}\n\n{reason}\n{host}").trim());
    }
    Step {
        title,
        show,
        free: plain && script.is_some_and(|script| shell::only_reads(&script, place, folder, added)),
        edits: false,
        key: plain.then(|| if same { format!("command:{text}") } else { format!("command:{place}:{text}") }),
    }
}

/// The question for a change of files.
fn change_step(change: Option<&Value>, params: &Value, folder: &str) -> Step {
    let Some(change) = change else {
        // The office can't show the change, so it is never free.
        let show = preview("other", &json!({"reason": params["reason"]}), folder);
        return Step { title: "Changes files".into(), show, free: false, edits: false, key: None };
    };
    let (title, show) = words_of(change, folder);
    let edits = params["grantRoot"].is_null() && edits_project(change, folder);
    Step { title, show, free: false, edits, key: Some("files".into()) }
}

/// The question for a tool of an MCP server.
fn tool_step(params: &Value, folder: &str) -> Step {
    let (server, about) = (params["serverName"].as_str().unwrap_or(""), &params["_meta"]);
    let tool = about["tool_name"].as_str().unwrap_or("");
    let call =
        json!({"type": "mcpToolCall", "server": server, "tool": tool, "arguments": about["tool_params"]});
    let (title, show) = words_of(&call, folder);
    let free = server == "office" && FREE.contains(&tool);
    Step { title, show, free, edits: false, key: Some(format!("tool:{server}:{tool}")) }
}

/// True when a change only writes files in the project, and not the settings of Git. You approve the
/// removal of a file yourself.
fn edits_project(change: &Value, folder: &str) -> bool {
    let changes = change["changes"].as_array().cloned().unwrap_or_default();
    let inside = |path: &Value| path.as_str().is_some_and(|path| in_project(Path::new(folder), path).is_ok());
    !changes.is_empty()
        && changes.iter().all(|one| {
            let kind = &one["kind"];
            matches!(kind["type"].as_str(), Some("add" | "update"))
                && inside(&one["path"])
                && (kind["move_path"].is_null() || inside(&kind["move_path"]))
        })
}

/// A step in the words of the office, and what you see of it.
fn words_of(item: &Value, folder: &str) -> (String, Value) {
    let tell = |tool: &str, input: Value| (describe(tool, &input, folder), preview(tool, &input, folder));
    match item["type"].as_str().unwrap_or("") {
        "commandExecution" => {
            let line = item["command"].as_str().unwrap_or("");
            let command = json!({"command": shell::script(line).unwrap_or_else(|| line.to_string())});
            let (title, show) = tell("Bash", command);
            match item["commandActions"].as_array().map(Vec::as_slice) {
                Some([only]) if only["type"] == "read" && only["path"].is_string() => {
                    (describe("Read", &json!({"file_path": only["path"]}), folder), show)
                }
                _ => (title, show),
            }
        }
        "fileChange" => changes_of(item["changes"].as_array().map_or(&[], Vec::as_slice), folder),
        "webSearch" => match item["action"]["url"].as_str() {
            Some(url) => tell("WebFetch", json!({"url": url})),
            None => tell("WebSearch", json!({"query": item["query"]})),
        },
        "imageView" => tell("Read", json!({"file_path": item["path"]})),
        _ => {
            let (server, tool) = (item["server"].as_str().unwrap_or(""), item["tool"].as_str().unwrap_or(""));
            let (title, show) = tell(&format!("mcp__{server}__{tool}"), item["arguments"].clone());
            (if server == "office" { title } else { format!("Uses {tool} of {server}") }, show)
        }
    }
}

/// The title and the text of a change. In the text, "=" starts the name of a file and "@" a new place.
fn changes_of(changes: &[Value], folder: &str) -> (String, Value) {
    let name = |path: &Value| {
        let title = describe("Read", &json!({"file_path": path}), folder);
        title.trim_start_matches("Reads ").to_string()
    };
    let title = |one: &Value| {
        let (path, kind) = (name(&one["path"]), &one["kind"]);
        match kind["type"].as_str() {
            Some("add") => format!("Writes {path}"),
            Some("delete") => format!("Removes {path}"),
            _ if kind["move_path"].is_string() => format!("Moves {path} to {}", name(&kind["move_path"])),
            _ => format!("Edits {path}"),
        }
    };
    let mut text = String::new();
    for one in changes {
        if changes.len() > 1 {
            text.push_str(&format!("={}\n", title(one)));
        }
        let sign = match one["kind"]["type"].as_str() {
            Some("add") => "+",
            Some("delete") => "-",
            _ => "",
        };
        for line in one["diff"].as_str().unwrap_or("").lines() {
            // An added or a removed file has its plain text here.
            let line = if sign.is_empty() && line.starts_with("@@") { "@" } else { line };
            if !(sign.is_empty() && line.starts_with('\\')) {
                text.push_str(&format!("{sign}{line}\n"));
            }
        }
    }
    let title = match changes {
        [one] => title(one),
        many => format!("Changes {} files", many.len()),
    };
    (
        title,
        json!({"type": "diff", "text": cut(text.trim_start_matches("@\n").trim_end_matches('\n'), 20_000)}),
    )
}

/// The text that a step gave.
fn output_of(item: &Value, access: Access) -> String {
    if item["status"] == "declined" {
        let reader = access == Access::Read;
        return if reader { "This agent can only read." } else { "This step did not get an approval." }
            .into();
    }
    if let Some(problem) = item["error"]["message"].as_str() {
        return problem.into();
    }
    if let Some(output) = item["aggregatedOutput"].as_str() {
        return output.into();
    }
    let parts = item["result"]["content"].as_array().into_iter().flatten();
    parts.filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
}

/// The questions that the agent asks while it goes on with its work. Your next message is the answer.
fn questions_of(item: &Value) -> String {
    let mut text = String::new();
    for question in item["questions"].as_array().into_iter().flatten() {
        text.push_str(&format!("{}\n\n", question["title"].as_str().unwrap_or("")));
        for option in question["options"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            text.push_str(&format!("- {option}\n"));
        }
        text.push('\n');
    }
    text.trim().to_string()
}

/// The names of the models. The list has one name until the office asked Codex.
pub fn known_models(office: &Office) -> Vec<String> {
    let known = office.codex_models.lock().unwrap().clone();
    std::iter::once(AUTO.to_string()).chain(known.into_iter().map(|m| m.id)).collect()
}

/// True when Codex does not have the thread. For other problems, a new try can work.
fn is_lost(error: &Value) -> bool {
    let message = error["message"].as_str().unwrap_or("").to_lowercase();
    ["no rollout", "not found", "invalid"].iter().any(|words| message.contains(words))
}

fn signed_out(result: &Value) -> bool {
    result["requiresOpenaiAuth"] == true && result["account"].is_null()
}

/// A short talk with Codex, without a thread.
struct Talk {
    _child: Child,
    _tree: KillTree,
    lines: mpsc::UnboundedSender<String>,
    output: Lines<BufReader<ChildStdout>>,
    calls: u64,
}

impl Talk {
    async fn open(office: &Shared) -> Result<Self, String> {
        let folder = office.home.join("codex");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut child = command(office, &folder)?;
        let tree = KillTree(child.id());
        let (lines, stdout) = connect(&mut child)?;
        let mut talk =
            Self { _child: child, _tree: tree, lines, output: BufReader::new(stdout).lines(), calls: 0 };
        talk.call("initialize", hello()).await?;
        let _ = talk.lines.send(json!({"method": "initialized"}).to_string());
        Ok(talk)
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.calls += 1;
        let id = self.calls;
        let _ = self.lines.send(json!({"id": id, "method": method, "params": params}).to_string());
        let answer = self.wait(|message| message["method"].is_null() && message["id"] == id).await?;
        if answer["error"].is_null() {
            Ok(answer["result"].clone())
        } else {
            Err(problem_of(&answer["error"]))
        }
    }

    async fn wait(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value, String> {
        while let Ok(Some(line)) = self.output.next_line().await {
            if let Some(message) = serde_json::from_str::<Value>(&line).ok().filter(&wanted) {
                return Ok(message);
            }
        }
        Err("Codex stopped before it answered.".into())
    }
}

/// Starts Codex for a moment, and asks if you are signed in and which models you have.
pub async fn state(office: &Shared) -> State {
    if let Err(problem) = find(office) {
        return State { problem: Some(problem), ..State::default() };
    }
    let state = State { installed: true, ..State::default() };
    match tokio::time::timeout(Duration::from_secs(40), models(office)).await {
        Ok(Ok(Some(models))) => {
            office.codex_models.lock().unwrap().clone_from(&models);
            State { signed_in: true, models, ..state }
        }
        Ok(Ok(None)) => state,
        Ok(Err(problem)) => State { problem: Some(problem), ..state },
        Err(_) => State { problem: Some("Codex does not answer.".into()), ..state },
    }
}

/// The models, or nothing when you are not signed in.
async fn models(office: &Shared) -> Result<Option<Vec<Model>>, String> {
    let mut talk = Talk::open(office).await?;
    if signed_out(&talk.call("account/read", json!({})).await?) {
        return Ok(None);
    }
    let list = talk.call("model/list", json!({"limit": 100})).await?;
    let list = list["data"].as_array().cloned().unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or("").to_string();
    let shown = list.iter().filter(|m| m["hidden"] != true);
    Ok(Some(shown.map(|m| Model { id: text(&m["model"]), name: text(&m["displayName"]) }).collect()))
}

/// The errors of Codex when your plan has no more use.
const LIMITS: [&str; 7] = [
    "usageLimitExceeded",
    "sessionBudgetExceeded",
    "rateLimitExceeded",
    "apiKeySpendLimitExceeded",
    "projectSpendLimitExceeded",
    "organizationSpendLimitExceeded",
    "gatewaySpendLimitExceeded",
];

/// How long the limits stay good. You can also use your plan outside the office.
const LIMITS_STAY: u64 = 10 * 60 * 1000;

/// A limit of your ChatGPT plan. A plan can have more than one, such as one for five hours and one for a week.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Window {
    /// The part that is used, from 0 to 1.
    used: f64,
    minutes: u64,
    /// The moment at which it starts again.
    resets: Option<u64>,
}

#[derive(Default)]
pub struct Limits {
    pub windows: Vec<Window>,
    /// The last moment at which the office asked for them.
    pub read: u64,
}

impl Limits {
    pub fn is_old(&self, now: u64) -> bool {
        // The server needs a moment before a limit starts again.
        let again = |window: &Window| window.resets.is_some_and(|at| at > self.read && at + 5000 <= now);
        now >= self.read + LIMITS_STAY || self.windows.iter().any(again)
    }
}

/// Reads the limits from what Codex tells about your plan.
fn windows_of(plan: &Value) -> Vec<Window> {
    // Some models have a limit of their own. The one with this name is for all the others.
    if plan["limitId"].as_str().is_some_and(|id| id != "codex") {
        return Vec::new();
    }
    let window = |window: &Value| {
        Some(Window {
            used: window["usedPercent"].as_f64()? / 100.0,
            minutes: window["windowDurationMins"].as_u64().unwrap_or(0),
            resets: window["resetsAt"].as_u64().map(|seconds| seconds * 1000),
        })
    };
    [&plan["primary"], &plan["secondary"]].into_iter().filter_map(window).collect()
}

/// During the work, Codex can leave out a limit that did not change.
pub fn merge(all: &mut Vec<Window>, news: Vec<Window>, complete: bool) {
    if complete {
        all.clear();
    }
    for new in news {
        match all.iter_mut().find(|old| old.minutes == new.minutes) {
            Some(old) => *old = new,
            None => all.push(new),
        }
    }
}

/// Asks for the limits of your plan. With an API key there are none.
async fn limits(office: &Shared) -> Result<Vec<Window>, String> {
    let mut talk = Talk::open(office).await?;
    if talk.call("account/read", json!({})).await?["account"]["type"] != "chatgpt" {
        return Ok(Vec::new());
    }
    let answer = talk.call("account/rateLimits/read", json!({"excludeResetCreditDetails": true})).await?;
    Ok(windows_of(&answer["rateLimits"]))
}

/// Keeps the limits of your ChatGPT plan up to date while a window is open.
pub async fn keep_limits(office: Shared) {
    loop {
        if office.due_for_limits(now()) {
            // Without an answer, the old ones stay until the next time.
            if let Ok(Ok(windows)) = tokio::time::timeout(Duration::from_secs(40), limits(&office)).await {
                office.set_chatgpt(windows, true);
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// Opens the login of ChatGPT in your browser, and waits until you are ready.
pub async fn login(office: &Shared) -> Result<(), String> {
    let mut talk = Talk::open(office).await?;
    let login = talk.call("account/login/start", json!({"type": "chatgpt"})).await?;
    let address = login["authUrl"].as_str().filter(|url| url.starts_with("https://"));
    browse(address.ok_or("Codex gave no address for the login.")?)?;
    let ready = talk.wait(|message| message["method"] == "account/login/completed");
    match tokio::time::timeout(Duration::from_secs(600), ready).await {
        Ok(result) if result.as_ref().is_ok_and(|m| m["params"]["success"] == true) => Ok(()),
        Ok(result) => Err(result?["params"]["error"].as_str().unwrap_or("The login did not work.").into()),
        Err(_) => Err("The login took too long. Try it again.".into()),
    }
}

/// Opens an address in your default browser.
fn browse(address: &str) -> Result<(), String> {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    command.arg(address).spawn().map(|_| ()).map_err(|e| format!("Can't open your browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_have_a_name_a_part_and_a_moment() {
        let window = |used, minutes, resets| Window { used, minutes, resets };
        let week = json!({"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 2000});
        let hours = json!({"usedPercent": 7, "windowDurationMins": 300, "resetsAt": null});
        let mut all = windows_of(&json!({"limitId": "codex", "primary": hours, "secondary": week}));
        assert_eq!(all, [window(0.07, 300, None), window(0.4, 10080, Some(2_000_000))]);
        assert!(windows_of(&json!({"limitId": "other", "primary": week, "secondary": null})).is_empty());
        assert!(windows_of(&Value::Null).is_empty());

        merge(&mut all, vec![window(0.09, 300, None)], false);
        assert_eq!(all, [window(0.09, 300, None), window(0.4, 10080, Some(2_000_000))]);
        merge(&mut all, vec![window(1.0, 10080, Some(2_000_000))], true);
        assert_eq!(all.len(), 1);

        let limits = Limits { windows: all, read: 1_900_000 };
        assert!(!limits.is_old(2_004_000) && limits.is_old(2_005_000));
        // The moment is over, and the answer after it did not change. Wait for the usual time.
        let limits = Limits { read: 2_005_000, ..limits };
        assert!(!limits.is_old(2_100_000) && limits.is_old(2_005_000 + LIMITS_STAY));
    }

    #[test]
    fn the_newest_extension_wins() {
        let old = version_of("openai.chatgpt-26.1215.9999-win32-x64").unwrap();
        let new = version_of("openai.chatgpt-26.1215.41732-win32-x64").unwrap();
        assert!(new > old);
        assert_eq!(version_of("openai.codex-audio-26.1215.41732"), None);
    }

    #[test]
    fn a_change_shows_each_file() {
        let folder = "D:\\Shop";
        let edit = json!({"path": "D:\\Shop\\src\\a.ts", "kind": {"type": "update", "move_path": null},
            "diff": "@@ -1,2 +1,2 @@\n one\n-two\n+TWO\n@@ -9 +9 @@\n-x\n+y\n\\ No newline at end of file\n"});
        let (title, show) = changes_of(std::slice::from_ref(&edit), folder);
        assert_eq!(title, "Edits src/a.ts");
        assert_eq!(show["text"], " one\n-two\n+TWO\n@\n-x\n+y");
        let gone = json!({"path": "D:\\Shop\\b.ts", "kind": {"type": "delete"}, "diff": "@@ x\nb\n"});
        let (title, show) = changes_of(&[edit, gone], folder);
        assert_eq!(title, "Changes 2 files");
        assert!(show["text"].as_str().unwrap().contains("=Edits src/a.ts\n@\n one"));
        assert!(show["text"].as_str().unwrap().ends_with("=Removes b.ts\n-@@ x\n-b"));
    }

    #[test]
    fn only_writes_in_the_project_are_edits() {
        let folder = std::env::temp_dir().join(format!("office-codex-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let place = folder.to_string_lossy().into_owned();
        let change = |path: &str, kind: Value| json!({"changes": [{"path": path, "kind": kind, "diff": ""}]});
        let file = |name: &str| folder.join(name).to_string_lossy().into_owned();
        assert!(edits_project(&change(&file("a.ts"), json!({"type": "add"})), &place));
        let moved = |to: String| json!({"type": "update", "move_path": to});
        assert!(edits_project(&change(&file("a.ts"), moved(file("b.ts"))), &place));
        assert!(!edits_project(&change(&file("a.ts"), moved("C:\\Windows\\b.ts".into())), &place));
        assert!(!edits_project(&change(&file("a.ts"), json!({"type": "delete"})), &place));
        assert!(!edits_project(&change(&file(".git\\config"), json!({"type": "add"})), &place));
        assert!(!edits_project(&change("C:\\Windows\\a.ts", json!({"type": "add"})), &place));
        assert!(!edits_project(&json!({"changes": []}), &place));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_command_is_only_free_when_the_office_knows_that_it_reads() {
        let folder = std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_string();
        let root = std::env::var("SystemRoot").unwrap_or_default();
        let program =
            format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe").replace('\\', "\\\\");
        // The type "read" of Codex is only for display.
        let ask = |script: &str, kind: &str| {
            let line = format!("\"{program}\" -Command '{script}'");
            let actions = json!([{"type": "read", "command": script, "name": "a", "path": "a"}]);
            command_step(
                &json!({"kind": kind, "command": line, "cwd": folder, "commandActions": actions}),
                &folder,
                Path::new(""),
            )
        };
        if !root.is_empty() {
            assert!(ask("Get-Content a.txt", "command").free);
        }
        let step = ask("Remove-Item a.txt", "command");
        assert!(!step.free && step.title == "Runs Remove-Item a.txt");
        assert_eq!(step.key.as_deref(), Some("command:Remove-Item a.txt"));
        let step = ask("Get-Content a.txt", "writeStdin");
        assert!(!step.free && step.key.is_none());
    }

    #[test]
    fn the_general_chat_has_only_the_tools_of_the_office() {
        let mut desk = Desk { id: "general".into(), ..Desk::default() };
        let servers = ["mine".to_string()];
        let agent = settings(&desk, 1, "s", &servers, "x");
        assert_eq!(agent["developerInstructions"], "x");
        assert_eq!(agent["config"]["features"]["shell_tool"], Value::Null);
        desk.setup.lead = true;
        // Also when a file with settings says something else.
        desk.setup.access = Access::All;
        let lead = settings(&desk, 1, "s", &servers, "x");
        let config = &lead["config"];
        assert_eq!((&lead["sandbox"], &lead["baseInstructions"]), (&json!("read-only"), &json!("x")));
        assert!(LEAD_OFF.iter().all(|name| config["features"][*name] == false));
        assert!(config["web_search"] == "disabled" && config["agents"]["enabled"] == false);
        assert_eq!(config["mcp_servers"]["mine"]["enabled"], false);
        // Codex asks the office for each call.
        assert_eq!(config["mcp_servers"]["office"]["default_tools_approval_mode"], Value::Null);

        let call = |server: &str, tool: &str| {
            let about = json!({"codex_approval_kind": "mcp_tool_call", "tool_name": tool, "tool_params": {}});
            lead_call(&json!({"serverName": server, "_meta": about})).map(|(tool, _)| tool)
        };
        assert_eq!(call("office", "give_task"), Some("give_task"));
        assert_eq!(call("office", pages::TOOL), Some(pages::TOOL));
        assert_eq!((call("mine", "give_task"), call("office", "send_note")), (None, None));
    }

    #[test]
    fn a_tool_of_another_server_needs_an_approval() {
        let ask = |server: &str, tool: &str| {
            let about =
                json!({"codex_approval_kind": "mcp_tool_call", "tool_name": tool, "tool_params": {"q": 1}});
            tool_step(&json!({"serverName": server, "_meta": about}), "D:\\Shop")
        };
        assert!(ask("office", "show_page").free && !ask("office", "other").free);
        let step = ask("figma", "show_page");
        assert!(!step.free && step.title == "Uses show_page of figma");
    }

    #[test]
    fn questions_become_a_list() {
        let item = json!({"questions": [{"title": "Which color?", "options": ["Blue", "Red"]}]});
        assert_eq!(questions_of(&item), "Which color?\n\n- Blue\n- Red");
        assert_eq!(questions_of(&json!({"questions": null})), "");
    }
}
