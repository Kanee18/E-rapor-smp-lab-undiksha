//! Impor nilai mapel dari file Excel buatan guru yang susunannya bebas.
//!
//! Format rekap sekolah (baris mapel + baris PH/PTS) sudah dibaca `importer::parse_scores`.
//! Modul ini untuk file lain: judul satu baris ("IPA PH"), satu sheet per mapel
//! ("NH 1, NH 2, Rata-rata NH, PTS"), angka berkoma, kelas di judul/nama sheet, dsb.
//! Kolom ditebak dari judul DAN isinya, lalu bisa dikoreksi di layar. Siswa dicocokkan
//! lewat NISN/NIS kalau ada, lalu nama (persis → singkatan → dipendekkan → mirip).
//! Sel kosong TIDAK menghapus nilai lama.

use crate::grading::{fmt_num, parse_number};
use crate::importer::{cell, cell_text, count_classes, format_nisn, header, read_grid, ApproxMatch, ClassCount, Grid, Unmatched};
use crate::model::{canonical_key, AppData, GradingConfig, ScoreEntry, SubjectConfig, SECOND_KINDS};
use crate::names::{match_names, normalize_name, MatchKind};
use crate::student_flex::{
    canonical_class, class_from_text, col_letter, has_sub_header, is_footer_row, is_name_header, known_classes, resolve_class,
    tidy_class, ColumnInfo,
};
use crate::subjects::{is_placeholder, is_subject, names_something, starts_over, storage_labels};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// Satu kolom nilai: mapel + bagian: "ph", "final" (= nilai akhir langsung), atau nama nilai
/// kedua "PTS" / "STS" / "SAS" / "PAS". Beberapa kolom dengan mapel & bagian yang sama
/// dirata-rata (mis. NH 1, NH 2, NH 3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreColumn {
    pub col: usize,
    pub subject: String,
    pub part: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScoreMapping {
    /// Baris judul kolom (0-based); data dibaca mulai baris sesudahnya.
    pub header_row: usize,
    pub name: Option<usize>,
    pub nis: Option<usize>,
    pub nisn: Option<usize>,
    pub class: Option<usize>,
    /// Kelas untuk baris tanpa kolom/judul kelas. Kosong = dicocokkan ke kelas yang dipilih.
    pub default_class: String,
    pub scores: Vec<ScoreColumn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubjectChoice {
    /// Kunci penyimpanan (judul kolom sumber di Pengaturan → Mapel, atau judul dari file).
    pub key: String,
    pub name: String,
    /// Ada di Pengaturan → Mapel (tercetak di rapor).
    pub on_report: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewRow {
    pub row: usize,
    pub name: String,
    pub class_name: String,
    /// Per mapel+bagian (urut `ScorePreview::parts`), sudah dirata-rata; "" = kosong.
    pub values: Vec<String>,
}

/// Kolom-kolom berisi nilai yang nama mapelnya tidak ada di file. Guru memilih mapelnya sekali untuk semuanya.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UnnamedColumns {
    pub cols: Vec<usize>,
    /// Huruf kolom di Excel, mis. "H dan I".
    pub letters: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScorePreview {
    pub columns: Vec<ColumnInfo>,
    pub mapping: ScoreMapping,
    pub subjects: Vec<SubjectChoice>,
    /// Judul kolom pratinjau, mis. "IPA · PH".
    pub parts: Vec<String>,
    /// Asal tebakan kelas: "kolom kelas", "judul kelas di tabel", "judul tabel", "nama sheet", "nama file", "".
    pub class_source: String,
    pub total: usize,
    pub rows: Vec<PreviewRow>,
    pub classes: Vec<ClassCount>,
    pub warnings: Vec<String>,
    /// Nama nilai kedua yang ada di kolom-kolom yang dipilih (PTS/STS/SAS/PAS), urut kemunculan.
    pub second_kinds: Vec<String>,
    /// Nilai kedua yang akan diimpor (pilihan guru, atau satu-satunya di file).
    pub second_used: Option<String>,
    /// Harus dipilih mapelnya (atau dilewati) sebelum impor.
    pub unnamed: Vec<UnnamedColumns>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct FlexScoreReport {
    pub rows_read: usize,
    pub matched: usize,
    /// Nilai yang berubah/baru terisi.
    pub values_set: usize,
    /// Nilai yang sama dengan yang sudah tersimpan.
    pub unchanged: usize,
    /// Nilai lama yang tertimpa, mis. "Ayu: IPA PH 80 → 85".
    pub overwritten: Vec<String>,
    pub approximate: Vec<ApproxMatch>,
    pub unmatched: Vec<Unmatched>,
    /// Isian yang bukan angka 0–100, mis. "Baris 7 (Ayu), IPA PH: \"A\"".
    pub invalid: Vec<String>,
    pub subjects: Vec<String>,
    /// Nilai kedua yang diimpor (PTS/STS/SAS/PAS), kalau ada kolomnya.
    pub second_label: Option<String>,
    /// Nilai kedua di Pengaturan sebelum impor, kalau berganti karena impor ini.
    pub second_previous: Option<String>,
}

// ---------------------------------------------------------------- kata kunci judul

/// Kata kunci PH dan nilai akhir. Nama nilai kedua (PTS/STS/SAS/PAS beserta sinonimnya) ada di
/// `importer::SECOND_WORDS` dan dicari lebih dulu (mis. "Nilai Akhir Semester" = SAS, bukan nilai akhir).
const PART_WORDS: [(&str, &str); 15] = [
    ("NILAI HARIAN", "ph"),
    ("PENILAIAN HARIAN", "ph"),
    ("ULANGAN HARIAN", "ph"),
    ("NILAI AKHIR", "final"),
    ("NILAI RAPOR", "final"),
    ("NILAI RAPORT", "final"),
    ("HARIAN", "ph"),
    ("FORMATIF", "ph"),
    ("PH", "ph"),
    ("NH", "ph"),
    ("UH", "ph"),
    ("AKHIR", "final"),
    ("FINAL", "final"),
    ("NA", "final"),
    ("NR", "final"),
];

/// Bagian nilai yang disebut di judul: (frasa yang cocok, bagian). Bagian = "ph", "final",
/// nama nilai kedua ("PTS"/"STS"/"SAS"/"PAS"), atau "second" (kolom "PTS / SAS" template baku).
fn find_part(text: &str) -> Option<(&'static str, &'static str)> {
    let has = |p: &str| text.contains(&format!(" {p} "));
    if has("PTS SAS") {
        return Some(("PTS SAS", "second"));
    }
    crate::importer::SECOND_WORDS
        .iter()
        .chain(PART_WORDS.iter())
        .find(|(p, _)| has(p))
        .map(|(p, part)| (*p, *part))
}

/// Bagian ini nilai kedua (PTS/STS/SAS/PAS)?
fn is_second(part: &str) -> bool {
    SECOND_KINDS.contains(&part)
}
const NOISE: [&str; 9] = ["NILAI", "RATA", "RERATA", "RATA2", "SKOR", "SCORE", "MAPEL", "MATA", "PELAJARAN"];

#[derive(Debug, PartialEq)]
struct HeaderPart {
    part: &'static str,
    /// Kolom per ulangan ("NH 1", "PH2"), bukan rata-rata.
    single: bool,
    /// Kolom rata-rata ("Rata-rata NH").
    average: bool,
    /// Sisa judul sesudah kata bagian dibuang = nama mapel (bisa kosong).
    subject: String,
}

/// "IPA PH" → (ph, "IPA"); "NH 1" → (ph, single); "Rata-rata NH" → (ph, average); "B INDO PTS" → (pts, "B INDO").
fn read_header(h: &str) -> Option<HeaderPart> {
    let words: Vec<String> = h.split_whitespace().map(str::to_string).collect();
    // "PH1" / "NH2" → "PH 1"
    let words: Vec<String> = words
        .into_iter()
        .flat_map(|w| {
            let split = w.find(|c: char| c.is_ascii_digit()).filter(|&i| i > 0 && w[..i].chars().all(|c| c.is_ascii_alphabetic()));
            match split {
                Some(i) => vec![w[..i].to_string(), w[i..].to_string()],
                None => vec![w],
            }
        })
        .collect();
    let text = format!(" {} ", words.join(" "));
    let (phrase, part) = find_part(&text)?;
    let rest = text.replacen(&format!(" {phrase} "), " ", 1);
    let rest_words: Vec<&str> = rest.split_whitespace().collect();
    let single = rest_words.iter().any(|w| w.chars().all(|c| c.is_ascii_digit()) && w.len() <= 2);
    let average = words.iter().any(|w| w.starts_with("RATA") || w == "RERATA" || w == "AVERAGE" || w == "AVG");
    let subject = rest_words
        .iter()
        .filter(|w| !NOISE.contains(w) && !(w.chars().all(|c| c.is_ascii_digit()) && w.len() <= 2))
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    Some(HeaderPart { part, single: single && !average, average, subject })
}

fn is_class_header(h: &str) -> bool {
    matches!(h, "KELAS" | "KLS" | "ROMBEL" | "ROMBEL SAAT INI" | "CLASS" | "ROMBONGAN BELAJAR")
}

fn is_summary(h: &str) -> bool {
    let first = h.split_whitespace().next().unwrap_or("");
    matches!(first, "JUMLAH" | "TOTAL" | "RANKING" | "RANK" | "PERINGKAT" | "KET" | "KETERANGAN" | "DESKRIPSI" | "PREDIKAT" | "CATATAN")
        || matches!(h, "RATA RATA" | "RATA2" | "RERATA" | "AVERAGE")
}

/// Judul satu kolom.
struct ColumnTitle {
    /// Judul yang sudah dinormalkan, dengan judul mapel di atasnya: "IPA PH".
    text: String,
    /// Judul mapel di atasnya persis seperti ditulis ("Seni Tari"); kosong kalau tidak ada.
    top: String,
    /// Kolom-kolom di bawah satu judul mapel punya nomor yang sama.
    group: usize,
}

/// Baris judul tabel: (baris nama mapel, baris judul kolom).
/// - "Nama" digabung dua baris, "IPA" di atas "PH | PTS": (baris "Nama", baris di bawahnya);
/// - "Nama" sebaris dengan "PH | PTS", nama mapel ditulis di baris atasnya: (baris atas, baris "Nama");
/// - satu baris judul saja: (None, baris "Nama").
fn title_rows(subjects: &[SubjectConfig], grid: &Grid, hr: usize, name_col: usize) -> (Option<usize>, usize) {
    if has_sub_header(grid, hr, name_col) {
        return (Some(hr), hr + 1);
    }
    let above = hr.checked_sub(1).filter(|&r| {
        (name_col + 1..grid[r].len()).any(|c| {
            let t = cell_text(&grid[r][c]);
            is_part_title(&header(cell(grid, hr, c))) && (is_subject(&t) || crate::subjects::find(subjects, &t).is_some())
        })
    });
    (above, hr)
}

/// Judul yang hanya menyebut bagian nilai: "PH", "NH 1", "PTS / SAS".
fn is_part_title(h: &str) -> bool {
    read_header(h).is_some_and(|hp| hp.subject.is_empty())
}

/// Judul semua kolom. Nama mapel di atas judul bagian ("IPA" di atas "PH" dan "PTS") berlaku ke kanan sampai nama
/// berikutnya, atau sampai judul bagiannya berulang (PH, PTS, PH, …): itu mapel lain yang namanya belum ditulis.
fn column_titles(grid: &Grid, (top_row, own_row): (Option<usize>, usize), name_col: usize, width: usize) -> Vec<ColumnTitle> {
    let merged_down = top_row.is_some_and(|r| !cell_text(cell(grid, r, name_col)).is_empty());
    let mut group = 0;
    let mut carry = String::new();
    let mut seen: Vec<String> = Vec::new();
    (0..width)
        .map(|c| {
            let own = header(cell(grid, own_row, c));
            let part = c > name_col && is_part_title(&own);
            let mut top = match top_row {
                Some(r) if merged_down || part => cell_text(cell(grid, r, c)),
                _ => String::new(),
            };
            if !top.is_empty() {
                group += 1;
                seen.clear();
                if is_placeholder(&top) {
                    top.clear();
                }
                // "Kelas" digabung ke bawah: judul kolom itu saja, bukan nama mapel untuk kolom di kanannya
                carry = if own.is_empty() { String::new() } else { top.clone() };
            } else if c > name_col && !own.is_empty() {
                if part && starts_over(&seen, &own) {
                    group += 1;
                    seen.clear();
                    carry.clear();
                }
                top = carry.clone();
            }
            if part {
                seen.push(own.clone());
            }
            let text = [normalize_name(&top), own].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            ColumnTitle { text, top, group }
        })
        .collect()
}

/// Isian "Mata pelajaran: IPA" di atas tabel: dalam satu sel, atau label dan isinya di sel sebelahnya.
fn typed_subject(grid: &Grid, hr: usize) -> Option<String> {
    let is_label = |t: &str| matches!(normalize_name(t).as_str(), "MATA PELAJARAN" | "MAPEL" | "NAMA MAPEL" | "MATA PELAJARAN MAPEL" | "BIDANG STUDI" | "SUBJECT");
    let tidy = |t: &str| t.trim().trim_start_matches(':').trim().to_string();
    grid.iter().take(hr).find_map(|row| {
        row.iter().enumerate().find_map(|(c, d)| {
            let t = cell_text(d);
            let value = match t.split_once(':') {
                Some((l, v)) if is_label(l) && !v.trim().is_empty() => tidy(v),
                _ if is_label(&t) => row[c + 1..].iter().map(|d| tidy(&cell_text(d))).find(|t| !t.is_empty())?,
                _ => return None,
            };
            names_something(&value).then_some(value)
        })
    })
}

/// Mapel untuk kolom "PH"/"PTS" yang tidak menyebut mapel: dari nama sheet, judul tabel, atau nama file.
fn subject_around(data: &AppData, grid: &Grid, hr: usize, sheet: &str, file_stem: &str) -> Option<String> {
    let mut texts: Vec<String> = vec![sheet.to_string()];
    texts.extend(grid.iter().take(hr).flat_map(|row| row.iter().map(cell_text)).filter(|t| !t.is_empty()));
    texts.push(file_stem.to_string());
    if let Some(s) = texts.iter().find_map(|t| crate::subjects::mentioned(&data.settings.subjects, t)) {
        return Some(s.source_key.trim().to_string());
    }
    // belum ada di Pengaturan: nama sheet kalau memang nama mapel, atau mapel yang disebut di judul/nama file
    let generic = normalize_name(sheet);
    let looks_generic = generic.starts_with("SHEET") || generic.starts_with("LEMBAR") || generic.contains("NILAI") || generic.contains("REKAP");
    let own = !looks_generic && (is_subject(sheet) || canonical_class(sheet).is_none()) && sheet.chars().count() <= 24 && names_something(sheet);
    let label = if own { Some(sheet.trim().to_string()) } else { texts.iter().find_map(|t| crate::subjects::mentioned_group(t)) }?;
    storage_labels(data, &[label]).pop()
}

/// Nama kelas dari nama sheet atau nama file. Nama mapel bukan kelas: "IPA" ≠ "I-PA".
fn class_name_in(text: &str) -> Option<String> {
    canonical_class(text).filter(|_| !is_subject(text))
}

/// Baris pemisah kelas di dalam tabel: "IX-1", "KELAS IX 1".
fn section_class(text: &str) -> Option<String> {
    class_from_text(text).or_else(|| class_name_in(text).filter(|c| c.contains('-')))
}

fn is_score_value(d: &calamine::Data) -> bool {
    match d {
        calamine::Data::Float(f) => (0.0..=100.0).contains(f),
        calamine::Data::Int(i) => (0..=100).contains(i),
        calamine::Data::String(s) => parse_number(s).is_some_and(|v| (0.0..=100.0).contains(&v)),
        _ => false,
    }
}

// ---------------------------------------------------------------- penebakan

pub fn guess_mapping(data: &AppData, grid: &Grid, sheet: &str, file_stem: &str) -> Option<(ScoreMapping, String)> {
    let (hr, name_col) = (0..grid.len().min(30)).find_map(|r| {
        (0..grid[r].len()).find(|&c| is_name_header(&header(cell(grid, r, c)))).map(|c| (r, c))
    })?;
    let title_rows = title_rows(&data.settings.subjects, grid, hr, name_col);
    let first_data = title_rows.1 + 1;
    let width = grid.iter().skip(hr).take(80).map(|r| r.len()).max().unwrap_or(0);
    let titles = column_titles(grid, title_rows, name_col, width);
    let data_rows: Vec<usize> = (first_data..grid.len())
        .filter(|&r| {
            let n = cell_text(cell(grid, r, name_col));
            !n.is_empty() && !is_footer_row(&n)
        })
        .take(200)
        .collect();

    struct Found {
        sc: ScoreColumn,
        hp: HeaderPart,
        /// Nama mapel di file; kosong kalau tidak ditulis.
        label: String,
        group: usize,
        filled: bool,
    }
    let mut m = ScoreMapping { header_row: first_data - 1, name: Some(name_col), ..Default::default() };
    let mut found: Vec<Found> = Vec::new();
    for c in (0..width).filter(|&c| c != name_col) {
        let h = &titles[c].text;
        if h.is_empty() {
            continue;
        }
        if h.contains("NISN") {
            m.nisn.get_or_insert(c);
            continue;
        }
        if matches!(h.as_str(), "NIS" | "NIPD" | "NO INDUK" | "NOMOR INDUK" | "NIS LOKAL" | "STUDENT ID") || h.contains("INDUK") {
            m.nis.get_or_insert(c);
            continue;
        }
        if is_class_header(h) {
            m.class.get_or_insert(c);
            continue;
        }
        if is_summary(h) {
            continue;
        }
        let Some(hp) = read_header(h) else { continue };
        // isinya harus angka 0–100 (atau kosong)
        let vals: Vec<&calamine::Data> = data_rows.iter().map(|&r| cell(grid, r, c)).filter(|d| !cell_text(d).is_empty()).collect();
        let numeric = vals.iter().filter(|d| is_score_value(d) || cell_text(d) == "-").count();
        if !vals.is_empty() && numeric * 10 < vals.len() * 7 {
            continue;
        }
        let top = titles[c].top.trim();
        let label = if normalize_name(top) == hp.subject { top.to_string() } else { hp.subject.clone() };
        found.push(Found {
            sc: ScoreColumn { col: c, subject: String::new(), part: hp.part.to_string() },
            label: if names_something(&label) { label } else { String::new() },
            group: titles[c].group,
            filled: !vals.is_empty(),
            hp,
        });
    }
    // mapel yang belum ada nilainya sama sekali (kotak template yang tidak dipakai) tidak ikut
    let of = |f: &Found| if f.label.is_empty() { format!("#{}", f.group) } else { canonical_key(&f.label) };
    let filled: HashSet<String> = found.iter().filter(|f| f.filled).map(of).collect();
    let single = found.iter().map(of).collect::<HashSet<_>>().len() == 1;
    found.retain(|f| filled.contains(&of(f)) || single || (filled.is_empty() && !f.label.is_empty()));

    // judul di file → mapel di Pengaturan
    let mut labels: Vec<String> = Vec::new();
    for f in found.iter().filter(|f| !f.label.is_empty()) {
        if !labels.contains(&f.label) {
            labels.push(f.label.clone());
        }
    }
    let stored = storage_labels(data, &labels);
    let typed = typed_subject(grid, hr).and_then(|t| storage_labels(data, &[t]).pop());
    let unlabelled = match typed {
        Some(t) => Some(t),
        None if labels.is_empty() => subject_around(data, grid, hr, sheet, file_stem),
        None => None,
    }
    .filter(|t| !stored.iter().any(|s| canonical_key(s) == canonical_key(t)));
    // nama di luar tabel hanya untuk kelompok tanpa nama yang pertama; kelompok berikutnya mapel lain → ditanyakan
    let first_group = found.iter().find(|f| f.label.is_empty()).map(|f| f.group);
    for f in &mut found {
        f.sc.subject = match labels.iter().position(|l| *l == f.label) {
            Some(i) => stored[i].clone(),
            None if Some(f.group) == first_group => unlabelled.clone().unwrap_or_default(),
            None => String::new(),
        };
    }

    // kolom "PTS / SAS" (template baku) = nilai kedua yang dipakai di Pengaturan
    let current = data.settings.grading.second().to_uppercase();
    let second_part = SECOND_KINDS.iter().copied().find(|k| *k == current).unwrap_or("PTS");
    for f in found.iter_mut().filter(|f| f.sc.part == "second") {
        f.sc.part = second_part.into();
        f.hp.part = second_part;
    }
    // per mapel: kolom rata-rata menggantikan kolom per ulangan; nilai akhir hanya dipakai
    // kalau tidak ada PH/PTS (supaya rumus bobot di Pengaturan tetap berlaku)
    let same = |a: &Found, b: &Found| if a.sc.subject.is_empty() { b.sc.subject.is_empty() && a.group == b.group } else { a.sc.subject == b.sc.subject };
    m.scores = found
        .iter()
        .filter(|f| {
            let mut mine = found.iter().filter(|o| same(f, o));
            if f.hp.single && mine.clone().any(|o| o.sc.part == f.sc.part && !o.hp.single) {
                return false;
            }
            !(f.sc.part == "final" && mine.any(|o| o.sc.part == "ph" || is_second(&o.sc.part)))
        })
        .map(|f| f.sc.clone())
        .collect();

    // kelas: kolom → baris pemisah kelas di tabel → judul di atas tabel → nama sheet → nama file
    let mut source = String::new();
    let has_sections = data_rows.is_empty()
        || (first_data..grid.len()).any(|r| {
            cell_text(cell(grid, r, name_col)).is_empty() && section_class(&cell_text(cell(grid, r, 0))).is_some()
        });
    if m.class.is_some() {
        source = "kolom kelas".into();
    } else if has_sections && !data_rows.is_empty() {
        source = "judul kelas di tabel".into();
    } else if let Some(c) = (0..hr).flat_map(|r| grid[r].iter()).find_map(|d| class_from_text(&cell_text(d))) {
        m.default_class = c;
        source = "judul tabel".into();
    } else if let Some(c) = class_name_in(sheet).filter(|_| sheet.trim().chars().count() <= 8).or_else(|| class_from_text(sheet)) {
        m.default_class = c;
        source = "nama sheet".into();
    } else if let Some(c) = class_from_text(file_stem).or_else(|| class_name_in(file_stem)) {
        m.default_class = c;
        source = "nama file".into();
    }
    if !m.default_class.is_empty() {
        m.default_class = resolve_class(&known_classes(data), &m.default_class);
    }
    Some((m, source))
}

// ---------------------------------------------------------------- pembacaan

struct ParsedRow {
    row: usize,
    name: String,
    nis: String,
    nisn: String,
    class_name: String,
    /// (mapel, bagian) → nilai (sudah dirata-rata kalau beberapa kolom).
    values: Vec<((String, String), Option<f64>)>,
}

/// Mapel+bagian unik dari pilihan kolom, urut kemunculan.
fn groups(m: &ScoreMapping) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for sc in m.scores.iter().filter(|s| !s.subject.trim().is_empty()) {
        let k = (sc.subject.trim().to_string(), sc.part.clone());
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// Nama bagian nilai untuk pesan, mis. "PH", "PTS", "Nilai akhir".
fn part_label(p: &str) -> String {
    match p {
        "ph" => "PH".into(),
        "final" => "Nilai akhir".into(),
        kind => kind.to_string(),
    }
}

/// Nama nilai kedua di kolom-kolom yang dipilih, urut kemunculan.
fn mapped_second_kinds(m: &ScoreMapping) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sc in m.scores.iter().filter(|s| is_second(&s.part)) {
        if !out.contains(&sc.part) {
            out.push(sc.part.clone());
        }
    }
    out
}

/// Pemetaan yang benar-benar diimpor: kolom nilai kedua selain `used` tidak ikut.
fn only_used_second(m: &ScoreMapping, used: Option<&str>) -> ScoreMapping {
    let mut out = m.clone();
    out.scores.retain(|s| !is_second(&s.part) || Some(s.part.as_str()) == used);
    out
}

/// Baca nilai sesuai pemetaan yang sudah lengkap.
fn parse_rows(grid: &Grid, m: &ScoreMapping, g: &GradingConfig) -> Result<(Vec<ParsedRow>, Vec<String>), String> {
    let blank: Vec<usize> = m.scores.iter().filter(|s| s.subject.trim().is_empty()).map(|s| s.col).collect();
    if !blank.is_empty() {
        return Err(format!("Pilih dulu mapel untuk kolom {}", letters(&blank)));
    }
    if groups(m).is_empty() {
        return Err(format!("Pilih minimal satu kolom nilai (mapel · PH / {} / Nilai akhir)", g.second()));
    }
    read_rows(grid, m)
}

/// "H", "H dan I", "H, I, dan J".
fn letters(cols: &[usize]) -> String {
    let l: Vec<String> = cols.iter().map(|c| col_letter(*c)).collect();
    match l.as_slice() {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} dan {b}"),
        [head @ .., last] => format!("{}, dan {last}", head.join(", ")),
    }
}

/// Baris siswa beserta nilai dari kolom yang mapelnya sudah diketahui.
fn read_rows(grid: &Grid, m: &ScoreMapping) -> Result<(Vec<ParsedRow>, Vec<String>), String> {
    let name_col = m.name.ok_or("Pilih kolom Nama dulu")?;
    let keys = groups(m);
    let mut section: Option<String> = None;
    let mut rows = Vec::new();
    let mut invalid = Vec::new();
    for r in m.header_row + 1..grid.len() {
        let name = cell_text(cell(grid, r, name_col)).split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            let first = cell(grid, r, 0);
            if matches!(first, calamine::Data::String(_)) {
                if let Some(c) = section_class(&cell_text(first)) {
                    section = Some(c);
                }
            }
            continue;
        }
        if is_footer_row(&name) || is_name_header(&normalize_name(&name)) || name.chars().filter(|c| c.is_alphabetic()).count() < 2 {
            continue;
        }
        let mut values = Vec::new();
        for k in &keys {
            let mut got: Vec<f64> = Vec::new();
            for sc in m.scores.iter().filter(|s| s.subject.trim() == k.0 && s.part == k.1) {
                let d = cell(grid, r, sc.col);
                let t = cell_text(d);
                if t.is_empty() || t == "-" || t == "–" {
                    continue;
                }
                let v = match d {
                    calamine::Data::Float(f) => Some(*f),
                    calamine::Data::Int(i) => Some(*i as f64),
                    _ => parse_number(&t),
                };
                match v {
                    Some(v) if (0.0..=100.0).contains(&v) => got.push(v),
                    _ => invalid.push(format!("Baris {} ({name}), {} {}: \"{t}\"", r + 1, k.0, part_label(&k.1))),
                }
            }
            let avg = (!got.is_empty()).then(|| {
                let a = got.iter().sum::<f64>() / got.len() as f64;
                (a * 100.0).round() / 100.0
            });
            values.push((k.clone(), avg));
        }
        let class_name = m
            .class
            .map(|c| cell_text(cell(grid, r, c)))
            .filter(|t| !t.is_empty())
            .map(|t| tidy_class(&t))
            .or_else(|| section.clone())
            .unwrap_or_else(|| m.default_class.trim().to_string());
        rows.push(ParsedRow {
            row: r + 1,
            name,
            nis: m.nis.map(|c| cell_text(cell(grid, r, c))).unwrap_or_default(),
            nisn: m.nisn.map(|c| format_nisn(cell(grid, r, c))).unwrap_or_default(),
            class_name,
            values,
        });
    }
    if rows.is_empty() {
        return Err("Tidak ada baris siswa di bawah judul kolom".into());
    }
    Ok((rows, invalid))
}

fn subject_choices(data: &AppData, m: &ScoreMapping) -> Vec<SubjectChoice> {
    let mut out: Vec<SubjectChoice> = data
        .settings
        .subjects
        .iter()
        .filter(|s| !s.source_key.trim().is_empty())
        .map(|s| SubjectChoice { key: s.source_key.clone(), name: s.name.clone(), on_report: true })
        .collect();
    let extra = crate::subjects::off_report_labels(data).into_iter().chain(m.scores.iter().map(|s| s.subject.clone()));
    for k in extra {
        if !k.trim().is_empty() && !out.iter().any(|c| canonical_key(&c.key) == canonical_key(&k)) {
            out.push(SubjectChoice { name: k.clone(), key: k, on_report: false });
        }
    }
    out
}

pub fn inspect(data: &AppData, path: &Path, sheet: &str, mapping: Option<ScoreMapping>, second: Option<&str>) -> Result<ScorePreview, String> {
    let grid = read_grid(path, sheet)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let (m, class_source) = match mapping {
        Some(m) => (m, String::new()),
        None => guess_mapping(data, &grid, sheet, &stem)
            .ok_or("Kolom Nama tidak ditemukan di sheet ini. Pastikan ada judul kolom \"Nama\" / \"Nama Siswa\".")?,
    };
    let hr = m.header_row.min(grid.len().saturating_sub(1));
    let width = grid.iter().skip(hr.saturating_sub(1)).take(80).map(|r| r.len()).max().unwrap_or(0);
    let name_col = m.name.unwrap_or(0);
    let name_row = if hr > 0 && cell_text(cell(&grid, hr, name_col)).is_empty() { hr - 1 } else { hr };
    let heads = column_titles(&grid, title_rows(&data.settings.subjects, &grid, name_row, name_col), name_col, width);
    let columns = (0..width)
        .map(|c| {
            let mut titles: Vec<String> =
                (hr.saturating_sub(1)..=hr).map(|r| cell_text(cell(&grid, r, c))).filter(|t| !t.is_empty() && !is_placeholder(t)).collect();
            // nama mapel yang digabung di atas beberapa kolom ditampilkan di semuanya ("IPA / PTS")
            if titles.len() == 1 && !heads[c].top.is_empty() && titles[0] != heads[c].top {
                titles.insert(0, heads[c].top.clone());
            }
            let samples = (hr + 1..grid.len())
                .map(|r| cell_text(cell(&grid, r, c)))
                .filter(|t| !t.is_empty())
                .take(3)
                .map(|t| t.chars().take(24).collect())
                .collect();
            ColumnInfo { index: c, letter: col_letter(c), header: titles.join(" / "), samples }
        })
        .collect();
    let subjects = subject_choices(data, &m);
    let second_kinds = mapped_second_kinds(&m);
    let second_used = crate::model::choose_second(&second_kinds, second, data.settings.grading.second());
    let mut unnamed: Vec<(usize, UnnamedColumns)> = Vec::new();
    for sc in m.scores.iter().filter(|s| s.subject.trim().is_empty()) {
        let group = heads.get(sc.col).map(|h| h.group).unwrap_or(0);
        match unnamed.iter_mut().find(|(g, _)| *g == group) {
            Some((_, u)) => u.cols.push(sc.col),
            None => unnamed.push((group, UnnamedColumns { cols: vec![sc.col], letters: String::new() })),
        }
    }
    let unnamed: Vec<UnnamedColumns> = unnamed.into_iter().map(|(_, u)| UnnamedColumns { letters: letters(&u.cols), ..u }).collect();
    let used = only_used_second(&m, second_used.as_deref());
    let keys = groups(&used);
    let name_of = |k: &str| subjects.iter().find(|s| s.key == k).map(|s| s.name.clone()).unwrap_or_else(|| k.to_string());
    let parts = keys.iter().map(|(s, p)| format!("{} · {}", name_of(s), part_label(p))).collect();
    let mut warnings = Vec::new();
    if keys.is_empty() && unnamed.is_empty() {
        warnings.push("Belum ada kolom nilai yang terisi. Isi dulu nilainya di Excel, atau pilih kolomnya di tabel \"Kolom nilai\".".to_string());
    }
    let (rows, invalid) = match read_rows(&grid, &used) {
        Ok(x) => x,
        Err(e) => {
            return Ok(ScorePreview {
                columns,
                mapping: m,
                subjects,
                parts,
                class_source,
                total: 0,
                rows: vec![],
                classes: vec![],
                warnings: vec![e],
                second_kinds,
                second_used,
                unnamed,
            })
        }
    };
    if !invalid.is_empty() {
        warnings.push(format!("{} isian bukan angka 0–100 dan akan dilewati, mis. {}", invalid.len(), invalid[0]));
    }
    let mut off_report: Vec<&str> = Vec::new();
    for (key, _) in &keys {
        if !off_report.contains(&key.as_str()) && !subjects.iter().any(|c| c.key == *key && c.on_report) {
            off_report.push(key);
        }
    }
    if !off_report.is_empty() {
        warnings.push(format!(
            "Mapel {} belum ada di Pengaturan → Mapel, jadi nilainya disimpan tapi belum tercetak di rapor.",
            off_report.join(", ")
        ));
    }
    let known = known_classes(data);
    Ok(ScorePreview {
        columns,
        subjects,
        parts,
        class_source,
        total: rows.len(),
        classes: count_classes(rows.iter().map(|r| resolve_class(&known, &r.class_name))),
        rows: rows
            .iter()
            .take(8)
            .map(|r| PreviewRow {
                row: r.row,
                name: r.name.clone(),
                class_name: resolve_class(&known, &r.class_name),
                values: r.values.iter().map(|(_, v)| v.map(fmt_num).unwrap_or_default()).collect(),
            })
            .collect(),
        mapping: m,
        warnings,
        second_kinds,
        second_used,
        unnamed,
    })
}

// ---------------------------------------------------------------- penerapan

fn apply_rows(data: &mut AppData, rows: Vec<ParsedRow>, invalid: Vec<String>, classes: &[String]) -> Result<FlexScoreReport, String> {
    if classes.is_empty() {
        return Err("Pilih minimal satu kelas".into());
    }
    let known = known_classes(data);
    let chosen: Vec<String> = classes.iter().map(|c| resolve_class(&known, c)).collect();
    let mut report = FlexScoreReport { rows_read: rows.len(), invalid, ..Default::default() };

    let mut by_class: BTreeMap<String, Vec<ParsedRow>> = BTreeMap::new();
    for mut row in rows {
        row.class_name = resolve_class(&known, &row.class_name);
        if !row.class_name.is_empty() && !chosen.contains(&row.class_name) {
            report.unmatched.push(Unmatched {
                class_name: row.class_name.clone(),
                name: row.name,
                reason: "Kelasnya tidak dipilih / tidak ada di data siswa".into(),
            });
            continue;
        }
        by_class.entry(row.class_name.clone()).or_default().push(row);
    }

    for (class_key, rows) in by_class {
        let idx: Vec<usize> = (0..data.students.len())
            .filter(|&i| {
                let c = &data.students[i].class_name;
                if class_key.is_empty() { chosen.contains(c) } else { *c == class_key }
            })
            .collect();
        // NISN / NIS dulu, sisanya lewat nama
        let mut resolved: Vec<Option<(usize, MatchKind)>> = rows
            .iter()
            .map(|r| {
                idx.iter()
                    .position(|&i| {
                        let s = &data.students[i];
                        (!r.nisn.is_empty() && s.nisn == r.nisn) || (!r.nis.is_empty() && s.nis == r.nis)
                    })
                    .map(|p| (p, MatchKind::Exact))
            })
            .collect();
        let taken: HashSet<usize> = resolved.iter().flatten().map(|(p, _)| *p).collect();
        let free: Vec<usize> = (0..idx.len()).filter(|p| !taken.contains(p)).collect();
        let pending: Vec<usize> = (0..rows.len()).filter(|&i| resolved[i].is_none()).collect();
        let queries: Vec<String> = pending.iter().map(|&i| rows[i].name.clone()).collect();
        let cand: Vec<String> = free.iter().map(|&p| data.students[idx[p]].name.clone()).collect();
        for (qi, m) in pending.iter().zip(match_names(&queries, &cand)) {
            resolved[*qi] = m.map(|(ci, kind)| (free[ci], kind));
        }

        for (row, m) in rows.into_iter().zip(resolved) {
            let Some((p, kind)) = m else {
                // namanya persis ada di kelas lain? sebutkan, supaya mudah dibetulkan
                let norm = normalize_name(&row.name);
                let elsewhere: Vec<String> = data
                    .students
                    .iter()
                    .filter(|s| normalize_name(&s.name) == norm && !idx.iter().any(|&i| data.students[i].id == s.id))
                    .map(|s| s.class_name.clone())
                    .collect();
                report.unmatched.push(Unmatched {
                    class_name: if class_key.is_empty() { chosen.join(", ") } else { class_key.clone() },
                    name: row.name,
                    reason: if !elsewhere.is_empty() {
                        format!("Di data siswa ada di kelas {} — centang kelas itu, atau periksa kelas di file", elsewhere.join(", "))
                    } else if idx.is_empty() {
                        "Kelas ini belum ada di data siswa".into()
                    } else {
                        "Nama tidak ditemukan di data siswa".into()
                    },
                });
                continue;
            };
            let s = &mut data.students[idx[p]];
            report.matched += 1;
            if kind != MatchKind::Exact {
                report.approximate.push(ApproxMatch {
                    class_name: s.class_name.clone(),
                    from_name: row.name.clone(),
                    to_name: s.name.clone(),
                    kind,
                });
            }
            let name = s.name.clone();
            for ((subject, part), v) in row.values {
                let Some(v) = v else { continue };
                let entry: &mut ScoreEntry = s.scores.entry(canonical_key(&subject)).or_default();
                let slot = match part.as_str() {
                    "ph" => &mut entry.ph,
                    "final" => &mut entry.manual,
                    kind => entry.slot_mut(kind),
                };
                match *slot {
                    Some(old) if (old - v).abs() < 1e-9 => report.unchanged += 1,
                    old => {
                        if let Some(old) = old {
                            report.overwritten.push(format!("{name}: {subject} {} {} → {}", part_label(&part), fmt_num(old), fmt_num(v)));
                        }
                        *slot = Some(v);
                        report.values_set += 1;
                    }
                }
                if !report.subjects.contains(&subject) {
                    report.subjects.push(subject.clone());
                }
            }
        }
    }
    for sub in &report.subjects {
        if !data.score_columns.iter().any(|c| canonical_key(c) == canonical_key(sub)) {
            data.score_columns.push(sub.clone());
        }
    }
    Ok(report)
}

/// Impor nilai sesuai pemetaan. Nilai kedua: hanya kolom dengan nama yang dipakai (`second`, atau
/// satu-satunya di file); "Nilai kedua" di Pengaturan ikut berganti ke nama itu.
pub fn import(
    data: &mut AppData,
    path: &Path,
    sheet: &str,
    mapping: &ScoreMapping,
    classes: &[String],
    second: Option<&str>,
) -> Result<FlexScoreReport, String> {
    let grid = read_grid(path, sheet)?;
    let current = data.settings.grading.second().to_uppercase();
    let used = crate::model::choose_second(&mapped_second_kinds(mapping), second, &current);
    let mapping = only_used_second(mapping, used.as_deref());
    let (rows, invalid) = parse_rows(&grid, &mapping, &data.settings.grading)?;
    let mut report = apply_rows(data, rows, invalid, classes)?;
    crate::subjects::relink(data);
    if let Some(k) = &used {
        if *k != current {
            data.settings.grading.second_label = k.clone();
            report.second_previous = Some(current);
        }
    }
    report.second_label = used;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Student;
    use calamine::Data;

    fn s(v: &str) -> Data {
        Data::String(v.into())
    }
    fn n(v: f64) -> Data {
        Data::Float(v)
    }

    fn data() -> AppData {
        let mut d = AppData::default();
        let mk = |id: &str, name: &str, class: &str, nisn: &str| Student {
            id: id.into(),
            name: name.into(),
            class_name: class.into(),
            nisn: nisn.into(),
            ..Default::default()
        };
        d.students = vec![
            mk("1", "Made Dewi Lestari", "IX-1", "0091234561"),
            mk("2", "I Gede Arya Pratama", "IX-1", ""),
            mk("3", "Kadek Citra", "IX-2", ""),
        ];
        d
    }

    #[test]
    fn header_words() {
        let hp = read_header("IPA PH").unwrap();
        assert_eq!((hp.part, hp.subject.as_str(), hp.single), ("ph", "IPA", false));
        let hp = read_header("B INDO PTS").unwrap();
        assert_eq!((hp.part, hp.subject.as_str()), ("PTS", "B INDO"));
        let hp = read_header("NH1").unwrap();
        assert_eq!((hp.part, hp.single, hp.subject.as_str()), ("ph", true, ""));
        let hp = read_header("RATA RATA NH").unwrap();
        assert_eq!((hp.part, hp.average, hp.subject.as_str()), ("ph", true, ""));
        assert_eq!(read_header("NILAI AKHIR").unwrap().part, "final");
        assert_eq!(read_header("MATEMATIKA SUMATIF TENGAH SEMESTER").unwrap().subject, "MATEMATIKA");
        assert!(read_header("NAMA AYAH").is_none());
    }

    #[test]
    fn one_header_row_with_subject_and_part() {
        let d = data();
        let g: Grid = vec![
            vec![s("No"), s("Nama"), s("IPA PH"), s("IPA PTS"), s("B.Indo PH"), s("B.Indo PTS"), s("Jumlah")],
            vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0), s("85,5"), n(86.0), n(349.5)],
            vec![n(2.0), s("I Gede Arya Pratama"), n(92.0), s("-"), n(91.0), n(90.0), n(273.0)],
        ];
        let (m, src) = guess_mapping(&d, &g, "IX-1", "nilai").unwrap();
        assert_eq!(m.scores.len(), 4, "{m:?}");
        assert_eq!(m.scores[2], ScoreColumn { col: 4, subject: "B. INDO".into(), part: "ph".into() }, "judul setara dengan mapel Pengaturan");
        assert_eq!((m.default_class.as_str(), src.as_str()), ("IX-1", "nama sheet"));
        let (rows, invalid) = parse_rows(&g, &m, &GradingConfig::default()).unwrap();
        assert!(invalid.is_empty());
        assert_eq!(rows[0].values[2].1, Some(85.5));
        assert_eq!(rows[1].values[1].1, None, "\"-\" = kosong");
    }

    #[test]
    fn pts_and_sas_columns_are_kept_apart() {
        let g: Grid = vec![
            vec![s("No"), s("Nama Siswa"), s("IPA PH"), s("IPA PTS"), s("IPA Sumatif Akhir Semester")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(70.0), n(90.0)],
        ];
        let (m, _) = guess_mapping(&data(), &g, "IX-1", "").unwrap();
        let parts: Vec<(usize, &str)> = m.scores.iter().map(|c| (c.col, c.part.as_str())).collect();
        assert_eq!(parts, [(2, "ph"), (3, "PTS"), (4, "SAS")]);
        let mut d = data();
        import_rows_for_test(&mut d, &g, &m);
        let e = d.students[0].scores.values().next().unwrap().clone();
        assert_eq!((e.ph, e.pts, e.sas), (Some(80.0), Some(70.0), Some(90.0)));
        // nilai kedua mengikuti Pengaturan
        let mut cfg = GradingConfig::default();
        assert_eq!(e.second(&cfg), Some(70.0));
        cfg.second_label = "PAS".into();
        assert_eq!(e.second(&cfg), Some(90.0));
    }

    #[test]
    fn pts_only_file_leaves_pas_empty() {
        // Pengaturan = PAS, file hanya punya PH dan PTS → PAS tetap kosong (tidak diisi nilai PTS)
        let g: Grid = vec![
            vec![s("No"), s("Nama Siswa"), s("IPA PH"), s("IPA PTS")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(70.0)],
        ];
        let mut d = data();
        d.settings.grading.second_label = "PAS".into();
        let (m, _) = guess_mapping(&d, &g, "IX-1", "").unwrap();
        import_rows_for_test(&mut d, &g, &m);
        let e = d.students[0].scores.values().next().unwrap().clone();
        assert_eq!((e.pts, e.second(&d.settings.grading)), (Some(70.0), None));
        let r = crate::grading::resolve_subject(Some(&e), &d.settings.grading);
        assert!(r.message.contains("PAS"), "{}", r.message);
    }

    #[test]
    fn standard_template_column_follows_the_setting() {
        assert_eq!(read_header("PTS SAS").unwrap().part, "second");
        assert_eq!(read_header("PTS SAS").unwrap().subject, "");
        let g: Grid = vec![
            vec![s("No"), s("Nama Siswa"), s("IPA PH"), s("IPA PTS / SAS")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(90.0)],
        ];
        let (m, _) = guess_mapping(&data(), &g, "IX-1", "").unwrap();
        assert_eq!(m.scores[1].part, "PTS");
        let mut d = data();
        d.settings.grading.second_label = "SAS".into();
        let (m, _) = guess_mapping(&d, &g, "IX-1", "").unwrap();
        assert_eq!(m.scores[1].part, "SAS");
    }

    fn import_rows_for_test(d: &mut AppData, g: &Grid, m: &ScoreMapping) -> FlexScoreReport {
        let (rows, invalid) = parse_rows(g, m, &d.settings.grading.clone()).unwrap();
        apply_rows(d, rows, invalid, &["IX-1".to_string()]).unwrap()
    }

    #[test]
    fn sheet_per_subject_with_several_daily_scores() {
        let d = data();
        let g: Grid = vec![
            vec![s("DAFTAR NILAI KELAS IX-1")],
            vec![s("No"), s("Nama Siswa"), s("NH 1"), s("NH 2"), s("NH 3"), s("PTS"), s("Nilai Akhir")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(90.0), Data::Empty, n(88.0), n(86.0)],
        ];
        let (m, src) = guess_mapping(&d, &g, "IPA", "").unwrap();
        // NH 1..3 dirata-rata, nilai akhir tidak dipakai karena ada PH/PTS
        assert_eq!(m.scores.iter().filter(|c| c.part == "ph").count(), 3);
        assert!(m.scores.iter().all(|c| c.subject == "IPA" && c.part != "final"), "{m:?}");
        assert_eq!((m.default_class.as_str(), src.as_str()), ("IX-1", "judul tabel"));
        let (rows, _) = parse_rows(&g, &m, &GradingConfig::default()).unwrap();
        assert_eq!(rows[0].values, vec![(("IPA".into(), "ph".into()), Some(85.0)), (("IPA".into(), "PTS".into()), Some(88.0))]);

        // ada kolom rata-rata → kolom per ulangan diabaikan
        let g: Grid = vec![
            vec![s("No"), s("Nama"), s("NH1"), s("NH2"), s("Rata-rata NH"), s("STS")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(90.0), n(85.0), n(88.0)],
        ];
        let (m, _) = guess_mapping(&d, &g, "Matematika", "").unwrap();
        assert_eq!(m.scores.iter().map(|c| c.col).collect::<Vec<_>>(), vec![4, 5]);
        assert_eq!(m.scores[0].subject, "Matematika", "mapel di luar Pengaturan diambil dari nama sheet");
    }

    #[test]
    fn school_recap_layout_and_class_sections() {
        let d = data();
        let g: Grid = vec![
            vec![s("NO"), s("NAMA SISWA"), s("IPA"), Data::Empty],
            vec![Data::Empty, Data::Empty, s("PH"), s("PTS")],
            vec![s("IX-1")],
            vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0)],
            vec![s("IX-2")],
            vec![n(1.0), s("Kadek Citra"), n(70.0), n(75.0)],
        ];
        let (m, src) = guess_mapping(&d, &g, "Rekap", "").unwrap();
        assert_eq!(m.scores, vec![
            ScoreColumn { col: 2, subject: "IPA".into(), part: "ph".into() },
            ScoreColumn { col: 3, subject: "IPA".into(), part: "PTS".into() },
        ]);
        assert_eq!(src, "judul kelas di tabel");
        let (rows, _) = parse_rows(&g, &m, &GradingConfig::default()).unwrap();
        assert_eq!(rows.iter().map(|r| r.class_name.as_str()).collect::<Vec<_>>(), ["IX-1", "IX-2"]);
    }

    #[test]
    fn apply_matches_by_nisn_and_name_reports_overwrites_and_keeps_empty() {
        let mut d = data();
        d.students[1].scores.insert("IPA".into(), ScoreEntry { ph: Some(70.0), pts: Some(75.0), manual: None, sas: None });
        let m = ScoreMapping {
            header_row: 0,
            name: Some(0),
            nisn: Some(1),
            class: Some(2),
            scores: vec![ScoreColumn { col: 3, subject: "IPA".into(), part: "ph".into() }, ScoreColumn { col: 4, subject: "IPA".into(), part: "PTS".into() }],
            ..Default::default()
        };
        let g: Grid = vec![
            vec![s("Nama"), s("NISN"), s("Kelas"), s("PH"), s("PTS")],
            vec![s("Dewi"), n(91234561.0), s("9.1"), n(88.0), n(90.0)], // NISN tanpa nol depan, kelas "9.1"
            vec![s("I GEDE ARYA P."), Data::Empty, s("IX-1"), n(80.0), Data::Empty],
            vec![s("Kadek Citra"), Data::Empty, s("IX-2"), n(99.0), Data::Empty],
        ];
        let (rows, invalid) = parse_rows(&g, &m, &GradingConfig::default()).unwrap();
        let r = apply_rows(&mut d, rows, invalid, &["IX-1".into()]).unwrap();
        assert_eq!(r.matched, 2);
        assert_eq!(r.values_set, 3);
        assert_eq!(r.overwritten, ["I Gede Arya Pratama: IPA PH 70 → 80"]);
        assert_eq!(r.unmatched.len(), 1, "IX-2 tidak dipilih");
        assert_eq!(d.students[0].scores["IPA"].ph, Some(88.0));
        assert_eq!(d.students[1].scores["IPA"].pts, Some(75.0), "sel kosong tidak menghapus");
        assert_eq!(d.students[2].scores.get("IPA"), None);
    }

    fn mapped(m: &ScoreMapping) -> Vec<(usize, &str, &str)> {
        m.scores.iter().map(|c| (c.col, c.subject.as_str(), c.part.as_str())).collect()
    }

    /// "Sumber nilai" Bahasa Indonesia diisi dengan cara yang berbeda-beda.
    fn data_with_source(source: &str) -> AppData {
        let mut d = data();
        d.settings.subjects.iter_mut().find(|x| x.name.contains("Indonesia")).unwrap().source_key = source.into();
        d
    }

    #[test]
    fn bahasa_indonesia_is_found_however_the_source_and_the_column_are_written() {
        let spellings = ["B. INDO", "bahasa Indo", "Indo", "Indonesia", "Bahasa Indonesia", "Bhs. Indonesia"];
        for source in spellings {
            let d = data_with_source(source);
            for title in spellings {
                // nama mapel di atas PH & PTS
                let g: Grid = vec![
                    vec![s("No"), s("Nama"), s(title), Data::Empty],
                    vec![Data::Empty, Data::Empty, s("PH"), s("PTS")],
                    vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0)],
                ];
                let (m, _) = guess_mapping(&d, &g, "Nilai", "").unwrap();
                assert_eq!(mapped(&m), [(2, source, "ph"), (3, source, "PTS")], "sumber {source:?}, judul {title:?}");
                // judul satu baris
                let g: Grid = vec![
                    vec![s("No"), s("Nama"), s(&format!("{title} PH")), s(&format!("{title} PTS"))],
                    vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0)],
                ];
                let (m, _) = guess_mapping(&d, &g, "Nilai", "").unwrap();
                assert_eq!(mapped(&m), [(2, source, "ph"), (3, source, "PTS")], "sumber {source:?}, judul {title:?}");
                // nama mapel di nama sheet, di nama file, dan di kotak "Mata pelajaran"
                let plain = |top: Vec<Data>| -> Grid {
                    vec![top, vec![s("No"), s("Nama"), s("PH"), s("PTS")], vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0)]]
                };
                for (g, sheet, file) in [
                    (plain(vec![]), title, "nilai"),
                    (plain(vec![]), "Sheet1", title),
                    (plain(vec![s("Mata pelajaran:"), s(title)]), "IPA", "nilai matematika"),
                    (plain(vec![s(&format!("Mapel : {title}"))]), "Sheet1", "nilai"),
                ] {
                    let (m, _) = guess_mapping(&d, &g, sheet, file).unwrap();
                    assert_eq!(mapped(&m), [(2, source, "ph"), (3, source, "PTS")], "sumber {source:?}, sheet {sheet:?}, file {file:?}");
                }
            }
        }
    }

    #[test]
    fn sheet_named_after_a_subject_is_not_a_class() {
        let g: Grid = vec![vec![s("No"), s("Nama"), s("PH"), s("PTS")], vec![n(1.0), s("Made Dewi Lestari"), n(88.0), n(90.0)]];
        let (m, _) = guess_mapping(&data(), &g, "IPA", "Nilai IX-1").unwrap();
        assert_eq!((m.scores[0].subject.as_str(), m.default_class.as_str()), ("IPA", ""), "bukan kelas \"I-PA\"");
        let (m, src) = guess_mapping(&data(), &g, "IX-1", "IPA").unwrap();
        assert_eq!((m.scores[0].subject.as_str(), m.default_class.as_str(), src.as_str()), ("IPA", "IX-1", "nama sheet"));
    }

    #[test]
    fn several_subjects_side_by_side_and_unnamed_ones_are_asked() {
        let e = || Data::Empty;
        let row = |v: &[f64]| [vec![n(1.0), s("Made Dewi Lestari"), s("IX-1")], v.iter().map(|x| n(*x)).collect()].concat();
        // IPA | (belum ditulis) | MAT | (kotak template yang tidak dipakai)
        let g: Grid = vec![
            vec![s("No"), s("Nama"), s("Kelas"), s("IPA"), e(), s("Tulis nama mapel"), e(), s("Matematika"), e(), s("Tulis nama mapel"), e()],
            vec![e(), e(), e(), s("PH"), s("PTS"), s("PH"), s("PTS"), s("PH"), s("PTS"), s("PH"), s("PTS")],
            row(&[80.0, 81.0, 82.0, 83.0, 84.0, 85.0]),
        ];
        let (m, _) = guess_mapping(&data(), &g, "Nilai mapel", "nilai IPA").unwrap();
        assert_eq!(
            mapped(&m),
            [(3, "IPA", "ph"), (4, "IPA", "PTS"), (5, "", "ph"), (6, "", "PTS"), (7, "Matematika", "ph"), (8, "Matematika", "PTS")]
        );
        let err = parse_rows(&g, &m, &GradingConfig::default()).err().unwrap();
        assert!(err.contains("kolom F dan G"), "{err}");

        // kotak yang dikosongkan guru: nilainya tidak ikut ke mapel di kirinya, dan judul "Kelas" bukan nama mapel
        let g: Grid = vec![
            vec![s("No"), s("Nama"), s("Kelas"), e(), e(), s("IPA"), e(), e(), e()],
            vec![e(), e(), e(), s("PH"), s("PTS"), s("PH"), s("PTS"), s("PH"), s("PTS")],
            row(&[70.0, 71.0, 80.0, 81.0, 90.0, 91.0]),
        ];
        let (m, _) = guess_mapping(&data(), &g, "Nilai mapel", "").unwrap();
        assert_eq!(mapped(&m), [(3, "", "ph"), (4, "", "PTS"), (5, "IPA", "ph"), (6, "IPA", "PTS"), (7, "", "ph"), (8, "", "PTS")]);
        assert_eq!(m.class, Some(2));
    }

    #[test]
    fn subject_names_in_the_row_above_the_header() {
        // "Nama" sebaris dengan PH/PTS; nama mapel ditulis di atasnya
        let e = || Data::Empty;
        let g: Grid = vec![
            vec![s("DAFTAR NILAI KELAS IX-1")],
            vec![e(), e(), s("Bhs. Indonesia"), e(), s("Tata Boga"), e()],
            vec![s("No"), s("Nama"), s("PH"), s("PTS"), s("PH"), s("PTS")],
            vec![n(1.0), s("Made Dewi Lestari"), n(80.0), n(81.0), n(90.0), n(91.0)],
        ];
        let (m, _) = guess_mapping(&data(), &g, "Sheet1", "").unwrap();
        assert_eq!(mapped(&m), [(2, "B. INDO", "ph"), (3, "B. INDO", "PTS"), (4, "Tata Boga", "ph"), (5, "Tata Boga", "PTS")]);
        assert_eq!((m.header_row, m.default_class.as_str()), (2, "IX-1"));

        // template lama: satu kotak "Mata pelajaran", lalu guru menambah kolom PH & PTS di kanannya
        let old = |above: Vec<Data>| -> Grid {
            vec![
                vec![s("Template nilai mapel")],
                vec![s("Mata pelajaran:"), e(), e(), s("IPA")],
                vec![],
                above,
                vec![s("No"), s("Nama"), s("NIS"), s("NISN"), s("Kelas"), s("PH"), s("PTS / SAS"), s("PH"), s("PTS / SAS")],
                vec![n(1.0), s("Made Dewi Lestari"), e(), e(), s("IX-1"), n(80.0), n(81.0), n(90.0), n(91.0)],
            ]
        };
        let (m, _) = guess_mapping(&data(), &old(vec![]), "Nilai", "").unwrap();
        assert_eq!(mapped(&m), [(5, "IPA", "ph"), (6, "IPA", "PTS"), (7, "", "ph"), (8, "", "PTS")], "mapel kedua ditanyakan, tidak dirata-rata");
        let above = [vec![e(); 7], vec![s("Matematika")]].concat();
        let (m, _) = guess_mapping(&data(), &old(above), "Nilai", "").unwrap();
        assert_eq!(mapped(&m), [(5, "IPA", "ph"), (6, "IPA", "PTS"), (7, "Matematika", "ph"), (8, "Matematika", "PTS")]);
    }

    #[test]
    fn rows_without_class_are_matched_in_chosen_classes() {
        let mut d = data();
        let m = ScoreMapping {
            header_row: 0,
            name: Some(0),
            scores: vec![ScoreColumn { col: 1, subject: "IPA".into(), part: "final".into() }],
            ..Default::default()
        };
        let g: Grid = vec![vec![s("Nama"), s("NA")], vec![s("Kadek Citra"), n(91.0)]];
        let (rows, invalid) = parse_rows(&g, &m, &GradingConfig::default()).unwrap();
        let r = apply_rows(&mut d, rows, invalid, &["IX-1".into(), "IX-2".into()]).unwrap();
        assert_eq!(r.matched, 1);
        assert_eq!(d.students[2].scores["IPA"].manual, Some(91.0));
    }
}
