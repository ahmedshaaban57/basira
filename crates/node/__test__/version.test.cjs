const test = require('node:test')
const assert = require('node:assert/strict')
const basira = require('../index.js')

test('the addon loads and reports its version', () => {
  assert.equal(basira.version(), require('../package.json').version)
})
