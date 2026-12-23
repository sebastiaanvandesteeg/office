//! Git for the agents and for you: the state of a repository, the steps in it, and its pipelines.
//!
//! The office runs the program git. The settings of a repository can start other programs, also when you only
//! look at the state. So the office turns off the settings that a look would use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::accounts::{self, Account};
use crate::desk::{Access, cut};
use crate::hosts::{self, Pipeline, Place, Problem, Request, overall};
use crate::office::{NO_DESK, Shared};
use crate::tools;

/// The tool with which an agent looks at the pipelines.
pub const PIPELINES: &str = "pipelines";
/// The value of the setting "account" for a project without one.
const OFF: &str = "off";

const LOOK_TIME: Duration = Duration::from_secs(10);
/// A commit can start your own checks, and a push can be large.
const STEP_TIME: Duration = Duration::from_secs(300);
/// How often the office asks the server, when a pipeline runs and when none runs.
const SOON: Duration = Duration::from_secs(15);
const LATER: Duration = Duration::from_secs(60);
const MAX_CHANGES: usize = 300;
const MAX_DIFF: usize = 60_000;

/// What the window always shows about the repository of an agent.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// The branch, or the start of the commit when there is no branch.
    pub branch: String,
    pub detached: bool,
    /// The branch that the others start from. Empty when Git does not tell it.
    pub main: String,
    pub changes: usize,
    /// The same branch on the server, such as "origin/main".
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub place: Option<Place>,
    pub web: String,
    /// The id of the account that reads the pipelines.
    pub account: String,
    pub pipeline: Option<Pipeline>,
    pub request: Option<Request>,
    pub problem: String,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct Change {
    pub path: String,
    /// "new", "changed", "deleted", "renamed" or "conflict".
    pub kind: &'static str,
}

/// The state that `git status` gives.
#[derive(Clone, PartialEq, Debug, Default)]
struct State {
    branch: String,
    commit: String,
    upstream: String,
    ahead: u32,
    behind: u32,
    changes: Vec<Change>,
}

/// The pipelines of one agent, and when the server gave them.
pub struct Pipes {
    at: Instant,
    /// The branch and its state. With another one, the pipelines are old.
    of: String,
    list: Vec<Pipeline>,
    request: Option<Request>,
    problem: String,
}

/// The folder that has the repository, when the project is in one.
pub fn root_of(folder: &Path) -> Option<PathBuf> {
    folder.ancestors().find(|path| path.join(".git").exists()).map(PathBuf::from)
}

/// Starts of a call to git. `ask`: it can open a window in which you sign in, because you started this step.
pub fn program(folder: Option<&str>, ask: bool) -> std::process::Command {
    let mut command = std::process::Command::new(tools::find_program("git").unwrap_or("git".into()));
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_ASKPASS", "SSH_ASKPASS", "GIT_PAGER"] {
        command.env_remove(name);
    }
    command.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true").env("LC_ALL", "C.UTF-8");
    if !ask {
        command.env("GCM_INTERACTIVE", "never");
    }
    command.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.quotePath=false",
        "-c",
        "log.showSignature=false",
    ]);
    command.args(["--no-pager", "--no-optional-locks"]);
    command
}

async fn git(folder: &str, arguments: &[&str], time: Duration, ask: bool) -> Result<String, String> {
    let mut command = program(Some(folder), ask);
    command.args(arguments);
    let (status, output, errors) = tools::finish(command, time).await.map_err(|_| "Can't start Git.")?;
    match status {
        None => Err("Git took too long, so the office stopped it.".into()),
        Some(status) if status.success() => {
            // Git writes its news in the errors, also when all is good.
            Ok(if output.is_empty() { errors } else { output })
        }
        Some(_) => {
            let text = if errors.trim().is_empty() { output } else { errors };
            Err(cut(text.trim(), 3000))
        }
    }
}

async fn read(folder: &str, arguments: &[&str]) -> Result<String, String> {
    git(folder, arguments, LOOK_TIME, false).await
}

/// The place of the project in its history.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Head {
    pub commit: String,
    pub branch: String,
}

/// Both parts are empty without a commit.
pub async fn head(folder: &str) -> Head {
    let arguments = ["rev-parse", "--revs-only", "HEAD", "--symbolic-full-name", "HEAD"];
    let text = read(folder, &arguments).await.unwrap_or_default();
    let mut lines = text.lines();
    let commit = lines.next().filter(|line| line.len() >= 40 && line.chars().all(|c| c.is_ascii_hexdigit()));
    let branch = lines.next().and_then(|line| line.strip_prefix("refs/heads/"));
    Head { commit: commit.unwrap_or("").into(), branch: branch.unwrap_or("").into() }
}

/// The lines of the exclude file of a repository. It does the same as a .gitignore.
pub async fn excludes(folder: &str) -> String {
    let place = read(folder, &["rev-parse", "--git-path", "info/exclude"]).await.unwrap_or_default();
    std::fs::read_to_string(Path::new(folder).join(place)).unwrap_or_default()
}

/// The files that are in the repository, although a .gitignore or one of these patterns names them.
pub async fn known_but_ignored(folder: &str, patterns: &[&str]) -> Vec<String> {
    let mut arguments = vec!["ls-files", "-z", "-c", "-i", "--exclude-standard"];
    arguments.extend(patterns.iter().flat_map(|pattern| ["-x", pattern]));
    let text = read(folder, &arguments).await.unwrap_or_default();
    // Without a file, the text can be a warning.
    text.split_inclusive('\0').filter_map(|path| path.strip_suffix('\0')).map(String::from).collect()
}

fn parse(text: &str) -> State {
    let mut state = State::default();
    let mut entries = text.split('\0');
    while let Some(entry) = entries.next() {
        // The path is the last field, and it can have spaces.
        let after = |fields: usize| entry.splitn(fields + 1, ' ').nth(fields).unwrap_or("").to_string();
        let mut add = |path: String, kind| state.changes.push(Change { path, kind });
        match entry.split(' ').next().unwrap_or("") {
            "#" => {
                let value = after(2);
                match entry.split(' ').nth(1).unwrap_or("") {
                    "branch.oid" if value != "(initial)" => state.commit = value,
                    "branch.head" if value != "(detached)" => state.branch = value,
                    "branch.upstream" => state.upstream = value,
                    "branch.ab" => {
                        let number = |sign: char| {
                            value
                                .split(' ')
                                .find_map(|part| part.strip_prefix(sign)?.parse().ok())
                                .unwrap_or(0)
                        };
                        (state.ahead, state.behind) = (number('+'), number('-'));
                    }
                    _ => {}
                }
            }
            "1" => {
                let kinds = entry.split(' ').nth(1).unwrap_or("");
                let kind = match kinds {
                    kinds if kinds.contains('D') => "deleted",
                    kinds if kinds.contains('A') => "new",
                    _ => "changed",
                };
                add(after(8), kind);
            }
            "2" => {
                add(after(9), "renamed");
                // The old name is an entry of its own.
                entries.next();
            }
            "u" => add(after(10), "conflict"),
            "?" => add(after(1), "new"),
            _ => {}
        }
    }
    state
}

async fn state(folder: &str) -> Result<State, String> {
    let arguments = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal"];
    Ok(parse(&read(folder, &arguments).await?))
}

/// The address of the remote. The one of the branch goes first.
async fn remote(folder: &str, upstream: &str) -> Option<(String, String)> {
    let names = read(folder, &["remote"]).await.ok()?;
    let names: Vec<&str> = names.lines().collect();
    let own =
        names.iter().find(|name| upstream.strip_prefix(**name).is_some_and(|rest| rest.starts_with('/')));
    let name = own.or(names.iter().find(|name| **name == "origin")).or(names.first())?;
    let url = read(folder, &["remote", "get-url", "--", name]).await.ok()?;
    Some((name.to_string(), url.trim().to_string()))
}

/// The branch that the others start from.
async fn main_branch(folder: &str, remote: &str) -> String {
    let head = format!("refs/remotes/{remote}/HEAD");
    if let Ok(name) = read(folder, &["symbolic-ref", "--short", &head]).await
        && let Some(name) = name.trim().strip_prefix(&format!("{remote}/"))
    {
        return name.to_string();
    }
    for name in ["main", "master", "develop"] {
        if read(folder, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).await.is_ok() {
            return name.to_string();
        }
    }
    String::new()
}

/// The account for a repository. You chose it, or it is the one for the same server.
fn account_for(accounts: &[Account], wanted: &str, place: &Place) -> Option<Account> {
    let mut fitting = accounts.iter().filter(|account| account.fits(place));
    match wanted {
        OFF => None,
        "" => fitting.next().cloned(),
        id => fitting.find(|account| account.id == id).cloned(),
    }
}

/// Asks the server something. When it does not accept the login, Git can have a newer one.
/// A macro, because a function can't take such a call and still run on each thread.
macro_rules! with_login {
    ($office:expr, $account:expr, |$server:ident| $ask:expr) => {{
        let mut answer = Err(Problem::Login);
        for again in [false, true] {
            answer = match accounts::key($office, $account, again).await {
                Ok(key) => {
                    let $server = $account.server($office, &key);
                    $ask.await
                }
                Err(text) => Err(Problem::Other(text)),
            };
            if !matches!(answer, Err(Problem::Login)) {
                break;
            }
        }
        answer.map_err(|problem| why(problem, $account))
    }};
}

fn why(problem: Problem, account: &Account) -> String {
    let Account { host, name, .. } = account;
    match problem {
        Problem::Login => format!("The login for {host} does not work now. Connect the account again."),
        Problem::Missing => format!("{host} does not show this to {name}."),
        Problem::Other(text) => text,
    }
}

/// What is in a folder, for a form in which you choose one.
pub async fn look(office: &Shared, folder: &str) -> Option<Look> {
    root_of(Path::new(folder))?;
    let state = match state(folder).await {
        Ok(state) => state,
        Err(problem) => return Some(Look { problem, ..Look::default() }),
    };
    let accounts = office.accounts();
    let known: Vec<_> = accounts.iter().map(|a| (a.host.clone(), a.provider)).collect();
    let remote = remote(folder, &state.upstream).await;
    let place = remote.as_ref().and_then(|(_, url)| Place::of(url, &known));
    let main = main_branch(folder, remote.as_ref().map_or("origin", |(name, _)| name)).await;
    let detached = state.branch.is_empty();
    Some(Look {
        branch: if detached { state.commit.chars().take(8).collect() } else { state.branch },
        detached,
        main,
        changes: state.changes.len(),
        upstream: state.upstream,
        ahead: state.ahead,
        behind: state.behind,
        web: place.as_ref().map(Place::web).unwrap_or_default(),
        place,
        ..Look::default()
    })
}

/// Looks at the repository of an agent, and asks the server for the pipelines when it is time.
pub async fn look_at(office: &Shared, id: &str) {
    let Some((folder, wanted)) =
        office.with(id, |s| (s.desk.setup.folder.clone(), s.desk.setup.account.clone()))
    else {
        return;
    };
    let mut look = look(office, &folder).await;
    if let Some(look) = &mut look
        && let Some(place) = look.place.clone()
        && let Some(account) = account_for(&office.accounts(), &wanted, &place)
    {
        look.account = account.id.clone();
        if !look.detached && !look.branch.is_empty() {
            ask_server(office, id, &account, &place, look).await;
        }
    }
    office.with(id, |s| {
        // The settings can be different by now. Then the next look is right.
        if s.desk.setup.folder == folder && s.git != look {
            s.git = look;
            s.show();
        }
    });
}

async fn ask_server(office: &Shared, id: &str, account: &Account, place: &Place, look: &mut Look) {
    let of = format!("{} {} {} {} {}", account.id, place.path, look.branch, look.upstream, look.ahead);
    let fresh = office.pipes.lock().unwrap().get(id).is_some_and(|pipes| {
        let wait = if pipes.list.iter().any(|p| p.state.is_open()) { SOON } else { LATER };
        pipes.of == of && pipes.at.elapsed() < wait
    });
    if !fresh {
        let found = with_login!(office, account, |server| server.pipelines(place, &look.branch));
        let (list, request, problem) = match found {
            Ok((list, request)) => (list, request, String::new()),
            Err(problem) => (Vec::new(), None, problem),
        };
        let pipes = Pipes { at: Instant::now(), of, list, request, problem };
        office.pipes.lock().unwrap().insert(id.to_string(), pipes);
    }
    if let Some(pipes) = office.pipes.lock().unwrap().get(id) {
        look.pipeline = overall(&pipes.list).cloned();
        look.request = pipes.request.clone();
        look.problem = pipes.problem.clone();
    }
}

/// Looks at the repositories while a window is open.
pub async fn keep_looking(office: Shared) {
    loop {
        tokio::select! {
            () = office.git_changed.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(3)) => {}
        }
        for id in office.due_for_git() {
            look_at(&office, &id).await;
        }
    }
}

fn folder_of(office: &Shared, id: &str) -> Result<String, String> {
    let folder = office.with(id, |s| s.desk.setup.folder.clone()).ok_or(NO_DESK)?;
    root_of(Path::new(&folder)).ok_or("The project folder is not a Git repository.")?;
    Ok(folder)
}

/// Everything for the page "git" of an agent.
pub async fn page(office: &Shared, id: &str) -> Result<Value, String> {
    let folder = folder_of(office, id)?;
    look_at(office, id).await;
    let look = office.with(id, |s| s.git.clone()).flatten();
    let (state, branches, commits) =
        tokio::join!(state(&folder), branches(&folder), read(&folder, &["log", "-n", "12", COMMITS]));
    let state = state?;
    let commits = commits.unwrap_or_default();
    let commits = commits.lines().filter_map(|line| {
        let mut fields = line.split('\0');
        let (hash, who, at) = (fields.next()?, fields.next()?, fields.next()?.parse::<u64>().ok()?);
        Some(json!({"hash": hash, "who": who, "at": at * 1000, "text": fields.next()?}))
    });
    let pipelines = office.pipes.lock().unwrap().get(id).map(|p| p.list.clone()).unwrap_or_default();
    let look = look.unwrap_or_default();
    let new_request = look.place.as_ref().filter(|_| !look.upstream.is_empty() && look.branch != look.main);
    let new_request = new_request.and_then(|place| place.new_request(&look.branch));
    Ok(json!({
        "look": look,
        "root": root_of(Path::new(&folder)),
        "count": state.changes.len(),
        "changes": state.changes.iter().take(MAX_CHANGES).collect::<Vec<_>>(),
        "branches": branches,
        "commits": commits.collect::<Vec<_>>(),
        "pipelines": if look.account.is_empty() { Vec::new() } else { pipelines },
        "newRequest": new_request,
    }))
}

const COMMITS: &str = "--format=%h%x00%an%x00%at%x00%s";

/// The branches, the newest first. A branch of the server is in the list when you do not have it yet.
async fn branches(folder: &str) -> Vec<String> {
    let format = "--format=%(refname)";
    let list = ["for-each-ref", format, "--sort=-committerdate", "refs/heads", "refs/remotes"];
    let text = read(folder, &list).await.unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    let own = text.lines().filter_map(|line| line.strip_prefix("refs/heads/"));
    let others = text.lines().filter_map(|line| line.strip_prefix("refs/remotes/")?.split_once('/'));
    for name in own.chain(others.map(|(_, name)| name).filter(|name| *name != "HEAD")) {
        if names.len() < 200 && !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// The changes since the last commit, in one file or in all files.
pub async fn diff(folder: &str, path: &str) -> Result<String, String> {
    let has_commit = read(folder, &["rev-parse", "--verify", "--quiet", "HEAD"]).await.is_ok();
    let mut arguments = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-color"];
    arguments.push(if has_commit { "HEAD" } else { "--cached" });
    arguments.push("--");
    // The paths of the state start at the top of the repository, and the project can be deeper.
    let place = format!(":(top,literal){path}");
    if !path.is_empty() {
        arguments.push(&place);
    }
    let mut text = read(folder, &arguments).await?;
    let new = state(folder).await?.changes.into_iter().filter(|c| c.kind == "new");
    if path.is_empty() {
        let names: Vec<_> =
            new.map(|c| c.path).filter(|path| !text.contains(&format!("+++ b/{path}\n"))).collect();
        if !names.is_empty() {
            text.push_str(&format!("\nNew files, not in Git yet:\n{}", names.join("\n")));
        }
    } else if text.is_empty() {
        // Git does not know a new file yet, so all its lines are new.
        let root = root_of(Path::new(folder)).unwrap_or_default();
        let full = tools::in_project(&root, path)?;
        let bytes = std::fs::read(full).map_err(|e| format!("Can't read {path}: {e}"))?;
        if bytes.iter().take(8000).any(|byte| *byte == 0) {
            return Ok(format!("{path} is not a text file."));
        }
        text = String::from_utf8_lossy(&bytes).lines().map(|line| format!("+{line}\n")).collect();
    }
    Ok(cut(&text, MAX_DIFF))
}

/// A step that changes something.
#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Step {
    Switch { branch: String },
    New { branch: String },
    Commit { message: String },
    Fetch,
    Pull,
    Push,
}

impl Step {
    /// The files in the folder can change, so the agent must not work at the same time.
    pub fn needs_rest(&self) -> bool {
        !matches!(self, Self::Fetch | Self::Push)
    }
}

async fn check_name(folder: &str, name: &str) -> Result<(), String> {
    let good = !name.starts_with('-') && read(folder, &["check-ref-format", "--branch", name]).await.is_ok();
    if good { Ok(()) } else { Err(format!("This is not a good name for a branch: {name}")) }
}

/// Does a step. `ask`: you started it yourself, so Git can open a window in which you sign in.
pub async fn run(folder: &str, step: &Step, ask: bool) -> Result<String, String> {
    match step {
        Step::Switch { branch } => {
            let branch = branch.trim();
            check_name(folder, branch).await?;
            git(folder, &["switch", branch], STEP_TIME, ask).await?;
            Ok(format!("The branch is {branch} now."))
        }
        Step::New { branch } => {
            let branch = branch.trim();
            check_name(folder, branch).await?;
            git(folder, &["switch", "-c", branch], STEP_TIME, ask).await?;
            Ok(format!("The new branch {branch} starts here."))
        }
        Step::Commit { message } => {
            if message.trim().is_empty() {
                return Err("Write what this commit changes.".into());
            }
            git(folder, &["add", "--all"], STEP_TIME, ask).await?;
            git(folder, &["commit", "-m", message.trim()], STEP_TIME, ask).await
        }
        Step::Fetch => {
            git(folder, &["fetch"], STEP_TIME, ask).await.map(|_| "You have the news of the server.".into())
        }
        // Without a merge, so that nobody has to solve a conflict half way.
        Step::Pull => git(folder, &["pull", "--ff-only"], STEP_TIME, ask).await,
        Step::Push => {
            let state = state(folder).await?;
            if state.branch.is_empty() {
                return Err("There is no branch to push. Make a branch first.".into());
            }
            if state.upstream.is_empty() {
                let (name, _) = remote(folder, "").await.ok_or("This repository has no server.")?;
                return git(folder, &["push", "--set-upstream", &name, "HEAD"], STEP_TIME, ask).await;
            }
            git(folder, &["push"], STEP_TIME, ask).await
        }
    }
}

/// What an agent in a repository must know.
pub fn rules(look: &Look, access: Access) -> String {
    let place = look.place.as_ref();
    let place = place.map(|p| format!(" on {} ({})", p.provider.name(), p.path)).unwrap_or_default();
    let mut text = format!("This project is a Git repository{place}.");
    if access == Access::Read {
        return text;
    }
    let main = if look.main.is_empty() { "main" } else { &look.main };
    text.push_str(&format!(
        "\n- Look at the current branch before you change files. If it is {main}, make a new branch first, with a \
         short name that fits the work. Work on {main} itself only when the user asks for that.\n\
         - Commit and push only when the user asks for it. Write in a commit message what changes.\n\
         - Never force a push, never change commits that are on the server, and never throw away changes that you \
         did not make.\n\
         - After a push, use the tool {PIPELINES} to see how the pipeline does. When a job fails, read its log \
         and tell the user the cause."
    ));
    text
}

/// If the folder is in a repository, when the office did not look at it yet.
pub fn quick(folder: &str) -> Option<Look> {
    root_of(Path::new(folder)).map(|_| Look::default())
}

pub fn pipelines_about() -> &'static str {
    "Shows the pipelines of the current branch on the server, with their jobs. With the id of a job, it shows the \
     end of the log of that job."
}

pub fn pipelines_input() -> Value {
    json!({"type": "object", "properties": {
        "job": {"type": "string", "description": "The id of a job, to read its log"},
    }})
}

/// The answer to an agent that asks for the pipelines.
pub async fn pipelines(office: &Shared, id: &str, input: &Value) -> Result<String, String> {
    look_at(office, id).await;
    let look = office.with(id, |s| s.git.clone()).flatten();
    let look = look.ok_or("The project folder is not a Git repository.")?;
    let place = look.place.clone().ok_or("This repository has no server that the office knows.")?;
    let account = office.accounts().into_iter().find(|a| a.id == look.account).ok_or(
        "No account is connected to this project, so you can't see the pipelines. The user can connect one in the \
         settings of this agent, at Project.",
    )?;
    if let Some(job) = input["job"].as_str().filter(|job| !job.is_empty()) {
        return with_login!(office, &account, |server| server.log(&place, job));
    }
    if !look.problem.is_empty() {
        return Err(look.problem);
    }
    let list = office.pipes.lock().unwrap().get(id).map(|p| p.list.clone()).unwrap_or_default();
    let mut text = format!("Branch: {}\n", look.branch);
    if let Some(request) = &look.request {
        text.push_str(&format!("Merge request: {} {} {}\n", request.number, request.title, request.url));
    }
    if look.ahead > 0 {
        text.push_str(&format!("Commits that are not on the server yet: {}\n", look.ahead));
    }
    let Some(newest) = list.first() else { return Ok(text + "There are no pipelines for this branch.") };
    for pipeline in &list {
        let Pipeline { name, state, commit, at, url, .. } = pipeline;
        let commit: String = commit.chars().take(8).collect();
        text.push_str(&format!("\n{name}: {}, commit {commit}, {at}, {url}", state.words()));
        // The jobs of older commits say nothing about the work now.
        if pipeline.commit == newest.commit {
            let jobs = with_login!(office, &account, |server| server.jobs(&place, &pipeline.id))?;
            for job in jobs {
                let stage = if job.stage.is_empty() { String::new() } else { format!("{} / ", job.stage) };
                text.push_str(&format!("\n  - {stage}{}: {} (job {})", job.name, job.state.words(), job.id));
            }
        }
    }
    Ok(text)
}

/// The jobs of a pipeline, for the page "git".
pub async fn jobs(office: &Shared, id: &str, pipeline: &str) -> Result<Vec<hosts::Job>, String> {
    let look = office.with(id, |s| s.git.clone()).flatten().unwrap_or_default();
    let place = look.place.clone().unwrap_or_default();
    let account = office.accounts().into_iter().find(|a| a.id == look.account);
    let account = account.ok_or("No account is connected to this project.")?;
    with_login!(office, &account, |server| server.jobs(&place, pipeline))
}

// The tools of a local agent. The other agents use git in their own terminal.

/// The tools with their description and input.
pub fn tools(access: Access) -> Vec<(&'static str, &'static str, Value)> {
    let text = |about: &str| json!({"type": "string", "description": about});
    let object =
        |fields: Value, needs: &[&str]| json!({"type": "object", "properties": fields, "required": needs});
    let mut list = vec![
        (
            "git_status",
            "Shows the Git branch, the changed files and the last commits.",
            object(json!({}), &[]),
        ),
        (
            "git_diff",
            "Shows the changes since the last commit.",
            object(json!({"path": text("One file. Leave it out for all files.")}), &[]),
        ),
        (PIPELINES, pipelines_about(), pipelines_input()),
    ];
    if access != Access::Read {
        list.extend([
            (
                "git_switch",
                "Goes to another Git branch, or makes a new one.",
                object(
                    json!({"branch": text("Name of the branch"),
                        "new": {"type": "boolean", "description": "Make this branch"}}),
                    &["branch"],
                ),
            ),
            (
                "git_commit",
                "Commits all changes in the project.",
                object(json!({"message": text("What the commit changes")}), &["message"]),
            ),
            (
                "git_sync",
                "Gets commits from the server, or sends the commits of this branch to it.",
                object(json!({"action": {"type": "string", "enum": ["fetch", "pull", "push"]}}), &["action"]),
            ),
        ]);
    }
    list
}

pub fn is_tool(tool: &str) -> bool {
    tool.starts_with("git_") || tool == PIPELINES
}

/// The tools that change something, so the agent needs your approval.
pub fn changes(tool: &str) -> bool {
    matches!(tool, "git_switch" | "git_commit" | "git_sync")
}

fn step_of(tool: &str, input: &Value) -> Result<Step, String> {
    let text =
        |key: &str| input[key].as_str().map(String::from).ok_or(format!("The argument {key} is missing."));
    match tool {
        "git_switch" if input["new"] == true => Ok(Step::New { branch: text("branch")? }),
        "git_switch" => Ok(Step::Switch { branch: text("branch")? }),
        "git_commit" => Ok(Step::Commit { message: text("message")? }),
        "git_sync" => match text("action")?.as_str() {
            "fetch" => Ok(Step::Fetch),
            "pull" => Ok(Step::Pull),
            "push" => Ok(Step::Push),
            other => Err(format!("{other} is not an action. Use fetch, pull or push.")),
        },
        other => Err(format!("There is no tool with the name {other}.")),
    }
}

/// What you see of a step before you approve it.
pub async fn shown(folder: &str, tool: &str, input: &Value) -> Value {
    let text = match tool {
        "git_commit" => {
            let state = state(folder).await.unwrap_or_default();
            let files: Vec<String> =
                state.changes.iter().map(|c| format!("{}: {}", c.kind, c.path)).collect();
            let message = input["message"].as_str().unwrap_or("");
            format!("Branch: {}\n\n{message}\n\n{}", state.branch, files.join("\n"))
        }
        "git_sync" if input["action"] == "push" => {
            let state = state(folder).await.unwrap_or_default();
            let range = if state.upstream.is_empty() { "HEAD" } else { "@{upstream}..HEAD" };
            let commits =
                read(folder, &["log", "-n", "20", "--format=%h %s", range]).await.unwrap_or_default();
            let to = if state.upstream.is_empty() { "a new branch on the server" } else { &state.upstream };
            format!("Branch: {}, to {to}\n\n{commits}", state.branch)
        }
        "git_sync" | "git_switch" => {
            format!("Branch now: {}", state(folder).await.unwrap_or_default().branch)
        }
        _ => String::new(),
    };
    json!({"type": "words", "text": cut(&text, 6000)})
}

/// Does a tool call of a local agent. The caller asked for permission already.
pub async fn use_tool(office: &Shared, id: &str, tool: &str, input: &Value) -> Result<String, String> {
    let folder = folder_of(office, id)?;
    match tool {
        PIPELINES => pipelines(office, id, input).await,
        "git_diff" => {
            let text = diff(&folder, input["path"].as_str().unwrap_or("")).await?;
            Ok(if text.is_empty() { "There are no changes.".into() } else { cut(&text, 12_000) })
        }
        "git_status" => {
            let (state, branches) = tokio::join!(state(&folder), branches(&folder));
            let state = state?;
            let log = read(&folder, &["log", "-n", "8", "--format=%h %s"]).await.unwrap_or_default();
            let main =
                office.with(id, |s| s.git.as_ref().map(|g| g.main.clone())).flatten().unwrap_or_default();
            let changes: Vec<String> =
                state.changes.iter().take(100).map(|c| format!("  {}: {}", c.kind, c.path)).collect();
            let server = match state.upstream.as_str() {
                "" => "this branch is not on the server yet".into(),
                name => format!("{name}, {} commits to push, {} to pull", state.ahead, state.behind),
            };
            let others: Vec<_> = branches.into_iter().filter(|b| *b != state.branch).take(20).collect();
            Ok(format!(
                "Branch: {}\nMain branch: {main}\nServer: {server}\nChanged files: {}\n{}\nLast commits:\n{log}\n\
                 Other branches: {}",
                if state.branch.is_empty() { "none, only a commit" } else { &state.branch },
                state.changes.len(),
                changes.join("\n"),
                others.join(", ")
            ))
        }
        _ => {
            let result = run(&folder, &step_of(tool, input)?, false).await;
            office.look_again(id);
            result.map(|text| if text.is_empty() { "Done.".into() } else { cut(&text, 6000) })
        }
    }
}

pub type AllPipes = HashMap<String, Pipes>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_state_with_spaces_and_new_names() {
        let text = "# branch.oid 1234567890\0# branch.head feature/cart\0# branch.upstream origin/feature/cart\0\
                    # branch.ab +2 -1\0\
                    1 .M N... 100644 100644 100644 a b src/my cart.rs\0\
                    1 A. N... 000000 100644 100644 a b new.rs\0\
                    1 .D N... 100644 100644 000000 a b old.rs\0\
                    2 R. N... 100644 100644 100644 a b R100 to.rs\0from.rs\0\
                    u UU N... 100644 100644 100644 100644 a b c both.rs\0? notes with space.txt\0";
        let state = parse(text);
        assert_eq!((state.branch.as_str(), state.ahead, state.behind), ("feature/cart", 2, 1));
        let changes: Vec<_> = state.changes.iter().map(|c| (c.path.as_str(), c.kind)).collect();
        assert_eq!(
            changes,
            [
                ("src/my cart.rs", "changed"),
                ("new.rs", "new"),
                ("old.rs", "deleted"),
                ("to.rs", "renamed"),
                ("both.rs", "conflict"),
                ("notes with space.txt", "new")
            ]
        );
        assert_eq!(parse("# branch.oid (initial)\0# branch.head (detached)\0"), State::default());
    }

    #[test]
    fn your_choice_of_an_account_goes_first() {
        let account = |id: &str, host: &str| Account {
            id: id.into(),
            provider: hosts::Provider::Gitlab,
            host: host.into(),
            ..Account::default()
        };
        let list =
            [account("a", "gitlab.com"), account("b", "gitlab.example.com"), account("c", "gitlab.com")];
        let place = Place::of("https://gitlab.com/group/shop.git", &[]).unwrap();
        let found = |wanted| account_for(&list, wanted, &place).map(|a| a.id);
        assert_eq!(found(""), Some("a".into()));
        assert_eq!(found("c"), Some("c".into()));
        // The key of one server never goes to another one.
        assert_eq!(found("b"), None);
        assert_eq!(found(OFF), None);
    }

    /// A repository with one commit.
    struct Repository(PathBuf);

    impl Repository {
        async fn new() -> Self {
            let path = std::env::temp_dir().join(format!("office-git-{}", crate::office::random_id()));
            std::fs::create_dir_all(&path).unwrap();
            let new = Self(path);
            for line in [
                "init --initial-branch=main",
                "config user.name Test",
                "config user.email test@example.com",
                "config commit.gpgsign false",
                "config core.autocrlf false",
            ] {
                read(&new.folder(), &line.split(' ').collect::<Vec<_>>()).await.unwrap();
            }
            std::fs::write(new.0.join("a.txt"), "one\n").unwrap();
            run(&new.folder(), &Step::Commit { message: "First".into() }, false).await.unwrap();
            new
        }

        fn folder(&self) -> String {
            self.0.display().to_string()
        }
    }

    impl Drop for Repository {
        fn drop(&mut self) {
            // Git makes its own files read-only.
            fn free(path: &Path) {
                for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        free(&path);
                    } else if let Ok(data) = path.metadata() {
                        let mut rights = data.permissions();
                        #[allow(clippy::permissions_set_readonly_false)]
                        rights.set_readonly(false);
                        let _ = std::fs::set_permissions(&path, rights);
                    }
                }
            }
            free(&self.0);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn branches_commits_and_changes_work_together() {
        let repository = Repository::new().await;
        let folder = repository.folder();
        run(&folder, &Step::New { branch: "feature/cart".into() }, false).await.unwrap();
        std::fs::write(repository.0.join("a.txt"), "two\n").unwrap();
        std::fs::write(repository.0.join("new file.txt"), "hello\n").unwrap();
        let now = state(&folder).await.unwrap();
        assert_eq!((now.branch.as_str(), now.changes.len()), ("feature/cart", 2));
        assert!(diff(&folder, "a.txt").await.unwrap().contains("-one\n+two"));
        assert_eq!(diff(&folder, "new file.txt").await.unwrap(), "+hello\n");
        assert!(diff(&folder, "").await.unwrap().contains("new file.txt"));
        run(&folder, &Step::Commit { message: "Second".into() }, false).await.unwrap();
        assert!(state(&folder).await.unwrap().changes.is_empty());
        run(&folder, &Step::Switch { branch: "main".into() }, false).await.unwrap();
        assert_eq!(std::fs::read_to_string(repository.0.join("a.txt")).unwrap(), "one\n");
        assert_eq!(branches(&folder).await.len(), 2);
        assert_eq!(main_branch(&folder, "origin").await, "main");
        for wrong in ["--detach", "a b", "", "x..y"] {
            assert!(run(&folder, &Step::New { branch: wrong.into() }, false).await.is_err(), "{wrong}");
        }
        assert!(run(&folder, &Step::Push, false).await.unwrap_err().contains("no server"));
        assert!(diff(&folder, "../secret.txt").await.is_err());
    }

    #[tokio::test]
    async fn a_look_starts_no_program_of_the_repository() {
        let repository = Repository::new().await;
        let folder = repository.folder();
        let mark = repository.0.join("ran.txt");
        let hook = repository.0.join(".git").join("watch.sh");
        std::fs::write(
            &hook,
            format!("#!/bin/sh\necho x > '{}'\n", mark.display().to_string().replace('\\', "/")),
        )
        .unwrap();
        let hook = hook.display().to_string().replace('\\', "/");
        read(&folder, &["config", "core.fsmonitor", &hook]).await.unwrap();
        read(&folder, &["config", "diff.external", &hook]).await.unwrap();
        std::fs::write(repository.0.join("a.txt"), "two\n").unwrap();
        state(&folder).await.unwrap();
        diff(&folder, "a.txt").await.unwrap();
        assert!(!mark.exists());
    }

    #[test]
    fn the_rules_name_the_main_branch_and_a_reader_gets_none() {
        let look = Look { main: "develop".into(), ..Look::default() };
        assert!(rules(&look, Access::Ask).contains("If it is develop"));
        assert!(!rules(&look, Access::Read).contains("push"));
    }

    #[test]
    fn a_tool_becomes_one_step() {
        let step = |tool: &str, input: Value| step_of(tool, &input);
        let branch = "x".to_string();
        assert_eq!(
            step("git_switch", json!({"branch": "x", "new": true})),
            Ok(Step::New { branch: branch.clone() })
        );
        assert_eq!(step("git_switch", json!({"branch": "x"})), Ok(Step::Switch { branch }));
        assert!(
            step("git_sync", json!({"action": "force"})).is_err() && step("git_commit", json!({})).is_err()
        );
        assert!(tools(Access::Read).iter().all(|(name, ..)| !changes(name)));
    }
}
