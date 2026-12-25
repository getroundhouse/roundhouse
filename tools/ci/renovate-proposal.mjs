// Read only the proposed version from the PR. Paths and commands come from the base checkout.
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

function agent(name, topic) {
  return {
    name, kind: 'agent', file: `crates/agents/src/${name}/package.json`,
    branch: major => `renovate/agent-cli-${topic}-${major}.x`,
  };
}

const manifests = [
  agent('antigravity', 'antigravity-cli'),
  agent('claude', 'anthropic-ai-claude-code'),
  agent('codex', 'openai-codex'),
  { name: 'rustup', kind: 'rustup', file: 'tools/ci/rustup.json', branch: () => 'renovate/rustup' },
];

function release(text) {
  const { version } = JSON.parse(text);
  if (typeof version !== 'string' || !/^(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}$/.test(version) ||
      version.split('.').some(n => Number(n) > 0xffffffff)) {
    throw new Error('Expected a stable release such as 1.2.3');
  }
  return version;
}

export function proposal(branch, comparison, readBase, readBlob) {
  const { files, total_commits: commits } = comparison;
  if (commits !== 1 || files.length !== 1 || files[0].status !== 'modified') {
    throw new Error('Expected one commit modifying one manifest');
  }
  const target = manifests.find(m => m.file === files[0].filename);
  if (!target) throw new Error('Unknown manifest');

  const original = readBase(target.file);
  const proposed = readBlob(files[0].sha);
  const current = release(original);
  const version = release(proposed);
  if (version.localeCompare(current, 'en', { numeric: true }) <= 0) {
    throw new Error(`Expected a release newer than ${current}`);
  }
  if (proposed !== original.replace(`"version": "${current}"`, `"version": "${version}"`)) {
    throw new Error('Only the version may change');
  }
  if (branch !== target.branch(version.split('.')[0])) {
    throw new Error('Renovate branch does not match the manifest and release');
  }
  return { kind: target.kind, name: target.name, file: target.file, version };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { GITHUB_REPOSITORY, GITHUB_HEAD_REF, BASE, HEAD, GITHUB_OUTPUT } = process.env;
  const api = endpoint => JSON.parse(execFileSync('gh', ['api', `repos/${GITHUB_REPOSITORY}/${endpoint}`]));
  const update = proposal(GITHUB_HEAD_REF, api(`compare/${BASE}...${HEAD}`),
    file => readFileSync(file, 'utf8'),
    sha => Buffer.from(api('git/blobs/' + sha).content, 'base64').toString());
  for (const [key, value] of Object.entries(update)) appendFileSync(GITHUB_OUTPUT, `${key}=${value}\n`);
}
