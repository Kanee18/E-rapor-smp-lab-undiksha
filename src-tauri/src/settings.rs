//! Merapikan dan mengganti Pengaturan. Dipakai saat guru mengeklik Simpan di halaman Pengaturan dan saat
//! pengaturan dari guru lain diterima (`sharing.rs`).

use crate::grading::validate_grading;
use crate::importer::{ensure_class_configs, normalize_class};
use crate::model::{class_sort_key, AppData, Settings};
use std::collections::HashSet;

fn slug(s: &str) -> String {
    let base: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .take(16)
        .collect();
    if base.is_empty() {
        "item".into()
    } else {
        base
    }
}

/// Isi id yang kosong dan pastikan tidak ada id kembar.
fn fix_ids<T>(items: &mut [T], get: impl Fn(&mut T) -> (&mut String, String)) {
    let mut seen: HashSet<String> = HashSet::new();
    for it in items.iter_mut() {
        let (id, name) = get(it);
        let trimmed = id.trim().to_string();
        let mut candidate = if trimmed.is_empty() { slug(&name) } else { trimmed };
        let base = candidate.clone();
        let mut n = 2;
        while seen.contains(&candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        seen.insert(candidate.clone());
        *id = candidate;
    }
}

fn require_names<'a>(names: impl Iterator<Item = &'a String>, what: &str) -> Result<(), String> {
    for (i, n) in names.enumerate() {
        if n.trim().is_empty() {
            return Err(format!("{what} baris ke-{} belum diberi nama", i + 1));
        }
    }
    Ok(())
}

/// Periksa dan rapikan isian Pengaturan sebelum dipakai.
pub fn tidy(s: &mut Settings) -> Result<(), String> {
    validate_grading(&s.grading)?;
    for b in &mut s.grading.bands {
        b.code = b.code.trim().to_uppercase();
        b.label = b.label.trim().to_string();
    }
    require_names(s.subjects.iter().map(|x| &x.name), "Mapel")?;
    require_names(s.atl.iter().map(|x| &x.name), "Atribut ATL")?;
    require_names(s.projects.iter().map(|x| &x.name), "Proyek")?;
    fix_ids(&mut s.subjects, |x| (&mut x.id, x.name.clone()));
    fix_ids(&mut s.atl, |x| (&mut x.id, x.name.clone()));
    fix_ids(&mut s.projects, |x| (&mut x.id, x.name.clone()));
    crate::subjects::fill_sources(&mut s.subjects);
    s.narrative_bank.retain(|x| !x.text.trim().is_empty());
    for x in &mut s.narrative_bank {
        x.text = x.text.trim().to_string();
        x.category = x.category.trim().to_string();
    }
    fix_ids(&mut s.narrative_bank, |x| (&mut x.id, format!("k{}", x.category)));
    s.info_fields = crate::model::normalize_info_fields(&s.info_fields);
    for c in &mut s.classes {
        c.name = normalize_class(&c.name);
        c.homeroom_teacher = c.homeroom_teacher.trim().to_string();
    }
    s.classes.retain(|c| !c.name.is_empty());
    s.classes.sort_by_key(|c| class_sort_key(&c.name));
    s.classes.dedup_by(|a, b| a.name == b.name);
    if s.logo.is_empty() {
        s.logo = crate::model::default_school_logo();
    }
    Ok(())
}

/// Ganti Pengaturan. Nilai yang sudah tersimpan tetap menempel ke mapelnya walaupun "Sumber nilai"-nya berganti.
pub fn replace(data: &mut AppData, s: Settings) {
    crate::subjects::remember_sources(data);
    data.settings = s;
    crate::subjects::relink(data);
    ensure_class_configs(data);
}
