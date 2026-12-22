export interface Options {
  /** Run the slow tools too (FLOSS, REA with Ghidra, Kuna). */
  deep?: boolean
  /** `false` skips every outside tool. Default: `true`. */
  tools?: boolean
  /** YARA rule folders, used instead of the ones in the settings file. */
  rules?: string[]
  /** Another settings file. */
  config?: string
}

export interface ToolReport {
  tool: string
  status: 'ok' | 'not_installed' | 'timeout' | 'failed'
  program: string | null
  version: string | null
  message: string
  data: any
  stderr_tail: string
  elapsed_ms: number
}

/** The main fields. `docs/report-schema.md` describes all of them. */
export interface Report {
  schema_version: 'basira.report/1'
  basira_version: string
  file: { name: string; path: string | null; size: number; [field: string]: any }
  identity: { format: string; description: string; [field: string]: any }
  hashes: { md5: string; sha1: string; sha256: string; tlsh: string | null }
  structure: Record<string, any> | null
  strings: Record<string, any>
  yara: Record<string, any>
  apk: Record<string, any> | null
  tools: ToolReport[]
  score: {
    value: number
    level: 'low' | 'medium' | 'high'
    reasons: { id: string; points: number; text: string }[]
  }
  notes: string[]
  elapsed_ms: number
}

/** Studies one file and resolves to the report. The file is never run. */
export function analyzeFile(path: string, options?: Options): Promise<Report>
/** Lists the outside tools and whether each one is installed. */
export function toolStatus(options?: Pick<Options, 'config'>): Promise<ToolReport[]>
/** Version of Basira. */
export function version(): string
