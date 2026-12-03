// Impor nilai mapel dari file Excel guru yang susunannya bebas:
// tebakan kolom (Nama, NIS/NISN, Kelas, kolom nilai per mapel · PH/PTS/Nilai akhir) →
// koreksi kalau perlu → periksa (ringkasan perubahan) → terapkan.
import { api } from './api.js';
import { h, errorText, openModal, toast } from './dom.js';

const ID_FIELDS = [
  ['name', 'Nama siswa', true],
  ['nisn', 'NISN (opsional)', false],
  ['nis', 'NIS (opsional)', false],
  ['class', 'Kelas (opsional)', false],
];
// Bagian nilai: PH, nilai kedua (PTS/STS = tengah semester, SAS/PAS = akhir semester), nilai akhir.
const PARTS = [['ph', 'PH'], ['PTS', 'PTS'], ['STS', 'STS'], ['SAS', 'SAS'], ['PAS', 'PAS'], ['final', 'Nilai akhir']];
const SECOND = ['PTS', 'STS', 'SAS', 'PAS'];

/**
 * Keterangan / pilihan nilai kedua saat impor. Nilai kedua mengikuti file: kalau file berisi
 * satu jenis (mis. PTS), itulah yang diimpor dan "Nilai kedua" di Pengaturan ikut berganti.
 * Kalau file berisi lebih dari satu (mis. PTS dan PAS), guru memilih; hanya kolom itu yang diimpor.
 * @param {string[]} kinds nama nilai kedua di file
 * @param {string|null} used yang akan diimpor
 * @param {string} current nilai kedua di Pengaturan sekarang
 * @param {(kind: string) => void} onChange
 * @returns {HTMLElement|null}
 */
export function secondChoice(kinds, used, current, onChange) {
  if (!kinds.length || !used) return null;
  const change = used !== current
    ? h('span', {}, 'Setelah diimpor, nilai kedua di Pengaturan berganti dari ', h('b', {}, current), ' menjadi ', h('b', {}, used),
      `, jadi tabel nilai menampilkan kolom ${used}. Nilai ${current} yang sudah ada tetap tersimpan.`)
    : null;
  if (kinds.length === 1) {
    return change ? h('p', { class: 'note info', style: { margin: 0 } }, h('b', {}, `File ini berisi nilai ${used}. `), change) : null;
  }
  return h('div', { class: 'note info stack', style: { gap: '8px' } },
    h('div', {}, h('b', {}, `File ini berisi ${kinds.join(' dan ')}. `), 'Pilih nilai kedua yang dipakai di rapor; hanya kolom itu yang diimpor.'),
    h('div', { class: 'row', style: { gap: '18px' } }, kinds.map((k) => h('label', { class: 'check' },
      h('input', { type: 'radio', name: 'second-kind', checked: k === used, onchange: () => onChange(k) }), h('b', {}, k)))),
    change ? h('div', { class: 'small' }, change) : null);
}

/**
 * @param {object} app
 * @param {{ path?: string, scans?: object[], sheet?: string, modal?: object, onDone?: () => void }} [opts]
 *   path/scans/modal dipakai kalau dipanggil dari wizard impor biasa (file sudah dipilih).
 */
export async function importScoreWizard(app, { path, scans, sheet, modal, onDone } = {}) {
  if (!path) {
    try { path = await api.pickExcelFile(); } catch (e) { toast(errorText(e), 'error'); return; }
    if (!path) return;
  }
  modal ??= openModal({ title: 'Impor nilai mapel', wide: true, body: h('p', { class: 'muted' }, 'Membaca file…') });
  if (!scans) {
    try { scans = await api.scanExcel(path); } catch (e) { modal.setBody(h('div', { class: 'note danger' }, errorText(e))); return; }
  }
  const classes = app.classes();
  let sheetName = sheet || scans.find((s) => s.kind === 'scores')?.name || scans[0]?.name;
  let mapping = null;
  let preview = null;
  let error = '';
  let chosen = new Set();
  let classesTouched = false;
  let secondPick = null; // nilai kedua pilihan guru kalau file berisi lebih dari satu
  const current = app.data.settings.grading.second_label || 'PTS';

  async function load(next) {
    try {
      preview = await api.inspectScoreSheet(path, sheetName, next, secondPick);
      mapping = preview.mapping;
      error = '';
      if (!classesTouched) {
        // kelas yang disebut file (kolom / judul / nama sheet) dan ada di aplikasi; selain itu kelas yang sedang dibuka
        const fromFile = preview.classes.map((c) => c.name).filter((c) => classes.includes(c));
        chosen = new Set(fromFile.length ? fromFile : app.selectedClass && classes.includes(app.selectedClass) ? [app.selectedClass] : classes);
      }
    } catch (e) {
      preview = null;
      error = errorText(e);
    }
    draw();
  }
  const reload = () => load(mapping);

  const colLabel = (c) => `${c.letter} — ${c.header || '(tanpa judul)'}${c.samples.length ? ` · ${c.samples.join(', ')}` : ''}`;
  const val = (t) => t || h('span', { class: 'muted' }, '—');

  function scoreColumns() {
    const idCols = new Set(ID_FIELDS.map(([k]) => mapping[k]).filter((v) => v != null));
    const mapped = new Map(mapping.scores.map((s) => [s.col, s]));
    // kolom yang isinya angka, atau yang sudah dipilih sebagai nilai
    return preview.columns.filter((c) => !idCols.has(c.index)
      && (mapped.has(c.index) || c.samples.some((t) => /^-?\d+([.,]\d+)?$/.test(t.trim()))));
  }

  function setScore(col, value) {
    const rest = mapping.scores.filter((s) => s.col !== col);
    if (value) {
      const [subject, part] = JSON.parse(value);
      rest.push({ col, subject, part });
      rest.sort((a, b) => a.col - b.col);
    }
    mapping = { ...mapping, scores: rest };
    reload();
  }

  function draw() {
    const sheetPicker = scans.length > 1
      ? h('label', { class: 'field', style: { maxWidth: '320px' } }, h('span', { class: 'lbl' }, 'Sheet'),
        h('select', { onchange: (e) => { sheetName = e.target.value; classesTouched = false; load(null); } },
          scans.map((s) => h('option', { value: s.name, selected: s.name === sheetName }, s.name))))
      : h('p', {}, 'Sheet: ', h('b', {}, sheetName));
    if (!preview) {
      modal.setBody(h('div', { class: 'stack' }, h('p', { class: 'hint' }, 'File: ', h('b', {}, path)), sheetPicker,
        h('div', { class: 'note danger' }, error || 'Membaca…')));
      modal.setActions([{ label: 'Tutup', kind: 'quiet', onClick: (c) => c() }]);
      return;
    }

    const idSelects = ID_FIELDS.map(([key, label, required]) => h('label', { class: 'field' },
      h('span', { class: 'lbl' }, label, required ? ' *' : ''),
      h('select', { onchange: (e) => {
        const v = e.target.value === '' ? null : Number(e.target.value);
        mapping = { ...mapping, [key]: v, scores: mapping.scores.filter((s) => s.col !== v) };
        reload();
      } },
      required ? null : h('option', { value: '', selected: mapping[key] == null }, '(tidak ada)'),
      preview.columns.map((c) => h('option', { value: String(c.index), selected: mapping[key] === c.index }, colLabel(c))))));

    const options = (cur) => [
      cur && !cur.subject ? h('option', { value: JSON.stringify(['', cur.part]), selected: true }, '— pilih mapel —') : null,
      h('option', { value: '', selected: !cur }, '— bukan nilai —'),
      ...preview.subjects.map((s) => h('optgroup', { label: s.on_report ? s.name : `${s.name} (belum di rapor)` },
        PARTS.map(([p, t]) => h('option', { value: JSON.stringify([s.key, p]), selected: cur && cur.subject === s.key && cur.part === p }, `${s.name} · ${t}`)))),
    ];
    const cols = scoreColumns();
    const scoreTable = h('div', { class: 'sheet scroll', style: { maxHeight: '260px' } }, h('table', { class: 'ledger' },
      h('thead', {}, h('tr', {}, h('th', { style: { width: '46px' } }, 'Kolom'), h('th', {}, 'Judul di file'), h('th', {}, 'Contoh isi'), h('th', { style: { width: '320px' } }, 'Masuk sebagai'))),
      h('tbody', {}, cols.length
        ? cols.map((c) => {
          const cur = mapping.scores.find((s) => s.col === c.index);
          const skipped = cur && SECOND.includes(cur.part) && cur.part !== preview.second_used;
          return h('tr', {},
            h('td', { class: 'tabular muted' }, c.letter),
            h('td', {}, val(c.header)),
            h('td', { class: 'small muted' }, c.samples.join(', ')),
            h('td', {}, h('select', { 'aria-label': `Kolom ${c.letter}`, onchange: (e) => setScore(c.index, e.target.value) }, options(cur)),
              skipped ? h('div', { class: 'small muted' }, `tidak diimpor (nilai kedua = ${preview.second_used})`) : null));
        })
        : h('tr', {}, h('td', { colspan: 4, class: 'muted' }, 'Tidak ada kolom berisi angka di sheet ini.')))));

    // nilai tanpa nama mapel (kotak mapel di Excel lupa diisi): ditanyakan sekali untuk semua kolomnya
    const setGroup = (cols, subject) => {
      mapping = { ...mapping, scores: subject === null
        ? mapping.scores.filter((s) => !cols.includes(s.col))
        : mapping.scores.map((s) => (cols.includes(s.col) ? { ...s, subject } : s)) };
      reload();
    };
    const used = new Set(mapping.scores.map((s) => s.subject));
    const ask = preview.unnamed.map((u) => h('div', { class: 'note warn stack ask-subject', style: { gap: '8px' } },
      h('div', {}, h('b', {}, `Kolom ${u.letters} berisi nilai, tetapi nama mapelnya belum ditulis di Excel. `), 'Ini nilai mapel apa?'),
      h('select', { 'aria-label': `Mapel untuk kolom ${u.letters}`, style: { maxWidth: '360px' }, onchange: (e) => setGroup(u.cols, e.target.value === '-' ? null : e.target.value) },
        h('option', { value: '', selected: true, disabled: true }, '— pilih mapel —'),
        preview.subjects.filter((s) => !used.has(s.key)).map((s) => h('option', { value: s.key }, s.on_report ? s.name : `${s.name} (belum di rapor)`)),
        h('option', { value: '-' }, 'Lewati kolom ini'))));

    const classField = mapping.class == null
      ? h('label', { class: 'field', style: { maxWidth: '420px' } },
        h('span', { class: 'lbl' }, 'Kelas untuk semua baris'),
        h('select', { onchange: (e) => {
          mapping = { ...mapping, default_class: e.target.value };
          if (e.target.value) { chosen = new Set([e.target.value]); classesTouched = true; }
          reload();
        } },
        h('option', { value: '', selected: !mapping.default_class }, '(cocokkan ke kelas yang dicentang di bawah)'),
        classes.map((c) => h('option', { value: c, selected: mapping.default_class === c }, c)),
        mapping.default_class && !classes.includes(mapping.default_class)
          ? h('option', { value: mapping.default_class, selected: true }, `${mapping.default_class} (tidak ada di data siswa)`) : null),
        preview.class_source ? h('span', { class: 'hint' }, `Ditebak dari ${preview.class_source}. Ubah kalau keliru.`) : null)
      : null;

    const classBox = h('div', {},
      h('div', { class: 'eyebrow', style: { marginBottom: '8px' } }, 'Cocokkan nama dengan siswa di kelas'),
      h('div', { class: 'grid-3' }, classes.map((c) => h('label', { class: 'check' },
        h('input', { type: 'checkbox', checked: chosen.has(c), onchange: (e) => { classesTouched = true; e.target.checked ? chosen.add(c) : chosen.delete(c); } }), c))));

    // judul dua tingkat seperti di template: nama mapel di atas PH dan nilai keduanya
    const groups = [];
    for (const title of preview.parts) {
      const at = title.lastIndexOf(' · ');
      const name = title.slice(0, at);
      if (groups.at(-1)?.name !== name) groups.push({ name, parts: [] });
      groups.at(-1).parts.push(title.slice(at + 3));
    }
    const starts = new Set(); // kolom pertama tiap mapel, diberi garis pemisah
    groups.reduce((n, g) => { starts.add(n); return n + g.parts.length; }, 0);
    const edge = (i) => (starts.has(i) ? ' gl' : '');
    const table = h('div', { class: 'sheet scroll', style: { maxHeight: '260px' } }, h('table', { class: 'ledger score-prev' },
      h('thead', {},
        h('tr', {}, ['Baris', 'Nama', 'Kelas'].map((t) => h('th', { rowSpan: groups.length ? 2 : 1 }, t)),
          groups.map((g) => h('th', { class: 'group', colSpan: g.parts.length }, g.name))),
        groups.length ? h('tr', {}, groups.flatMap((g) => g.parts).map((t, i) => h('th', { class: `sub${edge(i)}` }, t))) : null),
      h('tbody', {}, preview.rows.map((r) => h('tr', {},
        h('td', { class: 'tabular muted' }, r.row), h('td', { class: 'name' }, r.name), h('td', {}, val(r.class_name)),
        r.values.map((v, i) => h('td', { class: `tabular c${edge(i)}` }, val(v))))))));

    modal.setBody(h('div', { class: 'stack' },
      h('p', { class: 'hint' }, 'File: ', h('b', {}, path)),
      sheetPicker,
      h('p', { class: 'hint' }, 'Kolom ditebak otomatis dari judul dan isinya. Cek pratinjau di bawah; kalau ada yang keliru, ganti pilihannya. Beberapa kolom PH untuk mapel yang sama (mis. NH 1, NH 2, NH 3) otomatis dirata-rata.'),
      h('div', { class: 'map-grid' }, idSelects),
      ask,
      h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '8px' } }, 'Kolom nilai'), scoreTable),
      secondChoice(preview.second_kinds, preview.second_used, current, (k) => { secondPick = k; reload(); }),
      classField,
      h('div', {}, h('div', { class: 'eyebrow', style: { marginBottom: '8px' } },
        `Pratinjau — ${preview.total} baris siswa${preview.total > preview.rows.length ? ` (${preview.rows.length} pertama)` : ''}`), table),
      preview.warnings.length ? h('div', { class: 'note warn small' }, h('ul', { style: { margin: 0 } }, preview.warnings.map((w) => h('li', {}, w)))) : null,
      classBox,
      h('p', { class: 'hint' }, 'Sel kosong di Excel tidak menghapus nilai yang sudah ada. Anda akan melihat ringkasan perubahan sebelum diterapkan.')));
    modal.setActions([
      { label: 'Batal', kind: 'quiet', onClick: (c) => c() },
      { label: 'Periksa', kind: 'primary', disabled: !preview.total, onClick: () => check() },
    ]);
  }

  const run = (apply) => api.importScoresMapped(path, sheetName, mapping, classes.filter((c) => chosen.has(c)), apply, preview.second_used);

  async function check() {
    if (preview.unnamed.length) {
      toast(`Pilih dulu mapel untuk kolom ${preview.unnamed[0].letters}`, 'error');
      modal.dlg.querySelector('.ask-subject')?.scrollIntoView({ block: 'center', behavior: 'smooth' });
      return;
    }
    if (!chosen.size) { toast('Pilih minimal satu kelas', 'error'); return; }
    modal.setActions([{ label: 'Memeriksa…', disabled: true }]);
    let rep;
    try { rep = await run(false); } catch (e) { toast(errorText(e), 'error'); draw(); return; }
    const list = (title, items, kind = 'warn') => items.length
      ? h('div', { class: `note ${kind} small` }, h('b', {}, `${title} (${items.length})`),
        h('ul', { style: { margin: '6px 0 0' } }, items.slice(0, 12).map((t) => h('li', {}, t)), items.length > 12 ? h('li', {}, `… dan ${items.length - 12} lagi`) : null))
      : null;
    const nothing = rep.values_set === 0 && !rep.second_previous;
    modal.setBody(h('div', { class: 'stack' },
      h('p', { class: `note ${nothing ? 'warn' : 'ok'}` },
        h('b', {}, nothing ? 'Tidak ada yang berubah. ' : 'Siap diterapkan. '),
        `${rep.matched} dari ${rep.rows_read} siswa cocok · ${rep.values_set} nilai baru/berubah`,
        rep.unchanged ? ` · ${rep.unchanged} sama seperti yang tersimpan` : '', '.'),
      rep.second_previous
        ? h('p', { class: 'note info', style: { margin: 0 } }, 'Nilai kedua di Pengaturan berganti dari ', h('b', {}, rep.second_previous), ' menjadi ', h('b', {}, rep.second_label), '.')
        : null,
      list('Nilai lama yang akan tertimpa', rep.overwritten),
      list('Nama dicocokkan secara perkiraan, mohon dicek', rep.approximate.map((a) => `${a.class_name}: "${a.from_name}" → ${a.to_name}`)),
      list('Nama tidak ditemukan (dilewati)', rep.unmatched.map((u) => `${u.name} — ${u.reason}`), 'danger'),
      list('Isian bukan angka 0–100 (dilewati)', rep.invalid, 'danger')));
    modal.setActions([
      { label: '← Kembali', kind: 'quiet', onClick: () => draw() },
      { label: nothing ? 'Tutup' : rep.values_set ? `Terapkan ${rep.values_set} nilai` : 'Terapkan', kind: 'primary', onClick: async (close) => {
        if (nothing) { close(); return; }
        modal.setActions([{ label: 'Menyimpan…', disabled: true }]);
        try {
          const done = await run(true);
          close();
          toast(`Nilai diimpor: ${done.values_set} nilai untuk ${done.matched} siswa${done.second_previous ? ` · nilai kedua sekarang ${done.second_label}` : ''}`, 'ok', 6000);
          onDone?.();
        } catch (e) { toast(errorText(e), 'error'); check(); }
      } },
    ]);
  }

  modal.setBody(h('p', { class: 'muted' }, 'Menebak susunan kolom…'));
  await load(null);
}
