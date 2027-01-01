// Run the same script as the plan job, which has no checkout to import a module from.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const workflow = readFileSync(new URL('../../.github/workflows/ci.yml', import.meta.url), 'utf8');
const script = workflow.match(/^      - id: diff\n[\s\S]*?^          script: \|\n((?: {12}.*\n|\n)+)/m)[1];
const AsyncFunction = (async () => {}).constructor;
const changes = new AsyncFunction('context', 'github', 'core', 'Date', 'process', script);
const now = Date.UTC(2026, 0, 1, 12);
const shared = 'crates/protocol/src/lib.rs';
const leaf = 'apps/desktop/src/main.rs';

async function decide({
  eventName = 'push', attempt = '1', files = [leaf], accumulated = [shared, leaf],
  minutes = [4, 12, 30], macJob = 'macos', macos = 'skipped', fail = '', passed = false,
} = {}) {
  const context = {
    eventName, repo: { owner: 'owner', repo: 'repo' }, sha: 'head',
    payload: { before: 'base', merge_group: eventName === 'merge_group' ? { base_sha: 'base' } : undefined },
  };
  const out = {};
  const warnings = [];
  const core = {
    setOutput(key, value) { out[key] = value; },
    notice() {},
    warning(message) { warnings.push(message); },
  };
  const calls = [];
  const response = (name, data) => {
    calls.push(name);
    if (name === fail) throw Error(name);
    return { data };
  };
  const github = { rest: {
    git: { getCommit: () => ({ data: { tree: { sha: 'tree' }, parents: [{ sha: 'base' }] } }) },
    repos: {
      compareCommitsWithBasehead({ basehead }) {
        const current = basehead === 'base...head';
        if (!current) assert.equal(basehead, 'push30...head');
        return response(current ? 'diff' : 'range', {
          files: (current ? files : accumulated).map(f => typeof f === 'string' ? { filename: f } : f),
        });
      },
    },
    actions: {
      listArtifactsForRepo({ name }) {
        assert.equal(name, 'ci-passed-tree');
        return { data: { artifacts: passed ? [{ workflow_run: { id: 1, head_repository_id: 2 } }] : [] } };
      },
      listWorkflowRuns({ workflow_id, event, branch, status }) {
        assert.deepEqual([workflow_id, event, branch, status], ['ci.yml', 'push', 'main', 'completed']);
        return response('runs', { workflow_runs: minutes.map(id => ({
          id, head_sha: id === minutes[0] ? 'base' : 'push' + id,
          updated_at: new Date(now - id * 60_000).toISOString(),
        })) });
      },
      listJobsForWorkflowRun({ run_id }) {
        return response('jobs', { jobs: [
          { name: run_id === 12 ? macJob : 'macos', conclusion: run_id === 12 ? macos : 'skipped' },
        ] });
      },
    },
  } };
  const env = { GITHUB_RUN_ATTEMPT: attempt, REPO_ID: '2' };
  await changes(context, github, core, { now: () => now, parse: Date.parse }, { env });
  assert.equal(warnings.length, fail ? 1 : 0, warnings.join('\n'));
  return { out, calls };
}

test('the first shared change after a quiet spell can warm the Mac on its own', async () => {
  for (const minutes of [[30], [180]]) {
    const { out, calls } = await decide({ files: [shared], minutes });
    assert.equal(out.macos, 'true');
    assert.deepEqual(calls, ['diff', 'runs']);
    assert.equal((await decide({ files: [leaf], minutes })).out.macos, 'false');
  }
});

test('a Rust push can refresh earlier shared changes once the last Mac build is 30 minutes old', async () => {
  for (const path of [shared, 'crates/fetching/src/download.rs', 'crates/process/src/lib.rs']) {
    const renamed = { filename: leaf, previous_filename: path };
    assert.equal((await decide({ minutes: [4, 30], accumulated: [renamed] })).out.macos, 'true');
  }
  for (const options of [
    { accumulated: [leaf, 'crates/protocol/tests/integration.rs'] },
    { minutes: [4, 12] },
  ]) {
    assert.equal((await decide(options)).out.macos, 'false', JSON.stringify(options));
  }
});

test('the Mac cooldown recognizes the caller, the nested job and older runs, and needs evidence of a skip', async () => {
  for (const macJob of [
    'macos', 'macos / test', 'Workspace / macos-arm64', 'Workspace / macos-arm64 / Lint and test',
    'Workspace / macos-arm64 · Lint and test', 'Workspace / macos-arm64 · Warm cache',
  ]) {
    for (const macos of ['skipped', 'success', 'failure', 'cancelled']) {
      const { out } = await decide({ macJob, macos });
      assert.equal(out.macos, String(macos === 'skipped'), `${macJob} ${macos}`);
    }
  }
  for (const macJob of ['Workspace', 'Workspace / linux-arm64 · Test', 'Workspace / macos-arm64-other · Test']) {
    assert.equal((await decide({ macJob })).out.macos, 'false', macJob);
  }
});

test('only the extra main builds depend on cache history', async () => {
  for (const [options, expected] of [
    [{ files: ['Cargo.lock'] }, 'true'], [{ files: ['crates/hub/Cargo.toml'] }, 'true'],
    [{ files: ['rust-toolchain.toml'] }, 'true'], [{ files: ['.github/workflows/ci.yml'] }, 'true'],
    [{ files: ['tools/ci/setup-rust.sh'] }, 'true'], [{ files: ['.github/mac-tools/zig.sh'] }, 'true'],
    [{ files: ['tools/ci/rustup.json'] }, 'true'],
    [{ files: ['.github/mac-tools/nextest.sh'] }, 'true'], [{ files: ['tools/ci/pinned-zig.sh'] }, 'true'],
    [{ files: ['README.md'] }, 'false'], [{ files: ['site/page.rs'] }, 'false'],
    [{ attempt: '2' }, 'false'], [{ attempt: '2', files: ['Cargo.toml'] }, 'true'],
    [{ eventName: 'pull_request' }, 'true'], [{ eventName: 'merge_group' }, 'true'],
    [{ eventName: 'pull_request', files: ['README.md'] }, 'false'],
    [{ files: Array(300).fill(leaf) }, 'true'], [{ fail: 'diff' }, 'true'],
  ]) {
    const { out, calls } = await decide(options);
    assert.equal(out.macos, expected);
    assert.deepEqual(calls, ['diff']);
  }
});

test('changes to shared Rust setup exercise both the Mac and the Linux guide', async () => {
  for (const eventName of ['pull_request', 'merge_group']) {
    for (const file of ['tools/ci/setup-rust.sh', 'tools/ci/rustup.json', 'rust-toolchain.toml']) {
      const { out } = await decide({ eventName, files: [file] });
      assert.equal(out.guide, 'true', file);
      assert.equal(out.macos, 'true', file);
    }
  }
});

test('edits to reusable workflows exercise their optional jobs and refresh main', async () => {
  for (const eventName of ['pull_request', 'merge_group', 'push']) {
    for (const [file, expected] of [
      ['.github/workflows/ci.yml', ['workspace', 'shipping', 'kit', 'libvpx', 'macos', 'apps', 'packaging']],
      ['.github/workflows/ci-linux.yml', ['workspace', 'shipping', 'kit', 'libvpx']],
      ['.github/workflows/ci-macos.yml', ['workspace', 'macos', 'apps']],
      ['.github/actions/nextest/action.yml', ['workspace', 'macos']],
      ['.github/actions/homelab-rust/action.yml', ['workspace', 'macos', 'guide']],
    ]) {
      const { out } = await decide({ eventName, files: [file] });
      for (const key of expected) assert.equal(out[key], 'true', `${eventName} ${file} ${key}`);
    }
  }
});

test('vendored Markdown can need a Linux check without the workspace tests', async () => {
  for (const [path, job] of [['third_party/gpui-kit/vendor', 'kit'], ['third_party/libvpx', 'libvpx']]) {
    const { out } = await decide({ eventName: 'pull_request', files: [path + '/README.md'] });
    assert.equal(out[job], 'true');
    assert.equal(out.workspace, 'false');
    assert.equal(out.macos, 'false');
  }
});

test('a change to Linux packages, linker or toolchain hash exercises both Linux architectures and the kit', async () => {
  for (const file of ['tools/ci/pinned-mold.sh', 'tools/ci/linux-toolchain.sh', 'tools/ci/linux-packages.sh']) {
    const { out } = await decide({ eventName: 'pull_request', files: [file] });
    assert.equal(out.workspace, 'true', file);
    assert.equal(out.libvpx, 'true', file);
    assert.equal(out.kit, 'true', file);
  }
});

test('a merge group with a passing tree needs neither a diff nor the cache history', async () => {
  const { out, calls } = await decide({ eventName: 'merge_group', passed: true });
  for (const job of ['workspace', 'shipping', 'kit', 'libvpx', 'macos', 'apps', 'packaging', 'guide', 'steps']) {
    assert.equal(out[job], 'false', job);
  }
  assert.deepEqual(calls, []);
});

test('missing history skips only the extra build', async () => {
  const { out } = await decide();
  for (const fail of ['runs', 'range', 'jobs']) {
    assert.deepEqual((await decide({ fail })).out, { ...out, macos: 'false' });
  }
});

test('shipping checks cover Rust-only PRs, dependencies, renames and incomplete diffs', async () => {
  for (const files of [
    [leaf], ['Cargo.toml'], ['Cargo.lock'], ['apps/worker/Cargo.toml'], ['.cargo/config.toml'],
    [{ filename: 'README.md', previous_filename: shared }], Array(300).fill('README.md'),
  ]) {
    assert.equal((await decide({ eventName: 'pull_request', files })).out.shipping, 'true');
  }
  for (const path of ['README.md', 'site/page.rs', 'docs/spec/components.md']) {
    assert.equal((await decide({ eventName: 'pull_request', files: [path] })).out.shipping, 'false');
  }
  assert.equal((await decide({ fail: 'diff' })).out.shipping, 'true');
  assert.equal((await decide({ eventName: 'merge_group', passed: true })).out.shipping, 'false');
  assert.equal((await decide({ eventName: 'merge_group', files: [leaf] })).out.shipping, 'true');
  assert.equal((await decide({ eventName: 'merge_group', files: ['README.md'] })).out.shipping, 'false');
});
