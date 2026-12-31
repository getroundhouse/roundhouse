import { execFileSync, spawn } from 'node:child_process';
import { lstatSync, utimesSync } from 'node:fs';
import { dirname } from 'node:path';

const MAX_BUFFER = 64 * 1024 * 1024;
const TIME_PREFIX = '__T__';

function git(args) {
  return execFileSync('git', args, { encoding: 'utf8', maxBuffer: MAX_BUFFER });
}

function hasCommit(rev) {
  try {
    execFileSync('git', ['rev-parse', '--verify', '--quiet', `${rev}^{commit}`], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

function builtFrom() {
  const commit = /-([0-9a-f]{40})$/.exec((process.env.INPUT_TREE ?? '').trim())?.[1];
  return commit && hasCommit(commit) ? commit : '';
}

function ancestorDirs(filePath) {
  const dirs = [];
  let dir = dirname(filePath);
  while (dir && dir !== '.' && dir !== '/') {
    dirs.push(dir);
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return dirs;
}

function readCommitTimes(tracked) {
  return new Promise((resolve, reject) => {
    const child = spawn(
      'git',
      ['log', '--no-renames', `--pretty=format:${TIME_PREFIX}%ct%x00`, '--name-only', '-z'],
      { stdio: ['ignore', 'pipe', 'inherit'] },
    );
    const mtimes = new Map();
    let pending = '';
    let currentTs = null;

    function handleToken(raw) {
      const tok = raw.replace(/^\n+/, '');
      if (!tok) return;
      if (tok.startsWith(TIME_PREFIX)) {
        currentTs = Number.parseInt(tok.slice(TIME_PREFIX.length), 10);
      } else if (currentTs !== null && tracked.has(tok) && !mtimes.has(tok)) {
        mtimes.set(tok, currentTs);
      }
    }

    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      const text = pending + chunk;
      const parts = text.split('\0');
      pending = parts.pop() ?? '';
      for (const part of parts) handleToken(part);
    });
    child.on('error', reject);
    child.on('close', (code) => {
      if (pending) handleToken(pending);
      if (code !== 0) {
        reject(new Error(`git log exited with status ${code}`));
      } else {
        resolve(mtimes);
      }
    });
  });
}

const started = performance.now();
const tracked = new Set(git(['ls-files', '-z']).split('\0').filter(Boolean));

const tree = builtFrom();
if (!tree) {
  console.log('Left every file at its checkout time, since no restored build names a commit in this history');
  process.exit(0);
}

// Keep paths that differ from the commit the restored build was made from (and their parent directories, for build
// scripts that watch directories) at checkout time, so Cargo treats them as newer than that build. Their commit time
// can be older than the build, since the merge queue dates a commit before it lands.
const changedFiles = new Set();
const changedDirs = new Set();
for (const path of git(['diff', '--no-renames', '--name-only', '-z', tree, 'HEAD']).split('\0')) {
  if (!path) continue;
  changedFiles.add(path);
  for (const dir of ancestorDirs(path)) changedDirs.add(dir);
}

const mtimes = await readCommitTimes(tracked);
const dirMtimes = new Map();
let updatedFiles = 0;

for (const [path, ts] of mtimes) {
  if (changedFiles.has(path)) continue;
  let stat;
  try {
    stat = lstatSync(path);
  } catch {
    continue;
  }
  if (stat.isSymbolicLink()) continue;
  utimesSync(path, ts, ts);
  updatedFiles += 1;

  for (const dir of ancestorDirs(path)) {
    const prev = dirMtimes.get(dir) ?? 0;
    if (ts > prev) dirMtimes.set(dir, ts);
  }
}

// Set directories deepest-first so updating a child does not reset its parent's mtime.
const sortedDirs = [...dirMtimes.entries()]
  .filter(([dir]) => !changedDirs.has(dir))
  .sort(([a], [b]) => b.split('/').length - a.split('/').length);

let updatedDirs = 0;
for (const [dir, ts] of sortedDirs) {
  let stat;
  try {
    stat = lstatSync(dir);
  } catch {
    continue;
  }
  if (!stat.isDirectory() || stat.isSymbolicLink()) continue;
  utimesSync(dir, ts, ts);
  updatedDirs += 1;
}

const elapsed = ((performance.now() - started) / 1000).toFixed(2);
console.log(
  `Restored git commit mtimes for ${updatedFiles}/${tracked.size} files and ${updatedDirs} dirs ` +
    `(kept ${changedFiles.size} changed paths fresh) in ${elapsed}s`,
);
