import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

function runner(t) {
  const home = mkdtempSync(join(tmpdir(), 'rust setup '));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const script = join(home, 'setup-rust.sh');
  copyFileSync(new URL('setup-rust.sh', import.meta.url), script);
  copyFileSync(new URL('rustup.json', import.meta.url), join(home, 'rustup.json'));
  const install = (name, body) => writeFileSync(join(home, name), '#!/bin/sh\nset -eu\n' + body, { mode: 0o755 });
  install('uname', 'if [ "$1" = -s ]; then echo "$OS"; else echo "$ARCH"; fi');
  install('curl', `
    while [ "$1" != -o ]; do shift; done
    echo "$3" >> downloads
    cp bootstrap "$2"
  `);
  install('bootstrap', `
    bin="\${CARGO_HOME:-$HOME/.cargo}/bin"
    mkdir -p "$bin"
    cp rustup "$bin/rustup"
  `);
  install('rustup', 'echo "$* in ${RUSTUP_HOME:-$HOME/.rustup}" >> installs');
  for (const tool of ['shasum', 'sha256sum']) {
    install(tool, 'read -r sum file; test -s "$file"; test "${#sum}" = 64; exit "$CHECK"');
  }
  const path = join(home, 'paths');
  function run(env) {
    return spawnSync(script, [], {
      cwd: home, encoding: 'utf8',
      env: { PATH: home + ':' + process.env.PATH, HOME: home, GITHUB_PATH: path, CHECK: '0', ...env },
    });
  }
  return { home, run, read: name => readFileSync(join(home, name), 'utf8').trim().split('\n') };
}

test('the sticky disk keeps rustup but every checkout installs its own toolchain', t => {
  const { home, run, read } = runner(t);
  const env = { OS: 'Linux', ARCH: 'aarch64', CARGO_HOME: join(home, 'cargo'), RUSTUP_HOME: join(home, 'tools') };
  for (let i = 0; i < 2; i++) {
    const result = run(env);
    assert.equal(result.status, 0, result.stderr);
  }
  assert.equal(read('downloads').length, 1);
  assert.match(read('downloads')[0], /\/aarch64-unknown-linux-gnu\/rustup-init$/);
  assert.deepEqual(read('installs'), Array(2).fill('toolchain install --no-self-update in ' + env.RUSTUP_HOME));
  assert.deepEqual(read('paths'), Array(2).fill(join(env.CARGO_HOME, 'bin')));
});

test('a version without refreshed checksums fails even with rustup already installed', t => {
  const { home, run, read } = runner(t);
  const env = { OS: 'Linux', ARCH: 'x86_64' };
  const result = run(env);
  assert.equal(result.status, 0, result.stderr);
  assert.match(read('downloads')[0], /\/x86_64-unknown-linux-gnu\/rustup-init$/);
  const file = join(home, 'rustup.json');
  const pins = JSON.parse(readFileSync(file, 'utf8'));
  writeFileSync(file, JSON.stringify({ ...pins, version: '99.0.0' }));
  const stale = run(env);
  assert.notEqual(stale.status, 0);
  assert.match(stale.stderr, /missing rustup checksum/);
  assert.equal(read('installs').length, 1);
});

test('without a disk the Mac verifies the installer before using the runner home', t => {
  const { home, run, read } = runner(t);
  const env = { OS: 'Darwin', ARCH: 'arm64' };
  assert.notEqual(run({ ...env, CHECK: '1' }).status, 0);
  assert.equal(existsSync(join(home, '.cargo/bin/rustup')), false);
  assert.equal(existsSync(join(home, 'paths')), false);

  const result = run(env);
  assert.equal(result.status, 0, result.stderr);
  assert.match(read('downloads')[0], /\/aarch64-apple-darwin\/rustup-init$/);
  assert.deepEqual(read('paths'), [join(home, '.cargo/bin')]);
  assert.deepEqual(read('installs'), ['toolchain install --no-self-update in ' + join(home, '.rustup')]);
});
