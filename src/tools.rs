//! The tools of an Ollama desk. File tools can't leave the project folder. Commands can, so each
//! command needs your approval.

use std::path::{Component, Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::desk::Access;
use crate::web;

const MAX_OUTPUT: usize = 12_000;
const MAX_LINES: usize = 400;
const COMMAND_TIME: Duration = Duration::from_secs(120);
const SKIP: [&str; 9] =
    [".git", "node_modules", "target", "bin", "obj", ".venv", "dist", ".svelte-kit", "__pycache__"];

pub fn changes_files(tool: &str) -> bool {
    matches!(tool, "write_file" | "edit_file")
}

/// What an agent can do on the internet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Internet {
    Off,
    /// Only open pages, because the search is not ready. See web.rs.
    Pages,
    Search,
}

/// The tool list in the format that Ollama wants.
pub fn list(access: Access, internet: Internet, colleagues: &[String]) -> Value {
    let tool = |name: &str, about: &str, fields: Value, required: &[&str]| {
        json!({"type": "function", "function": {
            "name": name,
            "description": about,
            "parameters": {"type": "object", "properties": fields, "required": required},
        }})
    };
    let text = |about: &str| json!({"type": "string", "description": about});
    let path = text("Path relative to the project folder");
    let mut tools = vec![
        tool(
            "list_files",
            "List the files and folders in a folder of the project.",
            json!({"path": text("Folder, relative to the project folder. Use . for the project folder."),
                "deep": {"type": "boolean", "description": "Also list all subfolders"}}),
            &[],
        ),
        tool(
            "read_file",
            "Read a text file. A long file comes in parts of 400 lines.",
            json!({"path": path, "start_line": {"type": "integer", "description": "First line, from 1"}}),
            &["path"],
        ),
        tool(
            "search_files",
            "Find a text in all project files. Upper and lower case are the same.",
            json!({"text": text("The text to find"), "path": text("Folder to search, default is the project folder")}),
            &["text"],
        ),
    ];
    if access != Access::Read {
        tools.extend([
            tool(
                "edit_file",
                "Replace one piece of text in a file. old_text must be in the file exactly once.",
                json!({"path": path, "old_text": text("The exact text to replace"),
                    "new_text": text("The new text")}),
                &["path", "old_text", "new_text"],
            ),
            tool(
                "write_file",
                "Create a file, or replace all its content.",
                json!({"path": path, "content": text("The full content of the file")}),
                &["path", "content"],
            ),
            tool(
                "run_command",
                if cfg!(windows) {
                    "Run a Windows PowerShell command in the project folder. It stops after 120 seconds."
                } else {
                    "Run a shell command in the project folder. It stops after 120 seconds."
                },
                json!({"command": text("The command")}),
                &["command"],
            ),
        ]);
    }
    if internet == Internet::Search {
        tools.push(tool(
            web::SEARCH,
            "Search the web. Gives the title, the address and a short text of some pages.",
            json!({"query": text("A few words to search for")}),
            &["query"],
        ));
    }
    if internet != Internet::Off {
        tools.push(tool(
            web::OPEN,
            "Read the text of a page on the public internet. A long page comes in parts.",
            json!({"url": text("The full address of the page"),
                "part": {"type": "integer", "description": "The part of a long page, from 1"},
                "links": {"type": "boolean", "description": "Give the links on the page in place of its text"}}),
            &["url"],
        ));
    }
    if !colleagues.is_empty() {
        let about = note_description(colleagues);
        tools.push(tool(
            "send_note",
            &about,
            json!({"to": text("Name of the colleague"), "text": text("The note")}),
            &["to", "text"],
        ));
    }
    Value::Array(tools)
}

pub fn note_description(colleagues: &[String]) -> String {
    format!(
        "Write a note to a colleague at another desk. Colleagues work on other projects, so do this \
         only when they need the information. The user decides if they get the note. Colleagues: {}.",
        colleagues.join(", ")
    )
}

/// Runs a tool. The caller asked for permission already.
/// Does a step in the project. "added" has the files that you added to a message, and the model can only read
/// them.
pub async fn run(tool: &str, input: &Value, folder: &str, added: PathBuf) -> Result<String, String> {
    if tool == "run_command" {
        return command(text(input, "command")?, folder).await;
    }
    let (tool, input, folder) = (tool.to_string(), input.clone(), PathBuf::from(folder));
    tokio::task::spawn_blocking(move || match tool.as_str() {
        "list_files" => list_files(&folder, &input),
        "read_file" => read_file(&folder, &added, &input),
        "search_files" => search_files(&folder, &input),
        "write_file" => write_file(&folder, &input),
        "edit_file" => edit_file(&folder, &input),
        other => Err(format!("There is no tool with the name {other}.")),
    })
    .await
    .map_err(|e| e.to_string())?
}

fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input[key].as_str().ok_or_else(|| format!("The argument {key} is missing."))
}

/// Turns a path from the model into a real path, and refuses a path outside the project folder.
fn inside(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let root = folder.canonicalize().map_err(|e| format!("Can't open the project folder: {e}"))?;
    let mut full = PathBuf::new();
    for part in folder.join(path.trim()).components() {
        match part {
            Component::ParentDir => _ = full.pop(),
            Component::CurDir => {}
            other => full.push(other),
        }
    }
    // The file can be new. Then its nearest existing parent decides, with links resolved.
    let mut known = full.as_path();
    let real = loop {
        if known.symlink_metadata().is_ok() {
            break known.canonicalize().map_err(|e| format!("Can't open {path}: {e}"))?;
        }
        known = known.parent().ok_or_else(|| format!("Can't open {path}."))?;
    };
    if !real.starts_with(&root) {
        return Err(format!("{path} is outside the project folder. You can't use it."));
    }
    let rest = full.strip_prefix(known).unwrap_or(Path::new(""));
    Ok(if rest.as_os_str().is_empty() { real } else { real.join(rest) })
}

/// The real path of a file in the project. The folder .git is not a part of it: its settings can start
/// programs without a question to you.
pub fn in_project(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let real = inside(folder, path)?;
    let root = folder.canonicalize().unwrap_or_default();
    let parts = real.strip_prefix(&root).unwrap_or(&real).components();
    let mut names =
        parts.map(|part| part.as_os_str().to_string_lossy().trim_end_matches(['.', ' ']).to_lowercase());
    if names.any(|name| name == ".git" || name.starts_with("git~") || name.starts_with(".git:")) {
        return Err("You can't change the folder .git. Use the tools for Git.".into());
    }
    Ok(real)
}

/// Finds a program in the PATH, because Windows does not look for `.cmd` files by itself.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if Path::new(name).is_absolute() {
        return Some(name.into());
    }
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ""] } else { &[""] };
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .flat_map(|folder| endings.iter().map(move |end| folder.join(format!("{name}{end}"))))
        .find(|path| path.is_file())
}

fn skipped(name: &str) -> bool {
    SKIP.contains(&name)
}

/// All entries under a folder, without links and without build output.
fn walk(folder: &Path, deep: bool, visit: &mut impl FnMut(&Path, bool) -> bool) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else { return true };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if !visit(&path, kind.is_dir()) {
            return false;
        }
        let enter = deep && kind.is_dir() && !skipped(&entry.file_name().to_string_lossy());
        if enter && !walk(&path, deep, visit) {
            return false;
        }
    }
    true
}

fn shown(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn list_files(folder: &Path, input: &Value) -> Result<String, String> {
    let root = inside(folder, ".")?;
    let start = inside(folder, input["path"].as_str().unwrap_or("."))?;
    if !start.is_dir() {
        return Err("This folder does not exist.".into());
    }
    let mut lines = Vec::new();
    let all = walk(&start, input["deep"].as_bool().unwrap_or(false), &mut |path, is_folder| {
        lines.push(format!("{}{}", shown(path, &root), if is_folder { "/" } else { "" }));
        lines.len() < 300
    });
    if !all {
        lines.push("[cut: there are more than 300 entries]".into());
    }
    Ok(if lines.is_empty() { "The folder is empty.".into() } else { lines.join("\n") })
}

fn read_file(folder: &Path, added: &Path, input: &Value) -> Result<String, String> {
    let name = text(input, "path")?;
    let path = inside(folder, name).or_else(|problem| inside(added, name).map_err(|_| problem))?;
    let bytes = std::fs::read(path).map_err(|e| format!("Can't read {name}: {e}"))?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Err(format!("{name} is not a text file."));
    }
    let content = String::from_utf8_lossy(&bytes);
    let total = content.lines().count();
    let start = input["start_line"].as_u64().map_or(1, |n| n.max(1) as usize);
    let mut part = String::new();
    let mut end = start - 1;
    for line in content.lines().skip(start - 1).take(MAX_LINES) {
        if part.len() + line.len() > MAX_OUTPUT && !part.is_empty() {
            break;
        }
        part.push_str(&crate::desk::cut(line, MAX_OUTPUT));
        part.push('\n');
        end += 1;
    }
    if start == 1 && end >= total {
        return Ok(if part.is_empty() { "The file is empty.".into() } else { part });
    }
    Ok(format!("[lines {start} to {end} of {total}]\n{part}"))
}

fn search_files(folder: &Path, input: &Value) -> Result<String, String> {
    let wanted = text(input, "text")?.to_lowercase();
    if wanted.is_empty() {
        return Err("The text to find is empty.".into());
    }
    let root = inside(folder, ".")?;
    let start = inside(folder, input["path"].as_str().unwrap_or("."))?;
    let mut hits = Vec::new();
    let mut look = |path: &Path, is_folder: bool| {
        let small = !is_folder && path.metadata().is_ok_and(|m| m.is_file() && m.len() < 1_000_000);
        if small && let Ok(content) = std::fs::read_to_string(path) {
            for (number, line) in content.lines().enumerate() {
                if line.to_lowercase().contains(&wanted) {
                    let line: String = line.trim().chars().take(200).collect();
                    hits.push(format!("{}:{}: {line}", shown(path, &root), number + 1));
                    if hits.len() == 100 {
                        return false;
                    }
                }
            }
        }
        true
    };
    let all = if start.is_file() { look(&start, false) } else { walk(&start, true, &mut look) };
    if !all {
        hits.push("[cut: there are more than 100 hits]".into());
    }
    Ok(if hits.is_empty() { "No hits.".into() } else { hits.join("\n") })
}

fn write_file(folder: &Path, input: &Value) -> Result<String, String> {
    let name = text(input, "path")?;
    let path = in_project(folder, name)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Can't create the folder: {e}"))?;
    }
    std::fs::write(path, text(input, "content")?).map_err(|e| format!("Can't write {name}: {e}"))?;
    Ok(format!("Wrote {name}."))
}

fn edit_file(folder: &Path, input: &Value) -> Result<String, String> {
    let name = text(input, "path")?;
    let path = in_project(folder, name)?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Can't read {name}: {e}"))?;
    let content = String::from_utf8(bytes)
        .map_err(|_| format!("{name} is not UTF-8 text, so an edit would damage it."))?;
    let (mut old, mut new) = (text(input, "old_text")?.to_string(), text(input, "new_text")?.to_string());
    if old.is_empty() {
        return Err("old_text is empty. Use write_file for a new file.".into());
    }
    // Models write \n. Match the line ends of the file.
    if content.contains("\r\n") {
        old = old.replace("\r\n", "\n").replace('\n', "\r\n");
        new = new.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    match content.matches(&old).count() {
        1 => {
            std::fs::write(&path, content.replacen(&old, &new, 1))
                .map_err(|e| format!("Can't write {name}: {e}"))?;
            Ok(format!("Edited {name}."))
        }
        0 => Err("old_text is not in the file. Read the file again and copy the text exactly.".into()),
        n => Err(format!("old_text is in the file {n} times. Add more lines so it is there once.")),
    }
}

/// Ends a process and all processes it started, also when the work is aborted.
pub struct KillTree(pub Option<u32>);

impl Drop for KillTree {
    fn drop(&mut self) {
        let Some(id) = self.0 else { return };
        let mut kill = if cfg!(windows) {
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &id.to_string()]);
            kill
        } else {
            let mut kill = std::process::Command::new("pkill");
            kill.args(["-P", &id.to_string()]);
            kill
        };
        hide_window(&mut kill);
        let _ = kill.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

/// Stops Windows from opening a console window for a child process.
pub fn hide_window(_command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        _command.creation_flags(CREATE_NO_WINDOW);
    }
}

async fn command(line: &str, folder: &str) -> Result<String, String> {
    let mut shell = if cfg!(windows) {
        let mut shell = std::process::Command::new("powershell.exe");
        let line = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {line}");
        shell.args(["-NoProfile", "-NonInteractive", "-Command", &line]);
        shell
    } else {
        let mut shell = std::process::Command::new("sh");
        shell.args(["-c", line]);
        shell
    };
    shell.current_dir(folder);
    let (status, mut output, errors) = finish(shell, COMMAND_TIME).await?;
    if !errors.is_empty() {
        output.push_str("\n[errors]\n");
        output.push_str(&errors);
    }
    let output = keep_ends(output.trim_start());
    match status.map(|status| status.code()) {
        None => Err(format!("{output}\n[stopped: the command took more than 120 seconds]")),
        Some(Some(0)) if output.is_empty() => Ok("Done, no output.".into()),
        Some(Some(0)) => Ok(output),
        Some(code) => Err(format!("{output}\n[exit code {}]", code.unwrap_or(-1))),
    }
}

/// Runs a program without a window, and gives how it ended, its output and its errors. There is no
/// status when the program took too long. The office stops it then.
pub async fn finish(
    program: std::process::Command,
    time: Duration,
) -> Result<(Option<ExitStatus>, String, String), String> {
    finish_with(program, time, None).await
}

/// The same, for a program that reads something first.
pub async fn finish_with(
    mut program: std::process::Command,
    time: Duration,
    input: Option<&str>,
) -> Result<(Option<ExitStatus>, String, String), String> {
    hide_window(&mut program);
    let input = input.map(String::from);
    program.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    program.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = Command::from(program)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Can't start the command: {e}"))?;
    let mut tree = KillTree(child.id());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        // A program that does not want to read it can close the pipe.
        tokio::spawn(async move { stdin.write_all(input.as_bytes()).await });
    }
    let done = tokio::time::timeout(time, async {
        let read_out = async {
            if let Some(pipe) = &mut stdout {
                let _ = pipe.read_to_end(&mut out).await;
            }
        };
        let read_err = async {
            if let Some(pipe) = &mut stderr {
                let _ = pipe.read_to_end(&mut err).await;
            }
        };
        tokio::join!(read_out, read_err);
        child.wait().await
    })
    .await;
    let status = done.ok().transpose().map_err(|e| e.to_string())?;
    if status.is_some() {
        tree.0 = None;
    }
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_string();
    Ok((status, text(&out), text(&err)))
}

/// Keeps the start and the end of a long output. Errors are often at the end.
fn keep_ends(output: &str) -> String {
    let count = output.chars().count();
    if count <= MAX_OUTPUT {
        return output.to_string();
    }
    let half = MAX_OUTPUT / 2;
    let start: String = output.chars().take(half).collect();
    let end: String = output.chars().skip(count - half).collect();
    format!("{start}\n[cut: {} characters]\n{end}", count - MAX_OUTPUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Project(PathBuf);
    impl Project {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("office-tools-{}", crate::office::random_id()))
                .join("project");
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.parent().unwrap().join("secret.txt"), "secret").unwrap();
            Self(path)
        }
        async fn run(&self, tool: &str, input: Value) -> Result<String, String> {
            run(tool, &input, &self.0.display().to_string(), self.0.with_file_name("added")).await
        }
    }
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[tokio::test]
    async fn file_tools_stay_in_the_project_folder() {
        let project = Project::new();
        let secret = project.0.parent().unwrap().join("secret.txt").display().to_string();
        for path in ["../secret.txt", "a/../../secret.txt", "..\\secret.txt", &secret] {
            if cfg!(not(windows)) && path.contains('\\') {
                continue;
            }
            assert!(project.run("read_file", json!({"path": path})).await.is_err(), "{path}");
            let write = json!({"path": path, "content": "x"});
            assert!(project.run("write_file", write).await.is_err(), "{path}");
        }
        assert!(project.run("write_file", json!({"path": "../new/a.txt", "content": ""})).await.is_err());
        assert!(project.run("list_files", json!({"path": ".."})).await.is_err());
        assert!(project.run("search_files", json!({"text": "secret", "path": ".."})).await.is_err());
        assert_eq!(std::fs::read_to_string(secret).unwrap(), "secret");
        // A sibling folder with the same start of its name is outside too.
        std::fs::create_dir(project.0.with_file_name("project-2")).unwrap();
        assert!(project.run("list_files", json!({"path": "../project-2"})).await.is_err());
    }

    #[tokio::test]
    async fn a_model_can_only_read_the_files_that_you_added() {
        let project = Project::new();
        let added = project.0.with_file_name("added");
        std::fs::create_dir(&added).unwrap();
        let path = added.join("list.txt").display().to_string();
        std::fs::write(&path, "eggs").unwrap();
        assert_eq!(project.run("read_file", json!({"path": path})).await.unwrap(), "eggs\n");
        let secret = json!({"path": added.join("../secret.txt")});
        assert!(project.run("read_file", secret).await.is_err());
        assert!(project.run("write_file", json!({"path": path, "content": "x"})).await.is_err());
        let edit = json!({"path": path, "old_text": "eggs", "new_text": "x"});
        assert!(project.run("edit_file", edit).await.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "eggs");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_folder_link_does_not_open_the_way_out() {
        let project = Project::new();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(project.0.join("link"))
            .arg(project.0.parent().unwrap())
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(project.run("read_file", json!({"path": "link/secret.txt"})).await.is_err());
        let found = project.run("search_files", json!({"text": "secret"})).await.unwrap();
        std::fs::remove_dir(project.0.join("link")).unwrap();
        assert_eq!(found, "No hits.");
    }

    #[tokio::test]
    async fn writes_reads_lists_and_searches() {
        let project = Project::new();
        let write = json!({"path": "src/cart.rs", "content": "fn total() {}\n"});
        project.run("write_file", write).await.unwrap();
        assert_eq!(
            project.run("read_file", json!({"path": "src/cart.rs"})).await.unwrap(),
            "fn total() {}\n"
        );
        assert_eq!(project.run("list_files", json!({"deep": true})).await.unwrap(), "src/\nsrc/cart.rs");
        assert_eq!(
            project.run("search_files", json!({"text": "TOTAL"})).await.unwrap(),
            "src/cart.rs:1: fn total() {}"
        );
    }

    #[tokio::test]
    async fn an_edit_needs_one_match_and_keeps_windows_line_ends() {
        let project = Project::new();
        let file = project.0.join("a.txt");
        std::fs::write(&file, "one\r\ntwo\r\ntwo\r\n").unwrap();
        let edit = |old: &str| json!({"path": "a.txt", "old_text": old, "new_text": "1\n2"});
        assert!(project.run("edit_file", edit("two")).await.unwrap_err().contains("2 times"));
        assert!(project.run("edit_file", edit("three")).await.is_err());
        project.run("edit_file", edit("one\ntwo")).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\r\n2\r\ntwo\r\n");
        std::fs::write(&file, [0x63, 0x61, 0x66, 0xe9]).unwrap();
        assert!(project.run("edit_file", edit("caf")).await.unwrap_err().contains("UTF-8"));
    }

    #[tokio::test]
    async fn a_long_file_comes_in_parts() {
        let project = Project::new();
        let lines: Vec<String> = (1..=1000).map(|n| format!("line {n}")).collect();
        std::fs::write(project.0.join("long.txt"), lines.join("\n")).unwrap();
        let part = project.run("read_file", json!({"path": "long.txt", "start_line": 401})).await.unwrap();
        assert!(part.starts_with("[lines 401 to 800 of 1000]\nline 401\n"));
    }

    #[tokio::test]
    async fn a_command_runs_in_the_project_folder() {
        let project = Project::new();
        std::fs::write(project.0.join("here.txt"), "").unwrap();
        assert!(project.run("run_command", json!({"command": "ls"})).await.unwrap().contains("here.txt"));
        let failed = project.run("run_command", json!({"command": "exit 3"})).await.unwrap_err();
        assert!(failed.contains("exit code 3"));
    }

    #[test]
    fn a_read_only_desk_gets_no_tool_that_changes_things() {
        let tools = list(Access::Read, Internet::Off, &[]).to_string();
        for tool in ["write_file", "edit_file", "run_command", "send_note"] {
            assert!(!tools.contains(tool));
        }
        assert!(list(Access::Ask, Internet::Off, &["Sam".into()]).to_string().contains("Colleagues: Sam."));
    }
}
