import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const workflow = readFileSync(new URL('../../.github/workflows/cancel-stale-ci.yml', import.meta.url), 'utf8');
const script = workflow.match(/^          script: \|\n((?: {12}.*\n|\n)+)/m)[1];
const AsyncFunction = (async () => {}).constructor;
const cleanup = new AsyncFunction('context', 'github', 'core', script);
const repo = { owner: 'owner', repo: 'repo' };
const prefix = 'gh-readonly-queue/main/';
const trigger = { workflow_id: 5, run_number: 10, head_sha: 'current', head_branch: prefix + 'pr-1-base' };
const run = (id, changes) => ({ ...trigger, id, run_number: id, head_sha: 'old-' + id, ...changes });

async function exercise({ queued = [], running = [], live = ['current'], cancel = () => {} }) {
  const actions = {
    listWorkflowRuns() {},
    async cancelWorkflowRun({ run_id }) { cancel(run_id); },
  };
  const git = {
    async listMatchingRefs({ ref }) {
      assert.equal(ref, 'heads/' + prefix);
      return { data: live.map(sha => ({ object: { sha } })) };
    },
  };
  const github = {
    rest: { actions, git },
    async paginate(method, { workflow_id, event, status }) {
      assert.equal(method, actions.listWorkflowRuns);
      assert.deepEqual([workflow_id, event], ['ci.yml', 'merge_group']);
      return { queued, in_progress: running }[status];
    },
  };
  await cleanup({ repo, payload: { workflow_run: trigger } }, github, { info() {}, notice() {} });
}

test('only older main queue runs whose commits disappeared are canceled, once per run', async () => {
  const canceled = [];
  await exercise({
    queued: [
      run(1), run(2, { head_branch: prefix + 'pr-2-other', head_sha: 'still-live' }),
      run(3, { head_branch: 'gh-readonly-queue/release/pr-3-base' }),
      run(4, { workflow_id: 6 }), run(5, { head_sha: null }), run(10), run(11),
    ],
    running: [run(1), run(6, { head_branch: prefix + 'pr-1-oldbase' }), run(7, { head_sha: 'current' })],
    live: ['current', 'still-live'],
    cancel: id => canceled.push(id),
  });
  assert.deepEqual(canceled, [1, 6]);
});

test('a delayed request cannot cancel anything once its own commit leaves the queue', async () => {
  for (const live of [[], ['replacement']]) {
    await exercise({ queued: [run(1)], live, cancel: assert.fail });
  }
});

test('a run finishing during cancellation does not block the next one', async () => {
  const canceled = [];
  await exercise({
    running: [run(1), run(2)],
    cancel(id) {
      if (id === 1) throw Object.assign(new Error(), { status: 409 });
      canceled.push(id);
    },
  });
  assert.deepEqual(canceled, [2]);
});
