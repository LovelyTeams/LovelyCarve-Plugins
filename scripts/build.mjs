// Builds the plugin workspace (plugins/Cargo.toml): the lc-plugin-host loader
// and every plugin library (a workspace member whose [lib] is a cdylib). Each
// library is then copied into its crate directory under the platform file name
// (linuxinfo → linuxinfo.dll / liblinuxinfo.so / liblinuxinfo.dylib), and
// `lc-plugin-host --describe` writes the package descriptor the plugin declares
// in code beside it as plugin.json. Development discovery of the repository
// plugins/ directory, the release bundle and .lcpkg packages see the same
// package layout.
//
//   bun scripts/build.mjs            # debug build
//   bun scripts/build.mjs --release  # release build (bundles, packs)
//   bun scripts/build.mjs --plugin linuxinfo # one library, keep an active host running
//
// Always build from the committed plugin lockfile.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

function fail(message) {
  console.error(`[build-plugins] ${message}`);
  process.exit(1);
}

const release = process.argv.includes('--release');
const workspace = fileURLToPath(new URL('..', import.meta.url));

// The plugin crates: workspace members whose [lib] is a cdylib.
const crates = [];
for (const entry of readdirSync(workspace, { withFileTypes: true })) {
  const manifestPath = join(workspace, entry.name, 'Cargo.toml');
  if (!entry.isDirectory() || !existsSync(manifestPath)) continue;
  const manifest = Bun.TOML.parse(readFileSync(manifestPath, 'utf8'));
  const types = manifest.lib?.['crate-type'];
  if (!Array.isArray(types) || !types.includes('cdylib')) continue;
  if (typeof manifest.lib?.name !== 'string' || typeof manifest.package?.name !== 'string') {
    fail(`${manifestPath}: a plugin crate needs a package name and [lib] name`);
  }
  crates.push({ directory: entry.name, packageName: manifest.package.name, library: manifest.lib.name });
}

const cargoArgs = ['build', '--locked', '--manifest-path', join(workspace, 'Cargo.toml')];
const pluginIndex = process.argv.indexOf('--plugin');
const selected = pluginIndex === -1 ? null : process.argv[pluginIndex + 1];
if (pluginIndex !== -1) {
  const crate = crates.find((candidate) => candidate.directory === selected);
  if (!selected || crate === undefined) fail('--plugin requires a plugin crate directory name');
  cargoArgs.push('--package', crate.packageName);
}
if (release) cargoArgs.push('--release');

const build = spawnSync('cargo', cargoArgs, { stdio: 'inherit' });
if (build.status !== 0) process.exit(build.status ?? 1);

const output = join(workspace, 'target', release ? 'release' : 'debug');
const [prefix, suffix] =
  process.platform === 'win32' ? ['', '.dll'] : process.platform === 'darwin' ? ['lib', '.dylib'] : ['lib', '.so'];
// A --plugin build leaves the loader alone (a running app may hold it open),
// so describing uses the one the last full build produced.
const loader = join(output, process.platform === 'win32' ? 'lc-plugin-host.exe' : 'lc-plugin-host');
if (!existsSync(loader)) fail(`${loader} is missing; build the whole workspace once without --plugin`);

let staged = 0;
for (const crate of crates) {
  if (selected !== null && crate.directory !== selected) continue;
  const fileName = `${prefix}${crate.library}${suffix}`;
  const built = join(output, fileName);
  if (!existsSync(built)) fail(`${built} was not built`);
  const library = join(workspace, crate.directory, fileName);
  copyFileSync(built, library);
  const described = spawnSync(loader, ['--describe', '--library', library], {
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
  });
  if (described.status !== 0) fail(`describing ${library} failed:\n${described.stderr}`);
  const descriptor = JSON.parse(described.stdout);
  if (typeof descriptor.id !== 'string' || descriptor.library !== crate.library) {
    fail(`${library} reported an unexpected descriptor`);
  }
  writeFileSync(join(workspace, crate.directory, 'plugin.json'), described.stdout);
  // Packages before SDK 0.4 kept the library's schemas in schema.json.
  rmSync(join(workspace, crate.directory, 'schema.json'), { force: true });
  staged += 1;
}
console.log(`[build-plugins] staged ${staged} plugin packages from ${output}`);
