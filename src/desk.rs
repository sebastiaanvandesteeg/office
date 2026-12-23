//! The data of a desk: what you set, what is said, and what the interface gets to see.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::added::Added;
use crate::timer::Timer;
use crate::undo::News;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    /// GitHub Copilot, through its own program.
    Copilot,
    /// OpenAI, through its program Codex.
    OpenAi,
    Claude,
    #[default]
    Ollama,
}

impl Engine {
    /// The conversation stays on this computer.
    pub fn is_local(self) -> bool {
        self == Self::Ollama
    }

    /// The name in a sentence. A local model has only its own name.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("Claude"),
            Self::Copilot => Some("GitHub Copilot"),
            Self::OpenAi => Some("OpenAI"),
            Self::Ollama => None,
        }
    }

    /// The company that gets the conversation.
    pub fn company(self) -> &'static str {
        match self {
            Self::Claude => "Anthropic",
            Self::Copilot => "GitHub",
            Self::OpenAi => "OpenAI",
            Self::Ollama => "nobody",
        }
    }
}

/// What the agent can do without a question to you.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Read files only.
    Read,
    /// Read files. Ask before each change and each command.
    #[default]
    Ask,
    /// Change files in the project folder. Ask before each command.
    Edit,
    /// Everything, commands included. The office says yes to each question in your place.
    All,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    pub skin: String,
    pub hair: String,
    pub hair_style: String,
    pub shirt: String,
    pub glasses: bool,
    pub headset: bool,
    /// What the agent takes along.
    pub item: String,
    /// The world on the tile. Empty: the interface chooses one that fits the work.
    pub world: String,
}

impl Look {
    /// A look for an agent that you do not dress yourself. The colors are in web/people.js too.
    pub fn random(seed: u64) -> Self {
        let pick = |list: &[&str], step: u64| list[(seed / step) as usize % list.len()].to_string();
        Self {
            skin: pick(&["#f6d7c0", "#eabf9f", "#d19a74", "#a9714b", "#7d4f33", "#573524"], 1),
            hair: pick(&["#22201f", "#4a2f22", "#8a5a33", "#c9973f", "#b4452c", "#8d9297"], 7),
            hair_style: pick(&["short", "side", "curly", "long", "bun"], 53),
            shirt: pick(&["#2f6aa6", "#e38f59", "#237a33", "#f1a635", "#0c467f", "#8ec1f0"], 311),
            glasses: (seed / 2003).is_multiple_of(3),
            headset: (seed / 4001).is_multiple_of(4),
            item: pick(&["plant", "mug", "books", "duck", "lamp"], 9001),
            world: String::new(),
        }
    }
}

/// The part of a desk that you set in the form.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    pub name: String,
    pub role: String,
    pub engine: Engine,
    pub model: String,
    pub folder: String,
    pub access: Access,
    /// Ollama: let the model think before it answers.
    pub thinking: bool,
    /// Ollama: the size of the context window in tokens.
    pub context: u32,
    /// Ollama: search the web and open pages. The agent asks you first, except with "Approve everything".
    pub internet: bool,
    /// Claude, Copilot and OpenAI: load the MCP servers from your own settings of that program.
    pub connectors: bool,
    /// The agent can write notes to other desks.
    pub notes: bool,
    /// Only for the general chat, which works with the agents and not on a project. See lead.rs.
    #[serde(skip_deserializing)]
    pub lead: bool,
    pub look: Look,
    pub timer: Timer,
    /// The account that reads the pipelines: its id, "off", or empty for the one that fits the repository.
    pub account: String,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            name: String::new(),
            role: String::new(),
            engine: Engine::default(),
            model: String::new(),
            folder: String::new(),
            access: Access::default(),
            thinking: false,
            context: 32768,
            internet: false,
            connectors: false,
            notes: false,
            lead: false,
            look: Look::default(),
            timer: Timer::default(),
            account: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub text: String,
    /// "todo", "doing" or "done".
    pub state: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: u64,
    pub from: String,
    /// The engine of the sender. None when you wrote the note.
    pub engine: Option<Engine>,
    pub text: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Desk {
    pub id: String,
    #[serde(flatten)]
    pub setup: Setup,
    pub tasks: Vec<Task>,
    pub tray: Vec<Note>,
    /// The Claude Code session that this desk continues.
    pub session: Option<String>,
    /// The job description changed after the Claude session started.
    pub stale_prompt: bool,
    /// The next moment of the timer. After a restart, a moment in the past starts the task once.
    pub next: Option<u64>,
    /// The entry where this model went on with the conversation of another one. See retell.rs.
    pub took_over: Option<u64>,
    /// Files that you put back. The next message tells the agent.
    pub news: Vec<News>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    #[default]
    Sent,
    Queued,
    Skipped,
}

/// Who sent a message to the agent.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// You, or a note that you gave.
    #[default]
    Direct,
    Timer,
    /// The general chat, after your approval.
    Lead,
}

/// One entry in the conversation, as the interface shows it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub at: u64,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Body {
    User {
        text: String,
        #[serde(default)]
        delivery: Delivery,
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        origin: Origin,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<Added>,
    },
    Say {
        text: String,
    },
    Think {
        text: String,
    },
    Tool {
        call: String,
        title: String,
        preview: Value,
        output: Option<String>,
        ok: Option<bool>,
    },
    /// A page that the agent made. The text is in a file of its own. See pages.rs.
    Page {
        title: String,
        page: String,
    },
    Ask {
        title: String,
        preview: Value,
        /// The interface shows an "always" button.
        always: bool,
        answer: Option<Answer>,
    },
    /// The files that a task changed. See undo.rs.
    Changes {
        task: String,
        record: String,
        count: usize,
        /// Only the first ones.
        files: Vec<Changed>,
        state: Undo,
    },
    /// Another engine goes on from here. The engine and the model are those of the part before it.
    Switch {
        engine: Engine,
        model: String,
        text: String,
    },
    Info {
        text: String,
    },
    Error {
        text: String,
    },
    /// The plan of this engine has no more use now. Another model can go on.
    Limit {
        text: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    /// "new", "changed" or "deleted".
    pub kind: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Undo {
    /// You can undo it.
    Done,
    /// You can redo it.
    Undone,
    /// The office does not have the copy any more.
    Old,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Yes,
    Always,
    No,
    /// The question went away: the turn stopped or the process ended.
    Gone,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Idle,
    Busy,
    Waiting,
}

/// Cuts a text to `max` characters and shows where the cut is.
pub fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => text.to_string(),
        Some((end, _)) => format!("{}\n[cut: the full text is longer]", &text[..end]),
    }
}

fn first<'a>(input: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|k| input[*k].as_str()).unwrap_or("")
}

/// The path as you would say it: relative to the project folder when the file is in it.
fn short_path(path: &str, folder: &str) -> String {
    let same = |s: &str| s.replace('\\', "/").to_lowercase();
    let folder = folder.trim_end_matches(['/', '\\']);
    if !folder.is_empty()
        && same(path).starts_with(&format!("{}/", same(folder)))
        && let Some(rest) = path.get(folder.len() + 1..)
    {
        return rest.replace('\\', "/");
    }
    path.replace('\\', "/")
}

/// A one-line description of a tool call, for Claude Code tools and for our own.
pub fn describe(tool: &str, input: &Value, folder: &str) -> String {
    let path = || short_path(first(input, &["file_path", "path", "notebook_path"]), folder);
    let short = |text: &str| match text.char_indices().nth(90) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_string(),
    };
    let line = |keys: &[&str]| short(first(input, keys).lines().next().unwrap_or(""));
    match tool {
        "Read" | "read_file" => format!("Reads {}", path()),
        "Write" | "write_file" => format!("Writes {}", path()),
        "Edit" | "NotebookEdit" | "edit_file" => format!("Edits {}", path()),
        "Bash" | "PowerShell" | "run_command" => {
            // Agents often write the full path of the project. It only makes the line long.
            let mut command = first(input, &["command"]).lines().next().unwrap_or("").to_string();
            if !folder.is_empty() {
                command = command.replace(folder, ".").replace(&folder.replace('\\', "/"), ".");
            }
            format!("Runs {}", short(&command))
        }
        "Glob" => format!("Finds {}", line(&["pattern"])),
        "list_files" if path().is_empty() || path() == "." => "Lists the project folder".into(),
        "list_files" => format!("Lists {}", path()),
        "Grep" | "search_files" => format!("Searches for {}", line(&["pattern", "text"])),
        "WebSearch" | crate::web::SEARCH => format!("Searches the web for {}", line(&["query"])),
        "WebFetch" => format!("Opens {}", line(&["url"])),
        crate::web::OPEN => match input["part"].as_u64() {
            Some(part) if part > 1 => format!("Opens {}, part {part}", line(&["url"])),
            _ => format!("Opens {}", line(&["url"])),
        },
        "Task" | "Agent" => format!("Starts a helper: {}", line(&["description"])),
        "ToolSearch" => "Looks for a tool".into(),
        "send_note" | "mcp__office__send_note" => format!("Writes a note to {}", line(&["to"])),
        "git_status" => "Looks at the Git state".into(),
        "git_diff" if path().is_empty() => "Looks at the changes".into(),
        "git_diff" => format!("Looks at the changes in {}", path()),
        "git_switch" if input["new"] == true => format!("Makes the branch {}", line(&["branch"])),
        "git_switch" => format!("Goes to the branch {}", line(&["branch"])),
        "git_commit" => format!("Commits: {}", line(&["message"])),
        "git_sync" => match first(input, &["action"]) {
            "push" => "Pushes the commits".into(),
            "pull" => "Pulls the new commits".into(),
            _ => "Fetches the news of the server".into(),
        },
        "pipelines" | "mcp__office__pipelines" => match first(input, &["job"]) {
            "" => "Looks at the pipelines".into(),
            job => format!("Looks at the log of job {}", short(job)),
        },
        other => match crate::lead::tool(other) {
            Some("list_agents") => "Looks at the agents".into(),
            Some("read_agent") => format!("Reads the last answer of {}", line(&["agent"])),
            Some("give_task") => format!("Gives {} a task", line(&["agent"])),
            Some("change_agent") => format!("Changes {}", line(&["agent"])),
            Some("add_agent") => format!("Adds the agent {}", line(&["name"])),
            Some("stop_agent") => format!("Stops {}", line(&["agent"])),
            Some("remove_agent") => format!("Removes {}", line(&["agent"])),
            _ => format!("Uses {other}"),
        },
    }
}

/// What the interface shows about a tool call when you open it, or before you approve it.
pub fn preview(tool: &str, input: &Value, folder: &str) -> Value {
    const MAX: usize = 6000;
    let path = short_path(first(input, &["file_path", "path", "notebook_path"]), folder);
    match tool {
        "Bash" | "PowerShell" | "run_command" => {
            json!({"type": "command", "text": cut(first(input, &["command"]), MAX)})
        }
        "Edit" | "edit_file" => json!({
            "type": "edit",
            "path": path,
            "old": cut(first(input, &["old_string", "old_text"]), MAX),
            "new": cut(first(input, &["new_string", "new_text"]), MAX),
        }),
        "Write" | "write_file" => {
            json!({"type": "write", "path": path, "text": cut(first(input, &["content"]), MAX)})
        }
        crate::web::SEARCH => json!({"type": "search", "text": cut(first(input, &["query"]), MAX)}),
        crate::web::OPEN => json!({"type": "page", "text": cut(first(input, &["url"]), MAX)}),
        _ if crate::lead::tool(tool) == Some("give_task") => {
            json!({"type": "words", "text": cut(first(input, &["task"]), MAX)})
        }
        _ => {
            let text = serde_json::to_string_pretty(input).unwrap_or_default();
            json!({"type": "other", "text": cut(&text, MAX)})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_paths_relative_to_the_project() {
        let input = json!({"file_path": "D:\\Shop\\src\\cart.rs"});
        assert_eq!(describe("Read", &input, "d:\\shop"), "Reads src/cart.rs");
        assert_eq!(describe("Edit", &input, "D:\\other"), "Edits D:/Shop/src/cart.rs");
        assert_eq!(describe("list_files", &json!({}), "D:\\Shop"), "Lists the project folder");
        let command = json!({"command": "node \"D:/Shop/src/cart.js\"\nexit"});
        assert_eq!(describe("Bash", &command, "D:\\Shop"), "Runs node \"./src/cart.js\"");
        assert_eq!(describe("remove_agent", &json!({"agent": "Sam"}), ""), "Removes Sam");
        assert_eq!(
            describe("git_switch", &json!({"branch": "cart", "new": true}), ""),
            "Makes the branch cart"
        );
    }

    #[test]
    fn cuts_on_a_character_boundary() {
        assert_eq!(cut("één", 5), "één");
        assert!(cut("ééééé", 2).starts_with("éé\n"));
    }

    #[test]
    fn a_desk_survives_a_round_trip() {
        let mut desk = Desk { id: "a".into(), ..Desk::default() };
        desk.setup.engine = Engine::Claude;
        desk.setup.look.hair_style = "bun".into();
        let text = serde_json::to_string(&desk).unwrap();
        assert!(text.contains(r#""hairStyle":"bun""#));
        let back: Desk = serde_json::from_str(&text).unwrap();
        assert_eq!(back.setup, desk.setup);
    }

    #[test]
    fn an_old_file_without_new_fields_still_loads() {
        let desk: Desk = serde_json::from_str(r#"{"id":"a","name":"Sam"}"#).unwrap();
        assert_eq!(desk.setup.context, 32768);
        assert_eq!(desk.setup.access, Access::Ask);
    }
}
