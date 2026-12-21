/* global console */
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const scratch = mkdtempSync(join(tmpdir(), 'collectives hook-check-'));
const work = join(scratch, 'work');
const remote = join(scratch, 'remote.git');
const clone = join(scratch, 'clone');
const fixtureEnv = { ...process.env };
for (const name of Object.keys(fixtureEnv)) {
  if (name.startsWith('GIT_')) delete fixtureEnv[name];
}
const runnerGitContext = Object.fromEntries(
  ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_CONFIG_GLOBAL', 'GIT_CONFIG_NOSYSTEM', 'GIT_CONFIG_COUNT']
    .filter((name) => process.env[name])
    .map((name) => [name, process.env[name]]),
);
mkdirSync(work);

function run(command, args, cwd = work, env = fixtureEnv) {
  const result = spawnSync(command, args, { cwd, encoding: 'utf8', shell: false, env });
  if (result.error) throw result.error;
  return result;
}
function git(args, cwd = work) {
  const result = run('git', args, cwd);
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
}
function gitDiagnostic(args, cwd = work) {
  const result = run('git', args, cwd);
  const output = `${result.stdout ?? ''}${result.stderr ?? ''}`.trim();
  return `exit ${result.status ?? 1}: ${output || '<no output>'}`;
}
function commit(message) {
  git(['add', '--all']);
  git(['update-index', '--chmod=+x', '.githooks/pre-push']);
  git(['-c', 'commit.gpgsign=false', 'commit', '-qm', message]);
}

try {
  git(['init', '--bare', '--initial-branch=main', remote], scratch);
  git(['init', '--initial-branch=main']);
  git(['config', 'user.name', 'Collectives hook fixture']);
  git(['config', 'user.email', 'hooks@example.invalid']);
  git(['remote', 'add', 'origin', remote]);
  mkdirSync(join(work, '.githooks'));
  mkdirSync(join(work, 'scripts/git'), { recursive: true });
  for (const name of ['install-hooks.mjs', 'pre-push.mjs']) {
    copyFileSync(join(root, 'scripts/git', name), join(work, 'scripts/git', name));
  }
  copyFileSync(join(root, '.githooks/pre-push'), join(work, '.githooks/pre-push'));
  writeFileSync(join(work, '.gitattributes'), '.githooks/* text eol=lf\n');
  writeFileSync(join(work, 'package.json'), JSON.stringify({
    private: true,
    type: 'module',
    scripts: {
      'fmt:check': 'node fmt-check.mjs',
      lint: 'node lint.mjs',
      'hooks:install': 'node scripts/git/install-hooks.mjs',
    },
  }));
  writeFileSync(
    join(work, 'fmt-check.mjs'),
    [
      "import { readFileSync } from 'node:fs';",
      "import process from 'node:process';",
      "const src = readFileSync('fixture.rs', 'utf8');",
      "if (src.includes('let  unformatted')) {",
      "  process.stderr.write('Diff in fixture.rs: unformatted spacing\\n');",
      '  process.exitCode = 1;',
      '}',
      '',
    ].join('\n'),
  );
  writeFileSync(
    join(work, 'lint.mjs'),
    [
      "import { readFileSync } from 'node:fs';",
      "import process from 'node:process';",
      "const src = readFileSync('fixture.rs', 'utf8');",
      "if (src.includes('let unused')) {",
      "  process.stderr.write('error: unused variable: `unused` (clippy::unused_variables, -D warnings)\\n');",
      '  process.exitCode = 1;',
      '}',
      '',
    ].join('\n'),
  );
  writeFileSync(join(work, 'fixture.rs'), 'pub fn sample() -> i32 {\n    let  unformatted = 1;\n    unformatted\n}\n');

  const installed = run(process.execPath, ['scripts/git/install-hooks.mjs']);
  assert.equal(installed.status, 0, installed.stderr);
  assert.match(installed.stdout, /Git pre-push checks installed/, [
    'Hook installer did not install the fixture hook.',
    `Expected root: ${work}`,
    `Git root before install: ${gitDiagnostic(['rev-parse', '--show-toplevel'])}`,
    `Inherited Git context: ${JSON.stringify(runnerGitContext)}`,
    `stdout:\n${installed.stdout}`,
    `stderr:\n${installed.stderr}`,
  ].join('\n'));
  assert.equal(git(['config', '--local', '--get', 'core.hooksPath']), '.githooks');

  const direct = run(process.execPath, ['scripts/git/pre-push.mjs']);
  assert.notEqual(direct.status, 0, [
    'Direct pre-push check unexpectedly passed the unformatted fixture.',
    `stdout:\n${direct.stdout}`,
    `stderr:\n${direct.stderr}`,
  ].join('\n'));
  assert.match(direct.stdout + direct.stderr, /unformatted spacing/);

  commit('fixture: format error');
  const formatError = run('git', ['push', 'origin', 'main'], work, {
    ...fixtureEnv,
    GIT_TRACE: '1',
    GIT_TRACE_SETUP: '1',
  });
  assert.notEqual(formatError.status, 0, [
    `Expected unformatted push to fail; git exited ${formatError.status}.`,
    `Git: ${gitDiagnostic(['--version'])}`,
    `Repository root: ${gitDiagnostic(['rev-parse', '--show-toplevel'])}`,
    `core.hooksPath: ${gitDiagnostic(['config', '--show-origin', '--get-all', 'core.hooksPath'])}`,
    `Tracked hook: ${gitDiagnostic(['ls-files', '--stage', '.githooks/pre-push'])}`,
    `Git context environment: ${JSON.stringify(runnerGitContext)}`,
    `Installer stdout:\n${installed.stdout}`,
    `stdout:\n${formatError.stdout}`,
    `stderr:\n${formatError.stderr}`,
  ].join('\n'));
  assert.match(formatError.stdout + formatError.stderr, /unformatted spacing/);
  assert.notEqual(run('git', ['--git-dir', remote, 'rev-parse', '--verify', 'refs/heads/main']).status, 0);

  writeFileSync(join(work, 'fixture.rs'), 'pub fn sample() -> i32 {\n    let unused = 1;\n    0\n}\n');
  commit('fixture: lint warning');
  const lintError = run('git', ['push', 'origin', 'main']);
  assert.notEqual(lintError.status, 0);
  assert.match(lintError.stdout + lintError.stderr, /unused variable/);
  assert.notEqual(run('git', ['--git-dir', remote, 'rev-parse', '--verify', 'refs/heads/main']).status, 0);

  writeFileSync(join(work, 'fixture.rs'), 'pub fn sample() -> i32 {\n    let used = 1;\n    used\n}\n');
  commit('fixture: clean');
  const clean = run('git', ['push', 'origin', 'main']);
  assert.equal(clean.status, 0, clean.stdout + clean.stderr);
  assert.equal(git(['--git-dir', remote, 'rev-parse', 'refs/heads/main']), git(['rev-parse', 'HEAD']));

  git(['clone', remote, clone], scratch);
  const reinstall = run(process.execPath, ['scripts/git/install-hooks.mjs'], clone);
  assert.equal(reinstall.status, 0, reinstall.stderr);
  assert.equal(git(['config', '--local', '--get', 'core.hooksPath'], clone), '.githooks');
  assert.ok(git(['ls-files', '--stage', '.githooks/pre-push'], clone).startsWith('100755'));
  assert.ok(!readFileSync(join(clone, '.githooks/pre-push'), 'utf8').includes('\r'));

  git(['config', '--local', 'core.hooksPath', 'custom-hooks'], clone);
  const preserved = run(process.execPath, ['scripts/git/install-hooks.mjs'], clone);
  assert.notEqual(preserved.status, 0);
  assert.equal(git(['config', '--local', '--get', 'core.hooksPath'], clone), 'custom-hooks');

  const archive = join(scratch, 'source-archive');
  mkdirSync(join(archive, 'scripts/git'), { recursive: true });
  copyFileSync(join(root, 'scripts/git/install-hooks.mjs'), join(archive, 'scripts/git/install-hooks.mjs'));
  const skippedArchive = run(process.execPath, ['scripts/git/install-hooks.mjs'], archive);
  assert.equal(skippedArchive.status, 0, skippedArchive.stderr);
  assert.match(skippedArchive.stdout, /not a Git checkout root/);

  console.log(JSON.stringify({
    status: 'pass',
    formatErrorBlocked: true,
    lintErrorBlocked: true,
    cleanPushPassed: true,
    freshCloneInstalled: true,
    executable: true,
    lf: true,
    existingHooksPreserved: true,
    sourceArchiveSkipped: true,
  }, null, 2));
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
