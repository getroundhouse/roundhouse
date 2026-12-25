import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { refresh } from './refresh-rustup.mjs';

const current = {
  version: '1.9.0',
  sha256: { '1.9.0/mac/rustup-init': 'old-mac', '1.9.0/linux/rustup-init': 'old-linux' },
};
const original = JSON.stringify(current, null, 2);

test('all installers must match their published hashes before any pins change', async () => {
  const archives = new Map();
  const sha256 = {};
  for (const target of ['mac', 'linux']) {
    const path = '1.10.0/' + target + '/rustup-init';
    const url = 'https://static.rust-lang.org/rustup/archive/' + path;
    const bytes = Buffer.from(target);
    sha256[path] = createHash('sha256').update(bytes).digest('hex');
    archives.set(url, bytes);
    archives.set(url + '.sha256', Buffer.from(sha256[path] + '  rustup-init\n'));
  }
  const get = url => {
    if (!archives.has(url)) throw new Error('Missing archive ' + url);
    return archives.get(url);
  };
  const linux = 'https://static.rust-lang.org/rustup/archive/1.10.0/linux/rustup-init';
  assert.deepEqual(await refresh(current, '1.10.0', get), { version: '1.10.0', sha256 });
  const proposed = { ...current, version: '1.10.0' };
  assert.deepEqual(await refresh(proposed, '1.10.0', get), { ...proposed, sha256 });
  archives.set(linux, Buffer.from('corrupt'));
  await assert.rejects(refresh(current, '1.10.0', get), /Checksum mismatch for .*linux/);
  archives.delete(linux + '.sha256');
  await assert.rejects(refresh(current, '1.10.0', get), /Missing archive/);
  assert.deepEqual(current, JSON.parse(original));
});
