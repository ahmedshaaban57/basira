//! Downloads. Nothing here starts by itself: the screen always asks first.

use crate::cases::{Case, Checked, Origin, Result, Store};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_RANGE, RANGE};
use reqwest::{Client, Method, Response, StatusCode, Url, redirect};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use std::io::Write;
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;
/// Answers from package sites are small. This protects a limited connection.
const MAX_ANSWER: usize = 4 * 1024 * 1024;

/// One file that could be downloaded, shown to the user before anything moves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// What the user entered, or the address a package site gave.
    pub url: String,
    /// The site the file really comes from, after redirects.
    pub host: String,
    pub name: String,
    pub size: Option<u64>,
    pub checksum: Option<Checksum>,
    /// What else to know before saying yes.
    #[serde(default)]
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "hex", rename_all = "snake_case")]
pub enum Checksum {
    Sha256(String),
    Sha512(String),
}

impl Checksum {
    pub fn sha256(hex: &str) -> Option<Self> {
        let hex = hex.trim().to_ascii_lowercase();
        (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(Self::Sha256(hex))
    }

    /// The way npm and NuGet write it.
    pub fn sha512_base64(text: &str) -> Option<Self> {
        let bytes = BASE64_STANDARD.decode(text.trim()).ok()?;
        (bytes.len() == 64).then(|| Self::Sha512(hex(&bytes)))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Net {
    client: Client,
    allow_http: bool,
}

impl Net {
    pub fn new(allow_http: bool) -> Result<Self> {
        let policy = redirect::Policy::custom(move |attempt| {
            let from_private = attempt.previous().first().is_some_and(is_private);
            if attempt.previous().len() > 10 {
                attempt.error("the link sends us around in circles")
            } else if let Err(problem) = check(attempt.url(), allow_http) {
                attempt.error(problem)
            } else if is_private(attempt.url()) && !from_private {
                attempt.error("the link leads back into your own network")
            } else {
                attempt.follow()
            }
        });
        Self::build(allow_http, policy, Duration::from_secs(30), false)
    }

    /// For a helper that thinks for a while. It never follows redirects, so the
    /// text goes only where the settings say.
    pub fn chat(allow_http: bool, direct: bool) -> Result<Self> {
        let patience = Duration::from_secs(600);
        Self::build(allow_http, redirect::Policy::none(), patience, direct)
    }

    fn build(
        allow_http: bool,
        policy: redirect::Policy,
        patience: Duration,
        direct: bool,
    ) -> Result<Self> {
        // Fails only when it is already installed.
        // ring is marked old only because it lacks post-quantum key exchange. Its
        // replacement needs extra build tools, and TLS stays safe with ring.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
        let mut client = Client::builder()
            .user_agent("basira-studio")
            .redirect(policy)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(patience);
        if direct {
            client = client.no_proxy();
        }
        let client = client.build().map_err(|e| e.to_string())?;
        Ok(Self { client, allow_http })
    }

    pub fn parse(&self, link: &str) -> Result<Url> {
        let link = link.trim();
        let url = Url::parse(link)
            .map_err(|_| "That is not a full link. It should start with https://".to_owned())?;
        check(&url, self.allow_http)?;
        Ok(url)
    }

    /// Asks the site about a file without downloading it.
    pub async fn look(&self, link: &str) -> Result<Offer> {
        let url = self.parse(link)?;
        let head = self.send(Method::HEAD, url.clone(), &[]).await?;
        // Some sites refuse this question, so ask for a single byte instead.
        let (answer, size) = if head.status().is_success() {
            let size = header(&head, "content-length").and_then(|s| s.parse().ok());
            (head, size)
        } else {
            let one = [(RANGE.as_str(), "bytes=0-0")];
            let answer = good(self.send(Method::GET, url.clone(), &one).await?)?;
            let size = if answer.status() == StatusCode::PARTIAL_CONTENT {
                header(&answer, CONTENT_RANGE.as_str())
                    .and_then(|r| r.rsplit_once('/')?.1.parse().ok())
            } else {
                answer.content_length()
            };
            (answer, size)
        };
        if size.is_some_and(|s| s > MAX_DOWNLOAD) {
            return Err(too_big());
        }
        Ok(Offer {
            url: url.into(),
            host: answer.url().host_str().unwrap_or_default().to_owned(),
            name: name_of(&answer),
            size,
            checksum: None,
            hint: String::new(),
        })
    }

    /// Downloads what the user agreed to and saves it as a case. It stops when
    /// the file turns out larger than the size the user saw.
    pub async fn fetch(
        &self,
        store: &Store,
        offer: &Offer,
        stop: &AtomicBool,
        on_progress: &(dyn Fn(u64) + Sync),
    ) -> Result<(Case, bool)> {
        let incoming = store.incoming();
        let result = self
            .fetch_into(store, offer, stop, on_progress, &incoming)
            .await;
        let _ = crate::cases::remove_file(&incoming);
        result
    }

    async fn fetch_into(
        &self,
        store: &Store,
        offer: &Offer,
        stop: &AtomicBool,
        on_progress: &(dyn Fn(u64) + Sync),
        incoming: &Path,
    ) -> Result<(Case, bool)> {
        let url = self.parse(&offer.url)?;
        let mut answer = good(self.send(Method::GET, url, &[]).await?)?;
        let limit = offer.size.unwrap_or(MAX_DOWNLOAD).min(MAX_DOWNLOAD);
        let larger = || match offer.size {
            Some(_) => "Stopped: the file is larger than the site said.".to_owned(),
            None => too_big(),
        };
        if answer.content_length().is_some_and(|n| n > limit) {
            return Err(larger());
        }
        let disk = |e: std::io::Error| {
            format!("Could not save the download: {}", crate::cases::explain(&e))
        };
        let mut file = std::fs::File::create_new(incoming).map_err(disk)?;
        let (mut sha256, mut sha512) = (Sha256::new(), Sha512::new());
        let mut size = 0;
        while let Some(part) = answer.chunk().await.map_err(explain)? {
            if stop.load(Ordering::Relaxed) {
                return Err("You stopped the download. Nothing was kept.".into());
            }
            size += part.len() as u64;
            if size > limit {
                return Err(larger());
            }
            sha256.update(&part);
            sha512.update(&part);
            file.write_all(&part).map_err(disk)?;
            on_progress(size);
        }
        drop(file);
        if size == 0 {
            return Err("The site sent an empty file.".into());
        }
        let id = hex(&sha256.finalize());
        let checked = match &offer.checksum {
            None => Checked::NotGiven,
            Some(Checksum::Sha256(wanted)) if *wanted == id => Checked::Match,
            Some(Checksum::Sha512(wanted)) if *wanted == hex(&sha512.finalize()) => Checked::Match,
            Some(_) => Checked::Mismatch,
        };
        let origin = Origin {
            url: offer.url.clone(),
            final_url: answer.url().to_string(),
            checksum: checked,
        };
        store.adopt(incoming, &id, &offer.name, size, origin)
    }

    /// Asks a package site or a lookup service a question.
    pub async fn json(
        &self,
        url: Url,
        headers: &[(&str, &str)],
    ) -> Result<Option<serde_json::Value>> {
        self.read(self.send(Method::GET, url, headers).await?).await
    }

    pub async fn post_form(
        &self,
        url: Url,
        headers: &[(&str, &str)],
        body: String,
    ) -> Result<Option<serde_json::Value>> {
        let mut request = self
            .client
            .post(url)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        self.read(request.send().await.map_err(explain)?).await
    }

    pub async fn post_json(
        &self,
        url: Url,
        body: &serde_json::Value,
    ) -> Result<Option<serde_json::Value>> {
        let answer = self.client.post(url).json(body).send().await;
        self.read(answer.map_err(explain)?).await
    }

    /// `None` means the site doesn't know it.
    async fn read(&self, answer: Response) -> Result<Option<serde_json::Value>> {
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let mut answer = good(answer)?;
        let mut body = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(explain)? {
            body.extend_from_slice(&part);
            if body.len() > MAX_ANSWER {
                return Err("The site's answer was too long, so Basira stopped reading it.".into());
            }
        }
        serde_json::from_slice(&body)
            .map(Some)
            .map_err(|_| "The site sent an answer that Basira can't read.".into())
    }

    async fn send(&self, method: Method, url: Url, headers: &[(&str, &str)]) -> Result<Response> {
        let mut request = self.client.request(method, url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send().await.map_err(explain)
    }
}

fn check(url: &Url, allow_http: bool) -> std::result::Result<(), &'static str> {
    match url.scheme() {
        "https" => {}
        "http" if allow_http => {}
        "http" => {
            return Err(
                "This link uses http, which others can read and change on the way. Use https, or allow http in Settings.",
            );
        }
        _ => return Err("Basira only downloads https links."),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("This link has a user name or password in it. Basira doesn't use such links.");
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("This link names no website.");
    }
    Ok(())
}

/// Addresses inside this computer or a home network. A public site must not
/// be able to point Basira at them.
fn is_private(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
        Err(_) => host == "localhost" || host.ends_with(".localhost"),
    }
}

fn too_big() -> String {
    "The file is larger than 500 MB, the most Basira downloads.".into()
}

fn header<'a>(answer: &'a Response, name: &str) -> Option<&'a str> {
    answer.headers().get(name)?.to_str().ok()
}

fn good(answer: Response) -> Result<Response> {
    let status = answer.status();
    if status.is_success() {
        return Ok(answer);
    }
    let limited = header(&answer, "x-ratelimit-remaining") == Some("0");
    Err(match status.as_u16() {
        300..=399 => "The link leads to an address that Basira doesn't open.".into(),
        404 | 410 => "The site says there is no such file.".into(),
        429 => "The site says there were too many questions. Wait a while and try again.".into(),
        403 if limited => {
            "The site says there were too many questions. Wait an hour and try again.".into()
        }
        401 | 403 => "The site doesn't allow this without signing in.".into(),
        500.. => format!(
            "The site has a problem of its own (code {}).",
            status.as_u16()
        ),
        code => format!("The site refused (code {code})."),
    })
}

/// The most specific reason is the innermost error.
fn explain(error: reqwest::Error) -> String {
    let mut inner: &dyn std::error::Error = &error;
    while let Some(next) = inner.source() {
        inner = next;
    }
    if error.is_redirect() {
        format!("Basira didn't follow this link: {inner}")
    } else if error.is_timeout() {
        "The site took too long to answer.".into()
    } else if error.is_connect() {
        format!("Could not reach the site. Are you online? ({inner})")
    } else {
        format!("The connection failed: {inner}")
    }
}

fn name_of(answer: &Response) -> String {
    let given = header(answer, CONTENT_DISPOSITION.as_str()).and_then(|value| {
        value.split(';').find_map(|part| {
            let (key, name) = part.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case("filename")
                .then(|| name.trim().trim_matches('"').to_owned())
        })
    });
    let from_url = || {
        let last = answer.url().path_segments()?.next_back()?.to_owned();
        Some(
            percent_encoding::percent_decode_str(&last)
                .decode_utf8_lossy()
                .into_owned(),
        )
    };
    tidy(&given.or_else(from_url).unwrap_or_default())
}

/// The name is only shown and checked for tricks, never used as a path.
fn tidy(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last.chars().filter(|c| !c.is_control()).take(200).collect();
    match name.trim() {
        "" | "." | ".." => "download".into(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A pretend website on this computer. `answer` gets "GET /path" and the
    /// whole request, and gives the status line's end, extra headers and body.
    pub struct Site {
        pub base: String,
        pub requests: Arc<Mutex<Vec<String>>>,
    }

    pub type Answer = (&'static str, String, Vec<u8>);

    impl Site {
        pub fn new(answer: impl Fn(&str) -> Answer + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let log = requests.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request = String::new();
                    while reader.read_line(&mut request).unwrap_or(0) > 2 {}
                    let length = request
                        .to_ascii_lowercase()
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: ")?.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    request.push_str(&String::from_utf8_lossy(&body));
                    let first = request.split(" HTTP/").next().unwrap().to_owned();
                    log.lock().unwrap().push(request);
                    let (status, headers, body) = answer(&first);
                    let length = if headers.contains("content-length") {
                        String::new()
                    } else {
                        format!("content-length: {}\r\n", body.len())
                    };
                    let head =
                        format!("HTTP/1.1 {status}\r\nconnection: close\r\n{length}{headers}\r\n");
                    let _ = stream.write_all(head.as_bytes());
                    if !first.starts_with("HEAD") {
                        let _ = stream.write_all(&body);
                    }
                }
            });
            Self { base, requests }
        }

        pub fn count(&self, start: &str) -> usize {
            let requests = self.requests.lock().unwrap();
            requests.iter().filter(|r| r.starts_with(start)).count()
        }
    }

    pub fn wait<T>(work: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(work)
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("cases")).unwrap();
        (dir, store)
    }

    fn get(net: &Net, store: &Store, offer: &Offer) -> Result<(Case, bool)> {
        wait(net.fetch(store, offer, &AtomicBool::new(false), &|_| {}))
    }

    #[test]
    fn looking_downloads_nothing_and_fetching_marks_the_file() {
        let site = Site::new(|request| match request {
            "HEAD /old" => (
                "302 Found",
                "location: /files/my%20tool.exe\r\n".into(),
                vec![],
            ),
            "GET /old" => (
                "302 Found",
                "location: /files/my%20tool.exe\r\n".into(),
                vec![],
            ),
            _ => ("200 OK", String::new(), b"abc".to_vec()),
        });
        let net = Net::new(true).unwrap();
        let mut offer = wait(net.look(&format!("{}/old", site.base))).unwrap();
        assert_eq!((offer.name.as_str(), offer.size), ("my tool.exe", Some(3)));
        assert_eq!(site.count("GET"), 0);

        let (_dir, store) = store();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        offer.checksum = Checksum::sha256(&abc.to_uppercase());
        let (case, new) = get(&net, &store, &offer).unwrap();
        assert!(new);
        assert_eq!(case.id, abc);
        let origin = case.origin.unwrap();
        assert_eq!(origin.checksum, Checked::Match);
        assert!(origin.final_url.ends_with("/files/my%20tool.exe"));
        let sample = store.sample(abc).unwrap();
        #[cfg(windows)]
        {
            let mark = format!("{}:Zone.Identifier", sample.display());
            assert!(std::fs::read_to_string(mark).unwrap().contains("ZoneId=3"));
        }
        assert!(std::fs::metadata(sample).unwrap().permissions().readonly());

        // Another file under the same promise is kept, but with a warning.
        offer.checksum = Checksum::sha256(&"0".repeat(64));
        let (case, new) = get(&net, &store, &offer).unwrap();
        assert!(!new);
        assert_eq!(case.origin.unwrap().checksum, Checked::Mismatch);
    }

    #[test]
    fn sites_that_refuse_head_are_asked_for_one_byte() {
        let site = Site::new(|request| {
            match request {
            "HEAD /a.zip" => ("405 Method Not Allowed", String::new(), vec![]),
            _ => (
                "206 Partial Content",
                "content-range: bytes 0-0/12345\r\ncontent-disposition: attachment; filename=\"..\\evil/b.zip\"\r\n".into(),
                vec![0],
            ),
        }
        });
        let offer = wait(
            Net::new(true)
                .unwrap()
                .look(&format!("{}/a.zip", site.base)),
        )
        .unwrap();
        assert_eq!((offer.name.as_str(), offer.size), ("b.zip", Some(12345)));
    }

    #[test]
    fn downloads_stop_at_the_size_that_was_shown() {
        let site = Site::new(|_| ("200 OK", "content-length: 9\r\n".into(), vec![1; 9]));
        let (_dir, store) = store();
        let net = Net::new(true).unwrap();
        let mut offer = wait(net.look(&site.base)).unwrap();
        offer.size = Some(5);
        let error = get(&net, &store, &offer).unwrap_err();
        assert!(error.contains("larger than the site said"), "{error}");
        offer.size = None;
        let stopped = wait(net.fetch(&store, &offer, &AtomicBool::new(true), &|_| {}));
        assert!(stopped.unwrap_err().contains("You stopped"));
        assert!(store.list().is_empty());
        assert_eq!(std::fs::read_dir(store.root()).unwrap().count(), 0);

        let huge = Site::new(|_| ("200 OK", "content-length: 600000000\r\n".into(), vec![]));
        assert!(wait(net.look(&huge.base)).unwrap_err().contains("500 MB"));
    }

    #[test]
    fn unsafe_links_are_refused() {
        let strict = Net::new(false).unwrap();
        for link in [
            "http://example.com/a",
            "file:///C:/a",
            "ftp://example.com/a",
            "https://me:secret@example.com/a",
            "example.com",
            "",
        ] {
            assert!(strict.parse(link).is_err(), "{link}");
        }
        assert!(strict.parse(" https://example.com/a ").is_ok());

        let site = Site::new(|_| {
            (
                "302 Found",
                "location: ftp://example.com/a\r\n".into(),
                vec![],
            )
        });
        let error = wait(Net::new(true).unwrap().look(&site.base)).unwrap_err();
        assert!(error.contains("only downloads https"), "{error}");
        for (link, private) in [
            ("http://127.0.0.1/", true),
            ("http://[::1]/", true),
            ("http://[::ffff:10.0.0.1]/", true),
            ("http://192.168.1.1/", true),
            ("http://localhost/", true),
            ("https://example.com/", false),
        ] {
            assert_eq!(is_private(&Url::parse(link).unwrap()), private, "{link}");
        }
    }

    #[test]
    fn site_errors_become_sentences() {
        let site = Site::new(|_| ("404 Not Found", String::new(), vec![]));
        let error = wait(Net::new(true).unwrap().look(&site.base)).unwrap_err();
        assert_eq!(error, "The site says there is no such file.");
    }
}
