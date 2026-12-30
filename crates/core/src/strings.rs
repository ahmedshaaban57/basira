//! Finds readable text in one pass, then sorts it so the telling parts come first.

use crate::report::{Encoding, FoundString, StringKind, Strings};
use rayon::prelude::*;
use regex::{Regex, RegexSet};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Longer strings are cut to this many characters in the report.
const MAX_TEXT: usize = 1024;
/// Memory limit for candidates while scanning. Dull ones are dropped first.
const MAX_CANDIDATES: usize = 2_000_000;
const BATCH: usize = 65_536;

#[derive(Clone, Copy)]
struct Span {
    offset: usize,
    chars: usize,
    encoding: Encoding,
}

#[derive(Clone, Copy)]
struct Candidate {
    span: Span,
    kind: StringKind,
    rank: u8,
}

/// Cuts a large file into pieces that are read at the same time. Each piece ends
/// after `mark`, which no text contains, so that no text is cut in two.
pub(crate) fn pieces<'a>(data: &'a [u8], mark: &[u8]) -> Vec<(usize, &'a [u8])> {
    const SIZE: usize = 4 * 1024 * 1024;
    let (mut pieces, mut start) = (Vec::new(), 0);
    while data.len() - start > SIZE
        && let Some(at) = memchr::memmem::find(&data[start + SIZE..], mark)
    {
        let end = start + SIZE + at + mark.len();
        pieces.push((start, &data[start..end]));
        start = end;
    }
    pieces.push((start, &data[start..]));
    pieces
}

/// Ends a text with one or with two bytes for each letter.
pub(crate) const NO_TEXT: &[u8] = &[0; 3];

fn printable(b: u8) -> bool {
    matches!(b, 0x20..=0x7e | b'\t')
}

/// Calls `found` for every ASCII or UTF-16LE run of at least `min` characters.
fn spans(data: &[u8], min: usize, mut found: impl FnMut(Span)) {
    let wide_at = |i: usize| i + 1 < data.len() && printable(data[i]) && data[i + 1] == 0;
    let mut i = 0;
    while i < data.len() {
        if !printable(data[i]) {
            i += 1;
            continue;
        }
        let start = i;
        if wide_at(i) {
            while wide_at(i) {
                i += 2;
            }
            let chars = (i - start) / 2;
            if chars >= min {
                found(Span {
                    offset: start,
                    chars,
                    encoding: Encoding::Utf16le,
                });
            }
            continue;
        }
        while i < data.len() && printable(data[i]) {
            i += 1;
        }
        // The last letter may be the first letter of a wide string.
        let end = if wide_at(i - 1) && wide_at(i + 1) {
            i - 1
        } else {
            i
        };
        if end - start >= min {
            found(Span {
                offset: start,
                chars: end - start,
                encoding: Encoding::Ascii,
            });
        }
        i = end;
    }
}

fn text(data: &[u8], span: Span) -> String {
    let step = match span.encoding {
        Encoding::Ascii => 1,
        Encoding::Utf16le => 2,
    };
    data[span.offset..]
        .iter()
        .step_by(step)
        .take(span.chars.min(MAX_TEXT))
        .map(|b| *b as char)
        .collect()
}

pub fn extract(data: &[u8], min: usize, max: usize) -> Strings {
    let mut out = Strings::default();
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut batch: Vec<Span> = Vec::new();
    let classify_batch = |batch: &mut Vec<Span>, candidates: &mut Vec<Candidate>| {
        candidates.par_extend(batch.par_drain(..).map(|span| {
            let (kind, rank) = classify(&text(data, span));
            Candidate { span, kind, rank }
        }));
        if candidates.len() > MAX_CANDIDATES {
            let keep = MAX_CANDIDATES / 2;
            candidates.select_nth_unstable_by_key(keep, order);
            candidates.truncate(keep);
        }
    };
    // A few pieces at a time, so that memory use stays sensible.
    for group in pieces(data, NO_TEXT).chunks(8) {
        let found: Vec<Vec<Span>> = group
            .par_iter()
            .map(|(start, piece)| {
                let mut found = Vec::new();
                spans(piece, min.max(1), |span| {
                    found.push(Span {
                        offset: start + span.offset,
                        ..span
                    });
                });
                found
            })
            .collect();
        for span in found.into_iter().flatten() {
            out.found += 1;
            batch.push(span);
            if batch.len() == BATCH {
                classify_batch(&mut batch, &mut candidates);
            }
        }
    }
    classify_batch(&mut batch, &mut candidates);
    candidates.par_sort_unstable_by_key(order);

    let mut seen = HashSet::new();
    for c in candidates {
        let text = text(data, c.span);
        if seen.contains(&text) {
            continue;
        }
        if out.items.len() == max {
            out.capped = true;
            break;
        }
        seen.insert(text.clone());
        *out.counts.entry(c.kind).or_default() += 1;
        out.items.push(FoundString {
            offset: c.span.offset as u64,
            encoding: c.span.encoding,
            kind: c.kind,
            length: c.span.chars,
            text,
        });
    }
    out
}

fn order(c: &Candidate) -> (Reverse<u8>, usize) {
    (Reverse(c.rank), c.span.offset)
}

const COMMAND: &str = r"(?i)\b(?:powershell|pwsh)(?:\.exe)?\b.*\s-\w|\bcmd(?:\.exe)?\s+/[ckr]\b|\b(?:vssadmin|wbadmin|bcdedit|schtasks|certutil|bitsadmin|netsh|reg|sc|net|wmic|taskkill|attrib|icacls|rundll32|regsvr32|mshta|wevtutil|cipher|msiexec)(?:\.exe)?\s+(?:/\w|-\w|(?:delete|create|add|set|stop|start|user|localgroup|advfirewall|firewall|process|shadowcopy|import|export|query|config|javascript|http|cl)\b)|\b(?:invoke-expression|invoke-webrequest|downloadstring|frombase64string)\b|\b(?:curl|wget)\s+(?:-|http)";
const URL: &str = r"(?i)\b(?:https?|ftps?|wss?|tcp|udp)://[^\s/]";
const IP: &str = r"(?:^|[^\d.])\d{1,3}(?:\.\d{1,3}){3}(?:$|[^\d.])";
const EMAIL: &str = r"(?i)\b[a-z0-9._%+-]+@(?:[a-z0-9-]+\.)+[a-z]{2,10}\b";
const REGISTRY: &str = r"(?i)^(?:\\\\?registry\\|(?:HKEY_[A-Z_]+|HK(?:LM|CU|CR|U|CC))\b|software\\\w|system\\(?:currentcontrolset|controlset\d+)\\)";
const DOMAIN: &str = r"^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+(?:com|net|org|io|dev|app|ai|co|me|info|biz|xyz|top|ru|cn|uk|de|fr|eg|sa|ae|in|br|jp|kr|nl|eu|us|tv|cc|ws|su|onion|site|online|club|shop|cloud|tech|live|pro|link|gov|edu|mil|int)(?::\d{1,5})?/?$";
const CRYPTO: &str = r"(?i)BEGIN (?:\w+ )*(?:PRIVATE|PUBLIC) KEY|\b(?:aes|rsa|rc4|chacha20|salsa20|blowfish|sha-?(?:1|256|512)|md5|hmac|bcrypt|pbkdf2|ecdsa|ed25519|bitcoin|monero|wallet|ransom)\b|(?:en|de)crypt";
const PATH: &str = r#"(?i)^"?[a-z]:\\|^\\\\[\w.?-]+\\|^%\w+%\\|^/(?:usr|etc|tmp|var|home|bin|opt|dev|proc|data|system)/|^[^<>:"|?*]{1,200}\.(?:exe|dll|sys|bat|cmd|ps1|vbs|js|jar|apk|zip|rar|7z|txt|log|ini|cfg|json|xml|db|sqlite|dat|tmp|docx?|xlsx?|pdf|pdb|lnk|so|dylib)$"#;

// Order matters: the first match decides the kind. The number is the rank.
const KINDS: [(&str, StringKind, u8); 8] = [
    (COMMAND, StringKind::Command, 90),
    (URL, StringKind::Url, 85),
    (IP, StringKind::Ip, 80),
    (EMAIL, StringKind::Email, 70),
    (REGISTRY, StringKind::RegistryKey, 65),
    (DOMAIN, StringKind::Domain, 60),
    (CRYPTO, StringKind::CryptoWord, 50),
    (PATH, StringKind::FilePath, 40),
];

static PATTERNS: LazyLock<RegexSet> =
    LazyLock::new(|| RegexSet::new(KINDS.map(|k| k.0)).expect("built-in patterns are valid"));

/// Addresses found in nearly every program: certificates, XML names, standards.
static COMMON_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)://(?:[\w-]+\.)*(?:w3\.org|microsoft\.com|digicert\.com|verisign\.com|symantec\.com|symcb\.com|symcd\.com|globalsign\.(?:com|net)|sectigo\.com|usertrust\.com|comodoca\.com|entrust\.net|thawte\.com|xmlsoap\.org|openxmlformats\.org|adobe\.com|apple\.com|purl\.org|windows\.net)(?:[/:]|$)")
        .expect("built-in pattern is valid")
});

pub(crate) fn is_common_url(url: &str) -> bool {
    COMMON_URL.is_match(url)
}

/// Returns what the text looks like and how interesting it is (higher comes first).
fn classify(text: &str) -> (StringKind, u8) {
    for index in PATTERNS.matches(text).iter() {
        let (_, kind, rank) = KINDS[index];
        match kind {
            StringKind::Url if COMMON_URL.is_match(text) => return (kind, 35),
            StringKind::Ip if !plausible_ip(text) => continue,
            _ => return (kind, rank),
        }
    }
    (StringKind::Other, readability(text))
}

/// Version numbers such as 6.0.0.0 look like addresses but are not.
fn plausible_ip(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("version") || lower.contains("culture=") {
        return false;
    }
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|part| part.parse::<std::net::Ipv4Addr>().ok())
        .any(|ip| {
            let [a, _, c, d] = ip.octets();
            a != 0 && a < 224 && !(c == 0 && d == 0) && !(a < 20 && a != 10 && d == 0)
        })
}

/// 0 to 30: real words score high, random bytes that happen to be printable score low.
fn readability(text: &str) -> u8 {
    let total = text.len().max(1);
    let count = |test: fn(&u8) -> bool| text.bytes().filter(test).count();
    let letters = count(u8::is_ascii_alphabetic);
    let odd = count(|b| !b.is_ascii_alphanumeric() && !b" _-.,:/\\()'".contains(b));
    let vowels = count(|b| b"aeiouAEIOU".contains(b));
    let mut score = (letters * 12 / total) as u8;
    if odd * 5 <= total {
        score += 5;
    }
    if vowels * 6 >= letters && letters > 0 {
        score += 5;
    }
    if total >= 8 {
        score += 5;
    }
    if text.contains(' ') && total >= 12 {
        score += 3;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn version_numbers_are_not_addresses() {
        for (text, is) in [
            ("connect to 192.0.2.7 now", true),
            ("223.1.2.3", true),
            ("10.1.2.0", true),
            ("20.1.2.0", true),
            ("8.8.8.8", true),
            // Not addresses of one computer.
            ("224.1.2.3", false),
            ("0.1.2.3", false),
            // Versions.
            ("6.0.0.0", false),
            ("5.1.2.0", false),
            ("Version=1.2.3.4", false),
        ] {
            assert_eq!(plausible_ip(text), is, "{text}");
        }
    }

    #[test]
    fn both_encodings_with_offsets() {
        let mut data = b"\x01\x02first text\x00\xff".to_vec();
        let wide_at = data.len() as u64;
        data.extend(wide("wide text"));
        data.extend(b"\0\0abc\0");
        let s = extract(&data, 5, 100);
        assert_eq!(s.found, 2);
        let mut items: Vec<_> = s
            .items
            .iter()
            .map(|i| (i.offset, i.encoding, i.text.as_str()))
            .collect();
        items.sort_by_key(|i| i.0);
        assert_eq!(
            items,
            [
                (2, Encoding::Ascii, "first text"),
                (wide_at, Encoding::Utf16le, "wide text")
            ]
        );
    }

    #[test]
    fn wide_text_right_after_ascii_keeps_its_first_letter() {
        let mut data = b"ascii".to_vec();
        data.extend(wide("Hello"));
        let s = extract(&data, 5, 10);
        let mut texts: Vec<_> = s.items.iter().map(|i| i.text.as_str()).collect();
        texts.sort();
        assert_eq!(texts, ["Hello", "ascii"]);
    }

    #[test]
    fn kinds_are_recognised() {
        use StringKind::*;
        for (text, expected) in [
            ("https://evil.example/a.exe", Url),
            ("connect to 203.0.113.7:8080", Ip),
            ("update.example.com", Domain),
            (r"C:\Users\me\file.txt", FilePath),
            ("KERNEL32.dll", FilePath),
            (
                r"Software\Microsoft\Windows\CurrentVersion\Run",
                RegistryKey,
            ),
            (r"HKLM\System\Setup", RegistryKey),
            ("powershell.exe -nop -w hidden", Command),
            ("schtasks /create /tn x", Command),
            ("cmd /c del x", Command),
            ("someone@example.com", Email),
            ("AES key setup", CryptoWord),
            ("-----BEGIN RSA PRIVATE KEY-----", CryptoWord),
            ("The quick brown fox", Other),
            ("net income rose", Other),
            ("6.0.0.0", Other),
            ("Version=1.2.3.4", Other),
            ("System.IO", Other),
        ] {
            assert_eq!(classify(text).0, expected, "{text}");
        }
    }

    #[test]
    fn interesting_first_no_repeats_and_capped() {
        let data = b"plain words here\0http://a.example/x\0http://a.example/x\0q#%$!~z\0";
        let s = extract(data, 5, 2);
        let texts: Vec<_> = s.items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["http://a.example/x", "plain words here"]);
        assert!(s.capped);
        assert_eq!(s.found, 4);
        assert_eq!(s.counts[&StringKind::Url], 1);
    }

    #[test]
    fn very_long_text_is_cut_but_its_length_is_kept() {
        let s = extract(&[b'a'; 5000], 5, 10);
        assert_eq!(s.items[0].length, 5000);
        assert_eq!(s.items[0].text.len(), MAX_TEXT);
    }
}
