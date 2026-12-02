// Pembaruan aplikasi: saat dibuka, aplikasi memeriksa rilis terbaru di GitHub. Kalau ada versi
// baru, guru cukup klik "Perbarui sekarang": data dibackup, pembaruan diunduh, dipasang, lalu
// aplikasi terbuka lagi. Tanpa internet pemeriksaan diam-diam dilewati.
import { api } from './api.js';
import { h, errorText, openModal, toast } from './dom.js';

let checked = false;
let modalOpen = false;

/** Ukuran berkas yang mudah dibaca, mis. "4,1 MB". */
function mb(bytes) {
  return `${(bytes / 1048576).toLocaleString('id-ID', { maximumFractionDigits: 1, minimumFractionDigits: 1 })} MB`;
}

/**
 * Periksa pembaruan.
 * @param {object} app
 * @param {{ manual?: boolean, beforeInstall?: () => Promise<void>, onFound?: () => void }} [opts]
 *   manual: dipanggil dari tombol "Cek pembaruan" (hasil & galat ditampilkan).
 * @returns {Promise<object|null>} info pembaruan, atau null
 */
export async function checkForUpdates(app, opts = {}) {
  let info;
  try {
    info = await api.checkUpdate();
  } catch (e) {
    if (opts.manual) toast(errorText(e), 'error', 7000);
    else console.warn('cek pembaruan:', e);
    return null;
  }
  app.update = info || null;
  if (!info) {
    if (opts.manual) toast(`E-Raport sudah versi terbaru (${await api.appVersion()}).`, 'ok');
    return null;
  }
  opts.onFound?.();
  if (opts.manual || !checked) showUpdateModal(app, info, opts.beforeInstall);
  checked = true;
  return info;
}

/** Pemeriksaan otomatis sekali saat aplikasi dibuka (tidak mengganggu kalau gagal). */
export function checkOnStartup(app, opts) {
  if (checked) return;
  setTimeout(() => { checkForUpdates(app, opts).finally(() => { checked = true; }); }, 2500);
}

/**
 * Jendela "Pembaruan tersedia" → unduh & pasang.
 * @param {object} app
 * @param {{ version: string, current: string, notes: string }} info
 * @param {() => Promise<void>} [beforeInstall] simpan isian yang sedang diketik sebelum aplikasi ditutup
 */
export function showUpdateModal(app, info, beforeInstall) {
  if (modalOpen) return;
  modalOpen = true;
  let busy = false;
  const modal = openModal({
    title: 'Pembaruan tersedia',
    body: h('div'),
    onClose: () => { modalOpen = false; },
  });
  // selama memasang, jendela tidak bisa ditutup (Esc diabaikan)
  modal.dlg.addEventListener('cancel', (ev) => { if (busy) { ev.preventDefault(); ev.stopImmediatePropagation(); } }, { capture: true });

  const intro = () => {
    modal.setBody(h('div', { class: 'stack' },
      h('p', { style: { margin: 0 } },
        'E-Raport versi ', h('b', {}, info.version), ' sudah tersedia. Versi di laptop ini: ', info.current, '.'),
      info.notes ? h('div', { class: 'update-notes' }, h('div', { class: 'eyebrow' }, 'Apa yang baru'), h('p', {}, info.notes)) : null,
      h('p', { class: 'note ok', style: { margin: 0 } },
        h('b', {}, 'Data Anda aman. '),
        'Yang diganti hanya aplikasinya. Sebelum memasang, data dibackup otomatis. Aplikasi akan tertutup sebentar lalu terbuka lagi.')));
    modal.setActions([
      { label: 'Nanti saja', kind: 'quiet', onClick: (c) => c() },
      { label: 'Perbarui sekarang', kind: 'primary', onClick: () => install() },
    ]);
  };

  const progress = (text, ratio) => {
    const bar = h('div', { class: 'update-bar' }, h('i', { style: { width: ratio == null ? '100%' : `${Math.round(ratio * 100)}%` } }));
    if (ratio == null) bar.classList.add('busy');
    modal.setBody(h('div', { class: 'stack' },
      h('p', { style: { margin: 0 } }, text),
      bar,
      h('p', { class: 'hint', style: { margin: 0 } }, 'Jangan matikan laptop. Aplikasi akan tertutup sebentar lalu terbuka lagi sendiri.')));
  };

  async function install() {
    if (busy) return;
    busy = true;
    modal.setActions([]);
    progress('Menyimpan isian dan membuat backup data…', null);
    try {
      await beforeInstall?.();
      const channel = new window.__TAURI__.core.Channel();
      channel.onmessage = (m) => {
        if (m.step === 'download') {
          const ratio = m.total ? Math.min(m.done / m.total, 1) : null;
          progress(m.total ? `Mengunduh pembaruan… ${Math.round(ratio * 100)}% (${mb(m.done)} dari ${mb(m.total)})` : `Mengunduh pembaruan… ${mb(m.done)}`, ratio);
        } else if (m.step === 'install') {
          progress(`Memasang E-Raport ${info.version}…`, null);
        }
      };
      await api.installUpdate(channel);
      // di Windows aplikasi sudah ditutup installer; baris di bawah hanya tercapai saat uji coba
      progress('Pembaruan sudah dipasang. Buka lagi E-Raport untuk memakai versi baru.', 1);
    } catch (e) {
      busy = false;
      modal.setBody(h('div', { class: 'stack' },
        h('p', { class: 'note danger', style: { margin: 0 } }, h('b', {}, 'Pembaruan gagal. '), errorText(e)),
        h('p', { class: 'hint', style: { margin: 0 } }, 'Aplikasi dan data tetap seperti semula. Coba lagi nanti, misalnya saat koneksi internet lebih stabil.')));
      modal.setActions([
        { label: 'Tutup', kind: 'quiet', onClick: (c) => c() },
        { label: 'Coba lagi', kind: 'primary', onClick: () => install() },
      ]);
    }
  }

  intro();
}
