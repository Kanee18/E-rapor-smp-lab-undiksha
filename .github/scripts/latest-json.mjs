// Susun latest.json untuk pembaruan otomatis (format statis tauri-plugin-updater).
//
//   node latest-json.mjs <folder file rilis> <tag, mis. v0.2.1> <owner/repo> <file catatan>
//
// Folder berisi hasil build: E-Raport_<versi>_x64-setup.exe(.sig) dan
// E-Raport_<versi>_universal.app.tar.gz(.sig). Mac universal dipakai untuk Intel dan Apple Silicon.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const [dir, tag, repo, notesFile] = process.argv.slice(2);
if (!dir || !tag || !repo) {
  console.error('pakai: node latest-json.mjs <folder> <tag> <owner/repo> [catatan.md]');
  process.exit(2);
}
const version = tag.replace(/^v/, '');
const files = readdirSync(dir);

function entry(suffix) {
  const name = files.find((f) => f === `E-Raport_${version}${suffix}`);
  if (!name || !files.includes(`${name}.sig`)) {
    console.error(`File rilis tidak lengkap: E-Raport_${version}${suffix} (+ .sig) tidak ditemukan di ${dir}`);
    process.exit(1);
  }
  return {
    signature: readFileSync(join(dir, `${name}.sig`), 'utf8').trim(),
    url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(name)}`,
  };
}

const windows = entry('_x64-setup.exe');
const mac = entry('_universal.app.tar.gz');
const notes = notesFile ? readFileSync(notesFile, 'utf8').trim() : '';

const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'),
  platforms: {
    'windows-x86_64': windows,
    'darwin-aarch64': mac,
    'darwin-x86_64': mac,
  },
};
process.stdout.write(`${JSON.stringify(manifest, null, 2)}\n`);
