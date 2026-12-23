//! The start of the office together with Windows, so that the timers work after a restart of the computer.
//!
//! Windows starts each program in the list "Run" of the registry when you sign in. That list is the only place
//! where the office keeps this choice, so the switch in the settings always shows what Windows will do.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Serialize;

use crate::registry;

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Here Windows keeps what you turned off in Task Manager or in the settings of Windows.
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

/// Starts the office without a window.
pub const BACKGROUND: &str = "--background";

#[derive(Debug, PartialEq, Serialize)]
pub struct State {
    pub on: bool,
    /// The office is in the list, but you turned it off in Windows itself.
    pub blocked: bool,
}

/// The name and the command in the list of Windows.
struct Entry {
    name: String,
    command: String,
}

static ENTRY: OnceLock<Entry> = OnceLock::new();

/// A path between quotation marks. A backslash before the last one would change its meaning.
fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    let end = if path.ends_with('\\') { "\\" } else { "" };
    format!("\"{path}{end}\"")
}

/// `home` and `port` are only there when they are not the usual ones.
fn entry(program: &Path, home: Option<&Path>, port: Option<u16>) -> Entry {
    let mut name = String::from("The Office");
    let mut command = format!("{} {BACKGROUND}", quoted(program));
    if let Some(home) = home {
        // Each office can start with Windows.
        name.push_str(&format!(" ({})", home.display()));
        command.push_str(&format!(" --home {}", quoted(home)));
    }
    if let Some(port) = port {
        command.push_str(&format!(" --port {port}"));
    }
    Entry { name, command }
}

fn program_of(command: &str) -> Option<PathBuf> {
    Some(command.strip_prefix('"')?.split_once('"')?.0.into())
}

/// Remembers how Windows must start this office. If you moved the program, this also corrects the list.
pub fn prepare(home: Option<&Path>, port: Option<u16>) {
    let Ok(program) = std::env::current_exe() else { return };
    let Entry { name, command } = ENTRY.get_or_init(|| entry(&program, home, port));
    let old = registry::text(RUN, name).and_then(|old| program_of(&old));
    if old.is_some_and(|old| !old.exists()) {
        let _ = registry::write(RUN, name, command);
    }
}

pub fn state() -> State {
    let Some(Entry { name, .. }) = ENTRY.get() else { return State { on: false, blocked: false } };
    let on = registry::text(RUN, name).is_some_and(|command| !command.is_empty());
    // An odd first byte means "off".
    let off = registry::bytes(APPROVED, name).and_then(|bytes| bytes.first().copied());
    State { on, blocked: on && off.is_some_and(|byte| byte % 2 == 1) }
}

pub fn change(on: bool) -> Result<State, String> {
    let Entry { name, command } = ENTRY.get().ok_or("The office does not know where its program is.")?;
    let result = if on { registry::write(RUN, name, command) } else { registry::remove(RUN, name) };
    result.map_err(|problem| format!("Windows does not accept this change: {problem}"))?;
    Ok(state())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_has_only_what_is_not_usual() {
        let program = Path::new("D:\\my tools\\office.exe");
        let usual = entry(program, None, None);
        assert_eq!(
            (usual.name.as_str(), usual.command.as_str()),
            ("The Office", "\"D:\\my tools\\office.exe\" --background")
        );
        assert_eq!(program_of(&usual.command).as_deref(), Some(program));
        let other = entry(program, Some(Path::new("E:\\")), Some(4600));
        assert_eq!(other.name, "The Office (E:\\)");
        assert!(other.command.ends_with("--background --home \"E:\\\\\" --port 4600"), "{}", other.command);
    }

    #[cfg(windows)]
    #[test]
    fn a_value_goes_into_the_registry_and_out_of_it() {
        let (path, name) = ("Software\\TheOfficeTest", format!("test {}", std::process::id()));
        assert_eq!(registry::text(path, &name), None);
        registry::write(path, &name, "é \"x\"").unwrap();
        assert_eq!(registry::text(path, &name).as_deref(), Some("é \"x\""));
        registry::remove(path, &name).unwrap();
        registry::remove(path, &name).unwrap();
        assert_eq!(registry::bytes(path, &name), None);
    }
}
