import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('linux-toolchain.sh', import.meta.url));
const common = ['rustc', 'cargo', 'cc', 'c++', 'gcc', 'g++', 'clang', 'ld.mold', 'ar', 'as', 'ld', 'make', 'cmake', 'pkg-config'];

function runner(t) {
  const bin = mkdtempSync(join(tmpdir(), 'linux-toolchain-'));
  t.after(() => rmSync(bin, { recursive: true, force: true }));
  const output = join(bin, 'output');
  const install = (tool, body) => writeFileSync(join(bin, tool), '#!/bin/sh\n' + body + '\n', { mode: 0o755 });
  install('uname', 'echo "$ARCH"');
  for (const tool of [...common, 'nasm', 'zig', 'cargo-nextest', 'git-lfs']) {
    install(tool, `if [ "$UPDATED" = "${tool}" ]; then echo 2; else echo 1; fi\necho "$0"`);
  }
  function hash({ arch = 'aarch64', zig = false, updated = '' } = {}) {
    writeFileSync(output, '');
    const result = spawnSync(script, zig ? ['--zig'] : [], {
      encoding: 'utf8',
      env: { PATH: bin + ':' + process.env.PATH, GITHUB_OUTPUT: output, ARCH: arch, UPDATED: updated },
    });
    const value = readFileSync(output, 'utf8');
    if (result.status !== 0) {
      assert.equal(value, '');
      throw new Error(result.stderr);
    }
    assert.match(value, /^hash=[a-f0-9]{64}\n$/);
    return value;
  }
  return { hash, install };
}

test('installed versions affect the hash, runner paths and test tools do not', t => {
  const { hash } = runner(t);
  const base = hash();
  assert.equal(runner(t).hash(), base);
  for (const updated of common) assert.notEqual(hash({ updated }), base, updated);
  for (const updated of ['cargo-nextest', 'git-lfs', 'zig', 'nasm']) assert.equal(hash({ updated }), base, updated);
});

test('the Ghostty and x86 builds also track Zig and NASM respectively', t => {
  const { hash } = runner(t);
  assert.notEqual(hash({ zig: true }), hash({ zig: true, updated: 'zig' }));
  assert.notEqual(hash({ arch: 'x86_64' }), hash({ arch: 'x86_64', updated: 'nasm' }));
});

test('a failed or empty version check stops the restore before it has a key', t => {
  const { hash, install } = runner(t);
  for (const body of ['echo bad-version; exit 1', 'exit 0']) {
    install('ld.mold', body);
    assert.throws(() => hash(), /could not read the version from ld\.mold/);
  }
});
