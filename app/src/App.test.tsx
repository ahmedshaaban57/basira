import { emit } from '@tauri-apps/api/event'
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks'
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, test } from 'vitest'
import type { Case, Details, Report } from './api'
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
  },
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

beforeEach(() => {
  calls = []
  cases = [file, folder]
  picked = ['C:\\new.exe']
  config = {
    deep: false,
    rule_folders: ['C:\\rules'],
    theme: 'system',
    timeouts: { normal_seconds: 120, deep_seconds: 900 },
    tools: {},
  }
  mockWindows('main')
  mockIPC(
    (cmd, args: any) => {
      calls.push({ cmd, args })
      switch (cmd) {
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
                  }
                : null,
          }
          return details
        }
        case 'plugin:dialog|open':
          return picked
        case 'add_paths':
          return { cases: [file], problems: ['C:\\b.exe is larger than 2 GB.'] }
        case 'rescan':
          return { ...file, status: 'queued', deep: args.deep }
        case 'get_settings':
          return { path: 'C:\\basira.toml', config }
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
