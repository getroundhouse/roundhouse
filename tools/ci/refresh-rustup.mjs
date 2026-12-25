// Run from the repository root with the rustup release to pin.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

async function download(url) {
  const response = await fetch(url, { redirect: 'error' });
  if (!response.ok) throw new Error(`${url} returned ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

export async function refresh(current, version, get = download) {
  const sha256 = {};
  for (const archive of Object.keys(current.sha256)) {
    // The version field can already be ahead of the archives on a Renovate branch.
    const [, target] = archive.split('/');
    const next = `${version}/${target}/rustup-init`;
    const url = 'https://static.rust-lang.org/rustup/archive/' + next;
    const published = (await get(url + '.sha256')).toString().trim().split(/\s+/)[0];
    const actual = createHash('sha256').update(await get(url)).digest('hex');
    if (actual !== published) throw new Error(`Checksum mismatch for ${next}`);
    sha256[next] = actual;
  }
  return { ...current, version, sha256 };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = 'tools/ci/rustup.json';
  const version = process.argv[2];
  if (process.argv.length !== 3 || !/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error('Usage: node tools/ci/refresh-rustup.mjs VERSION');
  }
  const updated = await refresh(JSON.parse(readFileSync(file, 'utf8')), version);
  writeFileSync(file, JSON.stringify(updated, null, 2) + '\n');
}
