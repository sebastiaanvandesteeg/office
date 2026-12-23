//! The servers that have your repositories: GitHub, GitLab and Azure DevOps. The office reads the pipelines
//! there, and changes nothing.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const TIME: Duration = Duration::from_secs(20);
/// The end of a log is the part that tells what went wrong.
const LOG: usize = 8000;
/// How many pipelines of a branch you see.
const COUNT: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Github,
    Gitlab,
    Azure,
    #[default]
    Other,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitlab => "GitLab",
            Self::Azure => "Azure DevOps",
            Self::Other => "a Git server",
        }
    }
}

/// The place of a repository on a server.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct Place {
    pub provider: Provider,
    /// Such as "github.com", or "dev.azure.com/organization".
    pub host: String,
    /// "owner/repository". For Azure DevOps, "project/repository".
    pub path: String,
}

/// The address of a server. Only a server on this computer can do without encryption, for tests.
pub fn root(host: &str) -> String {
    let name = host.split(['/', ':']).next().unwrap_or("");
    let local = matches!(name, "127.0.0.1" | "localhost");
    format!("{}://{host}", if local { "http" } else { "https" })
}

/// Writes a text so that it is one part of an address.
pub fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
        out
    })
}

pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3)).flatten();
        if let Some(byte) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Place {
    /// Finds the server in the address of a remote. `known` tells what runs on the servers of your accounts.
    pub fn of(remote: &str, known: &[(String, Provider)]) -> Option<Self> {
        let remote = remote.trim();
        let (host, path) = if remote.contains("://") {
            let url = Url::parse(remote)
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https" | "ssh" | "git"))?;
            let web = url.scheme().starts_with("http");
            let port = url.port().filter(|_| web).map(|port| format!(":{port}")).unwrap_or_default();
            (format!("{}{port}", url.host_str()?), decode(url.path()))
        } else {
            // The short form of SSH: git@host:path. A single letter is a drive of Windows.
            let (host, path) = remote.split_once(':')?;
            let host = host.rsplit('@').next()?;
            if host.len() < 2 || host.contains(['/', '\\']) {
                return None;
            }
            (host.to_string(), path.to_string())
        };
        let host = host.to_lowercase();
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path).to_string();
        if path.is_empty() {
            return None;
        }
        if let Some(place) = Self::azure(&host, &path) {
            return Some(place);
        }
        let name = |word: &str| host.split(['.', '-', ':']).any(|part| part == word);
        let provider = known.iter().find(|(known, _)| *known == host).map(|(_, provider)| *provider);
        let provider = provider.unwrap_or(match () {
            () if name("github") => Provider::Github,
            () if name("gitlab") => Provider::Gitlab,
            () => Provider::Other,
        });
        Some(Self { provider, host, path })
    }

    fn azure(host: &str, path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.split('/').collect();
        let place = |organization: &str, project: &str, repository: &str| {
            Some(Self {
                provider: Provider::Azure,
                host: format!("dev.azure.com/{organization}"),
                path: format!("{project}/{repository}"),
            })
        };
        // SSH: v3/organization/project/repository.
        if (host == "ssh.dev.azure.com" || host.ends_with(".visualstudio.com")) && parts[0] == "v3" {
            return place(parts.get(1)?, parts.get(2)?, parts.get(3)?);
        }
        let git = parts.iter().position(|part| *part == "_git")?;
        let repository = parts.get(git + 1)?;
        // Without a project in the address, it has the same name as the repository.
        let organization = host.strip_suffix(".visualstudio.com");
        let start = usize::from(organization.is_none() && host == "dev.azure.com");
        let project = if git > start { parts[git - 1] } else { repository };
        if let Some(organization) = organization {
            let project = if project == "DefaultCollection" { repository } else { project };
            return place(organization, project, repository);
        }
        if host == "dev.azure.com" {
            return place(parts[0], project, repository);
        }
        // Azure DevOps Server has a collection in the address.
        let collection =
            parts[..git.saturating_sub(1)].iter().map(|part| format!("/{part}")).collect::<String>();
        Some(Self {
            provider: Provider::Azure,
            host: format!("{host}{collection}"),
            path: format!("{project}/{repository}"),
        })
    }

    fn halves(&self) -> (&str, &str) {
        self.path.rsplit_once('/').unwrap_or((&self.path, &self.path))
    }

    /// The page of the repository.
    pub fn web(&self) -> String {
        let root = root(&self.host);
        let path = |path: &str| path.split('/').map(encode).collect::<Vec<_>>().join("/");
        match self.provider {
            Provider::Azure => {
                let (project, repository) = self.halves();
                format!("{root}/{}/_git/{}", encode(project), encode(repository))
            }
            _ => format!("{root}/{}", path(&self.path)),
        }
    }

    /// The page on which you ask to merge a branch. The page of an unknown server is unknown too.
    pub fn new_request(&self, branch: &str) -> Option<String> {
        let (web, branch) = (self.web(), encode(branch));
        match self.provider {
            Provider::Github => Some(format!("{web}/compare/{branch}?expand=1")),
            Provider::Gitlab => {
                Some(format!("{web}/-/merge_requests/new?merge_request%5Bsource_branch%5D={branch}"))
            }
            Provider::Azure => Some(format!("{web}/pullrequestcreate?sourceRef={branch}")),
            Provider::Other => None,
        }
    }
}

/// How a pipeline or a job does, in the same words for each server.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Bad,
    Waiting,
    Good,
    Stopped,
}

impl State {
    pub fn words(self) -> &'static str {
        match self {
            Self::Running => "runs",
            Self::Bad => "failed",
            Self::Waiting => "waits",
            Self::Good => "passed",
            Self::Stopped => "stopped",
        }
    }

    /// It can still change.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }

    fn of(word: &str) -> Self {
        match word {
            "running" | "in_progress" | "inProgress" | "canceling" | "cancelling" | "preparing" => {
                Self::Running
            }
            "success" | "succeeded" | "neutral" | "succeededWithIssues" => Self::Good,
            "failed" | "failure" | "timed_out" | "startup_failure" | "partiallySucceeded" => Self::Bad,
            "canceled" | "cancelled" | "skipped" | "stale" | "abandoned" => Self::Stopped,
            _ => Self::Waiting,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Pipeline {
    pub id: String,
    pub name: String,
    pub state: State,
    pub url: String,
    pub commit: String,
    /// The start, as the server writes it.
    pub at: String,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Job {
    /// For the log.
    pub id: String,
    pub name: String,
    pub stage: String,
    pub state: State,
    pub url: String,
}

/// The open request to merge the branch.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Request {
    pub number: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The server does not accept the login.
    Login,
    /// The server does not have this, or this login can't see it.
    Missing,
    Other(String),
}

/// A server with a login.
pub struct Server<'a> {
    pub http: &'a Client,
    pub provider: Provider,
    pub host: &'a str,
    /// The value of the header Authorization.
    pub key: &'a str,
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The pipeline that tells how the newest commit does. A commit can have more than one.
pub fn overall(list: &[Pipeline]) -> Option<&Pipeline> {
    let commit = &list.first()?.commit;
    let same = || list.iter().filter(|p| p.commit == *commit);
    [State::Running, State::Bad, State::Waiting, State::Good, State::Stopped]
        .iter()
        .find_map(|state| same().find(|p| p.state == *state))
}

impl Server<'_> {
    fn api(&self) -> String {
        let root = root(self.host);
        match self.provider {
            Provider::Github if self.host == "github.com" => "https://api.github.com".into(),
            Provider::Github => format!("{root}/api/v3"),
            Provider::Gitlab => format!("{root}/api/v4"),
            Provider::Azure | Provider::Other => root,
        }
    }

    async fn ask(&self, url: String, kind: &str) -> Result<String, Problem> {
        let request = self
            .http
            .get(url)
            .timeout(TIME)
            .header(header::AUTHORIZATION, self.key)
            .header(header::ACCEPT, kind)
            .header(header::USER_AGENT, "agent-office");
        let name = self.host.split('/').next().unwrap_or("");
        let answer = request.send().await.map_err(|e| {
            Problem::Other(if e.is_timeout() {
                format!("{name} does not answer.")
            } else {
                format!("Can't reach {name}.")
            })
        })?;
        match answer.status() {
            // Azure DevOps answers with its login page and 203.
            StatusCode::UNAUTHORIZED | StatusCode::NON_AUTHORITATIVE_INFORMATION => Err(Problem::Login),
            StatusCode::FORBIDDEN => {
                Err(Problem::Other(format!("This login has no permission for that on {name}.")))
            }
            StatusCode::NOT_FOUND => Err(Problem::Missing),
            status if status.is_success() => {
                answer.text().await.map_err(|_| Problem::Other(format!("The answer of {name} broke off.")))
            }
            status => Err(Problem::Other(format!("{name} gives the error {status}."))),
        }
    }

    async fn get(&self, path: String) -> Result<Value, Problem> {
        let answer = self.ask(format!("{}{path}", self.api()), "application/json").await?;
        // A page in place of data is a login page.
        serde_json::from_str(&answer).map_err(|_| Problem::Login)
    }

    /// The name of your account. This also tells if the login works.
    pub async fn who(&self) -> Result<String, Problem> {
        match self.provider {
            Provider::Github => Ok(text(&self.get("/user".into()).await?["login"])),
            Provider::Gitlab => {
                let name = text(&self.get("/user".into()).await?["username"]);
                // Only a token tells its permissions here. For another login, the answer is an error.
                if let Ok(token) = self.get("/personal_access_tokens/self".into()).await
                    && let Some(scopes) = token["scopes"].as_array()
                    && !scopes.iter().any(|scope| scope == "api" || scope == "read_api")
                {
                    let text = "This token can't read pipelines. Make one with the scope read_api.";
                    return Err(Problem::Other(text.into()));
                }
                Ok(name)
            }
            Provider::Azure => {
                let found = self.get("/_apis/connectionData?api-version=7.1-preview".into()).await?;
                let user = &found["authenticatedUser"];
                match text(&user["providerDisplayName"]) {
                    name if name.is_empty() || name == "Anonymous" => Err(Problem::Login),
                    name => Ok(name),
                }
            }
            Provider::Other => Err(Problem::Other("The office can't sign in on this server.".into())),
        }
    }

    /// The newest pipelines of a branch, and the open request to merge it.
    pub async fn pipelines(
        &self,
        place: &Place,
        branch: &str,
    ) -> Result<(Vec<Pipeline>, Option<Request>), Problem> {
        match self.provider {
            Provider::Github => self.github(place, branch).await,
            Provider::Gitlab => self.gitlab(place, branch).await,
            Provider::Azure => self.azure(place, branch).await,
            Provider::Other => Ok((Vec::new(), None)),
        }
    }

    async fn github(&self, place: &Place, branch: &str) -> Result<(Vec<Pipeline>, Option<Request>), Problem> {
        let repo = format!("/repos/{}", place.path.split('/').map(encode).collect::<Vec<_>>().join("/"));
        let owner = place.path.split('/').next().unwrap_or("");
        let (runs, requests) = tokio::join!(
            self.get(format!("{repo}/actions/runs?branch={}&per_page={COUNT}", encode(branch))),
            self.get(format!("{repo}/pulls?head={}:{}&state=open", encode(owner), encode(branch)))
        );
        let list = runs?["workflow_runs"].as_array().cloned().unwrap_or_default();
        let list = list.iter().map(|run| Pipeline {
            id: text(&run["id"]),
            name: text(&run["name"]),
            state: State::of(run["conclusion"].as_str().or(run["status"].as_str()).unwrap_or("")),
            url: text(&run["html_url"]),
            commit: text(&run["head_sha"]),
            at: text(&run["created_at"]),
        });
        let request = requests.ok().and_then(|all| {
            let one = all.get(0)?;
            let number = format!("#{}", text(&one["number"]));
            Some(Request { number, title: text(&one["title"]), url: text(&one["html_url"]) })
        });
        Ok((list.collect(), request))
    }

    async fn gitlab(&self, place: &Place, branch: &str) -> Result<(Vec<Pipeline>, Option<Request>), Problem> {
        let project = format!("/projects/{}", encode(&place.path));
        let branch = encode(branch);
        let (own, requests) = tokio::join!(
            self.get(format!("{project}/pipelines?ref={branch}&per_page={COUNT}")),
            self.get(format!("{project}/merge_requests?source_branch={branch}&state=opened&per_page=1"))
        );
        let mut list = own?.as_array().cloned().unwrap_or_default();
        let request = requests.ok().and_then(|all| all.get(0).cloned());
        if let Some(request) = &request {
            // The pipelines of a merge request are not in the list of the branch.
            let path =
                format!("{project}/merge_requests/{}/pipelines?per_page={COUNT}", text(&request["iid"]));
            let more = self.get(path).await.ok();
            list.extend(more.as_ref().and_then(Value::as_array).cloned().unwrap_or_default());
        }
        list.sort_by_key(|p| std::cmp::Reverse(p["id"].as_u64()));
        list.dedup_by_key(|p| p["id"].as_u64());
        let name = |p: &Value| match p["name"].as_str().filter(|name| !name.is_empty()) {
            Some(name) => name.to_string(),
            None if p["source"] == "merge_request_event" => "Merge request pipeline".into(),
            None => "Pipeline".into(),
        };
        let list = list.iter().take(COUNT).map(|p| Pipeline {
            id: text(&p["id"]),
            name: name(p),
            state: State::of(p["status"].as_str().unwrap_or("")),
            url: text(&p["web_url"]),
            commit: text(&p["sha"]),
            at: text(&p["created_at"]),
        });
        let request = request.map(|one| Request {
            number: format!("!{}", text(&one["iid"])),
            title: text(&one["title"]),
            url: text(&one["web_url"]),
        });
        Ok((list.collect(), request))
    }

    async fn azure(&self, place: &Place, branch: &str) -> Result<(Vec<Pipeline>, Option<Request>), Problem> {
        let (project, repository) = place.halves();
        let api = format!("/{}/_apis", encode(project));
        let repo = format!("{api}/git/repositories/{}", encode(repository));
        let found = self.get(format!("{repo}?api-version=7.1")).await?;
        let builds = |reference: String| {
            format!(
                "{api}/build/builds?branchName={}&repositoryId={}&repositoryType=TfsGit\
                 &queryOrder=queueTimeDescending&$top={COUNT}&api-version=7.1",
                encode(&reference),
                encode(&text(&found["id"]))
            )
        };
        let source = encode(&format!("refs/heads/{branch}"));
        let (own, requests) = tokio::join!(
            self.get(builds(format!("refs/heads/{branch}"))),
            self.get(format!(
                "{repo}/pullrequests?searchCriteria.sourceRefName={source}&searchCriteria.status=active\
                 &api-version=7.1"
            ))
        );
        let mut list = own?["value"].as_array().cloned().unwrap_or_default();
        let request = requests.ok().and_then(|all| all["value"].get(0).cloned());
        if let Some(request) = &request {
            let number = text(&request["pullRequestId"]);
            // The commit of such a build is a merge that Azure DevOps made.
            let more = self.get(builds(format!("refs/pull/{number}/merge"))).await.ok();
            list.extend(more.and_then(|all| all["value"].as_array().cloned()).unwrap_or_default());
        }
        list.sort_by_key(|build| std::cmp::Reverse(build["id"].as_u64()));
        let list = list.iter().take(COUNT).map(|build| Pipeline {
            id: text(&build["id"]),
            name: text(&build["definition"]["name"]),
            state: State::of(match build["status"].as_str() {
                Some("completed") => build["result"].as_str().unwrap_or(""),
                status => status.unwrap_or(""),
            }),
            url: text(&build["_links"]["web"]["href"]),
            commit: text(&build["sourceVersion"]),
            at: text(&build["queueTime"]),
        });
        let web = place.web();
        let request = request.map(|one| {
            let number = text(&one["pullRequestId"]);
            Request {
                url: format!("{web}/pullrequest/{number}"),
                number: format!("!{number}"),
                title: text(&one["title"]),
            }
        });
        Ok((list.collect(), request))
    }

    /// The jobs of a pipeline, in the order in which they run.
    pub async fn jobs(&self, place: &Place, pipeline: &str) -> Result<Vec<Job>, Problem> {
        let id = encode(pipeline);
        match self.provider {
            Provider::Github => {
                let repo = place.path.split('/').map(encode).collect::<Vec<_>>().join("/");
                let found = self.get(format!("/repos/{repo}/actions/runs/{id}/jobs?per_page=100")).await?;
                let jobs = found["jobs"].as_array().cloned().unwrap_or_default();
                Ok(jobs
                    .iter()
                    .map(|job| Job {
                        id: text(&job["id"]),
                        name: text(&job["name"]),
                        stage: String::new(),
                        state: State::of(job["conclusion"].as_str().or(job["status"].as_str()).unwrap_or("")),
                        url: text(&job["html_url"]),
                    })
                    .collect())
            }
            Provider::Gitlab => {
                let project = encode(&place.path);
                let found = self.get(format!("/projects/{project}/pipelines/{id}/jobs?per_page=100")).await?;
                let mut jobs = found.as_array().cloned().unwrap_or_default();
                jobs.sort_by_key(|job| job["id"].as_u64());
                Ok(jobs
                    .iter()
                    .map(|job| Job {
                        id: text(&job["id"]),
                        name: text(&job["name"]),
                        stage: text(&job["stage"]),
                        state: State::of(job["status"].as_str().unwrap_or("")),
                        url: text(&job["web_url"]),
                    })
                    .collect())
            }
            Provider::Azure => {
                let (project, _) = place.halves();
                let project = encode(project);
                let path = format!("/{project}/_apis/build/builds/{id}/timeline?api-version=7.1");
                let found = self.get(path).await?;
                let records = found["records"].as_array().cloned().unwrap_or_default();
                let parent = |record: &Value| records.iter().find(|r| r["id"] == record["parentId"]);
                let stage = |job: &Value| {
                    let above = parent(job).and_then(&parent).map(|stage| text(&stage["name"]));
                    above.filter(|name| name != "__default").unwrap_or_default()
                };
                let mut jobs: Vec<&Value> = records.iter().filter(|r| r["type"] == "Job").collect();
                jobs.sort_by_key(|job| {
                    let above = parent(job).and_then(&parent);
                    (above.and_then(|stage| stage["order"].as_u64()), job["order"].as_u64())
                });
                let web = format!("{}/{project}/_build/results?buildId={id}&view=logs", root(self.host));
                Ok(jobs
                    .iter()
                    .map(|job| Job {
                        id: match job["log"]["id"].as_u64() {
                            Some(log) => format!("{id}/{log}"),
                            None => String::new(),
                        },
                        name: text(&job["name"]),
                        stage: stage(job),
                        state: State::of(match job["state"].as_str() {
                            Some("completed") => job["result"].as_str().unwrap_or(""),
                            state => state.unwrap_or(""),
                        }),
                        url: format!("{web}&j={}", encode(&text(&job["id"]))),
                    })
                    .collect())
            }
            Provider::Other => Ok(Vec::new()),
        }
    }

    /// The end of the log of a job.
    pub async fn log(&self, place: &Place, job: &str) -> Result<String, Problem> {
        let path = match self.provider {
            Provider::Github => {
                let repo = place.path.split('/').map(encode).collect::<Vec<_>>().join("/");
                format!("/repos/{repo}/actions/jobs/{}/logs", encode(job))
            }
            Provider::Gitlab => format!("/projects/{}/jobs/{}/trace", encode(&place.path), encode(job)),
            Provider::Azure => {
                let (build, log) = job.split_once('/').ok_or(Problem::Missing)?;
                let project = encode(place.halves().0);
                let (build, log) = (encode(build), encode(log));
                format!("/{project}/_apis/build/builds/{build}/logs/{log}?api-version=7.1")
            }
            Provider::Other => return Err(Problem::Missing),
        };
        let log = clean(&self.ask(format!("{}{path}", self.api()), "text/plain, */*").await?);
        let extra = log.chars().count().saturating_sub(LOG);
        Ok(match extra {
            0 => log,
            _ => format!("[the start is cut]\n{}", log.chars().skip(extra).collect::<String>()),
        })
    }
}

/// Removes the colors and the marks for sections from a log.
fn clean(log: &str) -> String {
    let lines = log.lines().map(|line| {
        // A later text on the same line writes over the earlier one.
        let line = line.trim_end_matches('\r').rsplit('\r').next().unwrap_or("");
        let mut out = String::with_capacity(line.len());
        let mut letters = line.chars();
        while let Some(letter) = letters.next() {
            if letter != '\u{1b}' {
                out.push(letter);
            } else if letters.next() == Some('[') {
                let _ = letters.find(|c| c.is_ascii_alphabetic());
            }
        }
        out.trim_end().to_string()
    });
    lines.filter(|line| !line.is_empty() && !line.starts_with("section_")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(remote: &str) -> (Provider, String, String) {
        let Place { provider, host, path } = Place::of(remote, &[]).unwrap();
        (provider, host, path)
    }

    fn known(provider: Provider, host: &str, path: &str) -> (Provider, String, String) {
        (provider, host.into(), path.into())
    }

    #[test]
    fn finds_the_server_in_each_form_of_a_remote() {
        let github = known(Provider::Github, "github.com", "rust-lang/cargo");
        assert_eq!(place("https://github.com/rust-lang/cargo.git"), github);
        assert_eq!(place("git@github.com:rust-lang/cargo.git"), github);
        assert_eq!(place("ssh://git@github.com:22/rust-lang/cargo"), github);
        // A password in the address does not stay in it.
        assert_eq!(place("https://me:secret@github.com/rust-lang/cargo"), github);
        let gitlab = known(Provider::Gitlab, "gitlab.example.com", "group/sub/shop");
        assert_eq!(place("https://gitlab.example.com/group/sub/shop.git"), gitlab);
        assert_eq!(place("git@gitlab.example.com:group/sub/shop.git"), gitlab);
        let azure = known(Provider::Azure, "dev.azure.com/acme", "Web Shop/api");
        for remote in [
            "https://dev.azure.com/acme/Web%20Shop/_git/api",
            "https://acme@dev.azure.com/acme/Web%20Shop/_git/api",
            "https://acme.visualstudio.com/Web%20Shop/_git/api",
            "https://acme.visualstudio.com/DefaultCollection/Web%20Shop/_git/api",
        ] {
            assert_eq!(place(remote), azure, "{remote}");
        }
        let short = known(Provider::Azure, "dev.azure.com/acme", "api/api");
        assert_eq!(place("https://dev.azure.com/acme/_git/api"), short);
        assert_eq!(place("https://acme.visualstudio.com/_git/api"), short);
        assert_eq!(place("git@ssh.dev.azure.com:v3/acme/api/api"), short);
        let own = known(Provider::Azure, "tfs.example.com/tfs/Main", "Shop/api");
        assert_eq!(place("https://tfs.example.com/tfs/Main/Shop/_git/api"), own);
    }

    #[test]
    fn an_unknown_server_gets_its_kind_from_your_account() {
        let remote = "https://code.example.com/group/shop.git";
        assert_eq!(place(remote).0, Provider::Other);
        let accounts = [("code.example.com".to_string(), Provider::Gitlab)];
        assert_eq!(Place::of(remote, &accounts).unwrap().provider, Provider::Gitlab);
        for local in
            ["C:\\work\\shop.git", "D:/work/shop", "../shop", "/srv/shop.git", "file:///srv/shop", ""]
        {
            assert_eq!(Place::of(local, &[]), None, "{local}");
        }
        // The word must be a part of the name on its own.
        assert_eq!(place("https://notgitlab.com/a/b").0, Provider::Other);
    }

    #[test]
    fn pages_of_a_repository_are_right() {
        let azure = Place::of("https://dev.azure.com/acme/Web%20Shop/_git/api", &[]).unwrap();
        assert_eq!(azure.web(), "https://dev.azure.com/acme/Web%20Shop/_git/api");
        let gitlab = Place::of("git@gitlab.com:group/shop.git", &[]).unwrap();
        assert_eq!(
            gitlab.new_request("feature/cart").unwrap(),
            "https://gitlab.com/group/shop/-/merge_requests/new?merge_request%5Bsource_branch%5D=feature%2Fcart"
        );
        assert_eq!(decode("a%20b%2"), "a b%2");
        // A key never goes over a connection that others can read.
        assert_eq!(root("gitlab.example.com"), "https://gitlab.example.com");
        assert_eq!(root("127.0.0.1:80"), "http://127.0.0.1:80");
        assert_eq!(root("localhost.evil.com"), "https://localhost.evil.com");
    }

    #[test]
    fn the_newest_commit_decides_and_a_failure_counts() {
        let one = |commit: &str, state: State| Pipeline {
            id: "1".into(),
            name: "Build".into(),
            state,
            url: String::new(),
            commit: commit.into(),
            at: String::new(),
        };
        let list = [one("b", State::Good), one("b", State::Bad), one("a", State::Running)];
        assert_eq!(overall(&list).unwrap().state, State::Bad);
        assert_eq!(overall(&list[..1]).unwrap().state, State::Good);
        assert!(overall(&[]).is_none());
    }

    #[test]
    fn a_log_loses_its_colors_and_marks() {
        let log = "section_start:1:build\r\u{1b}[0K\u{1b}[32;1mBuild\u{1b}[0;m\r\n10%\r50%\r100%\n\u{1b}[31merror: x\u{1b}[0m\n";
        assert_eq!(clean(log), "Build\n100%\nerror: x");
    }
}
