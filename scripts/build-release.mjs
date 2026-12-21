import { spawn } from 'node:child_process';
import console from 'node:console';
import { copyFile, mkdir, readFile, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const packagePath = path.join(root, 'package.json');
const gpuiCargoPath = path.join(root, 'crates', 'collectives-gpui', 'Cargo.toml');
const coreCargoPath = path.join(root, 'src-tauri', 'Cargo.toml');

function readPackageVersion(manifest) {
  const match = manifest.match(/^\[package\]\r?\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m);
  if (!match) return null;
  const versionMatch = match[1].match(/^version\s*=\s*"([^"]+)"\s*$/m);
  return versionMatch ? versionMatch[1] : null;
}

const packageJson = JSON.parse(await readFile(packagePath, 'utf8'));
const gpuiManifest = await readFile(gpuiCargoPath, 'utf8');
const coreManifest = await readFile(coreCargoPath, 'utf8');
const version = packageJson.version;

if (!/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error(`Expected a release version in x.y.z format, received: ${version}`);
}
const gpuiVersion = readPackageVersion(gpuiManifest);
const coreVersion = readPackageVersion(coreManifest);
if (gpuiVersion !== version || coreVersion !== version) {
  throw new Error(
    `App versions do not match (package.json=${version}, crates/collectives-gpui/Cargo.toml=${gpuiVersion}, src-tauri/Cargo.toml=${coreVersion}). Sync all three before building.`,
  );
}

const changelog = await readFile(path.join(root, 'CHANGELOG.md'), 'utf8');
const sections = Array.from(changelog.matchAll(/^## \[([^\]]+)\].*$/gm));
const sectionIndex = sections.findIndex((section) => section[1] === version);
if (sectionIndex < 0) {
  throw new Error(`Add a ## [${version}] entry to CHANGELOG.md before building this release.`);
}
const releaseChangelog = '# Changelog\n\n' + changelog.slice(
  sections[sectionIndex].index,
  sections[sectionIndex + 1]?.index ?? changelog.length,
).trim() + '\n';

const build = spawn('cargo', ['build', '--release', '-p', 'collectives-gpui'], {
  cwd: root,
  stdio: 'inherit',
  shell: false,
});
const exitCode = await new Promise((resolve, reject) => {
  build.once('error', reject);
  build.once('exit', (code, signal) => {
    if (signal) reject(new Error(`Cargo build stopped by ${signal}`));
    else resolve(code ?? 1);
  });
});
if (exitCode !== 0) process.exit(exitCode);

const releaseDir = path.join(root, 'release', version);
const binaryName = process.platform === 'win32' ? 'collectives-gpui.exe' : 'collectives-gpui';
const binaryPath = path.join(root, 'target', 'release', binaryName);
await stat(binaryPath);
await mkdir(releaseDir, { recursive: true });
const executableName = `Collective-${version}${process.platform === 'win32' ? '.exe' : ''}`;
await copyFile(binaryPath, path.join(releaseDir, executableName));
await writeFile(path.join(releaseDir, 'changelog.md'), releaseChangelog, 'utf8');
console.log(`Release files for Collective ${version} are in ${releaseDir}`);
