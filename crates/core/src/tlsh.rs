//! The TLSH fingerprint, which stays nearly the same when a file changes a little.
//!
//! The `tlsh2` library compares fingerprints and is used to test this file. It
//! reads a file on one processor core, which took longer than everything else
//! in a large program. Counting can be split, so here all cores do it.
//! The method and both tables are from TLSH by Trend Micro (Apache-2.0 or BSD).

use rayon::prelude::*;

/// Pearson's table: mixes up the 256 values of a byte.
static MIX: [u8; 256] = [
    1, 87, 49, 12, 176, 178, 102, 166, 121, 193, 6, 84, 249, 230, 44, 163, 14, 197, 213, 181, 161,
    85, 218, 80, 64, 239, 24, 226, 236, 142, 38, 200, 110, 177, 104, 103, 141, 253, 255, 50, 77,
    101, 81, 18, 45, 96, 31, 222, 25, 107, 190, 70, 86, 237, 240, 34, 72, 242, 20, 214, 244, 227,
    149, 235, 97, 234, 57, 22, 60, 250, 82, 175, 208, 5, 127, 199, 111, 62, 135, 248, 174, 169,
    211, 58, 66, 154, 106, 195, 245, 171, 17, 187, 182, 179, 0, 243, 132, 56, 148, 75, 128, 133,
    158, 100, 130, 126, 91, 13, 153, 246, 216, 219, 119, 68, 223, 78, 83, 88, 201, 99, 122, 11, 92,
    32, 136, 114, 52, 10, 138, 30, 48, 183, 156, 35, 61, 26, 143, 74, 251, 94, 129, 162, 63, 152,
    170, 7, 115, 167, 241, 206, 3, 150, 55, 59, 151, 220, 90, 53, 23, 131, 125, 173, 15, 238, 79,
    95, 89, 16, 105, 137, 225, 224, 217, 160, 37, 123, 118, 73, 2, 157, 46, 116, 9, 145, 134, 228,
    207, 212, 202, 215, 69, 229, 27, 188, 67, 124, 168, 252, 42, 4, 29, 108, 21, 247, 19, 205, 39,
    203, 233, 40, 186, 147, 198, 192, 155, 33, 164, 191, 98, 204, 165, 180, 117, 76, 140, 36, 210,
    172, 41, 54, 159, 8, 185, 232, 113, 196, 231, 47, 146, 120, 51, 65, 28, 144, 254, 221, 93, 189,
    194, 139, 112, 43, 71, 109, 184, 209,
];

/// The length of a file is kept as its place in this list.
static LENGTHS: [u32; 170] = [
    1, 2, 3, 5, 7, 11, 17, 25, 38, 57, 86, 129, 194, 291, 437, 656, 854, 1110, 1443, 1876, 2439,
    3171, 3475, 3823, 4205, 4626, 5088, 5597, 6157, 6772, 7450, 8195, 9014, 9916, 10907, 11998,
    13198, 14518, 15970, 17567, 19323, 21256, 23382, 25720, 28292, 31121, 34233, 37656, 41422,
    45564, 50121, 55133, 60646, 66711, 73382, 80721, 88793, 97672, 107439, 118183, 130002, 143002,
    157302, 173032, 190335, 209369, 230306, 253337, 278670, 306538, 337191, 370911, 408002, 448802,
    493682, 543050, 597356, 657091, 722800, 795081, 874589, 962048, 1058252, 1164078, 1280486,
    1408534, 1549388, 1704327, 1874759, 2062236, 2268459, 2495305, 2744836, 3019320, 3321252,
    3653374, 4018711, 4420582, 4862641, 5348905, 5883796, 6472176, 7119394, 7831333, 8614467,
    9475909, 10423501, 11465851, 12612437, 13873681, 15261050, 16787154, 18465870, 20312458,
    22343706, 24578077, 27035886, 29739474, 32713425, 35984770, 39583245, 43541573, 47895730,
    52685306, 57953837, 63749221, 70124148, 77136564, 84850228, 93335252, 102668779, 112935659,
    124229227, 136652151, 150317384, 165349128, 181884040, 200072456, 220079703, 242087671,
    266296456, 292926096, 322218735, 354440623, 389884688, 428873168, 471760495, 518936559,
    570830240, 627913311, 690704607, 759775136, 835752671, 919327967, 1011260767, 1112386880,
    1223623232, 1345985727, 1480584256, 1628642751, 1791507135, 1970657856, 2167723648, 2384496256,
    2622945920, 2885240448, 3173764736, 3491141248, 3840255616, 4224281216,
];

const PIECE: usize = 1024 * 1024;

fn mix(salt: u8, a: u8, b: u8, c: u8) -> u8 {
    let step = |h: u8, byte: u8| MIX[usize::from(h ^ byte)];
    step(step(step(salt, a), b), c)
}

/// Sorts six combinations of every five bytes in a row into 256 baskets.
fn baskets(data: &[u8]) -> [u32; 256] {
    let mut count = [0u32; 256];
    for five in data.windows(5) {
        let &[e, d, c, b, a] = five else { continue };
        for basket in [
            mix(49, a, b, c),
            mix(12, a, b, d),
            mix(84, a, b, e),
            mix(178, a, c, d),
            mix(166, a, c, e),
            mix(230, a, d, e),
        ] {
            count[usize::from(basket)] += 1;
        }
    }
    count
}

/// `None` when the file is too short or too uniform for a fingerprint.
pub fn fingerprint(data: &[u8]) -> Option<String> {
    if data.len() < 50 {
        return None;
    }
    let count_all = || {
        (0..data.len().div_ceil(PIECE))
            .into_par_iter()
            // Each piece starts with the last four bytes of the one before it.
            .map(|i| {
                let start = (i * PIECE).saturating_sub(4);
                baskets(&data[start..data.len().min((i + 1) * PIECE)])
            })
            .reduce(
                || [0; 256],
                |mut all, more| {
                    all.iter_mut().zip(more).for_each(|(a, b)| *a += b);
                    all
                },
            )
    };
    let check_all = || {
        let pairs = data[3..].windows(2);
        pairs.fold(0, |sum, pair| mix(1, pair[1], pair[0], sum))
    };
    let (count, check) = rayon::join(count_all, check_all);

    let count = &count[..128];
    let mut sorted = count.to_vec();
    sorted.sort_unstable();
    let (low, middle, high) = (sorted[31], sorted[63], sorted[95]);
    if high == 0 || count.iter().filter(|n| **n > 0).count() <= 64 {
        return None;
    }
    let share = |part: u32| (part.wrapping_mul(100) as f32 / high as f32) as u32 % 16;
    let length = LENGTHS.partition_point(|l| *l < data.len() as u32) as u8;
    let mut text = format!(
        "T1{:02X}{:02X}{:X}{:X}",
        check.rotate_left(4),
        length.rotate_left(4),
        share(low),
        share(middle),
    );
    for four in count.chunks(4).rev() {
        let level = |n: &u32| u8::from(*n > low) + u8::from(*n > middle) + u8::from(*n > high);
        let code = four.iter().rev().fold(0, |code, n| code << 2 | level(n));
        text += &format!("{code:02X}");
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original(data: &[u8]) -> Option<String> {
        let print = tlsh2::TlshDefaultBuilder::build_from(data)?;
        Some(String::from_utf8_lossy(&print.hash()).into_owned())
    }

    #[test]
    fn is_the_same_as_the_original() {
        let mut state = 7u32;
        let mut noise = |i: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // Partly text, partly noise, so that the baskets differ.
            match i / 700 % 3 {
                0 => b"the quick brown fox "[i % 20],
                1 => (state >> 24) as u8,
                _ => (state >> 28) as u8 * 3,
            }
        };
        let data: Vec<u8> = (0..3 * PIECE + 77).map(&mut noise).collect();
        let near = |n: usize| n - 5..n + 6;
        let lengths = (0..700)
            .step_by(3)
            .chain(near(PIECE))
            .chain(near(2 * PIECE))
            .chain((700..data.len()).step_by(400_009))
            .chain([data.len()]);
        let mut made = 0;
        for length in lengths {
            let print = fingerprint(&data[..length]);
            assert_eq!(print, original(&data[..length]), "{length} bytes");
            made += usize::from(print.is_some());
        }
        assert!(made > 10 && fingerprint(&data).is_some(), "{made}");
        assert_eq!(fingerprint(&[0; 5000]), original(&[0; 5000]));
    }
}
