import assert from 'node:assert/strict';
import { test } from 'node:test';
import { proposal } from './renovate-proposal.mjs';

const pins = [
  ['antigravity', 'agent-cli-antigravity-cli-1.x', '1.6.1', '1.6.2'],
  ['claude', 'agent-cli-anthropic-ai-claude-code-2.x', '2.9.8', '2.10.0'],
  ['codex', 'agent-cli-openai-codex-0.x', '0.180.0', '0.181.0'],
  ['rustup', 'rustup', '1.29.3', '1.29.4'],
];

function check([name, topic, current, version], overrides = {}) {
  const kind = name === 'rustup' ? 'rustup' : 'agent';
  const file = kind === 'agent' ? `crates/agents/src/${name}/package.json` : 'tools/ci/rustup.json';
  const changed = { filename: file, status: 'modified', sha: 'blob' };
  const original = JSON.stringify({ version: current, archive: current + '/binary', checksum: 'original' }, null, 2);
  const proposed = original.replace(current, version);
  const result = proposal(overrides.branch ?? 'renovate/' + topic, {
    total_commits: 1, files: [changed], ...overrides.diff,
  }, path => {
    assert.equal(path, file);
    return original;
  }, sha => {
    assert.equal(sha, 'blob');
    return overrides.edit ? overrides.edit(proposed) : proposed;
  });
  assert.deepEqual(result, { kind, name, file, version });
}

test('each Renovate branch selects only its own manifest and proposed major', () => {
  for (const pin of pins) {
    check(pin);
    for (const other of pins) {
      if (other !== pin) assert.throws(() => check(pin, { branch: 'renovate/' + other[1] }), /branch/);
    }
    assert.throws(() => check(pin, { branch: 'renovate/' + pin[1] + '-extra' }), /branch/);
  }
  const major = ['codex', 'agent-cli-openai-codex-1.x', '0.180.0', '1.0.0'];
  check(major);
  assert.throws(() => check(major, { branch: 'renovate/agent-cli-openai-codex-0.x' }), /branch/);
});

test('only one commit modifying one approved file can propose a refresh', () => {
  const file = { filename: 'tools/ci/rustup.json', status: 'modified' };
  for (const diff of [
    { total_commits: 2 }, { files: [] }, { files: [file, file] },
    { files: [{ ...file, status: 'added' }] }, { files: [{ ...file, status: 'renamed' }] },
  ]) {
    assert.throws(() => check(pins[3], { diff }), /one commit/);
  }
  for (const filename of ['crates/agents/src/other/package.json', 'tools/ci/setup-rust.sh', '../rustup.json']) {
    assert.throws(() => check(pins[3], { diff: { files: [{ ...file, filename }] } }), /Unknown manifest/);
  }
});

test('only a newer stable version may change, including when it also occurs in a URL', () => {
  for (const version of ['1.29.3', '1.29.2', '1.9.99', '2.0', '2.0.0-beta', '2.0.0.0', '2.0.01',
    '2.0.+1', '2.0.4294967296', '2.0.0/other', '2.0.0\\nfile=other']) {
    assert.throws(() => check(['rustup', 'rustup', '1.29.3', version]), /newer|stable release/);
  }
  for (const pin of pins) {
    for (const edit of [
      text => text.replace('original', 'different'),
      text => text.replace(pin[2], pin[3]),
      text => text + '\n',
    ]) {
      assert.throws(() => check(pin, { edit }), /Only the version/);
    }
  }
});
