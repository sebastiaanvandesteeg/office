//! Pages that agents make for you, in the pixel art style of the office.
//!
//! An agent writes simple HTML, and the office adds the style and the pictures. See page.md for what the
//! agents read, and web/page.css and web/page.js for the kit.
//!
//! A page can contain text and scripts from the internet. So it runs in a closed frame: it can't reach the
//! office, other pages or the internet. The rules are in `RULES`, and the window sets the other half with
//! `frames` and the `sandbox` of its frames.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::desk::{Body, cut};
use crate::office::{Office, random_id};

pub const TOOL: &str = "show_page";
/// The name of the tool in Claude Code.
pub const CLAUDE_TOOL: &str = "mcp__office__show_page";
const MAX: usize = 400_000;

/// What a page can use: only what is in the page itself.
const RULES: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data: blob:; \
                     font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'";

/// A file of the kit.
macro_rules! web {
    ($name:literal) => {{
        // A debug build reads the file again each time, so you only reload the window.
        #[cfg(debug_assertions)]
        let text =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/web/", $name)).unwrap_or_default();
        #[cfg(not(debug_assertions))]
        let text = include_str!(concat!("../web/", $name)).to_string();
        text
    }};
}

/// A page in the folder `pages` of the office.
#[derive(Serialize, Deserialize)]
pub struct Page {
    title: String,
    html: String,
    /// The agent that made the page. It stands in the picture at the top.
    look: Value,
}

/// How the window looks now.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Light {
    theme: String,
    accent: String,
    on: String,
    /// Makes a file that also works without the office.
    pub save: bool,
}

/// The skill: what the agents read about pages.
pub fn about() -> String {
    // The names come from the kit, so this list is always complete.
    let kit = include_str!("../web/pictures.js");
    let list = kit
        .split_once("const PICTURES = {")
        .and_then(|(_, rest)| rest.split_once("\n};"))
        .map_or("", |p| p.0);
    let names: Vec<&str> =
        list.lines().filter_map(|line| line.trim().split_once(": [").map(|p| p.0)).collect();
    include_str!("page.md").replace("PICTURES", &names.join(" ")).trim().to_string()
}

pub fn input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "description": "A short title"},
            "html": {"type": "string", "description": "The content as HTML"},
        },
        "required": ["title", "html"],
    })
}

/// Keeps the page and puts it in the conversation.
pub fn show(office: &Office, id: &str, input: &Value) -> Result<String, String> {
    let html = input["html"].as_str().map(str::trim).filter(|h| !h.is_empty()).ok_or("The html is empty.")?;
    if html.len() > MAX {
        return Err("The page is too large. Make it shorter.".into());
    }
    let title = input["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Page");
    let title = cut(&title.split_whitespace().collect::<Vec<_>>().join(" "), 120);
    let look = office.with(id, |s| json!(s.desk.setup.look)).ok_or(crate::office::NO_DESK)?;
    let page = random_id();
    let file = path(&office.home, &page).ok_or("Can't make the page.")?;
    let text = json!(Page { title: title.clone(), html: html.into(), look }).to_string();
    let made = std::fs::create_dir_all(office.home.join("pages")).and_then(|()| std::fs::write(file, text));
    made.map_err(|e| format!("Can't write the page: {e}"))?;
    office.with(id, |s| s.push(Body::Page { title, page }));
    Ok("The user sees the page now. Write one short sentence, and do not repeat the content.".into())
}

fn path(home: &Path, page: &str) -> Option<PathBuf> {
    let good = !page.is_empty() && page.chars().all(|c| c.is_ascii_alphanumeric());
    good.then(|| home.join("pages").join(format!("{page}.json")))
}

pub fn read(home: &Path, page: &str) -> Option<Page> {
    serde_json::from_str(&std::fs::read_to_string(path(home, page)?).ok()?).ok()
}

/// The words of a page, for the general chat.
pub fn words(home: &Path, page: &str) -> String {
    let words = read(home, page).and_then(|page| crate::web::words_of(&page.html));
    words.unwrap_or_else(|| "[the page is gone]".into())
}

/// The window can only show pages in its frames. So a page can't take you, or your data, to another site.
pub fn frames(port: u16) -> String {
    format!("frame-src http://127.0.0.1:{port}/api/pages/ http://localhost:{port}/api/pages/")
}

/// The header for a page. The sandbox also works when you open the address of a page yourself.
pub fn rules() -> String {
    format!("{RULES}; frame-ancestors 'self'; webrtc 'block'; sandbox allow-scripts allow-forms")
}

impl Page {
    pub fn to_html(&self, light: &Light, custom_css: &str) -> String {
        let page = self.inner(light, custom_css);
        if light.save { self.alone(&page) } else { page }
    }

    fn inner(&self, light: &Light, custom_css: &str) -> String {
        let theme = match light.theme.as_str() {
            theme @ ("light" | "midnight") => theme,
            _ => "dark",
        };
        let colors: String = [("--accent", &light.accent), ("--on-accent", &light.on)]
            .iter()
            .filter(|(_, color)| is_color(color))
            .map(|(name, color)| format!("{name}:{color};"))
            .collect();
        // Only the colors and fonts at the top of style.css. The other rules are for the window.
        let style = web!("style.css");
        let style = style.split("\n* {").next().unwrap_or("");
        let scripts = [web!("people.js"), web!("worlds.js"), web!("pictures.js"), web!("page.js")];
        let scripts = scripts.map(|text| one_file(&text));
        format!(
            "<!doctype html>\n<html lang=\"en\" data-theme=\"{theme}\" data-look=\"{look}\" style=\"{colors}\">\n\
             <head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\n\
             <title>{title}</title>\n\
             <script>window.pageProblems = []; addEventListener('error', (event) => {{ if (event.message) \
             window.pageProblems.push(event.message); }});</script>\n\
             <style>{style}\n{css}\n{custom}</style>\n<script type=\"module\">{scripts}</script></head>\n\
             <body><main>{html}</main></body></html>\n",
            look = escape(&self.look.to_string()),
            title = escape(&self.title),
            css = web!("page.css"),
            custom = custom_css.replace("</", "<\\/"),
            scripts = scripts.join("\n"),
            html = self.html,
        )
    }

    /// A file that you can keep or send. The page stays in a closed frame, also without the office.
    fn alone(&self, page: &str) -> String {
        format!(
            "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width\">\n\
             <meta http-equiv=\"Content-Security-Policy\" content=\"{RULES}; frame-src 'none'\">\n\
             <title>{title}</title>\n\
             <style>html, body {{ height: 100%; margin: 0; }} iframe {{ display: block; width: 100%; height: 100%; \
             border: 0; }}</style></head>\n\
             <body><iframe title=\"{title}\" sandbox=\"allow-scripts allow-forms\" srcdoc=\"{page}\"></iframe>\n\
             <script>addEventListener('message', ({{ data }}) => {{\n\
             if (data?.page === 'link' && /^https?:/.test(data.url) && confirm(`Open ${{data.url}}?`)) \
             open(data.url, '_blank', 'noopener');\n}});</script></body></html>\n",
            title = escape(&self.title),
            page = escape(page),
        )
    }
}

fn is_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The scripts are modules of the window. In a page they are one script, so the imports go.
fn one_file(text: &str) -> String {
    let lines = text.lines().filter(|line| !line.starts_with("import "));
    lines.map(|line| line.strip_prefix("export ").unwrap_or(line)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str) -> Page {
        Page { title: "Eggs & \"more\"".into(), html: html.into(), look: json!({"shirt": "#0c467f"}) }
    }

    #[test]
    fn the_skill_is_short_enough_for_claude_code() {
        let about = about();
        assert!(about.contains(" sun cloud rain ") && !about.contains("PICTURES"), "{about}");
        // Claude Code cuts the description of a tool after 2048 characters.
        assert!(about.chars().count() <= 2048, "{}", about.chars().count());
    }

    #[test]
    fn a_page_is_one_file_without_imports() {
        let html = page("<h1>Eggs</h1>").to_html(&Light::default(), "");
        assert!(html.contains("<main><h1>Eggs</h1></main>") && html.contains("Eggs &amp; &quot;more&quot;"));
        assert!(!html.contains("\nimport ") && !html.contains("\nexport ") && !html.contains("#rail"));
        assert!(html.contains("--block-1") && html.contains("data-theme=\"dark\""));
    }

    #[test]
    fn only_real_colors_and_themes_get_in() {
        let light = Light {
            theme: "light\"><script>".into(),
            accent: "red;x".into(),
            on: "#ffffff".into(),
            save: false,
        };
        let html = page("").to_html(&light, "");
        assert!(html.contains("data-theme=\"dark\"") && html.contains("style=\"--on-accent:#ffffff;\""));
    }

    #[test]
    fn a_saved_page_stays_in_its_frame() {
        let html =
            page("</main><script>\"a\"</script>").to_html(&Light { save: true, ..Light::default() }, "");
        assert_eq!(html.matches("<iframe").count(), 1);
        let frame = html.split_once("srcdoc=\"").unwrap().1.split_once('"').unwrap().0;
        assert!(frame.contains("&lt;script&gt;&quot;a&quot;") && !frame.contains('<'));
    }

    #[test]
    fn a_page_goes_in_the_conversation() {
        let home = std::env::temp_dir().join(format!("office-test-{}", random_id()));
        let office = Office::open(home.clone(), 0).unwrap();
        let id = crate::office::GENERAL;
        assert!(show(&office, id, &json!({"title": "A", "html": " "})).is_err());
        show(&office, id, &json!({"title": " Two\n eggs ", "html": "<h1>Eggs</h1><p>Two <b>eggs</b>.</p>"}))
            .unwrap();
        let last = office.with(id, |s| s.items().last().unwrap().body.clone()).unwrap();
        let Body::Page { title, page } = last else { panic!("{last:?}") };
        assert_eq!(title, "Two eggs");
        assert!(words(&home, &page).contains("Two eggs."), "{}", words(&home, &page));
        for wrong in ["", "../office", "a/b", "a.b"] {
            assert!(read(&home, wrong).is_none(), "{wrong}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }
}
