//! Pictures and files that you add to a message.
//!
//! The office keeps a copy in the folder `files`, with one folder for each agent, until the conversation ends.
//! The agent can read that folder without a question. A model gets a picture itself, a short text as a part of
//! your message, and only the path of each other file.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::desk::{Body, Item};
use crate::office::{Office, random_id};

const MAX_FILES: usize = 10;
const MAX_FILE: usize = 20 << 20;
/// All files of a message, as the window sends them. Base64 makes them a third larger.
pub const MAX_MESSAGE: usize = 60 << 20;
/// The characters of all short texts in one message, for a model with a large window.
pub const ROOM: usize = 60_000;
/// A longer text is not in the message.
const LONG: usize = 20_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Added {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    /// The models can see it.
    pub picture: bool,
}

/// A file as the window sends it.
#[derive(Deserialize)]
pub struct New {
    name: String,
    /// In Base64.
    data: String,
}

/// What an agent gets. For an engine, the files are only the pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub text: String,
    pub files: Vec<Added>,
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self { text, files: Vec::new() }
    }
}

/// The folder with the files of an agent.
pub fn folder(home: &Path, desk: &str) -> PathBuf {
    home.join("files").join(desk)
}

/// The kind of a picture that each engine knows. The window changes all other kinds to PNG.
fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        _ => None,
    }
}

/// A name that is good on each disk, without a folder.
fn safe_name(name: &str) -> String {
    let good = |c: char| if c.is_control() || "<>:\"|?*".contains(c) { '-' } else { c };
    let name: String = name.rsplit(['/', '\\']).next().unwrap_or("").chars().map(good).collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.len() <= 12 => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    let stem: String = stem.chars().take(80).collect();
    // Windows has these names for devices, also with an end such as ".txt".
    let first = stem.split('.').next().unwrap_or("").trim().to_uppercase();
    let numbered = |kind: &str| first.strip_prefix(kind).is_some_and(|rest| rest.chars().count() == 1);
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || numbered("COM") || numbered("LPT");
    match stem.as_str() {
        "" => "file".into(),
        _ if device => format!("file-{stem}{end}"),
        _ => format!("{stem}{end}"),
    }
}

/// Keeps a copy of the files of one message.
pub fn save(home: &Path, desk: &str, new: Vec<New>) -> Result<Vec<Added>, String> {
    if new.len() > MAX_FILES {
        return Err(format!("A message can have {MAX_FILES} files."));
    }
    // First look at all of them, so a wrong one leaves nothing on the disk.
    let mut ready = Vec::new();
    for New { name, data } in new {
        let name = safe_name(&name);
        let bytes = STANDARD.decode(data).map_err(|_| format!("The office can't read {name}."))?;
        if bytes.len() > MAX_FILE {
            return Err(format!("{name} is larger than {} MB.", MAX_FILE >> 20));
        }
        ready.push((name, bytes));
    }
    let mut all = Vec::new();
    for (name, bytes) in ready {
        let id = random_id();
        let place = folder(home, desk).join(&id);
        let path = place.join(&name);
        let write = std::fs::create_dir_all(&place).and_then(|()| std::fs::write(&path, &bytes));
        write.map_err(|e| format!("The office can't keep {name}: {e}"))?;
        let picture = kind_of(&bytes).is_some();
        all.push(Added { id, name, path: path.display().to_string(), size: bytes.len() as u64, picture });
    }
    Ok(all)
}

/// The conversation ends, so its files go away.
pub fn forget(home: &Path, desk: &str) {
    if desk.is_empty() || !desk.chars().all(|c| c.is_ascii_alphanumeric()) {
        return;
    }
    let _ = std::fs::remove_dir_all(folder(home, desk));
}

/// Removes the files of agents that are not here any more.
pub fn tidy(office: &Office) {
    let Ok(folders) = std::fs::read_dir(office.home.join("files")) else { return };
    for folder in folders.flatten() {
        if office.with(&folder.file_name().to_string_lossy(), |_| ()).is_none() {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}

/// The bytes and the kind of a picture in a conversation.
pub fn picture(items: &[Item], id: &str) -> Option<(&'static str, Vec<u8>)> {
    let files = items.iter().filter_map(|item| match &item.body {
        Body::User { files, .. } => Some(files),
        _ => None,
    });
    let file = files.flatten().find(|file| file.picture && file.id == id)?;
    read_picture(&file.path)
}

fn read_picture(path: &str) -> Option<(&'static str, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    Some((kind_of(&bytes)?, bytes))
}

/// The kind and the Base64 text of a picture, for a model.
pub fn for_model(path: &str) -> Option<(&'static str, String)> {
    let (kind, bytes) = read_picture(path)?;
    Some((kind, STANDARD.encode(bytes)))
}

/// The pictures as parts of a message, in the form of the engine.
pub fn parts(files: &[Added], form: impl Fn(&str, String) -> Value) -> Vec<Value> {
    files.iter().filter_map(|file| for_model(&file.path)).map(|(kind, data)| form(kind, data)).collect()
}

/// The names, for a line in a list.
pub fn names(files: &[Added]) -> String {
    files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// The files of an earlier message, for a model that did not get them.
pub fn earlier(files: &[Added]) -> String {
    files
        .iter()
        .map(|file| format!("\n(I added the file {}. It is here: {})", file.name, file.path))
        .collect()
}

/// Your message with a part about each file. "room" is for the short texts together, in characters.
pub fn tell(text: &str, files: &[Added], mut room: usize) -> String {
    let mut all = vec![text.trim().to_string()];
    for Added { name, path, picture, .. } in files {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => {
                all.push(format!("(I added {name}, but the file is not there any more.)"));
                continue;
            }
        };
        if *picture {
            all.push(format!("(I added the picture {name}. The file is here: {path})"));
            continue;
        }
        let Some(words) = text_of(&bytes) else {
            all.push(format!("(I added the file {name}. It is not a text file. It is here: {path})"));
            continue;
        };
        let size = words.chars().count();
        if size > LONG.min(room) {
            let lines = words.lines().count();
            all.push(format!("(I added the file {name}, a text of {lines} lines. Read it here: {path})"));
            continue;
        }
        room -= size;
        all.push(format!(
            "(I added the file {name}. It is here: {path})\n<file name=\"{name}\">\n{}\n</file>",
            words.trim_end()
        ));
    }
    all.retain(|part| !part.is_empty());
    all.join("\n\n")
}

/// The words of a text file. Old programs for Windows do not write UTF-8.
fn text_of(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(b"\xff\xfe") || bytes.starts_with(b"\xfe\xff") {
        return Some(encoding_rs::UTF_16LE.decode(bytes).0.into_owned());
    }
    if bytes.iter().take(8000).any(|byte| *byte == 0) || bytes.starts_with(b"%PDF-") {
        return None;
    }
    let words = match std::str::from_utf8(bytes) {
        Ok(words) => words.trim_start_matches('\u{feff}').to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    };
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn new(name: &str, bytes: &[u8]) -> New {
        New { name: name.into(), data: STANDARD.encode(bytes) }
    }

    #[test]
    fn a_name_can_not_leave_the_folder() {
        for (name, good) in [
            ("a b.txt", "a b.txt"),
            ("..\\..\\x.txt", "x.txt"),
            ("/etc/passwd", "passwd"),
            ("..", "file"),
            ("", "file"),
            ("a:b?.txt. ", "a-b-.txt"),
            ("con.txt", "file-con.txt"),
            ("COM1", "file-COM1"),
            ("common.txt", "common.txt"),
            (".env", ".env"),
            ("line\nbreak.md", "line-break.md"),
        ] {
            assert_eq!(safe_name(name), good, "{name}");
        }
        assert_eq!(safe_name(&format!("{}.txt", "é".repeat(300))).chars().count(), 84);
    }

    #[test]
    fn keeps_the_files_and_tells_the_agent_about_them() {
        let home = std::env::temp_dir().join(format!("office-added-{}", random_id()));
        let long = "line\n".repeat(LONG);
        let files = vec![
            new("egg.png", PNG),
            new("a.rs", "\u{feff}fn a() {}\n".as_bytes()),
            new("old.txt", b"caf\xe9"),
            new("wide.txt", b"\xff\xfeh\0i\0"),
            new("long.txt", long.as_bytes()),
            new("list.pdf", b"%PDF-1.7 text"),
        ];
        let files = save(&home, "d1", files).unwrap();
        let picture: Vec<bool> = files.iter().map(|file| file.picture).collect();
        assert_eq!(picture, [true, false, false, false, false, false]);
        assert!(files.iter().all(|file| Path::new(&file.path).starts_with(folder(&home, "d1"))));
        let text = tell(" Look ", &files, ROOM);
        assert!(text.starts_with("Look\n\n(I added the picture egg.png. The file is here: "));
        assert!(text.contains("<file name=\"a.rs\">\nfn a() {}\n</file>"));
        assert!(text.contains("<file name=\"old.txt\">\ncafé\n</file>"));
        assert!(text.contains("<file name=\"wide.txt\">\nhi\n</file>"));
        assert!(text.contains(&format!("a text of {LONG} lines. Read it here: {}", files[4].path)));
        assert!(text.contains("list.pdf. It is not a text file."));
        // A small window has no room for the texts.
        assert!(!tell("Look", &files, 5).contains("fn a()"));
        assert_eq!(for_model(&files[0].path).unwrap(), ("image/png", STANDARD.encode(PNG)));

        // Only a picture that is in the conversation goes to the window.
        let body = Body::User {
            text: String::new(),
            delivery: Default::default(),
            from: None,
            origin: Default::default(),
            files: files.clone(),
        };
        let items = [Item { id: 1, at: 0, body }];
        assert_eq!(super::picture(&items, &files[0].id).unwrap().0, "image/png");
        assert!(super::picture(&items, &files[1].id).is_none());
        assert!(super::picture(&items, "..").is_none());

        forget(&home, "..");
        forget(&home, "");
        assert!(Path::new(&files[0].path).exists());
        forget(&home, "d1");
        assert!(tell("", &files[..1], ROOM).contains("not there any more"));
        assert!(save(&home, "d1", vec![new("a", b"a"), New { name: "b".into(), data: "?".into() }]).is_err());
        assert!(!folder(&home, "d1").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
