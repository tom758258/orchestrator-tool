import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

// Consolidate upstream notices without discarding distinct copyright text.
// The locked build-input scope is conservative, not a binary-content audit.
const root = fileURLToPath(new URL('..', import.meta.url));
if (process.argv.length !== 3) throw new Error('Usage: node scripts/copy-third-party-notices.mjs OUTPUT_DIR');
const output = resolve(process.argv[2]);
const licenses = join(output, 'licenses');
const noticeName = /^(licen[cs]es?|copying|notices?|copyrights?|authors|patents|unlicense|third[-_ ]party)([._ -]|$)/i;
const licenseDir = /^licen[cs]es?$/i;
const portable = path => path.split(sep).join('/');
const fixedNotices = new Map([
  ['echarts-6.1.0/LICENSE', 'echarts-6.1.0/LICENSE'],
  ['echarts-6.1.0/NOTICE', 'echarts-6.1.0/NOTICE'],
  ['echarts-6.1.0/licenses/LICENSE-d3', 'echarts-6.1.0/licenses/LICENSE-d3'],
  ['rolldown-1.2.5/LICENSE-modulepreload-polyfill', 'rolldown-1.2.5/LICENSE-modulepreload-polyfill'],
  ['rust/selectors-0.41.0/upstream/LICENSE-MPL-2.0.txt', 'MPL-2.0.txt'],
]);
const documents = new Map();
const decoder = new TextDecoder('utf-8', { fatal: true });

function register(content, origin, fixedPath) {
  // Keep the original bytes (including line endings and any BOM). Reject
  // unexpected non-text input instead of corrupting or silently omitting it.
  try { decoder.decode(content); }
  catch { throw new Error(`Non-UTF-8 notice: ${origin}; review before packaging`); }
  const hash = createHash('sha256').update(content).digest('hex');
  const previous = documents.get(hash);
  if (previous && !previous.content.equals(content)) throw new Error(`Notice hash collision: ${origin}`);
  if (!previous) documents.set(hash, { content, fixedPath });
  const file = documents.get(hash).fixedPath;
  return file ? `licenses/${file}` : `SHA256 ${hash}`;
}

function collectNotices(source, declaredFile) {
  const files = new Set();
  function visit(dir, inLicenseDir = false) {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory() && !['node_modules', '.git'].includes(entry.name)) {
        visit(path, inLicenseDir || licenseDir.test(entry.name));
      } else if (entry.isFile() && (inLicenseDir || noticeName.test(entry.name))) {
        files.add(relative(source, path));
      }
    }
  }
  visit(source);
  if (declaredFile) {
    const path = resolve(source, declaredFile);
    const rel = relative(source, path);
    if (isAbsolute(rel) || rel === '..' || rel.startsWith(`..${sep}`) || !statSync(path).isFile()) {
      throw new Error(`Invalid declared license file: ${declaredFile}`);
    }
    files.add(rel);
  }
  const empty = [];
  const notices = new Map();
  for (const rel of [...files].sort()) {
    const content = readFileSync(join(source, rel));
    if (content.length === 0) empty.push(portable(rel));
    else notices.set(portable(rel), content);
  }
  return { notices, empty };
}

function rustPackages(manifest) {
  const metadata = JSON.parse(execFileSync('cargo', [
    'metadata', '--locked', '--format-version', '1', '--filter-platform',
    'x86_64-pc-windows-msvc', '--manifest-path', manifest,
  ], { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, stdio: ['ignore', 'pipe', 'inherit'] }));
  const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]));
  const pending = [metadata.resolve.root];
  const seen = new Set();
  while (pending.length) {
    const id = pending.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    const node = nodes.get(id);
    if (!node) throw new Error(`Missing Cargo resolve node: ${id}`);
    // Include normal and build dependencies; exclude dev-only edges.
    for (const dep of node.deps) {
      if (dep.dep_kinds.some(({ kind }) => kind !== 'dev')) pending.push(dep.pkg);
    }
  }
  return metadata.packages.filter(pkg => seen.has(pkg.id) && pkg.source);
}

// Fixed upstream documents remain separate, and identical collected text
// points to them rather than appearing again in the consolidated file.
const fixedContents = new Map();
for (const [rel, target] of fixedNotices) {
  const path = join(root, 'licenses', rel);
  if (!existsSync(path) || !statSync(path).isFile() || statSync(path).size === 0) {
    throw new Error(`Missing or empty required upstream notice: ${rel}`);
  }
  const content = readFileSync(path);
  fixedContents.set(target, content);
  register(content, rel, target);
}

const index = [
  'Orchestrator Tool - Collected third-party licenses and notices',
  'Windows x64 Cargo normal/build dependency graphs, installed npm non-dev lock entries, and Vite/Rolldown runtime contributors.',
  'This conservative collection can include build-only inputs and is not a list of linked binary contents.',
  'Each original notice path points to an exact-byte text block below (SHA256) or a separate upstream file.',
  'Identical notice bytes are stored once; distinct copyright and license text is retained.',
  'Version-specific supplemental Rust notices use the upstream/ path prefix; see THIRD_PARTY_NOTICES.txt.',
  'Review any missing or empty notice against upstream before distributing.',
  '',
];
function record(name, declaredLicense, source, origin, { notices, empty }) {
  index.push(name, `  Declared license: ${declaredLicense || 'not declared'}`, `  Source: ${source}`, `  Package path: ${origin}`,
    `  Notice files: ${notices.size || 'NONE FOUND - review upstream'}`);
  for (const [rel, content] of [...notices].sort(([a], [b]) => a.localeCompare(b))) {
    index.push(`  ${rel} -> ${register(content, `${origin}/${rel}`)}`);
  }
  for (const rel of empty) {
    index.push(`  Empty notice omitted: ${rel} - review upstream`);
    console.warn(`Empty packaged notice omitted: ${name}: ${rel}; review upstream.`);
  }
  index.push('');
  if (!notices.size) console.warn(`No packaged notice files found: ${name}; review upstream.`);
}

const crates = new Map();
for (const manifest of ['crates/orchestrator-tool-cli/Cargo.toml', 'apps/desktop/src-tauri/Cargo.toml']) {
  for (const pkg of rustPackages(join(root, manifest))) crates.set(pkg.id, pkg);
}
for (const pkg of [...crates.values()].sort((a, b) => a.id.localeCompare(b.id))) {
  const origin = `rust/${pkg.name}-${pkg.version}`;
  const result = collectNotices(dirname(pkg.manifest_path), pkg.license_file);
  const upstream = join(root, 'licenses', origin, 'upstream');
  if (existsSync(upstream)) {
    const files = readdirSync(upstream, { withFileTypes: true });
    if (!files.length) throw new Error(`Empty supplemental notice directory: ${pkg.name} ${pkg.version}`);
    for (const file of files) {
      const rel = `upstream/${file.name}`;
      const original = join(upstream, file.name);
      if (!file.isFile() || statSync(original).size === 0) {
        throw new Error(`Invalid supplemental notice: ${pkg.name} ${pkg.version}/${file.name}`);
      }
      const content = readFileSync(original);
      const previous = result.notices.get(rel);
      if (previous && !previous.equals(content)) {
        throw new Error(`Conflicting supplemental notice: ${pkg.name} ${pkg.version}/${file.name}`);
      }
      result.notices.set(rel, content);
    }
  }
  const source = pkg.source === 'registry+https://github.com/rust-lang/crates.io-index'
    ? `https://crates.io/api/v1/crates/${pkg.name}/${pkg.version}/download` : pkg.source;
  record(`Rust ${pkg.name} ${pkg.version}`, pkg.license || (pkg.license_file ? 'see declared license file' : null), source, origin, result);
}

const desktop = join(root, 'apps/desktop');
const lock = JSON.parse(readFileSync(join(desktop, 'package-lock.json'), 'utf8'));
// HTML-entry builds can embed the Vite modulepreload polyfill and Rolldown
// interop helpers even though the tools are devDependencies.
const runtimeContributors = new Set(['node_modules/vite', 'node_modules/rolldown']);
for (const [path, pkg] of Object.entries(lock.packages).sort(([a], [b]) => a.localeCompare(b))) {
  if (!path || (pkg.dev && !runtimeContributors.has(path))) continue;
  const installed = join(desktop, path);
  if (pkg.optional && !existsSync(installed)) continue;
  const manifest = JSON.parse(readFileSync(join(installed, 'package.json'), 'utf8'));
  if (manifest.version !== pkg.version) throw new Error(`Installed npm version differs from lock: ${path}`);
  record(`npm ${manifest.name} ${pkg.version}`, pkg.license || manifest.license, pkg.resolved || 'see package-lock.json',
    `npm/${path.replace(/^node_modules\//, '')}`, collectNotices(installed));
}

// build-all.ps1 already clears the distribution. Refuse stale license trees
// when invoked directly rather than leaving old per-package files in place.
if (existsSync(licenses) && readdirSync(licenses).length) throw new Error('Use a clean output licenses directory');
mkdirSync(licenses, { recursive: true });
for (const name of ['LICENSE', 'THIRD_PARTY_NOTICES.txt']) copyFileSync(join(root, name), join(output, name));
for (const [target, content] of fixedContents) {
  const path = join(licenses, target);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}
const blocks = [Buffer.from(index.join('\n') + '\n\n--- Original notice texts ---\n')];
for (const [hash, { content, fixedPath }] of documents) {
  if (fixedPath) continue;
  blocks.push(Buffer.from(`\n--- SHA256 ${hash} (${content.length} bytes) ---\n`), content, Buffer.from('\n'));
}
writeFileSync(join(licenses, 'THIRD_PARTY_LICENSES.txt'), Buffer.concat(blocks));
