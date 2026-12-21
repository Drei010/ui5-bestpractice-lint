#!/usr/bin/env node
'use strict';

const { existsSync, lstatSync, readFileSync, readdirSync } = require('node:fs');
const { basename, dirname, extname, join, relative, resolve, sep } = require('node:path');
const { pathToFileURL } = require('node:url');
const { parseArgs } = require('node:util');
const { name, version } = require('../package.json');
const defaultPolicy = `.${name}.json`;

const help = `Usage: ${name} [options] [file or directory ...]
       uilint [options] [file or directory ...]

Check SAPUI5 and OpenUI5 code. The default directory is the current directory.
Search by filename (main.controller.js) or folder name (controller).
Use a relative or absolute path to select one of several matches.

  --format text|json  Group findings by file (default) or print JSON
  --strict            Fail on warnings as well as errors
  --config path       Load JSON policy (default ${defaultPolicy} in the working directory)
  -h, --help          Show usage
  -v, --version       Show version

Exit codes: 0 passed, 1 lint failed, 2 invalid arguments or input error`;

const skipped = new Set([
  'node_modules', 'dist', 'build', 'target', 'coverage', 'resources', 'test-resources',
  'playwright-report', 'test-results', 'test-screenshots',
]);

function supported(file) {
  return ['manifest.json', 'index.html'].includes(file) || /^i18n(?:_.*)?\.properties$/.test(file)
    || /\.(?:css|view\.xml|fragment\.(?:xml|html|json)|[cm]?[jt]s|[jt]sx)$/.test(file);
}

function* walk(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const { name } = entry;
    if (name.startsWith('.') || entry.isSymbolicLink()) continue;
    const path = join(directory, name);
    if (entry.isDirectory()) {
      if (skipped.has(name)) continue;
      yield { path, name, kind: 'folder' };
      yield* walk(path);
    } else if (entry.isFile() && supported(name) && !/(?:\.min|-preload)\.js$|\.d\.[cm]?ts$/.test(name)) {
      yield { path, name, kind: 'file' };
    }
  }
}

function collect(inputs) {
  const files = new Set();
  const folders = new Set();
  const searches = new Map();
  for (const input of inputs) {
    const path = resolve(input);
    const stat = lstatSync(path, { throwIfNoEntry: false });
    if (stat?.isDirectory()) {
      folders.add(path);
    } else if (stat?.isFile() && supported(basename(path))) {
      files.add(path);
    } else if (basename(input) === input && (!stat || !extname(input))) {
      searches.set(input, { kind: extname(input) ? 'file' : 'folder', matches: [] });
    } else {
      throw new Error((stat ? 'Unsupported input: ' : 'Path not found: ') + input);
    }
  }

  // Resolve all bare names in one pass before reading any file contents.
  if (searches.size) {
    for (const entry of walk(process.cwd())) {
      const search = searches.get(entry.name);
      if (search?.kind === entry.kind) search.matches.push(entry.path);
    }
    for (const [name, { kind, matches }] of searches) {
      if (!matches.length) throw new Error(`No matching ${kind} found for "${name}".`);
      if (matches.length > 1) {
        const paths = matches.map(path => relative(process.cwd(), path).split(sep).join('/')).sort();
        throw new Error(`Multiple ${kind}s named "${name}". Specify a path:\n  ${paths.join('\n  ')}`);
      }
      if (kind === 'file') files.add(matches[0]);
      else folders.add(matches[0]);
    }
  }
  for (const directory of folders) {
    for (const entry of walk(directory)) {
      if (entry.kind === 'file') files.add(entry.path);
    }
  }
  return files;
}

function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      format: { type: 'string', default: 'text' },
      strict: { type: 'boolean' },
      config: { type: 'string' },
      help: { type: 'boolean', short: 'h' },
      version: { type: 'boolean', short: 'v' },
    },
  });
  if (values.help) return console.log(help);
  if (values.version) return console.log(version);
  if (!['text', 'json'].includes(values.format)) throw new Error('Use --format text or --format json.');

  const files = collect(positionals.length ? positionals : ['.']);
  if (!files.size) throw new Error('No supported files found. Pass a UI5 project, directory or file.');

  const { Project } = require('../pkg/engine.js');
  const policyFile = values.config ?? defaultPolicy;
  const config = values.config !== undefined || existsSync(policyFile) ? readFileSync(policyFile, 'utf8') : '{}';
  const projects = new Map();
  const findings = [];
  const utf8 = new TextDecoder('utf-8', { fatal: true });
  for (const path of [...files].sort()) {
    const file = relative(process.cwd(), path).split(sep).join('/');
    try {
      let root = dirname(path);
      while (basename(root) !== 'webapp' && !files.has(join(root, 'manifest.json')) && root !== dirname(root)) {
        root = dirname(root);
      }
      if (!projects.has(root)) projects.set(root, new Project(config));
      const source = utf8.decode(readFileSync(path));
      const location = basename(root) === 'webapp' ? relative(root, path).split(sep).join('/') : '';
      projects.get(root).lint(file, source, location);
    } catch (error) {
      throw new Error(file + ': ' + (error.message ?? error));
    }
  }
  for (const project of projects.values()) {
    for (const finding of JSON.parse(project.finish())) findings.push(finding);
  }
  findings.sort((a, b) => a.file < b.file ? -1 : a.file > b.file ? 1 : 0);

  const errors = findings.filter(f => f.severity === 'error').length;
  const warnings = findings.length - errors;
  if (values.format === 'json') {
    console.log(JSON.stringify({ filesChecked: files.size, errors, warnings, findings }, null, 2));
  } else {
    const { NO_COLOR, FORCE_COLOR, FORCE_HYPERLINK, TERM } = process.env;
    const terminal = process.stdout.isTTY && TERM !== 'dumb';
    const color = !NO_COLOR && (FORCE_COLOR === undefined ? terminal : FORCE_COLOR !== '0');
    const links = FORCE_HYPERLINK === undefined ? terminal : FORCE_HYPERLINK === '1';
    let lastFile;
    let target;
    for (const f of findings) {
      if (f.file !== lastFile) {
        if (lastFile) console.log();
        console.log(f.file + '\n');
        lastFile = f.file;
        if (links) target = 'vscode://file' + pathToFileURL(f.file).pathname;
      }
      const position = `${f.line}:${f.column}`;
      // OSC 8 keeps the absolute editor URL behind the visible line and column.
      const location = links ? `\x1b]8;;${target}:${position}\x1b\\${position}\x1b]8;;\x1b\\` : position;
      const status = `(${f.severity})`;
      const label = color ? `\x1b[${f.severity === 'error' ? 31 : 33}m${status}\x1b[39m` : status;
      console.log(`        ${location} ${label} ${f.rule}  ${f.message}`);
    }
    if (findings.length) console.log();
    const count = (n, noun) => `${n} ${noun}${n === 1 ? '' : 's'}`;
    console.log(`Checked ${count(files.size, 'file')}. ${count(errors, 'error')}, ${count(warnings, 'warning')}.`);
  }
  if (errors || (values.strict && warnings)) process.exitCode = 1;
}

try {
  main();
} catch (error) {
  console.error(name + ': ' + error.message);
  process.exitCode = 2;
}
