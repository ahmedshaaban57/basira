//! The report layout. Every field is described in `docs/report-schema.md`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: String,
    pub basira_version: String,
    pub file: FileInfo,
    pub identity: Identity,
    pub hashes: Hashes,
    pub structure: Option<Structure>,
    /// What Windows says about the signature. `None` when nobody asked, for
    /// example for bytes in memory or on another system.
    #[serde(default)]
    pub signature: Option<crate::signature::Signature>,
    pub strings: Strings,
    pub yara: Yara,
    pub apk: Option<Apk>,
    /// Answers from outside tools. Empty when none were asked.
    #[serde(default)]
    pub tools: Vec<crate::tools::ToolReport>,
    pub score: Score,
    pub notes: Vec<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub name: String,
    pub path: Option<String>,
    pub size: u64,
    pub analyzed_bytes: u64,
    pub truncated: bool,
    pub entropy: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Pe32,
    Pe32Plus,
    Elf,
    MachO,
    Dex,
    Apk,
    Zip,
    Msi,
    Script,
    Text,
    Other,
}

impl Format {
    pub fn is_pe(self) -> bool {
        matches!(self, Self::Pe32 | Self::Pe32Plus)
    }

    /// Programs the computer can run directly.
    pub fn is_program(self) -> bool {
        self.is_pe() || matches!(self, Self::Elf | Self::MachO)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub format: Format,
    pub description: String,
    pub magic: String,
    pub mime: Option<String>,
    pub arch: Option<String>,
    pub is_dotnet: bool,
    pub is_electron: bool,
    pub is_pyinstaller: bool,
    /// Languages and app frameworks that left their marks inside.
    #[serde(default)]
    pub built_with: Vec<String>,
    pub installer: Option<String>,
    /// The packer that made the program smaller, when Basira could undo it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<String>,
    /// The tool that locked the code, when Basira can't undo it by reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hashes {
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub tlsh: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Structure {
    pub kind: String,
    pub arch: Option<String>,
    pub is_library: bool,
    pub entry_point: u64,
    pub image_base: Option<u64>,
    pub timestamp: Option<u32>,
    pub timestamp_utc: Option<String>,
    pub sections: Vec<Section>,
    pub libraries: Vec<String>,
    pub imports: Imports,
    pub exports: Exports,
    pub resources: Resources,
    pub version_info: BTreeMap<String, String>,
    pub overlay: Option<Overlay>,
    pub authenticode: Option<bool>,
    pub is_dotnet: bool,
    /// `window` or `terminal` for Windows programs.
    #[serde(default)]
    pub interface: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Section {
    pub name: String,
    pub virtual_address: u64,
    pub virtual_size: u64,
    pub file_offset: u64,
    pub file_size: u64,
    pub entropy: f64,
    pub permissions: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Imports {
    pub total: usize,
    pub groups: BTreeMap<ImportGroup, Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportGroup {
    Network,
    File,
    Registry,
    ProcessInjection,
    Crypto,
    AntiDebug,
    Other,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Exports {
    pub total: usize,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Resources {
    pub total: usize,
    pub by_type: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Overlay {
    pub offset: u64,
    pub size: u64,
    pub entropy: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Strings {
    pub found: usize,
    pub capped: bool,
    pub counts: BTreeMap<StringKind, usize>,
    pub items: Vec<FoundString>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StringKind {
    Command,
    Url,
    Ip,
    Email,
    RegistryKey,
    Domain,
    CryptoWord,
    FilePath,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Ascii,
    Utf16le,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoundString {
    pub offset: u64,
    pub encoding: Encoding,
    pub kind: StringKind,
    pub length: usize,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YaraStatus {
    Ok,
    #[default]
    NoRules,
    Timeout,
    Failed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Yara {
    pub status: YaraStatus,
    pub error: Option<String>,
    pub rules_loaded: usize,
    pub skipped: Vec<SkippedRule>,
    pub matches: Vec<YaraMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedRule {
    pub file: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YaraMatch {
    pub rule: String,
    pub file: String,
    pub tags: Vec<String>,
    pub meta: BTreeMap<String, serde_json::Value>,
    pub hits: Vec<YaraHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YaraHit {
    pub pattern: String,
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Apk {
    pub package: Option<String>,
    pub version_name: Option<String>,
    pub version_code: Option<String>,
    pub min_sdk: Option<String>,
    pub target_sdk: Option<String>,
    pub permissions: Vec<String>,
    pub activities: Vec<String>,
    pub services: Vec<String>,
    pub receivers: Vec<String>,
    pub providers: Vec<String>,
    pub dex_count: usize,
    pub native_libs: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Score {
    pub value: u32,
    pub level: Level,
    pub reasons: Vec<Reason>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reason {
    pub id: String,
    pub points: u32,
    pub text: String,
}
