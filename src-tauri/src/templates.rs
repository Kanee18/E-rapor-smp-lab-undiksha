//! Template Excel baku untuk guru: data siswa, nilai mapel, nilai proyek, dan absensi.
//!
//! Susunannya SAMA untuk SD, SMP, dan SMA, supaya semua file dari guru seragam:
//! lima kolom identitas yang sama di setiap template (No, Nama Siswa, NIS, NISN, Kelas),
//! lalu kolom isian sesuai jenisnya. Di template nilai mapel, nama mapel ditulis di kotak kuning
//! tepat di atas PH dan PTS; kotaknya sudah disediakan untuk beberapa mapel, jadi guru yang memegang
//! lebih dari satu mapel tidak perlu membuat kolom sendiri.
//! Semua template langsung terbaca impor aplikasi tanpa "Atur kolom sendiri".
//!
//! Dari aplikasi, daftar siswa boleh ikut dicantumkan (`with_students`) supaya guru tidak
//! perlu mengetik nama; susunan kolomnya tetap sama dengan template kosong.

use crate::model::{AppData, Student};
use crate::subjects::{same_subject, PLACEHOLDER};
use rust_xlsxwriter::{
    Color, ConditionalFormatCell, ConditionalFormatCellRule, DataValidation, DataValidationErrorStyle, DataValidationRule, Format,
    FormatAlign, FormatBorder, Formula, Workbook, Worksheet, XlsxError,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

const BLUE: u32 = 0x3653D3;
const RULE: u32 = 0xD9D4CA;
const GREY: u32 = 0xF1F0EC;
const FIELD_BG: u32 = 0xFFF4CC;
const DIVIDER: u32 = 0x8C93A3;
/// Baris judul kolom (0-based): baris 5 di Excel (baris 4 sengaja kosong sebagai pemisah).
/// Template nilai mapel punya dua baris judul: nama mapel, lalu PH | PTS di bawahnya.
pub const HEADER_ROW: u32 = 4;
/// Baris kosong bernomor pada template tanpa daftar siswa.
const BLANK_ROWS: u32 = 100;
/// Kotak mapel di template nilai kosong: sebanyak mapel di rekap sekolah.
const BLANK_BOXES: usize = 12;
/// Kotak kosong tambahan kalau nama mapelnya sudah ditulis dari aplikasi.
const SPARE_BOXES: usize = 2;
/// Pilihan di kotak mapel. Guru tetap boleh menulis nama lain.
const COMMON_SUBJECTS: [&str; 22] = [
    "Agama", "Pancasila", "Bahasa Indonesia", "Matematika", "IPAS", "IPA", "IPS", "Bahasa Inggris", "Bahasa Bali", "PJOK", "Seni Budaya",
    "Informatika", "KKA", "Prakarya", "Fisika", "Kimia", "Biologi", "Ekonomi", "Geografi", "Sejarah", "Sosiologi", "Bahasa Jepang",
];
/// Baris pertama isi sheet "Petunjuk" (0-based).
const GUIDE_ROW: u32 = 3;
/// Lima kolom identitas yang sama di semua template.
const ID_COLS: [(&str, f64); 5] = [("No", 6.0), ("Nama Siswa", 36.0), ("NIS", 12.0), ("NISN", 14.0), ("Kelas", 9.0)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateKind {
    Students,
    Scores,
    Projects,
    Attendance,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TemplateRequest {
    pub kind: TemplateKind,
    /// Cantumkan daftar siswa dari aplikasi (selain template data siswa).
    #[serde(default)]
    pub with_students: bool,
    /// Kelas yang dicantumkan; kosong = semua kelas.
    #[serde(default)]
    pub classes: Vec<String>,
    /// Template nilai proyek: proyek yang langsung ditulis di bagian atas (boleh kosong).
    #[serde(default)]
    pub project_id: Option<String>,
    /// Template nilai mapel: nama mapel yang langsung ditulis di kotak kuning (kosong = semua diisi guru).
    #[serde(default)]
    pub subjects: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TemplateInfo {
    /// Jumlah siswa yang sudah tercantum (0 = template kosong).
    pub students: usize,
}

fn xerr(e: XlsxError) -> String {
    format!("Gagal membuat file Excel: {e}")
}

struct Styles {
    title: Format,
    muted: Format,
    head: Format,
    label: Format,
    field: Format,
    /// Kotak nama mapel di atas PH & PTS, dan tampilannya selama belum diisi.
    mapel: Format,
    mapel_empty: Format,
    /// Sel PH: garis kirinya lebih tebal supaya batas antarmapel terlihat.
    head_first: Format,
    input_first: Format,
    fixed: Format,
    fixed_c: Format,
    fixed_text: Format,
    input: Format,
    input_c: Format,
    input_text: Format,
    guide_h: Format,
    guide: Format,
}

fn styles() -> Styles {
    let border = |f: Format| f.set_border(FormatBorder::Thin).set_border_color(Color::RGB(RULE));
    let grey = || border(Format::new().set_background_color(Color::RGB(GREY)));
    let first = |f: Format| f.set_border_left(FormatBorder::Medium).set_border_left_color(Color::RGB(DIVIDER));
    let head = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(BLUE))
        .set_border(FormatBorder::Thin)
        .set_border_color(Color::RGB(0x2C44B8));
    let field = border(Format::new().set_bold().set_background_color(Color::RGB(FIELD_BG)).set_align(FormatAlign::VerticalCenter));
    let input_c = border(Format::new().set_align(FormatAlign::Center));
    Styles {
        mapel: first(field.clone().set_align(FormatAlign::Center).set_text_wrap()),
        mapel_empty: Format::new().set_italic().set_font_color(Color::RGB(0x8A8470)),
        head_first: first(head.clone()),
        input_first: first(input_c.clone()),
        title: Format::new().set_bold().set_font_size(14).set_font_color(Color::RGB(BLUE)),
        muted: Format::new().set_font_color(Color::RGB(0x5E6672)),
        head,
        label: Format::new().set_bold().set_align(FormatAlign::Right).set_align(FormatAlign::VerticalCenter),
        field,
        fixed: grey(),
        fixed_c: grey().set_align(FormatAlign::Center),
        fixed_text: grey().set_num_format("@"),
        input: border(Format::new().set_align(FormatAlign::Top).set_text_wrap()),
        input_c,
        input_text: border(Format::new().set_num_format("@")),
        guide_h: Format::new().set_bold().set_font_size(13).set_font_color(Color::RGB(BLUE)),
        guide: Format::new().set_text_wrap().set_align(FormatAlign::Top),
    }
}

/// Kelas yang dicantumkan: pilihan pengguna, atau semua kelas yang punya siswa (urut seperti di aplikasi).
fn class_list(data: &AppData, wanted: &[String]) -> Vec<String> {
    if !wanted.is_empty() {
        return wanted.to_vec();
    }
    let mut students: Vec<&Student> = data.students.iter().collect();
    students.sort_by(|a, b| crate::model::compare_students(a, b));
    let mut list: Vec<String> = Vec::new();
    for s in students {
        if !s.class_name.is_empty() && !list.contains(&s.class_name) {
            list.push(s.class_name.clone());
        }
    }
    list
}

fn students_for<'a>(data: &'a AppData, req: &TemplateRequest) -> Vec<&'a Student> {
    if !req.with_students || req.kind == TemplateKind::Students {
        return Vec::new();
    }
    let mut out = Vec::new();
    for class in class_list(data, &req.classes) {
        let mut v: Vec<&Student> = data.students.iter().filter(|s| s.class_name == class).collect();
        v.sort_by(|a, b| crate::model::compare_students(a, b));
        out.extend(v);
    }
    out
}

fn project_label(data: &AppData, id: Option<&str>) -> Option<String> {
    let p = data.settings.projects.iter().find(|p| Some(p.id.as_str()) == id)?;
    Some(if p.theme.trim().is_empty() { p.name.clone() } else { format!("{} — {}", p.name, p.theme.trim()) })
}

fn safe_file_name(s: &str) -> String {
    s.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).collect()
}

/// Nama file baku (sama untuk semua jenjang).
pub fn standard_file_name(kind: TemplateKind) -> &'static str {
    match kind {
        TemplateKind::Students => "Template 1 - Data Siswa.xlsx",
        TemplateKind::Scores => "Template 2 - Nilai Mapel.xlsx",
        TemplateKind::Projects => "Template 3 - Nilai Proyek.xlsx",
        TemplateKind::Attendance => "Template 4 - Absensi.xlsx",
    }
}

pub fn suggested_file_name(data: &AppData, req: &TemplateRequest) -> String {
    let base = standard_file_name(req.kind).trim_end_matches(".xlsx").to_string();
    if !req.with_students || req.kind == TemplateKind::Students {
        return base + ".xlsx";
    }
    let classes = class_list(data, &req.classes);
    safe_file_name(&format!("{base} - {}.xlsx", classes.join(", ")))
}

struct Layout {
    sheet: &'static str,
    title: &'static str,
    /// Isian di baris 2 (mis. "Proyek"): label + nilai awal.
    field: Option<(&'static str, String)>,
    /// Keterangan singkat tepat di atas baris kosong pemisah.
    notes: Vec<String>,
    /// Kolom isian setelah kolom identitas: (judul, lebar). Di template nilai mapel diulang untuk tiap kotak mapel.
    cols: Vec<(String, f64)>,
    /// Template nilai mapel: isi tiap kotak nama mapel.
    boxes: Vec<String>,
    guide_title: &'static str,
    guide: Vec<String>,
}

impl Layout {
    /// Jumlah kolom isian (tanpa kolom identitas).
    fn input_cols(&self) -> usize {
        self.cols.len() * self.boxes.len().max(1)
    }

    /// Baris data pertama (0-based).
    fn first_row(&self) -> u32 {
        HEADER_ROW + 1 + u32::from(!self.boxes.is_empty())
    }
}

/// Isi kotak mapel: nama yang dipilih di aplikasi + beberapa kotak kosong, atau semuanya kosong.
fn subject_boxes(req: &TemplateRequest) -> Vec<String> {
    let mut v: Vec<String> = req.subjects.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let total = if v.is_empty() { BLANK_BOXES } else { v.len() + SPARE_BOXES };
    v.resize(total, PLACEHOLDER.into());
    v
}

/// Pilihan di daftar kotak mapel: nama dari aplikasi dulu, lalu mapel umum yang belum termasuk.
fn subject_options(req: &TemplateRequest) -> Vec<String> {
    let mut v: Vec<String> = req.subjects.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    for c in COMMON_SUBJECTS {
        if !v.iter().any(|x| same_subject(x, c)) {
            v.push(c.into());
        }
    }
    v
}

/// Baris pertama daftar pilihan mapel di sheet "Petunjuk" (0-based): di bawah petunjuk, setelah baris kosong dan judulnya.
fn options_row(lay: &Layout) -> u32 {
    GUIDE_ROW + lay.guide.len() as u32 + 2
}

fn layout(data: &AppData, req: &TemplateRequest) -> Layout {
    let rows = if req.kind == TemplateKind::Scores {
        "• Isi nilai mulai baris 7. Satu baris = satu siswa. Di baris 1–6 yang diisi hanya kotak kuning; judul lainnya jangan diubah atau dihapus."
    } else {
        "• Isi mulai baris 6. Satu baris = satu siswa. Jangan menghapus atau mengubah baris 1–5 (judul)."
    };
    let common_end = [
        "",
        "ATURAN UNTUK SEMUA TEMPLATE",
        "• Lima kolom pertama selalu sama: No, Nama Siswa, NIS, NISN, Kelas. Isi NISN (10 angka) kalau ada: siswa dicocokkan lewat NISN, lalu lewat nama dan kelas.",
        "• Kelas ditulis dengan pola yang sama, mis. I-A, IV-B, VII-1, IX-2, X-B, XII-IPA-1.",
        rows,
        "• Jangan menggabungkan sel dan jangan menyisipkan kolom baru di antara kolom yang ada.",
        "• Sel yang dibiarkan kosong tidak menghapus isian yang sudah ada di aplikasi.",
        "• Template ini sama untuk SD, SMP, dan SMA.",
    ];
    let with = |v: Vec<String>| -> Vec<String> { v.into_iter().chain(common_end.iter().map(|l| l.to_string())).collect() };
    let lines = |v: &[&str]| -> Vec<String> { v.iter().map(|l| l.to_string()).collect() };
    // nama nilai kedua dari Pengaturan: PTS, atau SAS untuk jenjang yang tidak melaksanakan PTS
    let second = data.settings.grading.second().to_string();
    let second_meaning = match second.to_uppercase().replace(' ', "").as_str() {
        "PTS/SAS" => "nilai penilaian tengah semester (PTS). Jenjang yang tidak melaksanakan PTS, mis. SD, mengisi nilai SAS (sumatif akhir semester) di kolom ini",
        "SAS" | "PAS" | "PSAS" | "UAS" => "nilai penilaian akhir semester",
        _ => "nilai penilaian tengah semester",
    };
    match req.kind {
        TemplateKind::Students => Layout {
            sheet: "Data siswa",
            title: "TEMPLATE DATA SISWA · E-RAPORT",
            field: None,
            notes: lines(&["Isi satu baris untuk satu siswa. Urutan baris = nomor absen. Petunjuk lengkap ada di sheet \"Petunjuk\"."]),
            cols: vec![("L/P".into(), 7.0), ("Agama".into(), 17.0)],
            boxes: vec![],
            guide_title: "Cara mengisi template data siswa",
            guide: with(lines(&[
                "1. Nama Siswa: nama lengkap sesuai Dapodik. Wajib diisi.",
                "2. NIS dan NISN: isi minimal salah satu. Kolomnya berformat teks, jadi angka nol di depan NISN tidak hilang.",
                "3. Kelas: nama kelas siswa. Satu file boleh berisi beberapa kelas.",
                "4. Isi L/P dan agama siswa. Agama digunakan untuk memilih CP mapel Agama di rapor.",
                "5. Masukkan ke aplikasi: Data siswa → Impor dari Excel → pilih file ini → periksa → Impor.",
                "",
                "Contoh satu baris:   1  |  Adi Putra Wijaya  |  7001  |  0098765401  |  IX-1  |  L",
            ])),
        },
        TemplateKind::Scores => Layout {
            sheet: "Nilai mapel",
            title: "TEMPLATE NILAI MAPEL · E-RAPORT",
            field: None,
            notes: vec![
                format!("Cara mengisi: tulis nama mapel di kotak kuning, lalu isi nilai PH dan {second} di bawahnya (angka 0–100)."),
                "Lebih dari satu mapel? Lanjut ke kotak kuning di sebelah kanannya. Kotak yang tidak dipakai dibiarkan saja.".into(),
            ],
            cols: vec![("PH".into(), 10.0), (second.clone(), 10.0)],
            boxes: subject_boxes(req),
            guide_title: "Cara mengisi template nilai mapel",
            guide: with(vec![
                format!("1. Klik kotak kuning di atas PH dan {second}, lalu tulis nama mapelnya, mis. IPA. Boleh juga dipilih dari daftar: klik panah kecil di kanan kotak."),
                format!("2. Isi nilai PH dan {second} tepat di bawah nama mapel itu. PH: rata-rata penilaian harian. {second}: {second_meaning}. Isi angka 0–100; boleh desimal, mis. 87,5."),
                "3. Memegang lebih dari satu mapel? Tulis mapel berikutnya di kotak kuning di sebelah kanannya. Kotak yang tidak dipakai dibiarkan saja, tidak perlu dihapus.".into(),
                format!("4. Kotaknya kurang? Blok dua kolom terakhir (PH dan {second}) lewat huruf kolomnya, salin, lalu tempel di kolom kosong di sebelah kanannya."),
                "5. Penulisan nama mapel tidak harus sama persis: Bahasa Indonesia, Bhs. Indonesia, dan B. Indo dianggap mapel yang sama.".into(),
                format!("6. Nilai akhir dan predikat dihitung aplikasi (bobot PH dan {second} di Pengaturan). Tidak perlu rumus di Excel."),
                "7. Masukkan ke aplikasi: Nilai mapel → Impor nilai dari Excel → pilih file ini → periksa mapel & kelas → Periksa → Terapkan.".into(),
            ]),
        },
        TemplateKind::Projects => Layout {
            sheet: "Nilai proyek",
            title: "TEMPLATE NILAI PROYEK · E-RAPORT",
            field: Some(("Proyek:", project_label(data, req.project_id.as_deref()).unwrap_or_default())),
            notes: lines(&["Satu file untuk satu proyek. Tulis nama proyek di kotak kuning. Nilai: EE / ME / AE / BE (atau E, M, A, B, atau angka 0–100)."]),
            cols: vec![("Understanding Level".into(), 15.0), ("Inquiry & Research Skills".into(), 15.0), ("Teacher Narrative Feedback (English)".into(), 64.0)],
            boxes: vec![],
            guide_title: "Cara mengisi template nilai proyek",
            guide: with(lines(&[
                "1. Tulis nama proyek di kotak kuning (baris 2), sama dengan nama atau tema proyek di aplikasi.",
                "2. Understanding Level dan Inquiry & Research Skills: isi EE, ME, AE, atau BE. Boleh huruf awalnya saja (E, M, A, B) atau angka 0–100.",
                "3. Teacher Narrative Feedback: bahasa Inggris, 2–4 kalimat. Boleh dikosongkan lalu dibuat di aplikasi dengan Draf otomatis.",
                "4. Siswa yang tidak ikut proyek ini tidak perlu dicantumkan (atau biarkan nilainya kosong).",
                "5. Masukkan ke aplikasi: Isi rapor → tab Nilai proyek → Impor nilai proyek dari Excel → pilih file ini → Periksa → Terapkan.",
            ])),
        },
        TemplateKind::Attendance => Layout {
            sheet: "Absensi",
            title: "TEMPLATE ABSENSI · E-RAPORT",
            field: None,
            notes: lines(&["Isi JUMLAH HARI sakit, izin, dan alpa selama satu semester. Persentase kehadiran dihitung aplikasi."]),
            cols: vec![("Sakit".into(), 9.0), ("Izin".into(), 9.0), ("Alpa".into(), 9.0)],
            boxes: vec![],
            guide_title: "Cara mengisi template absensi",
            guide: with(lines(&[
                "1. Sakit, Izin, Alpa: jumlah HARI selama semester (angka bulat). Kosong dianggap 0 hari.",
                "2. Persentase kehadiran di rapor dihitung otomatis dari hari efektif, mis. 98% (Present).",
                "3. Masukkan ke aplikasi: Isi rapor → Impor absensi Excel → pilih file ini → periksa hari efektif → Impor.",
            ])),
        },
    }
}

/// Buat template sesuai permintaan dan simpan ke `path`.
pub fn write_template(data: &AppData, req: &TemplateRequest, path: &Path) -> Result<TemplateInfo, String> {
    let mut wb = Workbook::new();
    let info = build(&mut wb, data, req)?;
    wb.save(path)
        .map_err(|e| format!("File tidak bisa disimpan (mungkin sedang dibuka di Excel?): {e}"))?;
    Ok(info)
}

fn build(wb: &mut Workbook, data: &AppData, req: &TemplateRequest) -> Result<TemplateInfo, String> {
    let st = styles();
    let lay = layout(data, req);
    let students = students_for(data, req);
    if req.with_students && req.kind != TemplateKind::Students && students.is_empty() {
        return Err("Belum ada siswa di kelas yang dipilih. Simpan template kosong, atau masukkan data siswa dulu.".into());
    }

    let ws = wb.add_worksheet();
    ws.set_name(lay.sheet).map_err(xerr)?;
    let c0 = ID_COLS.len() as u16;
    let ncols = c0 + lay.input_cols() as u16;
    ws.write_with_format(0, 0, lay.title, &st.title).map_err(xerr)?;
    if let Some((label, value)) = &lay.field {
        ws.set_row_height(1, 24).map_err(xerr)?;
        ws.write_with_format(1, 1, *label, &st.label).map_err(xerr)?;
        ws.merge_range(1, 2, 1, 4, value, &st.field).map_err(xerr)?;
    }
    for (i, note) in lay.notes.iter().rev().enumerate() {
        ws.write_with_format(HEADER_ROW - 2 - i as u32, 0, note, &st.muted).map_err(xerr)?;
    }
    let first = lay.first_row();
    let head_row = first - 1; // baris judul tepat di atas data
    for (c, (t, w)) in ID_COLS.iter().enumerate() {
        if head_row > HEADER_ROW {
            ws.merge_range(HEADER_ROW, c as u16, head_row, c as u16, t, &st.head).map_err(xerr)?;
        } else {
            ws.write_with_format(HEADER_ROW, c as u16, *t, &st.head).map_err(xerr)?;
        }
        ws.set_column_width(c as u16, *w).map_err(xerr)?;
    }
    // kolom isian: PH | PTS berulang di bawah tiap kotak mapel
    let starts_box = |k: usize| !lay.boxes.is_empty() && k % lay.cols.len() == 0;
    for k in 0..lay.input_cols() {
        let (title, width) = &lay.cols[k % lay.cols.len()];
        let c = c0 + k as u16;
        ws.write_with_format(head_row, c, title, if starts_box(k) { &st.head_first } else { &st.head }).map_err(xerr)?;
        ws.set_column_width(c, *width).map_err(xerr)?;
    }
    for (b, name) in lay.boxes.iter().enumerate() {
        let c = c0 + (b * lay.cols.len()) as u16;
        ws.merge_range(HEADER_ROW, c, HEADER_ROW, c + lay.cols.len() as u16 - 1, name, &st.mapel).map_err(xerr)?;
    }
    ws.set_row_height(HEADER_ROW, 32).map_err(xerr)?;
    if head_row > HEADER_ROW {
        ws.set_row_height(head_row, 20).map_err(xerr)?;
    }

    // baris data
    let tall = req.kind == TemplateKind::Projects;
    let n = if students.is_empty() { BLANK_ROWS as usize } else { students.len() };
    let mut no_in_class = 0u32;
    let mut prev_class = "";
    for i in 0..n {
        let r = first + i as u32;
        match students.get(i) {
            Some(s) => {
                if s.class_name != prev_class {
                    prev_class = &s.class_name;
                    no_in_class = 0;
                }
                no_in_class += 1;
                ws.write_with_format(r, 0, no_in_class, &st.fixed_c).map_err(xerr)?;
                ws.write_with_format(r, 1, &s.name, &st.fixed).map_err(xerr)?;
                ws.write_with_format(r, 2, &s.nis, &st.fixed_text).map_err(xerr)?;
                ws.write_with_format(r, 3, &s.nisn, &st.fixed_text).map_err(xerr)?;
                ws.write_with_format(r, 4, &s.class_name, &st.fixed_c).map_err(xerr)?;
            }
            None => {
                ws.write_with_format(r, 0, i as u32 + 1, &st.fixed_c).map_err(xerr)?;
                ws.write_blank(r, 1, &st.input).map_err(xerr)?;
                ws.write_blank(r, 2, &st.input_text).map_err(xerr)?;
                ws.write_blank(r, 3, &st.input_text).map_err(xerr)?;
                ws.write_blank(r, 4, &st.input_c).map_err(xerr)?;
            }
        }
        for k in 0..lay.input_cols() {
            let fmt = if tall && k == 2 {
                &st.input
            } else if starts_box(k) {
                &st.input_first
            } else {
                &st.input_c
            };
            ws.write_blank(r, c0 + k as u16, fmt).map_err(xerr)?;
        }
        if tall {
            ws.set_row_height(r, 42).map_err(xerr)?;
        }
    }
    let last = first + n as u32 - 1;
    let options = subject_options(req);

    // pilihan / pemeriksaan isian (peringatan saja, bukan penolakan)
    match req.kind {
        TemplateKind::Students => {
            let lp = DataValidation::new()
                .allow_list_strings(&["L", "P"])
                .map_err(xerr)?
                .set_error_style(DataValidationErrorStyle::Warning)
                .set_error_message("Isi L (laki-laki) atau P (perempuan).")
                .map_err(xerr)?;
            ws.add_data_validation(first, c0, last, c0, &lp).map_err(xerr)?;
        }
        TemplateKind::Scores => {
            let v = DataValidation::new()
                .allow_decimal_number(DataValidationRule::Between(0.0, 100.0))
                .set_error_style(DataValidationErrorStyle::Warning)
                .set_error_message("Nilai harus angka 0–100.")
                .map_err(xerr)?;
            ws.add_data_validation(first, c0, last, ncols - 1, &v).map_err(xerr)?;
            // daftar pilihan hanya membantu: nama lain tetap boleh ditulis
            let top = options_row(&lay);
            let list = format!("=Petunjuk!$B${}:$B${}", top + 1, top as usize + options.len());
            let pick = DataValidation::new()
                .allow_list_formula(Formula::new(list))
                .show_error_message(false)
                .set_input_title("Nama mapel")
                .map_err(xerr)?
                .set_input_message("Tulis nama mapelnya di sini, atau pilih dari daftar (klik panah kecil di kanan).")
                .map_err(xerr)?;
            ws.add_data_validation(HEADER_ROW, c0, HEADER_ROW, ncols - 1, &pick).map_err(xerr)?;
            let empty = ConditionalFormatCell::new()
                .set_rule(ConditionalFormatCellRule::EqualTo(PLACEHOLDER))
                .set_format(&st.mapel_empty);
            ws.add_conditional_format(HEADER_ROW, c0, HEADER_ROW, ncols - 1, &empty).map_err(xerr)?;
        }
        TemplateKind::Projects => {
            // Boleh kode predikat (EE/ME/AE/BE atau huruf awalnya) ATAU angka 0–100: tanpa daftar
            // pilihan, supaya guru yang menilai dengan angka tidak mendapat peringatan.
            let mut bands = data.settings.grading.bands.clone();
            bands.sort_by(|x, y| y.min.partial_cmp(&x.min).unwrap_or(std::cmp::Ordering::Equal));
            let codes: Vec<String> = bands.iter().map(|b| b.code.to_uppercase()).collect();
            let mut accepted = codes.clone();
            for c in &codes {
                let first_letter: String = c.chars().take(1).collect();
                if codes.iter().filter(|x| x.starts_with(&first_letter)).count() == 1 && !accepted.contains(&first_letter) {
                    accepted.push(first_letter);
                }
            }
            let cell = rust_xlsxwriter::utility::row_col_to_cell(first, c0);
            let text_ok: Vec<String> = accepted.iter().map(|a| format!("UPPER(TRIM({cell}))=\"{}\"", a.replace('"', ""))).collect();
            let formula = format!("=OR(AND(ISNUMBER({cell}),{cell}>=0,{cell}<=100),{})", text_ok.join(","));
            let v = DataValidation::new()
                .allow_custom(Formula::new(formula))
                .set_input_title("Nilai proyek")
                .map_err(xerr)?
                .set_input_message(format!("Isi {} atau angka 0–100, mis. 92.", codes.join(" / ")))
                .map_err(xerr)?
                .set_error_style(DataValidationErrorStyle::Warning)
                .set_error_message(format!("Isi {} (boleh huruf awalnya saja) atau angka 0–100.", codes.join(" / ")))
                .map_err(xerr)?;
            ws.add_data_validation(first, c0, last, c0 + 1, &v).map_err(xerr)?;
        }
        TemplateKind::Attendance => {
            let v = DataValidation::new()
                .allow_whole_number(DataValidationRule::Between(0, 366))
                .set_error_style(DataValidationErrorStyle::Warning)
                .set_error_message("Isi jumlah hari (angka bulat 0–366).")
                .map_err(xerr)?;
            ws.add_data_validation(first, c0, last, c0 + 2, &v).map_err(xerr)?;
        }
    }
    ws.set_freeze_panes(first, 2).map_err(xerr)?;
    if lay.boxes.is_empty() {
        ws.autofilter(HEADER_ROW, 0, last, ncols - 1).map_err(xerr)?;
    } else {
        // lembarnya lebar: kalau dicetak, semua mapel tetap di satu halaman
        ws.set_landscape();
        ws.set_paper_size(9); // A4
        ws.set_print_fit_to_pages(1, 0);
        ws.set_repeat_rows(HEADER_ROW, head_row).map_err(xerr)?;
    }

    // petunjuk
    let mut g = Worksheet::new();
    g.set_name("Petunjuk").map_err(xerr)?;
    g.set_column_width(0, 3).map_err(xerr)?;
    g.set_column_width(1, 110).map_err(xerr)?;
    g.write_with_format(1, 1, lay.guide_title, &st.guide_h).map_err(xerr)?;
    for (i, l) in lay.guide.iter().enumerate() {
        g.write_with_format(GUIDE_ROW + i as u32, 1, l, &st.guide).map_err(xerr)?;
    }
    if !lay.boxes.is_empty() {
        let top = options_row(&lay);
        g.write_with_format(top - 1, 1, "DAFTAR PILIHAN DI KOTAK KUNING (nama lain tetap boleh ditulis)", &st.guide).map_err(xerr)?;
        for (i, o) in options.iter().enumerate() {
            g.write_with_format(top + i as u32, 1, o, &st.guide).map_err(xerr)?;
        }
    }
    wb.push_worksheet(g);
    Ok(TemplateInfo { students: students.len() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importer::{read_grid, Grid};
    use crate::model::{ClassConfig, ProjectConfig};
    use calamine::Data;

    fn sample() -> AppData {
        let mut d = AppData::default();
        let mk = |id: &str, name: &str, class: &str, order: u32, nisn: &str| Student {
            id: id.into(),
            order: Some(order),
            name: name.into(),
            nisn: nisn.into(),
            class_name: class.into(),
            ..Default::default()
        };
        d.students = vec![
            mk("a", "Ayu Lestari", "IX-1", 1, "0011111111"),
            mk("b", "Bagus Pratama", "IX-1", 2, "0022222222"),
            mk("c", "Citra Dewi", "IX-2", 1, ""),
        ];
        d.settings.classes = vec![
            ClassConfig { name: "IX-1".into(), ..Default::default() },
            ClassConfig { name: "IX-2".into(), ..Default::default() },
        ];
        d.settings.projects = vec![ProjectConfig { id: "p1".into(), name: "Project 1".into(), theme: "Who We Are".into(), ..Default::default() }];
        d
    }

    fn req(kind: TemplateKind, with_students: bool) -> TemplateRequest {
        TemplateRequest { kind, with_students, classes: vec![], project_id: None, subjects: vec![] }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("eraport-tpl-{}-{name}.xlsx", std::process::id()))
    }

    fn set(g: &mut Grid, r: usize, c: usize, v: Data) {
        while g.len() <= r {
            g.push(Vec::new());
        }
        while g[r].len() <= c {
            g[r].push(Data::Empty);
        }
        g[r][c] = v;
    }

    fn s(v: &str) -> Data {
        Data::String(v.into())
    }

    /// Tulis grid kembali ke .xlsx (seperti guru menyimpan dari Excel).
    fn save_grid(g: &Grid, sheet: &str, path: &Path) {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name(sheet).unwrap();
        for (r, row) in g.iter().enumerate() {
            for (c, d) in row.iter().enumerate() {
                match d {
                    Data::String(t) => { ws.write_string(r as u32, c as u16, t).unwrap(); }
                    Data::Float(f) => { ws.write_number(r as u32, c as u16, *f).unwrap(); }
                    Data::Int(i) => { ws.write_number(r as u32, c as u16, *i as f64).unwrap(); }
                    _ => {}
                }
            }
        }
        wb.save(path).unwrap();
    }

    #[test]
    fn all_templates_share_the_same_identity_columns() {
        let d = sample();
        for kind in [TemplateKind::Students, TemplateKind::Scores, TemplateKind::Projects, TemplateKind::Attendance] {
            let p = tmp(&format!("{kind:?}"));
            write_template(&d, &req(kind, false), &p).unwrap();
            let sheet = layout(&d, &req(kind, false)).sheet;
            let g = read_grid(&p, sheet).unwrap();
            let heads: Vec<String> = g[HEADER_ROW as usize].iter().take(5).map(crate::importer::cell_text).collect();
            assert_eq!(heads, ["No", "Nama Siswa", "NIS", "NISN", "Kelas"], "{kind:?}");
            let scans = crate::importer::scan_workbook(&p).unwrap();
            assert_eq!(scans[0].name, sheet, "sheet isian harus yang pertama");
            assert!(scans.iter().any(|s| s.name == "Petunjuk" && s.kind == crate::importer::SheetKind::Unknown));
            let _ = std::fs::remove_file(&p);
        }
    }

    #[test]
    fn student_template_filled_by_a_teacher_imports() {
        let d = sample();
        let p = tmp("siswa");
        write_template(&d, &req(TemplateKind::Students, false), &p).unwrap();
        let mut g = read_grid(&p, "Data siswa").unwrap();
        let r = HEADER_ROW as usize + 1;
        set(&mut g, r, 1, s("Dewi Anggraini"));
        set(&mut g, r, 3, s("0098765401"));
        set(&mut g, r, 4, s("VII-2"));
        set(&mut g, r, 5, s("P"));
        set(&mut g, r, 6, s(" protestan "));
        set(&mut g, r + 1, 1, s("Eko Saputra"));
        set(&mut g, r + 1, 2, s("7002"));
        set(&mut g, r + 1, 4, s("VII-2"));
        let rows = crate::importer::parse_students(&g).unwrap();
        assert_eq!(rows[0].religion, "Kristen");
        assert!(rows[1].religion.is_empty());
        let got: Vec<_> = rows.iter().map(|x| (x.name.as_str(), x.nis.as_str(), x.nisn.as_str(), x.gender.as_str(), x.class_name.as_str())).collect();
        assert_eq!(got, [("Dewi Anggraini", "", "0098765401", "P", "VII-2"), ("Eko Saputra", "7002", "", "", "VII-2")]);
        let _ = std::fs::remove_file(&p);
    }

    /// Isi satu baris siswa di template nilai: nama, NISN, kelas, lalu nilai mulai kolom F (`NONE` = tidak diisi).
    fn fill(g: &mut Grid, r: usize, name: &str, nisn: &str, class: &str, vals: &[f64]) {
        set(g, r, 1, s(name));
        set(g, r, 3, s(nisn));
        set(g, r, 4, s(class));
        for (i, v) in vals.iter().enumerate().filter(|(_, v)| !v.is_nan()) {
            set(g, r, 5 + i, Data::Float(*v));
        }
    }
    const NONE: f64 = f64::NAN;

    fn mapped(m: &crate::score_import::ScoreMapping) -> Vec<(usize, &str, &str)> {
        m.scores.iter().map(|c| (c.col, c.subject.as_str(), c.part.as_str())).collect()
    }

    #[test]
    fn score_template_has_a_box_above_ph_and_pts_for_every_subject() {
        let d = sample();
        let p = tmp("nilai-susunan");
        write_template(&d, &req(TemplateKind::Scores, false), &p).unwrap();
        let g = read_grid(&p, "Nilai mapel").unwrap();
        let text = |r: usize, c: usize| crate::importer::cell_text(crate::importer::cell(&g, r, c));
        let head = HEADER_ROW as usize;
        for b in 0..BLANK_BOXES {
            assert_eq!(text(head, 5 + b * 2), PLACEHOLDER);
            assert_eq!((text(head + 1, 5 + b * 2), text(head + 1, 6 + b * 2)), ("PH".into(), "PTS".into()));
        }
        assert_eq!(text(head, 5 + BLANK_BOXES * 2), "");
        assert_eq!((text(head + 2, 0), text(head + 2, 5)), ("1".into(), String::new()), "data mulai baris 7");
        // template yang belum diisi: tidak ada kolom nilai, dan tidak ada yang ditanyakan
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
        assert!(pv.mapping.scores.is_empty() && pv.unnamed.is_empty(), "{:?}", pv.mapping);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn teacher_fills_several_subjects_in_one_template() {
        let mut d = sample();
        let p = tmp("nilai");
        write_template(&d, &req(TemplateKind::Scores, false), &p).unwrap();
        // guru menulis tiga mapel (satu kotak terlewati), nama siswa (beda kapital), NISN, kelas, dan nilai
        let mut g = read_grid(&p, "Nilai mapel").unwrap();
        let head = HEADER_ROW as usize;
        set(&mut g, head, 5, s("ipa"));
        set(&mut g, head, 7, s("Bahasa Indo"));
        set(&mut g, head, 11, s("Seni Tari"));
        set(&mut g, head, 13, s("Matematika")); // namanya ditulis, nilainya belum ada
        fill(&mut g, head + 2, "AYU LESTARI", "0011111111", "IX-1", &[88.0, 91.5, 80.0, 81.0, NONE, NONE, 95.0, NONE]);
        fill(&mut g, head + 3, "Citra Dewi", "", "IX-2", &[95.0, NONE, NONE, 77.0]);
        save_grid(&g, "Nilai mapel", &p);
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
        let m = &pv.mapping;
        assert_eq!((m.name, m.nis, m.nisn, m.class, m.header_row), (Some(1), Some(2), Some(3), Some(4), head + 1));
        assert_eq!(
            mapped(m),
            [(5, "IPA", "ph"), (6, "IPA", "PTS"), (7, "B. INDO", "ph"), (8, "B. INDO", "PTS"), (11, "Seni Tari", "ph"), (12, "Seni Tari", "PTS")]
        );
        assert_eq!(pv.columns[8].header, "Bahasa Indo / PTS");
        assert!(pv.unnamed.is_empty());
        assert!(pv.warnings.iter().any(|w| w.contains("Seni Tari")), "{:?}", pv.warnings);
        let rep = crate::score_import::import(&mut d, &p, "Nilai mapel", m, &["IX-1".into(), "IX-2".into()], None).unwrap();
        assert_eq!((rep.matched, rep.values_set), (2, 7));
        let a = &d.students.iter().find(|s| s.id == "a").unwrap().scores;
        assert_eq!((a["IPA"].ph, a["IPA"].pts, a["BINDO"].ph, a["SENITARI"].ph), (Some(88.0), Some(91.5), Some(80.0), Some(95.0)));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn scores_under_a_box_without_a_name_are_asked() {
        let mut d = sample();
        let p = tmp("nilai-tanpa-nama");
        write_template(&d, &req(TemplateKind::Scores, false), &p).unwrap();
        let mut g = read_grid(&p, "Nilai mapel").unwrap();
        let head = HEADER_ROW as usize;
        set(&mut g, head, 5, s("IPA"));
        fill(&mut g, head + 2, "Ayu Lestari", "", "IX-1", &[88.0, 90.0, 70.0, 71.0]);
        save_grid(&g, "Nilai mapel", &p);
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
        assert_eq!(pv.unnamed.iter().map(|u| (u.cols.clone(), u.letters.as_str())).collect::<Vec<_>>(), [(vec![7, 8], "H dan I")]);
        assert_eq!(pv.parts, ["Science (IPA) · PH", "Science (IPA) · PTS"], "pratinjau tetap tampil untuk mapel yang sudah jelas");
        let all = ["IX-1".to_string()];
        let err = crate::score_import::import(&mut d, &p, "Nilai mapel", &pv.mapping, &all, None).err().unwrap();
        assert!(err.contains("H dan I"), "{err}");
        // guru memilih mapelnya di layar
        let mut m = pv.mapping.clone();
        m.scores.iter_mut().filter(|c| c.subject.is_empty()).for_each(|c| c.subject = "B. ING".into());
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", Some(m), None).unwrap();
        assert!(pv.unnamed.is_empty());
        crate::score_import::import(&mut d, &p, "Nilai mapel", &pv.mapping, &all, None).unwrap();
        let a = &d.students.iter().find(|s| s.id == "a").unwrap().scores;
        assert_eq!((a["IPA"].ph, a["BING"].ph, a["BING"].pts), (Some(88.0), Some(70.0), Some(71.0)));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn suggested_subject_names_are_all_recognised_and_different() {
        for (i, a) in COMMON_SUBJECTS.iter().enumerate() {
            assert!(crate::subjects::is_subject(a), "{a}");
            assert!(COMMON_SUBJECTS[..i].iter().all(|b| !same_subject(a, b)), "{a}");
        }
        let mut r = req(TemplateKind::Scores, false);
        r.subjects = vec!["B. INDO".into(), "Tata Boga".into()];
        let o = subject_options(&r);
        assert_eq!(&o[..3], ["B. INDO", "Tata Boga", "Agama"]);
        assert!(!o.contains(&"Bahasa Indonesia".to_string()), "sudah ada sebagai B. INDO");
    }

    /// Template nilai mapel versi lama (sampai v0.2.2), yang mungkin sudah diisi guru: satu file satu mapel,
    /// nama mapel di kotak kuning C2, judul kolom di baris 5, data mulai baris 6.
    fn old_score_template(subject: &str) -> Grid {
        let mut g: Grid = vec![
            vec![s("TEMPLATE NILAI MAPEL · E-RAPORT")],
            vec![Data::Empty, s("Mata pelajaran:"), s(subject)],
            vec![s("Satu file untuk satu mata pelajaran. Tulis nama mapel di kotak kuning, lalu isi PH dan PTS / SAS (angka 0–100).")],
            vec![],
            ["No", "Nama Siswa", "NIS", "NISN", "Kelas", "PH", "PTS / SAS"].map(s).to_vec(),
        ];
        for i in 1..=100 {
            g.push(vec![Data::Float(i as f64)]);
        }
        g
    }

    #[test]
    fn score_templates_already_given_to_teachers_still_import() {
        let mut d = sample();
        let p = tmp("nilai-lama");
        let mut g = old_score_template("Science (IPA)");
        fill(&mut g, 5, "AYU LESTARI", "0011111111", "IX-1", &[88.0, 91.5]);
        fill(&mut g, 6, "Citra Dewi", "", "IX-2", &[95.0]);
        save_grid(&g, "Nilai mapel", &p);
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
        let m = &pv.mapping;
        assert_eq!((m.name, m.nis, m.nisn, m.class), (Some(1), Some(2), Some(3), Some(4)));
        assert_eq!(mapped(m), [(5, "IPA", "ph"), (6, "IPA", "PTS")]);
        let rep = crate::score_import::import(&mut d, &p, "Nilai mapel", m, &["IX-1".into(), "IX-2".into()], None).unwrap();
        assert_eq!((rep.matched, rep.values_set), (2, 3));
        let sc = &d.students.iter().find(|s| s.id == "a").unwrap().scores["IPA"];
        assert_eq!((sc.ph, sc.pts), (Some(88.0), Some(91.5)));

        // nama mapel dicocokkan ke Pengaturan; yang tidak ada di sana dipakai apa adanya
        for (written, stored) in [("Bahasa Inggris", "B. ING"), ("Indo", "B. INDO"), ("Seni Tari", "Seni Tari")] {
            let mut g = old_score_template(written);
            fill(&mut g, 5, "Ayu Lestari", "", "IX-1", &[90.0]);
            save_grid(&g, "Nilai mapel", &p);
            let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
            assert_eq!(mapped(&pv.mapping), [(5, stored, "ph"), (6, stored, "PTS")], "{written}");
        }
        let _ = std::fs::remove_file(&p);
    }

    /// File guru bebas: Nama, Kelas, lalu kolom nilai dengan judul `heads`.
    fn teacher_file(name: &str, heads: &[&str], vals: &[f64]) -> std::path::PathBuf {
        let p = tmp(name);
        let mut g: Grid = vec![vec![s("Mata pelajaran: IPA")], vec![s("No"), s("Nama Siswa"), s("Kelas")]];
        g[1].extend(heads.iter().map(|h| s(h)));
        let mut row = vec![Data::Float(1.0), s("Ayu Lestari"), s("IX-1")];
        row.extend(vals.iter().map(|v| Data::Float(*v)));
        g.push(row);
        save_grid(&g, "Nilai", &p);
        p
    }

    #[test]
    fn flexible_import_switches_the_second_score_to_what_the_file_has() {
        // laporan pengguna: Pengaturan = PAS, file hanya PH + PTS → setelah impor tabel menampilkan PTS
        let mut d = sample();
        d.settings.grading.second_label = "PAS".into();
        let p = teacher_file("pts-saja", &["PH", "PTS"], &[88.0, 70.0]);
        let pv = crate::score_import::inspect(&d, &p, "Nilai", None, None).unwrap();
        assert_eq!((pv.second_kinds.clone(), pv.second_used.as_deref()), (vec!["PTS".to_string()], Some("PTS")));
        let rep = crate::score_import::import(&mut d, &p, "Nilai", &pv.mapping, &["IX-1".into()], None).unwrap();
        assert_eq!((rep.second_label.as_deref(), rep.second_previous.as_deref()), (Some("PTS"), Some("PAS")));
        assert_eq!(d.settings.grading.second(), "PTS");
        let a = d.students.iter().find(|s| s.id == "a").unwrap();
        let e = a.scores.values().next().unwrap();
        assert_eq!((e.pts, e.sas, e.second(&d.settings.grading)), (Some(70.0), None, Some(70.0)));
        // impor ulang file yang sama: nilainya sudah sama, tapi nilai kedua tetap dipastikan PTS
        d.settings.grading.second_label = "PAS".into();
        let rep = crate::score_import::import(&mut d, &p, "Nilai", &pv.mapping, &["IX-1".into()], None).unwrap();
        assert_eq!((rep.values_set, rep.second_previous.as_deref()), (0, Some("PAS")));
        assert_eq!(d.settings.grading.second(), "PTS");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn flexible_import_with_pts_and_pas_uses_the_chosen_one() {
        let mut d = sample();
        let p = teacher_file("pts-pas", &["PH", "PTS", "PAS"], &[88.0, 70.0, 90.0]);
        let pv = crate::score_import::inspect(&d, &p, "Nilai", None, None).unwrap();
        assert_eq!(pv.second_kinds, ["PTS", "PAS"]);
        // tanpa pilihan: Pengaturan (PTS) ada di file → PTS; pratinjau hanya menampilkan PH + PTS
        assert_eq!(pv.second_used.as_deref(), Some("PTS"));
        assert!(pv.parts.iter().all(|t| !t.ends_with("PAS")), "{:?}", pv.parts);
        // guru memilih PAS
        let pv = crate::score_import::inspect(&d, &p, "Nilai", Some(pv.mapping.clone()), Some("PAS")).unwrap();
        assert!(pv.parts.iter().any(|t| t.ends_with("PAS")) && pv.parts.iter().all(|t| !t.ends_with("PTS")), "{:?}", pv.parts);
        let rep = crate::score_import::import(&mut d, &p, "Nilai", &pv.mapping, &["IX-1".into()], Some("PAS")).unwrap();
        assert_eq!((rep.second_label.as_deref(), rep.second_previous.as_deref()), (Some("PAS"), Some("PTS")));
        let a = d.students.iter().find(|s| s.id == "a").unwrap();
        let e = a.scores.values().next().unwrap();
        assert_eq!((e.ph, e.pts, e.sas), (Some(88.0), None, Some(90.0)));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn score_template_from_the_app_lists_students_and_subjects() {
        let mut d = sample();
        let p = tmp("nilai-isi");
        let mut r = req(TemplateKind::Scores, true);
        r.subjects = vec!["IPA".into(), "B. ING".into()];
        let info = write_template(&d, &r, &p).unwrap();
        assert_eq!(info.students, 3);
        let mut g = read_grid(&p, "Nilai mapel").unwrap();
        let head = HEADER_ROW as usize;
        let boxes: Vec<String> = g[head][5..].iter().map(crate::importer::cell_text).filter(|t| !t.is_empty()).collect();
        assert_eq!(boxes, ["IPA", "B. ING", PLACEHOLDER, PLACEHOLDER]);
        let row = |r: usize| (1..5).map(|c| crate::importer::cell_text(&g[r][c])).collect::<Vec<_>>();
        assert_eq!(row(head + 2), ["Ayu Lestari", "", "0011111111", "IX-1"]);
        assert_eq!(row(head + 4), ["Citra Dewi", "", "", "IX-2"]);
        assert_eq!(crate::importer::cell_text(&g[head + 4][0]), "1", "nomor mulai lagi di kelas berikutnya");
        assert!(suggested_file_name(&d, &r).contains("IX-1, IX-2"));
        // guru tinggal mengisi nilainya
        set(&mut g, head + 2, 5, Data::Float(80.0));
        set(&mut g, head + 2, 8, Data::Float(90.0));
        save_grid(&g, "Nilai mapel", &p);
        let pv = crate::score_import::inspect(&d, &p, "Nilai mapel", None, None).unwrap();
        assert_eq!(mapped(&pv.mapping), [(5, "IPA", "ph"), (6, "IPA", "PTS"), (7, "B. ING", "ph"), (8, "B. ING", "PTS")]);
        crate::score_import::import(&mut d, &p, "Nilai mapel", &pv.mapping, &["IX-1".into()], None).unwrap();
        let a = &d.students.iter().find(|s| s.id == "a").unwrap().scores;
        assert_eq!((a["IPA"].ph, a["IPA"].pts, a["BING"].pts), (Some(80.0), None, Some(90.0)));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn project_template_is_guessed_as_the_right_project() {
        let d = sample();
        let p = tmp("proyek");
        let mut r = req(TemplateKind::Projects, true);
        r.project_id = Some("p1".into());
        r.classes = vec!["IX-1".into()];
        assert_eq!(write_template(&d, &r, &p).unwrap().students, 2);
        let pv = crate::project_import::inspect(&d, &p, "Nilai proyek", None).unwrap();
        assert_eq!(pv.guessed_project.as_deref(), Some("p1"));
        let m = &pv.mapping;
        assert_eq!((m.name, m.class, m.understanding, m.inquiry, m.narrative), (Some(1), Some(4), Some(5), Some(6), Some(7)));
        // template kosong: guru menulis sendiri nama proyeknya
        write_template(&d, &req(TemplateKind::Projects, false), &p).unwrap();
        let mut g = read_grid(&p, "Nilai proyek").unwrap();
        set(&mut g, 1, 2, s("Project 1"));
        let r = HEADER_ROW as usize + 1;
        set(&mut g, r, 1, s("Ayu Lestari"));
        set(&mut g, r, 4, s("IX-1"));
        set(&mut g, r, 5, s("E"));
        save_grid(&g, "Nilai proyek", &p);
        let pv = crate::project_import::inspect(&d, &p, "Nilai proyek", None).unwrap();
        assert_eq!(pv.guessed_project.as_deref(), Some("p1"));
        assert_eq!(pv.rows[0].understanding, "EE");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn attendance_template_reads_days_per_student() {
        let mut d = sample();
        let p = tmp("absensi");
        write_template(&d, &req(TemplateKind::Attendance, true), &p).unwrap();
        let scans = crate::importer::scan_workbook(&p).unwrap();
        assert_eq!(scans[0].kind, crate::importer::SheetKind::Attendance);
        let mut g = read_grid(&p, "Absensi").unwrap();
        let r = HEADER_ROW as usize + 1;
        set(&mut g, r, 5, Data::Float(2.0));
        set(&mut g, r, 6, Data::Float(1.0));
        let sheet = crate::importer::parse_attendance(&g, "Absensi").unwrap();
        let rep = crate::importer::apply_attendance(&mut d, sheet, &["IX-1".into(), "IX-2".into()], 100, true);
        assert_eq!(rep.matched, 3);
        assert_eq!(d.students.iter().find(|s| s.id == "a").unwrap().attendance, "97% (Present)");
        let _ = std::fs::remove_file(&p);
    }

    /// Membuat file template baku (kosong) untuk dibagikan:
    /// `ERAPORT_TEMPLATE_DIR=<folder> cargo test --lib generate_standard_templates -- --ignored`
    #[test]
    #[ignore]
    fn generate_standard_templates() {
        let dir = std::env::var("ERAPORT_TEMPLATE_DIR").expect("ERAPORT_TEMPLATE_DIR");
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = AppData::default();
        // template baku dipakai semua jenjang: kolom nilai kedua "PTS / SAS" (SD tanpa PTS mengisi SAS)
        d.settings.grading.second_label = "PTS / SAS".into();
        for kind in [TemplateKind::Students, TemplateKind::Scores, TemplateKind::Projects, TemplateKind::Attendance] {
            write_template(&d, &req(kind, false), &Path::new(&dir).join(standard_file_name(kind))).unwrap();
        }
    }
}
