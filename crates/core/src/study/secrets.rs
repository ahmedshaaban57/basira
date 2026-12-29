//! Hides keys and passwords that a studied app or project carries, so that they
//! never reach an AI or a report that someone passes on.

use regex::{Captures, Regex};
use std::borrow::Cow;
use std::sync::LazyLock;

const HIDDEN: &str = "(a key or password, hidden by Basira)";

/// Keys whose own look gives them away.
static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
    let kinds = [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[^-]*(?:-----END [A-Z ]*PRIVATE KEY-----)?",
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"\bgh[pousr]_[A-Za-z0-9]{36,}",
        r"\bgithub_pat_[A-Za-z0-9_]{40,}",
        r"\bglpat-[A-Za-z0-9_-]{20,}",
        r"\bnpm_[A-Za-z0-9]{36}\b",
        r"\bpypi-[A-Za-z0-9_-]{50,}",
        r"\bhf_[A-Za-z0-9]{30,}\b",
        r"\bsk-(?:[a-z]+-)*[A-Za-z0-9_-]{32,}",
        r"\b[rs]k_live_[A-Za-z0-9]{20,}",
        r"\bAIza[0-9A-Za-z_-]{35}",
        r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}",
        r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    ];
    Regex::new(&kinds.join("|")).expect("the patterns are fixed")
});

/// A password in a web address, such as `postgres://me:secret@server`.
static IN_ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<start>[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@]*:)(?P<value>[^\s/@]{3,})@")
        .expect("the pattern is fixed")
});

/// `password = "..."` and the like.
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?P<start>(?:password|passwd|secret|api[_-]?key|access[_-]?key|auth[_-]?token|access[_-]?token|private[_-]?key)["']?\s*(?:=|:|:=|=>)\s*["']?)(?P<value>[A-Za-z0-9+/_.~!@#$%^&*=-]{8,})"#,
    )
    .expect("the pattern is fixed")
});

/// `password: required` is no secret; one with letters and numbers mixed is.
fn looks_random(value: &str) -> bool {
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let letters = value.bytes().filter(u8::is_ascii_alphabetic).count();
    digits >= 2 && letters >= 2
}

pub fn hide(text: &str) -> Cow<'_, str> {
    // Most texts hold none of these signs, and this runs very often.
    if text.len() < 12 {
        return Cow::Borrowed(text);
    }
    let mut out = KNOWN.replace_all(text, HIDDEN);
    if out.contains("://") {
        let new = IN_ADDRESS.replace_all(&out, format!("${{start}}{HIDDEN}@"));
        out = Cow::Owned(new.into_owned());
    }
    if out.contains(['=', ':']) {
        let new = NAMED.replace_all(&out, |c: &Captures| {
            if looks_random(&c["value"]) {
                format!("{}{HIDDEN}", &c["start"])
            } else {
                c[0].to_owned()
            }
        });
        out = Cow::Owned(new.into_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_hidden() {
        // Put together here, so that no scanner takes this file for a leak.
        let long = "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8";
        for key in [
            format!("AK{}", "IAIOSFODNN7EXAMPLE"),
            format!("gh{}_{long}", "p"),
            format!("github{}{long}{long}", "_pat_"),
            format!("sk-{}-{long}", "proj"),
            format!("sk{}_{long}", "_live"),
            format!("AI{}{}", "za", &long[..35]),
            format!("xo{}-123456789012-abcdef", "xb"),
            format!("ey{0}.ey{0}.{0}", "J0eXAiOiJKV1QiLCJhbGci"),
            format!("-----BEGIN {} KEY-----MIIEow", "RSA PRIVATE"),
        ] {
            let text = format!("before {key} after");
            let shown = hide(&text);
            assert!(shown.starts_with("before (a key"), "{shown}");
            assert!(!shown.contains(&key[8..key.len().min(24)]), "{shown}");
        }
    }

    #[test]
    fn passwords_are_hidden_and_the_rest_stays() {
        assert_eq!(
            hide("postgres://me:hunter22@db.example.org/notes"),
            format!("postgres://me:{HIDDEN}@db.example.org/notes")
        );
        assert_eq!(
            hide(r#"api_key = "Zx81kLq92Mn""#),
            format!(r#"api_key = "{HIDDEN}""#)
        );
        for fine in [
            "Password: required",
            "password = getPassword()",
            "https://example.org:8080/a@b",
            "The secret: never give up",
            "--api-key: The key for the service",
            "sk-learn",
            "commit 3c9ff50a1b2c3d4e5f60718293a4b5c6d7e8f901",
        ] {
            assert_eq!(hide(fine), fine);
        }
    }
}
