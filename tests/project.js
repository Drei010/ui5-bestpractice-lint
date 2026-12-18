const { mkdirSync, writeFileSync } = require('node:fs');
const { dirname, resolve } = require('node:path');
const { spawnSync } = require('node:child_process');

const cli = resolve(__dirname, '../bin/ui5-bestpractice-lint.cjs');

function project(info, files, env = {}) {
  const cwd = info.outputPath('example app');
  mkdirSync(cwd, { recursive: true });
  function write(name, text) {
    const path = resolve(cwd, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  }
  for (const [name, source] of Object.entries(files)) write(name, source);
  function run(...args) {
    const result = spawnSync(process.execPath, [cli, ...args], {
      cwd, encoding: 'utf8',
      env: { ...process.env, NO_COLOR: undefined, FORCE_COLOR: undefined, FORCE_HYPERLINK: undefined, ...env },
    });
    if (result.error) throw result.error;
    return result;
  }
  function json(...args) {
    const { status, stdout, stderr } = run('--format', 'json', ...args);
    if (stderr) throw new Error(stderr);
    return { status, ...JSON.parse(stdout) };
  }
  return { cwd, write, run, json };
}

module.exports = { project };
