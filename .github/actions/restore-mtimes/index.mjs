import { execFileSync } from 'node:child_process';
import { existsSync, lutimesSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';

// Compare complete Git entries, including mode, object ID and path. A directory's ID changes even when a child
// disappears. Keeping the listing with target/ lets a shallow checkout compare against the build it actually got.
const file = 'target/.ci-tree';
const previous = new Set(existsSync(file) ? readFileSync(file, 'utf8').split('\0') : []);
const tree = execFileSync('git', ['ls-tree', '-rtz', 'HEAD'], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });

// Cargo's rerun-if-changed compares mtimes. A changed input can predate the build even at checkout, since
// another job can publish the cache while this one sets up. Stamp changed inputs after the restore.
const now = new Date();
let changed = 0;
for (const entry of tree.split('\0')) {
  if (!entry) continue;
  const path = entry.slice(entry.indexOf('\t') + 1);
  const same = previous.has(entry);
  const time = same ? 1 : now;
  lutimesSync(path, time, time);
  if (!same) changed++;
}

mkdirSync('target', { recursive: true });
writeFileSync(file, tree);
console.log(`Marked ${changed} files and directories as changed since the restored build`);
