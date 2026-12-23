//! Decides if a PowerShell command only reads files in the project.
//!
//! Codex reads files with commands, so without this check you would approve each file that it reads. The
//! check knows a small part of PowerShell. The answer for all other commands is no, and then you decide.

use std::path::Path;

use crate::tools::in_project;

/// Commands that read files, with their short names.
const READ: [&str; 16] = [
    "get-content",
    "gc",
    "cat",
    "type",
    "get-childitem",
    "gci",
    "ls",
    "dir",
    "select-string",
    "sls",
    "test-path",
    "get-item",
    "gi",
    "get-filehash",
    "get-location",
    "pwd",
];
/// Commands that only change what you see of the text before them.
const SHOW: [&str; 11] = [
    "select-object",
    "select",
    "sort-object",
    "sort",
    "measure-object",
    "measure",
    "format-table",
    "ft",
    "format-list",
    "fl",
    "out-string",
];
const GIT: [&str; 4] = ["status", "diff", "log", "show"];
const GIT_FLAGS: [&str; 18] = [
    "--short",
    "-s",
    "--branch",
    "-b",
    "--porcelain",
    "--stat",
    "--oneline",
    "--name-only",
    "--name-status",
    "--cached",
    "--staged",
    "--graph",
    "--decorate",
    "--all",
    "--no-color",
    "-p",
    "-n",
    "--",
];

/// The script in a command line such as `"C:\...\powershell.exe" -Command 'Get-Content a.txt'`. It is there
/// only when the program is the PowerShell of Windows.
pub fn script(line: &str) -> Option<String> {
    let mut words = split_line(line)?;
    let script = words.pop()?;
    let program = words.first()?.replace('/', "\\").to_lowercase();
    let home = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
    let known = [
        ("systemroot", "\\system32\\windowspowershell\\v1.0\\powershell.exe"),
        ("programfiles", "\\powershell\\7\\pwsh.exe"),
    ];
    let known = known.iter().any(|(folder, file)| {
        let folder = home(folder);
        !folder.is_empty() && program == format!("{folder}{file}")
    });
    let flags: Vec<String> = words[1..].iter().map(|w| w.to_lowercase()).collect();
    let (last, others) = flags.split_last()?;
    let plain = others.iter().all(|flag| matches!(flag.as_str(), "-noprofile" | "-nologo"));
    (known && plain && last == "-command").then_some(script)
}

/// Splits a line in the way of a Unix shell, which is how Codex writes it.
fn split_line(line: &str) -> Option<Vec<String>> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let mut quote = None;
    let mut letters = line.chars();
    while let Some(c) = letters.next() {
        match (quote, c) {
            (None, ' ' | '\t' | '\n') => words.extend(word.take()),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\') => word.get_or_insert_default().push(letters.next()?),
            (Some('"'), '\\') => {
                let next = letters.next()?;
                if !matches!(next, '$' | '`' | '"' | '\\' | '\n') {
                    word.get_or_insert_default().push('\\');
                }
                word.get_or_insert_default().push(next);
            }
            (Some(q), _) if c == q => quote = None,
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// True when the script only reads files in the project, or files that you added to a message. "place" is the
/// folder in which it runs.
pub fn only_reads(script: &str, place: &str, project: &str, added: &Path) -> bool {
    let project = &[Path::new(project), added];
    if in_project(project[0], place).is_err() {
        return false;
    }
    let Some(lines) = parse(script) else { return false };
    !lines.is_empty()
        && lines
            .iter()
            .all(|pipe| pipe.iter().enumerate().all(|(n, words)| reads(words, n > 0, place, project)))
}

/// The commands of a script: lines, with the parts of a pipe, with words. None when the script has a part
/// of the language that this check does not know, such as a variable, a block or a file as output.
fn parse(script: &str) -> Option<Vec<Vec<Vec<String>>>> {
    let mut lines = vec![vec![Vec::new()]];
    let mut word = None::<String>;
    let mut letters = script.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '\'' => {
                let text = word.get_or_insert_default();
                loop {
                    match letters.next()? {
                        '\'' if letters.peek() == Some(&'\'') => text.push(letters.next()?),
                        '\'' => break,
                        other => text.push(plain(other)?),
                    }
                }
            }
            '"' => {
                let text = word.get_or_insert_default();
                loop {
                    match letters.next()? {
                        '"' if letters.peek() == Some(&'"') => return None,
                        '"' => break,
                        '$' | '`' => return None,
                        other => text.push(plain(other)?),
                    }
                }
            }
            ' ' | '\t' | '\r' | '\n' | ';' | '|' => {
                let pipe = lines.last_mut()?;
                pipe.last_mut()?.extend(word.take());
                match c {
                    // "||" starts a command after a problem. Codex does not need it to read.
                    '|' if letters.peek() == Some(&'|') || pipe.last()?.is_empty() => return None,
                    '|' => pipe.push(Vec::new()),
                    '\n' | ';' if pipe.last()?.is_empty() && pipe.len() > 1 => return None,
                    '\n' | ';' if !pipe.last()?.is_empty() => lines.push(vec![Vec::new()]),
                    _ => {}
                }
            }
            c if c.is_alphanumeric() || "-_./\\:*?,=+~^[]".contains(c) => {
                word.get_or_insert_default().push(c)
            }
            _ => return None,
        }
    }
    lines.last_mut()?.last_mut()?.extend(word);
    if lines.last()?.len() == 1 && lines.last()?[0].is_empty() {
        lines.pop();
    }
    lines.iter().flatten().all(|words| !words.is_empty()).then_some(lines)
}

/// PowerShell also accepts the round quotes and the long dashes of a text editor, so they are not plain.
fn plain(c: char) -> Option<char> {
    (c.is_ascii() && c != '\n' && c != '\r' || c.is_alphanumeric()).then_some(c)
}

fn reads(words: &[String], piped: bool, place: &str, project: &[&Path]) -> bool {
    let name = words[0].to_lowercase();
    let rest = &words[1..];
    match name.as_str() {
        // A pipe can give these commands the names of files, and this check does not see those names.
        name if READ.contains(&name) => {
            let search = matches!(name, "select-string" | "sls");
            (!piped || search) && rest.iter().all(|word| cmdlet_word(word, place, project))
        }
        name if SHOW.contains(&name) => piped && rest.iter().all(|word| cmdlet_word(word, place, project)),
        "rg" | "rg.exe" => rest.iter().all(|word| rg_word(word) && stays(word, place, project)),
        "git" | "git.exe" => rest.split_first().is_some_and(|(action, rest)| {
            GIT.contains(&action.as_str())
                && rest.iter().all(|word| git_word(word) && stays(word, place, project))
        }),
        _ => false,
    }
}

/// A colon can be a drive of PowerShell, such as env: with your secrets. Only a file on a disk is good.
fn cmdlet_word(word: &str, place: &str, project: &[&Path]) -> bool {
    if word.starts_with('-') {
        // "-Wait" never ends, and "-FollowSymlink" leaves the project.
        let name = word.to_lowercase();
        return !name.contains(':') && !name.starts_with("-w") && !name.starts_with("-fol");
    }
    word.split(',').all(|part| {
        let mut letters = part.chars();
        let disk = letters.next().is_some_and(|c| c.is_ascii_alphabetic())
            && letters.next() == Some(':')
            && matches!(letters.next(), Some('\\' | '/'))
            && !letters.as_str().contains(':');
        (disk || !part.contains(':')) && stays(part, place, project)
    })
}

/// Some options of ripgrep start a program or go through links.
fn rg_word(word: &str) -> bool {
    match word.strip_prefix("--") {
        Some(long) => {
            !["pre", "hostname-bin", "search-zip", "follow", "file", "ignore-file"].iter().any(|bad| {
                long == *bad || long.starts_with(&format!("{bad}=")) || *bad == "pre" && long == "pre-glob"
            })
        }
        None => !word.starts_with('-') || !word.contains(['z', 'L', 'f']),
    }
}

/// Only options that show something. Others can write a file or start a program.
fn git_word(word: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    !word.starts_with('-')
        || GIT_FLAGS.contains(&word)
        || number(&word[1..])
        || word.strip_prefix("-n").is_some_and(number)
}

/// True when a word is not the path of something outside these folders. Links are resolved.
fn stays(word: &str, place: &str, project: &[&Path]) -> bool {
    let outside = word.starts_with(['~', '\\', '/']) || word.split(['/', '\\']).any(|part| part == "..");
    // For a word that is not a file, such as a pattern, this looks at the folder in which the command runs.
    let full = Path::new(place).join(word);
    !outside && project.iter().any(|folder| in_project(folder, &full.to_string_lossy()).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("office-shell-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::create_dir_all(folder.join(".git")).unwrap();
        std::fs::write(folder.join("a.txt"), "x").unwrap();
        folder
    }

    #[test]
    fn finds_the_script_of_the_powershell_of_windows() {
        let root = std::env::var("SystemRoot").unwrap_or_default();
        if root.is_empty() {
            return;
        }
        let program =
            format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe").replace('\\', "\\\\");
        assert_eq!(
            script(&format!("\"{program}\" -Command 'Get-Content a.txt'")).unwrap(),
            "Get-Content a.txt"
        );
        let quoted = format!("\"{program}\" -NoProfile -Command \"rg 'a b' \\$x\"");
        assert_eq!(script(&quoted).unwrap(), "rg 'a b' $x");
        assert_eq!(script(&format!("\"{program}\" -File a.ps1")), None);
        assert_eq!(script("\"D:\\\\Shop\\\\powershell.exe\" -Command ls"), None);
        assert_eq!(script("bash -lc ls"), None);
        assert_eq!(script(&format!("\"{program}\" -Command 'ls")), None);
    }

    #[test]
    fn knows_commands_that_only_read() {
        let folder = project("good");
        let place = folder.to_string_lossy().into_owned();
        let full = format!("Get-Content '{place}\\a.txt'");
        for good in [
            "Get-Content a.txt",
            "Get-Content -Path src/cart.rs -TotalCount 20 | Select-Object -First 5",
            "ls",
            "Get-ChildItem -Recurse -File src; Get-Content a.txt",
            "rg -n \"fn main\" src",
            "rg --files | Select-Object -First 100",
            "rg 'std::fs|a\\.b' -g '*.rs'",
            "git status --short\ngit diff --stat",
            "git log --oneline -n 5",
            "git show HEAD~1",
            "Get-ChildItem src -Filter *.rs | Select-String 'fn main'",
            full.as_str(),
        ] {
            assert!(only_reads(good, &place, &place, Path::new("")), "{good}");
        }
        // The files that you added to a message are in another folder.
        let added = project("added-files");
        let read = format!("Get-Content '{}'", added.join("a.txt").display());
        assert!(only_reads(&read, &place, &place, &added));
        assert!(!only_reads(&read, &place, &place, Path::new("")));
        assert!(!only_reads(&read, &added.display().to_string(), &place, &added));
        std::fs::remove_dir_all(added).unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn asks_for_all_other_commands() {
        let folder = project("bad");
        let place = folder.to_string_lossy().into_owned();
        for bad in [
            "",
            "Remove-Item a.txt",
            "Get-Content a.txt; Remove-Item a.txt",
            "Get-Content a.txt\nRemove-Item a.txt",
            "Get-Content a.txt > b.txt",
            "Get-Content a.txt | Set-Content b.txt",
            "Get-Content a.txt | Get-Content",
            "Get-Content (Remove-Item a.txt)",
            "Get-Content $env:TOKEN",
            "Get-Content \"$(calc)\"",
            "Get-Content env:PATH",
            "Get-Content -Path:env:PATH",
            "Get-Content a.txt,env:PATH",
            "Get-Content Environment::PATH",
            "Get-ChildItem env:",
            "Get-ChildItem HKLM:\\Software",
            "Get-Content ..\\secret.txt",
            "Get-Content src/../../secret.txt",
            "Get-Content ~/.ssh/id_rsa",
            "Get-Content a.txt -Wait",
            "Get-ChildItem -Recurse -FollowSymlink",
            "Get-Content \\\\server\\share\\a.txt",
            "Get-Content C:\\Windows\\win.ini",
            "Get-Content C:secret.txt",
            "Get-Content .git/config",
            "Get-Content a.txt || calc",
            "Get-Content a.txt && calc",
            "Get-Content a.txt | ForEach-Object { calc }",
            "Get-Content a.txt | % { calc }",
            "Select-Object @{n='a';e={calc}}",
            "& calc",
            ". ./a.ps1",
            "./rg x",
            "rg --pre calc x",
            "rg --pre=calc x",
            "rg -z x",
            "rg -nL x",
            "rg x C:/Windows",
            "git push",
            "git diff --output=x.txt",
            "git diff --ext-diff",
            "git -c core.pager=calc log",
            "git diff --no-index a.txt C:/Windows/win.ini",
            "Get-Content \u{2018}a.txt\u{2019}; calc",
            "Get-Content 'a\u{2019}; calc \u{2018}b'",
            "Get-Content `calc",
            "Get-Content a.txt # calc",
            "cat a.txt |",
        ] {
            assert!(!only_reads(bad, &place, &place, Path::new("")), "{bad}");
        }
        assert!(!only_reads("ls", "C:\\Windows", &place, Path::new("")));
        let _ = std::fs::remove_dir_all(folder);
    }
}
