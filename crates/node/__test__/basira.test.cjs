// Tests of the Node package.
const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const basira = require('basira-core')

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'basira-node-'))
test.after(() => fs.rmSync(dir, { recursive: true }))
const write = (name, text) => {
  const file = path.join(dir, name)
  fs.writeFileSync(file, text)
  return file
}
const config = write('empty.toml', '')

test('the addon loads and reports its version', () => {
  assert.equal(basira.version(), require('../package.json').version)
})

test('analyzeFile resolves to a report', async () => {
  const report = await basira.analyzeFile(write('عينة.txt', 'http://example.com/page'), {
    tools: false,
    config,
  })
  assert.equal(report.schema_version, 'basira.report/1')
  assert.equal(report.file.name, 'عينة.txt')
  assert.equal(report.strings.counts.url, 1)
  assert.deepEqual(report.tools, [])
})

test('problems reject with a sentence', async () => {
  const missing = path.join(dir, 'missing.bin')
  await assert.rejects(basira.analyzeFile(missing, { tools: false, config }), /could not read/)
  await assert.rejects(basira.analyzeFile(config, { depe: true }), /unknown field `depe`/)
})

test('toolStatus lists every tool', async () => {
  // Named but missing, so no real program starts.
  const gone = "'Z:\\gone.exe'"
  const settings = ['diec_path', 'capa_path', 'floss_path', 'rea_path', 'kuna_path']
    .map((name) => `${name} = ${gone}`)
    .join('\n')
  const list = await basira.toolStatus({ config: write('gone.toml', `[tools]\n${settings}\n`) })
  assert.deepEqual(list.map((t) => t.tool), ['die', 'capa', 'floss', 'rea', 'kuna'])
  assert.ok(list.every((t) => t.status === 'not_installed'))
})

test('blueprint and compare work on a folder', async () => {
  const app = path.join(dir, 'app')
  fs.mkdirSync(app)
  fs.writeFileSync(path.join(app, 'main.js'), 'autoUpdater.checkForUpdates()')
  const options = { tools: false, config }
  const made = await basira.blueprint(app, { ...options, about: 'It keeps my notes' })
  assert.ok(made.features.some((f) => f.id === 'auto_update'))
  assert.match(made.prompt, /It keeps my notes/)
  assert.equal((await basira.compare(app, app, options)).schema_version, 'basira.compare/1')
  await assert.rejects(basira.blueprint(path.join(dir, 'gone'), options), /could not read/)
})
