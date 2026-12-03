// Form Excel untuk fasilitator / wali kelas: buat → diisi di Excel → impor kembali.
import { api } from './api.js';
import { h, button, errorText, openModal, toast } from './dom.js';

/** Dialog membuat form isian. */
export function openFormBuilder(app) {
  const s = app.data.settings;
  const classes = app.classes();
  const initialClasses = app.selectedClass ? [app.selectedClass] : classes.slice(0, 1);
  const req = {
    classes: initialClasses,
    include_atl: true,
    project_id: '*',
    only_project_members: false,
    include_attendance: true,
    effective_days: s.effective_days || 100,
    // Salinan lengkap (nilai semua mapel, NISN, semua isian) hanya untuk pindah data ke
    // aplikasi E-Raport guru lain; form untuk fasilitator tidak perlu membawanya.
    include_snapshot: false,
  };
  let withProject = Boolean(s.projects.length);

  const countEl = h('p', { class: 'small muted tabular' });
  const update = () => {
    const n = app.data.students.filter((st) => req.classes.includes(st.class_name)
      && (!(withProject && req.only_project_members) || (req.project_id === '*' ? st.projects.length > 0 : st.projects.some((p) => p.project_id === req.project_id)))).length;
    const parts = [req.include_atl && 'ATL', withProject && (req.project_id === '*' ? 'semua proyek + narasi' : 'proyek + narasi'), req.include_attendance && 'kehadiran'].filter(Boolean);
    countEl.textContent = n
      ? `${n} siswa · kolom: ${parts.join(', ') || '—'}`
      : 'Tidak ada siswa untuk pilihan ini.';
  };
  const check = (label, checked, onChange, extra) => h('label', { class: 'check' },
    h('input', { type: 'checkbox', checked, onchange: (e) => { onChange(e.target.checked); update(); } }), label, extra || null);

  const projectSelect = h('select', { style: { width: 'auto', minWidth: '240px' }, onchange: (e) => { req.project_id = e.target.value; update(); } },
    h('option', { value: '*', selected: req.project_id === '*' }, 'Semua proyek siswa (lengkap)'),
    ...s.projects.map((p) => h('option', { value: p.id, selected: p.id === req.project_id }, p.theme ? `${p.name} — ${p.theme}` : p.name)));

  const effDaysWrap = h('div', { style: { paddingLeft: '23px', display: 'flex', alignItems: 'center', gap: '8px' } },
    h('span', { class: 'small muted' }, 'Total hari efektif semester:'),
    h('input', {
      type: 'number', min: 1, max: 366, value: req.effective_days,
      style: { width: '78px', minHeight: '30px', padding: '4px 8px' },
      oninput: (e) => { req.effective_days = Number(e.target.value) || 100; },
    }),
    h('span', { class: 'small muted' }, 'hari (S, I, A di Excel otomatis dihitung jadi "98% (Present)")'));

  const snapshotNote = h('p', { class: 'note warn small', hidden: true },
    'Centang hanya untuk memindahkan data ke aplikasi E-Raport guru lain. Salinan ini tersimpan di sheet tersembunyi yang ',
    h('b', {}, 'mudah dimunculkan di Excel'), ', jadi jangan kirim file ini ke fasilitator atau lewat grup chat.');
  const body = h('div', { class: 'stack' },
    h('p', {}, 'File Excel ini berisi daftar siswa dan kolom yang dipilih di bawah (isian yang sudah ada ikut tercantum). Isi di Microsoft Excel, lalu masukkan kembali lewat "Impor form".'),
    h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '8px' } }, 'Kelas'),
      h('div', { class: 'grid-3' }, classes.map((c) => check(c, req.classes.includes(c), (on) => {
        req.classes = on ? [...req.classes, c] : req.classes.filter((x) => x !== c);
      })))),
    h('div', { class: 'stack', style: { gap: '10px' } }, h('div', { class: 'eyebrow' }, 'Kolom yang diisi'),
      check('ATL & Learner Profile (7 atribut)', req.include_atl, (on) => { req.include_atl = on; }),
      s.projects.length
        ? h('div', { class: 'row' }, check('Proyek: Understanding, Inquiry, dan narasi', withProject, (on) => { withProject = on; }), projectSelect)
        : null,
      s.projects.length
        ? h('div', { style: { paddingLeft: '23px' } }, check('Hanya siswa yang sudah diberi proyek ini', req.only_project_members, (on) => { req.only_project_members = on; }))
        : null,
      check('Kehadiran: kolom Sakit (S), Izin (I), Alpa (A) + rumus % otomatis', req.include_attendance, (on) => {
        req.include_attendance = on;
        effDaysWrap.style.display = on ? 'flex' : 'none';
      }),
      effDaysWrap),
    h('div', { class: 'stack', style: { gap: '6px' } }, h('div', { class: 'eyebrow' }, 'Untuk guru lain'),
      check('Sertakan salinan data lengkap (nilai semua mapel, NIS/NISN, semua isian)', req.include_snapshot, (on) => {
        req.include_snapshot = on;
        snapshotNote.hidden = !on;
      }),
      snapshotNote),
    countEl);
  update();

  const modal = openModal({
    title: 'Buat form Excel',
    body,
    actions: [
      { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
      { label: 'Simpan form…', kind: 'primary', onClick: async () => {
        if (!req.classes.length) { toast('Pilih minimal satu kelas', 'error'); return; }
        try {
          const saved = await api.saveForm({ ...req, project_id: withProject ? req.project_id : null });
          if (!saved) return; // dialog dibatalkan
          modal.setBody(h('div', { class: 'stack' },
            h('p', { class: 'note ok' }, h('b', {}, 'Form tersimpan. '), `${saved.students} siswa.`),
            h('p', { class: 'small tabular' }, saved.path),
            h('p', { class: 'muted' }, req.include_snapshot
              ? 'File ini membawa salinan data lengkap. Kirim langsung ke guru yang bersangkutan (bukan grup), bersama file pengaturannya (Pengaturan → Bagikan ke guru lain). Guru itu memakai pengaturannya dulu, baru membuka Isi rapor → "Impor form".'
              : 'Kirim file ini ke fasilitator/wali kelas. Setelah diisi dan dikirim kembali, gunakan tombol "Impor form".')));
          modal.setActions([
            { label: 'Tampilkan di folder', onClick: () => api.revealPath(saved.path).catch((e) => toast(errorText(e), 'error')) },
            { label: 'Selesai', kind: 'primary', onClick: (c) => c() },
          ]);
        } catch (e) {
          toast(errorText(e), 'error');
        }
      } },
    ],
  });
}

/** Pilih form yang sudah diisi → pratinjau perubahan → terapkan. */
export async function importFormFlow(onDone) {
  let path;
  try { path = await api.pickExcelFile(); } catch (e) { toast(errorText(e), 'error'); return; }
  if (!path) return;
  const modal = openModal({ title: 'Impor form isian', body: h('p', { class: 'muted' }, 'Membaca form…'), wide: true });
  let rep;
  try {
    rep = await api.importForm(path, false);
  } catch (e) {
    modal.setBody(h('p', { class: 'note danger' }, errorText(e)));
    return;
  }
  modal.setBody(summary(rep, path));
  if (!rep.changed) {
    modal.setActions([{ label: 'Tutup', kind: 'primary', onClick: (c) => c() }]);
    return;
  }
  modal.setActions([
    { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
    { label: `Terapkan ${rep.changed} perubahan`, kind: 'primary', onClick: async () => {
      modal.setActions([{ label: 'Menerapkan…', disabled: true }]);
      try {
        const done = await api.importForm(path, true);
        modal.setBody(summary(done, path));
        modal.setActions([{ label: 'Selesai', kind: 'primary', onClick: (c) => c() }]);
        onDone?.();
      } catch (e) {
        modal.setBody(h('p', { class: 'note danger' }, errorText(e)));
        modal.setActions([{ label: 'Tutup', onClick: (c) => c() }]);
      }
    } },
  ]);
}

function list(title, items, kind, max = 40) {
  if (!items.length) return null;
  return h('div', { class: `note ${kind}` }, h('b', {}, title),
    h('ul', {}, items.slice(0, max).map((t) => h('li', {}, t))),
    items.length > max ? h('p', { class: 'small' }, `…dan ${items.length - max} lainnya.`) : null);
}

function summary(rep, path) {
  const addedInfo = rep.students_added
    ? (rep.applied ? `${rep.students_added} siswa baru ditambahkan · ` : `${rep.students_added} siswa baru akan ditambahkan · `)
    : '';
  const head = rep.applied
    ? h('p', { class: 'note ok' }, h('b', {}, 'Diterapkan. '), `${addedInfo}${rep.values_set} isian dimuat untuk ${rep.students} siswa.`)
    : rep.changed
      ? h('p', {}, `${rep.students} siswa di form · ${addedInfo}${rep.values_set} isian terisi · `, h('b', {}, `${rep.changed} perubahan siap dimasukkan`), '. Periksa lalu klik Terapkan.')
      : h('p', { class: 'note' }, rep.values_set
        ? 'Tidak ada perubahan: semua data siswa dan isian di form ini sudah sama dengan data di aplikasi.'
        : 'Form ini belum memiliki perubahan baru.');
  return h('div', { class: 'stack' },
    h('p', { class: 'small muted tabular' }, rep.project ? `${rep.project} · ${path}` : path),
    head,
    rep.projects_added && !rep.applied ? h('p', { class: 'small muted' }, `${rep.projects_added} data proyek siswa ikut disertakan.`) : null,
    list(rep.applied ? 'Siswa baru yang ditambahkan' : 'Siswa baru yang akan ditambahkan (cek dulu!)', rep.added_names || [], 'warn'),
    list('Isian lama yang diganti', rep.overwritten, 'warn'),
    list('Tidak terbaca (dilewati)', rep.invalid, 'danger'),
    list('Siswa tidak ditemukan di aplikasi ini (dilewati)', rep.unknown_rows, 'danger'),
    list('Catatan', rep.notes, 'warn'));
}
