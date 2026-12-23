//! The files that a page shows, such as a picture of the project.
//!
//! A page runs in a closed frame and can't read a file itself. So the office puts a copy in the page when the
//! agent makes it, and the page stays the same when the file changes later.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::hosts::decode;
use crate::tools::in_project;

const ENDS: [&str; 8] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".bmp"];
/// All pictures of a page together.
const MAX: usize = 20 << 20;

/// Where a page can get its files.
pub struct Place {
    /// The folder of a relative path.
    pub base: PathBuf,
    /// The agent can read these folders without a question.
    pub folders: Vec<PathBuf>,
    /// The agent can do everything, so it can read each folder.
    pub anywhere: bool,
}

impl Place {
    /// The file for an address in a page.
    pub fn find(&self, address: &str) -> Option<PathBuf> {
        let address = address.trim().trim_start_matches("file:///");
        // A path of another computer would make Windows sign in there.
        if address.starts_with("//") || address.starts_with("\\\\") {
            return None;
        }
        let from_root = address.trim_start_matches('/');
        [address, &decode(address), from_root].iter().find_map(|path| {
            let path = self.base.join(path);
            let path = if self.anywhere {
                path
            } else {
                let full = path.to_string_lossy();
                self.folders.iter().find_map(|folder| in_project(folder, &full).ok())?
            };
            path.is_file().then_some(path)
        })
    }
}

/// The pictures of a page: the address in the page, and the picture as a data address.
pub fn pictures(html: &str, place: &Place) -> Result<BTreeMap<String, String>, String> {
    let mut found = BTreeMap::new();
    let mut size = 0;
    for address in addresses(html) {
        let address = plain(address);
        let Some(path) = place.find(&address) else { continue };
        let Some((kind, bytes)) = std::fs::read(&path).ok().and_then(|b| Some((kind_of(&path, &b)?, b)))
        else {
            continue;
        };
        size += bytes.len();
        if size > MAX {
            let most = MAX >> 20;
            return Err(format!("The pictures are larger than {most} MB together. Use smaller copies."));
        }
        found.insert(address, format!("data:{kind};base64,{}", STANDARD.encode(bytes)));
    }
    // A page without its picture has no use, so the agent hears it before the user sees the page.
    for source in sources(html) {
        let start = source.trim_start().to_lowercase();
        if start.starts_with("http:") || start.starts_with("https:") || start.starts_with("//") {
            return Err(format!(
                "The user does not see the page yet. It has no internet, so it can't show {source}. Save that \
                 picture in the project first if you can, or leave it out."
            ));
        }
        let is_file = !start.contains("${") && ENDS.iter().any(|end| start.ends_with(end));
        if is_file && !found.contains_key(&plain(source)) {
            return Err(format!(
                "The user does not see the page yet. There is no picture {source} in the project. Correct the \
                 path, or leave it out."
            ));
        }
    }
    Ok(found)
}

/// Puts the pictures in the styles. The script of the page does the elements. See page.js.
pub fn in_styles(html: &str, pictures: &BTreeMap<String, String>) -> String {
    let mut html = html.to_string();
    for (address, data) in pictures {
        for quote in ["", "\"", "'", "&quot;"] {
            html =
                html.replace(&format!("url({quote}{address}{quote})"), &format!("url({quote}{data}{quote})"));
        }
    }
    html
}

/// Puts the styles and the scripts of an HTML file in the file itself.
pub fn one_file(html: &str, place: &Place) -> String {
    let read = |tag: &str, name: &str| {
        let path = place.find(&plain(attribute(tag, name)?))?;
        std::fs::read_to_string(path).ok()
    };
    let html = swap(html, "<link", ">", |tag| {
        let css = tag.to_lowercase().contains("stylesheet").then(|| read(tag, "href")).flatten()?;
        Some(format!("<style>{}</style>", css.replace("</", "<\\/")))
    });
    let mut last = String::new();
    let mut html = swap(&html, "<script", "</script>", |tag| {
        let script = read(tag, "src")?.replace("</script", "<\\/script");
        let small = tag.to_lowercase();
        if small.contains("module") {
            return Some(format!("<script type=\"module\">{script}</script>"));
        }
        let script = format!("<script>{script}</script>");
        // Such a script waits until the page is complete.
        if small.contains("defer") {
            last.push_str(&script);
            return Some(String::new());
        }
        Some(script)
    });
    html.push_str(&last);
    html
}

/// Changes each part between these marks. "make" gets the tag at its start, and gives nothing to keep the part.
fn swap(html: &str, open: &str, close: &str, mut make: impl FnMut(&str) -> Option<String>) -> String {
    let small = html.to_ascii_lowercase();
    let (mut out, mut at) = (String::new(), 0);
    while let Some(start) = small[at..].find(open).map(|n| at + n) {
        let Some(tag) = small[start..].find('>').map(|n| start + n + 1) else { break };
        let Some(end) = small[start..].find(close).map(|n| start + n + close.len()) else { break };
        out.push_str(&html[at..start]);
        out.push_str(&make(&html[start..tag]).unwrap_or_else(|| html[start..end].to_string()));
        at = end;
    }
    out.push_str(&html[at..]);
    out
}

/// Each text that can be the address of a picture, in the HTML, in a style or in a script.
fn addresses(html: &str) -> BTreeSet<&str> {
    let small = html.to_ascii_lowercase();
    let mut all = BTreeSet::new();
    for end in ENDS {
        for (at, _) in small.match_indices(end) {
            let stop = at + end.len();
            let before = &html[..at];
            let start = match html.as_bytes().get(stop) {
                Some(quote @ (b'"' | b'\'' | b'`')) => before.rfind(char::from(*quote)),
                Some(b')') => before.rfind('('),
                Some(b' ' | b'>') => before.rfind('='),
                Some(b'&') => before.rfind(';'),
                _ => None,
            };
            let Some(start) = start else { continue };
            let address = &html[start + 1..stop];
            if address.len() <= 300 && !address.contains(['\n', '<', '>']) {
                all.insert(address);
            }
        }
    }
    all
}

/// The addresses of the elements that show a picture.
fn sources(html: &str) -> Vec<&str> {
    let small = html.to_ascii_lowercase();
    let tags = small.match_indices("<img").filter_map(|(at, _)| {
        let end = html[at..].find('>')?;
        attribute(&html[at..at + end], "src")
    });
    tags.collect()
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let small = tag.to_ascii_lowercase();
    let name = format!("{name}=");
    let (at, _) = small.match_indices(&name).find(|(at, _)| small[..*at].ends_with(char::is_whitespace))?;
    let value = &tag[at + name.len()..];
    match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next(),
        _ => value.split([' ', '\n', '>']).next(),
    }
}

/// The address as the page sees it, without the marks of HTML or of a script.
fn plain(address: &str) -> String {
    address.replace("\\\\", "\\").replace("&amp;", "&")
}

/// The kind of a picture, and nothing for another file.
pub fn kind_of(path: &Path, bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => "image/avif",
        [b'B', b'M', ..] => "image/bmp",
        _ => {
            let svg = path.extension().is_some_and(|end| end.eq_ignore_ascii_case("svg"));
            (svg && String::from_utf8_lossy(bytes).contains("<svg")).then_some("image/svg+xml")?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn project() -> (PathBuf, Place) {
        let home = std::env::temp_dir().join(format!("office-embed-{}", crate::office::random_id()));
        let base = home.join("shop");
        std::fs::create_dir_all(base.join("docs")).unwrap();
        std::fs::write(base.join("docs/my plan.png"), PNG).unwrap();
        std::fs::write(base.join("a&b.svg"), "<svg></svg>").unwrap();
        std::fs::write(base.join("fake.png"), "a password").unwrap();
        std::fs::write(home.join("secret.png"), PNG).unwrap();
        let place = Place { folders: vec![base.clone()], base, anywhere: false };
        (home, place)
    }

    #[test]
    fn a_page_gets_the_pictures_of_the_project_only() {
        let (home, mut place) = project();
        let full = place.base.join("docs/my plan.png").display().to_string();
        let script = full.replace('\\', "\\\\");
        let html = format!(
            "<img src=\"docs/my%20plan.png\"><img src='./a&amp;b.svg'><style>p {{ background: url(\"/docs/my \
             plan.png\") }}</style><script>const all = ['{script}', `fake.png`, '../secret.png'];</script>"
        );
        let found = pictures(&html, &place).unwrap();
        let names: Vec<&str> = found.keys().map(String::as_str).collect();
        assert_eq!(names.len(), 4, "{names:?}");
        for name in ["docs/my%20plan.png", "./a&b.svg", "/docs/my plan.png", &full] {
            assert!(names.contains(&name), "{name}");
        }
        assert!(found["./a&b.svg"].starts_with("data:image/svg+xml;base64,"));
        assert!(in_styles(&html, &found).contains("url(\"data:image/png;base64,"));

        assert!(place.find("../secret.png").is_none() && place.find("//server/a.png").is_none());
        place.anywhere = true;
        assert!(place.find("../secret.png").is_some() && place.find("\\\\server\\a.png").is_none());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_agent_hears_about_a_picture_that_does_not_show() {
        let (home, place) = project();
        for bad in
            ["<img src=\"https://a.example/x\">", "<img alt=a src=gone.png>", "<IMG SRC='../secret.png'>"]
        {
            assert!(pictures(bad, &place).unwrap_err().contains("does not see the page yet"), "{bad}");
        }
        for good in ["<img src=\"data:image/png;base64,aa\">", "<img src=\"${file}.png\">", "<p>gone.png</p>"]
        {
            assert!(pictures(good, &place).unwrap().is_empty(), "{good}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_file_gets_its_styles_and_scripts() {
        let (home, place) = project();
        std::fs::write(place.base.join("a.css"), "p { color: red }").unwrap();
        std::fs::write(place.base.join("a.js"), "let a = '</script>';").unwrap();
        let html = "<LINK rel=\"stylesheet\" href=\"a.css\"><link rel=icon href=a.css><script src='a.js' defer>\
                    </script><script src=\"https://a.example/b.js\"></script><script>own()</script><p>Text</p>";
        assert_eq!(
            one_file(html, &place),
            "<style>p { color: red }</style><link rel=icon href=a.css><script src=\"https://a.example/b.js\">\
             </script><script>own()</script><p>Text</p><script>let a = '<\\/script>';</script>"
        );
        std::fs::remove_dir_all(home).unwrap();
    }
}
