//! Programs that were made smaller, and open themselves when they start.

/// Gives the name of the packer and the program as it was before, or nothing if
/// it isn't packed in a way that Basira can open.
pub fn unpack(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let upx = || crate::upx::unpack(data).map(|inside| ("UPX", inside));
    let petite = || crate::petite::unpack(data).map(|inside| ("Petite", inside));
    upx().or_else(petite)
}

/// A program as it should be studied: opened when that is possible. Where its
/// code is locked, the locked parts are left empty, so that nobody takes their
/// random bytes for texts.
pub fn readable(mut data: Vec<u8>) -> Vec<u8> {
    if let Some((_, inside)) = unpack(&data) {
        return inside;
    }
    // Looking at every program in full would take too long.
    let start = &data[..data.len().min(4096)];
    let marked = |mark: &&[u8]| memchr::memmem::find(start, mark).is_some();
    if !data.starts_with(b"MZ") || !LOCKS.iter().any(marked) {
        return data;
    }
    let Some(structure) = crate::structure::parse(&data) else {
        return data;
    };
    if crate::identify::locked(&structure).is_none() {
        return data;
    }
    let resources = crate::resources::Program::new(&data).map_or(0, |p| p.place());
    for section in structure.sections {
        let end = section.virtual_address.saturating_add(section.file_size);
        let holds = (section.virtual_address..end).contains(&u64::from(resources));
        if section.entropy < 7.0 || resources != 0 && holds {
            continue;
        }
        let from = (section.file_offset as usize).min(data.len());
        let to = from
            .saturating_add(section.file_size as usize)
            .min(data.len());
        data[from..to].fill(0);
    }
    data
}

/// Parts of the names that `identify::locked` looks for.
const LOCKS: [&[u8]; 12] = [
    b"hemida",
    b".aspack",
    b".MPRESS",
    b"PEC2",
    b"petite",
    b"UPX0",
    b".boot",
    b"inlice",
    b"WinLicen",
    b".vmp",
    b".enigma",
    b".nsp",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfiles::Pe;

    #[test]
    fn locked_parts_are_left_empty() {
        // Numbers without a pattern, as locked code looks like.
        let mut number = 7_u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            number = number.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (number >> 16) as u8
        })
        .take(4096)
        .collect();
        let words = b"A planner for gardens. ".repeat(100);
        let build = |name: &'static [u8], text: &[u8]| {
            let program = Pe {
                text,
                text_name: name,
                ..Pe::default()
            };
            program.build()
        };
        let has = |data: &[u8], what: &[u8]| memchr::memmem::find(data, what).is_some();
        let locked = build(b".themida", &noise);
        let read = readable(locked.clone());
        assert_eq!(read.len(), locked.len());
        assert!(has(&locked, &noise[..64]) && !has(&read, &noise[..64]));
        // Texts stay, and so does a program that isn't locked.
        assert!(has(&readable(build(b".themida", &words)), &words[..64]));
        assert!(has(&readable(build(b".text", &noise)), &noise[..64]));
        for end in 0..locked.len() {
            readable(locked[..end].to_vec());
        }
    }
}
