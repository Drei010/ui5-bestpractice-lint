const { test, expect } = require('@playwright/test');
const { execFileSync } = require('node:child_process');
const { join } = require('node:path');
const { pathToFileURL } = require('node:url');
const { symlinkSync, readFileSync } = require('node:fs');
const { project } = require('./project');
const { name, version } = require('../package.json');

test('reports synchronous loading, module definitions and global APIs with positions', ({}, info) => {
  const app = project(info, {
    'Main.controller.js': `sap.ui.define("demo/Main", [], function () {
  jQuery.sap.require("sap.m.Button");
  jQuery.sap.log.error("oops");
  sap.ui.getCore().byId("save");
  sap.ui.xmlfragment("demo.Edit", this);
  sap.m.MessageToast.show("Saved");
  return new sap.m.Button();
});
if (ready) sap.ui.define([], () => null);`,
    'View.ts': 'const s: string = "🚀";\r\n  sap.ui["requireSync"]("sap/m/Button");',
  });
  const result = app.json();
  expect(result).toMatchObject({ status: 1, errors: 5, warnings: 8, filesChecked: 2 });
  expect(result.findings.map(f => [f.line, f.column, f.rule])).toEqual([
    [1, 15, 'anonymous-define'],
    [2, 3, 'no-sync-require'],
    [3, 3, 'no-jquery-sap'],
    [4, 3, 'no-get-core'],
    [5, 3, 'no-legacy-factory'],
    [6, 3, 'no-global-call'],
    [6, 27, 'i18n-text'],
    [7, 14, 'no-global-constructor'],
    [9, 5, 'undeclared-variable'],
    [9, 12, 'single-define'],
    [9, 12, 'top-level-define'],
    [1, 7, 'unused-binding'],
    [2, 3, 'no-sync-require'],
  ]);
  expect(result.findings[7].message).toContain('sap/m/Button');
  expect(result.findings.at(-1).file).toBe('View.ts');
});

test('handles backtick module names and Unicode in JSON error locations', ({}, info) => {
  const app = project(info, {
    'A.js': 'sap.ui.define(`demo/Main`, [], () => ({}));',
    'manifest.json': '{"sap.app":{"id":"猫"},"sap.ui5": }',
  });
  const { findings } = app.json();
  expect(findings).toMatchObject([
    { rule: 'anonymous-define', column: 15 },
    { rule: 'syntax', line: 1, column: 34, message: 'expected value' },
  ]);
});

test('ignores comments, strings, local bindings and valid async code', ({}, info) => {
  const app = project(info, {
    'Main.controller.js': `// sap.ui.requireSync('bad')
      sap.ui.define(["sap/m/Button"], function (Button) {
        "use strict";
        const sExample = "new sap.m.Button()";
        void sExample;
        return new Button();
      });`,
    'Test.ts': `import Toast from "sap/m/MessageToast";
      export function local(sap: any, $: any) { sap.ui.getCore(); $.sap.require('local'); }
      export function notify(sMessage: string) { Toast.show(sMessage); }
      sap.ui.require(['app/lazy'], lazy => lazy.run());`,
    'view/App.view.xml': `<mvc:View xmlns:mvc="sap.ui.core.mvc" xmlns="sap.m" xmlns:core="sap.ui.core">
      <Page id="page" title="{i18n>title}">
        <content>
          <Button id="save" text="{i18n>save}" press=".save"/>
          <Button id="cancel" core:require="{Actions:'demo/Actions'}" press="Actions.cancel"/>
          <List id="list" items="{/rows}"><items><StandardListItem title="{name}"/></items></List>
          <List id="other" items="{/rows}"><CustomListItem><Text text="{name}"/></CustomListItem></List>
        </content>
      </Page>
    </mvc:View>`,
    'i18n/i18n.properties': 'title=Home\nsave=Save',
    'manifest.json': JSON.stringify({
      '_version': '2.0.0', 'sap.app': { id: 'demo.app' },
      'sap.ui5': { dependencies: { minUI5Version: ['1.136.0'] }, rootView: { type: 'XML' } },
    }),
  });
  expect(app.json('--strict')).toEqual({ status: 0, filesChecked: 5, errors: 0, warnings: 0, findings: [] });
});

test('checks namespaced fragments, duplicate IDs, translatable labels and handlers', ({}, info) => {
  const app = project(info, {
    'Edit.fragment.xml': `<c:FragmentDefinition xmlns:c="sap.ui.core" xmlns:m="sap.m" xmlns:h="http://www.w3.org/1999/xhtml">
  <!-- <m:Button text="Comment"/> -->
  <m:Button text="Save" press="save($event)"/>
  <m:Input id="edit" placeholder="{i18n>name}"/>
  <m:Button id="edit" text="123"/>
  <h:span title="Markup"/>
</c:FragmentDefinition>`,
  });
  const result = app.json();
  expect(result).toMatchObject({ status: 1, errors: 1, warnings: 3 });
  expect(result.findings.map(f => [f.rule, f.line, f.column])).toEqual([
    ['stable-id', 3, 3], ['i18n-text', 3, 13], ['controller-handler', 3, 25], ['unique-id', 5, 13],
  ]);
});

test('distinguishes Manifest V1 and V2 and locates repeated async keys', ({}, info) => {
  const app = project(info, {
    'manifest.json': `{
      "_version": "1.60.0",
      "sap.app": { "id": "" },
      "sap.ui5": {
        "rootView": { "async": false },
        "routing": { "config": { "async": true } },
        "resources": { "js": [ { "uri": "load.js" } ] }
      }
    }`,
  });
  const v1 = app.json();
  expect(v1.findings.map(f => [f.rule, f.line, f.severity])).toEqual([
    ['app-id', 3, 'error'], ['min-ui5-version', 4, 'warning'],
    ['async-loading', 5, 'warning'], ['no-manifest-js', 7, 'warning'],
  ]);
  const manifest = readFileSync(join(app.cwd, 'manifest.json'), 'utf8');
  app.write('manifest.json', manifest.replace('1.60.0', '2.0.0'));
  const v2 = app.json();
  expect(v2.findings.filter(f => f.severity === 'error').map(f => f.line)).toEqual([3, 5, 6, 7]);
  expect(v2.findings[3].message).toContain('routing/config');
  app.write('manifest.json', '{"name":"A web app manifest"}');
  expect(app.json('--strict').findings).toEqual([]);
});

test('keeps parser errors separate by file and continues the scan', ({}, info) => {
  const app = project(info, {
    'A.js': 'const value = ;',
    'Bad.view.xml': '<Button xmlns="sap.m">',
    'manifest.json': '{"sap.app": }',
    'z.js': 'sap.ui.getCore();',
  });
  const result = app.json();
  expect(result).toMatchObject({ status: 1, filesChecked: 4, errors: 3, warnings: 1 });
  expect(result.findings.map(f => f.rule)).toEqual(['syntax', 'syntax', 'syntax', 'no-get-core']);
});

test('skips generated files, symlinks, dependencies and overlapping inputs', ({}, info) => {
  const app = project(info, {
    'webapp/a.js': '\uFEFFconst s = "🚀"; sap.ui.getCore();',
    'webapp/Component-preload.js': 'not valid',
    'webapp/bundle.min.js': 'not valid',
    'webapp/resources/x.js': 'not valid',
    'webapp/test.d.ts': 'not valid',
    'node_modules/sample/main.js': 'not valid',
    'dist/preload.js': 'not valid',
    '.hidden/c.js': 'not valid',
  });
  symlinkSync(app.cwd, join(app.cwd, 'loop'), 'junction');
  const result = app.json('.', 'webapp', 'webapp/a.js');
  expect(result).toMatchObject({ status: 0, filesChecked: 1, warnings: 3, errors: 0 });
  expect(result.findings.map(f => [f.rule, f.column])).toEqual([
    ['global-variable', 7], ['unused-binding', 7], ['no-get-core', 16],
  ]);
  expect(app.run('--strict').status).toBe(1);
  expect(app.run('webapp/a.js').stdout).toContain('        1:16 (warning) no-get-core  ');
});

test('finds a nested filename and treats extensionless names as folders', ({}, info) => {
  const file = 'app/shop/webapp/controller/main.controller.js';
  const app = project(info, {
    [file]: 'console.log(1);',
    'app/shop/webapp/controller/detail/other.controller.js': 'missing();',
    'app/shop/webapp/model/data.js': 'anotherError();',
    'app/shop/webapp/controller.js': 'wrongTarget();',
    'node_modules/example/controller/main.controller.js': 'ignored();',
    'dist/controller/main.controller.js': 'ignored();',
    '.hidden/controller/main.controller.js': 'ignored();',
  });
  symlinkSync(app.cwd, join(app.cwd, 'loop'), 'junction');
  const single = app.json('main.controller.js');
  expect(single).toEqual(app.json(file));
  expect(single).toMatchObject({ filesChecked: 1, errors: 0, findings: [{ file, rule: 'no-console-log' }] });
  expect(app.run('main.controller.js').stdout).toBe(app.run(file).stdout);
  expect(app.run('--strict', 'main.controller.js').status).toBe(1);
  const folder = app.json('controller');
  expect(folder).toEqual(app.json('app/shop/webapp/controller'));
  expect(folder).toMatchObject({ filesChecked: 2, errors: 1 });
  expect(app.json('controller', 'main.controller.js', file)).toEqual(folder);
  expect(app.run('main')).toMatchObject({ status: 2, stderr: expect.stringContaining('folder') });
});

test('lists duplicate names, respects direct paths and never broadens a missing path', ({}, info) => {
  const app = project(info, {
    'b/controller/main.js': 'missing();',
    'a/controller/main.js': 'console.log(1);',
  });
  for (const input of ['main.js', 'controller']) {
    const result = app.run(input);
    expect(result).toMatchObject({ status: 2, stdout: '' });
    expect(result.stderr).toContain('a/controller');
    expect(result.stderr).toContain('b/controller');
  }
  expect(app.run('a/controller/main.js').status).toBe(0);
  expect(app.run('b/controller').status).toBe(1);
  app.write('main.js', 'sap.ui.define([], () => ({}));');
  app.write('controller/clean.js', 'sap.ui.define([], () => ({}));');
  for (const input of ['main.js', 'controller']) {
    expect(app.json(input)).toMatchObject({ filesChecked: 1, findings: [] });
  }
  expect(app.run('missing/main.js')).toMatchObject({ status: 2, stdout: '' });
  expect(app.run('missing.js')).toMatchObject({ status: 2, stderr: expect.stringContaining('file') });
});

test('groups findings under each file and colors only the status in text output', ({}, info) => {
  const files = {
    'webapp/b.js': 'console.log(2);',
    'webapp/a.js': 'console.log(1);\nmissing();',
    'webapp/clean.js': '',
  };
  const plain = `webapp/a.js

        1:1 (warning) no-console-log  Remove the debug output or use sap/base/Log.
        2:1 (error) undeclared-variable  Declare or import 'missing', or list it as a known global.

webapp/b.js

        1:1 (warning) no-console-log  Remove the debug output or use sap/base/Log.

Checked 3 files. 1 error, 2 warnings.
`;
  const app = project(info, files);
  expect(app.run()).toMatchObject({ status: 1, stdout: plain });
  const colored = project(info, {}, { FORCE_COLOR: '1' });
  expect(colored.run('--format', 'text').stdout).toBe(plain
    .replaceAll('(error)', '\x1b[31m(error)\x1b[39m')
    .replaceAll('(warning)', '\x1b[33m(warning)\x1b[39m'));
  expect(colored.json()).toEqual(app.json());
  expect(colored.run('webapp/clean.js').stdout).toBe('Checked 1 file. 0 errors, 0 warnings.\n');
  expect(project(info, {}, { NO_COLOR: '1' }).run().stdout).toBe(plain);
});

test('links only the visible line and column to the correct file for every finding', ({}, info) => {
  const app = project(info, {
    'webapp/A #50% 猫.js': 'console.log(1);\n  missing();',
    'webapp/B.js': '\n\n    console.log(2);',
  });
  const linked = project(info, {}, { FORCE_HYPERLINK: '1', FORCE_COLOR: '1' });
  const result = linked.run();
  expect(result.status).toBe(1);
  const root = 'vscode://file' + pathToFileURL(join(app.cwd, 'webapp')).pathname;
  const targets = [];
  const visible = result.stdout.replace(/\x1b\]8;;([^\x1b]+)\x1b\\(\d+:\d+)\x1b\]8;;\x1b\\/g,
    (_, url, position) => {
      targets.push([url, position]);
      return position;
    });
  expect(targets).toEqual([
    [root + '/A%20%2350%25%20%E7%8C%AB.js:1:1', '1:1'],
    [root + '/A%20%2350%25%20%E7%8C%AB.js:2:3', '2:3'],
    [root + '/B.js:3:5', '3:5'],
  ]);
  expect(visible).toBe(project(info, {}, { FORCE_COLOR: '1' }).run().stdout);
  expect(linked.json()).toEqual(app.json());
  expect(app.run().stdout).not.toContain('\x1b');
  expect(project(info, {}, { FORCE_HYPERLINK: '0' }).run().stdout).toBe(app.run().stdout);
});

test('handles help, version, invalid options, bad paths, empty scans and invalid UTF-8', ({}, info) => {
  const app = project(info, { 'other.txt': 'x' });
  expect(app.run('--help').stdout).toContain('Usage: ' + name);
  expect(app.run('-v').stdout.trim()).toBe(version);
  for (const args of [[], ['missing.js'], ['other.txt'], ['--format', 'csv'], ['--unknown']]) {
    expect(app.run(...args)).toMatchObject({ status: 2, stdout: '', stderr: expect.stringContaining(name) });
  }
  app.write('broken.ts', Buffer.from([0xff]));
  expect(app.run()).toMatchObject({ status: 2, stderr: expect.stringContaining('broken.ts') });
});

test('installs the npm archive offline without install scripts and runs both CLI names', ({}, info) => {
  const app = project(info, {
    'package.json': '{"name":"consumer","private":true}',
    'webapp/Main.js': 'sap.ui.define([], () => ({}));',
  });
  const env = { ...process.env, npm_config_cache: info.outputPath('npm-cache'), npm_config_offline: 'true' };
  const options = { env, encoding: 'utf8', shell: process.platform === 'win32' };
  execFileSync('npm', ['pack', '--ignore-scripts', '--silent', '--pack-destination', app.cwd], options);
  const archive = './' + name + '-' + version + '.tgz';
  const install = { ...options, cwd: app.cwd };
  execFileSync('npm', ['install', '-D', '--ignore-scripts', '--no-audit', archive], install);
  const help = execFileSync('npm', ['exec', '--', 'ui5-bestpractice-lint', '--help'], install);
  expect(help).toContain('Usage: ui5-bestpractice-lint ');
  expect(help).toContain('.ui5-bestpractice-lint.json');
  const wasm = readFileSync(join(app.cwd, 'node_modules', name, 'pkg/engine_bg.wasm'));
  expect(wasm.includes(process.cwd())).toBe(false);
  const output = execFileSync('npm', ['exec', '--', name, '--format', 'json', 'webapp'], install);
  expect(JSON.parse(output)).toEqual({ filesChecked: 1, errors: 0, warnings: 0, findings: [] });
  app.write('webapp/css/style.css', '.sapMText { color: red }');
  const flagged = execFileSync('npm', ['exec', '--', name, '--format', 'json', 'webapp'], install);
  expect(JSON.parse(flagged).findings.map(f => f.rule)).toContain('css-control-class');
  expect(execFileSync('npx', ['uilint', '--format', 'json', 'webapp'], install)).toBe(flagged);
  expect(execFileSync('npx', ['uilint', '--format', 'json', 'Main.js'], install)).toBe(output);
  expect(execFileSync('npx', ['uilint', 'css'], install)).toContain('Checked 1 file.');
});
