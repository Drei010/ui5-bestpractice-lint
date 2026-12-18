const { defineConfig } = require('@playwright/test');

module.exports = defineConfig({
  testDir: './tests',
  outputDir: 'test-screenshots',
  reporter: [['list'], ['html', { open: 'never' }]],
  use: {
    screenshot: 'only-on-failure',
    viewport: { width: 1120, height: 640 },
  },
  projects: [
    { name: 'chromium', use: { browserName: 'chromium' } },
    { name: 'firefox', use: { browserName: 'firefox' }, testMatch: '**/output.spec.js' },
    { name: 'webkit', use: { browserName: 'webkit' }, testMatch: '**/output.spec.js' },
  ],
});
