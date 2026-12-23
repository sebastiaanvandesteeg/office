//! The files of this computer, for the window: the dialog of Windows that chooses a folder, and Explorer.
//!
//! The office never opens a file itself, because that can start a program. It shows the file in Explorer.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::hosts::decode;

/// A file or a folder that an agent named.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Found {
    /// The text of the agent.
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Finds the file that a text of an agent names. The text can have the number of a line at its end.
pub fn locate(project: &str, name: &str) -> Option<Found> {
    let text = name.trim().trim_matches(['`', '"', '\'']);
    if text.is_empty() || text.len() > 500 || text.contains(char::is_control) {
        return None;
    }
    let text = match text.strip_prefix("file://") {
        Some(rest) => decode(rest.trim_start_matches('/')),
        None => text.to_string(),
    };
    let candidates = [Some(text.as_str()), without_line(&text)];
    candidates.into_iter().flatten().find_map(|text| {
        let path = full(Path::new(project), text)?;
        let data = path.metadata().ok().filter(|data| data.is_file() || data.is_dir())?;
        Some(Found { name: name.to_string(), path: path.display().to_string(), folder: data.is_dir() })
    })
}

/// Removes ":12", ":12:3", "#L12" or "(12,3)".
fn without_line(text: &str) -> Option<&str> {
    let number =
        |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit() || b",-:L".contains(&b));
    if let Some((path, line)) = text.split_once("#L") {
        return number(line).then_some(path);
    }
    if let Some((path, line)) = text.strip_suffix(')').and_then(|text| text.rsplit_once('(')) {
        return number(line).then_some(path);
    }
    // The first colon can be the one of the drive.
    let start = if text.as_bytes().get(1) == Some(&b':') { 2 } else { 0 };
    let at = text[start..].find(':')? + start;
    number(&text[at + 1..]).then_some(&text[..at])
}

/// The full path. A path to another computer gives nothing: Windows would send your login there.
fn full(project: &Path, text: &str) -> Option<PathBuf> {
    if text.contains(['<', '>', '|', '?', '*', '"']) || text.starts_with(['\\', '/']) && !is_shell_path(text)
    {
        return None;
    }
    let path = if let Some(rest) = text.strip_prefix("~/").or(text.strip_prefix("~\\")) {
        std::env::home_dir()?.join(rest)
    } else if cfg!(windows) && is_shell_path(text) {
        // Git Bash writes C:\work as /c/work.
        PathBuf::from(format!("{}:\\{}", &text[1..2], text.get(3..).unwrap_or("")))
    } else {
        project.join(text)
    };
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => _ = clean.pop(),
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    let drive = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => matches!(prefix.kind(), std::path::Prefix::Disk(_)),
        _ => !cfg!(windows),
    };
    // Only a project that is on another computer itself can have such paths.
    (clean.is_absolute() && (drive(&clean) || clean.starts_with(project))).then_some(clean)
}

/// "/c/work" in Windows, or any full path in another system.
fn is_shell_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !cfg!(windows) {
        return bytes.first() == Some(&b'/');
    }
    bytes.first() == Some(&b'/')
        && bytes.get(1).is_some_and(u8::is_ascii_alphabetic)
        && bytes.get(2).is_none_or(|b| *b == b'/')
}

/// Shows a file in Explorer, or opens a folder there.
pub fn reveal(found: &Found) -> Result<(), String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer.exe");
        // Explorer has its own rules for quotes. A path can't have a quote in it.
        let select = if found.folder { "" } else { "/select," };
        command.raw_arg(format!("{select}\"{}\"", found.path));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let path = Path::new(&found.path);
        let folder = if found.folder { path } else { path.parent().unwrap_or(path) };
        let mut command =
            std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        command.arg(folder);
        command
    };
    command.spawn().map(|_| ()).map_err(|e| format!("Can't open Explorer: {e}"))
}

#[cfg(windows)]
pub use dialog::choose;

#[cfg(not(windows))]
pub async fn choose(_: String, _: String) -> Result<Option<String>, String> {
    Err("The dialog only works on Windows. Type the path of the folder.".into())
}

#[cfg(windows)]
mod dialog {
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
        SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    use windows::core::{HRESULT, HSTRING, w};

    static OPEN: AtomicBool = AtomicBool::new(false);

    /// Opens the dialog in which you choose a folder. Gives nothing when you cancel it. `window` is a part
    /// of the title of the window of the office: the dialog stays in front of that one.
    pub async fn choose(start: String, window: String) -> Result<Option<String>, String> {
        if OPEN.swap(true, Ordering::SeqCst) {
            return Err("The dialog is open already. Look behind the other windows.".into());
        }
        let (reply, answer) = tokio::sync::oneshot::channel();
        // The dialog needs a thread of its own, which waits for you.
        std::thread::spawn(move || {
            let result = ask(&start, &window);
            OPEN.store(false, Ordering::SeqCst);
            let _ = reply.send(result);
        });
        let result = answer.await.map_err(|_| "The dialog stopped.")?;
        result.map_err(|e| format!("Windows can't open the dialog: {}", e.message()))
    }

    fn ask(start: &str, window: &str) -> windows::core::Result<Option<String>> {
        // SAFETY: this thread starts COM itself, and ends it after the last object is gone.
        unsafe {
            // Without this, the dialog is not sharp on a screen with large text.
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let result = show(start, window);
            CoUninitialize();
            result
        }
    }

    /// # Safety
    /// The thread must have started COM.
    unsafe fn show(start: &str, window: &str) -> windows::core::Result<Option<String>> {
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
            dialog.SetTitle(w!("Choose the project folder"))?;
            dialog.SetOkButtonLabel(w!("Use this folder"))?;
            if !start.is_empty()
                && let Ok(folder) =
                    SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None)
            {
                dialog.SetFolder(&folder)?;
            }
            if let Err(problem) = dialog.Show(front(window)) {
                let cancelled = problem.code() == HRESULT::from_win32(ERROR_CANCELLED.0);
                return if cancelled { Ok(None) } else { Err(problem) };
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path.ok())
        }
    }

    /// The window in front, when it is the one of the office.
    fn front(title: &str) -> Option<HWND> {
        let mut text = [0u16; 300];
        // SAFETY: Windows writes at most the length of the text.
        let (window, size) = unsafe {
            let window = GetForegroundWindow();
            (window, GetWindowTextW(window, &mut text))
        };
        let text = String::from_utf16_lossy(&text[..usize::try_from(size).unwrap_or(0)]);
        (!title.is_empty() && text.contains(title)).then_some(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_files_in_the_forms_that_agents_write() {
        let project = std::env::temp_dir().join(format!("office-files-{}", crate::office::random_id()));
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("src").join("my cart.rs"), "x").unwrap();
        let file = project.join("src").join("my cart.rs").display().to_string();
        let folder = project.display().to_string();
        let slashes = file.replace('\\', "/");
        let mut forms = vec![
            "src/my cart.rs".to_string(),
            "`src\\my cart.rs`".into(),
            "./src/my cart.rs:12".into(),
            "src/my cart.rs:12:3".into(),
            "src/my cart.rs#L12-L20".into(),
            "src/my cart.rs(12,3)".into(),
            "src/../src/my cart.rs".into(),
            format!("{file}:7"),
            slashes.clone(),
            format!("file:///{}", slashes.trim_start_matches('/').replace(' ', "%20")),
        ];
        if cfg!(windows) {
            forms.push(format!("/{}{}", slashes[..1].to_lowercase(), &slashes[2..]));
        }
        for form in forms {
            let found = locate(&folder, &form).unwrap_or_else(|| panic!("{form}"));
            assert_eq!((found.path.to_lowercase(), found.folder), (file.to_lowercase(), false), "{form}");
        }
        assert!(locate(&folder, "src").unwrap().folder);
        for wrong in [
            "src/no.rs",
            "",
            "src/*.rs",
            "npm test",
            r"\\server\share\x",
            "//server/share",
            r"\\?\C:\Windows",
            "a\nb",
        ] {
            assert_eq!(locate(&folder, wrong), None, "{wrong}");
        }
        std::fs::remove_dir_all(project).unwrap();
    }
}
