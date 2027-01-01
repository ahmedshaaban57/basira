// What the Rust side sends, and the calls to it. The full report layout is in
// docs/report-schema.md.
import { invoke } from '@tauri-apps/api/core'

export type Level = 'low' | 'medium' | 'high'

export interface Case {
  id: string
  kind: 'file' | 'folder'
  name: string
  source: string
  size: number
  added: number
  status: 'queued' | 'running' | 'done' | 'failed'
  step: string | null
  deep: boolean
  description: string
  score: number | null
  level: Level | null
  error: string | null
  revision: number
  /** Only for downloads. */
  origin?: { url: string; final_url: string; checksum: 'match' | 'mismatch' | 'not_given' } | null
}

export type Source = 'winget' | 'npm' | 'pypi' | 'crates' | 'nuget' | 'github'

export interface Offer {
  url: string
  host: string
  name: string
  size: number | null
  checksum: { kind: 'sha256' | 'sha512'; hex: string } | null
  /** What else to know before saying yes. */
  hint?: string
}

export interface Package {
  source: Source
  id: string
  name: string
  publisher: string
  version: string
  description: string
}

export interface PackageFiles {
  package: Package
  files: Offer[]
}

export type LookupService = 'virustotal' | 'malwarebazaar'

export interface LookupAnswer {
  known: boolean
  bad: boolean
  message: string
}

export interface ToolReport {
  tool: string
  status: 'ok' | 'not_installed' | 'timeout' | 'failed' | 'skipped'
  program: string | null
  version: string | null
  message: string
  data: any
  stderr_tail: string
  elapsed_ms: number
}

export interface Section {
  name: string
  virtual_address: number
  virtual_size: number
  file_offset: number
  file_size: number
  entropy: number
  permissions: string
}

export interface Structure {
  kind: string
  arch: string | null
  is_library: boolean
  entry_point: number
  image_base: number | null
  timestamp_utc: string | null
  sections: Section[]
  libraries: string[]
  imports: { total: number; groups: Record<string, string[]> }
  exports: { total: number; names: string[] }
  resources: { total: number; by_type: Record<string, number> }
  version_info: Record<string, string>
  overlay: { offset: number; size: number; entropy: number } | null
  authenticode: boolean | null
  warnings: string[]
}

export interface FoundString {
  offset: number
  encoding: string
  kind: string
  length: number
  text: string
}

export interface YaraMatch {
  rule: string
  file: string
  tags: string[]
  meta: Record<string, unknown>
  hits: { pattern: string; offset: number; length: number }[]
}

export interface Apk {
  package: string | null
  version_name: string | null
  permissions: string[]
  activities: string[]
  services: string[]
  receivers: string[]
  dex_count: number
  native_libs: string[]
}

export interface Report {
  file: { name: string; size: number; analyzed_bytes: number; truncated: boolean; entropy: number }
  identity: {
    format: string
    description: string
    arch: string | null
    is_dotnet: boolean
    is_electron: boolean
    is_pyinstaller: boolean
    installer: string | null
    /** The packer that Basira undid, such as UPX. */
    opened?: string
    /** The tool that locked the code, when Basira can't undo it. */
    locked?: string
    built_with?: string[]
  }
  /** Missing in reports made before Basira asked Windows. */
  signature?: {
    trust: 'valid' | 'changed' | 'withdrawn' | 'untrusted' | 'missing'
    signer: string | null
    from_catalog: boolean
  } | null
  hashes: { md5: string; sha1: string; sha256: string; tlsh: string | null }
  structure: Structure | null
  strings: { found: number; capped: boolean; counts: Record<string, number>; items: FoundString[] }
  yara: {
    status: 'ok' | 'no_rules' | 'timeout' | 'failed'
    error: string | null
    rules_loaded: number
    skipped: { file: string; error: string }[]
    matches: YaraMatch[]
  }
  apk: Apk | null
  tools: ToolReport[]
  score: { value: number; level: Level; reasons: { id: string; points: number; text: string }[] }
  notes: string[]
}

export interface Program {
  path: string
  size: number
  description: string
  sha256: string
  score: number
  level: Level
  reason: string | null
  packed: boolean
  signed: boolean | null
  trusted?: boolean | null
  company: string | null
  product: string | null
}

export interface FolderReport {
  path: string
  name: string
  files: number
  bytes: number
  runtimes: { name: string; why: string }[]
  kinds: { name: string; files: number; bytes: number }[]
  programs: Program[]
  logic: { path: string; points: number; reasons: string[] }[]
  tools: ToolReport[]
  notes: string[]
  project?: Project | null
}

/** What an app's source code says about it. */
export interface Project {
  name: string | null
  languages: { name: string; files: number; lines: number }[]
  license: string | null
  starts: { path: string; why: string }[]
  commands: { text: string; place: string }[]
  test_files: number
  outline: { path: string; lines: number; about: string | null; names: string[] }[]
}

export interface Details {
  case: Case
  report: Report | null
  folder: FolderReport | null
}

export type Certainty = 'seen' | 'guessed'

export interface Evidence {
  kind: string
  what: string
  place: string
  strong: boolean
}

export interface Study {
  about?: { name: string }[]
  topics?: { word: string; count: number }[]
  features: {
    id: string
    name: string
    about: string
    build: string
    check?: string
    certainty: Certainty
    evidence: Evidence[]
  }[]
}

export interface FeatureList {
  own: string | null
  features: { id: string; name: string }[]
}

export interface Hit {
  kind: string
  text: string
  place: string
}

export interface Facts {
  name: string
  description: string
  size: number
  files: number
  signing: string
  score: number
  level: Level
}

export interface LibraryPair {
  name: string
  a: string
  b: string
}

export interface Split<T> {
  both: T[]
  only_a: T[]
  only_b: T[]
}

export interface Comparison {
  a: Facts
  b: Facts
  stack: Split<string>
  libraries: Split<LibraryPair>
  features: { id: string; name: string; a: Certainty | null; b: Certainty | null }[]
}

export interface Config {
  deep: boolean
  rule_folders: string[]
  theme: 'system' | 'light' | 'dark'
  timeouts: { normal_seconds: number; deep_seconds: number }
  tools: Record<string, string | null>
  helper: { enabled: boolean; url: string; ollama_url: string; model: string }
  network: { allow_http: boolean; ask_over_mb: number } & Record<LookupService, { enabled: boolean; key: string }>
}

export interface InstalledApp {
  name: string
  version: string | null
  publisher: string | null
  folder: string
}

export type Example = 'program' | 'project' | 'versions'

export interface Texts {
  prompt: string
  helper: string
  /** The prompt as small messages, to be sent one after another. */
  steps: { title: string; text: string }[]
}

export const api = {
  version: () => invoke<string>('app_version'),
  cases: () => invoke<Case[]>('list_cases'),
  details: (id: string) => invoke<Details>('get_case', { id }),
  add: (paths: string[]) => invoke<{ cases: Case[]; problems: string[] }>('add_paths', { paths }),
  /** Writes a ready example and gives its paths. */
  example: (which: Example) => invoke<string[]>('example_paths', { which }),
  installed: () => invoke<InstalledApp[]>('installed_apps'),
  rescan: (id: string, deep: boolean) => invoke<Case>('rescan', { id, deep }),
  remove: (id: string) => invoke<void>('remove_case', { id }),
  settings: () => invoke<{ path: string | null; config: Config }>('get_settings'),
  saveSettings: (config: Config) => invoke<void>('save_settings', { config }),
  tools: () => invoke<ToolReport[]>('tool_status'),
  lookAtLink: (link: string) => invoke<Offer>('look_at_link', { link }),
  searchName: (source: Source, name: string) => invoke<Package[]>('search_name', { source, name }),
  listFiles: (chosen: Package) => invoke<PackageFiles>('list_files', { package: chosen }),
  download: (offer: Offer) => invoke<Case>('download', { offer }),
  stopDownload: () => invoke<void>('stop_download'),
  lookUp: (id: string, service: LookupService) => invoke<LookupAnswer>('look_up', { id, service }),
  study: (id: string) => invoke<Study>('get_study', { id }),
  search: (id: string, text: string) => invoke<Hit[]>('search_case', { id, text }),
  features: () => invoke<FeatureList>('feature_list'),
  copyFeatures: () => invoke<string>('copy_feature_list'),
  /** `what` is a feature's id or any text. */
  askRea: (id: string, what: string) => invoke<ToolReport>('ask_rea', { id, what }),
  compare: (a: string, b: string) => invoke<Comparison>('compare_cases', { a, b }),
  compareWithRea: (a: string, b: string) => invoke<ToolReport>('compare_with_rea', { a, b }),
  /** `purpose` is what the user wrote about the app. */
  saveReport: (id: string, purpose: string, into: string) =>
    invoke<string>('save_report', { id, purpose, into }),
  saveComparison: (a: string, b: string, into: string) => invoke<string>('save_comparison', { a, b, into }),
  sendToApp: (id: string, app: string) => invoke<string>('send_to_app', { id, app }),
  texts: (id: string, purpose: string) =>
    invoke<Texts>('get_texts', { id, purpose }),
  askHelper: (message: string) => invoke<string>('ask_helper', { message }),
}
