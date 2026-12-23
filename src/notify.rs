//! Notifications of Windows. A question gets buttons, and an agent that is ready gets a reply box.
//!
//! This part listens to the same events as the interface. It sends nothing while a window of the
//! office is in front, because you see the news there.

use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;

use crate::desk::{Answer, Body, Status};
use crate::office::{GENERAL, Office, Shared, now};

#[cfg(windows)]
#[path = "toast.rs"]
mod toast;

/// Without Windows, there are no notifications.
#[cfg(not(windows))]
mod toast {
    use crate::office::{Office, Shared};
    pub type Toast = ();
    pub fn register(_: &Office) {}
    pub fn show(_: &Shared, _: &str, _: &str, _: Option<u64>) -> Result<(), String> {
        Err("Notifications only work on Windows.".into())
    }
    pub fn hide(_: &Office, _: impl Fn(&str) -> bool) {}
    pub fn clear() {}
    pub fn raise(_: &str) -> bool {
        false
    }
}

pub use toast::{Toast, clear};

/// How long you can answer the notification of an agent that is ready. The program stays open for it.
const READY_FOR: u64 = 30 * 60_000;
/// Windows shows at least this many lines of a step, and at least this many letters on a line. The
/// widest letter is the W, and 27 of them fit.
const LINES: usize = 12;
const WIDTH: usize = 27;

/// Sends the notifications until the program ends.
pub async fn keep_posted(office: Shared) {
    toast::register(&office);
    // The buttons of an earlier program do nothing now.
    clear();
    let mut at_work = std::collections::HashSet::new();
    loop {
        let (_, mut events) = office.listen();
        loop {
            match events.recv().await {
                Ok(event) if event.contains(r#""type":"delta""#) => {}
                Ok(event) => {
                    let event = serde_json::from_str(&event).unwrap_or(Value::Null);
                    if event["type"] == "item" {
                        item(&office, &event);
                    } else if event["type"] == "desk" {
                        let id = event["desk"]["id"].as_str().unwrap_or("").to_string();
                        if event["desk"]["status"] != "idle" {
                            hide(&office, &ready_tag(&id));
                            at_work.insert(id);
                        } else if at_work.remove(&id) {
                            ready(&office, &id);
                        }
                    }
                }
                Err(RecvError::Lagged(_)) => break,
                Err(RecvError::Closed) => return,
            }
        }
    }
}

fn question_tag(id: &str, item: &Value) -> String {
    format!("ask-{id}-{item}")
}

fn ready_tag(id: &str) -> String {
    format!("ready-{id}")
}

fn hide(office: &Office, tag: &str) {
    toast::hide(office, |open| open == tag);
}

/// You look at the office now, so you do not need the news about agents that are ready.
pub fn seen(office: &Office) {
    toast::hide(office, |tag| tag.starts_with("ready-"));
}

fn item(office: &Shared, event: &Value) {
    let (item, id) = (&event["item"], event["desk"].as_str().unwrap_or(""));
    if item["kind"] != "ask" {
        return;
    }
    let tag = question_tag(id, &item["id"]);
    if !item["answer"].is_null() {
        hide(office, &tag);
    } else if office.settings().notify_questions && !office.in_front() {
        let name = office.with(id, |s| s.desk.setup.name.clone()).unwrap_or_default();
        let _ = toast::show(office, &tag, &question(id, &name, item), None);
    }
}

fn ready(office: &Shared, id: &str) {
    if !office.settings().notify_ready || office.in_front() {
        return;
    }
    let last = office.with(id, |s| {
        // The next message of the queue starts at once. After a stop by you, there is no news.
        let last = s.items().iter().rev().find(|item| !matches!(item.body, Body::Changes { .. }));
        let last = last.filter(|_| s.view()["status"] == serde_json::json!(Status::Idle))?;
        let name = s.desk.setup.name.clone();
        match &last.body {
            Body::Say { text } => Some((format!("{name} is ready"), text.clone(), name)),
            Body::Page { title, .. } => {
                Some((format!("{name} is ready"), format!("You have a new page: {title}"), name))
            }
            Body::Error { text } => Some((format!("{name} has a problem"), text.clone(), name)),
            Body::Limit { text } => Some((format!("{name} is at its limit"), text.clone(), name)),
            _ => None,
        }
    });
    if let Some(Some((title, text, name))) = last {
        let _ = toast::show(office, &ready_tag(id), &news(id, &name, &title, &text), Some(now() + READY_FOR));
    }
}

/// Shows an example. Returns the reason when Windows does not show it.
pub fn test(office: &Shared) -> Result<(), String> {
    toast::register(office);
    let text = "This is a test. An answer in this box goes to the general chat.";
    let name = office.settings().general_name;
    toast::show(office, "test", &news(GENERAL, &name, "Notifications work", text), Some(now() + READY_FOR))
}

fn xml(text: &str) -> String {
    let clean = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t'));
    clean.map(|c| if c == '\t' { ' ' } else { c }).fold(String::with_capacity(text.len()), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
        out
    })
}

/// Windows shows one notification at a time. A question stays for 25 seconds. The news stays for about
/// 5 seconds, so that a question does not wait long. After that, both are in the list of Windows.
fn page(id: &str, title: &str, line: &str, step: &str, actions: &str, stay: &str) -> String {
    let line = if line.is_empty() { String::new() } else { format!("<text>{}</text>", xml(line)) };
    // Windows cuts a normal text after four lines. A text in a group has no such limit.
    let step = match step {
        "" => String::new(),
        step => format!(
            r#"<group><subgroup><text hint-wrap="true" hint-style="caption">{}</text></subgroup></group>"#,
            xml(step)
        ),
    };
    format!(
        r#"<toast launch="open/{id}" duration="{stay}" useButtonStyle="true"><visual><binding template="ToastGeneric"><text>{}</text>{line}{step}</binding></visual><actions>{actions}</actions></toast>"#,
        xml(title)
    )
}

fn question(id: &str, name: &str, item: &Value) -> String {
    let title = item["title"].as_str().unwrap_or("");
    let (words, complete) = words(&item["preview"]);
    let button = |label: &str, answer: &str, style: &str| {
        format!(r#"<action content="{label}" arguments="answer/{id}/{}/{answer}"{style}/>"#, item["id"])
    };
    let no = button("No", "no", r#" hint-buttonStyle="Critical""#);
    let ask = format!("{name}: can I do this?");
    // You can only allow a step that you see completely.
    if !complete || !fits(&words) {
        let words = format!(
            "{}\n\nThis is not the full text. Read it in the office before you allow it.",
            start(&words)
        );
        let show = format!(r#"<action content="Show me" arguments="open/{id}"/>"#);
        return page(id, &ask, "", &words, &(show + &no), "long");
    }
    let always =
        if item["always"] == true { button("Allow from now on", "always", "") } else { String::new() };
    let actions = button("Allow", "yes", r#" hint-buttonStyle="Success""#) + &always + &no;
    // A short command is in the title already. The title of a longer one has only its start.
    let (title, words) = if title.ends_with(&words) {
        (title, "")
    } else if item["preview"]["type"] == "command" {
        ("Runs this command", words.as_str())
    } else {
        (title, words.as_str())
    };
    page(id, &ask, title, words, &actions, "long")
}

fn news(id: &str, name: &str, title: &str, text: &str) -> String {
    let plain: String = text.trim().chars().filter(|c| !['*', '`', '#'].contains(c)).collect();
    let actions = format!(
        r#"<input id="reply" type="text" placeHolderContent="Answer {}"/><action content="Send" arguments="reply/{id}" hint-inputId="reply"/>"#,
        xml(name)
    );
    page(id, title, &start(&plain), "", &actions, "short")
}

/// The start of a text, for when you do not need all of it.
fn start(text: &str) -> String {
    let text = text.trim();
    let start: String = text.lines().take(5).collect::<Vec<_>>().join("\n").chars().take(130).collect();
    if text.len() > start.len() { format!("{}...", start.trim_end()) } else { start }
}

/// If Windows shows all of a text. The answer is also no for letters that can be wide, that you do not
/// see, or that change the order of the text.
fn fits(text: &str) -> bool {
    let normal = |c: char| match c {
        '\n' | '\t' => true,
        '\u{ad}' => false,
        c => !c.is_control() && c < '\u{250}',
    };
    text.chars().all(normal) && text.lines().map(rows).sum::<usize>() <= LINES
}

/// The number of lines on the screen for one line of text. Windows goes to a new line between words.
fn rows(line: &str) -> usize {
    let (mut rows, mut used) = (1, 0);
    for word in line.split_inclusive(' ') {
        let size = word.chars().count();
        if used > 0 && used + size > WIDTH {
            rows += 1;
            used = 0;
        }
        rows += (size - 1) / WIDTH;
        used += (size - 1) % WIDTH + 1;
    }
    rows
}

/// What a step does, in a few words. The second value is false when a part is missing.
fn words(preview: &Value) -> (String, bool) {
    let text = |key: &str| preview[key].as_str().unwrap_or("");
    let lines = |key: &str| match text(key).lines().count() {
        1 => "1 line".to_string(),
        n => format!("{n} lines"),
    };
    let notes = preview["note"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let with_notes = |text: String| notes.fold(text, |all, note| format!("{all}\n{note}"));
    match preview["type"].as_str().unwrap_or("") {
        // A change of a file is often long. Its name and size are enough here, and a click shows the rest.
        "edit" => (
            format!(
                "{}: replaces {} with {}. Click here to read them.",
                text("path"),
                lines("old"),
                lines("new")
            ),
            true,
        ),
        "diff" => {
            let count = |sign: char| text("text").lines().filter(|line| line.starts_with(sign)).count();
            let (gone, new) = (count('-'), count('+'));
            (format!("Lines removed: {gone}. Lines added: {new}. Click here to read them."), true)
        }
        "write" => (format!("{}: {}. Click here to read the text.", text("path"), lines("text")), true),
        "changes" => {
            let mut all = true;
            let new = preview["new"].as_object().into_iter().flatten();
            let changes: Vec<String> = new
                .filter_map(|(key, value)| {
                    let old = &preview["old"][key.as_str()];
                    // For a new agent, the options that are off say nothing.
                    if old.is_null() && [Value::Bool(false), Value::from(""), Value::Null].contains(value) {
                        return None;
                    }
                    let label = match key.as_str() {
                        "engine" => "Runs on",
                        "folder" => "Project folder",
                        "access" => "Permissions",
                        "role" => "Job",
                        "thinking" => "Thinks first",
                        "connectors" => "Your MCP servers",
                        "internet" => "Uses the internet",
                        "name" => "Name",
                        "model" => "Model",
                        "notes" => "Writes notes",
                        "timer" => "Timer",
                        other => other,
                    };
                    let value = match value {
                        Value::Bool(on) => if *on { "yes" } else { "no" }.into(),
                        Value::String(text) if text == "all" => "approves everything".into(),
                        Value::String(text) => text.clone(),
                        timer if timer["on"] == true => {
                            all = false;
                            "on".into()
                        }
                        _ if old.is_null() => return None,
                        _ => "off".into(),
                    };
                    Some(format!("{label}: {value}"))
                })
                .collect();
            (with_notes(changes.join("\n")), all)
        }
        _ => (with_notes(text("text").trim().to_string()), true),
    }
}

/// Does what you chose in a notification.
fn act(office: &Shared, arguments: &str, reply: &str) {
    let words: Vec<&str> = arguments.split('/').collect();
    match words[..] {
        ["answer", id, item, answer] => {
            let answer = match answer {
                "yes" => Answer::Yes,
                "always" => Answer::Always,
                _ => Answer::No,
            };
            // A question that is closed already needs no message.
            let _ = item.parse().map(|item| office.answer(id, item, answer));
        }
        ["reply", id] if !reply.trim().is_empty() => {
            if office.send(id, reply.trim(), None).is_err() {
                open(office, id);
            }
        }
        [_, id] => open(office, id),
        _ => {}
    }
}

/// Brings the window of the office to the front, or opens one.
fn open(office: &Shared, id: &str) {
    if toast::raise(&office.settings().office_name) {
        office.show_page(id);
    } else {
        crate::open_window(office.port, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ask(title: &str, preview: Value) -> String {
        question("d1", "Sam <3", &json!({"id": 7, "title": title, "preview": preview, "always": true}))
    }

    #[test]
    fn a_question_has_buttons_for_each_answer() {
        let text = ask("Runs cargo test", json!({"type": "command", "text": "cargo test"}));
        assert!(
            text.contains("<text>Sam &lt;3: can I do this?</text><text>Runs cargo test</text></binding>")
        );
        for answer in ["yes", "always", "no"] {
            assert!(text.contains(&format!(r#"arguments="answer/d1/7/{answer}""#)));
        }
        let text = ask("Edits a.js", json!({"type": "edit", "path": "a.js", "old": "a", "new": "b\nc"}));
        assert!(text.contains("a.js: replaces 1 line with 2 lines") && text.contains("/yes"));
    }

    #[test]
    fn you_can_not_allow_a_step_that_you_see_in_part() {
        let long = format!("echo {}; del *", "x".repeat(LINES * WIDTH));
        let many = "a\n".repeat(LINES + 1);
        // Each word is wide, so each line has one of them.
        let words = "WWWWWWWWWWWWWW ".repeat(LINES + 1);
        // This letter turns the order of the text around.
        let turned = "echo \u{202e}* led".to_string();
        for text in [long, many, words, turned] {
            let text = ask("Runs echo", json!({"type": "command", "text": text}));
            assert!(!text.contains("/yes") && !text.contains("/always"));
            assert!(text.contains("open/d1") && text.contains("/no"));
        }
        let timer =
            json!({"type": "changes", "old": {"timer": {"on": false}}, "new": {"timer": {"on": true}}});
        assert!(!ask("Changes Sam", timer).contains("/yes"));
    }

    #[test]
    fn a_longer_command_is_complete_in_the_notification() {
        let command = "cd \"C:/Program Files/shop\" && npm run build && npm run test -- --all && echo ready";
        let text = ask("Runs cd \"C:/Program Files/sh...", json!({"type": "command", "text": command}));
        assert!(text.contains("<text>Runs this command</text>") && text.contains(&xml(command)));
        assert!(text.contains("/yes") && !text.contains("sh..."));
        assert_eq!(
            [rows(""), rows("ab cd"), rows(&"x".repeat(WIDTH + 1)), rows(&"ab ".repeat(10))],
            [1, 1, 2, 2]
        );
    }

    #[test]
    fn a_change_of_an_agent_shows_its_new_settings_and_the_warning() {
        let new =
            json!({"name": "Noor", "access": "all", "notes": false, "role": "", "timer": {"on": false}});
        let (text, complete) =
            words(&json!({"type": "changes", "old": null, "new": new, "note": ["Take care.", null]}));
        assert!(complete);
        assert_eq!(text, "Permissions: approves everything\nName: Noor\nTake care.");
    }

    #[tokio::test]
    async fn a_button_answers_the_question_and_a_reply_goes_to_the_agent() {
        let home = std::env::temp_dir().join(format!("office-test-{}", crate::office::random_id()));
        let office = crate::office::Office::open(home.clone(), 0).unwrap();
        office.with(GENERAL, |s| s.begin_if_idle());
        let wait = office.ask_you(GENERAL, "Runs x".into(), json!({}), false, None);
        let click = async {
            tokio::task::yield_now().await;
            let item = office.with(GENERAL, |s| s.items().last().unwrap().id).unwrap();
            act(&office, &format!("answer/{GENERAL}/{item}/yes"), "");
            // The second click comes too late, and does nothing.
            act(&office, &format!("answer/{GENERAL}/{item}/no"), "");
        };
        assert_eq!(tokio::join!(wait, click).0, Answer::Yes);
        act(&office, &format!("reply/{GENERAL}"), " Thank you ");
        let last =
            office.with(GENERAL, |s| serde_json::to_value(s.items().last().unwrap()).unwrap()).unwrap();
        assert_eq!((&last["text"], &last["delivery"]), (&json!("Thank you"), &json!("queued")));
        std::fs::remove_dir_all(home).unwrap();
    }
}
