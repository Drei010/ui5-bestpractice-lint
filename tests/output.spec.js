const { test, expect } = require('@playwright/test');
const { project } = require('./project');

test('shows the actual CLI output before a fix, after a fix and for a missing file', async ({ page }, info) => {
  const app = project(info, {
    'webapp/Main.js': `sap.ui.define([], () => {
    const oUser = {
        role: "guest"
    };
    sap.ui.requireSync("sap/m/Button");
    return oUser;
});`,
    'webapp/view/Main.view.xml': '<Button xmlns="sap.m" text="Save" press="onSave"/>',
  }, { FORCE_COLOR: '1', FORCE_HYPERLINK: '1' });
  await page.setContent(`<style>
    body { margin: 0; background: #111923; color: #f0f5fb; }
    main { padding: 32px; font: 14px/1.6 Menlo, monospace; }
    header { color: #94e5cc; }
    a { color: inherit; text-underline-offset: 3px; }
    pre { margin: 16px 0 0; white-space: pre-wrap; overflow-wrap: anywhere; font: inherit; }
  </style><main><header></header><pre></pre></main>`);

  async function capture(state, input, expectedExit) {
    const { status, stdout, stderr } = app.run('--strict', input);
    expect(status).toBe(expectedExit);
    await page.locator('header').evaluate((el, path) => {
      el.textContent = '$ npx ui5-bestpractice-lint --strict ' + path;
    }, input);
    await page.locator('pre').evaluate((el, output) => {
      el.replaceChildren();
      for (const part of output.split(/(\x1b\[3[13]m.*?\x1b\[39m|\x1b\]8;;.*?\x1b\\.*?\x1b\]8;;\x1b\\)/)) {
        if (part.startsWith('\x1b]8;;')) {
          const [url, position] = part.slice(5).split('\x1b\\');
          const link = document.createElement('a');
          link.href = url;
          link.textContent = position.split('\x1b')[0];
          el.append(link);
          continue;
        }
        if (!part.startsWith('\x1b[')) {
          el.append(part);
          continue;
        }
        const label = document.createElement('span');
        label.style.color = part.startsWith('\x1b[31m') ? '#ff6464' : '#ffdb57';
        label.textContent = part.slice(5, -5);
        el.append(label);
      }
    }, stdout + stderr);
    await expect(page.locator('main')).toBeVisible();
    const screenshot = await page.locator('main').screenshot({ path: info.outputPath(state + '.png') });
    await info.attach(state, { body: screenshot, contentType: 'image/png' });
    return stdout + stderr;
  }

  expect(await capture('before', 'webapp', 1)).toContain('no-sync-require');
  expect(await capture('single-file', 'Main.js', 1)).toContain('Checked 1 file.');
  await expect(page.getByRole('link', { name: '3:9', exact: true }))
    .toHaveAttribute('href', /^vscode:\/\/file\/.*\/webapp\/Main\.js:3:9$/);
  app.write('webapp/Main.js', 'sap.ui.define(["sap/m/Button"], Button => ({ sRole: "guest", Button }));');
  app.write('webapp/view/Main.view.xml', '<Button xmlns="sap.m" id="save" text="{i18n>save}" press=".onSave"/>');
  expect(await capture('after', 'webapp', 0)).toContain('0 errors, 0 warnings');
  await expect(page.getByRole('link')).toHaveCount(0);
  expect(await capture('missing', 'missing.ts', 2)).toContain('missing.ts');
  app.write('other/Main.js', '');
  expect(await capture('ambiguous', 'Main.js', 2)).toContain('other/Main.js');
});
