const { execFileSync } = require('node:child_process');
const { existsSync } = require('node:fs');
const { homedir } = require('node:os');
const { delimiter, resolve } = require('node:path');

const env = { ...process.env };
if (existsSync('.tools/rustup')) {
  env.RUSTUP_HOME = resolve('.tools/rustup');
  env.CARGO_HOME = resolve('.tools/cargo');
  env.PATH = resolve('.tools/cargo/bin') + delimiter + env.PATH;
}

// Rust panic locations can embed the developer's absolute paths in the distributed Wasm.
const flags = env.CARGO_ENCODED_RUSTFLAGS ?? env.RUSTFLAGS?.split(/\s+/).join('\x1f');
env.CARGO_ENCODED_RUSTFLAGS = [
  flags,
  '--remap-path-prefix=' + process.cwd() + '=.',
  '--remap-path-prefix=' + (env.CARGO_HOME || resolve(homedir(), '.cargo')) + '=/cargo',
].filter(Boolean).join('\x1f');

const target = 'wasm32-unknown-unknown';
const options = { stdio: 'inherit', env };
execFileSync('cargo', ['build', '--release', '--locked', '--target', target, '--target-dir', 'target'], options);
execFileSync('wasm-bindgen', [
  'target/' + target + '/release/ui5_bestpractice_lint.wasm',
  '--target', 'nodejs', '--out-dir', 'pkg', '--out-name', 'engine', '--no-typescript',
], options);
