// Merilis versi baru E-Raport dengan satu perintah:
//
//   npm run rilis -- 0.2.1 "Nilai kedua bisa diganti SAS. Perbaikan impor Excel."
//
// Yang dilakukan:
//   1. nomor versi diganti di tauri.conf.json, Cargo.toml, Cargo.lock, package.json, package-lock.json
//   2. commit "Rilis v0.2.1" + tag v0.2.1 (catatan = teks yang tampil di pemberitahuan pembaruan)
//   3. push ke GitHub → workflow "Rilis" membuat installer Windows & Mac dan menerbitkannya (±30 menit)
//
// Tambahkan --tanpa-push untuk berhenti sebelum push.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const noPush = args.includes('--tanpa-push');
const [version, ...noteParts] = args.filter((a) => a !== '--tanpa-push');
const notes = noteParts.join(' ').trim();

function fail(msg) {
  console.error(`\n✗ ${msg}\n`);
  process.exit(1);
}
const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8' }).trim();

if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
  fail('Pakai: npm run rilis -- <versi, mis. 0.2.1> "catatan rilis untuk guru"');
}
if (!notes) fail('Tulis catatan rilisnya, mis. "Perbaikan impor Excel". Catatan ini tampil di pemberitahuan pembaruan.');
if (git('status', '--porcelain')) fail('Masih ada perubahan yang belum di-commit. Commit dulu, lalu jalankan lagi.');
if (!noPush) {
  // perubahan yang dibuat langsung di GitHub (mis. hapus file lewat web) harus ditarik dulu
  const branch = git('rev-parse', '--abbrev-ref', 'HEAD');
  try { git('fetch', '--quiet', 'origin', branch); } catch { fail('Tidak bisa menghubungi GitHub. Periksa koneksi internet.'); }
  const behind = Number(git('rev-list', '--count', `HEAD..origin/${branch}`));
  if (behind > 0) fail(`Ada ${behind} perubahan di GitHub yang belum ada di laptop ini. Jalankan dulu: git pull --rebase`);
}

const confPath = join(root, 'src-tauri', 'tauri.conf.json');
const current = JSON.parse(readFileSync(confPath, 'utf8')).version;
const num = (v) => v.split('.').map(Number);
const newer = (a, b) => { const [x, y] = [num(a), num(b)]; for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]; return false; };
if (!newer(version, current)) fail(`Versi baru (${version}) harus lebih besar dari versi sekarang (${current}).`);
if (git('tag', '-l', `v${version}`)) fail(`Tag v${version} sudah ada.`);

/** Ganti nomor versi; `count` = jumlah tempat yang harus ditemukan di file itu. */
function replaceIn(rel, from, to, count = 1) {
  const p = join(root, rel);
  const s = readFileSync(p, 'utf8');
  const all = new RegExp(from.source, 'g');
  const found = s.match(all)?.length ?? 0;
  if (found < count) fail(`Nomor versi tidak ditemukan di ${rel}`);
  writeFileSync(p, count > 1 ? s.replace(all, to) : s.replace(from, to));
}
replaceIn('src-tauri/tauri.conf.json', /("version":\s*")[^"]+(")/, `$1${version}$2`);
replaceIn('package.json', /("version":\s*")[^"]+(")/, `$1${version}$2`);
replaceIn('package-lock.json', /("name": "e-raport",\s*"version": ")[^"]+(")/, `$1${version}$2`, 2);
replaceIn('src-tauri/Cargo.toml', /(\[package\]\s*name = "e-raport"\s*version = ")[^"]+(")/, `$1${version}$2`);
replaceIn('src-tauri/Cargo.lock', /(name = "e-raport"\s*version = ")[^"]+(")/, `$1${version}$2`);

const files = ['src-tauri/tauri.conf.json', 'package.json', 'package-lock.json', 'src-tauri/Cargo.toml', 'src-tauri/Cargo.lock'];
git('add', ...files);
git('commit', '-m', `Rilis v${version}`, '-m', notes);
git('tag', '-a', `v${version}`, '-m', notes);
console.log(`✓ Versi ${current} → ${version}, commit dan tag v${version} dibuat.`);

if (noPush) {
  console.log(`\nUntuk menerbitkan: git push origin HEAD && git push origin v${version}\n`);
  process.exit(0);
}
const branch = git('rev-parse', '--abbrev-ref', 'HEAD');
try {
  execFileSync('git', ['push', 'origin', branch], { cwd: root, stdio: 'inherit' });
  execFileSync('git', ['push', 'origin', `v${version}`], { cwd: root, stdio: 'inherit' });
} catch {
  fail(`Push gagal. Coba lagi: git push origin ${branch} && git push origin v${version}`);
}
console.log(`\n✓ Terkirim. Pantau di GitHub → tab Actions → "Rilis" (±30 menit).`);
console.log('  Setelah selesai, aplikasi guru akan menawarkan pembaruan saat dibuka.\n');
