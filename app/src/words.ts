// Plain-English names and explanations.
import type { Certainty, Level, LookupService, Report, Source } from './api'

export const levels: Record<Level, { name: string; text: string }> = {
  low: { name: 'Low risk', text: 'Basira found little that looks dangerous. That is not proof that it is safe.' },
  medium: { name: 'Medium risk', text: 'Some things here deserve a closer look before you trust it.' },
  high: { name: 'High risk', text: 'Several things here are typical of dangerous files. Do not run it.' },
}

export const sources: Record<Source, { name: string; example: string; text: string }> = {
  winget: {
    name: 'Windows apps (winget)',
    example: 'obsidian',
    text: "Microsoft's list of Windows apps. winget may first refresh its own list, about 5 MB.",
  },
  npm: { name: 'JavaScript (npm)', example: 'left-pad', text: 'Packages for JavaScript.' },
  pypi: {
    name: 'Python (PyPI)',
    example: 'requests',
    text: 'Packages for Python. PyPI has no search, so type the exact name.',
  },
  crates: { name: 'Rust (crates.io)', example: 'serde', text: 'Packages for Rust.' },
  nuget: { name: '.NET (NuGet)', example: 'newtonsoft.json', text: 'Packages for .NET.' },
  github: {
    name: 'GitHub projects',
    example: 'owner/repo',
    text: "A public project's source code, and the files it offers for download.",
  },
}

export const lookups: Record<LookupService, { name: string; text: string }> = {
  virustotal: { name: 'VirusTotal', text: 'shows what about 70 virus scanners say about a file.' },
  malwarebazaar: { name: 'MalwareBazaar', text: 'is a public list of known malware files.' },
}

export const importGroups: Record<string, { name: string; text: string }> = {
  network: { name: 'Network', text: 'It can talk to other computers or the internet.' },
  file: { name: 'Files', text: 'It can read, write or search files.' },
  registry: { name: 'Registry', text: 'It can read or change Windows settings stored in the registry.' },
  process_injection: {
    name: 'Other programs',
    text: 'It can start, inspect or change other programs. Installers and debuggers do this, and so does malware.',
  },
  crypto: { name: 'Encryption', text: 'It can encrypt, decrypt or make hashes.' },
  anti_debug: {
    name: 'Debugger checks',
    text: 'It can notice when someone is studying it. Many normal programs include this too.',
  },
  other: { name: 'Everything else', text: 'Ordinary functions, such as windows, text and memory.' },
}

export const stringKinds: Record<string, { name: string; text: string }> = {
  command: { name: 'Commands', text: 'Text that looks like a command the program could run.' },
  url: { name: 'Links', text: 'Web addresses the program may open or contact.' },
  ip: { name: 'IP addresses', text: 'Numeric addresses of computers. Version numbers can look the same.' },
  email: { name: 'Emails', text: 'Email addresses, often from a certificate or a licence.' },
  registry_key: { name: 'Registry keys', text: 'Places in the Windows registry it may read or change.' },
  domain: { name: 'Domains', text: 'Names of websites or servers.' },
  crypto_word: { name: 'Encryption words', text: 'Words such as AES or RSA, a hint that it uses encryption.' },
  file_path: { name: 'File paths', text: 'Files and folders it may use, or where its author built it.' },
  other: { name: 'Other text', text: 'Everything that fits no other group.' },
}

/** ATT&CK's tactics: what an action is for, seen from an attacker's side. */
export const tactics: Record<string, string> = {
  Reconnaissance: 'Collects information about a target from outside.',
  'Resource Development': 'Prepares tools or accounts for later use.',
  'Initial Access': 'Ways to get into a computer.',
  Execution: 'Ways to run code or commands.',
  Persistence: 'Ways to start again by itself after a restart.',
  'Privilege Escalation': 'Ways to get more rights on the computer.',
  'Defense Evasion': 'Ways to stay unnoticed or hide what it does.',
  'Credential Access': 'Ways to get passwords or login data.',
  Discovery: 'Looks around the computer, for example at files, users or settings.',
  'Lateral Movement': 'Ways to reach other computers in the network.',
  Collection: 'Gathers data, such as files, keys pressed or screenshots.',
  'Command and Control': 'Ways to receive orders from another computer.',
  Exfiltration: 'Ways to send data out.',
  Impact: 'Changes, blocks or destroys data.',
}

const toolNames: Record<string, string> = {
  die: 'Detect It Easy',
  capa: 'capa',
  floss: 'FLOSS',
  rea: 'REA',
  rea_analyze: 'REA deep analysis',
  rea_desktop: 'REA app overview',
  rea_managed: 'REA on the .NET parts',
  '7zip': '7-Zip',
  kuna: 'Kuna',
  rea_compare: 'REA comparison',
  rea_trace: 'REA feature search',
}
export const toolName = (tool: string) => toolNames[tool] ?? tool

export const toolPurpose: Record<string, string> = {
  die: 'Names the compiler, packer or installer a file was made with.',
  capa: 'Lists what a program is able to do.',
  floss: 'Finds text that a program hides. Only in deep mode.',
  rea: 'Reads code and app folders in depth.',
  kuna: 'Turns machine code back into readable code. Only in deep mode.',
}

/** What Windows says about a signature. */
export const trust: Record<NonNullable<Report['signature']>['trust'], string> = {
  valid: 'Windows confirms who signed this file, and that nobody changed it since.',
  changed: 'Someone changed this file after it was signed. Treat it with care.',
  withdrawn: 'The certificate behind this signature was withdrawn. Treat it with care.',
  untrusted: "It carries a signature, but Windows doesn't trust the one who made it.",
  missing: 'It carries no digital signature. That is common for free software.',
}

export const toolStatus: Record<string, string> = {
  ok: 'Works',
  not_installed: 'Not installed',
  skipped: 'Left out',
  timeout: 'Too slow',
  failed: 'Failed',
}

export const sureness: Record<Certainty, string> = { seen: 'Seen', guessed: 'Guessed' }

/** Where a clue for a feature was found. */
export const clueKinds: Record<string, string> = {
  library: 'Library',
  import: 'Windows function',
  code: 'Code',
  dotnet: '.NET name',
  capa: 'Found by capa',
  permission: 'Android permission',
  file: 'File',
  resource: 'Built-in resource',
  text: 'Text',
}

/** Above this, data looks compressed or encrypted. The engine uses the same limit. */
export const PACKED = 7.2

export function entropyText(value: number): string {
  if (value > PACKED) return 'Looks compressed or encrypted'
  if (value > 6) return 'Normal for program code'
  if (value > 1) return 'Normal for plain data'
  return 'Almost empty'
}

export function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} bytes`
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`
}

export const hex = (n: number) => `0x${n.toString(16).toUpperCase()}`

export const count = (n: number, word: string) =>
  `${n.toLocaleString('en')} ${n === 1 ? word : word.endsWith('y') ? `${word.slice(0, -1)}ies` : `${word}s`}`

/** Text from a file may hold invisible characters that reorder the text around them. */
export const clean = (text: string) =>
  text.replace(/[\u0000-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '·')

/** The same for text with several lines. */
export const cleanLines = (text: string) =>
  text
    .split('\n')
    .map((line) => clean(line))
    .join('\n')
