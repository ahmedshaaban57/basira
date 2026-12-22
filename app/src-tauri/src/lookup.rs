//! Asks VirusTotal or MalwareBazaar about a file. Only the SHA-256 is sent, and
//! only when the user switched the service on and saved a key.

use crate::cases::Result;
use crate::net::Net;
use basira_core::config::Service as Settings;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Virustotal,
    Malwarebazaar,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub known: bool,
    /// How many scanners call it dangerous, or whether it is a known sample.
    pub bad: bool,
    pub message: String,
}

pub async fn ask(net: &Net, service: Service, settings: &Settings, sha256: &str) -> Result<Answer> {
    let base = match service {
        Service::Virustotal => "https://www.virustotal.com/api/v3/files/",
        Service::Malwarebazaar => "https://mb-api.abuse.ch/api/v1/",
    };
    ask_at(net, service, settings, sha256, base).await
}

async fn ask_at(
    net: &Net,
    service: Service,
    settings: &Settings,
    sha256: &str,
    base: &str,
) -> Result<Answer> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Only files can be looked up.".into());
    }
    let key = settings.key.trim();
    if !settings.enabled || key.is_empty() {
        return Err("Switch this service on and save your key in Settings first.".into());
    }
    let base = Url::parse(base).map_err(|e| e.to_string())?;
    match service {
        Service::Virustotal => {
            let url = base.join(sha256).map_err(|e| e.to_string())?;
            let answer = net.json(url, &[("x-apikey", key)]).await?;
            Ok(virustotal(answer.as_ref()))
        }
        Service::Malwarebazaar => {
            let body = format!("query=get_info&hash={sha256}");
            let answer = net.post_form(base, &[("auth-key", key)], body).await?;
            malwarebazaar(answer.as_ref())
        }
    }
}

fn unknown(service: &str) -> Answer {
    Answer {
        known: false,
        bad: false,
        message: format!("{service} has never seen this file. That says nothing about its safety."),
    }
}

fn virustotal(answer: Option<&Value>) -> Answer {
    let Some(answer) = answer else {
        return unknown("VirusTotal");
    };
    let stats = &answer["data"]["attributes"]["last_analysis_stats"];
    let count = |name: &str| stats[name].as_u64().unwrap_or(0);
    let bad = count("malicious") + count("suspicious");
    let all = bad + count("undetected") + count("harmless");
    let message = match (bad, all) {
        (_, 0) => "VirusTotal knows this file but has no scan results for it.".to_owned(),
        (0, _) => format!("None of {all} scanners on VirusTotal calls it dangerous."),
        (1..=3, _) => format!(
            "{bad} of {all} scanners on VirusTotal call it dangerous. So few can be a false alarm."
        ),
        _ => format!("{bad} of {all} scanners on VirusTotal call it dangerous."),
    };
    Answer {
        known: true,
        bad: bad > 0,
        message,
    }
}

fn malwarebazaar(answer: Option<&Value>) -> Result<Answer> {
    let Some(answer) = answer else {
        return Ok(unknown("MalwareBazaar"));
    };
    if let Some(found) = answer["data"].get(0) {
        let family = found["signature"].as_str().unwrap_or("an unnamed family");
        return Ok(Answer {
            known: true,
            bad: true,
            message: format!(
                "MalwareBazaar lists this exact file as malware: {family}. Do not run it."
            ),
        });
    }
    match answer["query_status"].as_str() {
        Some("hash_not_found" | "no_results") => Ok(unknown("MalwareBazaar")),
        Some(other) => Err(format!(
            "MalwareBazaar answered \"{other}\". Check your key."
        )),
        None => Err("MalwareBazaar sent an answer that Basira can't read.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::{Site, wait};
    use serde_json::json;

    fn on() -> Settings {
        Settings {
            enabled: true,
            key: "my-key".into(),
        }
    }

    #[test]
    fn only_the_hash_is_sent_and_only_when_switched_on() {
        let site = Site::new(|_| {
            let body = json!({"data": {"attributes": {"last_analysis_stats":
                {"malicious": 40, "suspicious": 1, "undetected": 20, "harmless": 0}}}});
            ("200 OK", String::new(), body.to_string().into_bytes())
        });
        let net = Net::new(true).unwrap();
        let hash = "a".repeat(64);
        let base = format!("{}/files/", site.base);
        let ask = |settings: &Settings, hash: &str| {
            wait(ask_at(&net, Service::Virustotal, settings, hash, &base))
        };
        assert!(ask(&Settings::default(), &hash).is_err());
        assert!(ask(&on(), "folder-x").is_err());
        assert_eq!(site.count(""), 0, "nothing is sent while it is off");

        let answer = ask(&on(), &hash).unwrap();
        assert!(answer.bad && answer.message.starts_with("41 of 61"));
        let request = site.requests.lock().unwrap()[0].clone();
        assert!(request.starts_with(&format!("GET /files/{hash} ")));
        assert!(request.contains("x-apikey: my-key"));
    }

    #[test]
    fn malwarebazaar_answers() {
        let site = Site::new(|_| {
            let body = json!({"query_status": "ok", "data": [{"signature": "Demo"}]});
            ("200 OK", String::new(), body.to_string().into_bytes())
        });
        let net = Net::new(true).unwrap();
        let hash = "b".repeat(64);
        let answer = wait(ask_at(
            &net,
            Service::Malwarebazaar,
            &on(),
            &hash,
            &site.base,
        ))
        .unwrap();
        assert!(answer.bad && answer.message.contains("Demo"));
        let request = site.requests.lock().unwrap()[0].clone();
        assert!(request.ends_with(&format!("query=get_info&hash={hash}")));

        let gone = malwarebazaar(Some(&json!({"query_status": "hash_not_found"}))).unwrap();
        assert!(!gone.known && !gone.bad);
        assert!(malwarebazaar(Some(&json!({"query_status": "unknown_auth_key"}))).is_err());
        assert!(!virustotal(None).known);
    }
}
