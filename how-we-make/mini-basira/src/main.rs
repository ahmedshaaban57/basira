//! The idea of Basira in one small file, to learn from. It reads a file and never
//! runs it. The book `build-from-zero-ar` explains every part.

use std::{env, fs, process::exit};

fn main() {
    // 1. Which file?
    let Some(path) = env::args().nth(1) else {
        eprintln!("Usage: mini-basira FILE");
        exit(2);
    };

    // 2. Read its bytes. This is the only thing that touches the file.
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(why) => {
            eprintln!("Could not read {path}: {why}");
            exit(1);
        }
    };

    // 3. Ask the questions, one function each.
    let kind = kind(&data);
    let entropy = entropy(&data);
    let texts = texts(&data, 6);
    let links: Vec<&String> = texts.iter().filter(|t| t.contains("https://")).collect();

    // 4. Say it in plain words.
    println!("File:     {path}");
    println!("Size:     {} bytes", data.len());
    println!("Kind:     {kind}");
    println!("Mixed up: {entropy:.2} of 8");
    println!("Texts:    {}", texts.len());
    println!("Links:    {}", links.len());
    for link in links.iter().take(5) {
        println!("  {link}");
    }
    for (points, reason) in reasons(&data, entropy) {
        println!("+{points} {reason}");
    }
}

/// The first bytes give the kind away. The name can lie, the bytes rarely do.
fn kind(data: &[u8]) -> &'static str {
    match data {
        [b'M', b'Z', ..] => "Windows program",
        [0x7f, b'E', b'L', b'F', ..] => "Linux program",
        [b'P', b'K', 3, 4, ..] => "ZIP file, or something built on it",
        [b'%', b'P', b'D', b'F', ..] => "PDF",
        _ => "I don't know",
    }
}

/// How mixed up the bytes are: 0 is all the same, 8 looks like pure chance.
/// Compressed and encrypted files come close to 8.
fn entropy(data: &[u8]) -> f64 {
    let mut counts = [0u64; 256];
    for &byte in data {
        counts[byte as usize] += 1;
    }
    let total = data.len() as f64;
    counts
        .iter()
        .filter(|&&count| count > 0)
        .map(|&count| {
            let share = count as f64 / total;
            -share * share.log2()
        })
        .sum()
}

/// Runs of readable characters that are at least `shortest` long.
fn texts(data: &[u8], shortest: usize) -> Vec<String> {
    data.split(|byte| !(b' '..=b'~').contains(byte))
        .filter(|run| run.len() >= shortest)
        .map(|run| String::from_utf8_lossy(run).into_owned())
        .collect()
}

/// Every point comes with its reason.
fn reasons(data: &[u8], entropy: f64) -> Vec<(u32, &'static str)> {
    let mut found = Vec::new();
    if data.starts_with(b"MZ") && entropy > 7.2 {
        found.push((10, "It is compressed or encrypted, so little can be read."));
    }
    if data.windows(15).any(|part| part == b"-EncodedCommand") {
        found.push((25, "It holds a PowerShell command with hidden content."));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bytes_give_the_kind() {
        assert_eq!(kind(b"MZ\x90\0"), "Windows program");
        assert_eq!(kind(b""), "I don't know");
    }

    #[test]
    fn entropy_goes_from_nothing_to_eight() {
        assert_eq!(entropy(&[7; 100]), 0.0);
        let every_byte: Vec<u8> = (0..=255).collect();
        assert_eq!(entropy(&every_byte), 8.0);
    }

    #[test]
    fn short_texts_are_left_out() {
        assert_eq!(texts(b"\0hi\0hello there\0", 6), ["hello there"]);
    }

    #[test]
    fn points_need_a_reason() {
        assert!(reasons(b"MZ plain", 4.0).is_empty());
        assert_eq!(reasons(b"powershell -EncodedCommand AAAA", 4.0)[0].0, 25);
    }
}
