// Berbagi pengaturan antar guru: satu guru menyimpan semua Pengaturan ke satu file (.eraport), guru lain
// memakainya di laptopnya tanpa mengisi ulang. Siswa, nilai, dan kata sandi aplikasi tidak ikut.
import { api } from './api.js';
import { h, errorText, openModal, toast } from './dom.js';
import { fmtTime } from './pages/data.js';

const fileName = (path) => path.split(/[\\/]/).pop();

/** Dialog file Windows sedang dibuka: klik ganda tidak membuka dialog kedua. */
let choosing = false;

/** Guru pertama: simpan pengaturan ke satu file, lalu jelaskan cara mengirimnya. */
export function shareSettings(app) {
  const s = app.data.settings;
  const homerooms = [...s.classes, ...app.data.homerooms];
  const named = homerooms.filter((c) => c.homeroom_teacher.trim()).length;
  const projects = s.projects.filter((p) => `${p.theme}${p.central_idea}${p.lines_of_inquiry}`.trim()).length;
  const signed = Boolean(s.principal_signature) || homerooms.some((c) => c.homeroom_signature);
  let signatures = signed;

  const modal = openModal({
    title: 'Bagikan pengaturan ke guru lain',
    body: h('div', { class: 'stack' },
      h('p', {}, `Semua isi Pengaturan ${app.level} disimpan ke satu file. Guru lain tinggal membuka file itu di laptopnya, jadi tidak perlu mengisi lagi.`),
      h('div', { class: 'note' }, h('b', {}, 'Yang ikut:'),
        h('ul', {},
          h('li', {}, 'identitas rapor, logo, rumus & predikat'),
          h('li', {}, `${s.subjects.length} mapel, ${s.atl.length} ATL, ${projects} proyek yang sudah diisi, ${s.narrative_bank.length} kalimat narasi`),
          named ? h('li', {}, `nama wali kelas ${named} kelas`) : null)),
      h('p', {}, h('b', {}, 'Data siswa, nilai, dan kata sandi aplikasi tidak ikut.')),
      signed
        ? h('label', { class: 'check', style: { alignItems: 'flex-start' } },
          h('input', { type: 'checkbox', checked: true, style: { marginTop: '3px' }, onchange: (e) => { signatures = e.target.checked; } }),
          h('span', {}, 'Sertakan gambar tanda tangan kepala sekolah dan wali kelas', h('br'),
            h('span', { class: 'hint' }, 'Hilangkan centangnya kalau file akan dikirim ke grup.')))
        : null,
      app.customTemplate ? h('p', { class: 'hint' }, 'Desain rapor kustom (template-rapor.html) tidak ikut.') : null),
    actions: [
      { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
      { label: 'Simpan file…', kind: 'primary', onClick: async () => {
        if (choosing) return;
        choosing = true;
        try {
          const path = await api.shareSettings(signatures);
          if (path) saved(path);
        } catch (e) { toast(errorText(e), 'error'); } finally { choosing = false; }
      } },
    ],
  });

  function saved(path) {
    modal.setBody(h('div', { class: 'stack' },
      h('p', { class: 'note ok' }, h('b', {}, 'File siap dikirim: '), fileName(path)),
      h('ol', { class: 'steps-list' },
        h('li', {}, 'Kirim file itu ke guru lain lewat WhatsApp (pilih ', h('b', {}, 'Dokumen'), ') atau flashdisk.'),
        h('li', {}, 'Di laptop guru lain, buka E-Raport, klik ', h('b', {}, 'Pengaturan'), ', lalu ', h('b', {}, 'Terima dari guru lain'), ' dan pilih file itu.')),
      h('p', { class: 'hint' }, 'Kalau tombol itu belum ada di laptop guru lain, perbarui dulu aplikasinya: Data & arsip → Cek pembaruan.'),
      h('p', { class: 'small muted tabular' }, path)));
    modal.setActions([
      { label: 'Tampilkan di folder', onClick: () => api.revealPath(path).catch((e) => toast(errorText(e), 'error')) },
      { label: 'Selesai', kind: 'primary', onClick: (c) => c() },
    ]);
  }
}

/** Guru lain: pilih file, lihat isi dan akibatnya, lalu pakai. */
export async function receiveSettings(app) {
  if (choosing) return;
  choosing = true;
  let path, info;
  try {
    path = await api.pickSettingsFile();
    if (!path) return;
    info = await api.inspectSettingsFile(path);
  } catch (e) {
    openModal({ title: 'File tidak bisa dipakai', body: h('p', { class: 'note danger' }, errorText(e)) });
    return;
  } finally {
    choosing = false;
  }

  const row = (label, value) => h('tr', {}, h('td', { class: 'muted', style: { width: '130px', verticalAlign: 'top' } }, label), h('td', {}, value));
  const list = (n, label, value) => (n ? row(`${n} ${label}`, value) : row(label[0].toUpperCase() + label.slice(1), 'belum diisi'));
  const otherLevel = info.level !== app.level;
  const notes = [
    info.replaced.length ? `Nama atau isinya diganti sesuai file: ${info.replaced.join(', ')}.` : '',
    info.kept.length ? `Tidak ada di file, tetapi tetap disimpan karena sudah dipakai siswa: ${info.kept.join(', ')}.` : '',
    info.removed.length ? `Dihapus karena tidak ada di file dan belum dipakai siswa: ${info.removed.join(', ')}.` : '',
    info.second_kept ? `Nilai kedua tetap ${info.second_kept}, karena nilainya sudah ada di laptop ini.` : '',
    info.marks_changed ? `Predikat mapel ${info.marks_changed} siswa berubah, karena rumus dan rentang predikat ikut file.` : '',
    info.ready_after < info.ready_before
      ? `Rapor yang siap dicetak menjadi ${info.ready_after} (sekarang ${info.ready_before}), karena ada isian baru yang perlu dilengkapi.` : '',
  ].filter(Boolean);

  let busy = false;
  openModal({
    title: 'Pakai pengaturan dari guru lain?',
    wide: true,
    body: h('div', { class: 'stack' },
      h('div', {},
        h('p', {}, [info.school_name, info.report_subtitle, info.academic_year].filter(Boolean).join(' · ')),
        h('p', { class: 'small muted' }, fileName(path), info.created_at ? ` · ${info.from_backup ? 'terakhir diubah' : 'dibuat'} ${fmtTime(info.created_at)}` : '')),
      otherLevel ? h('p', { class: 'note info' }, h('b', {}, `Pengaturan ini untuk jenjang ${info.level}. `), `Aplikasi akan pindah dari ${app.level} ke ${info.level}.`) : null,
      info.from_backup ? h('p', { class: 'note info' }, h('b', {}, 'Ini file backup. '), 'Yang dipakai hanya pengaturannya; data siswa di dalamnya diabaikan.') : null,
      h('p', { class: 'note ok' }, 'Pengaturan di laptop ini akan mengikuti file ini. ', info.students
        ? [h('b', {}, 'Siswa, nilai, dan isian rapor tidak berubah.'), ' Pengaturan yang sekarang disalin dulu ke folder backup.']
        : 'Setelah itu tinggal mengimpor data siswa.'),
      notes.length ? h('div', { class: 'note warn' }, h('b', {}, 'Perlu diketahui:'), h('ul', {}, notes.map((n) => h('li', {}, n)))) : null,
      info.changes.length
        ? h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '6px' } }, 'Isian di laptop ini yang akan diganti'),
          h('div', { class: 'sheet' }, h('table', { class: 'ledger' },
            h('thead', {}, h('tr', {}, h('th', {}, ''), h('th', {}, 'Sekarang'), h('th', {}, 'Menjadi'))),
            h('tbody', {}, info.changes.map((c) => h('tr', {}, h('td', { class: 'muted' }, c.label), h('td', {}, c.from), h('td', {}, c.to)))))))
        : null,
      h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '6px' } }, 'Isi file'),
        h('div', { class: 'sheet' }, h('table', { class: 'ledger' }, h('tbody', {},
          list(info.subjects.length, 'mapel', info.subjects.join(', ')),
          list(info.atl.length, 'ATL', info.atl.join(', ')),
          list(info.projects.length, 'proyek', info.projects.map((p) => h('div', {}, p))),
          row('Nilai akhir', [h('div', {}, info.formula), h('div', {}, info.ranges)]),
          row('Wali kelas', info.homerooms.length ? info.homerooms.join(', ') : 'belum diisi'),
          row('Tanda tangan', info.signatures ? `${info.signatures} gambar` : 'tidak disertakan'),
          row('Lainnya', `logo, identitas rapor, kotak identitas siswa, ${info.phrases} kalimat narasi`)))))),
    actions: [
      { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
      { label: 'Pakai pengaturan ini', kind: 'primary', onClick: async (close) => {
        if (busy) return;
        busy = true;
        let error = '';
        try { await api.applySettingsFile(path); } catch (e) { error = errorText(e); }
        close();
        await app.reopen('pengaturan'); // jenjangnya bisa sudah berpindah
        if (error) toast(error, 'error');
        else toast(`Pengaturan ${info.level} dari guru lain sudah dipakai`, 'ok', 6000);
      } },
    ],
  });
}
