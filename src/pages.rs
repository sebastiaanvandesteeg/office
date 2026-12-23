//! Pages that agents make for you, such as two versions of a design, an animation or a form.
//!
//! The agent decides when a page helps, and writes all of it. The office only adds its colors and fonts, and the
//! pictures of the project. See page.md for what the agents read, and web/page.css and web/page.js.
//!
//! A page can contain text and scripts from the internet. So it runs in a closed frame: it can't reach the
//! office, other pages or the internet. The rules are in `RULES`, and the window sets the other half with
//! `frames` and the `sandbox` of its frames.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::added;
use crate::desk::{Access, Body, cut};
use crate::embed::{self, Place};
use crate::office::{Office, random_id};

pub const TOOL: &str = "show_page";
/// The name of the tool in Claude Code.
pub const CLAUDE_TOOL: &str = "mcp__office__show_page";
const MAX: usize = 400_000;
/// An HTML file of the project, with its styles and scripts.
const MAX_FILE: usize = 4 << 20;

/// What a page can use: only what is in the page itself.
const RULES: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data: blob:; \
                     font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'";

/// A file of the window.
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
    /// The address of each picture in the page, with the picture itself.
    #[serde(default)]
    pictures: BTreeMap<String, String>,
    /// This is a file of the project. It gets no style of the office.
    #[serde(default)]
    file: bool,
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
pub fn about() -> &'static str {
    include_str!("page.md").trim()
}

pub fn input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "description": "A few words that say what it is"},
            "html": {"type": "string", "description": "What the user sees, as HTML"},
            "file": {"type": "string", "description": "The path of an HTML file or a picture of the project, in place of html"},
        },
        "required": ["title"],
    })
}

/// Keeps the page and puts it in the conversation.
pub fn show(office: &Office, id: &str, input: &Value) -> Result<String, String> {
    let setup = office.with(id, |s| s.desk.setup.clone()).ok_or(crate::office::NO_DESK)?;
    let text = |name: &str| input[name].as_str().map(str::trim).filter(|text| !text.is_empty());
    let project = PathBuf::from(&setup.folder);
    let mut place = Place {
        folders: vec![project.clone(), added::folder(&office.home, id)],
        base: project,
        anywhere: setup.access == Access::All && !setup.lead,
    };
    let (html, file) = match (text("html"), text("file")) {
        (Some(html), _) if html.len() > MAX => return Err("The page is too large. Make it shorter.".into()),
        (Some(html), _) => (html.to_string(), false),
        (None, Some(file)) => {
            let path = place.find(file).ok_or(format!("There is no file {file} in the project."))?;
            let html = std::fs::read(&path).map_err(|e| format!("Can't read {file}: {e}"))?;
            if embed::kind_of(&path, &html).is_some() {
                (format!("<img src=\"{}\" alt=\"\">", escape(file)), false)
            } else if !path
                .extension()
                .is_some_and(|end| end.to_string_lossy().to_lowercase().starts_with("htm"))
            {
                return Err(format!("{file} is not an HTML file and not a picture."));
            } else {
                place.base = path.parent().unwrap_or(&place.base).to_path_buf();
                let html = embed::one_file(&String::from_utf8_lossy(&html), &place);
                if html.len() > MAX_FILE {
                    return Err(format!("{file} is too large to show."));
                }
                (html, true)
            }
        }
        _ => return Err("Give the html, or the path of a file.".into()),
    };
    let pictures = embed::pictures(&html, &place)?;
    let title = cut(&text("title").unwrap_or("Page").split_whitespace().collect::<Vec<_>>().join(" "), 120);
    let page = random_id();
    let to = path(&office.home, &page).ok_or("Can't make the page.")?;
    let text = json!(Page { title: title.clone(), html, pictures, file }).to_string();
    let made = std::fs::create_dir_all(office.home.join("pages")).and_then(|()| std::fs::write(to, text));
    made.map_err(|e| format!("Can't write the page: {e}"))?;
    office.with(id, |s| s.push(Body::Page { title, page }));
    Ok("The user sees it now in the conversation, above your next text. Do not repeat in text what it shows."
        .into())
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
    let Some(page) = read(home, page) else { return "[the page is gone]".into() };
    let words = crate::web::words_of(&page.html).filter(|words| !words.trim().is_empty());
    words.unwrap_or_else(|| "[only something to look at, without text]".into())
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
        // A "<" in the pictures can't end the script.
        let pictures = json!(self.pictures).to_string().replace('<', "\\u003c");
        let script =
            web!("page.js").replace("const PICTURES = {};", &format!("const PICTURES = {pictures};"));
        // A file of the project looks the same as in a browser, so it is on white paper.
        let style = if self.file {
            "<meta name=\"color-scheme\" content=\"light\">".to_string()
        } else {
            // Only the colors and fonts at the top of style.css. The other rules are for the window.
            let colors = web!("style.css");
            let colors = colors.split("\n* {").next().unwrap_or("");
            format!(
                "<style>@layer office {{\n{colors}\n{css}\n}}</style>\n\
                 <style>@layer office {{\n{custom}\n}}</style>",
                css = web!("page.css"),
                custom = custom_css.replace("</", "<\\/"),
            )
        };
        format!(
            "<!doctype html>\n<html lang=\"en\" data-theme=\"{theme}\"{saved} style=\"{colors}\">\n\
             <head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\n\
             <title>{title}</title>\n<script>{script}</script>\n{style}</head>\n\
             <body>\n{html}\n</body></html>\n",
            saved = if light.save { " data-saved" } else { "" },
            title = escape(&self.title),
            html = embed::in_styles(&self.html, &self.pictures),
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
             open(data.url, '_blank', 'noopener');\n\
             if (data?.page === 'answer') alert('You can only send an answer in the office.');\n\
             }});</script></body></html>\n",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str) -> Page {
        let pictures = [("egg.png".to_string(), "data:image/png;base64,AAAA".to_string())].into();
        Page { title: "Eggs & \"more\"".into(), html: html.into(), pictures, file: false }
    }

    #[test]
    fn the_skill_is_short_enough_for_claude_code() {
        let about = about();
        // Claude Code cuts the description of a tool after 2048 characters.
        assert!(about.chars().count() <= 2048, "{}", about.chars().count());
    }

    #[test]
    fn a_page_has_only_what_the_agent_made() {
        let own = "<style>p { background: url(egg.png) }</style><p>Eggs</p>";
        let html = page(own).to_html(&Light::default(), ":root { --main: red }</style>");
        let body = html.split_once("<body>\n").unwrap().1.split_once("\n</body>").unwrap().0;
        assert_eq!(body, own.replace("egg.png", "data:image/png;base64,AAAA"));
        assert!(
            html.contains("Eggs &amp; &quot;more&quot;") && html.contains("const PICTURES = {\"egg.png\":")
        );
        assert!(
            html.contains("--block-1") && html.contains("data-theme=\"dark\"") && !html.contains("#rail")
        );
        // Your own style is in the page too, and it can't end the style element.
        assert!(html.contains("--main: red }<\\/style>"));
        let file = Page { file: true, ..page(own) }.to_html(&Light::default(), "p { color: red }");
        assert!(
            !file.contains("@layer") && !file.contains("color: red") && file.contains("content=\"light\"")
        );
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

        // An older page has other fields, and it still opens.
        let old = r#"{"title": "Old", "html": "<canvas></canvas>", "look": {"shirt": "red"}}"#;
        std::fs::write(home.join("pages/old.json"), old).unwrap();
        assert!(words(&home, "old").contains("without text") && words(&home, "gone").contains("gone"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn an_agent_can_show_a_file_of_its_project() {
        let home = std::env::temp_dir().join(format!("office-test-{}", random_id()));
        let office = Office::open(home.clone(), 0).unwrap();
        let (project, other) = (home.join("shop"), home.join("other"));
        for folder in [&project, &other] {
            std::fs::create_dir_all(folder.join("site")).unwrap();
            std::fs::write(folder.join("site/index.html"), "<link rel=stylesheet href=a.css><p>Eggs</p>")
                .unwrap();
            std::fs::write(folder.join("site/a.css"), "p { color: red }").unwrap();
        }
        let agent = |access: &str| {
            let setup = json!({"name": access, "model": "x", "folder": project, "access": access});
            office.add_desk(serde_json::from_value(setup).unwrap()).unwrap()
        };
        let last = |id: &str| {
            let Some(Body::Page { page, .. }) = office.with(id, |s| s.items().last().unwrap().body.clone())
            else {
                panic!("no page")
            };
            read(&home, &page).unwrap()
        };
        let careful = agent("ask");
        show(&office, &careful, &json!({"title": "Site", "file": "site/index.html"})).unwrap();
        let page = last(&careful);
        assert!(page.file && page.html == "<style>p { color: red }</style><p>Eggs</p>", "{}", page.html);
        // Only an agent that can do everything can show a file of another folder.
        let input = json!({"title": "Site", "file": other.join("site/index.html")});
        assert!(show(&office, &careful, &input).is_err());
        let free = agent("all");
        show(&office, &free, &input).unwrap();
        assert!(last(&free).file);
        assert!(show(&office, &free, &json!({"title": "Nothing"})).is_err());
        // A picture is good too, and another file is not.
        std::fs::write(project.join("a&b.png"), b"\x89PNG").unwrap();
        show(&office, &careful, &json!({"title": "Logo", "file": "a&b.png"})).unwrap();
        let page = last(&careful);
        assert!(!page.file && page.pictures.contains_key("a&b.png"), "{}", page.html);
        assert!(show(&office, &careful, &json!({"title": "Style", "file": "site/a.css"})).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }
}
