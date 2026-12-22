use crate::report::Hashes;
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use tlsh2::{TlshDefault, TlshDefaultBuilder};

pub struct Digests {
    md5: String,
    sha1: String,
    sha256: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn digest_bytes(data: &[u8]) -> Digests {
    let (md5, (sha1, sha256)) = rayon::join(
        || hex(&Md5::digest(data)),
        || rayon::join(|| hex(&Sha1::digest(data)), || hex(&Sha256::digest(data))),
    );
    Digests { md5, sha1, sha256 }
}

/// Streams a reader of any size with a small, fixed amount of memory.
pub fn digest_reader(reader: &mut impl Read) -> io::Result<Digests> {
    let (mut md5, mut sha1, mut sha256) = (Md5::new(), Sha1::new(), Sha256::new());
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let chunk = &buffer[..n];
        rayon::join(
            || md5.update(chunk),
            || rayon::join(|| sha1.update(chunk), || sha256.update(chunk)),
        );
    }
    Ok(Digests {
        md5: hex(&md5.finalize()),
        sha1: hex(&sha1.finalize()),
        sha256: hex(&sha256.finalize()),
    })
}

/// `whole_file` holds the digests when `data` is only the start of the file.
pub fn hash(data: &[u8], whole_file: Option<Digests>) -> Hashes {
    let (digests, tlsh) = rayon::join(
        || whole_file.unwrap_or_else(|| digest_bytes(data)),
        || {
            TlshDefaultBuilder::build_from(data)
                .map(|t| String::from_utf8_lossy(&t.hash()).into_owned())
        },
    );
    Hashes {
        md5: digests.md5,
        sha1: digests.sha1,
        sha256: digests.sha256,
        tlsh,
    }
}

/// How different two files are, from their TLSH fingerprints. 0 is the closest,
/// and below about 70 they usually have much in common. `None` when a fingerprint is damaged.
pub fn tlsh_distance(a: &str, b: &str) -> Option<u32> {
    let parse = |text: &str| text.parse::<TlshDefault>().ok();
    parse(a)?.diff(&parse(b)?, true).try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similar_files_have_a_small_distance() {
        let lines = |n: u32| -> Vec<u8> {
            (0..n)
                .flat_map(|i| format!("line {i} of the text\n").into_bytes())
                .collect()
        };
        let print = |data: &[u8]| hash(data, None).tlsh.unwrap();
        let first = print(&lines(300));
        assert_eq!(tlsh_distance(&first, &first), Some(0));
        assert!(tlsh_distance(&first, &print(&lines(290))).unwrap() < 70);
        let other: Vec<u8> = (0..9000u32).map(|i| (i * i % 251) as u8).collect();
        assert!(tlsh_distance(&first, &print(&other)).unwrap() > 150);
        for broken in ["", "T1", "T1zz", &"é".repeat(36)] {
            assert_eq!(tlsh_distance(&first, broken), None);
        }
    }

    #[test]
    fn known_values_match() {
        let h = hash(b"abc", None);
        assert_eq!(h.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(h.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            h.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(h.tlsh, None, "three bytes are too few for TLSH");
    }

    #[test]
    fn streaming_gives_the_same_digests() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let streamed = digest_reader(&mut data.as_slice()).unwrap();
        assert_eq!(hash(&data, None), hash(&data, Some(streamed)));
    }

    #[test]
    fn tlsh_matches_the_library_example() {
        let text = b"Sed ut perspiciatis unde omnis iste natuserror sit voluptatem accusantium";
        assert_eq!(
            hash(text, None).tlsh.as_deref(),
            Some("T184A022B383C2A2A20ACB0830880CF0202CCAC080033A023800338A30B0880AA8E0BE38")
        );
    }
}
