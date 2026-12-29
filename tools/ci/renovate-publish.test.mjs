import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const workflow = readFileSync(new URL('../../.github/workflows/renovate-refresh.yml', import.meta.url), 'utf8');
const job = workflow.split('\n  auto-merge:\n')[1];
// The job condition uses comparisons and startsWith, shared here with the Actions expression.
const condition = job.match(/^    if: >-\n((?: {6}.*\n)+)/m)[1];
const eligible = new Function('github', 'startsWith', 'return (' + condition + ')');
const startsWith = (value, prefix) => value.toLowerCase().startsWith(prefix.toLowerCase());

function event() {
  return {
    actor: 'roundhouse-bot[bot]',
    head_ref: 'renovate/agent-cli-anthropic-ai-claude-code-2.x',
    event: {
      action: 'synchronize', before: 'proposal', after: 'refreshed',
      pull_request: {
        user: { login: 'renovate[bot]' }, draft: false, auto_merge: null,
        base: { repo: { id: 1 } }, head: { repo: { id: 1 }, sha: 'refreshed' },
      },
    },
  };
}

test('only the bot push to a Renovate agent PR can request auto-merge', () => {
  assert.equal(eligible(event(), startsWith), true);
  for (const change of [
    g => g.actor = 'renovate[bot]',
    g => g.actor = 'developer',
    g => g.head_ref = 'renovate/rustup',
    g => g.head_ref = 'topic',
    g => g.event.action = 'opened',
    g => g.event.action = 'reopened',
    g => g.event.pull_request.user.login = 'developer',
    g => g.event.pull_request.head.repo.id = 2,
    g => g.event.pull_request.head.sha = 'proposal',
    g => g.event.pull_request.draft = true,
    g => g.event.pull_request.auto_merge = {},
  ]) {
    const github = event();
    change(github);
    assert.equal(eligible(github, startsWith), false, String(change));
  }
});

test('the auto-merge request requires the SHA of the push even if the branch has moved again', () => {
  assert.match(job, /HEAD: \$\{\{ github\.event\.after \}\}/);
  assert.match(job, /\$head: GitObjectID!/);
  assert.match(job, /expectedHeadOid: \$head/);
  assert.match(job, /-f head="\$HEAD"/);
});
