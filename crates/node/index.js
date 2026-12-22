'use strict'

const native = require('./native.js')

/** Studies one file and resolves to the report. The file is never run. */
async function analyzeFile(path, options = {}) {
  return JSON.parse(await native.analyzeFileJson(path, JSON.stringify(options)))
}

/** Lists the outside tools and whether each one is installed. */
async function toolStatus(options = {}) {
  return JSON.parse(await native.toolStatusJson(JSON.stringify(options)))
}

module.exports = { analyzeFile, toolStatus, version: native.version }
