//! Impor dari Excel (.xls / .xlsx / .ods).
//!
//! Dua jenis sheet dikenali otomatis:
//! - **Data siswa** (ekspor Dapodik): ada kolom "Nama" + "NIPD"/"NIS"/"NISN".
//! - **Rekap nilai**: ada kolom "NAMA SISWA", baris judul mapel, dan di
//!   bawahnya baris "PH" / "PTS" (seperti sheet "Data Nilai Kls 7 8,9").
//!
//! Baris pemisah kelas (mis. sel "IX-1" di kolom pertama) dipakai untuk
//! mengetahui kelas setiap siswa.

use crate::model::{
    canonical_key, class_sort_key, format_attendance_ratio, format_attendance_sia, AppData, ClassConfig, Student,
};
use crate::names::{match_names, normalize_name, same_person, MatchKind};
use calamine::{open_workbook_auto, Data, Reader};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub(crate) type Grid = Vec<Vec<Data>>;

static EMPTY: Data = Data::Empty;

pub(crate) fn cell(grid: &Grid, r: usize, c: usize) -> &Data {
    grid.get(r).and_then(|row| row.get(c)).unwrap_or(&EMPTY)
}

/// Isi sel sebagai teks. Angka bulat ditulis tanpa ".0" (4635.0 → "4635").
pub(crate) fn cell_text(d: &Data) -> String {
    match d {
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) if (f - f.round()).abs() < 1e-9 => format!("{}", f.round() as i64),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        _ => String::new(),
    }
}

fn cell_number(d: &Data) -> Option<f64> {
    match d {
        Data::Float(f) if f.is_finite() => Some(*f),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => crate::grading::parse_number(s),
        _ => None,
    }
}

/// Teks header untuk dibandingkan: huruf besar, tanpa tanda baca.
pub(crate) fn header(d: &Data) -> String {
    normalize_name(&cell_text(d))
}

fn open(path: &Path) -> Result<calamine::Sheets<std::io::BufReader<std::fs::File>>, String> {
    open_workbook_auto(path).map_err(|e| format!("File tidak bisa dibuka: {e}"))
}

pub(crate) fn read_grid(path: &Path, sheet: &str) -> Result<Grid, String> {
    sheet_grid(&mut open(path)?, sheet)
}

fn sheet_grid<RS: std::io::Read + std::io::Seek>(
    wb: &mut calamine::Sheets<RS>,
    sheet: &str,
) -> Result<Grid, String> {
    let range = wb
        .worksheet_range(sheet)
        .map_err(|e| format!("Sheet \"{sheet}\" tidak bisa dibaca: {e}"))?;
    // Susun ulang dengan posisi absolut supaya kolom A selalu indeks 0.
    let (r0, c0) = range.start().unwrap_or((0, 0));
    let (r0, c0) = (r0 as usize, c0 as usize);
    let mut grid: Grid = vec![Vec::new(); r0];
    for row in range.rows() {
        let mut v = vec![Data::Empty; c0];
        v.extend(row.iter().cloned());
        grid.push(v);
    }
    Ok(grid)
}

/// "Kelas IX-1" / "ix - 1" → "IX-1".
pub fn normalize_class(s: &str) -> String {
    let mut t = s.trim().to_uppercase();
    if let Some(rest) = t.strip_prefix("KELAS") {
        t = rest.trim().to_string();
    }
    t.split_whitespace().collect::<Vec<_>>().join("").replace("--", "-")
}

/// Apakah teks ini nama kelas seperti "IX-1", "VIII-3", "9-2"?
pub fn looks_like_class(s: &str) -> bool {
    let n = normalize_class(s);
    let Some((a, b)) = n.split_once('-') else {
        return false;
    };
    let grade_ok = !a.is_empty()
        && (a.chars().all(|c| matches!(c, 'I' | 'V' | 'X')) || a.chars().all(|c| c.is_ascii_digit()));
    let part_ok = !b.is_empty() && b.len() <= 3 && b.chars().all(|c| c.is_ascii_alphanumeric());
    grade_ok && part_ok && n.len() <= 10
}

// ---------------------------------------------------------------- scan

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    Students,
    Scores,
    Attendance,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClassCount {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SheetScan {
    pub name: String,
    pub kind: SheetKind,
    pub classes: Vec<ClassCount>,
    /// Untuk sheet nilai: judul mapel yang ditemukan.
    pub subjects: Vec<String>,
    /// Untuk sheet nilai: nama nilai kedua di file (PTS/STS/SAS/PAS; "" = ikut Pengaturan).
    pub second_kinds: Vec<String>,
    /// Untuk sheet nilai: judul kolom → mapel di rapor, dan mapel di rapor yang kolomnya tidak ada.
    /// Diisi pemanggil yang punya Pengaturan (`subjects::links`).
    pub links: Vec<crate::subjects::SubjectLink>,
    pub missing: Vec<String>,
}

pub(crate) fn count_classes(classes: impl Iterator<Item = String>) -> Vec<ClassCount> {
    let mut map: BTreeMap<(u32, u32, String), usize> = BTreeMap::new();
    for c in classes {
        *map.entry(class_sort_key(&c)).or_default() += 1;
    }
    map.into_iter()
        .map(|((_, _, name), count)| ClassCount { name, count })
        .collect()
}

/// Baca semua sheet dan tebak jenisnya.
pub fn scan_workbook(path: &Path) -> Result<Vec<SheetScan>, String> {
    let mut wb = open(path)?;
    let mut out = Vec::new();
    for name in wb.sheet_names() {
        let grid = sheet_grid(&mut wb, &name)?;
        if let Ok(sheet) = parse_scores(&grid) {
            out.push(SheetScan {
                name,
                kind: SheetKind::Scores,
                classes: count_classes(sheet.rows.into_iter().map(|r| r.class_name)),
                subjects: sheet.subjects,
                second_kinds: sheet.second_kinds,
                links: vec![],
                missing: vec![],
            });
        } else if let Ok(sheet) = parse_attendance(&grid, &name) {
            out.push(SheetScan {
                name,
                kind: SheetKind::Attendance,
                classes: count_classes(sheet.rows.into_iter().map(|r| r.class_name)),
                subjects: sheet.columns,
                second_kinds: vec![],
                links: vec![],
                missing: vec![],
            });
        } else if let Ok(rows) = parse_students(&grid) {
            out.push(SheetScan {
                name,
                kind: SheetKind::Students,
                classes: count_classes(rows.into_iter().map(|r| r.class_name)),
                subjects: vec![],
                second_kinds: vec![],
                links: vec![],
                missing: vec![],
            });
        } else {
            out.push(SheetScan {
                name,
                kind: SheetKind::Unknown,
                classes: vec![],
                subjects: vec![],
                second_kinds: vec![],
                links: vec![],
                missing: vec![],
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- data siswa

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StudentRow {
    pub name: String,
    pub nis: String,
    pub nisn: String,
    pub gender: String,
    pub religion: String,
    pub class_name: String,
    /// Isi kolom Rombel kalau BERBEDA dengan judul kelas di file (judul kelas yang dipakai).
    pub rombel_conflict: Option<String>,
    /// Urutan baris di file (1, 2, 3, …): urutan tampil siswa di aplikasi mengikuti ini.
    pub order: u32,
}

struct StudentCols {
    name: usize,
    nis: Option<usize>,
    nisn: Option<usize>,
    gender: Option<usize>,
    religion: Option<usize>,
    class: Option<usize>,
}

fn find_student_header(grid: &Grid) -> Option<(usize, StudentCols)> {
    for (r, row) in grid.iter().enumerate().take(25) {
        let find = |names: &[&str]| (0..row.len()).find(|&c| names.contains(&header(&row[c]).as_str()));
        let Some(name) = find(&["NAMA", "NAMA SISWA", "NAMA PESERTA DIDIK", "NAMA LENGKAP"]) else {
            continue;
        };
        let nis = find(&["NIPD", "NIS", "NOMOR INDUK", "NOMOR INDUK SISWA"]);
        let nisn = find(&["NISN"]);
        if nis.is_none() && nisn.is_none() {
            continue;
        }
        let cols = StudentCols {
            name,
            nis,
            nisn,
            religion: find(&["AGAMA", "RELIGION", "AGAMA KEPERCAYAAN"]),
            gender: find(&["JK", "L P", "JENIS KELAMIN"]),
            class: find(&["ROMBEL SAAT INI", "ROMBEL", "KELAS"]),
        };
        return Some((r, cols));
    }
    None
}

/// NISN selalu 10 digit; kalau tersimpan sebagai angka, nol di depan hilang.
pub(crate) fn format_nisn(d: &Data) -> String {
    match d {
        Data::Float(_) | Data::Int(_) => {
            let t = cell_text(d);
            if t.chars().all(|c| c.is_ascii_digit()) && t.len() < 10 {
                format!("{t:0>10}")
            } else {
                t
            }
        }
        _ => cell_text(d),
    }
}

pub fn parse_students(grid: &Grid) -> Result<Vec<StudentRow>, String> {
    let (hr, cols) = find_student_header(grid).ok_or("Kolom Nama dan NIS/NISN tidak ditemukan")?;
    let mut section: Option<String> = None;
    let mut out = Vec::new();
    for r in hr + 1..grid.len() {
        let first = cell_text(cell(grid, r, 0));
        let name = cell_text(cell(grid, r, cols.name));
        if name.is_empty() {
            if looks_like_class(&first) {
                section = Some(normalize_class(&first));
            }
            continue;
        }
        let nis = cols.nis.map(|c| cell_text(cell(grid, r, c))).unwrap_or_default();
        let nisn = cols.nisn.map(|c| format_nisn(cell(grid, r, c))).unwrap_or_default();
        if nis.is_empty() && nisn.is_empty() && cell_number(cell(grid, r, 0)).is_none() {
            continue; // bukan baris siswa (mis. sub-judul)
        }
        // Judul kelas di file (baris "IX-1") didahulukan karena itu yang dipakai
        // sekolah di rekap nilai; kolom Rombel Dapodik kadang belum diperbarui.
        let class_from_col = cols
            .class
            .map(|c| crate::student_flex::tidy_class(&cell_text(cell(grid, r, c))))
            .filter(|c| !c.is_empty());
        let class_name = section.clone().or_else(|| class_from_col.clone()).unwrap_or_default();
        let rombel_conflict = class_from_col.filter(|c| *c != class_name);
        let gender = cols
            .gender
            .map(|c| cell_text(cell(grid, r, c)).to_uppercase())
            .unwrap_or_default();
        let order = out.len() as u32 + 1;
        out.push(StudentRow {
            name,
            nis,
            nisn,
            gender,
            religion: cols.religion.map(|c| crate::model::normalize_religion(&cell_text(cell(grid, r, c)))).unwrap_or_default(),
            class_name,
            rombel_conflict,
            order,
        });
    }
    if out.is_empty() {
        return Err("Tidak ada baris siswa".into());
    }
    Ok(out)
}

pub fn read_students(path: &Path, sheet: &str) -> Result<Vec<StudentRow>, String> {
    parse_students(&read_grid(path, sheet)?)
}

// ---------------------------------------------------------------- nilai

/// Judul kolom nilai kedua → nama baku. Tengah semester: PTS / STS; akhir semester: SAS / PAS.
/// Urutan penting untuk pencarian di judul panjang: frasa panjang dulu.
pub(crate) const SECOND_WORDS: [(&str, &str); 16] = [
    ("SUMATIF TENGAH SEMESTER", "STS"),
    ("PENILAIAN TENGAH SEMESTER", "PTS"),
    ("SUMATIF AKHIR SEMESTER", "SAS"),
    ("PENILAIAN AKHIR SEMESTER", "PAS"),
    ("TENGAH SEMESTER", "PTS"),
    ("AKHIR SEMESTER", "SAS"),
    ("MIDTERM", "PTS"),
    ("PSTS", "STS"),
    ("PSAS", "SAS"),
    ("PTS", "PTS"),
    ("STS", "STS"),
    ("UTS", "PTS"),
    ("SAS", "SAS"),
    ("PAS", "PAS"),
    ("UAS", "PAS"),
    ("MID", "PTS"),
];

/// Nama baku nilai kedua untuk judul kolom yang persis, mis. "PSTS" → "STS".
/// "PTS / SAS" (template baku) → "" = ikut nilai kedua di Pengaturan.
pub(crate) fn second_kind(h: &str) -> Option<&'static str> {
    if h == "PTS SAS" {
        return Some("");
    }
    SECOND_WORDS.iter().find(|(w, _)| *w == h).map(|(_, k)| *k)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Component {
    Ph,
    /// Nilai kedua dengan nama bakunya (PTS/STS/SAS/PAS); "" = ikut Pengaturan.
    Second(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubjectScore {
    pub label: String,
    pub ph: Option<f64>,
    /// Nilai kedua per nama yang ada di file, mis. [("PTS", Some(88.0)), ("PAS", Some(90.0))].
    pub second: Vec<(&'static str, Option<f64>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScoreRow {
    pub class_name: String,
    pub name: String,
    pub scores: Vec<SubjectScore>,
}

#[derive(Debug, Clone)]
pub struct ScoreSheet {
    pub subjects: Vec<String>,
    pub rows: Vec<ScoreRow>,
    /// Nama nilai kedua yang ada di file (PTS/STS/SAS/PAS, "" = ikut Pengaturan), urut kemunculan.
    pub second_kinds: Vec<String>,
}

struct ScoreCol {
    col: usize,
    subject: String,
    comp: Component,
}

fn is_summary_column(h: &str) -> bool {
    matches!(
        normalize_name(h).as_str(),
        "RATA RATA" | "RATA2" | "JUMLAH" | "TOTAL" | "RANKING" | "PERINGKAT" | "KET" | "KETERANGAN"
    )
}

fn find_score_header(grid: &Grid) -> Option<(usize, usize, Vec<ScoreCol>)> {
    for r in 0..grid.len().min(25).saturating_sub(1) {
        let row = &grid[r];
        let Some(name_col) = (0..row.len())
            .find(|&c| matches!(header(&row[c]).as_str(), "NAMA SISWA" | "NAMA" | "NAMA PESERTA DIDIK"))
        else {
            continue;
        };
        let width = row.len().max(grid[r + 1].len());
        let mut current: Option<String> = None;
        let mut seen: Vec<String> = Vec::new(); // judul bawah di bawah judul mapel yang sekarang
        let mut cols = Vec::new();
        for c in name_col + 1..width {
            let h = cell_text(cell(grid, r, c));
            if !h.is_empty() {
                current = crate::subjects::names_something(&h).then(|| h.to_uppercase());
                seen.clear();
            }
            let sub = header(cell(grid, r + 1, c));
            let comp = match sub.as_str() {
                "PH" | "NH" | "HARIAN" | "NILAI HARIAN" => Some(Component::Ph),
                other => second_kind(other).map(Component::Second),
            };
            if comp.is_some() {
                if crate::subjects::starts_over(&seen, &sub) {
                    current = None;
                    seen.clear();
                }
                seen.push(sub);
            }
            if let (Some(subject), Some(comp)) = (&current, comp) {
                if !is_summary_column(subject) {
                    cols.push(ScoreCol {
                        col: c,
                        subject: subject.clone(),
                        comp,
                    });
                }
            }
        }
        if !cols.is_empty() {
            return Some((r, name_col, cols));
        }
    }
    None
}

pub fn parse_scores(grid: &Grid) -> Result<ScoreSheet, String> {
    let (hr, name_col, cols) = find_score_header(grid)
        .ok_or("Format nilai tidak dikenali (perlu kolom NAMA SISWA dan baris PH/PTS/SAS)")?;
    let mut subjects: Vec<String> = Vec::new();
    let mut second_kinds: Vec<String> = Vec::new();
    for sc in &cols {
        if !subjects.contains(&sc.subject) {
            subjects.push(sc.subject.clone());
        }
        if let Component::Second(k) = sc.comp {
            if !second_kinds.iter().any(|x| x == k) {
                second_kinds.push(k.to_string());
            }
        }
    }
    let mut section: Option<String> = None;
    let mut rows = Vec::new();
    for r in hr + 2..grid.len() {
        let first = cell_text(cell(grid, r, 0));
        let name = cell_text(cell(grid, r, name_col));
        if name.is_empty() {
            if looks_like_class(&first) {
                section = Some(normalize_class(&first));
            }
            continue;
        }
        if cell_number(cell(grid, r, 0)).is_none() && name_col > 0 {
            continue; // baris tanpa nomor urut: bukan siswa
        }
        let mut scores: Vec<SubjectScore> = subjects
            .iter()
            .map(|s| SubjectScore {
                label: s.clone(),
                ph: None,
                second: Vec::new(),
            })
            .collect();
        for sc in &cols {
            let v = cell_number(cell(grid, r, sc.col));
            let slot = scores.iter_mut().find(|s| s.label == sc.subject).expect("subject ada");
            match sc.comp {
                Component::Ph => slot.ph = v.or(slot.ph),
                Component::Second(k) => slot.second.push((k, v)),
            }
        }
        rows.push(ScoreRow {
            class_name: section.clone().unwrap_or_default(),
            name,
            scores,
        });
    }
    if rows.is_empty() {
        return Err("Tidak ada baris nilai siswa".into());
    }
    Ok(ScoreSheet { subjects, rows, second_kinds })
}

pub fn read_scores(path: &Path, sheet: &str) -> Result<ScoreSheet, String> {
    parse_scores(&read_grid(path, sheet)?)
}

// ---------------------------------------------------------------- gabung ke data

#[derive(Debug, Clone, Serialize, Default)]
pub struct StudentImportReport {
    pub added: usize,
    pub updated: usize,
    pub classes: Vec<String>,
    /// Siswa yang kolom Rombel-nya berbeda dengan judul kelas di file.
    pub rombel_conflicts: Vec<String>,
}

fn wanted_set(classes: &[String]) -> HashSet<String> {
    classes.iter().map(|c| normalize_class(c)).collect()
}

/// Setiap kelas yang punya siswa punya baris wali kelas di Pengaturan.
pub fn ensure_class_configs(data: &mut AppData) {
    let mut names: Vec<String> = data.students.iter().map(|s| s.class_name.clone()).collect();
    names.sort_by_key(|c| class_sort_key(c));
    names.dedup();
    for n in names {
        if !n.is_empty() && !data.settings.classes.iter().any(|c| c.name == n) {
            data.settings.classes.push(ClassConfig {
                name: n,
                homeroom_teacher: String::new(),
                ..Default::default()
            });
        }
    }
    // wali kelas yang sudah diterima dari guru lain dan menunggu kelasnya ada
    let classes = &mut data.settings.classes;
    data.homerooms.retain(|h| {
        let Some(c) = classes.iter_mut().find(|c| c.name == h.name) else { return true };
        if c.homeroom_teacher.trim().is_empty() {
            c.homeroom_teacher = h.homeroom_teacher.clone();
        }
        // namanya bisa sudah terisi dari form guru lain, yang tidak membawa gambar tanda tangan
        if c.homeroom_signature.is_empty() && same_person(&c.homeroom_teacher, &h.homeroom_teacher) {
            c.homeroom_signature = h.homeroom_signature.clone();
        }
        false
    });
    data.settings.classes.sort_by_key(|c| class_sort_key(&c.name));
}

pub fn new_student_id(data: &AppData, preferred: &str) -> String {
    let taken = |id: &str| data.students.iter().any(|s| s.id == id);
    if !preferred.is_empty() && !taken(preferred) {
        return preferred.to_string();
    }
    (1..)
        .map(|i| format!("siswa-{i}"))
        .find(|id| !taken(id))
        .expect("selalu ada id kosong")
}

/// Tambah/perbarui siswa. Nilai & isian rapor siswa yang sudah ada TIDAK diubah.
pub fn apply_students(data: &mut AppData, rows: Vec<StudentRow>, classes: &[String]) -> StudentImportReport {
    let wanted = wanted_set(classes);
    let mut report = StudentImportReport::default();
    let mut seen_classes: Vec<String> = Vec::new();
    let known = crate::student_flex::known_classes(data);
    for mut row in rows.into_iter().filter(|r| wanted.contains(&r.class_name)) {
        row.class_name = crate::student_flex::resolve_class(&known, &row.class_name);
        // spasi ganda / di ujung dari Excel dirapikan ("Made  Dewi " → "Made Dewi")
        row.name = row.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let norm = normalize_name(&row.name);
        // NISN unik secara nasional. NIS (nomor induk) hanya unik di dalam satu sekolah: SD, SMP,
        // dan SMA punya penomoran sendiri, jadi NIS saja tidak cukup — harus sekelas atau senama,
        // supaya siswa SD tidak menimpa siswa SMP yang kebetulan bernomor induk sama.
        let existing = data
            .students
            .iter()
            .position(|s| !row.nisn.is_empty() && s.nisn == row.nisn)
            .or_else(|| {
                data.students.iter().position(|s| {
                    !row.nis.is_empty()
                        && s.nis == row.nis
                        && (s.class_name == row.class_name || normalize_name(&s.name) == norm)
                })
            })
            .or_else(|| {
                data.students
                    .iter()
                    .position(|s| s.class_name == row.class_name && normalize_name(&s.name) == norm)
            });
        if !seen_classes.contains(&row.class_name) {
            seen_classes.push(row.class_name.clone());
        }
        if let Some(rombel) = &row.rombel_conflict {
            report
                .rombel_conflicts
                .push(format!("{} — dipakai {}, di kolom Rombel tertulis {rombel}", row.name, row.class_name));
        }
        match existing {
            Some(i) => {
                let s = &mut data.students[i];
                s.name = row.name;
                if !row.nis.is_empty() {
                    s.nis = row.nis;
                }
                if !row.nisn.is_empty() {
                    s.nisn = row.nisn;
                }
                if !row.religion.is_empty() {
                    s.religion = row.religion;
                }
                if !row.gender.is_empty() {
                    s.gender = row.gender;
                }
                s.class_name = row.class_name;
                s.order = Some(row.order);
                report.updated += 1;
            }
            None => {
                let id = new_student_id(data, &row.nis);
                data.students.push(Student {
                    id,
                    order: Some(row.order),
                    nis: row.nis,
                    nisn: row.nisn,
                    name: row.name,
                    gender: row.gender,
                    religion: row.religion,
                    class_name: row.class_name,
                    ..Default::default()
                });
                report.added += 1;
            }
        }
    }
    ensure_class_configs(data);
    seen_classes.sort_by_key(|c| class_sort_key(c));
    report.classes = seen_classes;
    report
}

#[derive(Debug, Clone, Serialize)]
pub struct ApproxMatch {
    pub class_name: String,
    pub from_name: String,
    pub to_name: String,
    pub kind: MatchKind,
}

#[derive(Debug, Clone, Serialize)]
pub struct Unmatched {
    pub class_name: String,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScoreImportReport {
    pub matched: usize,
    pub approximate: Vec<ApproxMatch>,
    pub unmatched: Vec<Unmatched>,
    pub values_set: usize,
    pub invalid_values: usize,
    pub subjects: Vec<String>,
    /// Nilai kedua yang diimpor (PTS/STS/SAS/PAS), kalau file punya kolom nilai kedua.
    pub second_label: Option<String>,
    /// Nilai kedua di Pengaturan sebelum impor, kalau berganti karena impor ini.
    pub second_previous: Option<String>,
}

/// Masukkan nilai ke siswa yang cocok. Sel kosong di file TIDAK menghapus nilai lama.
///
/// Nilai kedua mengikuti file: dipakai nama nilai kedua yang dipilih guru (`second`), atau
/// satu-satunya yang ada di file; hanya kolom itu yang diimpor, dan "Nilai kedua" di
/// Pengaturan ikut berganti ke nama itu (mis. PAS → PTS kalau file berisi PTS).
pub fn apply_scores(data: &mut AppData, sheet: ScoreSheet, classes: &[String], second: Option<&str>) -> ScoreImportReport {
    let wanted = wanted_set(classes);
    let current = data.settings.grading.second().to_string();
    let used = crate::model::choose_second(&sheet.second_kinds, second, &current);
    let mut report = ScoreImportReport {
        subjects: sheet.subjects.clone(),
        second_label: used.clone(),
        ..Default::default()
    };
    // Baris tanpa nama kelas di file ("") dicocokkan ke gabungan kelas yang dipilih.
    let known = crate::student_flex::known_classes(data);
    let chosen: HashSet<String> = classes.iter().map(|c| crate::student_flex::resolve_class(&known, c)).collect();
    // judul di file → tempat menyimpannya ("B. INDO" → sumber nilai "Indo" di Pengaturan)
    let stored = crate::subjects::storage_labels(data, &sheet.subjects);
    let keys: BTreeMap<&str, String> = sheet.subjects.iter().map(String::as_str).zip(stored.iter().map(|l| canonical_key(l))).collect();
    let mut by_class: BTreeMap<String, Vec<ScoreRow>> = BTreeMap::new();
    for row in sheet.rows.into_iter().filter(|r| r.class_name.is_empty() || wanted.contains(&r.class_name)) {
        by_class.entry(row.class_name.clone()).or_default().push(row);
    }
    for (class_name, rows) in by_class {
        let target = crate::student_flex::resolve_class(&known, &class_name);
        let idx: Vec<usize> = (0..data.students.len())
            .filter(|&i| {
                let c = &data.students[i].class_name;
                if class_name.is_empty() { chosen.contains(c) } else { *c == target }
            })
            .collect();
        let cand: Vec<String> = idx.iter().map(|&i| data.students[i].name.clone()).collect();
        let queries: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        let matches = match_names(&queries, &cand);
        for (row, m) in rows.into_iter().zip(matches) {
            let Some((ci, kind)) = m else {
                report.unmatched.push(Unmatched {
                    class_name: class_name.clone(),
                    name: row.name,
                    reason: if idx.is_empty() {
                        "Kelas ini belum ada di data siswa".into()
                    } else {
                        "Nama tidak ditemukan di data siswa".into()
                    },
                });
                continue;
            };
            let student = &mut data.students[idx[ci]];
            report.matched += 1;
            if kind != MatchKind::Exact {
                report.approximate.push(ApproxMatch {
                    class_name: class_name.clone(),
                    from_name: row.name.clone(),
                    to_name: student.name.clone(),
                    kind,
                });
            }
            for s in row.scores {
                let Some(key) = keys.get(s.label.as_str()) else { continue };
                let entry = student.scores.entry(key.clone()).or_default();
                // nilai kedua: hanya kolom dengan nama yang dipakai ("" = kolom "PTS / SAS" ikut Pengaturan)
                let second_val = used.as_deref().and_then(|k| {
                    s.second
                        .iter()
                        .filter(|(kind, _)| (if kind.is_empty() { current.as_str() } else { kind }) == k)
                        .find_map(|(_, v)| *v)
                });
                let mut put = |val: Option<f64>, slot: &mut Option<f64>| match val {
                    Some(v) if (0.0..=100.0).contains(&v) => {
                        *slot = Some(v);
                        report.values_set += 1;
                    }
                    Some(_) => report.invalid_values += 1,
                    None => {}
                };
                put(s.ph, &mut entry.ph);
                if let Some(k) = used.as_deref() {
                    put(second_val, entry.slot_mut(k));
                }
            }
        }
    }
    for s in &stored {
        if !data.score_columns.iter().any(|c| canonical_key(c) == canonical_key(s)) {
            data.score_columns.push(s.clone());
        }
    }
    crate::subjects::relink(data);
    if let Some(k) = &used {
        if *k != current {
            data.settings.grading.second_label = k.clone();
            report.second_previous = Some(current);
        }
    }
    report
}

// ---------------------------------------------------------------- kehadiran (absensi)

#[derive(Debug, Clone, PartialEq)]
pub struct AttendanceRow {
    pub class_name: String,
    pub name: String,
    pub nis: String,
    pub nisn: String,
    pub s: Option<u32>,
    pub i: Option<u32>,
    pub a: Option<u32>,
    pub h: Option<u32>,
    pub total: Option<u32>,
    pub direct: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AttendanceSheet {
    /// Nama kolom kehadiran yang terbaca, untuk ditampilkan di wizard.
    pub columns: Vec<String>,
    pub has_sia: bool,
    pub rows: Vec<AttendanceRow>,
}

struct AttCols {
    data_start: usize,
    name: usize,
    nis: Option<usize>,
    nisn: Option<usize>,
    class: Option<usize>,
    s: Option<usize>,
    i: Option<usize>,
    a: Option<usize>,
    h: Option<usize>,
    total: Option<usize>,
    pct: Option<usize>,
}

fn detect_class_in_text(text: &str) -> Option<String> {
    let norm = normalize_class(text);
    if looks_like_class(&norm) {
        return Some(norm);
    }
    for token in text.split(|c: char| c.is_whitespace() || [',', ';', ':', '(', ')', '[', ']', '/'].contains(&c)) {
        if looks_like_class(token) {
            return Some(normalize_class(token));
        }
    }
    None
}

fn find_attendance_header(grid: &Grid) -> Option<(usize, AttCols)> {
    for r in 0..grid.len().min(25) {
        let row = &grid[r];
        let Some(name_col) = (0..row.len()).find(|&c| {
            matches!(
                header(&row[c]).as_str(),
                "NAMA" | "NAMA SISWA" | "NAMA PESERTA DIDIK" | "NAMA LENGKAP"
            )
        }) else {
            continue;
        };
        let has_subrow = r + 1 < grid.len() && cell_text(cell(grid, r + 1, name_col)).is_empty();
        let width = if has_subrow { row.len().max(grid[r + 1].len()) } else { row.len() };

        let mut nis = None;
        let mut nisn = None;
        let mut class = None;
        let mut s_explicit = None;
        let mut i_explicit = None;
        let mut a_explicit = None;
        let mut s_short = None;
        let mut i_short = None;
        let mut a_short = None;
        let mut h_col = None;
        let mut total_col = None;
        let mut pct_col = None;
        let mut subrow_used = false;

        for c in 0..width {
            if c == name_col {
                continue;
            }
            let h1 = header(cell(grid, r, c));
            let h2 = if has_subrow { header(cell(grid, r + 1, c)) } else { String::new() };
            let raw1 = cell_text(cell(grid, r, c));
            let raw2 = if has_subrow { cell_text(cell(grid, r + 1, c)) } else { String::new() };

            for (idx, h, raw) in [(0usize, h1.as_str(), raw1.as_str()), (1usize, h2.as_str(), raw2.as_str())] {
                if h.is_empty() && !raw.contains('%') {
                    continue;
                }
                match h {
                    "NIPD" | "NIS" | "NOMOR INDUK" | "NOMOR INDUK SISWA" if nis.is_none() => nis = Some(c),
                    "NISN" if nisn.is_none() => nisn = Some(c),
                    "ROMBEL SAAT INI" | "ROMBEL" | "KELAS" if class.is_none() => class = Some(c),
                    "SAKIT" | "JML SAKIT" | "JUMLAH SAKIT" if s_explicit.is_none() => {
                        s_explicit = Some(c);
                        if idx == 1 { subrow_used = true; }
                    }
                    "IZIN" | "IJIN" | "JML IZIN" | "JUMLAH IZIN" if i_explicit.is_none() => {
                        i_explicit = Some(c);
                        if idx == 1 { subrow_used = true; }
                    }
                    "ALPA" | "ALPHA" | "TANPA KETERANGAN" | "TANPA KET" | "JML ALPA" | "JUMLAH ALPA"
                        if a_explicit.is_none() =>
                    {
                        a_explicit = Some(c);
                        if idx == 1 { subrow_used = true; }
                    }
                    "S" if s_short.is_none() => {
                        s_short = Some((c, idx == 1));
                    }
                    "I" if i_short.is_none() => {
                        i_short = Some((c, idx == 1));
                    }
                    "A" | "TK" if a_short.is_none() => {
                        a_short = Some((c, idx == 1));
                    }
                    "HADIR" | "JML HADIR" | "JUMLAH HADIR" | "TOTAL HADIR" | "H" if h_col.is_none() => {
                        if h != "H" || s_short.is_some() || s_explicit.is_some() {
                            h_col = Some(c);
                            if idx == 1 { subrow_used = true; }
                        }
                    }
                    "HARI EFEKTIF" | "TOTAL HARI" | "JML HARI" | "JUMLAH HARI" if total_col.is_none() => {
                        total_col = Some(c);
                        if idx == 1 { subrow_used = true; }
                    }
                    "KEHADIRAN" | "PERSENTASE" | "PRESENTASE" | "PERSEN KEHADIRAN" | "PERSENTASE KEHADIRAN"
                    | "ATTENDANCE"
                        if pct_col.is_none() =>
                    {
                        // Jangan anggap judul grup "KEHADIRAN" di baris r sebagai kolom % kalau di bawahnya ada sub-kolom S/I/A.
                        let is_group = idx == 0 && has_subrow && !h2.is_empty();
                        if !is_group {
                            pct_col = Some(c);
                            if idx == 1 { subrow_used = true; }
                        }
                    }
                    _ if raw.trim() == "%" && pct_col.is_none() => {
                        pct_col = Some(c);
                        if idx == 1 { subrow_used = true; }
                    }
                    _ => {}
                }
            }
        }

        // Kode singkat S / I / A diterima jika minimal 2 dari (S, I, A) ditemukan.
        let candidate_sia = [
            s_explicit.or(s_short.map(|x| x.0)),
            i_explicit.or(i_short.map(|x| x.0)),
            a_explicit.or(a_short.map(|x| x.0)),
        ]
        .iter()
        .filter(|x| x.is_some())
        .count();

        let (s, i, a) = if candidate_sia >= 2 {
            if s_explicit.is_none() && s_short.is_some_and(|x| x.1) { subrow_used = true; }
            if i_explicit.is_none() && i_short.is_some_and(|x| x.1) { subrow_used = true; }
            if a_explicit.is_none() && a_short.is_some_and(|x| x.1) { subrow_used = true; }
            (
                s_explicit.or(s_short.map(|x| x.0)),
                i_explicit.or(i_short.map(|x| x.0)),
                a_explicit.or(a_short.map(|x| x.0)),
            )
        } else {
            (s_explicit, i_explicit, a_explicit)
        };

        let sia_count = [s, i, a].iter().filter(|x| x.is_some()).count();
        let valid = sia_count >= 2
            || (sia_count >= 1 && (h_col.is_some() || total_col.is_some() || pct_col.is_some()))
            || (h_col.is_some() && (total_col.is_some() || pct_col.is_some()))
            || pct_col.is_some();

        if valid {
            return Some((
                r,
                AttCols {
                    data_start: if subrow_used { r + 2 } else { r + 1 },
                    name: name_col,
                    nis,
                    nisn,
                    class,
                    s,
                    i,
                    a,
                    h: h_col,
                    total: total_col,
                    pct: pct_col,
                },
            ));
        }
    }
    None
}

fn parse_day_cell(d: &Data) -> Option<u32> {
    match d {
        Data::Int(i) if (0..=366).contains(i) => Some(*i as u32),
        Data::Float(f) if f.is_finite() && (0.0..=366.0).contains(f) && (f - f.round()).abs() < 1e-6 => {
            Some(f.round() as u32)
        }
        Data::String(s) => {
            let t = s.trim();
            if t == "-" {
                Some(0)
            } else {
                crate::grading::parse_number(t)
                    .filter(|v| (0.0..=366.0).contains(v) && (v - v.round()).abs() < 1e-6)
                    .map(|v| v.round() as u32)
            }
        }
        _ => None,
    }
}

fn parse_direct_attendance(d: &Data) -> Option<String> {
    match d {
        Data::Float(f) if f.is_finite() && *f > 0.0 => {
            let pct = if *f <= 1.0 {
                crate::grading::round_half_up(*f * 100.0)
            } else {
                crate::grading::round_half_up(*f)
            };
            (0.0..=100.0).contains(&pct).then(|| format!("{}% (Present)", pct as u32))
        }
        Data::Int(i) if (1..=100).contains(i) => Some(format!("{i}% (Present)")),
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() || t == "-" {
                return None;
            }
            if let Some(num_part) = t.strip_suffix('%') {
                if let Some(v) = crate::grading::parse_number(num_part) {
                    if (0.0..=100.0).contains(&v) {
                        let pct = crate::grading::round_half_up(v) as u32;
                        return Some(format!("{pct}% (Present)"));
                    }
                }
            }
            if let Some(v) = crate::grading::parse_number(t) {
                if (0.0..=100.0).contains(&v) {
                    let pct = if v <= 1.0 && t.contains('.') {
                        crate::grading::round_half_up(v * 100.0)
                    } else {
                        crate::grading::round_half_up(v)
                    };
                    return Some(format!("{}% (Present)", pct as u32));
                }
            }
            Some(t.to_string())
        }
        _ => None,
    }
}

pub fn parse_attendance(grid: &Grid, sheet_name: &str) -> Result<AttendanceSheet, String> {
    let (hr, cols) = find_attendance_header(grid)
        .ok_or("Format absensi tidak dikenali (perlu kolom Nama dan kolom Sakit/Izin/Alpa atau Kehadiran)")?;

    let mut columns = Vec::new();
    if cols.s.is_some() { columns.push("Sakit (S)".into()); }
    if cols.i.is_some() { columns.push("Izin (I)".into()); }
    if cols.a.is_some() { columns.push("Alpa (A)".into()); }
    if cols.h.is_some() { columns.push("Hadir (H)".into()); }
    if cols.total.is_some() { columns.push("Total Hari".into()); }
    if cols.pct.is_some() { columns.push("Kehadiran (%)".into()); }
    let has_sia = cols.s.is_some() || cols.i.is_some() || cols.a.is_some();

    // Cari nama kelas dari judul di atas tabel atau nama sheet kalau ada.
    let mut default_class = detect_class_in_text(sheet_name);
    if default_class.is_none() {
        'outer: for row in grid.iter().take(hr) {
            for cell_val in row {
                if let Some(c) = detect_class_in_text(&cell_text(cell_val)) {
                    default_class = Some(c);
                    break 'outer;
                }
            }
        }
    }

    let mut section: Option<String> = default_class;
    let mut rows = Vec::new();
    for r in cols.data_start..grid.len() {
        let first = cell_text(cell(grid, r, 0));
        let name = cell_text(cell(grid, r, cols.name));
        if name.is_empty() {
            if let Some(c) = detect_class_in_text(&first) {
                section = Some(c);
            }
            continue;
        }
        if is_summary_column(&name) {
            continue;
        }
        let nis = cols.nis.map(|c| cell_text(cell(grid, r, c))).unwrap_or_default();
        let nisn = cols.nisn.map(|c| format_nisn(cell(grid, r, c))).unwrap_or_default();
        if nis.is_empty() && nisn.is_empty() && cols.name > 0 && cell_number(cell(grid, r, 0)).is_none() {
            if let Some(c) = detect_class_in_text(&name) {
                section = Some(c);
            }
            continue;
        }
        let class_from_col = cols
            .class
            .map(|c| crate::student_flex::tidy_class(&cell_text(cell(grid, r, c))))
            .filter(|c| !c.is_empty());
        let class_name = class_from_col.or_else(|| section.clone()).unwrap_or_default();

        rows.push(AttendanceRow {
            class_name,
            name,
            nis,
            nisn,
            s: cols.s.and_then(|c| parse_day_cell(cell(grid, r, c))),
            i: cols.i.and_then(|c| parse_day_cell(cell(grid, r, c))),
            a: cols.a.and_then(|c| parse_day_cell(cell(grid, r, c))),
            h: cols.h.and_then(|c| parse_day_cell(cell(grid, r, c))),
            total: cols.total.and_then(|c| parse_day_cell(cell(grid, r, c))).filter(|&d| d > 0),
            direct: cols.pct.and_then(|c| parse_direct_attendance(cell(grid, r, c))),
        });
    }
    if rows.is_empty() {
        return Err("Tidak ada baris absensi siswa".into());
    }
    Ok(AttendanceSheet { columns, has_sia, rows })
}

pub fn read_attendance(path: &Path, sheet: &str) -> Result<AttendanceSheet, String> {
    parse_attendance(&read_grid(path, sheet)?, sheet)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AttendanceImportReport {
    pub matched: usize,
    pub approximate: Vec<ApproxMatch>,
    pub unmatched: Vec<Unmatched>,
    pub values_set: usize,
    pub effective_days: u32,
    pub columns: Vec<String>,
}

/// Masukkan data kehadiran ke siswa yang cocok dan hitung otomatis "% (Present)".
pub fn apply_attendance(
    data: &mut AppData,
    sheet: AttendanceSheet,
    classes: &[String],
    effective_days: u32,
    empty_as_zero: bool,
) -> AttendanceImportReport {
    let eff = if effective_days == 0 { data.settings.effective_days() } else { effective_days };
    data.settings.effective_days = eff;
    let wanted = wanted_set(classes);
    let mut report = AttendanceImportReport {
        effective_days: eff,
        columns: sheet.columns.clone(),
        ..Default::default()
    };

    // Kelompokkan per kelas. Kalau baris di file tidak punya nama kelas (""),
    // cocokkan terhadap gabungan siswa di kelas-kelas yang dipilih (`wanted`).
    let known = crate::student_flex::known_classes(data);
    let chosen: HashSet<String> = classes.iter().map(|c| crate::student_flex::resolve_class(&known, c)).collect();
    let mut by_class: BTreeMap<String, Vec<AttendanceRow>> = BTreeMap::new();
    for row in sheet.rows {
        if row.class_name.is_empty() || wanted.contains(&row.class_name) {
            by_class.entry(row.class_name.clone()).or_default().push(row);
        }
    }

    for (class_name, rows) in by_class {
        let target = crate::student_flex::resolve_class(&known, &class_name);
        let idx: Vec<usize> = (0..data.students.len())
            .filter(|&i| {
                if class_name.is_empty() {
                    chosen.is_empty() || chosen.contains(&data.students[i].class_name)
                } else {
                    data.students[i].class_name == target
                }
            })
            .collect();
        let cand: Vec<String> = idx.iter().map(|&i| data.students[i].name.clone()).collect();
        let queries: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
        let name_matches = match_names(&queries, &cand);

        for (row, nm) in rows.into_iter().zip(name_matches) {
            // Coba cocokkan lewat NIS/NISN lebih dulu kalau tersedia di file.
            let by_id = idx.iter().position(|&si| {
                (!row.nis.is_empty() && data.students[si].nis == row.nis)
                    || (!row.nisn.is_empty() && data.students[si].nisn == row.nisn)
            });
            let resolved = by_id.map(|ci| (ci, MatchKind::Exact)).or(nm);
            let Some((ci, kind)) = resolved else {
                report.unmatched.push(Unmatched {
                    class_name: class_name.clone(),
                    name: row.name,
                    reason: if idx.is_empty() {
                        "Kelas ini belum ada di data siswa".into()
                    } else {
                        "Nama tidak ditemukan di data siswa".into()
                    },
                });
                continue;
            };
            let student = &mut data.students[idx[ci]];
            report.matched += 1;
            if kind != MatchKind::Exact {
                report.approximate.push(ApproxMatch {
                    class_name: student.class_name.clone(),
                    from_name: row.name.clone(),
                    to_name: student.name.clone(),
                    kind,
                });
            }

            let has_any_sia = row.s.is_some() || row.i.is_some() || row.a.is_some();
            if has_any_sia || (sheet.has_sia && empty_as_zero && row.h.is_none() && row.direct.is_none()) {
                let sv = row.s.unwrap_or(0);
                let iv = row.i.unwrap_or(0);
                let av = row.a.unwrap_or(0);
                student.attendance_s = Some(sv);
                student.attendance_i = Some(iv);
                student.attendance_a = Some(av);
                let absent = sv.saturating_add(iv).saturating_add(av);
                let calc = if let Some(tot) = row.total {
                    let present = row.h.unwrap_or_else(|| tot.saturating_sub(absent));
                    format_attendance_ratio(present as f64, tot as f64)
                } else if let Some(h) = row.h {
                    let tot = h.saturating_add(absent);
                    if tot > 0 {
                        format_attendance_ratio(h as f64, tot as f64)
                    } else {
                        format_attendance_sia(Some(sv), Some(iv), Some(av), eff)
                    }
                } else {
                    format_attendance_sia(Some(sv), Some(iv), Some(av), eff)
                };
                if let Some(text) = calc {
                    student.attendance = text;
                    report.values_set += 1;
                }
            } else if let Some(h) = row.h {
                let tot = row.total.unwrap_or(eff);
                if let Some(text) = format_attendance_ratio(h as f64, tot as f64) {
                    student.attendance = text;
                    report.values_set += 1;
                }
            } else if let Some(direct) = row.direct {
                student.attendance = direct;
                report.values_set += 1;
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Contoh rekap nilai sekolah (data asli, TIDAK ada di repo): hanya ada di laptop pengembang.
    fn sample() -> Option<PathBuf> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        ["berkas_atau_template", "Data_siswa/berkas_atau_template_lama"]
            .iter()
            .map(|d| root.join(d).join("Contoh rekap nilai siswa.xls"))
            .find(|p| p.exists())
    }

    #[test]
    fn class_names() {
        assert_eq!(normalize_class("Kelas IX-1"), "IX-1");
        assert_eq!(normalize_class(" ix - 2 "), "IX-2");
        assert!(looks_like_class("IX-1"));
        assert!(looks_like_class("VIII-3"));
        assert!(!looks_like_class("Daftar Peserta Didik"));
        assert!(!looks_like_class("NAMA SISWA"));
    }

    #[test]
    fn grid_parsing_with_sections() {
        let s = |v: &str| Data::String(v.into());
        let f = Data::Float;
        let e = Data::Empty;
        let grid: Grid = vec![
            vec![s("NO."), s("NAMA SISWA"), s("IPA"), e.clone(), s("RATA-RATA"), e.clone()],
            vec![e.clone(), e.clone(), s("PH"), s("PTS"), s("PH"), s("PTS")],
            vec![s("IX-1"), e.clone(), e.clone(), e.clone(), e.clone(), e.clone()],
            vec![f(1.0), s("MADE DEWI"), f(88.0), f(92.0), f(90.0), f(90.0)],
            vec![f(2.0), s("PUTU ARYA"), f(91.0), e.clone(), e.clone(), e.clone()],
        ];
        let sheet = parse_scores(&grid).unwrap();
        assert_eq!(sheet.subjects, vec!["IPA"]); // RATA-RATA diabaikan
        assert_eq!(sheet.rows.len(), 2);
        assert_eq!(sheet.rows[0].class_name, "IX-1");
        assert_eq!(sheet.rows[0].scores[0].ph, Some(88.0));
        assert!(sheet.rows[1].scores[0].second.iter().all(|(_, v)| v.is_none()));
    }

    fn recap(sub: &[&str], vals: &[f64]) -> Grid {
        let s = |v: &str| Data::String(v.into());
        let e = Data::Empty;
        let mut head = vec![s("NO."), s("NAMA SISWA"), s("IPA")];
        head.extend(std::iter::repeat_n(e.clone(), sub.len() - 1));
        let mut parts = vec![e.clone(), e.clone()];
        parts.extend(sub.iter().map(|t| s(t)));
        let mut row = vec![Data::Float(1.0), s("MADE DEWI")];
        row.extend(vals.iter().map(|v| Data::Float(*v)));
        vec![head, parts, vec![s("IV-A"), e.clone(), e.clone()], row]
    }

    fn one_student(label: &str) -> AppData {
        let mut d = AppData {
            students: vec![crate::model::Student { id: "1".into(), name: "MADE DEWI".into(), class_name: "IV-A".into(), ..Default::default() }],
            ..Default::default()
        };
        d.settings.grading.second_label = label.into();
        d
    }

    #[test]
    fn recap_second_score_follows_the_file() {
        // Pengaturan masih PTS, file berisi PH + SAS → SAS diimpor dan nilai kedua menjadi SAS
        let mut d = one_student("PTS");
        let rep = apply_scores(&mut d, parse_scores(&recap(&["PH", "SAS"], &[88.0, 92.0])).unwrap(), &["IV-A".into()], None);
        assert_eq!((rep.second_label.as_deref(), rep.second_previous.as_deref()), (Some("SAS"), Some("PTS")));
        assert_eq!(d.settings.grading.second(), "SAS");
        let e = &d.students[0].scores["IPA"];
        assert_eq!((e.ph, e.pts, e.sas), (Some(88.0), None, Some(92.0)));
        assert_eq!(e.second(&d.settings.grading), Some(92.0));
    }

    #[test]
    fn importing_pts_while_the_setting_is_pas_switches_back_to_pts() {
        // laporan pengguna: Pengaturan = PAS, file hanya PH + PTS → tabel harus menampilkan PTS
        let mut d = one_student("PAS");
        let rep = apply_scores(&mut d, parse_scores(&recap(&["PH", "PTS"], &[88.0, 70.0])).unwrap(), &["IV-A".into()], None);
        assert_eq!((rep.second_label.as_deref(), rep.second_previous.as_deref()), (Some("PTS"), Some("PAS")));
        let e = &d.students[0].scores["IPA"];
        assert_eq!((e.pts, e.sas, e.second(&d.settings.grading)), (Some(70.0), None, Some(70.0)));
    }

    #[test]
    fn recap_with_pts_and_pas_imports_only_the_chosen_one() {
        let sheet = parse_scores(&recap(&["PH", "PTS", "PAS"], &[88.0, 70.0, 90.0])).unwrap();
        assert_eq!(sheet.second_kinds, ["PTS", "PAS"]);
        // tanpa pilihan: yang sedang dipakai di Pengaturan (PTS) ada di file → PTS, PAS tidak diimpor
        let mut d = one_student("PTS");
        let rep = apply_scores(&mut d, sheet.clone(), &["IV-A".into()], None);
        assert_eq!((rep.second_label.as_deref(), rep.second_previous), (Some("PTS"), None));
        let e = &d.students[0].scores["IPA"];
        assert_eq!((e.ph, e.pts, e.sas), (Some(88.0), Some(70.0), None));
        // guru memilih PAS → hanya PAS yang diimpor, nilai kedua menjadi PAS
        let mut d = one_student("PTS");
        apply_scores(&mut d, sheet, &["IV-A".into()], Some("PAS"));
        let e = &d.students[0].scores["IPA"];
        assert_eq!((e.pts, e.sas, d.settings.grading.second()), (None, Some(90.0), "PAS"));
    }

    #[test]
    fn recap_scores_are_stored_under_the_source_in_the_settings() {
        let s = |v: &str| Data::String(v.into());
        let e = Data::Empty;
        let recap: Grid = vec![
            vec![s("NO."), s("NAMA SISWA"), s("B. INDO"), e.clone(), s("MAT"), e.clone()],
            vec![e.clone(), e.clone(), s("PH"), s("PTS"), s("PH"), s("PTS")],
            vec![s("IV-A"), e.clone()],
            vec![Data::Float(1.0), s("MADE DEWI"), Data::Float(88.0), Data::Float(90.0), Data::Float(70.0), Data::Float(75.0)],
        ];
        for source in ["bahasa Indo", "Indo", "Indonesia", "B. INDO"] {
            let mut d = one_student("PTS");
            d.settings.subjects.iter_mut().find(|x| x.name.contains("Indonesia")).unwrap().source_key = source.into();
            let rep = apply_scores(&mut d, parse_scores(&recap).unwrap(), &["IV-A".into()], None);
            assert_eq!(rep.subjects, ["B. INDO", "MAT"], "laporan memakai judul di file");
            assert_eq!(d.score_columns, [source, "MAT"]);
            let view = crate::view::student_view(&d.students[0], &d.settings);
            let indo = view.subjects.iter().find(|x| x.name.contains("Indonesia")).unwrap();
            assert_eq!((indo.ph, indo.second), (Some(88.0), Some(90.0)), "sumber nilai {source:?}");
        }
    }

    #[test]
    fn recap_columns_without_a_subject_do_not_join_the_subject_on_their_left() {
        let s = |v: &str| Data::String(v.into());
        let e = || Data::Empty;
        let g: Grid = vec![
            vec![s("NO."), s("NAMA SISWA"), s("IPA"), e(), e(), e(), s("MAT"), e(), s("Tulis nama mapel"), e()],
            vec![e(), e(), s("PH"), s("PTS"), s("PH"), s("PTS"), s("PH"), s("PTS"), s("PH"), s("PTS")],
            vec![s("IV-A"), e()],
            [vec![Data::Float(1.0), s("MADE DEWI")], (0..8).map(|i| Data::Float(80.0 + i as f64)).collect()].concat(),
        ];
        let sheet = parse_scores(&g).unwrap();
        assert_eq!(sheet.subjects, ["IPA", "MAT"]);
        let got: Vec<(Option<f64>, Option<f64>)> = sheet.rows[0].scores.iter().map(|x| (x.ph, x.second[0].1)).collect();
        assert_eq!(got, [(Some(80.0), Some(81.0)), (Some(84.0), Some(85.0))]);
    }

    #[test]
    fn second_score_names_from_headers() {
        assert_eq!(second_kind("PSTS"), Some("STS"));
        assert_eq!(second_kind("PENILAIAN AKHIR SEMESTER"), Some("PAS"));
        assert_eq!(second_kind("SUMATIF AKHIR SEMESTER"), Some("SAS"));
        assert_eq!(second_kind("UTS"), Some("PTS"));
        assert_eq!(second_kind("PTS SAS"), Some(""));
        assert_eq!(second_kind("PH"), None);
        // "" (kolom PTS / SAS) ikut Pengaturan
        assert_eq!(crate::model::choose_second(&["".into()], None, "SAS").as_deref(), Some("SAS"));
        assert_eq!(crate::model::choose_second(&[], Some("PAS"), "PTS"), None);
        assert_eq!(crate::model::choose_second(&["PTS".into(), "PAS".into()], Some("XYZ"), "SAS").as_deref(), Some("PTS"));
    }

    #[test]
    fn section_header_wins_over_stale_rombel() {
        let s = |v: &str| Data::String(v.into());
        let e = Data::Empty;
        let grid: Grid = vec![
            vec![s("No"), s("Nama"), s("NIPD"), s("NISN"), s("Rombel Saat Ini")],
            vec![s("VII-4"), e.clone(), e.clone(), e.clone(), e.clone()],
            vec![Data::Float(1.0), s("Made Dewi"), s("5001"), s("0123456789"), s("Kelas VII-2")],
            vec![Data::Float(2.0), s("Putu Arya"), s("5002"), s("0123456788"), s("Kelas VII-4")],
        ];
        let rows = parse_students(&grid).unwrap();
        assert_eq!(rows[0].class_name, "VII-4");
        assert_eq!(rows[0].rombel_conflict.as_deref(), Some("VII-2"));
        assert_eq!(rows[1].rombel_conflict, None);
    }

    #[test]
    fn rombel_column_used_when_no_section_headers() {
        let s = |v: &str| Data::String(v.into());
        let grid: Grid = vec![
            vec![s("No"), s("Nama"), s("NISN"), s("Kelas")],
            vec![Data::Float(1.0), s("Made Dewi"), s("0123456789"), s("IX-2")],
        ];
        let rows = parse_students(&grid).unwrap();
        assert_eq!(rows[0].class_name, "IX-2");
        assert_eq!(rows[0].rombel_conflict, None);
    }

    #[test]
    fn import_sample_file_kelas_9() {
        let Some(path) = sample() else {
            eprintln!("file contoh tidak ada, test dilewati");
            return;
        };
        let scans = scan_workbook(&path).unwrap();
        let students_sheet = scans.iter().find(|s| s.kind == SheetKind::Students).expect("sheet siswa");
        let scores_sheet = scans.iter().find(|s| s.kind == SheetKind::Scores).expect("sheet nilai");
        let nine: Vec<String> = students_sheet
            .classes
            .iter()
            .filter(|c| c.name.starts_with("IX-"))
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(nine, vec!["IX-1", "IX-2", "IX-3"]);
        // Jumlah per kelas di data siswa harus sama dengan di rekap nilai
        // (termasuk VII-4 yang kolom Rombel-nya di Dapodik belum diperbarui).
        let counts = |s: &SheetScan| s.classes.iter().map(|c| (c.name.clone(), c.count)).collect::<Vec<_>>();
        assert_eq!(counts(students_sheet), counts(scores_sheet));

        let mut data = AppData::default();
        let rows = read_students(&path, &students_sheet.name).unwrap();
        let rep = apply_students(&mut data, rows, &nine);
        assert_eq!(rep.added, 79);
        assert_eq!(data.settings.classes.len(), 3);
        assert!(data.students.iter().all(|s| s.nisn.len() == 10), "NISN 10 digit");

        let sheet = read_scores(&path, &scores_sheet.name).unwrap();
        assert!(sheet.subjects.iter().any(|s| s == "IPA"));
        assert!(sheet.subjects.iter().any(|s| s == "B. INDO"));
        let rep = apply_scores(&mut data, sheet, &nine, None);
        assert_eq!(rep.matched, 79, "semua siswa kelas 9 cocok: {:?}", rep.unmatched);
        assert!(rep.unmatched.is_empty());
        assert_eq!(rep.approximate.len(), 6, "nama yang disingkat/salah ketik");

        // Siswa pertama IX-1 di file: IPA PH 80, PTS 90.
        let first = data.students.iter().find(|s| s.class_name == "IX-1").unwrap();
        let ipa = &first.scores["IPA"];
        assert_eq!((ipa.ph, ipa.pts), (Some(80.0), Some(90.0)));

        // Impor ulang tidak menggandakan siswa.
        let rows = read_students(&path, &students_sheet.name).unwrap();
        let rep2 = apply_students(&mut data, rows, &nine);
        assert_eq!((rep2.added, rep2.updated), (0, 79));
    }

    #[test]
    fn parse_and_apply_attendance_with_sia_and_merged_header() {
        let s = |v: &str| Data::String(v.into());
        let f = Data::Float;
        let e = Data::Empty;
        let grid: Grid = vec![
            vec![s("DAFTAR HADIR KELAS IX-1"), e.clone(), e.clone(), e.clone(), e.clone()],
            vec![s("NO"), s("NAMA SISWA"), s("KETIDAKHADIRAN"), e.clone(), e.clone()],
            vec![e.clone(), e.clone(), s("S"), s("I"), s("A")],
            vec![f(1.0), s("Made Dewi"), f(1.0), f(1.0), f(0.0)],
            vec![f(2.0), s("Putu Arya"), s("-"), e.clone(), e.clone()],
            vec![f(3.0), s("Kadek Sari"), e.clone(), e.clone(), e.clone()],
        ];
        let sheet = parse_attendance(&grid, "Sheet1").unwrap();
        assert!(sheet.has_sia);
        assert_eq!(sheet.rows.len(), 3);
        assert_eq!(sheet.rows[0].class_name, "IX-1");
        assert_eq!((sheet.rows[0].s, sheet.rows[0].i, sheet.rows[0].a), (Some(1), Some(1), Some(0)));
        assert_eq!(sheet.rows[1].s, Some(0));

        let mut data = AppData::default();
        for (id, name) in [("1", "Made Dewi"), ("2", "Putu Arya"), ("3", "Kadek Sari")] {
            data.students.push(Student {
                id: id.into(),
                name: name.into(),
                class_name: "IX-1".into(),
                ..Default::default()
            });
        }
        let rep = apply_attendance(&mut data, sheet, &["IX-1".into()], 100, true);
        assert_eq!(rep.matched, 3);
        assert_eq!(rep.values_set, 3);
        assert_eq!(data.students[0].attendance, "98% (Present)");
        assert_eq!(data.students[0].attendance_s, Some(1));
        assert_eq!(data.students[1].attendance, "100% (Present)");
        assert_eq!(data.students[2].attendance, "100% (Present)");
        assert_eq!(data.students[2].attendance_s, Some(0));
    }

    #[test]
    fn same_school_number_in_another_school_does_not_overwrite() {
        let mut data = AppData::default();
        data.students.push(Student {
            id: "3941".into(),
            nis: "3941".into(),
            name: "Siswa SMP".into(),
            class_name: "IX-1".into(),
            ..Default::default()
        });
        // siswa SD dengan nomor induk yang kebetulan sama
        let row = StudentRow {
            name: "Siswa SD".into(),
            nis: "3941".into(),
            nisn: String::new(),
            gender: "P".into(),
            class_name: "I-C".into(),
            religion: String::new(),
            rombel_conflict: None,
            order: 1,
        };
        let rep = apply_students(&mut data, vec![row.clone()], &["I-C".into()]);
        assert_eq!((rep.added, rep.updated), (1, 0));
        assert_eq!(data.students[0].name, "Siswa SMP");
        assert_eq!(data.students[0].class_name, "IX-1");
        assert_ne!(data.students[1].id, "3941", "id tidak boleh bentrok");
        // impor ulang file SD yang sama memperbarui siswa SD, bukan menambah lagi
        let rep2 = apply_students(&mut data, vec![row], &["I-C".into()]);
        assert_eq!((rep2.added, rep2.updated), (0, 1));
        assert_eq!(data.students.len(), 2);
    }

    #[test]
    fn student_order_follows_the_excel_file_not_the_alphabet() {
        let row = |name: &str, order: u32| StudentRow {
            name: name.into(),
            nis: String::new(),
            nisn: String::new(),
            gender: String::new(),
            class_name: "I-C".into(),
            religion: String::new(),
            rombel_conflict: None,
            order,
        };
        let mut data = AppData::default();
        // urutan di file: Zayne, Anak, Made (bukan abjad)
        apply_students(&mut data, vec![row("Zayne Broslyn", 1), row("Anak Agung Ayu", 2), row("Made Dewi", 3)], &["I-C".into()]);
        // siswa lama tanpa urutan (ditambah sebelum fitur ini) → di belakang, menurut abjad
        data.students.push(Student { id: "x".into(), name: "Bagus".into(), class_name: "I-C".into(), ..Default::default() });
        let names = |d: &AppData| {
            let mut v: Vec<&Student> = d.students.iter().collect();
            v.sort_by(|a, b| crate::model::compare_students(a, b));
            v.iter().map(|s| s.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(names(&data), ["Zayne Broslyn", "Anak Agung Ayu", "Made Dewi", "Bagus"]);
        // file diperbarui (urutan absen berubah) → impor ulang mengikuti urutan baru
        apply_students(&mut data, vec![row("Made Dewi", 1), row("Zayne Broslyn", 2), row("Anak Agung Ayu", 3)], &["I-C".into()]);
        assert_eq!(names(&data), ["Made Dewi", "Zayne Broslyn", "Anak Agung Ayu", "Bagus"]);
        // tambah siswa manual → di akhir kelas
        assert_eq!(crate::model::next_order(&data.students, "I-C"), 4);
    }
}
