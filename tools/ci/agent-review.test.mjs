// Run the script the agent review workflow runs, which has no checkout to import a module from.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const workflow = readFileSync(new URL('../../.github/workflows/agent-review.yml', import.meta.url), 'utf8');
const script = workflow.match(/^          script: \|\n((?: {12}.*\n|\n)+)/m)[1];
const AsyncFunction = (async () => {}).constructor;
const collect = new AsyncFunction('context', 'github', script);
const folders = ['acp', 'antigravity', 'claude', 'codex', 'jsonrpc'];

// `pins` maps a ref to each agent's version there. `issues` are the open issues the workflow itself opened.
async function run({ pins, issues = [] }) {
  const context = { repo: { owner: 'owner', repo: 'repo' }, sha: 'head', payload: { before: 'base' } };
  const writes = [];
  const listed = [];
  const github = {
    paginate: async (method, params) => (await method(params)).data,
    rest: {
      issues: {
        listForRepo(params) {
          listed.push(params);
          return { data: issues };
        },
        create(params) { writes.push({ create: params }); },
        update(params) { writes.push({ update: params }); },
      },
      repos: {
        getContent({ path, ref }) {
          if (path === 'crates/agents/src') {
            assert.equal(ref, 'head');
            return { data: [...folders.map(name => ({ name, type: 'dir' })), { name: 'lib.rs', type: 'file' }] };
          }
          const version = pins[ref]?.[path.split('/')[3]];
          if (!version) throw Object.assign(Error('Not Found'), { status: 404 });
          const content = Buffer.from(JSON.stringify({ version, platforms: {} })).toString('base64');
          return { data: { content } };
        },
      },
    },
  };
  await collect(context, github);
  assert.deepEqual(listed.map(p => [p.state, p.creator]), [['open', 'github-actions[bot]']]);
  return writes;
}

const main = { claude: '2.1.347', codex: '0.177.4', antigravity: '1.5.32' };
const state = body => JSON.parse(body.match(/^<!-- roundhouse-agent-updates (.*) -->/)[1]);

test('the first update since a review opens an issue from the version it replaced', async () => {
  const writes = await run({ pins: { base: main, head: { ...main, claude: '2.1.351' } } });
  assert.equal(writes.length, 1);
  const { create } = writes[0];
  assert.equal(create.title, 'Review what changed in the agent CLIs');
  assert.deepEqual(create.labels, ['kind/task', 'area/agents']);
  assert.deepEqual(state(create.body), { claude: '2.1.347' });
  assert.match(create.body, /capture_claude_fixture\.py/);
  assert.match(create.body, /^- \*\*Claude Code\*\* 2\.1\.347 → 2\.1\.351: \[what's new\]\(https:\/\/github\.com\/anthropics\/claude-code\/blob\/main\/CHANGELOG\.md\)$/m);
  assert.doesNotMatch(create.body, /Codex|Antigravity/);
});

test('later updates keep where the review starts and move where it ends', async () => {
  const first = (await run({ pins: { base: main, head: { ...main, claude: '2.1.351' } } }))[0].create;
  const issue = { number: 7, body: first.body };
  const later = { ...main, claude: '2.1.355', antigravity: '1.5.40' };
  const writes = await run({ issues: [issue], pins: { base: { ...main, claude: '2.1.351' }, head: later } });
  assert.equal(writes.length, 1);
  const { update } = writes[0];
  assert.equal(update.issue_number, 7);
  assert.deepEqual(state(update.body), { antigravity: '1.5.32', claude: '2.1.347' });
  assert.match(update.body, /^- \*\*Claude Code\*\* 2\.1\.347 → 2\.1\.355: /m);
  assert.match(update.body, /^- \*\*Antigravity\*\* 1\.5\.32 → 1\.5\.40: \[what's new\]\(https:\/\/github\.com\/google-antigravity\/antigravity-cli\/releases\)$/m);

  // Running again on the same push, or on a later refresh that changes only hashes, writes nothing.
  const settled = { number: 7, body: update.body };
  assert.deepEqual(await run({ issues: [settled], pins: { base: { ...main, claude: '2.1.351' }, head: later } }), []);
  assert.deepEqual(await run({ issues: [settled], pins: { base: later, head: later } }), []);
});

test('a change that leaves every version alone opens no issue', async () => {
  assert.deepEqual(await run({ pins: { base: main, head: main } }), []);
});

test('an agent added since the last push has nothing to review until its first update', async () => {
  const added = { ...main, newcomer: '1.0.0' };
  folders.push('newcomer');
  try {
    assert.deepEqual(await run({ pins: { base: main, head: added } }), []);
    const { create } = (await run({ pins: { base: added, head: { ...added, newcomer: '1.1.0' } } }))[0];
    assert.match(create.body, /^- \*\*newcomer\*\* 1\.0\.0 → 1\.1\.0$/m);
  } finally {
    folders.pop();
  }
});

test('a pull request carrying the marker is not mistaken for the issue', async () => {
  const pull = { number: 3, body: '<!-- roundhouse-agent-updates {} -->', pull_request: {} };
  const writes = await run({ issues: [pull], pins: { base: main, head: { ...main, codex: '0.178.0' } } });
  assert.equal(writes.length, 1);
  assert.ok(writes[0].create);
  assert.doesNotMatch(writes[0].create.body, /capture_claude_fixture\.py/);
});
