//! A Claude desk: one Claude Code process that stays alive between messages.
//!
//! We talk JSON lines with it over stdin and stdout, the same way as the Claude Agent SDK. The
//! process uses your own Claude Code login and settings.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use crate::added::Message;
use crate::desk::{Access, Answer, Body, Desk, describe, preview};
use crate::office::{Office, Seat, Settings, Shared};
use crate::tools::{KillTree, find_program, hide_window};
use crate::{added, git, lead, pages, undo};

/// How long Claude Code gets to stop by itself.
const STOP_TIME: Duration = Duration::from_secs(6);
/// The start of the error for a session that is gone.
const LOST: &str = "No conversation found";
const READ_TOOLS: &str = "Read,Glob,Grep,WebSearch,WebFetch";
/// Tools that need a terminal, that reach other sessions, or that start work at a later time.
const NO_TOOLS: &str = "AskUserQuestion,EnterPlanMode,ExitPlanMode,SendMessage,ListAgents,\
                        CronCreate,ScheduleWakeup,RemoteTrigger,PushNotification,ShareOnboardingGuide";

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Drop it to end the process: stdin closes, and Claude Code stops.
pub struct Process {
    number: u64,
    lines: mpsc::UnboundedSender<String>,
    stop: Arc<Notify>,
    kill: Arc<Notify>,
}

impl Process {
    fn write(&self, message: &Value) {
        let _ = self.lines.send(message.to_string());
    }

    pub fn interrupt(&self) {
        self.write(&json!({
            "type": "control_request",
            "request_id": crate::office::random_id(),
            "request": {"subtype": "interrupt"},
        }));
        self.stop.notify_one();
    }

    pub fn kill(&self) {
        self.kill.notify_one();
    }
}

/// Sends a message, and starts Claude Code first if it does not run.
pub fn send(office: &Shared, id: &str, message: &Message) -> Result<(), String> {
    if office.with(id, |s| s.claude.is_none()).unwrap_or(false) {
        start(office, id)?;
    }
    let mut content = added::parts(
        &message.files,
        |kind, data| json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}}),
    );
    content.push(json!({"type": "text", "text": message.text}));
    let message = json!({"type": "user", "message": {"role": "user", "content": content}});
    office.with(id, |s| s.claude.as_ref().map(|c| c.write(&message)));
    Ok(())
}

fn start(office: &Shared, id: &str) -> Result<(), String> {
    let (desk, secret, repo) = office
        .with(id, |s| (s.desk.clone(), s.secret.clone(), s.git.clone()))
        .ok_or(crate::office::NO_DESK)?;
    let repo = repo.or_else(|| git::quick(&desk.setup.folder)).filter(|_| !desk.setup.lead);
    let settings = office.settings();
    let colleagues = office.colleagues(id);
    office.with(id, |s| s.doing("Starts Claude Code"));

    let mut command = std::process::Command::new(find(&settings)?);
    command.args(arguments(&desk, office.port, &secret, !colleagues.is_empty(), repo.as_ref()));
    if !desk.setup.lead {
        // Claude can read the files that you add to a message.
        let files = added::folder(&office.home, id);
        let _ = std::fs::create_dir_all(&files);
        command.arg("--add-dir").arg(files);
    }
    command.current_dir(&desk.setup.folder);
    // The office can itself run in a Claude Code session. The desk is not part of that session.
    for (name, _) in std::env::vars() {
        if name == "CLAUDECODE" || name.starts_with("CLAUDE_CODE_") && name != "CLAUDE_CODE_GIT_BASH_PATH" {
            command.env_remove(name);
        }
    }
    hide_window(&mut command);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Can't start Claude Code in {}: {e}", desk.setup.folder))?;

    let (lines, mut outbox) = mpsc::unbounded_channel::<String>();
    let mut stdin = child.stdin.take().ok_or("Claude Code has no input.")?;
    tokio::spawn(async move {
        while let Some(line) = outbox.recv().await {
            if stdin.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                break;
            }
            let _ = stdin.flush().await;
        }
    });
    let stdout = child.stdout.take().ok_or("Claude Code has no output.")?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let process = Process { number, lines, stop: Arc::new(Notify::new()), kill: Arc::new(Notify::new()) };
    let desk = Listener {
        office: office.clone(),
        id: id.to_string(),
        folder: desk.setup.folder,
        number,
        stop: process.stop.clone(),
        kill: process.kill.clone(),
        say: None,
        think: None,
        limit: false,
        stopping: None,
    };
    office.with(id, |s| s.claude = Some(process));
    tokio::spawn(desk.listen(child, stdout));
    Ok(())
}

/// If this computer has Claude Code.
pub fn is_here(settings: &Settings) -> bool {
    find(settings).is_ok()
}

fn find(settings: &Settings) -> Result<PathBuf, String> {
    let name = settings.claude_command.trim();
    find_program(name).ok_or_else(|| {
        format!("Can't find \"{name}\". Install Claude Code, or set its path in the settings.")
    })
}

fn arguments(
    desk: &Desk,
    port: u16,
    secret: &str,
    has_colleagues: bool,
    repo: Option<&git::Look>,
) -> Vec<String> {
    let setup = &desk.setup;
    let mut list: Vec<String> = [
        "-p",
        "--verbose",
        "--include-partial-messages",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--permission-prompt-tool",
        "stdio",
        "--disallowedTools",
        NO_TOOLS,
        "--permission-mode",
        if setup.access == Access::Edit { "acceptEdits" } else { "manual" },
    ]
    .map(String::from)
    .to_vec();
    let mut add = |name: &str, value: String| list.extend([name.to_string(), value]);
    if setup.lead {
        // The general chat has no files, no commands and no web. It only has the tools of the office.
        add("--tools", String::new());
    } else if setup.access == Access::Read {
        add("--tools", READ_TOOLS.into());
    }
    if setup.model != "default" {
        add("--model", setup.model.clone());
    }
    if let Some(session) = &desk.session {
        add("--resume", session.clone());
    }
    if desk.stale_prompt {
        add("--system-prompt-snapshot", "off".into());
    }
    let mut about = format!(
        "Your name is {}. You work at your own desk in an office with other agents. You work alone \
         on the project in this folder. The user reads your answers in a small side panel, so keep \
         them short.",
        setup.name
    );
    if let Some(repo) = repo {
        about.push_str("\n\n");
        about.push_str(&git::rules(repo, setup.access));
    }
    if !setup.role.trim().is_empty() {
        about.push_str("\n\nYour job:\n");
        about.push_str(setup.role.trim());
    }
    if setup.lead {
        add("--system-prompt", lead::job(&setup.name));
    } else {
        add("--append-system-prompt", about);
    }
    let notes = setup.notes && has_colleagues;
    let server = json!({"mcpServers": {"office": {
        "type": "http",
        "url": format!("http://127.0.0.1:{port}/mcp/{}", desk.id),
        "headers": {"Authorization": format!("Bearer {secret}")},
        // Without this, Claude Code can wait to load the tools until Claude searches for them.
        "alwaysLoad": true,
    }}});
    add("--mcp-config", server.to_string());
    // A page only shows something, and you approve each note at the desk that gets it. For each other
    // step, the office asks you.
    let tools = [
        (true, pages::TOOL),
        (notes, "send_note"),
        (repo.is_some(), git::PIPELINES),
        (setup.lead, lead::LOOK),
    ];
    let free: Vec<_> =
        tools.iter().filter(|(on, _)| *on).map(|(_, tool)| format!("mcp__office__{tool}")).collect();
    add("--allowedTools", free.join(","));
    if !setup.connectors {
        list.push("--strict-mcp-config".into());
    }
    list
}

struct Listener {
    office: Shared,
    id: String,
    folder: String,
    number: u64,
    stop: Arc<Notify>,
    kill: Arc<Notify>,
    /// The items that get the streamed text.
    say: Option<u64>,
    think: Option<u64>,
    /// The last error was about the limit of your plan.
    limit: bool,
    /// You pressed Stop. At this time we end the process.
    stopping: Option<Instant>,
}

impl Listener {
    /// Does work on the seat, but only while this process is the one at the desk.
    fn with<R>(&self, work: impl FnOnce(&mut Seat) -> R) -> Option<R> {
        self.office
            .with(&self.id, |s| {
                let mine = s.claude.as_ref().is_some_and(|c| c.number == self.number);
                mine.then(|| work(s))
            })
            .flatten()
    }

    async fn listen(mut self, mut child: Child, stdout: ChildStdout) {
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
                () = self.stop.notified() => self.stopping = Some(Instant::now() + STOP_TIME),
                () = self.kill.notified() => break,
                () = tokio::time::sleep_until(deadline), if self.stopping.is_some() => break,
            }
        }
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
            s.claude = None;
            if !s.is_busy() {
                return None;
            }
            if self.stopping.is_some() {
                s.push(Body::Info { text: "Stopped.".into() });
            } else if errors.contains(LOST) {
                forget(s);
                return Some((s.turn, true));
            } else {
                let cause = if errors.is_empty() { "It gave no reason." } else { errors };
                s.push(Body::Error { text: format!("Claude Code stopped.\n{cause}") });
            }
            Some((s.turn, false))
        });
        if let Some(Some((turn, lost))) = turn {
            self.go_on(turn, lost);
        }
        self.office.save();
    }

    fn handle(&mut self, message: &Value) {
        // Messages of a helper agent have a parent. Show only what the helper does.
        let helper = message["parent_tool_use_id"].is_string();
        match message["type"].as_str().unwrap_or("") {
            "system" if message["subtype"] == "init" => {
                let session = message["session_id"].as_str().map(String::from);
                let changed = self.with(|s| {
                    let changed = s.desk.session != session;
                    s.desk.session = session;
                    changed
                });
                if changed == Some(true) {
                    self.office.save();
                }
            }
            "system" if message["subtype"] == "status" && message["status"] == "compacting" => {
                self.with(|s| s.doing("Tidies its memory"));
            }
            "stream_event" if !helper => self.stream(&message["event"]),
            // Claude Code writes an error as an answer too. The result has the same text.
            "assistant" if !message["error"].is_null() => {
                self.limit = matches!(message["error"].as_str(), Some("rate_limit" | "billing_error"));
            }
            "assistant" => self.assistant(&message["message"], helper),
            "user" if !helper => {
                for part in message["message"]["content"].as_array().into_iter().flatten() {
                    if part["type"] == "tool_result" {
                        let id = part["tool_use_id"].as_str().unwrap_or("");
                        let good = part["is_error"].as_bool() != Some(true);
                        let text = plain(&part["content"]);
                        self.with(|s| {
                            s.tool_result(id, &text, good);
                            s.doing("Thinks");
                        });
                    }
                }
            }
            "control_request" => self.question(message),
            "control_cancel_request" => {
                self.office.withdraw(&self.id, message["request_id"].as_str().unwrap_or(""));
            }
            "rate_limit_event" => {
                let used = &message["rate_limit_info"]["unifiedWindows"]["five_hour"]["utilization"];
                if let Some(used) = used.as_f64() {
                    self.office.set_limit(used);
                }
            }
            "result" => self.result(message),
            _ => {}
        }
    }

    fn stream(&mut self, event: &Value) {
        match event["type"].as_str().unwrap_or("") {
            "message_start" => {
                (self.say, self.think) = (None, None);
                // Claude Code can start a turn itself, when a background command ends.
                if let Some(Some(turn)) = self.with(Seat::begin_if_idle) {
                    let (office, id) = (self.office.clone(), self.id.clone());
                    tokio::spawn(async move { undo::before(&office, &id, turn).await });
                }
            }
            "content_block_start" => {
                (self.say, self.think) = (None, None);
                let block = &event["content_block"];
                if block["type"] == "tool_use" {
                    let page = block["name"] == pages::CLAUDE_TOOL;
                    self.with(|s| s.doing(if page { "Makes a page" } else { "Prepares the next step" }));
                }
            }
            "content_block_delta" => {
                let delta = &event["delta"];
                let (more, thought) = match delta["type"].as_str() {
                    Some("text_delta") => (&delta["text"], false),
                    Some("thinking_delta") => (&delta["thinking"], true),
                    _ => return,
                };
                let Some(more) = more.as_str().filter(|t| !t.is_empty()) else { return };
                let item = if thought { self.think } else { self.say };
                let item = self.with(|s| match item {
                    Some(item) => {
                        s.append(item, more);
                        item
                    }
                    None => {
                        s.doing(if thought { "Thinks" } else { "Writes" });
                        let text = more.to_string();
                        s.push(if thought { Body::Think { text } } else { Body::Say { text } })
                    }
                });
                *(if thought { &mut self.think } else { &mut self.say }) = item;
            }
            _ => {}
        }
    }

    fn assistant(&mut self, message: &Value, helper: bool) {
        for part in message["content"].as_array().into_iter().flatten() {
            match part["type"].as_str().unwrap_or("") {
                "text" if !helper => {
                    let full = part["text"].as_str().unwrap_or("").to_string();
                    let item = self.say.take();
                    self.with(|s| match item {
                        // The stream has this text already. Take the full version to be safe.
                        Some(item) => s.edit(item, |body| {
                            if let Body::Say { text } = body {
                                *text = full;
                            }
                        }),
                        None if !full.trim().is_empty() => _ = s.push(Body::Say { text: full }),
                        None => {}
                    });
                }
                "tool_use" => {
                    let tool = part["name"].as_str().unwrap_or("");
                    // You see the page itself in place of the step.
                    if tool == pages::CLAUDE_TOOL {
                        self.with(|s| s.doing("Makes a page"));
                        continue;
                    }
                    let title = describe(tool, &part["input"], &self.folder);
                    let call = part["id"].as_str().unwrap_or("").to_string();
                    let preview = preview(tool, &part["input"], &self.folder);
                    self.with(|s| {
                        s.doing(&title);
                        if !helper {
                            s.push(Body::Tool { call, title, preview, output: None, ok: None });
                        }
                    });
                }
                _ => {}
            }
        }
    }

    /// Claude Code asks for permission.
    fn question(&self, message: &Value) {
        let request = message["request"].clone();
        let request_id = message["request_id"].as_str().unwrap_or("").to_string();
        if request["subtype"] != "can_use_tool" {
            self.reply(&json!({
                "subtype": "error", "request_id": request_id, "error": "The office does not support this.",
            }));
            return;
        }
        let tool = request["tool_name"].as_str().unwrap_or("");
        let input = request["input"].clone();
        let title = describe(tool, &input, &self.folder);
        let show = preview(tool, &input, &self.folder);
        // Approvals count for this conversation only. They never go in a settings file.
        let mut rules = request["permission_suggestions"].as_array().cloned().unwrap_or_default();
        for rule in &mut rules {
            rule["destination"] = json!("session");
        }
        let (office, id, number) = (self.office.clone(), self.id.clone(), self.number);
        let lead_tool = lead::tool(tool);
        tokio::spawn(async move {
            let asked = Some(request_id.clone());
            let mut refusal =
                "The user said no. Do not try this again. Ask the user what they want.".to_string();
            let answer = match lead_tool {
                None if office.with(&id, |s| s.desk.setup.lead) == Some(true) => {
                    refusal = lead::ONLY.into();
                    Answer::No
                }
                None => office.ask(&id, title, show, !rules.is_empty(), asked).await,
                Some(tool) => {
                    lead::permit(&office, &id, tool, &input, asked).await.unwrap_or_else(|problem| {
                        refusal = problem;
                        Answer::No
                    })
                }
            };
            let response = match answer {
                Answer::Yes => json!({"behavior": "allow", "updatedInput": input}),
                Answer::Always => {
                    json!({"behavior": "allow", "updatedInput": input, "updatedPermissions": rules})
                }
                Answer::No => json!({"behavior": "deny", "message": refusal}),
                Answer::Gone => return,
            };
            reply(
                &office,
                &id,
                number,
                &json!({
                    "subtype": "success", "request_id": request_id, "response": response,
                }),
            );
        });
    }

    fn reply(&self, response: &Value) {
        reply(&self.office, &self.id, self.number, response);
    }

    fn result(&mut self, message: &Value) {
        let stopped = self.stopping.take().is_some();
        let limit = std::mem::take(&mut self.limit);
        let turn = self.with(|s| {
            let mut lost = false;
            if stopped {
                s.push(Body::Info { text: "Stopped.".into() });
            } else if message["is_error"].as_bool() == Some(true) {
                let text = message["result"].as_str().map(String::from).unwrap_or_else(|| {
                    let list = message["errors"].as_array().cloned().unwrap_or_default();
                    let list: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
                    if list.is_empty() { "Claude Code gave an error.".into() } else { list.join("\n") }
                });
                lost = text.contains(LOST);
                if lost {
                    forget(s);
                } else {
                    s.push(if limit { Body::Limit { text } } else { Body::Error { text } });
                }
            }
            (s.turn, lost)
        });
        if let Some((turn, lost)) = turn {
            self.go_on(turn, lost);
        }
    }

    /// Ends the turn. After a lost conversation, the agent gets the message again in a new one.
    fn go_on(&self, turn: u64, lost: bool) {
        if lost {
            self.office.run_again(&self.id, turn);
        } else {
            self.office.finish(&self.id, turn);
        }
    }
}

/// Claude Code deletes a conversation that nobody used for some weeks.
fn forget(seat: &mut Seat) {
    seat.desk.session = None;
    seat.claude = None;
    let text = "Claude Code no longer has the older part of this conversation. The agent starts again, and knows \
                only your last message.";
    seat.push(Body::Info { text: text.into() });
}

fn reply(office: &Office, id: &str, number: u64, response: &Value) {
    let message = json!({"type": "control_response", "response": response});
    office.with(id, |s| {
        if let Some(process) = s.claude.as_ref().filter(|c| c.number == number) {
            process.write(&message);
        }
    });
}

/// The text of a tool result, which is a string or a list of parts.
fn plain(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| {
                p["text"]
                    .as_str()
                    .map_or_else(|| format!("[{}]", p["type"].as_str().unwrap_or("data")), String::from)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::{Engine, Setup};

    fn desk(change: impl FnOnce(&mut Desk)) -> String {
        in_repo(change, None)
    }

    fn in_repo(change: impl FnOnce(&mut Desk), repo: Option<&git::Look>) -> String {
        let mut desk = Desk {
            id: "d1".into(),
            setup: Setup {
                name: "Sam".into(),
                engine: Engine::Claude,
                model: "opus".into(),
                ..Setup::default()
            },
            ..Desk::default()
        };
        change(&mut desk);
        arguments(&desk, 4517, "key", true, repo).join(" ")
    }

    #[test]
    fn a_desk_is_alone_by_default() {
        let line = desk(|_| {});
        assert!(line.contains("--strict-mcp-config") && line.contains("--permission-mode manual"));
        assert!(line.contains("SendMessage") && line.contains("--allowedTools mcp__office__show_page "));
        assert!(!line.contains("--resume"));
    }

    #[test]
    fn the_general_chat_has_only_the_tools_of_the_office() {
        let line = desk(|d| d.setup.lead = true);
        assert!(line.contains("--mcp-config ") && line.contains("--strict-mcp-config"));
        assert!(
            line.contains("--tools  --")
                && line.contains("--allowedTools mcp__office__show_page,mcp__office__list_agents ")
        );
        let line = desk(|d| d.setup.notes = true);
        assert!(
            line.contains("--allowedTools mcp__office__show_page,mcp__office__send_note ")
                && !line.contains("--tools ")
        );
    }

    #[test]
    fn a_read_only_desk_gets_only_read_tools() {
        let line = desk(|d| d.setup.access = Access::Read);
        assert!(line.contains(&format!("--tools {READ_TOOLS}")));
    }

    #[test]
    fn an_agent_in_a_repository_knows_the_rules_and_the_pipelines() {
        let repo = git::Look { main: "main".into(), ..git::Look::default() };
        let line = in_repo(|_| {}, Some(&repo));
        assert!(line.contains("Git repository") && line.contains("mcp__office__pipelines"));
        assert!(!desk(|_| {}).contains("Git repository"));
    }

    #[test]
    fn notes_use_the_key_of_the_desk() {
        let line = desk(|d| d.setup.notes = true);
        assert!(line.contains("/mcp/d1") && line.contains("Bearer key"));
    }

    #[test]
    fn a_tool_result_can_have_parts() {
        assert_eq!(plain(&json!("ok")), "ok");
        assert_eq!(plain(&json!([{"type": "text", "text": "a"}, {"type": "image"}])), "a\n[image]");
    }
}
