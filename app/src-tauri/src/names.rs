//! Finds a package by name on the usual sites, and lists the files it offers.

use crate::cases::Result;
use crate::net::{Checksum, Net, Offer};
use basira_core::tools::runner::{End, Run, run};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Winget,
    Npm,
    Pypi,
    Crates,
    Nuget,
    Github,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub source: Source,
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
pub struct Files {
    pub package: Package,
    pub files: Vec<Offer>,
}

/// Where the sites are. Tests use a pretend one.
pub struct Sites {
    npm: String,
    pypi: String,
    crates: String,
    nuget: String,
    github: String,
}

impl Default for Sites {
    fn default() -> Self {
        Self {
            npm: "https://registry.npmjs.org".into(),
            pypi: "https://pypi.org".into(),
            crates: "https://crates.io".into(),
            nuget: "https://api.nuget.org/v3/index.json".into(),
            github: "https://api.github.com".into(),
        }
    }
}

const GITHUB: &[(&str, &str)] = &[("accept", "application/vnd.github+json")];

/// Builds an address. Each part is escaped, so a name can't change the path.
fn address(base: &str, parts: &[&str], query: &[(&str, &str)]) -> Result<Url> {
    let mut url = Url::parse(base).map_err(|e| e.to_string())?;
    if parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
        return Err("That is not a valid name.".into());
    }
    if !parts.is_empty() {
        url.path_segments_mut()
            .map_err(|()| "That is not a valid address.")?
            .pop_if_empty()
            .extend(parts);
    }
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn unknown() -> String {
    "The site doesn't know that name.".into()
}

pub async fn search(net: &Net, sites: &Sites, source: Source, name: &str) -> Result<Vec<Package>> {
    let name = name.trim();
    if name.is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
        return Err("Type a name first.".into());
    }
    let package = |id: String, publisher, version, description| Package {
        source,
        name: id.clone(),
        id,
        publisher,
        version,
        description,
    };
    match source {
        Source::Winget => winget_search(name.to_owned()).await,
        Source::Npm => {
            let url = address(
                &sites.npm,
                &["-", "v1", "search"],
                &[("text", name), ("size", "10")],
            )?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            Ok(list(&answer["objects"])
                .iter()
                .map(|o| &o["package"])
                .map(|p| {
                    package(
                        text(&p["name"]),
                        text(&p["publisher"]["username"]),
                        text(&p["version"]),
                        text(&p["description"]),
                    )
                })
                .collect())
        }
        // PyPI has no search for programs, so only the exact name works.
        Source::Pypi => {
            let url = address(&sites.pypi, &["pypi", name, "json"], &[])?;
            let Some(answer) = net.json(url, &[]).await? else {
                return Ok(Vec::new());
            };
            let info = &answer["info"];
            Ok(vec![package(
                text(&info["name"]),
                text(&info["author"]),
                text(&info["version"]),
                text(&info["summary"]),
            )])
        }
        Source::Crates => {
            let url = address(
                &sites.crates,
                &["api", "v1", "crates"],
                &[("q", name), ("per_page", "10")],
            )?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            Ok(list(&answer["crates"])
                .iter()
                .map(|c| {
                    package(
                        text(&c["name"]),
                        String::new(),
                        text(&c["max_version"]),
                        text(&c["description"]),
                    )
                })
                .collect())
        }
        Source::Nuget => {
            let base = nuget_service(net, sites, "SearchQueryService").await?;
            let url = address(&base, &[], &[("q", name), ("take", "10")])?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            Ok(list(&answer["data"])
                .iter()
                .map(|p| {
                    let owners: Vec<String> = match &p["owners"] {
                        Value::Array(names) => names.iter().map(text).collect(),
                        one => vec![text(one)],
                    };
                    package(
                        text(&p["id"]),
                        owners.join(", "),
                        text(&p["version"]),
                        text(&p["description"]),
                    )
                })
                .collect())
        }
        Source::Github => {
            let (owner, repo) = owner_and_repo(name)?;
            let project = project(net, sites, owner, repo).await?;
            let license = match text(&project["license"]["spdx_id"]) {
                none if none.is_empty() || none == "NOASSERTION" => {
                    "Licence not recognised by GitHub".to_owned()
                }
                license => format!("Licence: {license}"),
            };
            let mut found = vec![Package {
                source,
                id: format!("{owner}/{repo}"),
                name: SOURCE_CODE.into(),
                publisher: owner.to_owned(),
                version: text(&project["default_branch"]),
                description: format!("{license}. {}", text(&project["description"])),
            }];
            let url = address(
                &sites.github,
                &["repos", owner, repo, "releases"],
                &[("per_page", "10")],
            )?;
            let answer = net
                .json(url, GITHUB)
                .await?
                .ok_or("GitHub has no such public project.")?;
            let releases = list(&answer).iter().filter(|r| r["draft"] != true);
            found.extend(releases.map(|r| Package {
                source,
                id: format!("{owner}/{repo}"),
                name: match text(&r["name"]) {
                    name if name.is_empty() => text(&r["tag_name"]),
                    name => name,
                },
                publisher: owner.to_owned(),
                version: text(&r["tag_name"]),
                description: format!(
                    "{} files{}",
                    list(&r["assets"]).len(),
                    if r["prerelease"] == true {
                        ", a test version"
                    } else {
                        ""
                    }
                ),
            }));
            Ok(found)
        }
    }
}

/// How the list names a project's source code, next to its releases.
const SOURCE_CODE: &str = "Source code";

async fn project(net: &Net, sites: &Sites, owner: &str, repo: &str) -> Result<Value> {
    let url = address(&sites.github, &["repos", owner, repo], &[])?;
    let answer = net.json(url, GITHUB).await?;
    Ok(
        answer
            .ok_or("GitHub has no such public project. Private ones can't be downloaded here.")?,
    )
}

/// The source code of one branch or version, as GitHub packs it.
fn source_code(
    net: &Net,
    sites: &Sites,
    (owner, repo): (&str, &str),
    version: &str,
    project: &Value,
) -> Result<Offer> {
    let mut parts = vec!["repos", owner, repo, "zipball"];
    // A branch name can hold slashes.
    parts.extend(version.split('/'));
    let url = address(&sites.github, &parts, &[])?;
    let hint = project["size"].as_u64().map(|kb| {
        format!(
            "GitHub packs the source code when asked, so it can't tell the size before. \
             The project with its whole history takes about {} MB there, and one version \
             is usually much smaller.",
            kb.div_ceil(1024)
        )
    });
    let safe = version.replace(
        |c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c),
        "-",
    );
    Ok(Offer {
        host: net
            .parse(url.as_str())?
            .host_str()
            .unwrap_or_default()
            .to_owned(),
        url: url.into(),
        name: format!("{repo}-{safe}.zip"),
        size: None,
        checksum: None,
        hint: hint.unwrap_or_default(),
    })
}

/// A link to a project's page on GitHub leads to its source code. `None` for
/// any other link, also for one to a single file on GitHub.
pub async fn source_of_link(net: &Net, sites: &Sites, link: &str) -> Result<Option<Offer>> {
    let Ok(url) = net.parse(link) else {
        return Ok(None);
    };
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) {
        return Ok(None);
    }
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let (name, branch) = match parts[..] {
        [owner, repo] => (format!("{owner}/{repo}"), None),
        [owner, repo, "tree", branch, ..] => (format!("{owner}/{repo}"), Some(branch)),
        _ => return Ok(None),
    };
    let (owner, repo) = owner_and_repo(&name)?;
    let project = project(net, sites, owner, repo).await?;
    let main = text(&project["default_branch"]);
    let branch = branch.unwrap_or(&main);
    source_code(net, sites, (owner, repo), branch, &project).map(Some)
}

/// Accepts `owner/repo` and a link to the project's page.
fn owner_and_repo(text: &str) -> Result<(&str, &str)> {
    let short = text
        .trim_start_matches("https://")
        .trim_start_matches("www.")
        .trim_start_matches("github.com/");
    let mut parts = short.split('/');
    let valid = |s: &&str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    match (parts.next().filter(valid), parts.next().filter(valid)) {
        (Some(owner), Some(repo)) => Ok((owner, repo.trim_end_matches(".git"))),
        _ => Err("Write it as owner/repo, for example obsidianmd/obsidian-releases.".into()),
    }
}

/// NuGet lists the addresses of its services in one place.
async fn nuget_service(net: &Net, sites: &Sites, kind: &str) -> Result<String> {
    let index = net
        .json(address(&sites.nuget, &[], &[])?, &[])
        .await?
        .ok_or("NuGet's list of services is gone.")?;
    list(&index["resources"])
        .iter()
        .find(|r| {
            let found = r["@type"].as_str().unwrap_or_default();
            found == kind || found.strip_prefix(kind).is_some_and(|v| v.starts_with('/'))
        })
        .map(|r| text(&r["@id"]))
        .ok_or_else(|| "NuGet doesn't offer this service any more.".into())
}

/// The files of one package version, each with its size and checksum if known.
pub async fn files(net: &Net, sites: &Sites, package: Package) -> Result<Files> {
    let (id, version) = (package.id.as_str(), package.version.as_str());
    let offer = |url: String, name: String, size: Option<u64>, checksum| -> Result<Offer> {
        let host = net.parse(&url)?.host_str().unwrap_or_default().to_owned();
        Ok(Offer {
            url,
            host,
            name,
            size,
            checksum,
            hint: String::new(),
        })
    };
    let mut package = package.clone();
    let mut files = match package.source {
        Source::Winget => {
            let details = winget_show(id.to_owned()).await?;
            package.publisher = details.publisher;
            package.version = details.version;
            let mut file = net.look(&details.url).await?;
            file.checksum = Checksum::sha256(&details.sha256);
            vec![file]
        }
        Source::Npm => {
            let url = address(&sites.npm, &[id, version], &[])?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            let dist = &answer["dist"];
            let checksum = dist["integrity"]
                .as_str()
                .and_then(|i| i.split(' ').find_map(|part| part.strip_prefix("sha512-")))
                .and_then(Checksum::sha512_base64);
            vec![offer(
                text(&dist["tarball"]),
                format!("{}-{version}.tgz", id.replace(['@', '/'], "")),
                None,
                checksum,
            )?]
        }
        Source::Pypi => {
            let url = address(&sites.pypi, &["pypi", id, version, "json"], &[])?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            list(&answer["urls"])
                .iter()
                .map(|f| {
                    offer(
                        text(&f["url"]),
                        text(&f["filename"]),
                        f["size"].as_u64(),
                        f["digests"]["sha256"].as_str().and_then(Checksum::sha256),
                    )
                })
                .collect::<Result<_>>()?
        }
        Source::Crates => {
            let url = address(&sites.crates, &["api", "v1", "crates", id, version], &[])?;
            let answer = net.json(url, &[]).await?.ok_or_else(unknown)?;
            let found = &answer["version"];
            let link = address(
                &sites.crates,
                &["api", "v1", "crates", id, version, "download"],
                &[],
            )?;
            vec![offer(
                link.into(),
                format!("{id}-{version}.crate"),
                found["crate_size"].as_u64(),
                found["checksum"].as_str().and_then(Checksum::sha256),
            )?]
        }
        Source::Nuget => {
            let base = nuget_service(net, sites, "PackageBaseAddress").await?;
            let id = id.to_lowercase();
            let version = version.split('+').next().unwrap_or_default().to_lowercase();
            let name = format!("{id}.{version}.nupkg");
            let link = address(&base, &[&id, &version, &name], &[])?;
            // The checksum is an extra; the download works without it.
            let details = nuget_details(net, sites, &id, &version)
                .await
                .ok()
                .flatten();
            let details = details.unwrap_or_default();
            let checksum = (details["packageHashAlgorithm"] == "SHA512")
                .then(|| details["packageHash"].as_str())
                .flatten()
                .and_then(Checksum::sha512_base64);
            vec![offer(
                link.into(),
                name,
                details["packageSize"].as_u64(),
                checksum,
            )?]
        }
        Source::Github => {
            let (owner, repo) = owner_and_repo(id)?;
            let project = project(net, sites, owner, repo).await?;
            let code = source_code(net, sites, (owner, repo), version, &project)?;
            if package.name == SOURCE_CODE {
                return Ok(Files {
                    package,
                    files: vec![code],
                });
            }
            let url = address(
                &sites.github,
                &["repos", owner, repo, "releases", "tags", version],
                &[],
            )?;
            let answer = net.json(url, GITHUB).await?.ok_or_else(unknown)?;
            list(&answer["assets"])
                .iter()
                .map(|a| {
                    offer(
                        text(&a["browser_download_url"]),
                        text(&a["name"]),
                        a["size"].as_u64(),
                        a["digest"]
                            .as_str()
                            .and_then(|d| d.strip_prefix("sha256:"))
                            .and_then(Checksum::sha256),
                    )
                })
                .chain([Ok(code)])
                .collect::<Result<_>>()?
        }
    };
    if let [file] = files.as_mut_slice()
        && file.size.is_none()
        && let Ok(seen) = net.look(&file.url).await
    {
        file.size = seen.size;
        file.host = seen.host;
    }
    Ok(Files { package, files })
}

async fn nuget_details(net: &Net, sites: &Sites, id: &str, version: &str) -> Result<Option<Value>> {
    let base = nuget_service(net, sites, "RegistrationsBaseUrl").await?;
    let leaf = address(&base, &[id, &format!("{version}.json")], &[])?;
    let Some(leaf) = net.json(leaf, &[]).await? else {
        return Ok(None);
    };
    match leaf["catalogEntry"].as_str() {
        Some(entry) => net.json(net.parse(entry)?, &[]).await,
        None => Ok(None),
    }
}

// winget only prints text for people, so its answers are read from that.

struct Details {
    publisher: String,
    version: String,
    url: String,
    sha256: String,
}

async fn winget(args: Vec<String>) -> Result<String> {
    let work = move || {
        let mut request = Run::new("winget.exe", Duration::from_secs(120));
        for arg in args {
            request = request.arg(arg);
        }
        let request = request
            .arg("--source")
            .arg("winget")
            .arg("--disable-interactivity")
            // Windows may use another language, but the words below are English.
            .arg("--output-locale")
            .arg("en-US");
        let output = run(&request).map_err(
            |_| "winget isn't on this computer. It is part of App Installer from Microsoft.",
        )?;
        match output.end {
            End::Exited(_) => Ok(output.text()),
            _ => Err("winget took too long to answer.".to_owned()),
        }
    };
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

async fn winget_search(name: String) -> Result<Vec<Package>> {
    // Joined with `=`, so a name that starts with `-` can't become an option.
    let args = ["search", &format!("--query={name}"), "--count=20"];
    Ok(winget_table(
        &winget(args.map(str::to_owned).to_vec()).await?,
    ))
}

async fn winget_show(id: String) -> Result<Details> {
    let args = ["show", &format!("--id={id}"), "--exact"];
    winget_details(&winget(args.map(str::to_owned).to_vec()).await?)
}

/// How wide a character is in winget's table.
fn width(c: char) -> usize {
    match c as u32 {
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn winget_table(output: &str) -> Vec<Package> {
    // Progress signs come before the table, each followed by a carriage return.
    let lines: Vec<&str> = output
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(l))
        .collect();
    let Some(line) = lines
        .iter()
        .position(|l| l.len() > 10 && l.trim_end().bytes().all(|b| b == b'-'))
        .filter(|n| *n > 0)
    else {
        return Vec::new();
    };
    let mut starts = Vec::new();
    let mut before = ' ';
    for (at, c) in lines[line - 1].chars().enumerate() {
        if c != ' ' && before == ' ' {
            starts.push(at);
        }
        before = c;
    }
    let cell = |row: &str, n: usize| -> String {
        let from = starts.get(n).copied().unwrap_or(usize::MAX);
        let to = starts.get(n + 1).copied().unwrap_or(usize::MAX);
        let mut at = 0;
        row.chars()
            .filter(|c| {
                let inside = (from..to).contains(&at);
                at += width(*c);
                inside
            })
            .collect::<String>()
            .trim()
            .to_owned()
    };
    lines[line + 1..]
        .iter()
        .map(|row| Package {
            source: Source::Winget,
            name: cell(row, 0),
            id: cell(row, 1),
            // Most ids start with the publisher. The details give the full name.
            publisher: cell(row, 1)
                .split('.')
                .next()
                .unwrap_or_default()
                .to_owned(),
            version: cell(row, 2),
            description: String::new(),
        })
        // A cut-off id ends with an ellipsis and would find nothing.
        .filter(|p| p.id.contains('.') && !p.id.contains([' ', '…']))
        .collect()
}

fn winget_details(output: &str) -> Result<Details> {
    let field = |name: &str| {
        output
            .lines()
            .map(|l| l.rsplit('\r').next().unwrap_or(l).trim())
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
            .map(|v| v.trim().to_owned())
    };
    Ok(Details {
        publisher: field("Publisher").unwrap_or_default(),
        version: field("Version").unwrap_or_default(),
        url: field("Installer Url").ok_or("winget gave no download link for this package.")?,
        sha256: field("Installer SHA256").unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::{Site, wait};
    use serde_json::json;

    fn sites(base: &str) -> Sites {
        Sites {
            npm: base.into(),
            pypi: base.into(),
            crates: base.into(),
            nuget: format!("{base}/nuget.json"),
            github: base.into(),
        }
    }

    /// The first search result, then its files.
    fn follow(site: &Site, source: Source, name: &str) -> Files {
        let net = Net::new(true).unwrap();
        let sites = sites(&site.base);
        let mut found = wait(search(&net, &sites, source, name)).unwrap();
        wait(files(&net, &sites, found.remove(0))).unwrap()
    }

    fn pretend(answers: Vec<(&'static str, Value)>) -> Site {
        // Links inside the answers point back to the pretend site.
        let base = std::sync::OnceLock::new();
        let base = std::sync::Arc::new(base);
        let inner = base.clone();
        let site = Site::new(move |request| {
            let base: &String = inner.wait();
            for (path, answer) in &answers {
                if request == format!("GET {path}") {
                    let body = answer.to_string().replace("BASE", base);
                    return ("200 OK", String::new(), body.into_bytes());
                }
            }
            if request.starts_with("HEAD") {
                return ("200 OK", "content-length: 77\r\n".into(), vec![]);
            }
            ("404 Not Found", String::new(), vec![])
        });
        base.set(site.base.clone()).unwrap();
        site
    }

    #[test]
    fn npm() {
        let hash = BASE64.encode([7u8; 64]);
        let site = pretend(vec![
            (
                "/-/v1/search?text=left+pad&size=10",
                json!({"objects": [{"package": {"name": "@a/pad", "version": "1.0.0",
                    "publisher": {"username": "ann"}, "description": "pads"}}]}),
            ),
            (
                "/@a%2Fpad/1.0.0",
                json!({"dist": {"tarball": "BASE/x.tgz", "integrity": format!("sha1-x sha512-{hash}")}}),
            ),
        ]);
        let found = follow(&site, Source::Npm, " left pad ");
        assert_eq!(found.package.publisher, "ann");
        let file = &found.files[0];
        assert_eq!(
            (file.name.as_str(), file.size),
            ("apad-1.0.0.tgz", Some(77))
        );
        assert_eq!(file.checksum, Some(Checksum::Sha512("07".repeat(64))));
        assert!(site.requests.lock().unwrap()[0].contains("user-agent: basira-studio"));
    }

    use base64::Engine;
    use base64::prelude::BASE64_STANDARD as BASE64;

    #[test]
    fn pypi_lists_every_file_and_unknown_names_find_nothing() {
        let hash = "ab".repeat(32);
        let site = pretend(vec![
            (
                "/pypi/demo/json",
                json!({"info": {"name": "Demo", "author": "Bo", "version": "2", "summary": "s"}}),
            ),
            (
                "/pypi/Demo/2/json",
                json!({"urls": [
                    {"url": "BASE/d.whl", "filename": "d.whl", "size": 5, "digests": {"sha256": hash}},
                    {"url": "BASE/d.tar.gz", "filename": "d.tar.gz", "size": 6, "digests": {}}]}),
            ),
        ]);
        let found = follow(&site, Source::Pypi, "demo");
        assert_eq!(found.files.len(), 2);
        assert_eq!(found.files[0].checksum, Checksum::sha256(&hash));
        assert_eq!(found.files[1].checksum, None);
        let net = Net::new(true).unwrap();
        let none = wait(search(&net, &sites(&site.base), Source::Pypi, "nope")).unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn crates() {
        let site = pretend(vec![
            (
                "/api/v1/crates?q=demo&per_page=10",
                json!({"crates": [{"name": "demo", "max_version": "0.1.0", "description": "d"}]}),
            ),
            (
                "/api/v1/crates/demo/0.1.0",
                json!({"version": {"crate_size": 9, "checksum": "cd".repeat(32)}}),
            ),
        ]);
        let file = follow(&site, Source::Crates, "demo").files.remove(0);
        assert_eq!(
            (file.name.as_str(), file.size),
            ("demo-0.1.0.crate", Some(9))
        );
        assert!(file.url.ends_with("/api/v1/crates/demo/0.1.0/download"));
        assert!(file.checksum.is_some());
    }

    #[test]
    fn nuget() {
        let site = pretend(vec![
            (
                "/nuget.json",
                json!({"resources": [
                    {"@type": "SearchQueryService", "@id": "BASE/query"},
                    {"@type": "RegistrationsBaseUrl/3.6.0", "@id": "BASE/reg/"},
                    {"@type": "PackageBaseAddress/3.0.0", "@id": "BASE/flat/"}]}),
            ),
            (
                "/query?q=demo&take=10",
                json!({"data": [{"id": "Demo.Lib", "version": "1.2.0-Beta+5", "owners": ["x", "y"]}]}),
            ),
            (
                "/reg/demo.lib/1.2.0-beta.json",
                json!({"catalogEntry": "BASE/leaf"}),
            ),
            (
                "/leaf",
                json!({"packageHashAlgorithm": "SHA512", "packageSize": 11,
                    "packageHash": BASE64.encode([1u8; 64])}),
            ),
        ]);
        let found = follow(&site, Source::Nuget, "demo");
        assert_eq!(found.package.publisher, "x, y");
        let file = &found.files[0];
        assert!(
            file.url
                .ends_with("/flat/demo.lib/1.2.0-beta/demo.lib.1.2.0-beta.nupkg")
        );
        assert_eq!(file.size, Some(11));
        assert!(file.checksum.is_some());
    }

    #[test]
    fn github_releases_and_the_ways_to_write_a_project() {
        let release = json!({"tag_name": "v1", "name": "", "draft": false, "prerelease": true,
            "assets": [{"name": "a.exe", "size": 4, "browser_download_url": "BASE/a.exe",
                "digest": format!("sha256:{}", "ef".repeat(32))}]});
        let site = pretend(vec![
            (
                "/repos/o/r",
                json!({"default_branch": "main", "size": 420, "description": "Walks.",
                    "license": {"spdx_id": "MIT"}}),
            ),
            ("/repos/o/r/releases?per_page=10", json!([release])),
            ("/repos/o/r/releases/tags/v1", release),
        ]);
        // The source code comes first, then what the makers built from it.
        let found = follow(&site, Source::Github, "https://github.com/o/r/issues");
        assert_eq!(found.package.description, "Licence: MIT. Walks.");
        assert_eq!(
            (found.files.len(), &*found.files[0].name),
            (1, "r-main.zip")
        );
        let (net, sites) = (Net::new(true).unwrap(), sites(&site.base));
        let release = wait(search(&net, &sites, Source::Github, "o/r"))
            .unwrap()
            .remove(1);
        assert_eq!(release.name, "v1");
        assert!(release.description.contains("test version"));
        let found = wait(files(&net, &sites, release)).unwrap();
        assert!(found.files[0].checksum.is_some());
        assert_eq!(found.files[1].name, "r-v1.zip");

        let link = |link: &str| wait(source_of_link(&net, &sites, link)).unwrap();
        for (page, end) in [
            ("https://github.com/o/r", "/repos/o/r/zipball/main"),
            ("https://github.com/o/r.git", "/repos/o/r/zipball/main"),
            (
                "https://github.com/o/r/tree/dev/src",
                "/repos/o/r/zipball/dev",
            ),
        ] {
            let offer = link(page).unwrap();
            assert!(offer.url.ends_with(end), "{}", offer.url);
            assert!(offer.size.is_none() && offer.hint.contains("about 1 MB"));
        }
        for other in [
            "https://github.com/o/r/releases/download/v1/a.exe",
            "https://github.com/o",
            "https://github.com.example.com/o/r",
            "not a link",
        ] {
            assert!(link(other).is_none(), "{other}");
        }
        assert!(wait(source_of_link(&net, &sites, "https://github.com/o/gone")).is_err());
        // Only questions so far, no download.
        let asked = site.requests.lock().unwrap();
        assert!(asked.iter().all(|r| !r.contains("zipball")), "{asked:?}");
        for bad in ["just-a-name", "a/", "a b/c", "../x"] {
            assert!(owner_and_repo(bad).is_err() || bad == "../x", "{bad}");
        }
        assert!(address("https://x.y", &["repos", "..", "x"], &[]).is_err());
    }

    #[test]
    fn reads_wingets_text() {
        let table = "   - \r   \\ \r\r\nName            Id                 Version  Match        Source\r\n\
            -----------------------------------------------------------------\r\n\
            Obsidian        Obsidian.Obsidian  1.9.10   Tag: notes   winget\r\n\
            微信 WeChat     Tencent.WeChat     3.9      Moniker: wx  winget\r\n\
            Cut             Some.Very.Long.Na… 1        Tag: x       winget\r\n";
        let found = winget_table(table);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].id, "Obsidian.Obsidian");
        assert_eq!(
            (found[1].id.as_str(), found[1].version.as_str()),
            ("Tencent.WeChat", "3.9")
        );
        assert!(winget_table("No package found matching input criteria.").is_empty());

        let details = winget_details(
            "Found Obsidian [Obsidian.Obsidian]\r\nVersion: 1.9.10\r\nPublisher: Obsidian\r\n\
             Publisher Url: https://obsidian.md/\r\nInstaller:\r\n  Installer Type: nullsoft\r\n\
             \x20 Installer Url: https://example.com/o.exe\r\n  Installer SHA256: abcd\r\n",
        )
        .unwrap();
        assert_eq!(details.publisher, "Obsidian");
        assert_eq!(details.url, "https://example.com/o.exe");
        assert_eq!(details.sha256, "abcd");
        assert!(winget_details("nothing").is_err());
    }
}
