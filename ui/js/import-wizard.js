// Wizard impor Excel: pilih file → pilih sheet & kelas → hasil.
import { api } from './api.js';
import { h, openModal, errorText, levelWarning, toast } from './dom.js';
import { importScoreWizard, secondChoice } from './score-import.js';

const KIND = {
  students: { title: 'Impor data siswa', what: 'data siswa (ekspor Dapodik)' },
  scores: { title: 'Impor nilai mapel', what: 'rekap nilai (kolom NAMA SISWA + baris PH/PTS/SAS)' },
  attendance: { title: 'Impor absensi (kehadiran)', what: 'rekap absensi (kolom Nama + Sakit/Izin/Alpa atau Kehadiran)' },
};

/**
 * @param {'students'|'scores'|'attendance'} kind
 * @param {() => void} onDone dipanggil setelah impor berhasil
 * @param {object} [app] state aplikasi (dipakai untuk daftar kelas & hari efektif pada impor absensi)
 */
export async function importWizard(kind, onDone, app = null) {
  const info = KIND[kind];
  let path;
  try {
    path = await api.pickExcelFile();
  } catch (e) {
    toast(errorText(e), 'error');
    return;
  }
  if (!path) return;

  const modal = openModal({ title: info.title, body: h('p', { class: 'muted' }, 'Membaca file…'), wide: true });
  let scans;
  try {
    scans = await api.scanExcel(path);
  } catch (e) {
    modal.setBody(h('div', { class: 'note danger' }, errorText(e)));
    return;
  }
  const sheets = scans.filter((s) => s.kind === kind);
  // Data siswa bukan ekspor Dapodik (daftar nilai guru SD, daftar kelas SMA, dll.), atau daftar
  // tanpa judul kelas (mis. satu sheet per kelas): susunan kolom & kelas ditebak (kelas dari nama sheet/judul).
  if (kind === 'students' && (!sheets.length || sheets.every((s) => !s.classes.some((c) => c.name)))) {
    flexibleStudents(modal, path, scans, onDone, null, app);
    return;
  }
  // Nilai: bukan format rekap sekolah, atau rekap tanpa judul kelas → kolom & kelas ditebak/diatur sendiri.
  if (kind === 'scores' && app && (!sheets.length || sheets.every((s) => !s.classes.some((c) => c.name)))) {
    importScoreWizard(app, { path, scans, modal, sheet: sheets[0]?.name, onDone });
    return;
  }
  if (!sheets.length) {
    modal.setBody(h('div', { class: 'stack' },
      h('div', { class: 'note warn' }, `Di file ini tidak ditemukan sheet ${info.what}.`),
      h('p', { class: 'hint' }, `Sheet yang ada: ${scans.map((s) => s.name).join(', ') || '—'}`),
    ));
    return;
  }

  let sheet = sheets[0];
  // nilai kedua (PTS/STS/SAS/PAS) mengikuti file; pilihan guru kalau file berisi lebih dari satu
  const currentSecond = app?.data?.settings?.grading?.second_label || 'PTS';
  let secondPick = null;
  const secondBox = h('div');
  function renderSecond() {
    const kinds = [...new Set((sheet.second_kinds || []).map((k) => k || currentSecond))];
    if (!kinds.includes(secondPick)) secondPick = kinds.length > 1 && kinds.includes(currentSecond) ? currentSecond : kinds[0] ?? null;
    secondBox.replaceChildren(kind === 'scores' ? secondChoice(kinds, secondPick, currentSecond, (k) => { secondPick = k; renderSecond(); }) || '' : '');
  }
  renderSecond();
  const classBox = h('div', { class: 'grid-3' });
  const classHint = h('div', { class: 'eyebrow', style: { marginBottom: '8px' } }, 'Kelas yang diimpor');
  const chosen = new Set();
  let effectiveDays = app?.data?.settings?.effective_days || 100;
  let emptyAsZero = true;

  function renderClasses() {
    classBox.replaceChildren();
    chosen.clear();
    const namedClasses = sheet.classes.filter((c) => c.name);
    if (namedClasses.length) {
      classHint.textContent = 'Kelas yang diimpor';
      const hasNine = namedClasses.some((c) => c.name.startsWith('IX-'));
      for (const c of namedClasses) {
        const on = kind === 'attendance' && app?.selectedClass && namedClasses.some((x) => x.name === app.selectedClass)
          ? true
          : hasNine ? c.name.startsWith('IX-') : true;
        if (on) chosen.add(c.name);
        classBox.appendChild(
          h('label', { class: 'check' },
            h('input', { type: 'checkbox', checked: on, onchange: (e) => (e.target.checked ? chosen.add(c.name) : chosen.delete(c.name)) }),
            `${c.name} `, h('span', { class: 'muted small' }, `(${c.count} siswa)`)),
        );
      }
    } else if (app?.classes?.().length) {
      // File tidak mencantumkan nama kelas: pilih dari kelas yang sudah ada di aplikasi.
      const totalRows = sheet.classes.reduce((a, c) => a + c.count, 0);
      classHint.textContent = `Cocokkan ${totalRows} baris di file ini ke kelas`;
      const appClasses = app.classes();
      const def = app.selectedClass && appClasses.includes(app.selectedClass) ? app.selectedClass : appClasses[0];
      for (const c of appClasses) {
        const on = c === def || appClasses.length === 1;
        if (on) chosen.add(c);
        classBox.appendChild(
          h('label', { class: 'check' },
            h('input', { type: 'checkbox', checked: on, onchange: (e) => (e.target.checked ? chosen.add(c) : chosen.delete(c)) }),
            c),
        );
      }
    }
  }
  renderClasses();

  const sheetPicker = sheets.length > 1
    ? h('label', { class: 'field' }, h('span', { class: 'lbl' }, 'Sheet'),
      h('select', { onchange: (e) => { sheet = sheets[Number(e.target.value)]; renderClasses(); renderSecond(); renderSubjects(); } },
        sheets.map((s, i) => h('option', { value: String(i) }, s.name))))
    : h('p', {}, 'Sheet: ', h('b', {}, sheet.name));

  // mapel di rapor dan kolom Excel yang mengisinya, supaya kelihatan sebelum diimpor
  const subjectBox = h('div', { class: 'stack', style: { gap: '8px' } });
  function renderSubjects() {
    const linked = new Set(sheet.links.map((l) => l.label));
    const others = sheet.subjects.filter((s) => !linked.has(s));
    subjectBox.replaceChildren(
      h('div', { class: 'eyebrow' }, 'Mapel di rapor dan kolomnya di Excel'),
      h('div', { class: 'sheet scroll', style: { maxHeight: '230px' } }, h('table', { class: 'ledger' },
        h('thead', {}, h('tr', {}, h('th', {}, 'Mapel di rapor'), h('th', {}, 'Diisi dari kolom'))),
        h('tbody', {},
          sheet.links.map((l) => h('tr', {}, h('td', {}, l.subject), h('td', {}, h('b', {}, l.label)))),
          sheet.missing.map((m) => h('tr', {}, h('td', {}, m), h('td', { style: { color: 'var(--warn)' } }, 'tidak ada di file ini')))))),
      sheet.missing.length
        ? h('p', { class: 'hint', style: { margin: 0 } }, 'Kolomnya sebenarnya ada? Samakan "Sumber nilai" mapel itu di Pengaturan → Mapel dengan judul kolomnya di Excel, lalu impor lagi.')
        : '',
      h('p', { class: 'hint', style: { margin: 0 } },
        others.length ? `Kolom lain (${others.join(', ')}) ikut disimpan, jadi kalau mapelnya nanti ditambahkan ke rapor tidak perlu impor ulang. ` : '',
        'Sel kosong di file tidak menghapus nilai yang sudah ada.'));
  }
  if (kind === 'scores') renderSubjects();

  const desc = kind === 'scores'
    ? subjectBox
    : kind === 'attendance'
      ? h('div', { class: 'stack', style: { gap: '10px' } },
        h('p', { class: 'hint' }, 'Kolom yang terbaca: ', h('b', {}, sheet.subjects.join(', ') || 'Kehadiran'),
          '. Jumlah hari Sakit (S), Izin (I), dan Alpa (A) otomatis dihitung menjadi persentase kehadiran sesuai template rapor, misalnya ', h('b', {}, '98% (Present)'), '.'),
        h('div', { style: { display: 'flex', alignItems: 'center', gap: '10px', flexWrap: 'wrap' } },
          h('span', { class: 'small', style: { fontWeight: '600' } }, 'Total hari efektif semester:'),
          h('input', {
            type: 'number', min: 1, max: 366, value: effectiveDays,
            style: { width: '82px', minHeight: '32px', padding: '4px 8px' },
            oninput: (e) => { effectiveDays = Number(e.target.value) || 0; },
          }),
          h('span', { class: 'small muted' }, 'hari · rumus: (Hari efektif − (S + I + A)) ÷ Hari efektif × 100%')),
        h('label', { class: 'check small' },
          h('input', { type: 'checkbox', checked: emptyAsZero, onchange: (e) => { emptyAsZero = e.target.checked; } }),
          'Sel S / I / A yang kosong di file dianggap 0 hari (hadir penuh 100%)'))
      : h('p', { class: 'hint' }, 'Yang diambil hanya nama, NIS, NISN, jenis kelamin, agama, dan kelas. Data pribadi lain (NIK, alamat, data orang tua) tidak disimpan. Nilai dan isian rapor siswa yang sudah ada tidak berubah.');

  modal.setBody(h('div', { class: 'stack' },
    h('p', { class: 'hint' }, 'File: ', h('b', {}, path)),
    sheetPicker,
    desc,
    secondBox,
    h('div', {}, classHint, classBox),
    kind === 'students' ? levelWarning(sheet.classes.map((c) => c.name).filter(Boolean), app?.level) : '',
    kind === 'students'
      ? h('p', { class: 'small muted' }, 'Susunan kolom berbeda? ',
        h('button', { type: 'button', class: 'link', onclick: () => flexibleStudents(modal, path, scans, onDone, sheet.name, app) }, 'Atur kolom sendiri'))
      : kind === 'scores' && app
        ? h('p', { class: 'small muted' }, 'Mapel atau kolomnya terbaca keliru? ',
          h('button', { type: 'button', class: 'link', onclick: () => importScoreWizard(app, { path, scans, modal, sheet: sheet.name, onDone }) }, 'Atur kolom sendiri'))
        : '',
  ));
  modal.setActions([
    { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
    {
      label: 'Impor', kind: 'primary',
      onClick: async () => {
        const classes = [...chosen];
        if (!classes.length) { toast('Pilih minimal satu kelas', 'error'); return; }
        if (kind === 'attendance' && (effectiveDays < 1 || effectiveDays > 366)) {
          toast('Hari efektif harus antara 1 dan 366 hari', 'error');
          return;
        }
        modal.setActions([{ label: 'Memproses…', disabled: true }]);
        try {
          const rep = kind === 'students'
            ? await api.importStudents(path, sheet.name, classes)
            : kind === 'scores'
              ? await api.importScores(path, sheet.name, classes, secondPick)
              : await api.importAttendance(path, sheet.name, classes, effectiveDays, emptyAsZero);
          modal.setBody(kind === 'students' ? studentResult(rep) : kind === 'scores' ? scoreResult(rep) : attendanceResult(rep));
          modal.setActions([{ label: 'Selesai', kind: 'primary', onClick: (c) => c() }]);
          onDone?.();
        } catch (e) {
          modal.setBody(h('div', { class: 'note danger' }, errorText(e)));
          modal.setActions([{ label: 'Tutup', onClick: (c) => c() }]);
        }
      },
    },
  ]);
}

function studentResult(rep) {
  const parts = [h('div', { class: 'note ok' },
    h('b', {}, 'Impor selesai. '),
    `${rep.added} siswa baru, ${rep.updated} diperbarui. Kelas: ${rep.classes.join(', ') || '—'}.`)];
  if (rep.rombel_conflicts.length) {
    parts.push(h('div', { class: 'note warn' },
      h('b', {}, `${rep.rombel_conflicts.length} siswa: kolom Rombel di Dapodik berbeda dengan judul kelas di file.`),
      ' Yang dipakai judul kelas (sama dengan rekap nilai). Cek apakah memang benar:',
      h('ul', {}, rep.rombel_conflicts.slice(0, 30).map((t) => h('li', {}, t))),
      rep.rombel_conflicts.length > 30 ? h('p', { class: 'small' }, `…dan ${rep.rombel_conflicts.length - 30} lainnya.`) : null));
  }
  return h('div', { class: 'stack' }, parts);
}

function scoreResult(rep) {
  const parts = [
    h('div', { class: 'note ok' }, h('b', {}, 'Impor selesai. '),
      `${rep.matched} siswa cocok, ${rep.values_set} nilai dimasukkan.`),
  ];
  if (rep.second_previous) {
    parts.push(h('div', { class: 'note info' }, 'Nilai kedua di Pengaturan berganti dari ', h('b', {}, rep.second_previous),
      ' menjadi ', h('b', {}, rep.second_label), `, sesuai kolom di file. Tabel nilai sekarang menampilkan ${rep.second_label}.`));
  }
  if (rep.approximate.length) {
    parts.push(h('div', { class: 'note warn' },
      h('b', {}, `${rep.approximate.length} nama dicocokkan secara perkiraan. Tolong dicek:`),
      h('ul', {}, rep.approximate.map((a) =>
        h('li', {}, `${a.class_name}: "${a.from_name}" → ${a.to_name}`, h('span', { class: 'muted' }, a.kind === 'abbreviation' ? ' (singkatan)' : ' (ejaan mirip)')))),
    ));
  }
  if (rep.unmatched.length) {
    parts.push(h('div', { class: 'note danger' },
      h('b', {}, `${rep.unmatched.length} baris tidak dimasukkan:`),
      h('ul', {}, rep.unmatched.map((u) => h('li', {}, `${u.class_name || '(tanpa kelas)'}: ${u.name} — ${u.reason}`))),
      h('p', { class: 'small', style: { marginTop: '6px' } }, 'Tambahkan siswanya di Data Siswa (atau samakan namanya), lalu impor ulang.'),
    ));
  }
  if (rep.invalid_values) {
    parts.push(h('div', { class: 'note warn' }, `${rep.invalid_values} nilai dilewati karena di luar 0–100.`));
  }
  return h('div', { class: 'stack' }, parts);
}

function attendanceResult(rep) {
  const parts = [
    h('div', { class: 'note ok' }, h('b', {}, 'Impor absensi selesai. '),
      `${rep.matched} siswa cocok, ${rep.values_set} kehadiran dihitung otomatis (hari efektif: ${rep.effective_days} hari).`),
  ];
  if (rep.approximate.length) {
    parts.push(h('div', { class: 'note warn' },
      h('b', {}, `${rep.approximate.length} nama dicocokkan secara perkiraan. Tolong dicek:`),
      h('ul', {}, rep.approximate.map((a) =>
        h('li', {}, `${a.class_name}: "${a.from_name}" → ${a.to_name}`, h('span', { class: 'muted' }, a.kind === 'abbreviation' ? ' (singkatan)' : ' (ejaan mirip)')))),
    ));
  }
  if (rep.unmatched.length) {
    parts.push(h('div', { class: 'note danger' },
      h('b', {}, `${rep.unmatched.length} baris tidak dimasukkan:`),
      h('ul', {}, rep.unmatched.map((u) => h('li', {}, `${u.class_name || '(tanpa kelas)'}: ${u.name} — ${u.reason}`))),
    ));
  }
  return h('div', { class: 'stack' }, parts);
}

// ---------------------------------------------------------------- data siswa format bebas

const FIELDS = [
  ['name', 'Nama siswa', true],
  ['nis', 'NIS / nomor induk'],
  ['nisn', 'NISN'],
  ['gender', 'L / P'],
  ['class', 'Kolom kelas'],
  ['religion', 'Agama'],
];

/**
 * Impor data siswa dari Excel berformat bebas: aplikasi menebak kolom & kelas,
 * pengguna melihat pratinjau dan boleh mengoreksi sebelum mengimpor.
 */
async function flexibleStudents(modal, path, scans, onDone, preferSheet = null, app = null) {
  modal.dlg.querySelector('.modal-head h2').textContent = 'Impor data siswa (format bebas)';
  const usable = scans.filter((s) => s.kind !== 'scores' && s.kind !== 'attendance');
  const sheetList = usable.length ? usable : scans;
  let sheetName = preferSheet && sheetList.some((s) => s.name === preferSheet) ? preferSheet : sheetList[0]?.name;
  let mapping = null;
  let preview = null;
  let error = '';
  const chosen = new Set();

  async function load(next) {
    try {
      preview = await api.inspectStudentSheet(path, sheetName, next);
      mapping = preview.mapping;
      error = '';
      chosen.clear();
      for (const c of preview.classes) chosen.add(c.name);
    } catch (e) {
      preview = null;
      error = errorText(e);
    }
    draw();
  }

  const colLabel = (c) => `${c.letter} — ${c.header || '(tanpa judul)'}${c.samples.length ? ` · ${c.samples.join(', ')}` : ''}`;

  function draw() {
    const sheetPicker = sheetList.length > 1
      ? h('label', { class: 'field', style: { maxWidth: '320px' } }, h('span', { class: 'lbl' }, 'Sheet'),
        h('select', { onchange: (e) => { sheetName = e.target.value; load(null); } },
          sheetList.map((s) => h('option', { value: s.name, selected: s.name === sheetName }, s.name))))
      : h('p', {}, 'Sheet: ', h('b', {}, sheetName));
    if (!preview) {
      modal.setBody(h('div', { class: 'stack' },
        h('p', { class: 'hint' }, 'File: ', h('b', {}, path)), sheetPicker,
        h('div', { class: 'note danger' }, error || 'Membaca…')));
      modal.setActions([{ label: 'Tutup', kind: 'quiet', onClick: (c) => c() }]);
      return;
    }
    const selects = FIELDS.map(([key, label, required]) => h('label', { class: 'field' },
      h('span', { class: 'lbl' }, label, required ? ' *' : ''),
      h('select', { onchange: (e) => { mapping = { ...mapping, [key]: e.target.value === '' ? null : Number(e.target.value) }; load(mapping); } },
        required ? null : h('option', { value: '', selected: mapping[key] == null }, '(tidak ada)'),
        preview.columns.map((c) => h('option', { value: String(c.index), selected: mapping[key] === c.index }, colLabel(c))))));

    const classInput = mapping.class == null
      ? h('label', { class: 'field', style: { maxWidth: '320px' } },
        h('span', { class: 'lbl' }, 'Kelas untuk siswa di file ini *'),
        h('input', {
          value: mapping.default_class || '', placeholder: 'mis. I-C, X-B, IX-1',
          onchange: (e) => { mapping = { ...mapping, default_class: e.target.value }; load(mapping); },
        }),
        h('span', { class: 'hint' }, preview.class_source && mapping.default_class
          ? `Ditebak dari ${preview.class_source}. Ubah kalau keliru (contoh: IC → I-C, XB → X-B).`
          : 'Tidak ditemukan di file; ketik nama kelasnya.'))
      : null;

    const val = (t) => t || h('span', { class: 'muted' }, '—');
    const table = h('div', { class: 'sheet scroll', style: { maxHeight: '260px' } }, h('table', { class: 'ledger' },
      h('thead', {}, h('tr', {}, ['Nama', 'NIS', 'NISN', 'L/P', 'Kelas', 'Agama'].map((t) => h('th', {}, t)))),
      h('tbody', {}, preview.rows.map((r) => h('tr', {},
        h('td', { class: 'name' }, r.name), h('td', { class: 'tabular' }, val(r.nis)), h('td', { class: 'tabular' }, val(r.nisn)),
        h('td', {}, val(r.gender)), h('td', {}, val(r.class_name)), h('td', {}, val(r.religion)))))));

    const classBox = preview.classes.length
      ? h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '8px' } }, 'Kelas yang diimpor'),
        h('div', { class: 'grid-3' }, preview.classes.map((c) => h('label', { class: 'check' },
          h('input', { type: 'checkbox', checked: chosen.has(c.name), onchange: (e) => (e.target.checked ? chosen.add(c.name) : chosen.delete(c.name)) }),
          `${c.name} `, h('span', { class: 'muted small' }, `(${c.count} siswa)`)))))
      : null;

    modal.setBody(h('div', { class: 'stack' },
      h('p', { class: 'hint' }, 'File: ', h('b', {}, path)),
      sheetPicker,
      h('p', { class: 'hint' }, 'Format file ini bukan ekspor Dapodik, jadi kolomnya ditebak otomatis. Cek pratinjau di bawah; kalau ada kolom yang keliru, ganti pilihannya.'),
      h('div', { class: 'map-grid' }, selects),
      classInput,
      h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '8px' } },
        `Pratinjau — ${preview.total} siswa terbaca${preview.total > preview.rows.length ? ` (${preview.rows.length} pertama)` : ''}`), table),
      preview.warnings.length ? h('div', { class: 'note warn small' }, h('ul', { style: { margin: 0 } }, preview.warnings.map((w) => h('li', {}, w)))) : null,
      levelWarning(preview.classes.map((c) => c.name), app?.level),
      classBox,
      h('p', { class: 'hint' }, 'Yang disimpan hanya nama, NIS, NISN, jenis kelamin, agama, dan kelas. Siswa yang sudah ada diperbarui (dicocokkan lewat NISN, atau NIS/nama di kelas yang sama); nilai dan isian rapornya tidak berubah.')));

    const missingClass = preview.warnings.some((w) => w.includes('belum punya kelas'));
    modal.setActions([
      { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
      { label: `Impor ${preview.total} siswa`, kind: 'primary', disabled: missingClass, onClick: async () => {
        const classes = [...chosen];
        if (!classes.length) { toast('Pilih minimal satu kelas', 'error'); return; }
        modal.setActions([{ label: 'Memproses…', disabled: true }]);
        try {
          const rep = await api.importStudentsMapped(path, sheetName, mapping, classes);
          modal.setBody(studentResult(rep));
          modal.setActions([{ label: 'Selesai', kind: 'primary', onClick: (c) => c() }]);
          onDone?.();
        } catch (e) {
          toast(errorText(e), 'error');
          draw();
        }
      } },
    ]);
  }

  modal.setBody(h('p', { class: 'muted' }, 'Menebak susunan kolom…'));
  await load(null);
}
