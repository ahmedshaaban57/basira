// Tests of the screen with prepared answers, without the Rust side.
import { emit } from '@tauri-apps/api/event'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, test } from 'vitest'
import type { Case, Details, Offer, Report } from './api'
import { App } from './App'

const id = 'a'.repeat(64)
const file: Case = {
  id,
  kind: 'file',
  name: 'tool.exe',
  source: 'C:\\tool.exe',
  size: 2048,
  added: 1,
  status: 'done',
  step: null,
  deep: false,
  description: 'Windows 64-bit program (x64)',
  score: 30,
  level: 'medium',
  error: null,
  revision: 1,
}
const report: Report = {
  file: { name: 'tool.exe', size: 2048, analyzed_bytes: 2048, truncated: false, entropy: 6 },
  identity: {
    format: 'pe32_plus',
    description: 'Windows 64-bit program (x64)',
    arch: 'x64',
    is_dotnet: false,
    is_electron: false,
    is_pyinstaller: false,
    installer: null,
    built_with: ['Rust'],
  },
  signature: { trust: 'untrusted', signer: 'Someone', from_catalog: false },
  hashes: { md5: 'm', sha1: 's', sha256: id, tlsh: null },
  structure: {
    kind: 'pe',
    arch: 'x64',
    is_library: false,
    entry_point: 4096,
    image_base: 0x140000000,
    timestamp_utc: null,
    sections: [
      {
        name: '.text',
        virtual_address: 4096,
        virtual_size: 512,
        file_offset: 1024,
        file_size: 512,
        entropy: 7.9,
        permissions: 'r-x',
      },
    ],
    libraries: ['KERNEL32.dll'],
    imports: { total: 1, groups: { network: ['WS2_32.dll!connect'] } },
    exports: { total: 0, names: [] },
    resources: { total: 0, by_type: {} },
    version_info: {},
    overlay: null,
    authenticode: false,
    warnings: [],
  },
  strings: {
    found: 2,
    capped: false,
    counts: { url: 1, other: 1 },
    items: [
      { offset: 16, encoding: 'ascii', kind: 'url', length: 18, text: 'http://example.com' },
      { offset: 64, encoding: 'ascii', kind: 'other', length: 6, text: 'hel\u202elo' },
    ],
  },
  yara: { status: 'ok', error: null, rules_loaded: 9, skipped: [], matches: [] },
  apk: null,
  tools: [
    {
      tool: 'capa',
      status: 'ok',
      program: null,
      version: '10',
      message: 'Found 1 capability.',
      data: {
        capabilities: [
          { name: 'read a key', attack: [{ id: 'T1012', group: 'Discovery', name: 'Query Registry' }] },
        ],
      },
      stderr_tail: '',
      elapsed_ms: 1,
    },
    {
      tool: 'rea',
      status: 'not_installed',
      program: null,
      version: null,
      message: '',
      data: null,
      stderr_tail: '',
      elapsed_ms: 1,
    },
  ],
  score: { value: 30, level: 'medium', reasons: [{ id: 'x', points: 30, text: 'It looks odd.' }] },
  notes: [],
}
const folder: Case = { ...file, id: `folder-${id}`, kind: 'folder', name: 'Notes', level: 'low', score: 3 }

let calls: { cmd: string; args: any }[]
let cases: Case[]
let config: any
let picked: string | string[]
let offer: Offer

beforeEach(() => {
  calls = []
  cases = [file, folder]
  picked = ['C:\\new.exe']
  offer = { url: 'https://x.y/a.exe', host: 'x.y', name: 'a.exe', size: 3 * 1024 * 1024, checksum: null }
  config = {
    deep: false,
    rule_folders: ['C:\\rules'],
    theme: 'system',
    timeouts: { normal_seconds: 120, deep_seconds: 900 },
    tools: {},
    network: {
      allow_http: false,
      ask_over_mb: 50,
      virustotal: { enabled: false, key: '' },
      malwarebazaar: { enabled: false, key: '' },
    },
    helper: { enabled: false, url: '', ollama_url: 'http://127.0.0.1:11434', model: 'm' },
  }
  mockWindows('main')
  mockIPC(
    (cmd, args: any) => {
      calls.push({ cmd, args })
      switch (cmd) {
        case 'installed_apps':
          return [
            { name: 'Bee', version: '2.0', publisher: 'Hive', folder: 'C:\\Bee' },
            { name: 'Paint', version: null, publisher: null, folder: 'C:\\Paint' },
          ]
        case 'app_version':
          return '0.1.0'
        case 'list_cases':
          return cases
        case 'get_case': {
          const found = cases.find((c) => c.id === args.id)!
          const details: Details = {
            case: found,
            report: found.kind === 'file' ? report : null,
            folder:
              found.kind === 'folder'
                ? {
                    path: 'C:\\Notes',
                    name: 'Notes',
                    files: 3,
                    bytes: 3000,
                    runtimes: [{ name: 'Electron', why: 'It contains resources/app.asar.' }],
                    kinds: [{ name: 'Programs', files: 3, bytes: 3000 }],
                    programs: [],
                    logic: [{ path: 'resources/app.asar', points: 100, reasons: ['Its code is here.'] }],
                    tools: [],
                    notes: [],
                    project: {
                      name: 'notes',
                      languages: [{ name: 'Rust', files: 2, lines: 90 }],
                      license: null,
                      starts: [{ path: 'src/main.rs', why: 'It has the main function.' }],
                      commands: [],
                      test_files: 0,
                      outline: [{ path: 'src/sync.rs', lines: 60, about: 'Keeps two copies equal.', names: [] }],
                    },
                  }
                : null,
          }
          return details
        }
        case 'plugin:dialog|open':
          return picked
        case 'add_paths':
          if (args.paths.length === 2) return { cases: [file, folder], problems: [] }
          return { cases: [file], problems: ['C:\\b.exe is larger than 2 GB.'] }
        case 'rescan':
          return { ...file, status: 'queued', deep: args.deep }
        case 'get_settings':
          return { path: 'C:\\basira.toml', config }
        case 'look_at_link':
          if (args.link.startsWith('http:')) throw 'This link uses http.'
          return offer
        case 'search_name':
          return [{ source: args.source, id: 'A.B', name: 'Bee', publisher: 'A', version: '1', description: '' }]
        case 'list_files':
          return { package: args.package, files: [offer, { ...offer, url: 'https://x.y/b', name: 'b.zip' }] }
        case 'download':
          return { ...file, origin: { url: offer.url, final_url: offer.url, checksum: 'mismatch' } }
        case 'look_up':
          return { known: true, bad: false, message: 'None of 60 scanners calls it dangerous.' }
        case 'get_study':
          if (args.id === folder.id) throw 'This folder is no longer there.'
          return {
            features: [
              {
                id: 'auto_update',
                name: 'Auto-update',
                about: 'It updates itself.',
                build: 'Velopack',
                certainty: 'seen',
                evidence: [{ kind: 'code', what: 'autoUpdater', place: 'main.js', strong: true }],
              },
            ],
          }
        case 'feature_list':
          return {
            own: null,
            features: [
              { id: 'auto_update', name: 'Auto-update' },
              { id: 'tray_icon', name: 'Tray icon' },
            ],
          }
        case 'search_case':
          return [{ kind: 'text', text: `found ${args.text}`, place: 'main.js' }]
        case 'ask_rea':
          return {
            ...report.tools[1],
            tool: 'rea_trace',
            status: 'ok',
            message: 'REA found 1 place.',
            data: { places: [
                { kind: 'channel', name: 'check-update', place: 'main.js', line: 7, direct: true },
                { kind: 'module', name: '841', place: null, line: null, direct: false },
              ] },
          }
        case 'copy_feature_list':
          return 'C:\\features.toml'
        case 'compare_cases': {
          const facts = { name: 'tool.exe', description: '', size: 1, files: 1, signing: '', score: 3, level: 'low' }
          return {
            a: facts,
            b: { ...facts, name: 'Notes' },
            stack: { both: [], only_a: ['.NET'], only_b: ['Electron'] },
            libraries: { both: [{ name: 'ws', a: '8.1', b: '7.0' }], only_a: [], only_b: [] },
            features: [{ id: 'x', name: 'Tray icon', a: 'guessed', b: null }],
          }
        }
        case 'save_report':
        case 'save_comparison':
          return `${args.into}\\x - Basira`
        case 'send_to_app':
          return 'C:\\outbox\\x.json'
        case 'get_texts':
          return {
            prompt: 'Help me build\nmy own app.',
            helper: 'What is this?',
            steps: [
              { title: 'Explain and plan', text: 'Help me build' },
              { title: 'Write the tests', text: 'Write automatic tests' },
            ],
          }
        case 'example_paths':
          if (args.which === 'program') throw 'This computer has no Notepad in its Windows folder.'
          return ['C:\\Pocket Notes 1', 'C:\\Pocket Notes 2']
        case 'ask_helper':
          return `You asked: ${args.message}`
        case 'tool_status':
          return []
        case 'save_settings':
          if (args.config.rule_folders.includes('C:\\gone')) throw 'There is no folder C:\\gone.'
      }
    },
    { shouldMockEvents: true },
  )
})
afterEach(async () => {
  cleanup()
  // The screen stops listening a moment after it is gone.
  await new Promise((done) => setTimeout(done))
  clearMocks()
  delete document.documentElement.dataset.theme
})

const openCase = async (name: RegExp) => {
  render(<App />)
  const list = await screen.findByRole('list', { name: 'Cases' })
  fireEvent.click(within(list).getByRole('button', { name }))
}
const tab = (name: string) => fireEvent.click(screen.getByRole('tab', { name }))

test('a file case shows its score, reasons and every tab', async () => {
  await openCase(/^tool\.exe/)
  expect(await screen.findByText('It looks odd.')).toBeTruthy()
  tab('Structure')
  expect(screen.getByText('Looks compressed or encrypted')).toBeTruthy()
  expect(screen.getByText(/It can talk to other computers/)).toBeTruthy()
  tab('Rules & capabilities')
  expect(screen.getByText('0 rules matched out of 9.')).toBeTruthy()
  expect(screen.getByText(/Looks around the computer/)).toBeTruthy()
  tab('Code')
  expect(screen.getByText('npm.cmd i -g rea-agents')).toBeTruthy()
  for (const name of ['Made with', 'Feature finder', 'Compare', 'Report']) tab(name)
})

test('strings can be searched and filtered, and hidden characters are shown', async () => {
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  tab('Strings')
  expect(screen.getByText('hel·lo')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Search the text'), { target: { value: 'EXAMPLE' } })
  expect(await screen.findByText('1 result')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Kind of text'), { target: { value: 'other' } })
  expect(await screen.findByText('0 results')).toBeTruthy()
})

test('a folder case shows the folder map', async () => {
  await openCase(/^Notes/)
  expect(await screen.findByText('resources/app.asar')).toBeTruthy()
  expect(screen.getByText('Electron')).toBeTruthy()
})

test('adding files opens the first one and lists what went wrong', async () => {
  cases = []
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Browse files' }))
  expect(await screen.findByText('C:\\b.exe is larger than 2 GB.')).toBeTruthy()
  expect(screen.getByRole('heading', { name: 'tool.exe' })).toBeTruthy()
  expect(calls.find((c) => c.cmd === 'add_paths')?.args.paths).toEqual(picked)
})

test('live steps from the Rust side show up', async () => {
  await openCase(/^tool\.exe/)
  fireEvent.click(screen.getByRole('button', { name: 'Deep scan' }))
  expect(await screen.findByText('Waiting for the scan before it')).toBeTruthy()
  expect(calls.find((c) => c.cmd === 'rescan')?.args).toEqual({ id, deep: true })
  await act(() => emit('case', { ...file, status: 'running', step: 'First look' }))
  expect((await screen.findByRole('status')).textContent).toBe('First look')
})

test('removing a case asks first', async () => {
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Remove tool.exe' }))
  expect(calls.some((c) => c.cmd === 'remove_case')).toBe(false)
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Remove' })))
  expect(calls.find((c) => c.cmd === 'remove_case')?.args.id).toBe(id)
  expect(screen.queryByRole('button', { name: 'Remove tool.exe' })).toBeNull()
})

const asked = (cmd: string) => calls.filter((c) => c.cmd === cmd)

test('a link shows its size first, and a wrong checksum gives a warning', async () => {
  cases = []
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Paste a link' }))
  const box = screen.getByLabelText('Link to a file or a GitHub project')
  fireEvent.change(box, { target: { value: 'http://x.y/a.exe' } })
  fireEvent.click(screen.getByRole('button', { name: 'Check the link' }))
  expect(await screen.findByText('This link uses http.')).toBeTruthy()
  fireEvent.change(box, { target: { value: offer.url } })
  fireEvent.click(screen.getByRole('button', { name: 'Check the link' }))
  const button = await screen.findByRole('button', { name: 'Download 3.0 MB' })
  expect(asked('download')).toEqual([])
  fireEvent.click(button)
  expect(await screen.findByText(/not the one the site promised/)).toBeTruthy()
  expect(asked('download')[0].args.offer).toEqual(offer)
})

test('large and unknown sizes need a second yes', async () => {
  for (const size of [60 * 1024 * 1024, null]) {
    offer.size = size
    render(<App />)
    fireEvent.click(await screen.findByRole('button', { name: 'Paste a link' }))
    fireEvent.change(screen.getByLabelText('Link to a file or a GitHub project'), { target: { value: offer.url } })
    fireEvent.click(screen.getByRole('button', { name: 'Check the link' }))
    const button = await screen.findByRole<HTMLButtonElement>('button', { name: /^Download/ })
    expect(button.disabled).toBe(true)
    fireEvent.click(screen.getByRole('checkbox'))
    expect(button.disabled).toBe(false)
    cleanup()
  }
  expect(asked('download')).toEqual([])
})

test('a GitHub link says what is known before the download', async () => {
  const hint = "GitHub can't tell the size before."
  const { size: known, hint: old } = offer
  Object.assign(offer, { size: null, hint })
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Paste a link' }))
  fireEvent.change(screen.getByLabelText('Link to a file or a GitHub project'), {
    target: { value: 'https://github.com/a/b' },
  })
  fireEvent.click(screen.getByRole('button', { name: 'Check the link' }))
  expect(await screen.findByText(hint)).toBeTruthy()
  // An unknown size always needs a second yes.
  expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Download' }).disabled).toBe(true)
  expect(asked('download')).toEqual([])
  Object.assign(offer, { size: known, hint: old })
})

test('an installed app can be picked by its name', async () => {
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Installed apps' }))
  await screen.findByRole('button', { name: /^Paint/ })
  fireEvent.change(screen.getByLabelText('Find an installed app'), { target: { value: 'hive' } })
  expect(screen.queryByRole('button', { name: /^Paint/ })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: /^Bee/ }))
  await waitFor(() => expect(asked('add_paths')[0].args).toEqual({ paths: ['C:\\Bee'] }))
  expect(screen.queryByLabelText('Find an installed app')).toBeNull()
})

test('a name leads to a list, then to its files', async () => {
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Type a name' }))
  expect(screen.getByText(/drop the APK file instead/)).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Where to look'), { target: { value: 'github' } })
  fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'a/b' } })
  fireEvent.click(screen.getByRole('button', { name: 'Search' }))
  fireEvent.click(await screen.findByRole('button', { name: 'Choose Bee' }))
  fireEvent.change(await screen.findByLabelText('File'), { target: { value: 'https://x.y/b' } })
  expect(await screen.findByRole('button', { name: 'Download 3.0 MB' })).toBeTruthy()
  expect(asked('search_name')[0].args).toEqual({ source: 'github', name: 'a/b' })
  expect(asked('download')).toEqual([])
})

test('lookups are off by default and only run on a press', async () => {
  await openCase(/^tool\.exe/)
  expect(await screen.findByText(/are switched off/)).toBeTruthy()
  cleanup()
  config.network.virustotal = { enabled: true, key: 'k' }
  await openCase(/^tool\.exe/)
  const button = await screen.findByRole('button', { name: 'Ask VirusTotal' })
  expect(screen.getByText('Sent: SHA-256 only')).toBeTruthy()
  expect(asked('look_up')).toEqual([])
  fireEvent.click(button)
  expect(await screen.findByText(/None of 60 scanners/)).toBeTruthy()
  expect(asked('look_up')[0].args).toEqual({ id, service: 'virustotal' })
})

test('the feature finder shows clues, searches and asks REA', async () => {
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  tab('Feature finder')
  expect(await screen.findByText('Auto-update')).toBeTruthy()
  expect(screen.getByText('autoUpdater')).toBeTruthy()
  expect(screen.getByText('Tray icon.')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('Search inside the app'), { target: { value: 'tray' } })
  fireEvent.click(screen.getByRole('button', { name: 'Search' }))
  expect(await screen.findByText('found tray')).toBeTruthy()
  expect(asked('ask_rea')).toEqual([])
  fireEvent.click(screen.getByText('Ask REA where it is'))
  // The answer is still there after a look at another tab.
  tab('Overview')
  tab('Feature finder')
  expect(await screen.findByRole('heading', { name: /From REA: Auto-update/ })).toBeTruthy()
  expect(screen.getByText('check-update')).toBeTruthy()
  expect(screen.getByText('1 more part of the code connected to them')).toBeTruthy()
  expect(asked('ask_rea')[0].args).toEqual({ id, what: 'auto_update' })
  expect(asked('get_study').length).toBe(1)
  fireEvent.click(screen.getByRole('button', { name: 'Make my own copy' }))
  expect(await screen.findByText(/uses it from now on/)).toBeTruthy()
})

test('two cases stand side by side and can be saved', async () => {
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  tab('Compare')
  fireEvent.change(screen.getByLabelText(/^Compare tool\.exe with/), { target: { value: folder.id } })
  expect(await screen.findByText('No clue')).toBeTruthy()
  expect(screen.getByText('ws 8.1 and 7.0')).toBeTruthy()
  picked = 'C:\\out'
  fireEvent.click(screen.getByRole('button', { name: 'Save the comparison' }))
  expect(await screen.findByText('Saved in C:\\out\\x - Basira')).toBeTruthy()
  expect(asked('save_comparison')[0].args).toEqual({ a: id, b: folder.id, into: picked })
})

test('the report tab saves files, and the AI helper is asked only when switched on', async () => {
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  expect(screen.getByText(/Windows doesn't trust the one who made it.*Signed by: Someone/)).toBeTruthy()
  tab('Report')
  expect(await screen.findByText(/This is switched off/)).toBeTruthy()
  const purpose = screen.getByLabelText(/What is this app for/)
  fireEvent.change(purpose, { target: { value: 'It keeps notes' } })
  await act(async () => void fireEvent.blur(purpose))
  expect(asked('get_texts').at(-1)?.args.purpose).toBe('It keeps notes')
  picked = null as never
  fireEvent.click(screen.getByRole('button', { name: 'Save report and blueprint' }))
  await act(async () => {})
  expect(asked('save_report')).toEqual([])
  fireEvent.change(screen.getByLabelText(/Name of the app/), { target: { value: 'My app' } })
  fireEvent.click(screen.getByRole('button', { name: 'Send' }))
  expect(await screen.findByText(/outbox/, { selector: '[role=status]' })).toBeTruthy()
  expect(asked('send_to_app')[0].args.app).toBe('My app')
  cleanup()

  config.helper.enabled = true
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  tab('Report')
  const box = await screen.findByLabelText(/Exactly this text is sent to m, through Ollama/)
  fireEvent.change(box, { target: { value: 'Is it safe?' } })
  expect(asked('ask_helper')).toEqual([])
  fireEvent.click(screen.getByRole('button', { name: 'Ask' }))
  expect(await screen.findByText('You asked: Is it safe?')).toBeTruthy()
})

test('a problem while studying is explained, and unfinished scans wait', async () => {
  await openCase(/^Notes/)
  await screen.findByText('resources/app.asar')
  tab('Feature finder')
  expect(await screen.findByText('This folder is no longer there.')).toBeTruthy()
  await act(() => emit('case', { ...folder, status: 'running', step: 'First look' }))
  expect(screen.getByText(/opens when the scan is finished/)).toBeTruthy()
  tab('Report')
  expect(screen.queryByRole('button', { name: 'Send' })).toBeNull()
})

test('settings are saved, and mistakes are explained', async () => {
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Settings' }))
  fireEvent.change(await screen.findByLabelText('Colours'), { target: { value: 'dark' } })
  fireEvent.click(screen.getByRole('button', { name: 'Save' }))
  expect(await screen.findByText(/^Saved\./)).toBeTruthy()
  expect(document.documentElement.dataset.theme).toBe('dark')
  expect(calls.find((c) => c.cmd === 'save_settings')?.args.config.rule_folders).toEqual(['C:\\rules'])
  picked = 'C:\\gone'
  await act(async () => fireEvent.click(screen.getByRole('button', { name: 'Add a folder' })))
  fireEvent.click(screen.getByRole('button', { name: 'Save' }))
  expect(await screen.findByText(/There is no folder/)).toBeTruthy()
})

test('the first screen has examples, and the button brings it back', async () => {
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Try with Notepad' }))
  expect(await screen.findByText(/has no Notepad/)).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Try a comparison' }))
  // The comparison opens by itself.
  expect(await screen.findByText('ws 8.1 and 7.0')).toBeTruthy()
  expect(asked('compare_cases')).toEqual([{ cmd: 'compare_cases', args: { a: id, b: folder.id } }])
  expect(screen.getByRole('tab', { name: 'Compare' }).getAttribute('aria-selected')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name: 'Study something new' }))
  expect(screen.getByRole('button', { name: 'Try a small project' })).toBeTruthy()
})

test('the comparison of an example waits for the second scan', async () => {
  cases = [file, { ...folder, status: 'running' }]
  render(<App />)
  fireEvent.click(await screen.findByRole('button', { name: 'Try a comparison' }))
  await screen.findByRole('heading', { name: 'tool.exe' })
  await act(() => emit('case', { ...folder, status: 'running', step: 'First look', revision: 2 }))
  expect(await screen.findByText(/opens by itself/)).toBeTruthy()
  await act(() => emit('case', { ...folder, revision: 3 }))
  expect(await screen.findByText('ws 8.1 and 7.0')).toBeTruthy()
})

test('the steps for an AI are copied one by one', async () => {
  const copied: string[] = []
  let allowed = true
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: async (text: string) => (allowed ? void copied.push(text) : Promise.reject()) },
  })
  await openCase(/^tool\.exe/)
  await screen.findByText('It looks odd.')
  tab('Report')
  fireEvent.click(await screen.findByRole('button', { name: 'Copy step 2' }))
  expect(await screen.findByText('Copied')).toBeTruthy()
  fireEvent.click(screen.getByRole('button', { name: 'Copy the prompt' }))
  expect(await screen.findByText(/Paste it into your AI helper/)).toBeTruthy()
  expect(copied).toEqual(['Write automatic tests', 'Help me build\nmy own app.'])
  allowed = false
  fireEvent.click(screen.getByRole('button', { name: 'Copy step 1' }))
  expect(await screen.findByText(/select its text instead/)).toBeTruthy()
})
