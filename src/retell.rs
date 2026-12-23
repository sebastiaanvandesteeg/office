//! The earlier conversation in words, for another model that goes on with it.
//!
//! Each engine remembers a conversation in its own way, and it can't read the memory of another one. So the
//! new model gets the conversation that you see, with your first message to it.

use std::path::Path;

use crate::desk::{Answer, Body, Changed, Delivery, Desk, Engine, Item, Task, Undo, cut};
use crate::{added, ollama, pages};

/// The longest text for the engines with a large window, in characters.
const ROOM: usize = 60_000;
/// The longest part of a page.
const PAGE: usize = 6000;

/// All that is necessary to tell the conversation.
pub struct Story {
    items: Vec<Item>,
    tasks: Vec<Task>,
    room: usize,
}

struct Part {
    text: String,
    /// The new model can do without this one.
    step: bool,
}

/// The conversation, if the model does not know it yet. A model that did something has it already.
pub fn story(desk: &Desk, items: &[Item]) -> Option<Story> {
    let start = desk.took_over?;
    let works = |item: &Item| {
        let own = matches!(
            item.body,
            Body::Say { .. } | Body::Think { .. } | Body::Tool { .. } | Body::Page { .. } | Body::Ask { .. }
        );
        own && item.id > start
    };
    if items.iter().any(works) {
        return None;
    }
    // The last message that you sent is the one that the model gets now.
    let sent = |item: &Item| matches!(item.body, Body::User { delivery: Delivery::Sent, .. });
    let now = items.iter().rposition(sent);
    let items = items.iter().enumerate().filter(|(at, _)| Some(*at) != now).map(|(_, item)| item.clone());
    let room = match desk.setup.engine {
        // The other part of the window is for the new work.
        Engine::Ollama => ollama::room(desk.setup.context) / 3,
        _ => ROOM,
    };
    Some(Story { items: items.collect(), tasks: desk.tasks.clone(), room })
}

impl Story {
    /// The text for the model. None when there is nothing to tell.
    pub fn tell(self, home: &Path) -> Option<String> {
        let parts = self.items.iter().filter_map(|item| part(home, &item.body, self.room / 3)).collect();
        let (parts, complete) = fit(parts, self.room);
        if parts.is_empty() {
            return None;
        }
        let mut text = String::from(
            "(Another model did your work until now, and you go on with it. Below is the conversation until now. \
             \"User\" is me, and \"Agent\" is you. Do not answer it. The files can be different now, so read a \
             file before you change it.)\n\n<conversation>\n",
        );
        if !complete {
            text.push_str("[Some older parts are not here, because the conversation is long.]\n\n");
        }
        text.push_str(&parts.join("\n\n"));
        text.push_str("\n</conversation>");
        let open: Vec<String> = self.tasks.iter().filter(|t| t.state != "done").map(line_of).collect();
        if !open.is_empty() {
            text.push_str("\n\nMy task list. Do a task from it only when I ask for it:\n");
            text.push_str(&cut(&open.join("\n"), self.room / 6));
        }
        Some(text)
    }
}

fn line_of(task: &Task) -> String {
    format!("- {}{}", task.text, if task.state == "doing" { " (started)" } else { "" })
}

/// One entry of the conversation in words. Thoughts and small messages of the office are not necessary.
fn part(home: &Path, body: &Body, longest: usize) -> Option<Part> {
    let words = |text: String| Some(Part { text: cut(&text, longest), step: false });
    let step = |text: String| Some(Part { text: cut(&text, longest), step: true });
    match body {
        Body::User { text, delivery: Delivery::Sent, from: Some(from), .. } if from != "You" => {
            words(format!("User gives a note from {from}:\n{text}"))
        }
        Body::User { text, delivery: Delivery::Sent, files, .. } => {
            words(format!("User:\n{text}{}", added::earlier(files)))
        }
        Body::Say { text } => words(format!("Agent:\n{text}")),
        Body::Page { title, page } => {
            words(format!("Agent shows a page, \"{title}\":\n{}", cut(&pages::words(home, page), PAGE)))
        }
        Body::Tool { title, ok, .. } => {
            let failed = if *ok == Some(false) { " (failed)" } else { "" };
            step(format!("Step of the agent: {title}{failed}"))
        }
        Body::Ask { title, answer: Some(Answer::No), .. } => words(format!("User did not allow: {title}")),
        Body::Changes { files, count, state: Undo::Undone, .. } => {
            words(format!("User put back the files of this task: {}", names(files, *count)))
        }
        Body::Changes { files, count, .. } => step(format!("Changed files: {}", names(files, *count))),
        Body::Info { text } if text == "Stopped." => words("User stopped the work here.".into()),
        Body::Error { text } | Body::Limit { text } => {
            words(format!("The work stopped here with an error: {}", cut(text, 300)))
        }
        _ => None,
    }
}

fn names(files: &[Changed], count: usize) -> String {
    let mut list = files.iter().map(|f| format!("{} ({})", f.path, f.kind)).collect::<Vec<_>>().join(", ");
    if count > files.len() {
        list.push_str(&format!(" and {} more", count - files.len()));
    }
    list
}

/// Leaves out the oldest steps first, and after that the oldest words. Also tells if all parts are there.
fn fit(mut parts: Vec<Part>, room: usize) -> (Vec<String>, bool) {
    let size = |part: &Part| part.text.chars().count() + 2;
    let mut total: usize = parts.iter().map(size).sum();
    let all = parts.len();
    for only_steps in [true, false] {
        parts.retain(|part| {
            let out = total > room && (part.step || !only_steps);
            if out {
                total -= size(part);
            }
            !out
        });
    }
    let complete = parts.len() == all;
    (parts.into_iter().map(|part| part.text).collect(), complete)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::desk::{Origin, Setup};

    fn talk(bodies: Vec<Body>) -> Vec<Item> {
        bodies.into_iter().zip(1..).map(|(body, id)| Item { id, at: 0, body }).collect()
    }

    fn user(text: &str) -> Body {
        let (delivery, origin) = (Delivery::Sent, Origin::Direct);
        Body::User { text: text.into(), delivery, from: None, origin, files: Vec::new() }
    }

    fn say(text: &str) -> Body {
        Body::Say { text: text.into() }
    }

    fn switch() -> Body {
        Body::Switch { engine: Engine::OpenAi, model: "auto".into(), text: "From here".into() }
    }

    fn step(title: &str, ok: bool) -> Body {
        Body::Tool {
            call: String::new(),
            title: title.into(),
            preview: Value::Null,
            output: None,
            ok: Some(ok),
        }
    }

    fn desk(took_over: Option<u64>, engine: Engine) -> Desk {
        Desk { took_over, setup: Setup { engine, context: 4096, ..Setup::default() }, ..Desk::default() }
    }

    #[test]
    fn a_new_model_gets_the_conversation_without_your_last_message() {
        let mut desk = desk(Some(6), Engine::Claude);
        desk.tasks = vec![
            Task { id: "1".into(), text: "Ship it".into(), state: "doing".into() },
            Task { id: "2".into(), text: "Old work".into(), state: "done".into() },
        ];
        let mut items = talk(vec![
            user("Make the cart faster"),
            Body::Think { text: "Hmm".into() },
            step("Edits src/cart.rs", true),
            say("The cart is faster."),
            Body::Limit { text: "No more messages".into() },
            switch(),
            user("And the tests?"),
        ]);
        let text = story(&desk, &items).unwrap().tell(Path::new("")).unwrap();
        let places = [
            "User:\nMake the cart faster",
            "Step of the agent: Edits src/cart.rs",
            "Agent:\nThe cart",
            "error: No more",
        ]
        .map(|words| text.find(words).unwrap_or_else(|| panic!("{words} is not in {text}")));
        assert!(places.is_sorted());
        assert!(text.ends_with("- Ship it (started)"), "{text}");
        for absent in ["Hmm", "From here", "And the tests?", "Old work", "older parts"] {
            assert!(!text.contains(absent), "{absent}");
        }

        // An error is no work, so the next message tells it again. After an answer, the model knows it.
        items.push(Item { id: 8, at: 0, body: Body::Error { text: "No login".into() } });
        items.push(Item { id: 9, at: 0, body: user("Again") });
        assert!(story(&desk, &items).unwrap().tell(Path::new("")).unwrap().contains("And the tests?"));
        items.push(Item { id: 10, at: 0, body: say("Yes.") });
        assert!(story(&desk, &items).is_none());
        desk.took_over = None;
        assert!(story(&desk, &items[..7]).is_none());
    }

    #[test]
    fn a_long_conversation_loses_its_oldest_steps_and_words_first() {
        let desk = desk(Some(1000), Engine::Ollama);
        let mut bodies = vec![user("first wish"), step("Reads old.rs", true)];
        bodies.extend((0..40).flat_map(|n| [user(&format!("wish {n} {}", "x".repeat(90))), say("done")]));
        bodies.extend([step("Runs the tests", false), say("The newest answer"), user("now")]);
        let text = story(&desk, &talk(bodies)).unwrap().tell(Path::new("")).unwrap();
        assert!(text.contains("Some older parts are not here"));
        assert!(!text.contains("first wish") && !text.contains("old.rs"));
        assert!(text.contains("wish 39") && text.contains("The newest answer"));
        assert!(text.chars().count() < ollama::room(4096) / 3 + 700, "{}", text.chars().count());
    }

    #[test]
    fn there_is_nothing_to_tell_before_the_first_message() {
        let items = talk(vec![switch(), user("Hi")]);
        assert!(story(&desk(Some(1), Engine::OpenAi), &items).unwrap().tell(Path::new("")).is_none());
    }
}
