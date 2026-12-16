//! Berbagi Pengaturan lewat satu file (`.eraport`): satu guru mengisi, guru lain tinggal memakai.
//!
//! Isi file hanya Pengaturan satu jenjang. Siswa, nilai, isian rapor, dan kata sandi aplikasi tidak ikut.
//!
//! Di laptop penerima, Pengaturan mengikuti file, kecuali:
//! - yang kosong di file tidak menghapus isian yang sudah diketik di laptop penerima;
//! - mapel, ATL, dan proyek yang sudah dipakai siswa di laptop penerima tidak dibuang.
//!
//! Isian siswa tidak berubah: nilai, penilaian ATL, dan narasi tetap milik mapel, ATL, dan proyek yang sama,
//! walaupun id-nya di kedua laptop berbeda. Sesudahnya kedua laptop memakai id yang sama (id dari file), jadi
//! form Excel dari guru lain juga cocok.

use crate::grading::fmt_num;
use crate::levels::LEVELS;
use crate::model::{
    canonical_key, class_sort_key, is_end_of_term, AppData, AtlConfig, GradingConfig, ProjectConfig, Settings, SubjectConfig,
};
use crate::names::{levenshtein, normalize_name, same_person};
use crate::subjects::same_subject;
use crate::view::{student_view, StudentView};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

const FORMAT: &str = "e-raport-pengaturan";
/// Dinaikkan hanya kalau file baru tidak bisa dipakai aplikasi lama.
const VERSION: u64 = 1;
pub const EXTENSION: &str = "eraport";
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const NOT_SETTINGS: &str = "Ini bukan file pengaturan E-Raport. Pilih file berakhiran .eraport dari guru lain.";
const DAMAGED: &str = "File ini rusak atau belum terkirim lengkap. Minta guru yang membagikan mengirimnya lagi.";

// ---------------------------------------------------------------- membuat file

pub fn file_name(level: &str) -> String {
    format!("Pengaturan E-Raport {level} {}.{EXTENSION}", jiff::Zoned::now().strftime("%Y-%m-%d"))
}

/// Isi file untuk guru lain. `signatures = false`: gambar tanda tangan tidak disertakan.
pub fn export(data: &AppData, level: &str, signatures: bool) -> Result<String, String> {
    // "format" harus paling depan, lihat `is_settings_file`
    #[derive(Serialize)]
    struct File<'a> {
        format: &'a str,
        version: u64,
        app_version: &'a str,
        level: &'a str,
        created_at: String,
        settings: &'a Settings,
    }
    let mut settings = data.settings.clone();
    settings.classes.extend(data.homerooms.iter().cloned());
    settings.classes.sort_by_key(|c| class_sort_key(&c.name));
    if !signatures {
        settings.principal_signature.clear();
        settings.classes.iter_mut().for_each(|c| c.homeroom_signature.clear());
    }
    serde_json::to_string(&File {
        format: FORMAT,
        version: VERSION,
        app_version: env!("CARGO_PKG_VERSION"),
        level,
        created_at: crate::store::now_utc(),
        settings: &settings,
    })
    .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- membaca file

/// File yang dipilih guru dan sudah dikenali.
#[derive(Debug)]
pub struct Shared {
    /// Jenjang asal ("SD", "SMP", "SMA"). Kosong = backup lama yang belum mencatat jenjang.
    pub level: String,
    pub created_at: Option<String>,
    /// File ini backup lengkap; yang dipakai hanya Pengaturannya.
    pub from_backup: bool,
    settings: Value,
}

/// Supaya file pengaturan tidak dipulihkan sebagai backup (isinya akan terbaca sebagai data tanpa siswa).
pub fn is_settings_file(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').starts_with(&format!("{{\"format\":\"{FORMAT}\""))
}

pub fn read_file(path: &Path) -> Result<Shared, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("File tidak bisa dibaca: {e}"))?.len();
    if size > MAX_BYTES {
        return Err(NOT_SETTINGS.into());
    }
    parse(&std::fs::read(path).map_err(|e| format!("File tidak bisa dibaca: {e}"))?)
}

fn parse(bytes: &[u8]) -> Result<Shared, String> {
    let v: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
        .map_err(|_| if bytes.is_empty() || is_settings_file(&String::from_utf8_lossy(bytes)) { DAMAGED } else { NOT_SETTINGS })?;
    let text = |v: &Value, key: &str| v[key].as_str().map(str::to_string);
    let settings = v.get("settings").filter(|s| s.is_object()).cloned().ok_or(NOT_SETTINGS)?;
    if v["format"] == FORMAT {
        if v["version"].as_u64().is_none_or(|n| n > VERSION) {
            return Err(format!(
                "File ini dibuat dengan E-Raport yang lebih baru ({}). Perbarui dulu aplikasi di laptop ini: Data & arsip → Cek pembaruan.",
                text(&v, "app_version").unwrap_or_default()
            ));
        }
        return Ok(Shared { level: text(&v, "level").unwrap_or_default(), created_at: text(&v, "created_at"), from_backup: false, settings });
    }
    if !v["students"].is_array() {
        return Err(NOT_SETTINGS.into());
    }
    let meta = &v["meta"];
    Ok(Shared { level: text(meta, "level").unwrap_or_default(), created_at: text(meta, "last_change_at"), from_backup: true, settings })
}

/// Pengaturan di file. Isian yang belum dikenal versi pembuat file mengikuti laptop ini.
fn incoming(local: &Settings, file: &Value) -> Result<Settings, String> {
    fn overlay(base: &mut Value, new: &Value) {
        match (base, new) {
            (Value::Object(b), Value::Object(n)) => n.iter().for_each(|(k, v)| overlay(b.entry(k.clone()).or_insert(Value::Null), v)),
            (b, n) => *b = n.clone(),
        }
    }
    let mut v = serde_json::to_value(local).map_err(|e| e.to_string())?;
    overlay(&mut v, file);
    let mut s: Settings = serde_json::from_value(v).map_err(|_| DAMAGED)?;
    // hanya gambar yang tersimpan di dalam file; alamat internet tidak dipakai
    let images = [&mut s.logo, &mut s.university_logo, &mut s.principal_signature];
    for img in images.into_iter().chain(s.classes.iter_mut().map(|c| &mut c.homeroom_signature)) {
        if !img.starts_with("data:image/") && img != "none" {
            img.clear();
        }
    }
    crate::settings::tidy(&mut s).map_err(|e| format!("Pengaturan di file ini tidak bisa dipakai: {e}"))?;
    Ok(s)
}

// ---------------------------------------------------------------- memakai file

/// Mapel, ATL, dan proyek masih bawaan aplikasi: belum diisi guru dan belum menerima pengaturan guru lain.
pub fn untouched(s: &Settings) -> bool {
    let initial = Settings::default();
    s.subjects == initial.subjects && s.atl == initial.atl && s.projects == initial.projects
}

/// Isian laptop ini yang diganti isi file.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Change {
    pub label: String,
    pub from: String,
    pub to: String,
}

/// Akibatnya bagi Pengaturan di laptop ini.
#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub changes: Vec<Change>,
    /// Mapel, ATL, dan proyek yang nama atau isinya diganti sesuai file. Teks bawaan aplikasi tidak dihitung.
    pub replaced: Vec<String>,
    /// Tidak ada di file, tetapi tetap disimpan karena sudah dipakai siswa.
    pub kept: Vec<String>,
    /// Pernah diisi guru di laptop ini, tidak ada di file, dan belum dipakai siswa.
    pub removed: Vec<String>,
    /// Nilai kedua (mis. "SAS") yang tetap dipakai walaupun di file berbeda, karena nilainya sudah ada di sini.
    pub second_kept: Option<String>,
    #[serde(skip)]
    subject_ids: BTreeMap<String, String>,
}

/// Ganti Pengaturan dengan isi file. Kalau gagal, `data` tidak berubah.
pub fn apply(data: &mut AppData, shared: &Shared) -> Result<Outcome, String> {
    let local = data.settings.clone();
    let initial = Settings::default();
    let used = Used::of(data);
    let mut s = incoming(&local, &shared.settings)?;
    let mut homerooms = data.homerooms.clone();
    let mut out = Outcome::default();

    // ---- identitas rapor
    let (mut principal, mut signature) = (local.principal_name.clone(), local.principal_signature.clone());
    adopt_person(&mut principal, &mut signature, &s.principal_name, &s.principal_signature);
    s.principal_name = principal;
    s.principal_signature = signature;
    if s.university_logo.is_empty() {
        s.university_logo = local.university_logo.clone();
    }
    for (label, text, own, default) in [
        ("Nama sekolah", &mut s.school_name, &local.school_name, &initial.school_name),
        ("Judul rapor", &mut s.report_title, &local.report_title, &initial.report_title),
        ("Sub-judul", &mut s.report_subtitle, &local.report_subtitle, &initial.report_subtitle),
        ("Tahun ajaran", &mut s.academic_year, &local.academic_year, &initial.academic_year),
        ("Tempat & tanggal", &mut s.place_date, &local.place_date, &initial.place_date),
        ("Kepala sekolah", &mut s.principal_name, &local.principal_name, &initial.principal_name),
        ("Jabatan kepala sekolah", &mut s.principal_title, &local.principal_title, &initial.principal_title),
        ("Jabatan wali kelas", &mut s.homeroom_title, &local.homeroom_title, &initial.homeroom_title),
    ] {
        fill(text, own, Some(default));
        note(&mut out.changes, label, own, text, default);
    }
    let signing = |s: &Settings| if s.digital_signature { "digital" } else { "basah" };
    note(&mut out.changes, "Ukuran kertas", &local.paper_size, &s.paper_size, &initial.paper_size);
    note(&mut out.changes, "Tanda tangan", signing(&local), signing(&s), signing(&initial));
    let side = |s: &Settings| if s.homeroom_on_left { "wali kelas di kiri" } else { "kepala sekolah di kiri" };
    note(&mut out.changes, "Posisi tanda tangan", side(&local), side(&s), side(&initial));

    // ---- wali kelas: kelas yang belum ada siswanya di sini menunggu di `homerooms`
    let from_file = std::mem::replace(&mut s.classes, local.classes.clone());
    for f in from_file {
        if let Some(c) = s.classes.iter_mut().find(|c| c.name == f.name) {
            let before = c.homeroom_teacher.clone();
            adopt_person(&mut c.homeroom_teacher, &mut c.homeroom_signature, &f.homeroom_teacher, &f.homeroom_signature);
            note(&mut out.changes, &format!("Wali kelas {}", c.name), &before, &c.homeroom_teacher, "");
        } else if !f.homeroom_teacher.is_empty() {
            homerooms.retain(|h| h.name != f.name);
            homerooms.push(f);
        }
    }

    // ---- rumus & predikat
    if is_end_of_term(s.grading.second()) != local.grading.second_is_end_of_term() && used.second(&local.grading) {
        s.grading.second_label = local.grading.second_label.clone();
        out.second_kept = Some(local.grading.second().to_string());
    }
    note(&mut out.changes, "Rumus nilai akhir", &formula(&local.grading), &formula(&s.grading), &formula(&initial.grading));
    note(&mut out.changes, "Rentang predikat", &ranges(&local.grading), &ranges(&s.grading), &ranges(&initial.grading));
    if used.attendance {
        s.effective_days = local.effective_days; // persentase kehadiran yang sudah dihitung tidak berubah
    }

    // ---- bank kalimat: kalimat yang ditambahkan guru di laptop ini tetap ada
    let known: HashSet<String> = s.narrative_bank.iter().chain(&initial.narrative_bank).map(|p| normalize_name(&p.text)).collect();
    s.narrative_bank.extend(local.narrative_bank.iter().filter(|p| !known.contains(&normalize_name(&p.text))).cloned());

    // ---- mapel, ATL, proyek
    let subjects = join_subjects(std::mem::take(&mut s.subjects), &local, &initial, &used);
    let atl = join_atl(std::mem::take(&mut s.atl), &local, &initial, &used);
    let projects = join_projects(std::mem::take(&mut s.projects), &local, &initial, &used);
    out.replaced.extend(subjects.replaced.iter().map(|x| format!("Mapel {}", x.name)));
    out.replaced.extend(atl.replaced.iter().map(|x| format!("ATL {}", x.name)));
    out.replaced.extend(projects.replaced.iter().map(project_label));
    out.kept.extend(subjects.kept.iter().map(|x| format!("Mapel {}", x.name)));
    out.kept.extend(atl.kept.iter().map(|x| format!("ATL {}", x.name)));
    out.kept.extend(projects.kept.iter().map(project_label));
    out.removed.extend(subjects.dropped.iter().filter(|x| !initial.subjects.contains(x)).map(|x| format!("Mapel {}", x.name)));
    out.removed.extend(atl.dropped.iter().filter(|x| !initial.atl.contains(x)).map(|x| format!("ATL {}", x.name)));
    out.removed.extend(projects.dropped.iter().filter(|x| !initial.projects.contains(x) && !content(x).is_empty()).map(project_label));

    let mut students = data.students.clone();
    for st in &mut students {
        st.subject_notes = subjects.move_entries(std::mem::take(&mut st.subject_notes));
        st.atl = atl.move_entries(std::mem::take(&mut st.atl));
        for p in &mut st.projects {
            p.project_id = projects.new_id(&p.project_id);
        }
    }
    out.subject_ids = subjects.ids;
    s.subjects = subjects.items;
    s.atl = atl.items;
    s.projects = projects.items;
    crate::settings::tidy(&mut s)?;

    data.students = students;
    data.homerooms = homerooms;
    crate::settings::replace(data, s);
    Ok(out)
}

fn note(changes: &mut Vec<Change>, label: &str, from: &str, to: &str, initial: &str) {
    let (from, to) = (from.trim(), to.trim());
    // yang belum pernah diubah guru tidak perlu diceritakan
    let untouched = from.is_empty() || from == initial.trim() || LEVELS.iter().any(|l| l.school == from);
    if !untouched && from != to {
        changes.push(Change { label: label.into(), from: from.into(), to: to.into() });
    }
}

/// Nama dan gambar tanda tangan satu paket: tanda tangan lama tidak boleh tercetak di bawah nama orang lain.
fn adopt_person(name: &mut String, sign: &mut String, file_name: &str, file_sign: &str) {
    if file_name.trim().is_empty() && !name.trim().is_empty() {
        return; // di file belum diisi
    }
    if !file_sign.is_empty() || !same_person(name, file_name) {
        *sign = file_sign.to_string();
    }
    *name = file_name.trim().to_string();
}

fn formula(g: &GradingConfig) -> String {
    format!("PH {}% + {} {}%", fmt_num(g.weight_ph), g.second(), fmt_num(g.weight_pts))
}

fn ranges(g: &GradingConfig) -> String {
    let mut bands = g.bands.clone();
    bands.sort_by(|a, b| b.min.total_cmp(&a.min));
    bands.iter().map(|b| format!("{} {}–{}", b.code, fmt_num(b.min), fmt_num(b.max))).collect::<Vec<_>>().join(", ")
}

fn project_label(p: &ProjectConfig) -> String {
    if p.theme.trim().is_empty() { p.name.clone() } else { format!("{} — {}", p.name, p.theme.trim()) }
}

// ---------------------------------------------------------------- yang sudah dipakai siswa

/// Yang sudah punya isian siswa di laptop ini.
#[derive(Default)]
struct Used {
    /// Kunci "Sumber nilai" yang sudah berisi nilai.
    scores: BTreeSet<String>,
    /// Id mapel yang punya indikator khusus siswa.
    notes: BTreeSet<String>,
    atl: BTreeSet<String>,
    projects: BTreeSet<String>,
    mid_term: bool,
    end_of_term: bool,
    attendance: bool,
}

impl Used {
    fn of(data: &AppData) -> Self {
        let filled = |t: &String| !t.trim().is_empty();
        let mut u = Used::default();
        for s in &data.students {
            for (key, e) in s.scores.iter().filter(|(_, e)| !e.is_empty()) {
                u.scores.insert(key.clone());
                u.mid_term |= e.pts.is_some();
                u.end_of_term |= e.sas.is_some();
            }
            u.notes.extend(s.subject_notes.iter().filter(|(_, t)| filled(t)).map(|(id, _)| id.clone()));
            u.atl.extend(s.atl.iter().filter(|(_, e)| filled(&e.grade) || filled(&e.indicator)).map(|(id, _)| id.clone()));
            u.projects.extend(s.projects.iter().map(|p| p.project_id.clone()));
            u.attendance |= filled(&s.attendance) || s.attendance_s.or(s.attendance_i).or(s.attendance_a).is_some();
        }
        u
    }

    fn second(&self, g: &GradingConfig) -> bool {
        if g.second_is_end_of_term() { self.end_of_term } else { self.mid_term }
    }
}

// ---------------------------------------------------------------- menggabungkan daftar

trait Item: Clone {
    fn id(&self) -> &String;
    fn set_id(&mut self, id: String);
}
macro_rules! item {
    ($($t:ty),*) => {$(
        impl Item for $t {
            fn id(&self) -> &String { &self.id }
            fn set_id(&mut self, id: String) { self.id = id; }
        }
    )*};
}
item!(SubjectConfig, AtlConfig, ProjectConfig);

struct Joined<T> {
    /// Isi file, lalu milik laptop ini yang tetap disimpan.
    items: Vec<T>,
    /// Milik laptop ini yang teksnya diganti isi file.
    replaced: Vec<T>,
    kept: Vec<T>,
    dropped: Vec<T>,
    /// Id di laptop ini → id sesudah digabung.
    ids: BTreeMap<String, String>,
    /// Id bawaan aplikasi yang dipakai isi file.
    builtin_ids: BTreeSet<String>,
}

impl<T> Joined<T> {
    fn new_id(&self, id: &str) -> String {
        match self.ids.get(id) {
            Some(new) => new.clone(),
            // isian yang mapel/ATL/proyeknya sudah dihapus di sini tidak boleh menempel ke isi file yang kebetulan
            // memakai id bawaan yang sama; id buatan guru selalu unik, jadi barangnya pasti sama
            None if self.builtin_ids.contains(id) => format!("{id}-lama"),
            None => id.to_string(),
        }
    }

    /// Isian siswa dengan id yang baru. Kalau dua isian bertemu, yang tampil di laptop ini yang dipakai.
    fn move_entries<V>(&self, entries: BTreeMap<String, V>) -> BTreeMap<String, V> {
        let (shown, hidden): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(id, _)| self.ids.contains_key(id));
        hidden.into_iter().chain(shown).map(|(id, v)| (self.new_id(&id), v)).collect()
    }
}

type Same<'a, T> = &'a dyn Fn(&T, &T) -> bool;

/// Gabungkan daftar dari file dengan daftar di laptop ini.
/// - `same`: cara mengenali isi yang sama (file, laptop ini), dari yang paling pasti. Satu lawan satu.
/// - `merge`: melengkapi isi file dari pasangannya di laptop ini; `true` kalau ada teks yang diganti.
/// - `keep`: yang tidak ada di file tetapi tetap disimpan.
fn join<T: Item>(file: Vec<T>, local: &[T], initial: &[T], same: &[Same<T>], merge: &dyn Fn(&mut T, &T) -> bool, keep: &dyn Fn(&T) -> bool) -> Joined<T> {
    let mut pair: Vec<Option<usize>> = vec![None; file.len()];
    for rule in same {
        for (i, f) in file.iter().enumerate() {
            if pair[i].is_none() {
                pair[i] = (0..local.len()).find(|j| !pair.contains(&Some(*j)) && rule(f, &local[*j]));
            }
        }
    }
    let file_ids: BTreeSet<String> = file.iter().map(|f| f.id().clone()).collect();
    let builtin_ids = initial.iter().map(|d| d.id().clone()).filter(|id| file_ids.contains(id)).collect();
    let mut out = Joined { items: file, replaced: Vec::new(), kept: Vec::new(), dropped: Vec::new(), ids: BTreeMap::new(), builtin_ids };
    for (f, j) in out.items.iter_mut().zip(&pair) {
        if let Some(l) = j.map(|j| &local[j]) {
            if merge(f, l) {
                out.replaced.push(l.clone());
            }
            out.ids.insert(l.id().clone(), f.id().clone());
        }
    }
    let stamp = jiff::Timestamp::now().as_millisecond();
    for (j, l) in local.iter().enumerate().filter(|(j, _)| !pair.contains(&Some(*j))) {
        if !keep(l) {
            out.dropped.push(l.clone());
            continue;
        }
        let mut l = l.clone();
        let old = l.id().clone();
        if file_ids.contains(&old) {
            l.set_id(format!("x{stamp:x}{j}")); // id-nya dipakai isi file yang lain
        }
        out.ids.insert(old, l.id().clone());
        out.kept.push(l.clone());
        out.items.push(l);
    }
    out
}

/// Id yang dibuat saat guru menambah baris selalu unik, jadi id sama = barang yang sama. Id bawaan aplikasi
/// ("p1", "caring") ada di semua laptop dan isinya bisa saja sudah diganti.
fn same_own_id<T: Item>(f: &T, l: &T, initial: &[T]) -> bool {
    f.id() == l.id() && !initial.iter().any(|d| d.id() == f.id())
}

/// Yang kosong di file diisi dari laptop ini, kalau memang pernah diketik (bukan teks bawaan aplikasi).
/// `true` kalau teks di laptop ini diganti isi file.
fn fill(file: &mut String, local: &str, initial: Option<&String>) -> bool {
    let typed = !local.trim().is_empty() && initial.is_none_or(|d| d.trim() != local.trim());
    if typed && file.trim().is_empty() {
        *file = local.to_string();
    }
    typed && normalize_name(file) != normalize_name(local)
}

fn join_subjects(file: Vec<SubjectConfig>, local: &Settings, initial: &Settings, used: &Used) -> Joined<SubjectConfig> {
    let key = |x: &SubjectConfig| canonical_key(&x.source_key);
    let claimed: BTreeSet<String> = file.iter().map(key).collect();
    join(
        file,
        &local.subjects,
        &initial.subjects,
        &[
            &|f, l| same_own_id(f, l, &initial.subjects),
            &|f, l| normalize_name(&f.name) == normalize_name(&l.name),
            &|f, l| key(f) == key(l),
            &|f, l| same_subject(&f.name, &l.name) || same_subject(&f.source_key, &l.source_key),
        ],
        &|f, l| {
            let d = initial.subjects.iter().find(|d| d.id == l.id);
            let mut replaced = fill(&mut f.name, &l.name, d.map(|d| &d.name)) | fill(&mut f.indicator, &l.indicator, d.map(|d| &d.indicator));
            for (religion, text) in l.religion_indicators.iter().filter(|(_, t)| !t.trim().is_empty()) {
                replaced |= fill(f.religion_indicators.entry(religion.clone()).or_default(), text, None);
            }
            // nilai yang sudah ada di laptop ini tersimpan dengan "Sumber nilai" yang lama
            if used.scores.contains(&key(l)) && !used.scores.contains(&key(f)) && !claimed.contains(&key(l)) {
                f.source_key = l.source_key.clone();
            }
            replaced
        },
        // mapel contoh bawaan tidak perlu dipertahankan: nilainya tetap tersimpan walaupun tidak ada di daftar
        &|l| used.notes.contains(&l.id) || (used.scores.contains(&key(l)) && !initial.subjects.contains(l)),
    )
}

/// Kata-kata nama ATL tanpa "Skills".
fn attribute_words(name: &str) -> Vec<String> {
    normalize_name(name).split(' ').filter(|w| !matches!(*w, "" | "SKILL" | "SKILLS")).map(str::to_string).collect()
}

/// "Self Management" = "Self-Management Skills"; beda satu huruf dianggap salah ketik.
fn same_attribute(a: &str, b: &str) -> bool {
    let (a, b) = (attribute_words(a).concat(), attribute_words(b).concat());
    !a.is_empty() && (a == b || (a.len().min(b.len()) >= 6 && levenshtein(&a, &b) <= 1))
}

/// Atribut bawaan yang namanya diganti, tetapi maksudnya masih sama: "Thinking Skills" → "Critical Thinking Skills",
/// atau namanya diterjemahkan dan indikatornya tetap. "Caring" yang diganti menjadi "Principled" bukan.
fn renamed_attribute(f: &AtlConfig, l: &AtlConfig) -> bool {
    let words = attribute_words(&l.name);
    let same_indicator = !l.indicator.trim().is_empty() && normalize_name(&f.indicator) == normalize_name(&l.indicator);
    f.id == l.id && (same_indicator || attribute_words(&f.name).iter().any(|w| w.len() >= 4 && words.contains(w)))
}

fn join_atl(file: Vec<AtlConfig>, local: &Settings, initial: &Settings, used: &Used) -> Joined<AtlConfig> {
    join(
        file,
        &local.atl,
        &initial.atl,
        &[
            &|f, l| same_own_id(f, l, &initial.atl),
            &|f, l| normalize_name(&f.name) == normalize_name(&l.name),
            &|f, l| same_attribute(&f.name, &l.name),
            &renamed_attribute,
        ],
        &|f, l| {
            let d = initial.atl.iter().find(|d| d.id == l.id);
            let mut replaced = fill(&mut f.name, &l.name, d.map(|d| &d.name)) | fill(&mut f.indicator, &l.indicator, d.map(|d| &d.indicator));
            for (code, text) in l.levels.iter().filter(|(_, t)| !t.trim().is_empty()) {
                replaced |= fill(f.levels.entry(code.clone()).or_default(), text, None);
            }
            replaced
        },
        &|l| used.atl.contains(&l.id),
    )
}

fn content(p: &ProjectConfig) -> String {
    normalize_name(&format!("{} {} {}", p.theme, p.central_idea, p.lines_of_inquiry))
}

/// Kalimat yang sama atau hanya diperbaiki sedikit (paling banyak seperlimanya).
fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (normalize_name(a), normalize_name(b));
    !a.is_empty() && !b.is_empty() && levenshtein(&a, &b) * 5 <= a.chars().count().max(b.chars().count())
}

fn join_projects(file: Vec<ProjectConfig>, local: &Settings, initial: &Settings, used: &Used) -> Joined<ProjectConfig> {
    // "Project 1" bawaan berisi contoh dari template; selama belum dipakai siswa, itu sama dengan kosong
    let samples: Vec<String> = initial.projects.iter().map(content).filter(|c| !c.is_empty()).collect();
    let own = |p: &ProjectConfig| !content(p).is_empty() && !samples.contains(&content(p));
    let empty = |l: &ProjectConfig| !own(l) && !(used.projects.contains(&l.id) && !content(l).is_empty());
    // Nomor proyek yang sama ("Project 2") hanya berarti proyek yang sama kalau isinya tidak bertentangan:
    // narasi siswa tidak boleh pindah ke proyek lain.
    let fits = |f: &ProjectConfig, l: &ProjectConfig| {
        content(f).is_empty() || empty(l) || alike(&f.theme, &l.theme) || alike(&f.central_idea, &l.central_idea)
    };
    let same_name = |f: &ProjectConfig, l: &ProjectConfig| normalize_name(&f.name) == normalize_name(&l.name);
    let replaced: Vec<ProjectConfig> = file.iter().filter(|f| own(f)).cloned().collect();
    join(
        file,
        &local.projects,
        &initial.projects,
        &[
            &|f, l| same_own_id(f, l, &initial.projects),
            &|f, l| !l.central_idea.trim().is_empty() && normalize_name(&f.central_idea) == normalize_name(&l.central_idea),
            &|f, l| f.id == l.id && fits(f, l),
            &|f, l| same_name(f, l) && fits(f, l),
        ],
        &|f, l| {
            let d = initial.projects.iter().find(|d| d.id == l.id);
            fill(&mut f.name, &l.name, d.map(|d| &d.name))
                | fill(&mut f.theme, &l.theme, d.map(|d| &d.theme))
                | fill(&mut f.central_idea, &l.central_idea, d.map(|d| &d.central_idea))
                | fill(&mut f.lines_of_inquiry, &l.lines_of_inquiry, d.map(|d| &d.lines_of_inquiry))
                | fill(&mut f.facilitators, &l.facilitators, None)
        },
        &|l| used.projects.contains(&l.id) || (own(l) && !replaced.iter().any(|f| f.id == l.id || same_name(f, l))),
    )
}

// ---------------------------------------------------------------- pratinjau

/// Isi file dan akibatnya, ditampilkan sebelum dipakai. Dihitung dengan benar-benar memakainya pada salinan data.
#[derive(Debug, Serialize)]
pub struct Preview {
    pub created_at: Option<String>,
    pub from_backup: bool,
    pub school_name: String,
    pub report_subtitle: String,
    pub academic_year: String,
    pub subjects: Vec<String>,
    pub atl: Vec<String>,
    /// Proyek yang sudah ada isinya.
    pub projects: Vec<String>,
    pub phrases: usize,
    pub formula: String,
    pub ranges: String,
    /// Kelas yang nama wali kelasnya sudah diisi.
    pub homerooms: Vec<String>,
    pub signatures: usize,
    #[serde(flatten)]
    pub outcome: Outcome,
    pub students: usize,
    /// Siswa yang predikat mapelnya berubah.
    pub marks_changed: usize,
    /// Rapor tanpa catatan, sebelum dan sesudah.
    pub ready_before: usize,
    pub ready_after: usize,
}

pub fn preview(data: &AppData, shared: &Shared) -> Result<Preview, String> {
    let file = incoming(&data.settings, &shared.settings)?;
    let mut next = data.clone();
    let outcome = apply(&mut next, shared)?;
    let views = |d: &AppData| -> Vec<StudentView> { d.students.iter().map(|s| student_view(s, &d.settings)).collect() };
    let (before, after) = (views(data), views(&next));
    let mark_changed = |b: &StudentView, a: &StudentView| {
        b.subjects.iter().any(|x| {
            let same = outcome.subject_ids.get(&x.subject_id).and_then(|id| a.subjects.iter().find(|y| &y.subject_id == id));
            same.is_some_and(|y| y.result.code != x.result.code)
        })
    };
    let ready = |v: &[StudentView]| v.iter().filter(|s| s.issues.is_empty()).count();
    Ok(Preview {
        created_at: shared.created_at.clone(),
        from_backup: shared.from_backup,
        subjects: file.subjects.iter().map(|x| x.name.clone()).collect(),
        atl: file.atl.iter().map(|x| x.name.clone()).collect(),
        projects: file.projects.iter().filter(|p| !content(p).is_empty()).map(project_label).collect(),
        phrases: file.narrative_bank.len(),
        formula: formula(&file.grading),
        ranges: ranges(&file.grading),
        homerooms: file.classes.iter().filter(|c| !c.homeroom_teacher.is_empty()).map(|c| c.name.clone()).collect(),
        signatures: usize::from(!file.principal_signature.is_empty()) + file.classes.iter().filter(|c| !c.homeroom_signature.is_empty()).count(),
        school_name: file.school_name,
        report_subtitle: file.report_subtitle,
        academic_year: file.academic_year,
        students: data.students.len(),
        marks_changed: before.iter().zip(&after).filter(|(b, a)| mark_changed(b, a)).count(),
        ready_before: ready(&before),
        ready_after: ready(&after),
        outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{import_form, write_form, FormImportReport, FormRequest};
    use crate::importer::ensure_class_configs;
    use crate::model::{Band, ClassConfig, Phrase, ProjectEntry, RatingEntry, ScoreEntry, Student};

    const PNG: &str = "data:image/png;base64,AAAA";
    const PNG2: &str = "data:image/png;base64,BBBB";

    fn subject(id: &str, name: &str, source: &str, indicator: &str) -> SubjectConfig {
        SubjectConfig { id: id.into(), name: name.into(), source_key: source.into(), indicator: indicator.into(), ..Default::default() }
    }

    fn attribute(id: &str, name: &str, indicator: &str) -> AtlConfig {
        AtlConfig { id: id.into(), name: name.into(), indicator: indicator.into(), ..Default::default() }
    }

    fn project(id: &str, name: &str, theme: &str, central_idea: &str) -> ProjectConfig {
        ProjectConfig { id: id.into(), name: name.into(), theme: theme.into(), central_idea: central_idea.into(), ..Default::default() }
    }

    fn homeroom(class: &str, teacher: &str, signature: &str) -> ClassConfig {
        ClassConfig { name: class.into(), homeroom_teacher: teacher.into(), homeroom_signature: signature.into() }
    }

    fn student(id: &str, name: &str, class: &str) -> Student {
        Student { id: id.into(), nisn: format!("00987654{id}"), name: name.into(), class_name: class.into(), ..Default::default() }
    }

    fn rate(s: &mut Student, atl: &str, grade: &str) {
        s.atl.insert(atl.into(), RatingEntry { grade: grade.into(), indicator: String::new() });
    }

    fn score(s: &mut Student, key: &str, ph: f64, pts: f64) {
        s.scores.insert(key.into(), ScoreEntry { ph: Some(ph), pts: Some(pts), ..Default::default() });
    }

    fn narrate(s: &mut Student, project: &str, text: &str) {
        s.projects.push(ProjectEntry { project_id: project.into(), understanding: "ME".into(), inquiry: "AE".into(), narrative: text.into() });
    }

    /// Guru pertama: pengaturannya sudah lengkap, siswa dan nilainya juga sudah ada.
    fn first_teacher() -> AppData {
        let mut d = AppData::default();
        let s = &mut d.settings;
        s.principal_name = "Drs. Nyoman Suarta, M.Pd.".into();
        s.principal_signature = PNG.into();
        s.university_logo = PNG2.into();
        s.report_subtitle = "STUDENT PROGRESS REPORT — TERM 2".into();
        s.place_date = "Singaraja, 18 Juni 2027".into();
        s.digital_signature = true;
        s.paper_size = "F4".into();
        s.grading.weight_ph = 60.0;
        s.grading.weight_pts = 40.0;
        s.info_fields[2].label = "NISN".into();
        s.subjects = vec![
            subject("ipa", "Science (IPA)", "IPA", "Investigates and explains."),
            subject("bindo", "Language: Bahasa Indonesia", "B. INDO", "Membaca dan menulis."),
            subject("mmb3x9k2abc", "Mathematics", "MAT", "Solves problems."),
        ];
        s.atl = vec![attribute("inquirer", "Inquirer", "Asks good questions."), attribute("amb3x9k2def", "Research Skills", "Uses sources.")];
        s.atl[0].levels.insert("EE".into(), "Always asks.".into());
        s.projects = vec![
            project("p1", "Project 1", "How the World Works", "Energy changes form."),
            project("p2", "Project 2", "Sharing the Planet", "Water is shared by all living things."),
            project("pmb3x9k2ghi", "Project 3", "", ""),
        ];
        s.narrative_bank.truncate(3);
        s.narrative_bank.push(Phrase { id: "kmb3".into(), category: "EE".into(), text: "{name} led the group.".into() });
        s.classes = vec![homeroom("IX-1", "Ni Ketut Ayu, S.Pd.", PNG), homeroom("IX-2", "I Gede Budi, M.Pd.", "")];
        let mut a = student("7001", "Adi Putra Wijaya", "IX-1");
        score(&mut a, "IPA", 88.0, 92.0);
        rate(&mut a, "inquirer", "EE");
        narrate(&mut a, "p1", "Adi explained energy.");
        d.students = vec![a, student("7002", "Bella Kirana", "IX-2")];
        d.score_columns = vec!["IPA".into()];
        d
    }

    fn send(from: &AppData) -> Shared {
        parse(export(from, "SMP", true).unwrap().as_bytes()).unwrap()
    }

    fn json<T: Serialize>(v: &T) -> Value {
        serde_json::to_value(v).unwrap()
    }

    #[test]
    fn a_new_laptop_gets_exactly_the_first_teachers_settings() {
        let first = first_teacher();
        let mut second = AppData::default();
        let out = apply(&mut second, &send(&first)).unwrap();
        let mut expected = first.settings.clone();
        // kelasnya belum ada di laptop kedua: namanya menunggu sampai siswa diimpor
        assert_eq!(second.homerooms, std::mem::take(&mut expected.classes));
        assert_eq!(json(&second.settings), json(&expected));
        assert_eq!((out.changes, out.kept, out.removed, out.second_kept), (vec![], vec![], vec![], None));
        assert!(second.students.is_empty() && second.score_columns.is_empty());
    }

    #[test]
    fn only_a_laptop_that_still_has_the_built_in_lists_is_told_to_ask_another_teacher() {
        let mut d = AppData::default();
        crate::model::migrate(&mut d);
        d.settings.school_name = "SD Laboratorium Undiksha Singaraja".into();
        assert!(untouched(&d.settings), "\"Project 1\" bawaan berisi contoh, bukan isian guru");
        apply(&mut d, &send(&first_teacher())).unwrap();
        assert!(!untouched(&d.settings));
    }

    #[test]
    fn the_file_holds_settings_only() {
        let mut first = first_teacher();
        first.meta.last_external_backup_dir = Some("E:\\Rahasia".into());
        let text = export(&first, "SMP", true).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 6, "{keys:?}");
        for key in ["format", "version", "app_version", "level", "created_at", "settings"] {
            assert!(v.get(key).is_some(), "{key}");
        }
        for private in ["Adi Putra", "Bella", "00987654", "Adi explained", "Rahasia", "7001"] {
            assert!(!text.contains(private), "{private}");
        }
    }

    #[test]
    fn homeroom_teachers_appear_when_their_class_is_imported() {
        let mut second = AppData::default();
        apply(&mut second, &send(&first_teacher())).unwrap();
        assert!(second.settings.classes.is_empty(), "kelas tanpa siswa tidak boleh muncul");
        second.students.push(student("7001", "Adi Putra Wijaya", "IX-1"));
        ensure_class_configs(&mut second);
        assert_eq!(second.settings.classes, vec![homeroom("IX-1", "Ni Ketut Ayu, S.Pd.", PNG)]);
        assert_eq!(second.homerooms.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["IX-2"]);
        // dibagikan lagi ke guru ketiga: wali kelas yang masih menunggu tetap ikut
        let mut third = AppData::default();
        apply(&mut third, &send(&second)).unwrap();
        assert_eq!(third.homerooms.len(), 2);
    }

    /// Guru pertama menyerahkan kelas IX-1 lewat form Excel "salinan data lengkap".
    fn hand_over_class(from: &AppData, to: &mut AppData, name: &str) -> FormImportReport {
        let path = std::env::temp_dir().join(format!("eraport-bagikan-{name}-{}.xlsx", std::process::id()));
        let req = FormRequest { classes: vec!["IX-1".into()], include_attendance: true, include_snapshot: true, ..Default::default() };
        write_form(from, &req, &path).unwrap();
        let report = import_form(to, &path).unwrap();
        let _ = std::fs::remove_file(&path);
        report
    }

    fn report_of_adi(d: &AppData) -> Value {
        let v = student_view(d.students.iter().find(|s| s.name == "Adi Putra Wijaya").unwrap(), &d.settings);
        json(&(v.subjects, v.atl, v.projects, v.issues))
    }

    #[test]
    fn class_data_from_the_same_teacher_fits_after_receiving_the_settings() {
        let mut first = first_teacher();
        rate(&mut first.students[0], "amb3x9k2def", "ME");
        let mut second = AppData::default();
        apply(&mut second, &send(&first)).unwrap();
        hand_over_class(&first, &mut second, "sesudah");
        let class = second.settings.classes.iter().find(|c| c.name == "IX-1");
        assert_eq!(class, Some(&homeroom("IX-1", "Ni Ketut Ayu, S.Pd.", PNG)), "form membawa nama wali tanpa gambar tanda tangannya");
        assert_eq!(report_of_adi(&second), report_of_adi(&first));
    }

    #[test]
    fn class_data_imported_before_the_settings_is_not_lost() {
        let mut first = first_teacher();
        rate(&mut first.students[0], "amb3x9k2def", "ME");
        first.students[0].subject_notes.insert("mmb3x9k2abc".into(), "Counts quickly.".into());
        let mut second = AppData::default();
        let report = hand_over_class(&first, &mut second, "sebelum");
        assert_eq!(second.settings.projects[0].theme, "How the World Works", "bukan contoh bawaan aplikasi");
        assert!(report.notes.iter().any(|n| n.contains("Terima dari guru lain")), "{:?}", report.notes);

        let out = apply(&mut second, &send(&first)).unwrap();
        assert_eq!((out.kept, out.removed), (vec![], vec![]));
        let report = hand_over_class(&first, &mut second, "ulang");
        assert!(!report.notes.iter().any(|n| n.contains("Terima dari guru lain")), "{:?}", report.notes);
        assert_eq!(report_of_adi(&second), report_of_adi(&first));
    }

    #[test]
    fn signature_images_can_be_left_out() {
        let first = first_teacher();
        let text = export(&first, "SMP", false).unwrap();
        assert!(!text.contains(PNG) && text.contains(PNG2), "logo tetap ikut, tanda tangan tidak");
        let mut second = AppData::default();
        apply(&mut second, &parse(text.as_bytes()).unwrap()).unwrap();
        assert_eq!(second.settings.principal_name, "Drs. Nyoman Suarta, M.Pd.");
        assert!(second.settings.principal_signature.is_empty() && second.homerooms[0].homeroom_signature.is_empty());
    }

    #[test]
    fn student_entries_stay_with_the_same_subject_attribute_and_project() {
        // Guru kedua sudah menambah sendiri barang yang sama (id acak berbeda) dan sudah mengisi siswanya.
        let mut second = AppData::default();
        let s = &mut second.settings;
        s.subjects[1].source_key = "Indo".into();
        s.subjects.push(subject("mzz1", "Matematika", "MTK", ""));
        s.atl.push(attribute("azz1", "Research skill", ""));
        s.projects[1] = project("p2", "Project 2", "How the World Works", "Energy changes form.");
        s.projects.push(project("pzz1", "Project 8", "sharing the planet", "Water is shared by all living things!"));
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        score(&mut a, "INDO", 96.0, 98.0);
        score(&mut a, "MTK", 90.0, 92.0);
        a.subject_notes.insert("mzz1".into(), "Counts quickly.".into());
        rate(&mut a, "azz1", "ME");
        narrate(&mut a, "p2", "Citra wrote about energy.");
        narrate(&mut a, "pzz1", "Citra wrote about water.");
        second.students = vec![a];
        ensure_class_configs(&mut second);

        let out = apply(&mut second, &send(&first_teacher())).unwrap();
        assert_eq!((out.kept, out.removed), (vec![], vec![]));
        let v = student_view(&second.students[0], &second.settings);
        let mark = |name: &str| v.subjects.iter().find(|x| x.name == name).unwrap().result.code.clone();
        assert_eq!(mark("Language: Bahasa Indonesia").as_deref(), Some("EE"));
        assert_eq!(mark("Mathematics").as_deref(), Some("ME"));
        assert_eq!(v.subjects.iter().find(|x| x.name == "Mathematics").unwrap().indicator, "Counts quickly.");
        let rated = v.atl.iter().find(|x| x.name == "Research Skills").unwrap();
        assert_eq!((rated.atl_id.as_str(), rated.input.as_str()), ("amb3x9k2def", "ME"));
        let told: Vec<(&str, &str)> = v.projects.iter().map(|p| (p.theme.as_str(), p.narrative.as_str())).collect();
        assert_eq!(told, [("How the World Works", "Citra wrote about energy."), ("Sharing the Planet", "Citra wrote about water.")]);
        // id sekarang sama dengan guru pertama, jadi form Excel antarlaptop cocok
        let ids = |d: &AppData| d.settings.projects.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&second), ids(&first_teacher()));
    }

    #[test]
    fn scores_stay_linked_when_the_source_is_written_differently() {
        // "TB" tidak bisa ditebak sebagai "TATA BOGA", jadi sumber di laptop ini dipertahankan
        let mut first = first_teacher();
        first.settings.subjects.push(subject("mqq1", "Tata Boga", "TATA BOGA", ""));
        // "Science" di file memakai kolom lain, dan kolom IPA dipakai mapel lain: ikut file
        first.settings.subjects[0] = subject("mqq2", "Science", "BIOLOGI", "");
        first.settings.subjects.push(subject("mqq3", "Integrated Science", "IPA", ""));
        let mut second = AppData::default();
        second.settings.subjects[0].name = "Science".into();
        second.settings.subjects.push(subject("mzz1", "Tata Boga", "TB", ""));
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        score(&mut a, "TB", 90.0, 92.0);
        score(&mut a, "IPA", 98.0, 98.0);
        second.students = vec![a];
        apply(&mut second, &send(&first)).unwrap();
        let v = student_view(&second.students[0], &second.settings);
        let found: Vec<(&str, &str, Option<&str>)> =
            v.subjects.iter().map(|x| (x.name.as_str(), x.source_key.as_str(), x.result.code.as_deref())).collect();
        assert_eq!(
            found,
            [
                ("Science", "BIOLOGI", None),
                ("Language: Bahasa Indonesia", "B. INDO", None),
                ("Mathematics", "MAT", None),
                ("Tata Boga", "TB", Some("ME")),
                ("Integrated Science", "IPA", Some("EE")),
            ]
        );
    }

    #[test]
    fn items_in_use_are_kept_and_unused_ones_follow_the_file() {
        let mut second = AppData::default();
        let s = &mut second.settings;
        s.subjects.push(subject("mzz1", "Bahasa Jepang", "B. JEPANG", "Greets politely."));
        s.subjects.push(subject("mzz2", "Tata Boga", "TB", ""));
        s.atl.push(attribute("azz1", "Principled", ""));
        s.projects.push(project("pzz1", "Project 8", "Who We Are", "Families have histories."));
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        score(&mut a, "BJEPANG", 90.0, 92.0);
        score(&mut a, "BING", 90.0, 92.0);
        rate(&mut a, "caring", "ME");
        second.students = vec![a];
        let out = apply(&mut second, &send(&first_teacher())).unwrap();
        assert_eq!(out.kept, ["Mapel Bahasa Jepang", "ATL Caring", "Project 8 — Who We Are"]);
        assert_eq!(out.removed, ["Mapel Tata Boga", "ATL Principled"]);
        let names: Vec<&str> = second.settings.subjects.iter().map(|x| x.name.as_str()).collect();
        // "Language: English" hanya contoh bawaan; nilainya tetap tersimpan walaupun mapelnya tidak ada di file
        assert_eq!(names, ["Science (IPA)", "Language: Bahasa Indonesia", "Mathematics", "Bahasa Jepang"]);
        assert!(second.students[0].scores.contains_key("BING"));
        let v = student_view(&second.students[0], &second.settings);
        assert_eq!(v.atl.iter().find(|x| x.name == "Caring").unwrap().input, "ME");
        assert_eq!(v.subjects[3].result.code.as_deref(), Some("ME"));
    }

    #[test]
    fn narratives_never_move_to_another_project_with_the_same_number() {
        let mut second = AppData::default();
        second.settings.projects[0] = project("p1", "Project 1", "How We Express Ourselves", "Art tells stories.");
        second.settings.projects[1] = project("p2", "Project 2", "How We Organize Ourselves", "Rules help communities.");
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        narrate(&mut a, "p1", "Citra painted.");
        let mut b = student("8002", "Dodi", "VIII-1");
        narrate(&mut b, "p3", "Dodi planned."); // Project 3 belum diberi tema di laptop ini
        second.students = vec![a, b];
        let out = apply(&mut second, &send(&first_teacher())).unwrap();
        assert_eq!(out.kept, ["Project 1 — How We Express Ourselves"]);
        assert_eq!(out.removed, ["Project 2 — How We Organize Ourselves"]); // belum dipakai siswa: ikut file
        let told = |i: usize| {
            let v = student_view(&second.students[i], &second.settings);
            (v.projects[0].name.clone(), v.projects[0].theme.clone(), v.projects[0].narrative.clone())
        };
        assert_eq!(told(0), ("Project 1".into(), "How We Express Ourselves".into(), "Citra painted.".into()));
        assert_eq!(told(1), ("Project 3".into(), String::new(), "Dodi planned.".into()));
        let mut ids: Vec<&String> = second.settings.projects.iter().map(|p| &p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), second.settings.projects.len());
        assert_eq!(second.settings.projects[0].theme, "How the World Works");
    }

    #[test]
    fn the_sample_project_counts_as_content_only_when_used() {
        // belum dipakai: "Project 1" contoh diganti isi file
        let mut fresh = AppData::default();
        assert!(apply(&mut fresh, &send(&first_teacher())).unwrap().kept.is_empty());
        assert_eq!(fresh.settings.projects[0].theme, "How the World Works");
        // sudah dipakai siswa: tetap ada
        let mut used = AppData::default();
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        narrate(&mut a, "p1", "Citra studied the body.");
        used.students = vec![a];
        assert_eq!(apply(&mut used, &send(&first_teacher())).unwrap().kept, ["Project 1 — Who We Are"]);
        assert_eq!(student_view(&used.students[0], &used.settings).projects[0].theme, "Who We Are");
        // guru pertama belum menyentuh "Project 1": isi guru kedua tidak tertimpa contoh bawaan
        let mut typed = AppData::default();
        typed.settings.projects[0] = project("p1", "Project 1", "How We Express Ourselves", "Art tells stories.");
        let out = apply(&mut typed, &send(&AppData::default())).unwrap();
        assert_eq!(out.kept, ["Project 1 — How We Express Ourselves"]);
    }

    #[test]
    fn corrected_wording_is_still_the_same_item() {
        let mut first = first_teacher();
        let mut second = AppData::default();
        apply(&mut second, &send(&first)).unwrap();
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        rate(&mut a, "inquirer", "ME");
        rate(&mut a, "amb3x9k2def", "AE");
        narrate(&mut a, "p2", "Citra saved water.");
        second.students = vec![a];
        // guru pertama memperbaiki tulisannya, lalu membagikan lagi
        first.settings.atl[0].name = "Inquirers".into();
        first.settings.atl[1].name = "Finding Information".into();
        first.settings.projects[1].theme = "Sharing Our Planet".into();
        first.settings.projects[1].central_idea = "Water is shared by all the living things.".into();
        let out = apply(&mut second, &send(&first)).unwrap();
        assert_eq!((out.kept, out.removed), (vec![], vec![]));
        let v = student_view(&second.students[0], &second.settings);
        assert_eq!(v.atl.iter().map(|x| (x.name.as_str(), x.input.as_str())).collect::<Vec<_>>(), [("Inquirers", "ME"), ("Finding Information", "AE")]);
        assert_eq!(v.projects[0].theme, "Sharing Our Planet");
    }

    #[test]
    fn built_in_attributes_follow_a_rename_but_not_a_replacement() {
        let mut first = AppData::default();
        first.settings.atl[4].name = "Critical Thinking Skills".into(); // Thinking Skills
        first.settings.atl[5].name = "Keterampilan Sosial".into(); // diterjemahkan, indikator tetap
        first.settings.atl[1] = attribute("caring", "Principled", "Acts with honesty."); // baris Caring dipakai untuk yang lain
        let mut second = AppData::default();
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        for (id, grade) in [("thinking", "ME"), ("social", "AE"), ("caring", "EE")] {
            rate(&mut a, id, grade);
        }
        second.students = vec![a];
        let out = apply(&mut second, &send(&first)).unwrap();
        assert_eq!(out.kept, ["ATL Caring"]);
        let v = student_view(&second.students[0], &second.settings);
        let input = |name: &str| v.atl.iter().find(|x| x.name == name).unwrap().input.clone();
        assert_eq!((input("Critical Thinking Skills"), input("Keterampilan Sosial")), ("ME".into(), "AE".into()));
        assert_eq!((input("Principled"), input("Caring")), (String::new(), "EE".into()));
    }

    #[test]
    fn entries_of_deleted_items_do_not_come_back_under_something_else() {
        let mut second = AppData::default();
        second.settings.projects.clear();
        second.settings.atl.retain(|a| a.id != "inquirer");
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        narrate(&mut a, "p1", "Proyek lama.");
        rate(&mut a, "inquirer", "BE");
        second.students = vec![a];
        apply(&mut second, &send(&first_teacher())).unwrap();
        let v = student_view(&second.students[0], &second.settings);
        assert!(v.projects[0].missing_config && v.projects[0].narrative == "Proyek lama.");
        assert!(v.atl.iter().all(|x| x.input.is_empty()));
    }

    #[test]
    fn when_two_entries_meet_the_one_on_screen_wins() {
        // Form dari guru pertama diimpor dulu (indikatornya belum tampil), lalu guru kedua menulis indikatornya sendiri.
        for own_id in ["maa1", "mzz1"] {
            let mut second = AppData::default();
            second.settings.subjects.push(subject(own_id, "Matematika", "MAT", ""));
            let mut a = student("8001", "Citra Dewi", "VIII-1");
            a.subject_notes.insert("mmb3x9k2abc".into(), "Dari form.".into());
            a.subject_notes.insert(own_id.into(), "Ditulis di laptop ini.".into());
            second.students = vec![a];
            apply(&mut second, &send(&first_teacher())).unwrap();
            let notes: Vec<(&str, &str)> = second.students[0].subject_notes.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            assert_eq!(notes, [("mmb3x9k2abc", "Ditulis di laptop ini.")], "{own_id}");
        }
    }

    #[test]
    fn empty_fields_in_the_file_do_not_erase_typed_text() {
        let mut first = first_teacher();
        first.settings.principal_name.clear();
        first.settings.principal_signature.clear();
        first.settings.university_logo.clear();
        first.settings.place_date.clear();
        first.settings.report_subtitle.clear();
        first.settings.subjects[2].indicator.clear();
        first.settings.subjects[0].indicator.clear();
        first.settings.atl[0].levels.clear();
        let mut second = AppData::default();
        let s = &mut second.settings;
        s.principal_name = "Dra. Luh Sari".into();
        s.principal_signature = PNG2.into();
        s.university_logo = PNG.into();
        s.place_date = "Singaraja, 1 Mei 2027".into();
        s.subjects.push(subject("mzz1", "Matematika", "MAT", "Counts quickly."));
        s.atl[0].levels.insert("ME".into(), "Often asks.".into());
        s.projects[2].facilitators = "Pak Gede".into();
        s.narrative_bank.push(Phrase { id: "kzz1".into(), category: "ME".into(), text: "{name} helped others.".into() });
        assert_eq!(apply(&mut second, &send(&first)).unwrap().changes, vec![]);
        let s = &second.settings;
        assert_eq!((s.principal_name.as_str(), s.principal_signature.as_str(), s.university_logo.as_str()), ("Dra. Luh Sari", PNG2, PNG));
        assert_eq!((s.place_date.as_str(), s.report_subtitle.as_str()), ("Singaraja, 1 Mei 2027", ""), "sub-judul bawaan bukan ketikan guru");
        assert_eq!(s.subjects[2].indicator, "Counts quickly.");
        assert_eq!(s.subjects[0].indicator, "", "contoh bawaan bukan ketikan guru");
        assert_eq!(s.atl[0].levels["ME"], "Often asks.");
        assert_eq!(s.projects[2].facilitators, "Pak Gede");
        assert_eq!(s.narrative_bank.len(), 5, "kalimat bawaan yang dihapus guru pertama tidak kembali");
        assert!(s.narrative_bank.iter().any(|p| p.text == "{name} helped others."));
    }

    #[test]
    fn a_signature_is_never_printed_under_someone_elses_name() {
        let given = |name: &str, sign: &str, file_name: &str, file_sign: &str| {
            let (mut n, mut s) = (name.to_string(), sign.to_string());
            adopt_person(&mut n, &mut s, file_name, file_sign);
            (n, s)
        };
        assert_eq!(given("Luh Sari, S.Pd.", PNG, "Drs. Nyoman Suarta", ""), ("Drs. Nyoman Suarta".into(), String::new()));
        assert_eq!(given("Luh Sari, S.Pd.", PNG, "Dra. Luh Sari, M.Pd.", ""), ("Dra. Luh Sari, M.Pd.".into(), PNG.into()));
        assert_eq!(given("Luh Sari", PNG, "Luh Sari", PNG2), ("Luh Sari".into(), PNG2.into()));
        assert_eq!(given("Luh Sari", PNG, "", PNG2), ("Luh Sari".into(), PNG.into()));
        assert_eq!(given("", "", "", PNG2), (String::new(), PNG2.into()));
    }

    #[test]
    fn replaced_text_is_reported_unless_it_was_never_touched() {
        let mut first = first_teacher();
        first.settings.projects[1].lines_of_inquiry = "Dari file.".into();
        let mut second = AppData::default();
        second.settings.school_name = "SD Laboratorium Undiksha Singaraja".into(); // diisi aplikasi saat jenjang dibuka
        second.settings.place_date = "Singaraja, 1 Mei 2027".into();
        second.settings.paper_size = "Letter".into();
        second.settings.homeroom_on_left = true;
        second.settings.grading.weight_ph = 30.0;
        second.settings.subjects[0].indicator = "Ketikan guru kedua.".into();
        second.settings.subjects[1].name = "LANGUAGE: BAHASA INDONESIA".into(); // hanya beda huruf besar
        second.settings.atl[0].levels.insert("EE".into(), "Ketikan guru kedua.".into());
        second.settings.atl[1].indicator = "Tidak ada di file.".into();
        second.settings.projects[0].facilitators = "Pak Gede".into(); // di file kosong: ketikannya tetap
        second.settings.projects[1] = project("p2", "Project 2", "Sharing the Planet", "Water is shared by all living things.");
        second.settings.projects[1].lines_of_inquiry = "Ketikan guru kedua.".into();
        second.students = vec![student("7001", "Adi", "IX-1")];
        second.settings.classes = vec![homeroom("IX-1", "Ni Kadek Rai, S.Pd.", PNG2)];
        let out = apply(&mut second, &send(&first)).unwrap();
        let change = |label: &str, from: &str, to: &str| Change { label: label.into(), from: from.into(), to: to.into() };
        assert_eq!(
            out.changes,
            [
                change("Tempat & tanggal", "Singaraja, 1 Mei 2027", "Singaraja, 18 Juni 2027"),
                change("Ukuran kertas", "Letter", "F4"),
                change("Posisi tanda tangan", "wali kelas di kiri", "kepala sekolah di kiri"),
                change("Wali kelas IX-1", "Ni Kadek Rai, S.Pd.", "Ni Ketut Ayu, S.Pd."),
                change("Rumus nilai akhir", "PH 30% + PTS 50%", "PH 60% + PTS 40%"),
            ]
        );
        assert_eq!(out.replaced, ["Mapel Science (IPA)", "ATL Inquirer", "Project 2 — Sharing the Planet"]);
        assert_eq!(out.removed, ["ATL Caring"]);
        assert_eq!(second.settings.classes, vec![homeroom("IX-1", "Ni Ketut Ayu, S.Pd.", PNG)]);
        // dipakai sekali lagi: tidak ada yang berubah
        let before = json(&second);
        let again = apply(&mut second, &send(&first)).unwrap();
        assert_eq!((again.changes, again.replaced, again.kept, again.removed), (vec![], vec![], vec![], vec![]));
        assert_eq!(json(&second), before);
    }

    #[test]
    fn second_score_and_effective_days_follow_the_scores_already_here() {
        let mut first = first_teacher();
        first.settings.effective_days = 110;
        let with_sas = |attendance: &str| {
            let mut d = AppData::default();
            d.settings.grading.second_label = "SAS".into();
            d.settings.effective_days = 95;
            let mut a = student("8001", "Citra Dewi", "VIII-1");
            a.scores.insert("IPA".into(), ScoreEntry { ph: Some(90.0), sas: Some(92.0), ..Default::default() });
            a.attendance = attendance.into();
            d.students = vec![a];
            d
        };
        let mut second = with_sas("98% (Present)");
        let out = apply(&mut second, &send(&first)).unwrap();
        assert_eq!((out.second_kept.as_deref(), second.settings.grading.second()), (Some("SAS"), "SAS"));
        assert_eq!(second.settings.grading.weight_ph, 60.0);
        assert_eq!(second.settings.effective_days, 95);
        assert!(student_view(&second.students[0], &second.settings).subjects[0].result.code.is_some());
        // belum ada nilai SAS maupun kehadiran: ikut file
        let mut empty = with_sas("");
        empty.students[0].scores.clear();
        let out = apply(&mut empty, &send(&first)).unwrap();
        assert_eq!((out.second_kept, empty.settings.grading.second(), empty.settings.effective_days), (None, "PTS", 110));
    }

    #[test]
    fn preview_counts_what_really_happens_and_changes_nothing() {
        let mut first = first_teacher();
        first.settings.grading.bands = vec![
            Band { code: "EE".into(), label: "Exceeding".into(), min: 85.0, max: 100.0 },
            Band { code: "ME".into(), label: "Meeting".into(), min: 70.0, max: 84.0 },
        ];
        let mut second = AppData::default();
        second.settings.subjects.truncate(1);
        second.settings.atl.truncate(1);
        let mut a = student("8001", "Citra Dewi", "VIII-1");
        score(&mut a, "IPA", 90.0, 92.0); // ME → EE
        rate(&mut a, "inquirer", "ME");
        narrate(&mut a, "p1", "Citra studied the body.");
        a.attendance = "98%".into();
        second.students = vec![a, student("8002", "Dodi", "VIII-1")];
        let before = json(&second);
        let p = preview(&second, &send(&first)).unwrap();
        assert_eq!(json(&second), before);
        assert_eq!((p.students, p.marks_changed, p.ready_before, p.ready_after), (2, 1, 1, 0));
        assert_eq!(p.projects, ["Project 1 — How the World Works", "Project 2 — Sharing the Planet"]);
        assert_eq!((p.homerooms, p.signatures), (vec!["IX-1".to_string(), "IX-2".into()], 2));
        assert_eq!((p.formula.as_str(), p.ranges.as_str()), ("PH 60% + PTS 40%", "EE 85–100, ME 70–84"));
        let v = json(&preview(&second, &send(&first)).unwrap());
        assert!(v["kept"].is_array() && v.get("subject_ids").is_none());
    }

    #[test]
    fn a_full_backup_works_as_a_source_without_its_students() {
        let mut first = first_teacher();
        first.meta.level = "SD".into();
        let shared = parse(serde_json::to_string_pretty(&first).unwrap().as_bytes()).unwrap();
        assert!(shared.from_backup && shared.level == "SD");
        let mut second = AppData::default();
        apply(&mut second, &shared).unwrap();
        assert_eq!(second.settings.subjects, first.settings.subjects);
        assert!(second.students.is_empty());
    }

    #[test]
    fn other_files_are_refused_with_a_clear_message() {
        for text in ["{}", "[1]", "PK\u{3}\u{4}", "{\"settings\":{}}", "{\"students\":[]}"] {
            assert_eq!(parse(text.as_bytes()).unwrap_err(), NOT_SETTINGS, "{text}");
        }
        let text = export(&first_teacher(), "SMP", true).unwrap();
        // kiriman yang terputus di tengah, atau file kosong
        for cut in [0, 60, text.len() / 2, text.len() - 1] {
            assert_eq!(parse(&text.as_bytes()[..cut]).unwrap_err(), DAMAGED, "{cut}");
        }
        let newer = text.replacen("\"version\":1", "\"version\":2", 1).replacen(env!("CARGO_PKG_VERSION"), "9.9.9", 1);
        assert!(parse(newer.as_bytes()).unwrap_err().contains("9.9.9"));
        let broken = text.replacen("\"paper_size\":\"F4\"", "\"paper_size\":5", 1);
        let mut second = first_teacher();
        let before = json(&second);
        assert!(apply(&mut second, &parse(broken.as_bytes()).unwrap()).unwrap_err().contains("rusak"));
        let no_bands = text.replacen("\"weight_ph\":60.0,\"weight_pts\":40.0", "\"weight_ph\":0.0,\"weight_pts\":0.0", 1);
        assert!(apply(&mut second, &parse(no_bands.as_bytes()).unwrap()).is_err());
        assert_eq!(json(&second), before, "file yang ditolak tidak mengubah apa pun");
    }

    #[test]
    fn a_settings_file_is_not_a_backup() {
        let dir = std::env::temp_dir().join(format!("eraport-sharing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file_name("SMP"));
        std::fs::write(&path, format!("\u{feff}{}", export(&first_teacher(), "SMP", true).unwrap())).unwrap();
        assert!(crate::store::read_data_file(&path).unwrap_err().contains("Terima dari guru lain"));
        assert_eq!(read_file(&path).unwrap().level, "SMP");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fields_unknown_to_an_older_sender_keep_the_local_value() {
        let mut v: Value = serde_json::from_str(&export(&first_teacher(), "SMP", true).unwrap()).unwrap();
        let settings = v["settings"].as_object_mut().unwrap();
        settings.remove("paper_size");
        settings["grading"].as_object_mut().unwrap().remove("round_final");
        settings.insert("isian_masa_depan".into(), Value::Bool(true));
        let mut second = AppData::default();
        second.settings.paper_size = "Letter".into();
        second.settings.grading.round_final = false;
        apply(&mut second, &parse(v.to_string().as_bytes()).unwrap()).unwrap();
        assert_eq!(second.settings.paper_size, "Letter");
        assert!(!second.settings.grading.round_final && second.settings.grading.weight_ph == 60.0);
    }

    #[test]
    fn images_from_the_internet_are_ignored() {
        let mut first = first_teacher();
        first.settings.logo = "https://contoh.invalid/logo.png".into();
        first.settings.university_logo = "none".into();
        first.settings.classes[0].homeroom_signature = "file:///C:/ttd.png".into();
        let mut second = AppData::default();
        apply(&mut second, &send(&first)).unwrap();
        assert_eq!(second.settings.logo, crate::model::default_school_logo());
        assert_eq!(second.settings.university_logo, "none");
        assert!(second.homerooms[0].homeroom_signature.is_empty());
    }
}
