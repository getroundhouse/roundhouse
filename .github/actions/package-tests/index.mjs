import { execFileSync, spawn } from 'node:child_process';
import { availableParallelism } from 'node:os';

const DIR = 'tools/package';
const DISCOVER = `
import collections, json, unittest
def walk(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from walk(item)
        else:
            yield f"{item.__class__.__module__}.{item.__class__.__qualname__}"
counts = collections.Counter(walk(unittest.defaultTestLoader.discover(${JSON.stringify(DIR)})))
print(json.dumps(sorted(counts, key=lambda cls: (-counts[cls], cls))))
`;

function discoverClasses() {
  const raw = execFileSync('python3', ['-c', DISCOVER], { encoding: 'utf8' });
  const classes = JSON.parse(raw);
  if (classes.length === 0) {
    throw new Error(`no tests found in ${DIR}`);
  }
  return classes;
}

function runClass(cls) {
  return new Promise((resolve, reject) => {
    const child = spawn('python3', ['-m', 'unittest', '-v', cls], { cwd: DIR });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (chunk) => { stdout += chunk; });
    child.stderr.on('data', (chunk) => { stderr += chunk; });
    child.on('error', reject);
    child.on('close', (code) => resolve({ cls, code: code ?? 1, stdout, stderr }));
  });
}

const classes = discoverClasses();
const limit = Math.min(availableParallelism(), classes.length);
const queue = [...classes];
let failed = false;

async function worker() {
  while (queue.length > 0) {
    const cls = queue.shift();
    const { code, stdout, stderr } = await runClass(cls);
    if (stdout) process.stdout.write(stdout);
    if (stderr) process.stderr.write(stderr);
    if (code !== 0) failed = true;
  }
}

await Promise.all(Array.from({ length: limit }, worker));
if (failed) process.exit(1);
