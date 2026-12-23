//! Your accounts on the servers with your repositories.
//!
//! The office does not know your password. The login is in the credential manager of Git, which opens the
//! page of the server for you. Or you give the office an access token, and Windows keeps it.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::hosts::{Place, Problem, Provider, Server, root};
use crate::office::{Office, Shared, random_id};
use crate::{git, tools};

/// The login of some servers works for one hour. Ask Git again before that.
const FRESH: Duration = Duration::from_secs(15 * 60);
/// How long you can take to sign in.
const SIGN_IN: Duration = Duration::from_secs(300);

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub id: String,
    pub provider: Provider,
    /// Such as "gitlab.com", or "dev.azure.com/organization".
    pub host: String,
    /// Your name on the server.
    pub name: String,
    /// The name that the credential manager of Git uses.
    pub login: String,
    /// You gave an access token. If not, Git has the login.
    pub token: bool,
}

impl Account {
    pub fn fits(&self, place: &Place) -> bool {
        self.provider == place.provider && self.host.eq_ignore_ascii_case(&place.host)
    }

    fn secret(&self) -> String {
        format!("TheOffice:{}", self.id)
    }

    pub fn server<'a>(&'a self, office: &'a Office, key: &'a str) -> Server<'a> {
        Server { http: &office.http, provider: self.provider, host: &self.host, key }
    }
}

/// An account that you want to connect.
#[derive(Deserialize)]
pub struct Wish {
    provider: Provider,
    #[serde(default)]
    host: String,
    /// Empty: sign in with Git.
    #[serde(default)]
    token: String,
}

/// The server that you mean. You can also give the address of a page there.
fn host_of(provider: Provider, typed: &str) -> Result<String, String> {
    let typed = typed.trim().trim_end_matches('/');
    let typed = typed.strip_prefix("https://").or(typed.strip_prefix("http://")).unwrap_or(typed);
    let host = match provider {
        Provider::Github if typed.is_empty() => "github.com".to_string(),
        Provider::Gitlab if typed.is_empty() => "gitlab.com".to_string(),
        Provider::Github | Provider::Gitlab => typed.split('/').next().unwrap_or("").to_lowercase(),
        Provider::Azure => {
            let mut parts = typed.split('/');
            let first = parts.next().unwrap_or("");
            let organization = match first.to_lowercase() {
                host if host == "dev.azure.com" => parts.next().unwrap_or(""),
                host if host.ends_with(".visualstudio.com") => first.split('.').next().unwrap_or(""),
                // Azure DevOps Server, with its collection.
                host if host.contains(['.', ':']) => return check_host(typed),
                _ => first,
            };
            if organization.is_empty() {
                return Err("Give the name of your organization in Azure DevOps.".into());
            }
            format!("dev.azure.com/{organization}")
        }
        Provider::Other => return Err("Choose GitHub, GitLab or Azure DevOps.".into()),
    };
    check_host(&host)
}

fn check_host(host: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(&root(host)).ok();
    let good =
        url.is_some_and(|url| url.host_str().is_some() && url.username().is_empty() && url.query().is_none());
    let clean = !host.contains(|c: char| c.is_control() || c.is_whitespace() || "\\\"'<>@".contains(c));
    if good && clean {
        Ok(host.to_string())
    } else {
        Err(format!("This is not the name of a server: {host}"))
    }
}

/// Connects an account, after the server accepted it.
pub async fn connect(office: &Shared, wish: Wish) -> Result<Account, String> {
    let mut account = Account {
        id: random_id()[..12].to_string(),
        provider: wish.provider,
        host: host_of(wish.provider, &wish.host)?,
        token: !wish.token.trim().is_empty(),
        ..Account::default()
    };
    let (login, password) = if account.token {
        (String::new(), wish.token.trim().to_string())
    } else {
        fill(&account, true).await?
    };
    if password.contains(char::is_control) {
        return Err("This is not an access token.".into());
    }
    let key = header(account.provider, &password);
    account.name = account.server(office, &key).who().await.map_err(|problem| match problem {
        Problem::Login if account.token => format!("{} does not accept this token.", account.host),
        Problem::Login | Problem::Missing => {
            format!("The login of Git for {} can't read the pipelines. Use an access token.", account.host)
        }
        Problem::Other(text) => text,
    })?;
    account.login = login;
    if let Some(old) = office
        .accounts()
        .into_iter()
        .find(|old| (old.provider, &old.host, &old.name) == (account.provider, &account.host, &account.name))
    {
        account.id = old.id;
    }
    if account.token {
        secret::write(&account.secret(), &account.name, &password)?;
    } else {
        // Git also does this after a login that works. Then you do not have to sign in again.
        let _ = tell_git(&account, "approve", &account.login, Some(&password), false).await;
    }
    office.keys.lock().unwrap().insert(account.id.clone(), (key, Instant::now()));
    office.keep_account(account.clone());
    Ok(account)
}

/// Forgets an account. The login of Git itself stays.
pub fn disconnect(office: &Office, id: &str) {
    if let Some(account) = office.accounts().into_iter().find(|a| a.id == id && a.token) {
        secret::delete(&account.secret());
    }
    office.keys.lock().unwrap().remove(id);
    office.forget_account(id);
}

/// The value of the header Authorization. `again`: the server did not accept the last one.
pub async fn key(office: &Office, account: &Account, again: bool) -> Result<String, String> {
    if !again
        && let Some((key, at)) = office.keys.lock().unwrap().get(&account.id)
        && at.elapsed() < FRESH
    {
        return Ok(key.clone());
    }
    let password = if account.token {
        secret::read(&account.secret())
            .ok_or("Windows no longer has the token. Connect the account again.")?
    } else {
        fill(account, false).await?.1
    };
    let key = header(account.provider, &password);
    office.keys.lock().unwrap().insert(account.id.clone(), (key.clone(), Instant::now()));
    Ok(key)
}

fn header(provider: Provider, password: &str) -> String {
    // Azure DevOps has two kinds: the login of a person, which starts like this, and a token that you made.
    if provider == Provider::Azure && !password.starts_with("eyJ") {
        return format!("Basic {}", base64(format!(":{password}").as_bytes()));
    }
    format!("Bearer {password}")
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let number = part.iter().fold(0u32, |n, byte| n << 8 | u32::from(*byte)) << (8 * (3 - part.len()));
        for place in 0..4 {
            let letter = LETTERS[(number >> (18 - 6 * place) & 63) as usize] as char;
            out.push(if place <= part.len() { letter } else { '=' });
        }
    }
    out
}

/// Asks Git for the login. `ask`: Git can open a window or a page in which you sign in.
async fn fill(account: &Account, ask: bool) -> Result<(String, String), String> {
    let answer = tell_git(account, "fill", &account.login, None, ask).await?;
    let field = |name: &str| answer.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
    match (field("username"), field("password")) {
        (user, Some(password)) if !password.is_empty() => Ok((user.unwrap_or("").into(), password.into())),
        _ => Err(no_login(&account.host)),
    }
}

fn no_login(host: &str) -> String {
    format!("Git has no login for {host}. Connect the account again, or use an access token.")
}

async fn tell_git(
    account: &Account,
    what: &str,
    login: &str,
    password: Option<&str>,
    ask: bool,
) -> Result<String, String> {
    let (server, path) = account.host.split_once('/').unwrap_or((&account.host, ""));
    let mut lines = vec![format!("protocol={}", root(server).split(':').next().unwrap_or("https"))];
    lines.push(format!("host={server}"));
    if !path.is_empty() {
        lines.push(format!("path={path}"));
    }
    if !login.is_empty() {
        lines.push(format!("username={login}"));
    }
    if let Some(password) = password {
        lines.push(format!("password={password}"));
    }
    let mut command = git::program(None, ask);
    // The login of a person can read pipelines. The other kind can only read and write code.
    command.args(["-c", "credential.azreposCredentialType=oauth", "-c", "credential.useHttpPath=true"]);
    command.args(["credential", what]);
    let time = if ask { SIGN_IN } else { Duration::from_secs(20) };
    let (status, output, _) =
        tools::finish_with(command, time, Some(&format!("{}\n\n", lines.join("\n")))).await?;
    match status {
        None if ask => Err("The login took too long. Try it again.".into()),
        Some(status) if status.success() => Ok(output),
        _ => Err(no_login(&account.host)),
    }
}

/// The credential manager of Windows.
#[cfg(windows)]
mod secret {
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
        CredWriteW,
    };
    use windows::core::{HSTRING, PWSTR};

    pub fn write(name: &str, user: &str, value: &str) -> Result<(), String> {
        let (mut name, mut user) = (wide(name), wide(user));
        let mut bytes = value.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            UserName: PWSTR(user.as_mut_ptr()),
            CredentialBlobSize: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..CREDENTIALW::default()
        };
        // SAFETY: all texts end with a zero, and they live until the call returns.
        unsafe { CredWriteW(&raw const credential, 0) }
            .map_err(|e| format!("Windows can't keep the token: {e}"))
    }

    pub fn read(name: &str) -> Option<String> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: Windows gives a block of memory, and we free it after we copied the value.
        unsafe {
            CredReadW(&HSTRING::from(name), CRED_TYPE_GENERIC, None, &raw mut found).ok()?;
            let size = (*found).CredentialBlobSize as usize;
            let bytes = std::slice::from_raw_parts((*found).CredentialBlob, size).to_vec();
            CredFree(found.cast());
            String::from_utf8(bytes).ok()
        }
    }

    pub fn delete(name: &str) {
        // SAFETY: the text ends with a zero.
        let _ = unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
}

#[cfg(not(windows))]
mod secret {
    pub fn write(_: &str, _: &str, _: &str) -> Result<(), String> {
        Err("The office keeps tokens only on Windows. Sign in with Git.".into())
    }
    pub fn read(_: &str) -> Option<String> {
        None
    }
    pub fn delete(_: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn you_can_give_a_server_in_different_ways() {
        let host = |provider, typed| host_of(provider, typed).unwrap();
        assert_eq!(host(Provider::Github, ""), "github.com");
        assert_eq!(host(Provider::Gitlab, " https://GitLab.example.com/group/shop "), "gitlab.example.com");
        for typed in ["acme", "https://dev.azure.com/acme/Shop", "acme.visualstudio.com"] {
            assert_eq!(host(Provider::Azure, typed), "dev.azure.com/acme");
        }
        assert_eq!(host(Provider::Azure, "https://tfs.example.com/tfs/Main/"), "tfs.example.com/tfs/Main");
        for wrong in ["a b", "me@evil.com", "x\nhost=evil.com", "a\\b"] {
            assert!(host_of(Provider::Gitlab, wrong).is_err(), "{wrong}");
        }
        assert!(host_of(Provider::Azure, "").is_err() && host_of(Provider::Other, "x.com").is_err());
    }

    #[test]
    fn a_token_of_azure_goes_in_another_form() {
        assert_eq!(header(Provider::Azure, "abc"), "Basic OmFiYw==");
        assert_eq!(header(Provider::Azure, "eyJx"), "Bearer eyJx");
        assert_eq!(header(Provider::Gitlab, "abc"), "Bearer abc");
        assert_eq!(
            (base64(b"a"), base64(b"ab"), base64(b"abc")),
            ("YQ==".into(), "YWI=".into(), "YWJj".into())
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_keeps_a_token() {
        let name = format!("TheOffice-test:{}", random_id());
        secret::write(&name, "me", "a-test-value").unwrap();
        assert_eq!(secret::read(&name).as_deref(), Some("a-test-value"));
        secret::delete(&name);
        assert_eq!(secret::read(&name), None);
    }
}
