import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const action = fileURLToPath(new URL('../../.github/actions/restore-mtimes/index.mjs', import.meta.url));

test('the restored build can be newer than checkout, including when a watched directory lost a file', t => {
  const root = '.context/ci-tests';
  mkdirSync(root, { recursive: true });
  const cwd = mkdtempSync(join(root, 'mtime-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { PATH: process.env.PATH, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
  const git = (...args) => execFileSync('git', args, { cwd, env });
  const run = () => execFileSync(process.execPath, [action], { cwd, env });
  const path = name => join(cwd, name);
  const stamp = name => statSync(path(name)).mtimeMs;
  const commit = () => {
    git('add', 'scenes');
    git('-c', 'user.name=CI', '-c', 'user.email=ci@example.com', 'commit', '-qm', 'scenes');
  };
  git('init', '-q');
  mkdirSync(path('scenes'));
  writeFileSync(path('scenes/one'), 'one');
  writeFileSync(path('scenes/two'), 'two');
  commit();

  // An older cache has no record of its inputs. Treat them all as changed.
  const checkout = new Date('2000-01-01');
  const build = Date.parse('2001-01-01');
  utimesSync(path('scenes/one'), checkout, checkout);
  run();
  assert.ok(stamp('scenes/one') > build);

  rmSync(path('scenes/two'));
  commit();
  for (const name of ['scenes', 'scenes/one']) utimesSync(path(name), checkout, checkout);
  run();
  assert.ok(stamp('scenes') > build);
  assert.ok(stamp('scenes/one') < build);

  run();
  assert.ok(stamp('scenes') < build);

  writeFileSync(path('scenes/one'), 'new');
  commit();
  utimesSync(path('scenes/one'), checkout, checkout);
  run();
  assert.ok(stamp('scenes/one') > build);
});
