//! Headers, sections, imports and the other parts of PE, ELF and Mach-O files.

use crate::report::{Exports, ImportGroup, Imports, Overlay, Resources, Section, Structure};
use crate::resources::{Entry, Name, Program};
use goblin::mach::{Mach, MachO, SingleArch};
use goblin::pe::options::{ParseMode, ParseOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Most names kept per import group and in the export list. Totals stay exact.
const MAX_NAMES: usize = 1000;

/// Shannon entropy in bits per byte: 0 is constant, 8 is random-looking.
pub fn entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    let bits: f64 = counts
        .iter()
        .filter(|c| **c > 0)
        .map(|c| {
            let p = *c as f64 / len;
            -p * p.log2()
        })
        .sum();
    (bits.max(0.0) * 1000.0).round() / 1000.0
}

/// Returns `None` when the file is not a program Basira can take apart.
pub fn parse(data: &[u8]) -> Option<Structure> {
    // Damaged files are normal input here, so a parser crash must not end the scan.
    catch_unwind(AssertUnwindSafe(|| {
        if data.starts_with(b"MZ") {
            parse_pe(data)
        } else if data.starts_with(b"\x7fELF") {
            parse_elf(data)
        } else {
            parse_mach(data)
        }
    }))
    .ok()
    .flatten()
}

fn slice(data: &[u8], offset: u64, size: u64) -> &[u8] {
    let limit = |n: u64| usize::try_from(n).unwrap_or(usize::MAX).min(data.len());
    &data[limit(offset)..limit(offset.saturating_add(size))]
}

fn permissions(read: bool, write: bool, execute: bool) -> String {
    [(read, 'r'), (write, 'w'), (execute, 'x')]
        .map(|(on, letter)| if on { letter } else { '-' })
        .iter()
        .collect()
}

fn parse_pe(data: &[u8]) -> Option<Structure> {
    let mut options = ParseOptions::default().with_parse_mode(ParseMode::Permissive);
    // Read separately below, so a bad resource or signature can't hide the rest.
    options.parse_resources = false;
    options.parse_attribute_certificates = false;
    // goblin has no limit here: a damaged list of imports took 9 GB of memory.
    options.parse_imports = false;
    options.parse_tls_data = false;
    let mut warnings = Vec::new();
    let pe = goblin::pe::PE::parse_with_opts(data, &options).ok()?;
    let directories = &pe.header.optional_header.as_ref()?.data_directories;

    let sections: Vec<Section> = pe
        .sections
        .iter()
        .map(|s| {
            let (offset, size) = (s.pointer_to_raw_data as u64, s.size_of_raw_data as u64);
            let flags = s.characteristics;
            Section {
                name: s
                    .name()
                    .map(str::to_owned)
                    .unwrap_or_else(|_| String::from_utf8_lossy(&s.name).into_owned())
                    .trim_end_matches('\0')
                    .to_owned(),
                virtual_address: s.virtual_address as u64,
                virtual_size: s.virtual_size as u64,
                file_offset: offset,
                file_size: size,
                entropy: entropy(slice(data, offset, size)),
                permissions: permissions(
                    flags & 0x4000_0000 != 0,
                    flags & 0x8000_0000 != 0,
                    flags & 0x2000_0000 != 0,
                ),
            }
        })
        .collect();

    // The certificate table's "address" is a file offset, unlike every other table.
    let certificate_at = directories
        .get_certificate_table()
        .filter(|d| d.virtual_address != 0 && d.size != 0)
        .map(|d| d.virtual_address as u64);
    let (resources, version_info) = pe_resources(data);
    let timestamp = pe.header.coff_header.time_date_stamp;
    let table = directories
        .get_import_table()
        .filter(|d| d.virtual_address != 0 && d.size != 0);
    let mut imported = table
        .map(|d| imports(data, &sections, &pe, d.virtual_address, false))
        .unwrap_or_default();
    if table.is_some() && imported.is_empty() {
        warnings.push("The list of borrowed functions could not be read.".into());
    }
    let late = directories.get_delay_import_descriptor();
    imported.extend(
        late.map(|d| imports(data, &sections, &pe, d.virtual_address, true))
            .unwrap_or_default(),
    );

    let mut libraries = unique(imported.iter().map(|(library, _)| library.clone()));
    libraries.sort_unstable();

    Some(Structure {
        kind: if pe.is_64 { "pe32+" } else { "pe32" }.to_owned(),
        arch: Some(pe_arch(pe.header.coff_header.machine)),
        is_library: pe.is_lib,
        entry_point: pe.entry as u64,
        image_base: Some(pe.image_base),
        timestamp: Some(timestamp),
        timestamp_utc: (timestamp != 0).then(|| utc(timestamp)),
        libraries,
        imports: group_imports(
            imported.iter().flat_map(|(library, names)| {
                names.iter().map(move |n| (library.as_str(), n.clone()))
            }),
        ),
        exports: pe_exports(data, &pe),
        resources,
        version_info,
        overlay: overlay(data, &sections, certificate_at),
        authenticode: Some(certificate_at.is_some()),
        is_dotnet: directories
            .get_clr_runtime_header()
            .is_some_and(|d| d.virtual_address != 0 && d.size != 0),
        interface: match pe.header.optional_header?.windows_fields.subsystem {
            2 => Some("window".to_owned()),
            3 => Some("terminal".to_owned()),
            _ => None,
        },
        sections,
        warnings,
    })
}

/// The libraries a program borrows from, with their functions. Those that are
/// `late` get loaded only when the program first needs them.
fn imports(
    data: &[u8],
    sections: &[Section],
    pe: &goblin::pe::PE,
    table: u32,
    late: bool,
) -> Vec<(String, Vec<String>)> {
    /// Most bytes of names. Damaged lists can point to the same text for ever.
    const MOST: usize = 32 << 20;
    let at = |address: u64| {
        let section = sections.iter().find(|s| {
            let inside = address.checked_sub(s.virtual_address);
            inside.is_some_and(|i| i < s.file_size)
        })?;
        let offset = address - section.virtual_address + section.file_offset;
        data.get(usize::try_from(offset).ok()?..)
    };
    let number = |address: u64, size: usize| {
        let bytes = at(address)?.get(..size)?;
        Some(bytes.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
    };
    let text = |address: u64| {
        let bytes = at(address)?;
        let end = bytes.iter().take(4096).position(|b| *b == 0)?;
        let text = std::str::from_utf8(&bytes[..end]).ok()?;
        (!text.is_empty()).then(|| text.to_owned())
    };
    let width = if pe.is_64 { 8 } else { 4 };
    let by_number = 1 << (width * 8 - 1);
    let mut out = Vec::new();
    let mut left = MOST;
    let row_size = if late { 32 } else { 20 };
    for row in (0..4096).map(|i| u64::from(table) + i * row_size) {
        let field = |place: u64| number(row + place, 4);
        // Very old programs hold whole addresses instead of distances.
        let base = match field(0) {
            Some(flags) if late && flags & 1 == 0 => pe.image_base,
            _ => 0,
        };
        let field = |place: u64| field(place).filter(|v| *v != 0)?.checked_sub(base);
        let Some(library) = field(if late { 4 } else { 12 }).and_then(text) else {
            break;
        };
        let mut names = Vec::new();
        // Some old compilers fill in only the second of the two lists.
        let first = field(0).filter(|list| !late && at(*list).is_some());
        if let Some(list) = first.or_else(|| field(16)) {
            for entry in (0..).map(|i| list + i * width as u64) {
                let Some(value) = number(entry, width).filter(|v| *v != 0 && left > 0) else {
                    break;
                };
                let name = if value & by_number != 0 {
                    Some(format!("#{}", value & 0xffff))
                } else {
                    value.checked_sub(base).and_then(|v| text(v + 2))
                };
                left = left.saturating_sub(32 + name.as_ref().map_or(0, String::len));
                names.extend(name);
            }
        }
        out.push((library, names));
    }
    out
}

/// Many libraries offer functions by number only. Those have no name, but count.
fn pe_exports(data: &[u8], pe: &goblin::pe::PE) -> Exports {
    let mut out = exports(pe.exports.iter().map(|e| e.name.unwrap_or("(no name)")));
    let all = Program::new(data).and_then(|p| p.exported());
    out.total = out.total.max(all.unwrap_or(0));
    out
}

/// Data after the last section. A signature at the very end is not counted.
fn overlay(data: &[u8], sections: &[Section], certificate_at: Option<u64>) -> Option<Overlay> {
    let start = sections
        .iter()
        .filter(|s| s.file_size > 0)
        .map(|s| s.file_offset + s.file_size)
        .max()?;
    let end = certificate_at
        .filter(|at| *at >= start)
        .unwrap_or(u64::MAX)
        .min(data.len() as u64);
    let size = end.checked_sub(start).filter(|size| *size > 0)?;
    let bytes = slice(data, start, size);
    // Padding in front of a signature is not hidden data.
    if bytes.iter().all(|b| *b == 0) {
        return None;
    }
    Some(Overlay {
        offset: start,
        size,
        entropy: entropy(bytes),
    })
}

fn pe_resources(data: &[u8]) -> (Resources, BTreeMap<String, String>) {
    let mut summary = Resources::default();
    let mut info = BTreeMap::new();
    let Some(program) = Program::new(data) else {
        return (summary, info);
    };
    let kinds = program.root().map(|r| program.entries(r));
    for (name, entry) in kinds.unwrap_or_default().into_iter().take(MAX_NAMES) {
        let label = match name {
            Name::Id(id) => resource_type(id),
            Name::Text(name) => name,
        };
        let count = match entry {
            Entry::Folder(_) => program.count(entry),
            Entry::Data { .. } => 1,
        };
        summary.total += count;
        *summary.by_type.entry(label).or_default() += count;
    }
    for (key, value) in program.details() {
        let value = value.trim();
        if !value.is_empty() && info.len() < 64 {
            info.entry(key)
                .or_insert_with(|| value.chars().take(500).collect());
        }
    }
    (summary, info)
}

/// The files that a .NET program keeps inside, each with its size in front.
pub fn dotnet_resources(data: &[u8]) -> Option<&[u8]> {
    let mut options = ParseOptions::default().with_parse_mode(ParseMode::Permissive);
    options.parse_resources = false;
    options.parse_attribute_certificates = false;
    options.parse_imports = false;
    options.parse_tls_data = false;
    let read = || {
        let pe = goblin::pe::PE::parse_with_opts(data, &options).ok()?;
        let header = pe.header.optional_header?.data_directories;
        let header = *header.get_clr_runtime_header()?;
        let from = |address: u32| {
            pe.sections.iter().find_map(|s| {
                let inside = address.checked_sub(s.virtual_address)?;
                let at = s.pointer_to_raw_data.checked_add(inside)? as usize;
                (inside < s.size_of_raw_data).then(|| data.get(at..))?
            })
        };
        let list = from(header.virtual_address)?;
        let number = |at: usize| {
            let bytes = list.get(at..at + 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(bytes))
        };
        let (address, size) = (number(24)?, number(28)? as usize);
        from(address)?.get(..size)
    };
    catch_unwind(AssertUnwindSafe(read)).ok().flatten()
}

fn resource_type(id: u32) -> String {
    let name = match id {
        1 => "cursor",
        2 => "bitmap",
        3 => "icon",
        4 => "menu",
        5 => "dialog",
        6 => "string_table",
        9 => "accelerator",
        10 => "raw_data",
        11 => "message_table",
        12 => "cursor_group",
        14 => "icon_group",
        16 => "version",
        23 => "html",
        24 => "manifest",
        _ => return format!("type_{id}"),
    };
    name.to_owned()
}

fn pe_arch(machine: u16) -> String {
    match machine {
        0x014c => "x86".into(),
        0x8664 => "x64".into(),
        0xaa64 => "arm64".into(),
        0x01c0 | 0x01c2 | 0x01c4 => "arm".into(),
        0x0200 => "ia64".into(),
        other => format!("machine 0x{other:04x}"),
    }
}

fn parse_elf(data: &[u8]) -> Option<Structure> {
    use goblin::elf::{Elf, header, section_header as sh};
    let options = goblin::options::ParseOptions::permissive();
    let elf = Elf::parse_with_opts(data, &options).ok()?;
    let sections = elf
        .section_headers
        .iter()
        .filter(|s| s.sh_type != sh::SHT_NULL)
        .map(|s| {
            // .bss takes memory but no room in the file.
            let size = if s.sh_type == sh::SHT_NOBITS {
                0
            } else {
                s.sh_size
            };
            Section {
                name: elf.shdr_strtab.get_at(s.sh_name).unwrap_or("").to_owned(),
                virtual_address: s.sh_addr,
                virtual_size: s.sh_size,
                file_offset: s.sh_offset,
                file_size: size,
                entropy: entropy(slice(data, s.sh_offset, size)),
                permissions: permissions(
                    s.sh_flags & sh::SHF_ALLOC as u64 != 0,
                    s.sh_flags & sh::SHF_WRITE as u64 != 0,
                    s.sh_flags & sh::SHF_EXECINSTR as u64 != 0,
                ),
            }
        })
        .collect();
    let symbol_name = |s: &goblin::elf::Sym| elf.dynstrtab.get_at(s.st_name).unwrap_or("");
    let (imported, exported): (Vec<_>, Vec<_>) = elf
        .dynsyms
        .iter()
        .filter(|s| !symbol_name(s).is_empty())
        .partition(|s| s.is_import());
    Some(Structure {
        kind: "elf".into(),
        arch: Some(
            match elf.header.e_machine {
                header::EM_386 => "x86",
                header::EM_X86_64 => "x64",
                header::EM_AARCH64 => "arm64",
                header::EM_ARM => "arm",
                header::EM_RISCV => "riscv",
                header::EM_MIPS => "mips",
                other => header::machine_to_str(other),
            }
            .to_owned(),
        ),
        // A position-independent program also counts as "shared", but names a loader.
        is_library: elf.header.e_type == header::ET_DYN && elf.interpreter.is_none(),
        entry_point: elf.entry,
        sections,
        libraries: unique(elf.libraries.iter().map(|l| (*l).to_owned())),
        imports: group_imports(imported.iter().map(|s| ("", symbol_name(s).to_owned()))),
        exports: exports(exported.iter().map(symbol_name)),
        ..Structure::default()
    })
}

fn parse_mach(data: &[u8]) -> Option<Structure> {
    let magic = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    let thin = [0xfeed_face, 0xfeed_facf, 0xcefa_edfe, 0xcffa_edfe].contains(&magic);
    // Java class files share the multi-processor magic, but use this field for a
    // version number that is always 45 or more.
    let fat = magic == 0xcafe_babe && u32::from_be_bytes(data.get(4..8)?.try_into().ok()?) < 45;
    if !thin && !fat {
        return None;
    }
    match Mach::parse_lossy(data).ok()? {
        Mach::Binary(mach) => Some(mach_structure(data, &mach, 0)),
        Mach::Fat(many) => {
            let arches = many.arches().ok()?;
            for (index, arch) in arches.iter().enumerate() {
                if let Ok(SingleArch::MachO(mach)) = many.get(index) {
                    let mut structure = mach_structure(data, &mach, arch.offset as u64);
                    if arches.len() > 1 {
                        structure.warnings.push(format!(
                            "This file holds {} versions for different processors. Only the first is described.",
                            arches.len()
                        ));
                    }
                    return Some(structure);
                }
            }
            None
        }
    }
}

fn mach_structure(data: &[u8], mach: &MachO, base: u64) -> Structure {
    use goblin::mach::{constants::cputype, header};
    let mut sections = Vec::new();
    for segment in mach.segments.iter() {
        let Ok(parts) = segment.sections() else {
            continue;
        };
        for (s, _) in parts {
            let offset = base + s.offset as u64;
            // Zero-filled sections have no place in the file.
            let size = if s.offset == 0 { 0 } else { s.size };
            sections.push(Section {
                name: format!("{},{}", s.segname().unwrap_or("?"), s.name().unwrap_or("?")),
                virtual_address: s.addr,
                virtual_size: s.size,
                file_offset: offset,
                file_size: size,
                entropy: entropy(slice(data, offset, size)),
                permissions: permissions(
                    segment.initprot & 1 != 0,
                    segment.initprot & 2 != 0,
                    segment.initprot & 4 != 0,
                ),
            });
        }
    }
    let imports = mach.imports().unwrap_or_default();
    let exported = mach.exports().unwrap_or_default();
    Structure {
        kind: "mach-o".into(),
        arch: Some(match mach.header.cputype() {
            cputype::CPU_TYPE_X86 => "x86".into(),
            cputype::CPU_TYPE_X86_64 => "x64".into(),
            cputype::CPU_TYPE_ARM64 => "arm64".into(),
            cputype::CPU_TYPE_ARM => "arm".into(),
            other => format!("processor {other}"),
        }),
        is_library: mach.header.filetype == header::MH_DYLIB,
        entry_point: mach.entry,
        sections,
        libraries: unique(
            mach.libs
                .iter()
                .filter(|l| **l != "self")
                .map(|l| (*l).to_owned()),
        ),
        imports: group_imports(
            imports
                .iter()
                .map(|i| ("", i.name.trim_start_matches('_').to_owned())),
        ),
        exports: exports(exported.iter().map(|e| e.name.as_str())),
        ..Structure::default()
    }
}

fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    names
        .filter(|n| seen.insert(n.to_ascii_lowercase()))
        .collect()
}

fn exports<S: AsRef<str>>(names: impl Iterator<Item = S>) -> Exports {
    let mut out = Exports::default();
    for name in names {
        out.total += 1;
        if out.names.len() < MAX_NAMES {
            out.names.push(name.as_ref().to_owned());
        }
    }
    out
}

fn group_imports<'a>(imports: impl Iterator<Item = (&'a str, String)>) -> Imports {
    let mut out = Imports::default();
    for (library, name) in imports {
        out.total += 1;
        let list = out.groups.entry(import_group(library, &name)).or_default();
        if list.len() < MAX_NAMES {
            list.push(if library.is_empty() {
                name
            } else {
                format!("{library}!{name}")
            });
        }
    }
    out
}

const INJECTION: &str = " createprocess createprocessasuser createprocesswithtoken \
    createprocesswithlogon createremotethread createremotethreadex openprocess openthread \
    virtualallocex virtualprotectex writeprocessmemory readprocessmemory queueuserapc \
    setthreadcontext getthreadcontext suspendthread resumethread setwindowshookex winexec \
    shellexecute shellexecuteex terminateprocess createtoolhelp32snapshot process32first \
    process32next module32first module32next adjusttokenprivileges openprocesstoken \
    enumprocesses ntunmapviewofsection zwunmapviewofsection ntwritevirtualmemory \
    ntallocatevirtualmemory ntcreatethreadex rtlcreateuserthread ntmapviewofsection \
    ntqueueapcthread fork vfork execve execvp execl execlp posix_spawn posix_spawnp system popen \
    ptrace process_vm_writev kill ";
const ANTI_DEBUG: &str = " isdebuggerpresent checkremotedebuggerpresent ntqueryinformationprocess \
    zwqueryinformationprocess ntsetinformationthread outputdebugstring debugbreak \
    debugactiveprocess ntqueryobject blockinput ";
const FILE: &str = " createfile createfile2 readfile readfileex writefile writefileex deletefile \
    copyfile copyfileex movefile movefileex replacefile findfirstfile findfirstfileex \
    findnextfile findclose getfileattributes getfileattributesex setfileattributes getfilesize \
    getfilesizeex setfilepointer setfilepointerex setendoffile createdirectory removedirectory \
    gettemppath gettempfilename createfilemapping mapviewoffile unmapviewoffile flushfilebuffers \
    lockfile lockfileex getfiletype setfiletime getdrivetype getlogicaldrives shfileoperation \
    ntcreatefile ntreadfile ntwritefile open open64 openat read write close fopen fopen64 fread \
    fwrite fclose unlink rename mkdir rmdir opendir readdir stat lstat chmod chown fseek ftell \
    remove ";
const NETWORK: &str = " socket connect bind listen accept send recv sendto recvfrom sendmsg \
    recvmsg gethostbyname getaddrinfo freeaddrinfo getnameinfo inet_addr inet_pton inet_ntop \
    inet_ntoa setsockopt getsockopt urldownloadtofile urldownloadtocachefile ";
const NETWORK_LIBRARIES: &str = " ws2_32 wsock32 wininet winhttp urlmon dnsapi iphlpapi netapi32 \
    mswsock websocket httpapi rasapi32 wldap32 ";
const CRYPTO_LIBRARIES: &str = " bcrypt ncrypt crypt32 bcryptprimitives cryptsp ";
const REGISTRY: &str = " ntopenkey ntsetvaluekey ntqueryvaluekey ntcreatekey ntdeletekey ";

/// Sorts an imported function by what it is used for.
pub fn import_group(library: &str, function: &str) -> ImportGroup {
    use ImportGroup::*;
    let lower = function.to_ascii_lowercase();
    let library = library.to_ascii_lowercase();
    let library = library
        .rsplit_once('.')
        .map_or(library.as_str(), |(stem, _)| stem);
    // Windows functions come in A (ANSI) and W (wide) versions.
    let plain = match function.as_bytes() {
        [.., before, b'A' | b'W'] if before.is_ascii_lowercase() || before.is_ascii_digit() => {
            &lower[..lower.len() - 1]
        }
        _ => lower.as_str(),
    };
    let listed = |list: &str, word: &str| !word.is_empty() && list.contains(&format!(" {word} "));
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| plain.starts_with(p));

    if listed(ANTI_DEBUG, plain) {
        AntiDebug
    } else if listed(INJECTION, plain) {
        ProcessInjection
    } else if listed(NETWORK, plain) || listed(NETWORK_LIBRARIES, library) || starts(&["curl_"]) {
        Network
    } else if listed(CRYPTO_LIBRARIES, library)
        || (library == "advapi32" && starts(&["crypt"]))
        || starts(&["evp_", "aes_", "rsa_", "sha256_", "sha1_", "md5_", "ssl_"])
    {
        Crypto
    } else if (starts(&["reg"])
        && (library == "advapi32" || library.starts_with("api-ms-win-core-registry")))
        || (library == "shlwapi" && starts(&["shreg"]))
        || listed(REGISTRY, plain)
    {
        Registry
    } else if listed(FILE, plain) {
        File
    } else {
        Other
    }
}

/// Seconds since 1970 as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc(seconds: u32) -> String {
    let (days, rest) = (seconds as i64 / 86_400, seconds % 86_400);
    // Days-to-date conversion by Howard Hinnant's published method.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testfiles;

    #[test]
    fn entropy_range() {
        assert_eq!(entropy(b""), 0.0);
        assert_eq!(entropy(&[7; 100]), 0.0);
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(entropy(&all), 8.0);
    }

    #[test]
    fn dates() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc(1_704_067_199), "2023-12-31T23:59:59Z");
    }

    #[test]
    fn pe_parts_are_read() {
        let data = testfiles::Pe {
            imports: &[
                (
                    "KERNEL32.dll",
                    &["CreateFileW", "WriteProcessMemory", "IsDebuggerPresent"],
                ),
                ("ADVAPI32.dll", &["RegSetValueExW", "CryptEncrypt"]),
                ("WS2_32.dll", &["connect"]),
                ("USER32.dll", &["MessageBoxW"]),
            ],
            overlay: b"extra data",
            ..testfiles::Pe::default()
        }
        .build();
        let s = parse(&data).unwrap();
        assert_eq!((s.kind.as_str(), s.arch.as_deref()), ("pe32+", Some("x64")));
        assert_eq!(s.entry_point, 0x1000);
        assert_eq!(s.timestamp_utc.as_deref(), Some("2024-01-01T00:00:00Z"));
        let layout: Vec<_> = s
            .sections
            .iter()
            .map(|s| (s.name.as_str(), s.permissions.as_str()))
            .collect();
        assert_eq!(layout, [(".text", "r-x"), (".rdata", "r--")]);
        assert_eq!(s.imports.total, 7);
        for (group, expected) in [
            (ImportGroup::File, "KERNEL32.dll!CreateFileW"),
            (
                ImportGroup::ProcessInjection,
                "KERNEL32.dll!WriteProcessMemory",
            ),
            (ImportGroup::AntiDebug, "KERNEL32.dll!IsDebuggerPresent"),
            (ImportGroup::Registry, "ADVAPI32.dll!RegSetValueExW"),
            (ImportGroup::Crypto, "ADVAPI32.dll!CryptEncrypt"),
            (ImportGroup::Network, "WS2_32.dll!connect"),
            (ImportGroup::Other, "USER32.dll!MessageBoxW"),
        ] {
            assert_eq!(s.imports.groups[&group], [expected]);
        }
        assert_eq!(s.libraries.len(), 4);
        let overlay = s.overlay.unwrap();
        assert_eq!(overlay.size, 10);
        assert_eq!(&data[overlay.offset as usize..], b"extra data");
        assert_eq!(s.authenticode, Some(false));
        assert!(!s.is_dotnet && !s.is_library);
    }

    #[test]
    fn libraries_that_load_late_are_read_too() {
        // Put into the code section, which starts at address 0x1000.
        let mut late = vec![0u8; 0x100];
        let mut put = |at: usize, data: &[u8]| late[at..at + data.len()].copy_from_slice(data);
        put(0, &1u32.to_le_bytes());
        put(4, &0x1080u32.to_le_bytes());
        put(16, &0x1040u32.to_le_bytes());
        put(0x40, &0x10a0u64.to_le_bytes());
        put(0x48, &(1u64 << 63 | 17).to_le_bytes());
        put(0x80, b"WININET.dll\0");
        put(0xa0, b"\0\0InternetOpenW\0");
        let mut data = testfiles::Pe {
            text: &late,
            imports: &[("KERNEL32.dll", &["CreateFileW"])],
            ..testfiles::Pe::default()
        }
        .build();
        let directory = 0x84 + 20 + 112 + 13 * 8;
        data[directory..directory + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        data[directory + 4..directory + 8].copy_from_slice(&64u32.to_le_bytes());
        let s = parse(&data).unwrap();
        assert_eq!(s.libraries, ["KERNEL32.dll", "WININET.dll"]);
        assert_eq!(s.imports.total, 3);
        assert!(
            s.imports.groups[&ImportGroup::Network].contains(&"WININET.dll!InternetOpenW".into())
        );
        let all = s.imports.groups.values().flatten();
        assert!(all.clone().any(|n| n == "WININET.dll!#17"));
        // A table that points into itself ends as well.
        for at in 0x400..0x500 {
            for odd in [0xff, 0x10, 0] {
                let mut bad = data.clone();
                bad[at] = odd;
                parse(&bad).unwrap();
            }
        }
    }

    #[test]
    fn a_signature_is_seen_and_is_not_an_overlay() {
        let data = testfiles::Pe {
            certificate: true,
            ..testfiles::Pe::default()
        }
        .build();
        let s = parse(&data).unwrap();
        assert_eq!(s.authenticode, Some(true));
        assert!(s.overlay.is_none());
    }

    #[test]
    fn elf_parts_are_read() {
        let s = parse(&testfiles::elf()).unwrap();
        assert_eq!((s.kind.as_str(), s.arch.as_deref()), ("elf", Some("x64")));
        assert_eq!(s.entry_point, 0x40_0078);
        assert!(!s.is_library);
        let text = s.sections.iter().find(|s| s.name == ".text").unwrap();
        assert_eq!(text.permissions, "r-x");
        assert_eq!(s.authenticode, None);
    }

    #[test]
    fn mach_o_parts_are_read_and_java_is_left_alone() {
        let s = parse(&testfiles::mach_o()).unwrap();
        assert_eq!(
            (s.kind.as_str(), s.arch.as_deref()),
            ("mach-o", Some("arm64"))
        );
        assert!(parse(b"\xca\xfe\xba\xbe\0\0\0\x41\0\0\0\0\0\0\0\0").is_none());
    }

    /// A file for two kinds of Mac holds one program after another.
    #[test]
    fn parts_of_a_later_mac_program_keep_their_place() {
        let text = |t: &str| {
            let mut name = [0u8; 16];
            name[..t.len()].copy_from_slice(t.as_bytes());
            name
        };
        let mut program = testfiles::mach_o();
        program[16] = 1; // one command
        program[20] = 152; // and its size
        program.extend([0x19u32, 152].map(u32::to_le_bytes).concat());
        program.extend(text("__TEXT"));
        program.extend([0x1000u64, 64, 0, 248].map(u64::to_le_bytes).concat());
        program.extend([5u32, 5, 1, 0].map(u32::to_le_bytes).concat());
        program.extend(text("__text"));
        program.extend(text("__TEXT"));
        program.extend([0x1000u64, 64].map(u64::to_le_bytes).concat());
        program.extend([184u32, 0, 0, 0, 0, 0, 0, 0].map(u32::to_le_bytes).concat());
        program.extend(0..64u8);
        let mut file = vec![0; 4096];
        file.extend(&program);
        let mach = MachO::parse(&program, 0).unwrap();
        let s = mach_structure(&file, &mach, 4096);
        let part = &s.sections[0];
        assert_eq!(
            (part.name.as_str(), &*part.permissions),
            ("__TEXT,__text", "r-x")
        );
        assert_eq!((part.file_offset, part.file_size), (4096 + 184, 64));
        // 64 different bytes, so these are the right ones.
        assert_eq!(part.entropy, 6.0);
    }

    #[test]
    fn damaged_programs_never_crash() {
        let good = testfiles::Pe {
            imports: &[("KERNEL32.dll", &["CreateFileW"])],
            certificate: true,
            ..testfiles::Pe::default()
        }
        .build();
        for end in (0..good.len()).step_by(7) {
            parse(&good[..end]);
        }
        for (file, step) in [(good, 3), (testfiles::elf(), 1), (testfiles::mach_o(), 1)] {
            for at in (0..file.len()).step_by(step) {
                let mut bad = file.clone();
                bad[at] = 0xff;
                parse(&bad);
            }
        }
    }

    /// Thousands of libraries that all share one long list of one long name.
    #[test]
    fn an_empty_row_ends_the_list_of_libraries() {
        let row = [0x1100u32, 0, 0, 0x1200, 0x1100].map(u32::to_le_bytes);
        let mut text = [row.concat(), vec![0; 20], row.concat()].concat();
        text.resize(0x200, 0);
        text.extend(b"a.dll\0");
        let mut data = testfiles::Pe {
            text: &text,
            ..testfiles::Pe::default()
        }
        .build();
        // A function by its number, so that the first list isn't empty.
        data[0x400 + 0x100..0x400 + 0x108].copy_from_slice(&(1u64 << 63 | 7).to_le_bytes());
        let list = 0x84 + 20 + 112 + 8;
        data[list..list + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        data[list + 4..list + 8].copy_from_slice(&60u32.to_le_bytes());
        let s = parse(&data).unwrap();
        assert_eq!(s.libraries, ["a.dll"]);
        assert_eq!(s.imports.total, 1);
    }

    #[test]
    fn a_list_that_repeats_itself_ends() {
        let mut text = Vec::new();
        for _ in 0..3000 {
            text.extend(
                [0x2_0000u32, 0, 0, 0x4_0000, 0x2_0000]
                    .map(u32::to_le_bytes)
                    .concat(),
            );
        }
        text.resize(0x1_f000, 0);
        text.extend(0x4_0000u64.to_le_bytes().repeat(0x2_0000 / 8 - 1));
        text.resize(0x3_f000, 0);
        text.extend([b'a'; 4000]);
        text.push(0);
        let mut data = testfiles::Pe {
            text: &text,
            ..testfiles::Pe::default()
        }
        .build();
        let list = 0x84 + 20 + 112 + 8;
        data[list..list + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        data[list + 4..list + 8].copy_from_slice(&60_000u32.to_le_bytes());
        let s = parse(&data).unwrap();
        assert_eq!(s.libraries.len(), 1);
        assert!(
            (8000..9000).contains(&s.imports.total),
            "{}",
            s.imports.total
        );
    }
}
