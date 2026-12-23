//! The general chat: it looks at the agents, gives them work, changes their settings and adds new ones.
//! It has no other tools, so no files, no commands and no web.
//!
//! The office asks you before each step. Your answer counts only for the step that you saw.

use std::path::Path;

use chrono::{Local, TimeZone};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::desk::{Access, Answer, Body, Delivery, Desk, Engine, Item, Setup, Status, cut};
use crate::office::{NO_DESK, Office, Shared, must_be_free};
use crate::timer::{DAYS, Timer, When};
use crate::{codex, copilot, ollama, pages};

const CLAUDE_MODELS: [&str; 5] = ["default", "opus", "sonnet", "haiku", "fable"];
/// The only tool that needs no approval.
pub const LOOK: &str = "list_agents";

/// The answer to a call of another tool.
pub const ONLY: &str = "You have only the tools for the agents. Give this work to an agent.";

const JOB: &str = "You are the general chat of The Office, a program in which the user runs separate agents. \
    Each agent has its own project folder, job and conversation. Your only work is with these agents: tell the \
    user what they do, give them tasks, change their settings, stop them, remove them, and set up new ones.\n\
    - Use list_agents before you talk about the agents or change something.\n\
    - You have no files, no commands and no web. If the user asks for work on a project, give it to the agent \
    whose project and job fit it. If none fits, offer to set up a new agent for it.\n\
    - An agent knows only the text of its task, so write down everything it needs. Do not add wishes that the \
    user did not give.\n\
    - The office shows each step to the user and waits for approval. Use the tool at once, and do not ask for \
    permission in words. When the user says no, do not try it again.\n\
    - You do not hear when an agent is ready, so do not promise to look later. After you give a task, stop. \
    The user sees the state of each agent next to this chat. Use read_agent only when the user asks for an answer.\n\
    - For a new agent, choose what you can yourself: a short first name, a job description, and the model. Ask \
    only for what you can't know, in one short question.\n\
    - Remove an agent only when the user asks for that. To give an agent another job, model or folder, use \
    change_agent.\n\
    - Talk with the user about other subjects only as far as they help with the agents.\n\
    - The chat is narrow. Answer in a few short sentences, in the language of the user, without tables. \
    For a longer overview, use show_page.";

/// What the general chat knows about its own work.
pub fn job(name: &str) -> String {
    format!("Your name is {name}. {JOB}")
}

/// A tool with its description and the schema of its input.
pub struct Tool(pub &'static str, pub &'static str, pub Value);

pub fn tools() -> Vec<Tool> {
    let text = |about: &str| json!({"type": "string", "description": about});
    let yes = |about: &str| json!({"type": "boolean", "description": about});
    let object = |fields: Value, required: &[&str]| json!({"type": "object", "properties": fields, "required": required});
    let agent = text("Name of the agent");
    let settings = json!({
        "name": text("Name"),
        "job": text("Job description, which the agent always knows"),
        "engine": {"type": "string", "enum": ["claude", "copilot", "openai", "local"], "description":
            "copilot is GitHub Copilot. openai is Codex of OpenAI. local is a model on this computer."},
        "model": text("One of the models that list_agents gives for the engine"),
        "folder": text("Full path of a project folder that exists. Leave it out for a new empty folder."),
        "permissions": {"type": "string", "enum": ["read", "ask", "edit", "all"], "description":
            "read: only reads. ask: asks the user before each change and command. edit: changes files, asks before \
             commands. all: never asks."},
        "think": yes("Local models only: think before each answer"),
        "internet": yes("Local models only: can search the web and open pages. The user approves each step, except \
            with the permissions all."),
        "mcp_servers": yes("Not for local models: use the MCP servers of the user"),
        "notes": yes("Can write notes to other agents"),
        "timer": {"type": "object", "description": "Gives the agent the same task again and again. Use \
            every_minutes, or times with days.", "properties": {
            "on": {"type": "boolean"},
            "task": text("The task for each time"),
            "every_minutes": {"type": "integer"},
            "times": {"type": "array", "items": {"type": "string"}, "description": "Such as 08:00"},
            "days": {"type": "array", "items": {"type": "string", "enum": DAYS}, "description": "Default: each day"},
        }},
    });
    let mut change = settings.clone();
    change["agent"] = text("The name that the agent has now");
    vec![
        Tool(
            LOOK,
            "Shows the agents: their settings, what they do now, and the models that you can choose.",
            object(json!({}), &[]),
        ),
        Tool(
            "read_agent",
            "Reads the last request to an agent and its answer.",
            object(json!({"agent": agent}), &["agent"]),
        ),
        Tool(
            "give_task",
            "Gives an agent a task. It starts at once, or after its current work.",
            object(json!({"agent": agent, "task": text("The full task")}), &["agent", "task"]),
        ),
        Tool(
            "change_agent",
            "Changes the settings of an agent. Give only the settings that must change.",
            object(change, &["agent"]),
        ),
        Tool("add_agent", "Adds an agent to the office.", object(settings, &["name", "engine", "model"])),
        Tool("stop_agent", "Stops the work of an agent.", object(json!({"agent": agent}), &["agent"])),
        Tool(
            "remove_agent",
            "Removes an agent from the office. The files in its project folder stay.",
            object(json!({"agent": agent}), &["agent"]),
        ),
    ]
}

/// The name of the tool, when it is one of these. Claude Code puts the name of the server before it.
pub fn tool(name: &str) -> Option<&'static str> {
    let name = name.strip_prefix("mcp__office__").unwrap_or(name);
    tools().into_iter().map(|t| t.0).find(|t| *t == name)
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Wish {
    agent: Option<String>,
    task: Option<String>,
    name: Option<String>,
    job: Option<String>,
    engine: Option<String>,
    model: Option<String>,
    folder: Option<String>,
    permissions: Option<Access>,
    think: Option<bool>,
    internet: Option<bool>,
    mcp_servers: Option<bool>,
    notes: Option<bool>,
    timer: Option<TimerWish>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TimerWish {
    on: Option<bool>,
    task: Option<String>,
    every_minutes: Option<u32>,
    times: Option<Vec<String>>,
    days: Option<Vec<String>>,
}

impl TimerWish {
    fn apply(self, timer: &mut Timer) -> Result<(), String> {
        timer.on = self.on.unwrap_or(true);
        if let Some(task) = self.task {
            timer.task = task;
        }
        if let Some(minutes) = self.every_minutes {
            if self.times.is_some() || self.days.is_some() {
                return Err("Use every_minutes, or times with days. Not both.".into());
            }
            timer.when = When::Every { minutes };
        } else if self.times.is_some() || self.days.is_some() {
            let old = match &timer.when {
                When::Days { times, days } => (times.clone(), days.clone()),
                When::Every { .. } => (Vec::new(), (0..7).collect()),
            };
            let days = match self.days {
                None => old.1,
                Some(names) => names.iter().map(|n| day(n)).collect::<Result<_, _>>()?,
            };
            timer.when = When::Days { times: self.times.unwrap_or(old.0), days };
        }
        Ok(())
    }
}

fn day(name: &str) -> Result<u32, String> {
    let name = name.trim().to_lowercase();
    let found = DAYS.iter().position(|day| *day == name);
    found.and_then(|n| u32::try_from(n).ok()).ok_or(format!("{name} is not a day. Use {}.", DAYS.join(", ")))
}

impl Wish {
    fn apply(self, setup: &mut Setup) -> Result<(), String> {
        let Setup { name, role, model, folder, access, thinking, internet, connectors, notes, timer, .. } =
            setup;
        fn set<T>(field: &mut T, new: Option<T>) {
            if let Some(new) = new {
                *field = new;
            }
        }
        set(name, self.name);
        set(role, self.job);
        set(folder, self.folder);
        set(access, self.permissions);
        set(thinking, self.think);
        set(internet, self.internet);
        set(connectors, self.mcp_servers);
        set(notes, self.notes);
        if let Some(wish) = self.timer {
            wish.apply(timer)?;
        }
        if let Some(engine) = self.engine {
            let engine = match engine.as_str() {
                "claude" => Engine::Claude,
                "copilot" => Engine::Copilot,
                "openai" => Engine::OpenAi,
                "local" | "ollama" => Engine::Ollama,
                other => {
                    return Err(format!("{other} is not an engine. Use claude, copilot, openai or local."));
                }
            };
            if engine != setup.engine {
                setup.engine = engine;
                // A model of the other engine does not fit.
                *model = match engine {
                    Engine::Claude => "default".into(),
                    Engine::Copilot | Engine::OpenAi => copilot::AUTO.into(),
                    Engine::Ollama => String::new(),
                };
            }
        }
        set(model, self.model);
        Ok(())
    }
}

/// What happens after your approval.
enum Act {
    Read(String),
    Give(String, String),
    Change(String, Box<Setup>),
    Add(Box<Setup>),
    Stop(String),
    Remove(String),
}

/// A step that the agent wants to do, and what you see of it before you approve it.
pub struct Step {
    pub title: String,
    pub preview: Value,
    act: Act,
}

/// Checks the input and makes the question to you.
pub async fn prepare(office: &Shared, id: &str, tool: &str, input: &Value) -> Result<Step, String> {
    let me =
        office.with(id, |s| s.desk.setup.clone()).filter(|s| s.lead).ok_or("You can't use this tool.")?;
    let input = if input.is_null() { json!({}) } else { input.clone() };
    let mut wish: Wish = serde_json::from_value(input).map_err(|e| format!("The input is wrong: {e}"))?;
    let title = |name: &str| crate::desk::describe(tool, &json!({"agent": name, "name": name}), "");
    if tool == "add_agent" {
        let mut setup = Setup { model: String::new(), ..Setup::default() };
        wish.apply(&mut setup)?;
        setup.look = crate::office::random_look();
        check(office, &mut setup, None, true).await?;
        let preview = json!({"type": "changes", "new": shown(&setup), "note": warnings(None, &setup)});
        return Ok(Step { title: title(&setup.name), preview, act: Act::Add(Box::new(setup)) });
    }
    let other = find(office, id, wish.agent.take().unwrap_or_default().trim())?;
    let (old, name) = (&other.setup, other.setup.name.clone());
    let local = |setup: &Setup| setup.engine.is_local();
    let (preview, act) = match tool {
        "read_agent" => {
            let note = if local(old) && !local(&me) {
                format!(
                    "This conversation is from a local agent. If you allow this, the last part goes to {}.",
                    me.engine.company()
                )
            } else {
                String::new()
            };
            (json!({"type": "words", "text": "", "note": [note]}), Act::Read(other.id.clone()))
        }
        "give_task" => {
            let task = wish.task.filter(|t| !t.trim().is_empty()).ok_or("The task is empty.")?;
            let mut note = Vec::new();
            if local(&me) && !local(old) {
                let company = old.engine.company();
                note.push(format!(
                    "This text is from a local agent. If you allow this, it goes to {company}."
                ));
            }
            if old.access == Access::All {
                note.push("This agent changes files and runs commands without a question to you.".into());
            }
            (json!({"type": "words", "text": task, "note": note}), Act::Give(other.id.clone(), task))
        }
        "change_agent" => {
            let mut setup = old.clone();
            wish.apply(&mut setup)?;
            let new_model = setup.model != old.model || setup.engine != old.engine;
            check(office, &mut setup, Some(&other.id), new_model).await?;
            if other.status != Status::Idle && must_be_free(old, &setup) {
                return Err(format!("{name} is at work. This change is possible after the work."));
            }
            let (mut before, mut after) = (shown(old), shown(&setup));
            before.retain(|key, value| after.get(key) != Some(&*value));
            after.retain(|key, _| before.contains_key(key));
            if after.is_empty() {
                return Err(format!("{name} already has these settings."));
            }
            let note = warnings(Some(old), &setup);
            let preview = json!({"type": "changes", "old": before, "new": after, "note": note});
            (preview, Act::Change(other.id.clone(), Box::new(setup)))
        }
        "stop_agent" => {
            if other.status == Status::Idle {
                return Err(format!("{name} does no work now."));
            }
            (json!({"type": "words", "text": "", "note": []}), Act::Stop(other.id.clone()))
        }
        "remove_agent" => {
            // The same text in each state, because the agent can finish its work before you answer.
            let note = "The conversation goes to the archive, and the files in the project folder stay. The \
                        settings, the tasks and the notes of this agent go away. If it is at work, the work stops.";
            (json!({"type": "words", "text": "", "note": [note]}), Act::Remove(other.id.clone()))
        }
        _ => return Err("Unknown tool.".into()),
    };
    let mut preview = preview;
    // The approval is for this agent, also when the names change in the meantime.
    preview["agent"] = json!(other.id);
    Ok(Step { title: title(&name), preview, act })
}

/// The settings that a step can change, for the question to you.
fn shown(setup: &Setup) -> Map<String, Value> {
    let mut all = serde_json::to_value(setup).unwrap_or_default();
    let mut kept = Map::new();
    for key in [
        "name",
        "engine",
        "model",
        "folder",
        "access",
        "role",
        "thinking",
        "internet",
        "connectors",
        "notes",
        "timer",
    ] {
        kept.insert(key.into(), all[key].take());
    }
    kept
}

fn warnings(old: Option<&Setup>, new: &Setup) -> Vec<&'static str> {
    let mut list = Vec::new();
    if new.access == Access::All && old.is_none_or(|o| o.access != Access::All) {
        list.push("This agent then changes files and runs commands without a question to you.");
    }
    let free = |s: &Setup| s.engine == Engine::Ollama && s.internet && s.access == Access::All;
    if free(new) && !old.is_some_and(free) {
        list.push("This agent then opens web pages without a question to you. A page can contain text that tricks it.");
    }
    match old {
        Some(o) if o.folder != new.folder => {
            list.push("The agent starts a new conversation. The old one goes to the archive.");
        }
        Some(o) if o.engine != new.engine => list.push(match new.engine {
            Engine::Claude => "The conversation until now goes to Anthropic.",
            Engine::Copilot => "The conversation until now goes to GitHub.",
            Engine::OpenAi => "The conversation until now goes to OpenAI.",
            Engine::Ollama => "The new model gets the conversation until now.",
        }),
        _ => {}
    }
    list
}

async fn check(office: &Shared, setup: &mut Setup, id: Option<&str>, new_model: bool) -> Result<(), String> {
    if new_model {
        let (known, list): (bool, Vec<String>) = match setup.engine {
            Engine::Claude => (
                CLAUDE_MODELS.contains(&setup.model.as_str()) || setup.model.starts_with("claude-"),
                CLAUDE_MODELS.map(String::from).to_vec(),
            ),
            Engine::Copilot | Engine::OpenAi => {
                // These programs tell their models only after the login.
                let copilot = setup.engine == Engine::Copilot;
                let list = if copilot { copilot::known_models(office) } else { codex::known_models(office) };
                (list.len() < 2 || list.contains(&setup.model), list)
            }
            Engine::Ollama => {
                let list = local_models(office).await?;
                (list.contains(&setup.model), list)
            }
        };
        if !known {
            return Err(format!("Choose one of these models: {}.", list.join(", ")));
        }
    }
    office.check(setup, id)
}

async fn local_models(office: &Shared) -> Result<Vec<String>, String> {
    let models = ollama::models(office, &office.settings().ollama_url).await?;
    let models = serde_json::to_value(models).unwrap_or_default();
    let names = models.as_array().into_iter().flatten().filter_map(|m| m["name"].as_str());
    Ok(names.map(String::from).collect())
}

/// Another agent, as this one sees it.
struct Other {
    id: String,
    setup: Setup,
    status: Status,
}

fn find(office: &Office, me: &str, name: &str) -> Result<Other, String> {
    let others = office.others(me, |s, status, _| Other { id: s.id.clone(), setup: s.setup.clone(), status });
    let names: Vec<&str> = others.iter().map(|o| o.setup.name.as_str()).collect();
    let problem =
        format!("There is no other agent with the name {name}. The names are: {}.", names.join(", "));
    others.into_iter().find(|o| o.setup.name.to_lowercase() == name.to_lowercase()).ok_or(problem)
}

/// Asks you about a call before it runs, for an engine that asks the office first. The error is for the agent:
/// a step that can't work gives no question.
pub async fn permit(
    office: &Shared,
    id: &str,
    tool: &str,
    input: &Value,
    request: Option<String>,
) -> Result<Answer, String> {
    if tool == LOOK {
        return Ok(Answer::Yes);
    }
    let step = prepare(office, id, tool, input).await?;
    let answer = office.ask_you(id, step.title, step.preview.clone(), false, request).await;
    if answer == Answer::Yes {
        office.approve(id, tool, step.preview);
    }
    Ok(answer)
}

/// Does a tool call. The office asks you first, except for the look at the agents.
pub async fn run(office: &Shared, id: &str, tool: &str, input: &Value) -> Result<String, String> {
    if tool == LOOK {
        return look(office, id).await;
    }
    let step = prepare(office, id, tool, input).await?;
    if !office.take_approval(id, tool, &step.preview) {
        let answer = office.ask_you(id, step.title.clone(), step.preview.clone(), false, None).await;
        if answer != Answer::Yes {
            return Err("The user said no. Do not try this again. Ask the user what they want.".into());
        }
    }
    // The answer can take hours. Do only what the question showed.
    let now = prepare(office, id, tool, input).await?;
    if now.preview != step.preview {
        return Err("The other agent changed in the meantime. Look at the agents again.".into());
    }
    act(office, now.act)
}

fn act(office: &Shared, act: Act) -> Result<String, String> {
    let name = |id: &str| office.with(id, |s| s.desk.setup.name.clone()).unwrap_or_default();
    match act {
        Act::Read(other) => office.with(&other, |s| last_talk(&office.home, s.items())).ok_or(NO_DESK.into()),
        Act::Give(other, task) => {
            let busy = office.with(&other, |s| s.is_busy()).unwrap_or(false);
            office.order_task(&other, &task)?;
            let start = if busy { "gets the task after the current work" } else { "works on it now" };
            Ok(format!(
                "{} {start}. You do not see the result by yourself. Use read_agent later.",
                name(&other)
            ))
        }
        Act::Change(other, setup) => {
            office.change_desk(&other, *setup)?;
            Ok(format!("The settings of {} are saved.", name(&other)))
        }
        Act::Add(setup) => {
            let access = json!(setup.access);
            let new = office.add_desk(*setup)?;
            Ok(format!("{} works in the office now, with the permissions {access}.", name(&new)))
        }
        Act::Stop(other) => {
            office.stop(&other);
            Ok(format!("{} stops.", name(&other)))
        }
        Act::Remove(other) => {
            let name = name(&other);
            office.remove_desk(&other)?;
            Ok(format!("{name} is no longer in the office."))
        }
    }
}

/// The last request that the agent got, and what it said after it.
fn last_talk(home: &Path, items: &[Item]) -> String {
    let sent = |i: &Item| matches!(i.body, Body::User { delivery: Delivery::Sent, .. });
    let Some(start) = items.iter().rposition(sent) else { return "There is no conversation yet.".into() };
    let parts = items[start..].iter().filter_map(|item| match &item.body {
        Body::User { text, delivery: Delivery::Sent, .. } => Some(format!("Request:\n{text}")),
        Body::Say { text } => Some(format!("Answer:\n{text}")),
        Body::Page { title, page } => {
            Some(format!("Page for the user, \"{title}\":\n{}", pages::words(home, page)))
        }
        Body::Error { text } | Body::Limit { text } => Some(format!("Error:\n{text}")),
        Body::Tool { title, ok, .. } => {
            Some(format!("{title}{}", if *ok == Some(false) { " (failed)" } else { "" }))
        }
        Body::Ask { title, answer: None, .. } => Some(format!("Waits for the user: {title}")),
        _ => None,
    });
    let text = parts.collect::<Vec<_>>().join("\n\n");
    // The end of the answer is the part that counts.
    let extra = text.chars().count().saturating_sub(12_000);
    if extra == 0 {
        text
    } else {
        format!("[the start is cut]\n{}", text.chars().skip(extra).collect::<String>())
    }
}

async fn look(office: &Shared, id: &str) -> Result<String, String> {
    let me =
        office.with(id, |s| s.desk.setup.clone()).filter(|s| s.lead).ok_or("You can't use this tool.")?;
    let agents = office.others(id, |desk, status, work| describe(desk, status, work, me.engine));
    let local = local_models(office).await.unwrap_or_default();
    let models = json!({
        "claude": CLAUDE_MODELS,
        "copilot": copilot::known_models(office),
        "openai": codex::known_models(office),
        "local": local,
    });
    let all = json!({"agents": agents, "models": models});
    serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
}

fn describe(desk: &Desk, status: Status, work: Option<String>, reader: Engine) -> Value {
    let Setup { name, role, engine, model, folder, access, internet, timer, .. } = &desk.setup;
    let mut agent = json!({
        "name": name,
        "job": role,
        "engine": match engine {
            Engine::Claude => "claude",
            Engine::Copilot => "copilot",
            Engine::OpenAi => "openai",
            Engine::Ollama => "local",
        },
        "model": model,
        "folder": folder,
        "permissions": access,
        "status": match status {
            Status::Idle => "free",
            Status::Busy => "at work",
            Status::Waiting => "waits for an answer of the user",
        },
    });
    if *engine == Engine::Ollama {
        agent["internet"] = json!(internet);
    }
    // The words of a local agent stay on this computer until you allow it.
    if let Some(work) = work {
        let hidden = engine.is_local() && !reader.is_local();
        agent["last_request"] = if hidden { json!("hidden, use read_agent") } else { json!(cut(&work, 240)) };
    }
    if timer.on {
        agent["timer"] = match &timer.when {
            When::Every { minutes } => json!({"task": timer.task, "every_minutes": minutes}),
            When::Days { times, days } => {
                let days: Vec<_> = days.iter().filter_map(|d| DAYS.get(*d as usize)).collect();
                json!({"task": timer.task, "times": times, "days": days})
            }
        };
        let next = desk.next.and_then(|n| Local.timestamp_millis_opt(i64::try_from(n).ok()?).single());
        agent["timer"]["next"] = json!(next.map(|n| n.format("%A %Y-%m-%d %H:%M").to_string()));
    }
    agent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_internet_is_a_setting_with_a_warning() {
        let old = Setup { access: Access::All, ..Setup::default() };
        let mut new = old.clone();
        let wish: Wish = serde_json::from_value(json!({"internet": true})).unwrap();
        wish.apply(&mut new).unwrap();
        assert!(new.internet && shown(&new)["internet"] == json!(true));
        assert!(warnings(Some(&old), &new).iter().any(|text| text.contains("web pages")));
        assert!(warnings(Some(&new), &new).is_empty());
        // With questions to you, there is nothing to warn about.
        assert!(warnings(None, &Setup { access: Access::Ask, ..new }).is_empty());
    }
    use crate::office::{GENERAL, random_id};

    /// An office with Sam, and a general chat that would need no approval if it were an agent.
    fn office() -> (Shared, String, String) {
        let home = std::env::temp_dir().join(format!("office-test-{}", random_id()));
        let office = Office::open(home, 0).unwrap();
        office.with(GENERAL, |s| s.desk.setup.access = Access::All);
        let engine = Engine::Claude;
        let sam = Setup { name: "Sam".into(), model: "opus".into(), engine, ..Setup::default() };
        let sam = office.add_desk(sam).unwrap();
        (office, GENERAL.into(), sam)
    }

    fn setup(office: &Shared, id: &str) -> Setup {
        office.with(id, |s| s.desk.setup.clone()).unwrap()
    }

    /// Waits for the question and answers it.
    async fn answer(office: &Shared, id: &str, answer: Answer) -> Value {
        loop {
            let open = office.with(id, |s| {
                s.items().iter().rev().find_map(|i| match &i.body {
                    Body::Ask { answer: None, preview, .. } => Some((i.id, preview.clone())),
                    _ => None,
                })
            });
            if let Some(Some((item, preview))) = open {
                office.answer(id, item, answer).unwrap();
                return preview;
            }
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn a_change_waits_for_your_approval_and_shows_only_what_changes() {
        let (office, chat, sam) = office();
        let input = json!({"agent": "sam", "model": "haiku", "permissions": "ask", "timer":
            {"task": "Look", "times": ["08:00"], "days": ["monday"]}});
        for (given, model) in [(Answer::No, "opus"), (Answer::Yes, "haiku")] {
            let (run, preview) =
                tokio::join!(run(&office, &chat, "change_agent", &input), answer(&office, &chat, given));
            assert_eq!(run.is_ok(), given == Answer::Yes);
            assert_eq!(preview["old"], json!({"model": "opus", "timer": Timer::default()}));
            assert_eq!(preview["new"]["model"], "haiku");
            assert_eq!(preview["new"].as_object().unwrap().len(), 2);
            assert_eq!(setup(&office, &sam).model, model);
        }
        assert!(office.next_moment().is_some());
        // The same change again gives no question.
        assert!(run(&office, &chat, "change_agent", &input).await.is_err());
        std::fs::remove_dir_all(&office.home).unwrap();
    }

    #[tokio::test]
    async fn a_new_agent_starts_after_your_approval() {
        let (office, chat, _) = office();
        let input =
            json!({"name": "Noor", "engine": "claude", "model": "haiku", "job": "Write documentation"});
        for given in [Answer::No, Answer::Yes] {
            let folder = office.home.join("projects").join("noor");
            assert!(!folder.exists(), "the question itself changes nothing");
            let (run, _) =
                tokio::join!(run(&office, &chat, "add_agent", &input), answer(&office, &chat, given));
            assert_eq!(run.is_ok(), given == Answer::Yes, "{run:?}");
            assert_eq!(folder.exists(), given == Answer::Yes);
        }
        let names = office.others(&chat, |desk, _, _| desk.setup.name.clone());
        assert_eq!(names, ["Sam", "Noor"]);
        std::fs::remove_dir_all(&office.home).unwrap();
    }

    #[tokio::test]
    async fn an_agent_leaves_only_after_your_approval_and_its_files_stay() {
        let (office, chat, sam) = office();
        let folder = std::path::PathBuf::from(setup(&office, &sam).folder);
        std::fs::write(folder.join("work.txt"), "work").unwrap();
        office.with(&sam, |s| s.push(Body::Say { text: "Hello".into() }));
        let input = json!({"agent": "sam"});
        for given in [Answer::No, Answer::Yes] {
            let (run, preview) =
                tokio::join!(run(&office, &chat, "remove_agent", &input), answer(&office, &chat, given));
            assert_eq!(run.is_ok(), given == Answer::Yes, "{run:?}");
            assert!(preview["note"][0].as_str().unwrap().contains("archive"));
            assert_eq!(office.with(&sam, |_| ()).is_some(), given == Answer::No);
        }
        assert!(folder.join("work.txt").exists());
        assert_eq!(std::fs::read_dir(office.home.join("archive")).unwrap().count(), 1);
        // The general chat itself stays.
        assert!(run(&office, &chat, "remove_agent", &json!({"agent": "General chat"})).await.is_err());
        std::fs::remove_dir_all(&office.home).unwrap();
    }

    #[tokio::test]
    async fn an_approval_counts_once_and_only_for_what_you_saw() {
        let (office, chat, sam) = office();
        let input = json!({"agent": "Sam", "job": "Write tests"});
        let step = prepare(&office, &chat, "change_agent", &input).await.unwrap();
        office.approve(&chat, "change_agent", step.preview.clone());
        assert!(!office.take_approval(&chat, "add_agent", &step.preview));
        // You give Sam another job yourself, so the approved question showed something else.
        office.change_desk(&sam, Setup { role: "Rest".into(), ..setup(&office, &sam) }).unwrap();
        let new = prepare(&office, &chat, "change_agent", &input).await.unwrap();
        assert!(!office.take_approval(&chat, "change_agent", &new.preview));
        assert!(office.take_approval(&chat, "change_agent", &step.preview));
        assert!(!office.take_approval(&chat, "change_agent", &step.preview));
        std::fs::remove_dir_all(&office.home).unwrap();
    }

    #[tokio::test]
    async fn wrong_steps_give_no_question() {
        let (office, chat, sam) = office();
        for (tool, input) in [
            ("give_task", json!({"agent": "General chat", "task": "Work"})),
            ("give_task", json!({"agent": "Nobody", "task": "Work"})),
            ("give_task", json!({"agent": "Sam", "task": " "})),
            ("change_agent", json!({"agent": "Sam", "name": " "})),
            ("change_agent", json!({"agent": "Sam", "model": "gpt"})),
            ("change_agent", json!({"agent": "Sam", "folder": "Z:\\nope"})),
            ("change_agent", json!({"agent": "Sam", "timer": {"task": "Look", "days": ["someday"]}})),
            ("change_agent", json!({"agent": "Sam", "lead": true})),
            ("stop_agent", json!({"agent": "Sam"})),
        ] {
            assert!(prepare(&office, &chat, tool, &input).await.is_err(), "{tool} {input}");
        }
        // An agent can't use the tools of the general chat.
        assert!(run(&office, &sam, LOOK, &Value::Null).await.is_err());
        assert!(prepare(&office, &sam, "give_task", &json!({"agent": "Sam", "task": "x"})).await.is_err());
        std::fs::remove_dir_all(&office.home).unwrap();
    }

    #[test]
    fn claude_does_not_see_the_words_of_a_local_agent() {
        let desk = Desk { setup: Setup { name: "Quinn".into(), ..Setup::default() }, ..Desk::default() };
        let see =
            |reader| describe(&desk, Status::Idle, Some("A secret".into()), reader)["last_request"].clone();
        assert_eq!(see(Engine::Ollama), "A secret");
        assert_eq!(see(Engine::Claude), "hidden, use read_agent");
    }
}
