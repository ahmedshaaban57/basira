// The Node package. It turns the JSON text of the native half into objects.
'use strict'

const native = require('./native.js')

/** Studies one file and resolves to the report. The file is never run. */
async function analyzeFile(path, options = {}) {
  return JSON.parse(await native.analyzeFileJson(path, JSON.stringify(options)))
}

/** Describes how an app is built: a file, or the folder of an installed app. */
async function blueprint(path, options = {}) {
  return JSON.parse(await native.blueprintJson(path, JSON.stringify(options)))
}

/** Puts two files or folders side by side. */
async function compare(a, b, options = {}) {
  return JSON.parse(await native.compareJson(a, b, JSON.stringify(options)))
}

/** Lists the outside tools and whether each one is installed. */
async function toolStatus(options = {}) {
  return JSON.parse(await native.toolStatusJson(JSON.stringify(options)))
}

module.exports = { analyzeFile, blueprint, compare, toolStatus, version: native.version }
