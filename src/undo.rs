//! The undo for a task. The office saves the files of the project before a task and after it. The difference
//! is what you can undo.
//!
//! The copies are in a Git folder of the office, one for each agent. So the repository of the project does not
//! change, and a project without a repository works too. The window also shows the changed lines from them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::desk::{Access, Body, Changed, Undo};
use crate::office::{NO_DESK, Office, Seat, Shared, random_id};
use crate::{git, tools};

/// More new data than this takes too long and too much room.
const MAX_BYTES: u64 = 1 << 30;
const MAX_FILES: usize = 100_000;
/// A larger file is not in the copy.
const MAX_FILE: u64 = 200 << 20;
const LIST_TIME: Duration = Duration::from_secs(20);
const SAVE_TIME: Duration = Duration::from_secs(90);
/// The number of tasks that you can undo.
const KEEP: usize = 50;
/// The number of files that the window shows.
const SHOWN: usize = 100;
/// The changed lines of a file, and of all files together, that the window gets at once. The others come when
/// you ask for them.
const LONG: usize = 40_000;
const ALL_LINES: usize = 300_000;
/// Folders that a program fills again. They are not in the copy, also when the project has no .gitignore.
const SKIP: [&str; 5] = ["node_modules/", "__pycache__/", ".venv/", ".vs/", ".gradle/"];

/// The copies have the exact bytes of the files, and a copy starts no other program.
const SETTINGS: [&str; 14] = [
    "core.bare=false",
    "core.autocrlf=false",
    "core.safecrlf=false",
    "core.longpaths=true",
    "core.symlinks=true",
    "core.fileMode=false",
    if cfg!(windows) { "core.ignoreCase=true" } else { "core.ignoreCase=false" },
    "core.hooksPath=/dev/null",
    "core.fsync=none",
    "core.looseCompression=1",
    "gc.auto=2000",
    "gc.autoPackLimit=20",
    "gc.autoDetach=false",
    "gc.pruneExpire=1.hour.ago",
];

/// The part of the undo that an agent has while the program runs.
#[derive(Default)]
pub struct Keeper {
    /// Only one step at a time works with the copies.
    alone: Arc<Mutex<()>>,
    /// The copy from before the current task.
    open: Option<Open>,
    /// The copy does not work in this project, so the office does not try it again.
    off: bool,
    /// The agent does not have your message yet, because the office saves the files.
    pub saving: bool,
    /// Goes up with each new conversation. A copy of the one before is not for this one.
    talk: u64,
}

struct Open {
    turn: u64,
    talk: u64,
    task: String,
    store: Store,
    saved: Saved,
}

/// A file as Git has it: the mode and the hash. Empty when there is no file.
type Entry = String;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Change {
    path: String,
    old: Entry,
    new: Entry,
}

impl Change {
    fn kind(&self) -> &'static str {
        match (self.old.is_empty(), self.new.is_empty()) {
            (true, _) => "new",
            (_, true) => "deleted",
            _ => "changed",
        }
    }
}

/// All that the undo of one task needs.
#[derive(Serialize, Deserialize)]
struct Record {
    top: PathBuf,
    old: String,
    new: String,
    old_head: git::Head,
    new_head: git::Head,
    /// What Git ignored before the task.
    ignored: Vec<String>,
    files: Vec<Change>,
}

/// Files that you put back. The agent gets this with your next message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct News {
    record: String,
    undone: bool,
    files: Vec<String>,
    count: usize,
}

struct Saved {
    tree: String,
    /// Files that the office can't read or that are too large. The undo never changes them.
    out: Vec<String>,
    /// Folders with a repository of their own.
    nested: Vec<String>,
    large: Vec<String>,
}

/// The Git folder with the copies of one agent.
struct Store {
    home: PathBuf,
    folder: PathBuf,
    /// The place from which the .gitignore files count: the repository, or else the project folder.
    top: PathBuf,
    /// The path from there to the project folder.
    prefix: String,
    /// Files that are in the repository of the project, although a .gitignore names them.
    known: Vec<String>,
    head: git::Head,
}

/// Work that waits for the disk.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())
}

fn disk(problem: std::io::Error) -> String {
    format!("The office can't write its copy: {problem}")
}

fn split(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split('\0').filter(|part| !part.is_empty()).map(String::from)
}

fn join(paths: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    paths.into_iter().map(|path| format!("{}\0", path.as_ref())).collect()
}

/// A line for a .gitignore that is for this path alone.
fn pattern(prefix: &str, path: &str) -> String {
    let mut line = String::from("/");
    for letter in prefix.chars().chain(path.chars()) {
        if matches!(letter, '\\' | '*' | '?' | '[' | ']' | '!' | '#' | ' ') {
            line.push('\\');
        }
        line.push(letter);
    }
    line + "\n"
}

/// The path at which Git stopped.
fn bad_path(problem: &str) -> Option<&str> {
    problem.lines().find_map(|line| line.trim().strip_prefix("fatal: Unable to process path "))
}

#[derive(Default)]
struct Found {
    write: Vec<String>,
    gone: Vec<String>,
    nested: Vec<String>,
    large: Vec<String>,
    bytes: u64,
}

/// A linked folder shows files of another place, so they are not part of the project.
fn in_link(folder: &Path, path: &str, known: &mut HashMap<String, bool>) -> bool {
    let Some((parent, _)) = path.rsplit_once('/') else { return false };
    if let Some(answer) = known.get(parent) {
        return *answer;
    }
    let link = std::fs::symlink_metadata(folder.join(parent)).is_ok_and(|about| about.is_symlink());
    let answer = link || in_link(folder, parent, known);
    known.insert(parent.to_string(), answer);
    answer
}

fn sort_out(folder: &Path, paths: BTreeSet<String>) -> Found {
    let (mut found, mut links) = (Found::default(), HashMap::new());
    for path in paths {
        if path.ends_with('/') {
            found.nested.push(path);
            continue;
        }
        let about = std::fs::symlink_metadata(folder.join(&path));
        match about {
            _ if in_link(folder, &path, &mut links) => found.gone.push(path),
            Err(_) => found.gone.push(path),
            Ok(about) if about.is_dir() => found.gone.push(path),
            Ok(about) if about.is_file() && about.len() > MAX_FILE => found.large.push(path),
            Ok(about) => {
                found.bytes += about.len();
                found.write.push(path);
            }
        }
    }
    found
}

/// The files that another program keeps closed.
fn locked(folder: &Path, paths: &[String]) -> HashSet<String> {
    let closed = |path: &&String| {
        let full = folder.join(path);
        !full.is_symlink() && std::fs::File::open(full).is_err()
    };
    let part = (paths.len() / 8).max(100);
    std::thread::scope(|threads| {
        let look = |part: &'_ [String]| part.iter().filter(closed).cloned().collect::<Vec<_>>();
        let parts: Vec<_> = paths.chunks(part).map(|part| threads.spawn(move || look(part))).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap_or_default()).collect()
    })
}

impl Store {
    async fn open(home: PathBuf, folder: &Path, top: PathBuf) -> Result<Self, String> {
        // A task can remove the whole project folder.
        std::fs::create_dir_all(folder).map_err(|e| format!("Can't create {}: {e}", folder.display()))?;
        let (prefix, known, head) = Default::default();
        let mut store = Self { home, folder: folder.into(), top, prefix, known, head };
        let (data, name) = (store.data(), store.folder_name());
        if !data.join("HEAD").exists() {
            std::fs::create_dir_all(&store.home).map_err(disk)?;
            let mut init = git::program(Some(&store.home.display().to_string()), false);
            init.args(["init", "--quiet", "--bare", "--object-format=sha1", "--template="]).arg(&data);
            finish(init, None, LIST_TIME).await?;
        }
        std::fs::create_dir_all(data.join("info")).map_err(disk)?;
        // No other line ends, and no filters such as Git LFS.
        let bytes = "* -text -eol -ident -filter -working-tree-encoding\n";
        std::fs::write(data.join("info/attributes"), bytes).map_err(disk)?;
        // Each call to Git takes some time, and your message waits for it. So these run together.
        let project = async {
            match store.top.join(".git").exists() {
                true => {
                    tokio::join!(git::excludes(&name), git::known_but_ignored(&name, &SKIP), git::head(&name))
                }
                false => Default::default(),
            }
        };
        let place = ["rev-parse", "--show-prefix"];
        let ((own, known, head), prefix) = tokio::join!(project, store.git(&place, None, LIST_TIME));
        let skip = format!("{}\n{own}", SKIP.join("\n"));
        std::fs::write(data.join("info/exclude"), skip).map_err(disk)?;
        // With another top, the paths in the list of Git are wrong.
        let (place, name) = (store.home.join("top"), store.top.display().to_string());
        if std::fs::read_to_string(&place).ok().as_ref() != Some(&name) {
            let _ = std::fs::remove_file(data.join("index"));
            store.index_changes();
            std::fs::write(place, name).map_err(disk)?;
        }
        (store.prefix, store.known, store.head) = (prefix?, known, head);
        Ok(store)
    }

    fn data(&self) -> PathBuf {
        self.home.join("git")
    }

    fn folder_name(&self) -> String {
        self.folder.display().to_string()
    }

    /// The hash of the last copy. It is good until the list of files in Git changes.
    fn last_tree(&self) -> PathBuf {
        self.home.join("tree")
    }

    fn index_changes(&self) {
        let _ = std::fs::remove_file(self.last_tree());
    }

    async fn git(&self, arguments: &[&str], input: Option<&str>, time: Duration) -> Result<String, String> {
        let mut command = git::program(Some(&self.folder_name()), false);
        for setting in SETTINGS {
            command.args(["-c", setting]);
        }
        for (name, path) in [("--git-dir=", self.data()), ("--work-tree=", self.top.clone())] {
            let mut argument = std::ffi::OsString::from(name);
            argument.push(path);
            command.arg(argument);
        }
        command.args(arguments);
        finish(command, input, time).await
    }

    /// From now on, Git also ignores these.
    fn ignore(&self, ignored: &[String]) -> Result<(), String> {
        let lines: String = ignored.iter().map(|path| pattern(&self.prefix, path)).collect();
        std::fs::write(self.home.join("ignored"), lines).map_err(disk)
    }

    async fn list(&self, kinds: &[&str]) -> Result<Vec<String>, String> {
        let ignored = format!("--exclude-from={}", self.home.join("ignored").display());
        let mut arguments = vec!["ls-files", "-z", "--exclude-standard", &ignored];
        arguments.extend(kinds);
        let slow = |problem| if problem == SLOW { TOO_LARGE.to_string() } else { problem };
        Ok(split(&self.git(&arguments, None, LIST_TIME).await.map_err(slow)?).collect())
    }

    /// Saves the project as it is now.
    async fn save(&self) -> Result<Saved, String> {
        self.save_these(self.list(&CHANGED).await?).await
    }

    async fn save_these(&self, paths: Vec<String>) -> Result<Saved, String> {
        // A Git that had to stop can leave this. Nobody else works here now.
        let _ = std::fs::remove_file(self.data().join("index.lock"));
        let paths: BTreeSet<String> = paths.into_iter().chain(self.known.iter().cloned()).collect();
        let folder = self.folder.clone();
        let Found { mut write, gone, nested, large, bytes } =
            blocking(move || sort_out(&folder, paths)).await?;
        if bytes > MAX_BYTES || write.len() > MAX_FILES {
            return Err(TOO_LARGE.into());
        }
        if !gone.is_empty() || !write.is_empty() {
            self.index_changes();
        }
        if !gone.is_empty() {
            let input = join(&gone);
            self.git(&["update-index", "--force-remove", "-z", "--stdin"], Some(&input), SAVE_TIME).await?;
        }
        let mut out = large.clone();
        self.add(&mut write, &mut out).await?;
        let tree = match std::fs::read_to_string(self.last_tree()) {
            Ok(tree) if tree.len() == 40 => tree,
            _ => self.git(&["write-tree"], None, SAVE_TIME).await?,
        };
        std::fs::write(self.last_tree(), &tree).map_err(disk)?;
        Ok(Saved { tree, out, nested, large })
    }

    async fn add(&self, write: &mut Vec<String>, out: &mut Vec<String>) -> Result<(), String> {
        let mut looked = false;
        for _ in 0..20 {
            if write.is_empty() {
                return Ok(());
            }
            let mut arguments = vec!["update-index", "--add", "--replace", "-z", "--stdin"];
            if write.len() > 200 {
                // Git then writes all files into one file. On Windows that is about ten times faster.
                arguments.splice(0..0, ["-c", "core.bigFileThreshold=1"]);
            }
            let Err(problem) = self.git(&arguments, Some(&join(&*write)), SAVE_TIME).await else {
                return Ok(());
            };
            let bad = if looked {
                let name = bad_path(&problem).and_then(|path| path.strip_prefix(self.prefix.as_str()));
                name.map(|name| HashSet::from([name.to_string()])).ok_or(problem)?
            } else {
                looked = true;
                let (folder, paths) = (self.folder.clone(), write.clone());
                blocking(move || locked(&folder, &paths)).await?
            };
            out.extend(write.extract_if(.., |path| bad.contains(path)));
        }
        Err("Too many files are open in another program.".into())
    }

    async fn compare(&self, old: &str, new: &str) -> Result<Vec<Change>, String> {
        let arguments = ["diff-tree", "-r", "-z", "--raw", "--no-renames", "--relative", old, new];
        Ok(changes(&self.git(&arguments, None, SAVE_TIME).await?))
    }

    /// Git keeps the copies that have a name.
    async fn keep(&self, name: &str, old: &str, new: &str) -> Result<(), String> {
        let input = format!("create refs/tasks/{name}/old {old}\ncreate refs/tasks/{name}/new {new}\n");
        self.git(&["update-ref", "--stdin"], Some(&input), LIST_TIME).await.map(drop)
    }

    async fn forget(&self, names: &[String]) {
        let mut input = String::new();
        for name in names {
            let _ = std::fs::remove_file(record_path(&self.home, name));
            input.push_str(&format!("delete refs/tasks/{name}/old\ndelete refs/tasks/{name}/new\n"));
        }
        let _ = self.git(&["update-ref", "--stdin"], Some(&input), LIST_TIME).await;
    }

    /// Writes files back as they are in a copy, and removes those that are not in it.
    /// Gives the files that did not change, because something is in the way.
    async fn put(&self, files: &[(String, Entry)]) -> Result<Vec<String>, String> {
        let (folder, list) = (self.folder.clone(), files.to_vec());
        let stay = blocking(move || make_room(&folder, &list)).await?;
        let (mut index, mut write) = (String::new(), String::new());
        let ready = files.iter().filter(|(path, _)| !stay.contains(path));
        // First the files that go away, because one of them can have the name of a folder.
        let (gone, back): (Vec<_>, Vec<_>) = ready.partition(|(_, entry)| entry.is_empty());
        for (path, _) in gone {
            index.push_str(&format!("0 {}\t{}{path}\0", "0".repeat(40), self.prefix));
        }
        for (path, entry) in back {
            index.push_str(&format!("{entry}\t{}{path}\0", self.prefix));
            write.push_str(&format!("{path}\0"));
        }
        self.index_changes();
        let arguments = ["update-index", "--add", "--replace", "-z", "--index-info"];
        self.git(&arguments, Some(&index), SAVE_TIME).await?;
        // The check after this step finds each file that Git could not write.
        let _ = self.git(&["checkout-index", "-f", "-u", "-z", "--stdin"], Some(&write), SAVE_TIME).await;
        Ok(stay.into_iter().collect())
    }
}

/// New, changed and deleted files.
const CHANGED: [&str; 3] = ["-o", "-m", "-d"];
const SLOW: &str = "This takes too long.";
const TOO_LARGE: &str = "The project folder is too large for a copy before each task.";

async fn finish(
    command: std::process::Command,
    input: Option<&str>,
    time: Duration,
) -> Result<String, String> {
    let (status, output, errors) =
        tools::finish_with(command, time, input).await.map_err(|_| "It needs the program Git.")?;
    match status {
        Some(status) if status.success() => Ok(output),
        Some(_) => Err(crate::desk::cut(errors.trim(), 1000)),
        None => Err(SLOW.into()),
    }
}

/// Reads the differences between two copies.
fn changes(text: &str) -> Vec<Change> {
    let mut parts = text.split('\0');
    let mut list = Vec::new();
    while let (Some(about), Some(path)) = (parts.next(), parts.next()) {
        let fields: Vec<&str> = about.trim_start_matches(':').split(' ').collect();
        let [old_mode, new_mode, old, new, _] = fields[..] else { continue };
        let entry = |mode: &str, hash: &str| match mode {
            "000000" => String::new(),
            _ => format!("{mode} {hash}"),
        };
        list.push(Change { path: path.into(), old: entry(old_mode, old), new: entry(new_mode, new) });
    }
    list
}

/// Removes the files that go away. Then looks if there is room for the others.
fn make_room(folder: &Path, files: &[(String, Entry)]) -> HashSet<String> {
    let mut stay = HashSet::new();
    let (gone, back): (Vec<_>, Vec<_>) = files.iter().partition(|(_, entry)| entry.is_empty());
    for (path, _) in gone {
        let full = folder.join(path);
        if remove(&full).is_err() {
            stay.insert(path.clone());
            continue;
        }
        // A folder without files goes too, as in Git.
        for parent in full.ancestors().skip(1).take_while(|parent| *parent != folder) {
            if std::fs::remove_dir(parent).is_err() {
                break;
            }
        }
    }
    for (path, _) in back {
        // Git would remove a file or a folder that is in the way, with all that is in it.
        let full = folder.join(path);
        let parents = full.ancestors().skip(1).take_while(|parent| *parent != folder);
        let closed = |parent: &Path| std::fs::symlink_metadata(parent).is_ok_and(|about| !about.is_dir());
        let folder_there = std::fs::symlink_metadata(&full).is_ok_and(|about| about.is_dir());
        if parents.into_iter().any(closed) || folder_there && std::fs::remove_dir(&full).is_err() {
            stay.insert(path.clone());
        }
    }
    stay
}

fn remove(full: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(full) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(about) if about.is_symlink() => std::fs::remove_file(full).or_else(|_| std::fs::remove_dir(full)),
        _ => std::fs::remove_file(full),
    }
}

fn home_of(office: &Office, id: &str) -> PathBuf {
    office.home.join("undo").join(id)
}

fn record_path(home: &Path, name: &str) -> PathBuf {
    home.join("tasks").join(format!("{name}.json"))
}

/// Only an agent that can change files needs an undo.
pub fn wanted(seat: &Seat) -> bool {
    !seat.desk.setup.lead && seat.desk.setup.access != Access::Read && !seat.undo.off
}

/// Tells you something once in each conversation.
fn tell(seat: &mut Seat, news: String) {
    if !seat.items().iter().any(|item| matches!(&item.body, Body::Info { text } if *text == news)) {
        seat.push(Body::Info { text: news });
    }
}

fn names(paths: &[String], most: usize) -> String {
    let mut text =
        paths.iter().take(most).map(|path| path.trim_end_matches('/')).collect::<Vec<_>>().join(", ");
    if paths.len() > most {
        text.push_str(&format!(" and {} more", paths.len() - most));
    }
    text
}

fn left_out(saved: &Saved) -> Vec<String> {
    let mut news = Vec::new();
    if !saved.nested.is_empty() {
        let list = names(&saved.nested, 5);
        news.push(format!(
            "The undo does not work in these folders, because each has its own Git repository: {list}."
        ));
    }
    if !saved.large.is_empty() {
        let list = names(&saved.large, 5);
        news.push(format!(
            "The undo does not work for these files, because they are larger than 200 MB: {list}."
        ));
    }
    news
}

impl Open {
    async fn new(home: PathBuf, folder: &str, turn: u64, talk: u64, task: String) -> Result<Self, String> {
        let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
        let top = git::root_of(&folder).unwrap_or(folder.clone());
        let store = Store::open(home, &folder, top).await?;
        store.ignore(&[])?;
        // A task can change the .gitignore. What Git ignores now stays out of the undo.
        let (paths, ignored) = tokio::join!(store.list(&CHANGED), store.list(&["-o", "-i", "--directory"]));
        let saved = store.save_these(paths?).await?;
        store.ignore(&ignored?)?;
        Ok(Self { turn, talk, task, store, saved })
    }

    /// Saves the files again. Gives the name of the record and the files, when the task changed any.
    async fn close(&self) -> Result<Option<(String, Vec<Change>)>, String> {
        let store = Store::open(self.store.home.clone(), &self.store.folder, self.store.top.clone()).await?;
        let saved = store.save().await?;
        let out: HashSet<&String> = self.saved.out.iter().chain(&saved.out).collect();
        let mut files = store.compare(&self.saved.tree, &saved.tree).await?;
        files.retain(|change| !out.contains(&change.path));
        if files.is_empty() {
            return Ok(None);
        }
        let name = random_id();
        store.keep(&name, &self.saved.tree, &saved.tree).await?;
        let lines = std::fs::read_to_string(store.home.join("ignored")).unwrap_or_default();
        let record = Record {
            top: store.top.clone(),
            old: self.saved.tree.clone(),
            new: saved.tree,
            old_head: self.store.head.clone(),
            new_head: store.head.clone(),
            ignored: lines.lines().map(String::from).collect(),
            files: files.clone(),
        };
        let path = record_path(&store.home, &name);
        std::fs::create_dir_all(store.home.join("tasks")).map_err(disk)?;
        let text = serde_json::to_string(&record).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(disk)?;
        Ok(Some((name, files)))
    }
}

/// Saves the files before the agent starts.
pub async fn before(office: &Shared, id: &str, turn: u64) {
    let Some(alone) = office.with(id, |s| s.undo.alone.clone()) else { return };
    let _alone = alone.lock().await;
    close(office, id, None).await;
    // You can stop the work while the office waits.
    let at_work = |s: &Seat| s.is_busy() && s.turn == turn;
    let about = office.with(id, |s| {
        let task = s.work().into_iter().next().unwrap_or_default();
        (at_work(s) && wanted(s)).then(|| (s.desk.setup.folder.clone(), s.undo.talk, task))
    });
    let Some(Some((folder, talk, task))) = about else { return };
    let home = home_of(office, id);
    match Open::new(home.clone(), &folder, turn, talk, task).await {
        Ok(open) => office.with(id, |s| {
            if at_work(s) && s.undo.talk == talk {
                left_out(&open.saved).into_iter().for_each(|news| tell(s, news));
                s.undo.open = Some(open);
            }
        }),
        Err(problem) => {
            if !home.join("tasks").exists() {
                let _ = blocking(move || std::fs::remove_dir_all(home)).await;
            }
            office.with(id, |s| {
                s.undo.off = true;
                tell(s, format!("You can't undo the tasks in this conversation. {problem}"));
            })
        }
    };
}

/// Saves the files after the agent ended this turn. A command that you stopped needs a moment to end.
pub fn after(office: &Shared, id: &str, turn: u64, wait: Duration) {
    let open = office.with(id, |s| s.undo.open.is_some().then(|| s.undo.alone.clone())).flatten();
    let Some(alone) = open else { return };
    let (office, id) = (office.clone(), id.to_string());
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        let _alone = alone.lock().await;
        close(&office, &id, Some(turn)).await;
    });
}

/// Ends the open task, or only the one of this turn. The caller works alone.
async fn close(office: &Shared, id: &str, turn: Option<u64>) {
    let this = |open: &mut Open| turn.is_none_or(|turn| turn == open.turn);
    let Some(Some(open)) = office.with(id, |s| s.undo.open.take_if(this)) else { return };
    let result = open.close().await;
    let old = office.with(id, |s| {
        if s.undo.talk != open.talk {
            return Vec::new();
        }
        match result {
            Ok(None) => {}
            Ok(Some((record, files))) => {
                let shown = files.iter().take(SHOWN);
                let shown = shown.map(|c| Changed { path: c.path.clone(), kind: c.kind().into() }).collect();
                let (task, count) = (open.task.clone(), files.len());
                s.push(Body::Changes { task, record, count, files: shown, state: Undo::Done });
            }
            Err(problem) => {
                s.push(Body::Info { text: format!("You can't undo the last task. {problem}") });
            }
        }
        too_old(s)
    });
    if let Some(old) = old.filter(|old| !old.is_empty()) {
        open.store.forget(&old).await;
    }
    office.save_talk(id);
}

/// Takes the button away from the oldest tasks. Gives their records.
fn too_old(seat: &mut Seat) -> Vec<String> {
    let of = |body: &Body| match body {
        Body::Changes { record, state, .. } if *state != Undo::Old => Some(record.clone()),
        _ => None,
    };
    let all = seat.items().iter().rev().filter_map(|item| Some((item.id, of(&item.body)?)));
    let old: Vec<_> = all.skip(KEEP).collect();
    for (item, _) in &old {
        seat.edit(*item, |body| {
            if let Body::Changes { state, .. } = body {
                *state = Undo::Old;
            }
        });
    }
    old.into_iter().map(|(_, record)| record).collect()
}

/// The program ends. Saves the files of the tasks that were open.
pub async fn close_all(office: &Shared) {
    for id in office.ids() {
        // Another step can have the copies now. Then this waits until that step is ready.
        if let Some(alone) = office.with(&id, |s| s.undo.alone.clone()) {
            let _alone = alone.lock().await;
            close(office, &id, None).await;
        }
    }
}

/// The conversation ends, so its copies go away.
pub fn forget(office: &Office, id: &str, keeper: &mut Keeper) {
    keeper.talk += 1;
    (keeper.open, keeper.off) = (None, false);
    let (home, alone) = (home_of(office, id), keeper.alone.clone());
    // Another name first, so the next task can start with an empty folder.
    let old = home.with_file_name(format!("old-{}", random_id()));
    let renamed = std::fs::rename(&home, &old).is_ok();
    if renamed || home.exists() {
        std::thread::spawn(move || {
            let _alone = alone.blocking_lock();
            std::fs::remove_dir_all(if renamed { old } else { home })
        });
    }
}

/// Removes copies that nobody needs, and lets Git make the others small.
pub async fn tidy(office: Shared) {
    let Ok(folders) = std::fs::read_dir(office.home.join("undo")) else { return };
    for home in folders.flatten().map(|folder| folder.path()) {
        let id = home.file_name().unwrap_or_default().to_string_lossy().to_string();
        if office.with(&id, |_| ()).is_none() {
            let _ = blocking(move || std::fs::remove_dir_all(home)).await;
            continue;
        }
        // Git can remove a copy that belongs to no task.
        let _ = std::fs::remove_file(home.join("tree"));
        let mut gc = copies(&home);
        gc.args(["gc", "--auto", "--quiet"]);
        let _ = finish(gc, None, Duration::from_secs(600)).await;
    }
}

/// A call to Git that works with the copies alone. It does not need the project folder.
fn copies(home: &Path) -> std::process::Command {
    let mut command = git::program(Some(&home.display().to_string()), false);
    SETTINGS.iter().for_each(|setting| _ = command.args(["-c", setting]));
    let mut place = std::ffi::OsString::from("--git-dir=");
    place.push(home.join("git"));
    command.arg(place);
    command
}

const NO_COPY: &str = "The office does not have the copy of this task any more.";

fn read_record(home: &Path, name: &str) -> Result<Record, String> {
    let text = std::fs::read_to_string(record_path(home, name)).ok();
    text.and_then(|text| serde_json::from_str(&text).ok()).ok_or(NO_COPY.into())
}

/// The record of the task that this item is about.
fn task_of(seat: &Seat, item: u64) -> Result<(String, Undo), String> {
    let found = seat.items().iter().find_map(|i| match &i.body {
        Body::Changes { record, state, .. } if i.id == item => Some((record.clone(), *state)),
        _ => None,
    });
    found.ok_or("This task is not in the conversation.".into())
}

/// The lines that a task changed, in all files or in one. This only reads the copies, so the agent can be at
/// work, and later changes are not in it.
pub async fn look(office: &Shared, id: &str, item: u64, path: Option<&str>) -> Result<Value, String> {
    let (name, _) = office.with(id, |s| task_of(s, item)).ok_or(NO_DESK)??;
    let home = home_of(office, id);
    let record = read_record(&home, &name)?;
    let wanted = record.files.iter().filter(|change| path.is_none_or(|path| path == change.path));
    let files: Vec<&Change> = wanted.take(SHOWN).collect();

    // Two small lists with these files. A file has its number as its name, so no path can cause trouble.
    let list = |side: fn(&Change) -> &Entry| -> String {
        let entries = files.iter().map(|change| side(change)).enumerate();
        let lines = entries.filter_map(|(at, entry)| {
            let (mode, hash) = entry.split_once(' ')?;
            Some(format!("{mode} blob {hash}\t{at}\0"))
        });
        lines.chain(["\0".to_string()]).collect()
    };
    let lists = list(|change| &change.old) + &list(|change| &change.new);
    let mut make = copies(&home);
    make.args(["mktree", "-z", "--batch"]);
    let trees = finish(make, Some(&lists), LIST_TIME).await?;
    let [old, new] = trees.split_whitespace().collect::<Vec<_>>()[..] else { return Err(NO_COPY.into()) };
    let compare = |kind: &[&str]| {
        let mut command = copies(&home);
        // Git shows no lines of a file that is larger.
        command.args(["-c", "core.bigFileThreshold=1m", "diff-tree", "-r", "--no-renames", "--no-ext-diff"]);
        command.args(["--no-textconv", "--no-color", "--src-prefix=a/", "--dst-prefix=b/"]);
        command.args(kind).args([old, new]);
        finish(command, None, LIST_TIME)
    };
    // Lines that only end in another way look the same, so they are not in the lines but in a note.
    let (lines, sizes) = tokio::join!(compare(&["-p", "--ignore-cr-at-eol"]), compare(&["--numstat"]));
    let (mut lines, sizes) = (patches(&lines?), sizes_of(&sizes?));

    let mut room = ALL_LINES;
    let shown = files.iter().enumerate().map(|(at, change)| {
        let text = lines.remove(&at).unwrap_or_default();
        let size = |sign: char| text.lines().filter(|line| line.starts_with(sign)).count();
        let (added, removed) = (size('+'), size('-'));
        let note = match sizes.get(&at) {
            Some(None) => "This is not a text file, or it is larger than 1 MB.",
            Some(Some((0, 0))) if change.new.is_empty() => "The file was empty.",
            Some(Some((0, 0))) if change.old.is_empty() => "The file is empty.",
            Some(Some(_)) if text.is_empty() => "Only the ends of the lines changed.",
            Some(Some(all)) if *all != (added, removed) => "The ends of other lines changed too.",
            _ => "",
        };
        let fits = path.is_some() || text.len() <= LONG.min(room);
        if fits {
            room = room.saturating_sub(text.len());
        }
        json!({
            "path": change.path, "kind": change.kind(), "added": added, "removed": removed, "note": note,
            "lines": fits.then_some(text),
        })
    });
    Ok(json!({"files": shown.collect::<Vec<_>>(), "count": record.files.len()}))
}

/// The changed lines of each file, without the lines about the file itself.
fn patches(text: &str) -> HashMap<usize, String> {
    let mut all: HashMap<usize, String> = HashMap::new();
    let (mut file, mut head) = (None, true);
    for line in text.split_inclusive('\n') {
        // A line of a file always starts with a sign, so this can't be one.
        if let Some(names) = line.strip_prefix("diff --git a/") {
            (file, head) = (names.split(' ').next().and_then(|name| name.parse().ok()), true);
            continue;
        }
        head &= !line.starts_with("@@");
        if let (Some(file), false) = (file, head) {
            all.entry(file).or_default().push_str(line);
        }
    }
    all
}

/// The number of new and old lines of each file, or nothing when Git can't show them.
fn sizes_of(text: &str) -> HashMap<usize, Option<(usize, usize)>> {
    let size = |line: &str| {
        let mut parts = line.split('\t');
        let (added, removed, file) = (parts.next()?, parts.next()?, parts.next()?);
        Some((file.parse().ok()?, added.parse().ok().zip(removed.parse().ok())))
    };
    text.lines().filter_map(size).collect()
}

/// What the undo does with each file.
#[derive(Default)]
struct Plan {
    /// The files that change, and what they become.
    go: Vec<(String, Entry)>,
    /// You, or a later task, changed these again.
    stay: Vec<String>,
}

/// `later`: the changes after the task. `out`: the files that the office can't read now.
fn plan(files: &[Change], later: Vec<Change>, out: &[String], undone: bool) -> Plan {
    let later: HashMap<String, Entry> = later.into_iter().map(|change| (change.path, change.new)).collect();
    let mut plan = Plan::default();
    for change in files {
        let (from, to) = if undone { (&change.new, &change.old) } else { (&change.old, &change.new) };
        let now = later.get(&change.path).unwrap_or(&change.new);
        if out.contains(&change.path) || now != from && now != to {
            plan.stay.push(change.path.clone());
        } else if now != to {
            plan.go.push((change.path.clone(), to.clone()));
        }
    }
    plan
}

fn notes(record: &Record) -> Vec<String> {
    let (old, new) = (&record.old_head, &record.new_head);
    if !old.branch.is_empty() && !new.branch.is_empty() && old.branch != new.branch {
        return vec![format!(
            "The task went from the branch {} to {}. The undo does not change the branch or its commits. \
             If you want {} back, go to that branch first.",
            old.branch, new.branch, old.branch
        )];
    }
    if old.commit != new.commit {
        return vec![
            "The task changed the commits too. They stay as they are, and only the files change.".into(),
        ];
    }
    Vec::new()
}

/// Puts the files of a task back, or does the task again. With `check`, it only tells what it would do.
pub async fn step(office: &Shared, id: &str, item: u64, undone: bool, check: bool) -> Result<Value, String> {
    let alone = office.with(id, |s| s.undo.alone.clone()).ok_or(NO_DESK)?;
    let _alone = alone.lock().await;
    let (name, folder, state) = office
        .with(id, |s| {
            if s.is_busy() {
                return Err(format!(
                    "{} is at work. Wait until the work is ready, or stop it.",
                    s.desk.setup.name
                ));
            }
            let (record, state) = task_of(s, item)?;
            Ok((record, s.desk.setup.folder.clone(), state))
        })
        .ok_or(NO_DESK)??;
    if state == (if undone { Undo::Undone } else { Undo::Done }) {
        return Err("This is done already.".into());
    }
    if let Some(other) = office.busy_near(&folder, id) {
        return Err(format!("{other} works in the same folder now. Wait until that work is ready."));
    }
    let home = home_of(office, id);
    let record = read_record(&home, &name)?;

    let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
    let store = Store::open(home.clone(), &folder, record.top.clone()).await?;
    std::fs::write(home.join("ignored"), record.ignored.join("\n")).map_err(disk)?;
    let now = store.save().await?;
    let later = store.compare(&record.new, &now.tree).await?;
    let Plan { go, mut stay } = plan(&record.files, later, &now.out, undone);
    let shown = |files: &[(String, Entry)]| -> Vec<Value> {
        let kind = |entry: &Entry| if entry.is_empty() { "removed" } else { "restored" };
        files.iter().take(SHOWN).map(|(path, to)| json!({"path": path, "kind": kind(to)})).collect()
    };
    if check {
        let notes = if undone { notes(&record) } else { Vec::new() };
        let count = stay.len();
        stay.truncate(SHOWN);
        return Ok(json!({
            "files": shown(&go), "count": go.len(), "stay": stay, "stayCount": count, "notes": notes,
        }));
    }

    if go.is_empty() && !stay.is_empty() {
        return Err("All files of this task changed later, so the office did not change them.".into());
    }
    let (mut failed, mut done) = (Vec::new(), Vec::new());
    if !go.is_empty() {
        // The files as they are now can differ from both copies. Keep them until the end of this step.
        let safe = format!("now-{name}");
        let _ = store.forget(std::slice::from_ref(&safe)).await;
        store.keep(&safe, &now.tree, &now.tree).await?;
        stay.extend(store.put(&go).await?);
        let after = store.save().await?;
        let to = if undone { &record.old } else { &record.new };
        let wrong = store.compare(to, &after.tree).await?;
        let wrong: HashSet<&String> = wrong.iter().map(|change| &change.path).chain(&after.out).collect();
        for (path, _) in &go {
            if wrong.contains(path) { failed.push(path.clone()) } else { done.push(path.clone()) }
        }
        stay.retain(|path| !failed.contains(path));
        store.forget(&[safe]).await;
    }
    office.with(id, |s| {
        if failed.is_empty() {
            s.edit(item, |body| {
                if let Body::Changes { state, .. } = body {
                    *state = if undone { Undo::Undone } else { Undo::Done };
                }
            });
        }
        if !done.is_empty() {
            remember(
                &mut s.desk.news,
                News { record: name.clone(), undone, count: done.len(), files: done.clone() },
            );
        }
    });
    office.look_again(id);
    office.save_talk(id);
    office.save();
    Ok(json!({"count": done.len(), "stay": stay, "failed": failed}))
}

/// An undo and a redo before your next message are no news for the agent.
fn remember(all: &mut Vec<News>, mut news: News) {
    news.files.truncate(40);
    let before = all.len();
    all.retain(|old| {
        (&old.record, &old.files, old.count) != (&news.record, &news.files, news.count)
            || old.undone == news.undone
    });
    if all.len() == before {
        all.push(news);
    }
}

/// Adds the news about the files to a message for the agent.
pub fn with_news(text: &str, all: Vec<News>) -> String {
    let mut text = text.to_string();
    for News { undone, files, count, .. } in all {
        let more =
            if count > files.len() { format!(" and {} more", count - files.len()) } else { String::new() };
        let what = match undone {
            true => {
                "I took back changes that you made earlier. These files are again as they were before them"
            }
            false => "I put back changes that you made earlier. These files have them again",
        };
        text.push_str(&format!(
            "\n\n(A note about the project: {what}: {}{more}. Read such a file again before you change it.)",
            files.join(", ")
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::{Delivery, Origin, Setup};
    use std::fs::{create_dir_all, read_to_string, remove_dir_all, write};

    struct Room {
        office: Shared,
        id: String,
        folder: PathBuf,
    }

    impl Room {
        fn new() -> Self {
            let home = std::env::temp_dir().join(format!("office-undo-{}", random_id()));
            let folder = home.join("project");
            create_dir_all(&folder).unwrap();
            let office = Office::open(home, 0).unwrap();
            let name = |name: &str| Setup { name: name.into(), model: "test".into(), ..Setup::default() };
            let setup = Setup { folder: folder.display().to_string(), access: Access::All, ..name("Sam") };
            let id = office.add_desk(setup).unwrap();
            Self { office, id, folder }
        }

        /// Does the work of a task, and gives the item with the changes.
        async fn task(&self, work: impl FnOnce(&Path)) -> Option<u64> {
            let last = |s: &mut Seat| {
                let mut all = s.items().iter().rev();
                all.find(|i| matches!(i.body, Body::Changes { .. })).map(|i| i.id)
            };
            let known = self.office.with(&self.id, last).unwrap();
            let turn = self.office.with(&self.id, |s| {
                let text = "Do the work".to_string();
                let (delivery, origin, files) = (Delivery::Sent, Origin::Direct, Vec::new());
                s.push(Body::User { text, delivery, from: None, origin, files });
                s.begin_if_idle().unwrap()
            });
            before(&self.office, &self.id, turn.unwrap()).await;
            work(&self.folder);
            self.office.finish(&self.id, turn.unwrap());
            close_all(&self.office).await;
            self.office.with(&self.id, last).unwrap().filter(|item| Some(*item) != known)
        }

        async fn step(&self, item: u64, undone: bool) -> Result<Value, String> {
            step(&self.office, &self.id, item, undone, false).await
        }

        fn file(&self, path: &str) -> Option<String> {
            read_to_string(self.folder.join(path)).ok()
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = remove_dir_all(&self.office.home);
        }
    }

    #[tokio::test]
    async fn an_undo_puts_back_changed_new_and_deleted_files() {
        let room = Room::new();
        for (path, text) in
            [("a.txt", "a\r\n"), ("gone.txt", "back"), ("thing", "a file"), ("same.txt", "same")]
        {
            write(room.folder.join(path), text).unwrap();
        }
        let item = room.task(|folder| {
            write(folder.join("a.txt"), "b\n").unwrap();
            std::fs::remove_file(folder.join("gone.txt")).unwrap();
            std::fs::remove_file(folder.join("thing")).unwrap();
            create_dir_all(folder.join("thing/deep")).unwrap();
            write(folder.join("thing/deep/new.txt"), "new").unwrap();
        });
        let item = item.await.unwrap();
        let plan = step(&room.office, &room.id, item, true, true).await.unwrap();
        assert_eq!((plan["count"].as_u64(), plan["stayCount"].as_u64()), (Some(4), Some(0)));
        assert_eq!(room.file("a.txt").unwrap(), "b\n");

        assert_eq!(room.step(item, true).await.unwrap()["count"], 4);
        assert_eq!(room.file("a.txt").unwrap(), "a\r\n");
        assert_eq!((room.file("gone.txt"), room.file("thing")), (Some("back".into()), Some("a file".into())));
        assert!(room.step(item, true).await.is_err());

        assert_eq!(room.step(item, false).await.unwrap()["count"], 4);
        assert_eq!((room.file("gone.txt"), room.file("thing/deep/new.txt")), (None, Some("new".into())));
        // The agent knows nothing of an undo that you took back.
        assert!(room.office.with(&room.id, |s| s.desk.news.is_empty()).unwrap());
    }

    #[tokio::test]
    async fn you_can_look_at_the_lines_of_a_task() {
        let room = Room::new();
        let long = "a long line\n".repeat(LONG / 10);
        for (path, text) in [
            ("both.txt", "one\r\ntwo\r\nsame\r\n"),
            ("ends.txt", "one\r\ntwo\r\n"),
            ("gone.txt", "diff --git a/0 b/0\n@@ no\n"),
            ("long.txt", ""),
            ("picture", "a\0b"),
        ] {
            write(room.folder.join(path), text).unwrap();
        }
        let item = room.task(|folder| {
            write(folder.join("both.txt"), "one\nthree\nsame\n").unwrap();
            write(folder.join("ends.txt"), "one\ntwo\n").unwrap();
            std::fs::remove_file(folder.join("gone.txt")).unwrap();
            write(folder.join("long.txt"), &long).unwrap();
            write(folder.join("picture"), "a\0c").unwrap();
            create_dir_all(folder.join("new é")).unwrap();
            write(folder.join("new é/a b.txt"), "hello").unwrap();
            write(folder.join("new é/empty"), "").unwrap();
        });
        let item = item.await.unwrap();
        // Later changes are not in it, also when the folder is not there any more.
        remove_dir_all(&room.folder).unwrap();
        let seen = look(&room.office, &room.id, item, None).await.unwrap();
        let about = |file: &Value| {
            let text = |key: &str| file[key].as_str().unwrap_or("-").to_string();
            let size = (file["added"].as_u64().unwrap(), file["removed"].as_u64().unwrap());
            (text("path"), text("kind"), size, text("lines"), text("note"))
        };
        let files: Vec<_> = seen["files"].as_array().unwrap().iter().map(about).collect();
        let file = |path: &str, kind: &str, size: (u64, u64), lines: &str, note: &str| {
            (path.to_string(), kind.to_string(), size, lines.to_string(), note.to_string())
        };
        let many = (LONG / 10) as u64;
        assert_eq!(
            files,
            [
                file(
                    "both.txt",
                    "changed",
                    (1, 1),
                    "@@ -1,3 +1,3 @@\n one\n-two\r\n+three\n same\n",
                    "The ends of other lines changed too."
                ),
                file("ends.txt", "changed", (0, 0), "", "Only the ends of the lines changed."),
                file("gone.txt", "deleted", (0, 2), "@@ -1,2 +0,0 @@\n-diff --git a/0 b/0\n-@@ no\n", ""),
                file("long.txt", "changed", (many, 0), "-", ""),
                file(
                    "new é/a b.txt",
                    "new",
                    (1, 0),
                    "@@ -0,0 +1 @@\n+hello\n\\ No newline at end of file\n",
                    ""
                ),
                file("new é/empty", "new", (0, 0), "", "The file is empty."),
                file("picture", "changed", (0, 0), "", "This is not a text file, or it is larger than 1 MB."),
            ]
        );
        assert_eq!(seen["count"], 7);

        let one = look(&room.office, &room.id, item, Some("long.txt")).await.unwrap();
        assert_eq!(one["files"].as_array().unwrap().len(), 1);
        assert!(one["files"][0]["lines"].as_str().unwrap().len() > long.len());
        assert!(look(&room.office, &room.id, item + 1, None).await.is_err());
        // A new conversation removes the copies.
        remove_dir_all(home_of(&room.office, &room.id)).unwrap();
        assert_eq!(look(&room.office, &room.id, item, None).await.unwrap_err(), NO_COPY);
    }

    #[tokio::test]
    async fn an_undo_leaves_your_own_later_work() {
        let room = Room::new();
        write(room.folder.join("dir"), "a file").unwrap();
        write(room.folder.join("mine.txt"), "1").unwrap();
        let item = room.task(|folder| {
            std::fs::remove_file(folder.join("dir")).unwrap();
            write(folder.join("mine.txt"), "2").unwrap();
            write(folder.join("new.txt"), "new").unwrap();
        });
        let item = item.await.unwrap();
        // The place of the old file is a folder now, and it has your work in it.
        create_dir_all(room.folder.join("dir")).unwrap();
        write(room.folder.join("dir/yours.txt"), "yours").unwrap();
        write(room.folder.join("mine.txt"), "3").unwrap();
        let answer = room.step(item, true).await.unwrap();
        assert_eq!((&answer["stay"], &answer["failed"]), (&json!(["mine.txt"]), &json!(["dir"])));
        assert_eq!(
            (room.file("mine.txt"), room.file("dir/yours.txt")),
            (Some("3".into()), Some("yours".into()))
        );
        assert_eq!(room.file("new.txt"), None);
        let news = room.office.with(&room.id, |s| with_news("Hi", s.desk.news.clone())).unwrap();
        assert!(news.starts_with("Hi\n\n(") && news.contains("before them: new.txt."), "{news}");
    }

    #[tokio::test]
    async fn a_task_without_changes_has_no_undo() {
        let room = Room::new();
        write(room.folder.join("a.txt"), "a").unwrap();
        assert_eq!(room.task(|_| ()).await, None);
        // The office saves nothing for an agent that only reads.
        let mut setup = room.office.with(&room.id, |s| s.desk.setup.clone()).unwrap();
        setup.access = Access::Read;
        room.office.change_desk(&room.id, setup).unwrap();
        assert_eq!(room.task(|folder| write(folder.join("a.txt"), "b").unwrap()).await, None);
    }

    #[tokio::test]
    async fn the_oldest_tasks_lose_their_undo() {
        let room = Room::new();
        let old = room.office.with(&room.id, |s| {
            for number in 0..KEEP + 2 {
                let (task, record) = (String::new(), format!("task {number}"));
                s.push(Body::Changes { task, record, count: 0, files: Vec::new(), state: Undo::Done });
            }
            (too_old(s), too_old(s), s.items()[1].id)
        });
        let (old, again, item) = old.unwrap();
        assert_eq!((old, again), (vec!["task 1".to_string(), "task 0".to_string()], Vec::new()));
        assert!(room.step(item, true).await.is_err());
    }

    #[test]
    fn a_later_change_stays() {
        let change =
            |path: &str, old: &str, new: &str| Change { path: path.into(), old: old.into(), new: new.into() };
        let files =
            [change("a", "1", "2"), change("b", "", "2"), change("c", "1", ""), change("d", "1", "2")];
        let later = || vec![change("a", "2", "3"), change("c", "", "1"), change("other", "", "9")];
        let Plan { go, stay } = plan(&files, later(), &["d".into()], true);
        assert_eq!(go, [("b".to_string(), String::new())]);
        assert_eq!(stay, ["a", "d"]);
        let Plan { go, stay } = plan(&files, later(), &[], false);
        assert_eq!((go, stay), (vec![("c".to_string(), String::new())], vec!["a".to_string()]));
    }

    #[test]
    fn special_letters_in_a_path_are_no_pattern() {
        assert_eq!(pattern("app/", "a [x]!.log/"), "/app/a\\ \\[x\\]\\!.log/\n");
    }
}
