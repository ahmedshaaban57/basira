//! Tiny, harmless files built in memory for the tests. None of them can run.

pub struct Pe<'a> {
    pub imports: &'a [(&'a str, &'a [&'a str])],
    pub text: &'a [u8],
    pub text_flags: u32,
    pub text_name: &'a [u8],
    pub overlay: &'a [u8],
    pub certificate: bool,
}

impl Default for Pe<'_> {
    fn default() -> Self {
        Self {
            imports: &[],
            text: b"\xc3",
            text_flags: 0x6000_0020,
            text_name: b".text",
            overlay: b"",
            certificate: false,
        }
    }
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
    out[at..at + bytes.len()].copy_from_slice(bytes);
}

fn round(n: usize, to: usize) -> usize {
    n.div_ceil(to) * to
}

impl Pe<'_> {
    /// A 64-bit PE with `.text` at 0x1000 and `.rdata` (imports) after it.
    pub fn build(&self) -> Vec<u8> {
        let text_size = round(self.text.len().max(1), 0x200);
        let rdata_rva = 0x1000 + round(text_size, 0x1000);
        let rdata = import_table(self.imports, rdata_rva);
        let rdata_size = round(rdata.len().max(1), 0x200);
        let rdata_at = 0x400 + text_size;

        let mut out = vec![0u8; rdata_at + rdata_size];
        put(&mut out, 0, b"MZ");
        put(&mut out, 0x3c, &0x80u32.to_le_bytes());
        put(&mut out, 0x80, b"PE\0\0");
        let coff = 0x84;
        put(&mut out, coff, &0x8664u16.to_le_bytes());
        put(&mut out, coff + 2, &2u16.to_le_bytes());
        put(&mut out, coff + 4, &1_704_067_200u32.to_le_bytes());
        put(&mut out, coff + 16, &240u16.to_le_bytes());
        put(&mut out, coff + 18, &0x22u16.to_le_bytes());
        let opt = coff + 20;
        put(&mut out, opt, &0x20bu16.to_le_bytes());
        put(&mut out, opt + 16, &0x1000u32.to_le_bytes());
        put(&mut out, opt + 24, &0x1_4000_0000u64.to_le_bytes());
        put(&mut out, opt + 32, &0x1000u32.to_le_bytes());
        put(&mut out, opt + 36, &0x200u32.to_le_bytes());
        let image_size = rdata_rva + round(rdata_size, 0x1000);
        put(&mut out, opt + 56, &(image_size as u32).to_le_bytes());
        put(&mut out, opt + 60, &0x400u32.to_le_bytes());
        put(&mut out, opt + 68, &3u16.to_le_bytes());
        put(&mut out, opt + 108, &16u32.to_le_bytes());
        if !self.imports.is_empty() {
            put(&mut out, opt + 112 + 8, &(rdata_rva as u32).to_le_bytes());
            put(
                &mut out,
                opt + 112 + 12,
                &(rdata.len() as u32).to_le_bytes(),
            );
        }
        let sections: [(&[u8], usize, usize, usize, u32); 2] = [
            (self.text_name, 0x1000, text_size, 0x400, self.text_flags),
            (b".rdata", rdata_rva, rdata_size, rdata_at, 0x4000_0040),
        ];
        for (i, (name, rva, size, at, flags)) in sections.into_iter().enumerate() {
            let h = opt + 240 + i * 40;
            put(&mut out, h, name);
            put(&mut out, h + 8, &(size as u32).to_le_bytes());
            put(&mut out, h + 12, &(rva as u32).to_le_bytes());
            put(&mut out, h + 16, &(size as u32).to_le_bytes());
            put(&mut out, h + 20, &(at as u32).to_le_bytes());
            put(&mut out, h + 36, &flags.to_le_bytes());
        }
        put(&mut out, 0x400, self.text);
        put(&mut out, rdata_at, &rdata);
        out.extend_from_slice(self.overlay);
        if self.certificate {
            out.resize(round(out.len(), 8), 0);
            let at = out.len() as u32;
            put(&mut out, opt + 112 + 32, &at.to_le_bytes());
            put(&mut out, opt + 112 + 36, &16u32.to_le_bytes());
            out.extend_from_slice(b"\x10\0\0\0\0\x02\x02\0fakesig!");
        }
        out
    }
}

fn import_table(imports: &[(&str, &[&str])], rva: usize) -> Vec<u8> {
    if imports.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u8; (imports.len() + 1) * 20];
    for (i, (dll, functions)) in imports.iter().enumerate() {
        let mut pointers = Vec::new();
        for f in *functions {
            out.resize(round(out.len(), 8), 0);
            pointers.push((rva + out.len()) as u64);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(f.as_bytes());
            out.push(0);
        }
        pointers.push(0);
        let mut table_at = [0u32; 2];
        for t in &mut table_at {
            out.resize(round(out.len(), 8), 0);
            *t = (rva + out.len()) as u32;
            for p in &pointers {
                out.extend_from_slice(&p.to_le_bytes());
            }
        }
        let name_at = (rva + out.len()) as u32;
        out.extend_from_slice(dll.as_bytes());
        out.push(0);
        put(&mut out, i * 20, &table_at[0].to_le_bytes());
        put(&mut out, i * 20 + 12, &name_at.to_le_bytes());
        put(&mut out, i * 20 + 16, &table_at[1].to_le_bytes());
    }
    out
}

/// A 64-bit x64 ELF program with one `.text` section.
pub fn elf() -> Vec<u8> {
    let names = b"\0.text\0.shstrtab\0";
    let (text_at, names_at, headers_at) = (0x78usize, 0x80usize, 0x98usize);
    let mut out = vec![0u8; headers_at + 3 * 64];
    put(&mut out, 0, b"\x7fELF\x02\x01\x01");
    put(&mut out, 16, &[2, 0, 62, 0, 1, 0, 0, 0]);
    put(&mut out, 24, &0x40_0078u64.to_le_bytes());
    put(&mut out, 32, &64u64.to_le_bytes());
    put(&mut out, 40, &(headers_at as u64).to_le_bytes());
    put(&mut out, 52, &[64, 0, 56, 0, 1, 0, 64, 0, 3, 0, 2, 0]);
    // One loadable, readable and executable segment.
    put(&mut out, 64, &[1, 0, 0, 0, 5, 0, 0, 0]);
    put(&mut out, 64 + 16, &0x40_0000u64.to_le_bytes());
    put(&mut out, 64 + 32, &0x80u64.to_le_bytes());
    put(&mut out, 64 + 40, &0x80u64.to_le_bytes());
    put(&mut out, text_at, &[0xc3; 8]);
    put(&mut out, names_at, names);
    // name, type, flags, address, file offset, size
    let sections = [
        (1u32, 1u32, 6u64, 0x40_0078u64, text_at, 8),
        (7, 3, 0, 0, names_at, names.len()),
    ];
    for (i, (name, kind, flags, address, at, size)) in sections.into_iter().enumerate() {
        let h = headers_at + (i + 1) * 64;
        put(&mut out, h, &name.to_le_bytes());
        put(&mut out, h + 4, &kind.to_le_bytes());
        put(&mut out, h + 8, &flags.to_le_bytes());
        put(&mut out, h + 16, &address.to_le_bytes());
        put(&mut out, h + 24, &(at as u64).to_le_bytes());
        put(&mut out, h + 32, &(size as u64).to_le_bytes());
    }
    out
}

/// An empty 64-bit arm64 Mach-O program: a header with no load commands.
pub fn mach_o() -> Vec<u8> {
    [0xfeed_facfu32, 0x0100_000c, 0, 2, 0, 0, 0, 0]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect()
}
