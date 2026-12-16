//! Membuat HTML rapor dari data. HTML ini ditampilkan di aplikasi dan
//! dicetak/disimpan ke PDF lewat dialog cetak.
//!
//! Desain bawaan ada di `templates/report.html`. Kalau di folder data ada
//! file `template-rapor.html`, file itu yang dipakai, jadi desain rapor bisa
//! diubah tanpa mengubah program.

use crate::grading::fmt_num;
use crate::model::{grade_class_label, normalize_info_fields, AppData, Settings};
use crate::view::{long_mark_text, mark_text, student_view};
use minijinja::value::Serde;
use minijinja::{AutoEscape, Environment};
use serde::Serialize;

pub const BUILTIN_TEMPLATE: &str = include_str!("../templates/report.html");

#[derive(Serialize)]
struct Page {
    size_css: &'static str,
    width_mm: f64,
    height_mm: f64,
}

fn page_for(paper: &str) -> Page {
    match paper.trim().to_ascii_uppercase().as_str() {
        "F4" | "FOLIO" => Page { size_css: "215mm 330mm", width_mm: 215.0, height_mm: 330.0 },
        "LETTER" => Page { size_css: "letter", width_mm: 215.9, height_mm: 279.4 },
        _ => Page { size_css: "A4", width_mm: 210.0, height_mm: 297.0 },
    }
}

#[derive(Serialize)]
struct LegendItem {
    code: String,
    label: String,
    range: String,
}

#[derive(Serialize)]
struct Row {
    name: String,
    indicator: String,
    mark: String,
}

#[derive(Serialize)]
struct Project {
    name: String,
    theme: String,
    central_idea: String,
    lines: Vec<String>,
    understanding: String,
    inquiry: String,
    narrative: String,
}

/// Satu baris kotak identitas, sudah sesuai Pengaturan (label, urutan, yang disembunyikan).
#[derive(Serialize)]
struct InfoItem {
    key: String,
    label: String,
    value: String,
}

#[derive(Serialize)]
struct ReportStudent {
    /// Kotak identitas siswa (hanya baris yang ditampilkan, urut sesuai Pengaturan).
    info: Vec<InfoItem>,
    name: String,
    student_id: String,
    grade_class: String,
    homeroom: String,
    /// Gambar tanda tangan wali kelas (data URL); kosong = ruang kosong.
    homeroom_signature: String,
    attendance: String,
    atl: Vec<Row>,
    projects: Vec<Project>,
    subjects: Vec<Row>,
}

#[derive(Serialize)]
struct Context {
    page: Page,
    logo: String,
    university_logo: String,
    left_logos: Vec<String>,
    right_logos: Vec<String>,
    top_logos: Vec<String>,
    school_name: String,
    title_lines: Vec<String>,
    subtitle: String,
    academic_year: String,
    place_date: String,
    principal_name: String,
    principal_title: String,
    principal_signature: String,
    /// Urutan tanda tangan dari kiri: "homeroom" dan "principal".
    signature_order: [&'static str; 2],
    homeroom_title: String,
    scale_descriptor: String,
    legend: Vec<LegendItem>,
    students: Vec<ReportStudent>,
}

fn legend(settings: &Settings) -> Vec<LegendItem> {
    let mut bands = settings.grading.bands.clone();
    bands.sort_by(|a, b| b.min.partial_cmp(&a.min).unwrap_or(std::cmp::Ordering::Equal));
    bands
        .into_iter()
        .map(|b| LegendItem {
            range: if (b.max - b.min).abs() < 1e-9 {
                fmt_num(b.min)
            } else {
                format!("{}–{}", fmt_num(b.min), fmt_num(b.max))
            },
            code: b.code,
            label: b.label,
        })
        .collect()
}

/// Gambar tanda tangan hanya dicetak dalam mode digital, dan hanya gambar yang disematkan
/// (data:image/…); alamat lain diabaikan supaya rapor tidak memuat apa pun dari luar.
fn signature(st: &Settings, image: &str) -> String {
    if st.digital_signature && image.starts_with("data:image/") { image.to_string() } else { String::new() }
}

fn normalize_logo_pos<'a>(pos: &str, default: &'a str) -> &'a str {
    match pos.trim().to_ascii_lowercase().as_str() {
        "left" | "kiri" => "left",
        "right" | "kanan" => "right",
        "top" | "atas" => "top",
        _ => default,
    }
}

fn build_context(data: &AppData, ids: &[String]) -> Context {
    let st = &data.settings;
    let show = st.show_numeric_score;
    let info_fields = normalize_info_fields(&st.info_fields);
    let students = ids
        .iter()
        .filter_map(|id| data.students.iter().find(|s| &s.id == id))
        .map(|s| {
            let v = student_view(s, st);
            let class = st.classes.iter().find(|c| c.name == s.class_name);
            let homeroom = class.map(|c| c.homeroom_teacher.trim().to_string()).unwrap_or_default();
            let homeroom_signature = class.map(|c| signature(st, &c.homeroom_signature)).unwrap_or_default();
            let student_id = match (s.nis.trim(), s.nisn.trim()) {
                ("", "") => String::new(),
                (nis, "") => nis.to_string(),
                ("", nisn) => format!("NISN {nisn}"),
                (nis, nisn) => format!("{nis} / NISN {nisn}"),
            };
            let info = info_fields
                .iter()
                .filter(|f| f.show)
                .map(|f| {
                    let value = match f.key.as_str() {
                        "name" => s.name.trim().to_string(),
                        "class" if f.format == "class" => s.class_name.trim().to_string(),
                        "class" => grade_class_label(&s.class_name),
                        "student_id" => match f.format.as_str() {
                            "nis" => s.nis.trim().to_string(),
                            "nisn" => s.nisn.trim().to_string(),
                            _ => student_id.clone(),
                        },
                        "homeroom" => homeroom.clone(),
                        "academic_year" => st.academic_year.trim().to_string(),
                        "attendance" => s.attendance.trim().to_string(),
                        _ => String::new(),
                    };
                    InfoItem { key: f.key.clone(), label: f.label.clone(), value: if value.is_empty() { "—".into() } else { value } }
                })
                .collect();
            ReportStudent {
                info,
                name: s.name.trim().to_string(),
                student_id,
                grade_class: grade_class_label(&s.class_name),
                homeroom,
                homeroom_signature,
                attendance: s.attendance.trim().to_string(),
                atl: v
                    .atl
                    .iter()
                    .map(|r| Row {
                        name: r.name.clone(),
                        indicator: r.indicator.clone(),
                        mark: mark_text(&r.result, false),
                    })
                    .collect(),
                projects: v
                    .projects
                    .iter()
                    .map(|p| Project {
                        name: p.name.clone(),
                        theme: p.theme.clone(),
                        central_idea: p.central_idea.clone(),
                        lines: p.lines.clone(),
                        understanding: long_mark_text(&p.understanding),
                        inquiry: long_mark_text(&p.inquiry),
                        narrative: p.narrative.clone(),
                    })
                    .collect(),
                subjects: v
                    .subjects
                    .iter()
                    .map(|r| Row {
                        name: r.name.clone(),
                        indicator: r.indicator.clone(),
                        mark: mark_text(&r.result, show),
                    })
                    .collect(),
            }
        })
        .collect();

    let legend = legend(st);
    let scale_descriptor = legend
        .iter()
        .map(|b| format!("{} = {}", b.code, b.label))
        .collect::<Vec<_>>()
        .join(" | ");
    let logo = if st.logo.starts_with("data:image/") { st.logo.clone() } else { String::new() };
    let university_logo = if st.university_logo.starts_with("data:image/") {
        st.university_logo.clone()
    } else {
        String::new()
    };
    let mut left_logos = Vec::new();
    let mut right_logos = Vec::new();
    let mut top_logos = Vec::new();
    for (img, pos) in [
        (&logo, normalize_logo_pos(&st.logo_position, "left")),
        (&university_logo, normalize_logo_pos(&st.university_logo_position, "right")),
    ] {
        if img.is_empty() {
            continue;
        }
        match pos {
            "right" => right_logos.push(img.clone()),
            "top" => top_logos.push(img.clone()),
            _ => left_logos.push(img.clone()),
        }
    }

    Context {
        page: page_for(&st.paper_size),
        // hanya gambar yang disematkan; alamat lain diabaikan
        logo,
        university_logo,
        left_logos,
        right_logos,
        top_logos,
        school_name: st.school_name.trim().to_string(),
        title_lines: st
            .report_title
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        subtitle: st.report_subtitle.trim().to_string(),
        academic_year: st.academic_year.trim().to_string(),
        place_date: st.place_date.trim().to_string(),
        principal_name: st.principal_name.trim().to_string(),
        principal_title: st.principal_title.trim().to_string(),
        principal_signature: signature(st, &st.principal_signature),
        signature_order: if st.homeroom_on_left { ["homeroom", "principal"] } else { ["principal", "homeroom"] },
        homeroom_title: st.homeroom_title.trim().to_string(),
        scale_descriptor,
        legend,
        students,
    }
}

/// HTML lengkap untuk siswa-siswa `ids` (urutan dipertahankan, satu rapor per halaman baru).
pub fn render(data: &AppData, ids: &[String], custom_template: Option<&str>) -> Result<String, String> {
    let mut env = Environment::new();
    // Semua isian di-escape sebagai HTML, termasuk di template kustom.
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    let source = match custom_template {
        Some(c) if !c.contains("left_logos") && c.contains("Student Progress Report") => BUILTIN_TEMPLATE,
        Some(c) => c,
        None => BUILTIN_TEMPLATE,
    };
    env.add_template_owned("report.html", source.to_string())
        .map_err(|e| format!("Template rapor bermasalah: {e:#}"))?;
    let tmpl = env.get_template("report.html").map_err(|e| e.to_string())?;
    tmpl.render(Serde(&build_context(data, ids)))
        .map_err(|e| format!("Gagal membuat rapor: {e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProjectEntry, ScoreEntry, Student};

    fn data_with(student: Student) -> AppData {
        let mut d = AppData::default();
        d.students.push(student);
        d
    }

    #[test]
    fn renders_and_escapes() {
        let mut s = Student {
            id: "1".into(),
            name: "Made <b>Dewi</b>".into(),
            class_name: "IX-1".into(),
            ..Default::default()
        };
        s.scores.insert("IPA".into(), ScoreEntry { ph: Some(95.0), pts: Some(97.0), manual: None, sas: None });
        s.projects.push(ProjectEntry {
            project_id: "p1".into(),
            understanding: "ME".into(),
            inquiry: "EE".into(),
            narrative: "Aktif & teliti.".into(),
        });
        let html = render(&data_with(s), &["1".into()], None).unwrap();
        assert!(html.contains("Made &lt;b&gt;Dewi&lt;&#x2f;b&gt;") || html.contains("Made &lt;b&gt;Dewi&lt;/b&gt;"));
        assert!(!html.contains("<b>Dewi</b>"));
        assert!(html.contains("Grade 9 (IX-1)"));
        assert!(html.contains("Meeting Expectations (ME)"));
        assert!(html.contains("Who We Are"));
        assert!(html.contains("96–100"), "keterangan rentang nilai");
        assert!(!html.contains("AI responses"), "catatan AI dari template lama tidak ikut");
    }

    #[test]
    fn report_uses_the_students_religion_and_keeps_individual_overrides() {
        let mut d = data_with(Student { id: "1".into(), ..Default::default() });
        let subject = &mut d.settings.subjects[0];
        subject.name = "Agama".into();
        subject.indicator = "Indikator umum".into();
        subject.religion_indicators.insert("Islam".into(), "CP Islam".into());
        subject.religion_indicators.insert("Hindu".into(), "CP Hindu".into());
        let id = subject.id.clone();

        for (religion, expected) in [("Islam", "CP Islam"), ("Hindu", "CP Hindu"), ("Kristen", "Indikator umum"), ("", "Indikator umum")] {
            d.students[0].religion = religion.into();
            let html = render(&d, &["1".into()], None).unwrap();
            for cp in ["CP Islam", "CP Hindu", "Indikator umum"] {
                assert_eq!(html.contains(cp), cp == expected);
            }
        }
        d.students[0].religion = "Hindu".into();
        d.students[0].subject_notes.insert(id, "CP individual".into());
        let html = render(&d, &["1".into()], None).unwrap();
        assert!(html.contains("CP individual"));
        assert!(!html.contains("CP Hindu"));
    }

    #[test]
    fn identity_box_follows_settings() {
        use crate::model::InfoField;
        let s = Student {
            id: "1".into(),
            name: "Made Dewi".into(),
            class_name: "IX-1".into(),
            nis: "1234".into(),
            nisn: "0098765432".into(),
            ..Default::default()
        };
        let mut d = data_with(s);
        // bawaan: semua baris dengan label bahasa Inggris
        let html = render(&d, &["1".into()], None).unwrap().replace("&#x2f;", "/");
        assert!(html.contains("<b>Student ID:</b> 1234 / NISN 0098765432"));
        assert!(html.contains("<b>Attendance:</b> —"));
        let pos = |html: &str, t: &str| html.find(t).unwrap();
        assert!(pos(&html, "Student Name:") < pos(&html, "Grade / Class:"));

        // label diganti, NISN saja, kelas tanpa "Grade", kehadiran disembunyikan, urutan diubah
        let f = |key: &str, label: &str, show: bool, format: &str| InfoField { key: key.into(), label: label.into(), show, format: format.into() };
        d.settings.info_fields = vec![
            f("class", "Kelas", true, "class"),
            f("name", "Nama Siswa:", true, ""),
            f("student_id", "NISN", true, "nisn"),
            f("attendance", "", false, ""),
        ];
        let html = render(&d, &["1".into()], None).unwrap().replace("&#x2f;", "/");
        assert!(html.contains("<b>Kelas:</b> IX-1"));
        assert!(html.contains("<b>Nama Siswa:</b> Made Dewi"), "titik dua tidak dobel");
        assert!(html.contains("<b>NISN:</b> 0098765432"));
        assert!(!html.contains("Attendance") && !html.contains("Student ID"));
        assert!(pos(&html, "Kelas:") < pos(&html, "Nama Siswa:"));
        // baris yang tidak ada di daftar (lama) tetap muncul dengan label bawaan
        assert!(html.contains("<b>Homeroom Teacher:</b>") && html.contains("<b>Academic Year:</b> 2026/2027"));
    }

    #[test]
    fn numeric_mark_optional() {
        let mut s = Student { id: "1".into(), class_name: "IX-1".into(), ..Default::default() };
        s.scores.insert("IPA".into(), ScoreEntry { manual: Some(92.0), ..Default::default() });
        let mut d = data_with(s);
        let html = render(&d, &["1".into()], None).unwrap();
        assert!(!html.contains("ME (92)"));
        d.settings.show_numeric_score = true;
        let html = render(&d, &["1".into()], None).unwrap();
        assert!(html.contains("ME (92)"));
    }

    #[test]
    fn signatures_only_in_digital_mode_and_per_class() {
        use crate::model::ClassConfig;
        let mut d = data_with(Student { id: "1".into(), class_name: "IX-1".into(), ..Default::default() });
        d.students.push(Student { id: "2".into(), class_name: "IX-2".into(), ..Default::default() });
        d.settings.classes = vec![
            ClassConfig { name: "IX-1".into(), homeroom_teacher: "Bu A".into(), homeroom_signature: "data:image/png;base64,QUFB".into() },
            ClassConfig { name: "IX-2".into(), homeroom_teacher: "Pak B".into(), homeroom_signature: String::new() },
        ];
        d.settings.principal_signature = "data:image/png;base64,UFBQ".into();
        let count = |html: &str| html.matches("class=\"sig-img\"").count();

        // mode tanda tangan basah: tidak ada gambar walaupun sudah diunggah
        assert_eq!(count(&render(&d, &["1".into()], None).unwrap()), 0);

        d.settings.digital_signature = true;
        let one = render(&d, &["1".into()], None).unwrap();
        assert_eq!(count(&one), 2, "wali kelas IX-1 + kepala sekolah");
        assert!(one.contains("QUFB") && one.contains("UFBQ"));
        // IX-2 belum punya tanda tangan wali kelas: hanya kepala sekolah
        let two = render(&d, &["2".into()], None).unwrap();
        assert_eq!(count(&two), 1);
        assert!(!two.contains("QUFB"));

        // alamat dari luar tidak pernah dimuat
        d.settings.principal_signature = "https://contoh.invalid/ttd.png".into();
        assert_eq!(count(&render(&d, &["2".into()], None).unwrap()), 0);
    }

    #[test]
    fn principal_signature_can_sit_on_either_side() {
        let mut d = data_with(Student { id: "1".into(), class_name: "IX-1".into(), ..Default::default() });
        d.settings.classes = vec![crate::model::ClassConfig { name: "IX-1".into(), homeroom_teacher: "Bu Wali".into(), ..Default::default() }];
        d.settings.principal_name = "Pak Kepala".into();
        let homeroom_first = |d: &AppData| {
            let html = render(d, &["1".into()], None).unwrap();
            let signs = &html[html.find("class=\"signs\"").unwrap()..];
            signs.find("Bu Wali").unwrap() < signs.find("Pak Kepala").unwrap()
        };
        assert!(!homeroom_first(&d), "bawaan: kepala sekolah di kiri");
        d.settings.homeroom_on_left = true;
        assert!(homeroom_first(&d), "wali kelas di kiri");
        d.settings.digital_signature = true;
        assert!(homeroom_first(&d), "tanda tangan digital ikut pindah");
        // data dari v0.2.5 (`principal_on_left`) kembali ke bawaan
        for old in [r#"{"principal_on_left": false}"#, r#"{"principal_on_left": true}"#] {
            let s: crate::model::Settings = serde_json::from_str(old).unwrap();
            assert!(!s.homeroom_on_left, "{old}");
        }
    }

    #[test]
    fn logo_only_when_embedded_image() {
        let mut d = data_with(Student { id: "1".into(), class_name: "IX-1".into(), ..Default::default() });
        d.settings.logo = String::new();
        assert!(!render(&d, &["1".into()], None).unwrap().contains("class=\"logo\""));
        d.settings.logo = "data:image/png;base64,SEKOLAH".into();
        d.settings.university_logo = "data:image/png;base64,KAMPUS".into();
        let html = render(&d, &["1".into()], None).unwrap();
        assert_eq!(html.matches("class=\"logo\"").count(), 2);
        // default: sekolah di kiri (sebelum judul), kampus di kanan (sesudah judul)
        assert!(html.find("SEKOLAH").unwrap() < html.find("NATIONAL PLUS CLASS").unwrap());
        assert!(html.find("NATIONAL PLUS CLASS").unwrap() < html.find("KAMPUS").unwrap());

        // tukar posisi: kampus di kiri, sekolah di kanan
        d.settings.logo_position = "right".into();
        d.settings.university_logo_position = "left".into();
        let swapped = render(&d, &["1".into()], None).unwrap();
        assert!(swapped.find("KAMPUS").unwrap() < swapped.find("NATIONAL PLUS CLASS").unwrap());
        assert!(swapped.find("NATIONAL PLUS CLASS").unwrap() < swapped.find("SEKOLAH").unwrap());

        d.settings.logo = "https://contoh.invalid/logo.png".into();
        d.settings.university_logo = "https://contoh.invalid/univ.png".into();
        assert!(!render(&d, &["1".into()], None).unwrap().contains("class=\"logo\""));
    }

    #[test]
    fn broken_custom_template_reports_error() {
        let d = AppData::default();
        let err = render(&d, &[], Some("{% for x in %}")).unwrap_err();
        assert!(err.contains("Template rapor bermasalah"));
    }
}
