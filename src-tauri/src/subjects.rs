//! Mengenali mata pelajaran yang ditulis dengan cara berbeda.
//!
//! Untuk mapel yang sama, guru menulis "Bahasa Indonesia", "Bahasa Indo", "Bhs. Indonesia", "B. INDO",
//! "Indo", atau "Indonesia" saja: di Pengaturan ("Sumber nilai"), di judul kolom Excel, di nama sheet,
//! atau di nama file. Modul ini mengubah tulisan itu menjadi *identitas*: kelompok mapel baku
//! ("@B. INDO") ditambah kata pembeda, supaya semuanya bertemu di mapel yang sama.
//!
//! Kata pembeda tidak pernah dibuang: "Matematika Peminatan" ≠ "Matematika", "Sejarah Indonesia" ≠
//! "Bahasa Indonesia", "Agama Hindu" ≠ "Agama Islam". Kalau dua mapel sama-sama cocok, hasilnya
//! "tidak tahu" (guru yang memilih), supaya nilai tidak masuk ke mapel yang salah.

use crate::model::{canonical_key, AppData, Settings, SubjectConfig};
use crate::names::normalize_name;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Tulisan di kotak mapel template yang belum diisi guru. Dianggap kosong saat impor.
pub const PLACEHOLDER: &str = "Tulis nama mapel";

/// Satu kelompok mapel. Semua tulisan sudah dinormalkan (huruf besar, tanpa tanda baca) dan
/// ditulis tanpa kata "dan".
struct Group {
    /// Nama pendek baku, sama dengan judul kolom di rekap sekolah.
    short: &'static str,
    /// Berarti mapel ini di mana pun letaknya, juga di nama file dan judul tabel.
    strong: &'static [&'static str],
    /// Hanya dihitung kalau menjadi seluruh judulnya. "Olahraga" saja = PJOK, tetapi "Dinas Pendidikan,
    /// Pemuda dan Olahraga" di kop surat bukan.
    weak: &'static [&'static str],
    /// Kata tambahan yang tidak mengubah mapelnya.
    filler: &'static [&'static str],
}

const GROUPS: [Group; 20] = [
    Group { short: "IPAS", strong: &["IPAS", "ILMU PENGETAHUAN ALAM SOSIAL"], weak: &[], filler: &[] },
    Group {
        short: "IPA",
        strong: &["IPA", "ILMU PENGETAHUAN ALAM", "SAINS", "SCIENCE", "SCIENCES"],
        weak: &[],
        filler: &["NATURAL", "GENERAL"],
    },
    Group {
        short: "IPS",
        strong: &["IPS", "ILMU PENGETAHUAN SOSIAL", "SOCIAL STUDIES", "SOCIAL SCIENCE", "SOCIAL SCIENCES", "INDIVIDUALS SOCIETIES"],
        weak: &["SOSIAL", "SOCIAL"],
        filler: &[],
    },
    Group { short: "MAT", strong: &["MAT", "MTK", "MATEMATIKA", "MATH", "MATHS", "MATHEMATICS"], weak: &[], filler: &[] },
    Group {
        short: "PJOK",
        strong: &["PJOK", "PENJAS", "PENJASKES", "PENJASORKES", "PENDIDIKAN JASMANI", "PHYSICAL EDUCATION", "PHYSICAL HEALTH EDUCATION"],
        weak: &["OLAHRAGA", "JASMANI", "SPORT", "SPORTS", "PHE", "PE"],
        filler: &["JASMANI", "OLAHRAGA", "ORKES", "KESEHATAN", "REKREASI", "HEALTH"],
    },
    Group {
        short: "PANCASILA",
        strong: &["PANCASILA", "PPKN", "PKN", "KEWARGANEGARAAN", "CIVICS", "CIVIC EDUCATION"],
        weak: &["CITIZENSHIP"],
        filler: &["KEWARGANEGARAAN"],
    },
    Group {
        short: "AGAMA",
        strong: &["AGAMA", "RELIGION", "RELIGIOUS EDUCATION", "RELIGIOUS STUDIES"],
        weak: &[],
        filler: &["BUDI", "PEKERTI", "BP", "KEPERCAYAAN", "STUDIES"],
    },
    Group {
        short: "SENI",
        strong: &["SENI BUDAYA PRAKARYA", "SENI", "SENBUD", "SBDP", "SBK", "KESENIAN", "ART", "ARTS"],
        weak: &[],
        filler: &["BUDAYA", "KETERAMPILAN", "CULTURE", "CULTURAL"],
    },
    Group {
        short: "INFORMATIKA",
        strong: &["INFORMATIKA", "INFORMATICS", "TIK", "ICT", "COMPUTER SCIENCE", "TEKNOLOGI INFORMASI KOMUNIKASI", "TEKNOLOGI INFORMASI"],
        weak: &["KOMPUTER", "COMPUTER", "IT"],
        filler: &[],
    },
    Group {
        short: "KKA",
        strong: &["KKA", "KODING", "CODING", "KECERDASAN ARTIFISIAL", "KECERDASAN BUATAN"],
        weak: &[],
        filler: &["KECERDASAN", "ARTIFISIAL", "BUATAN", "ARTIFICIAL", "INTELLIGENCE", "AI", "KA"],
    },
    Group { short: "PRAKARYA", strong: &["PRAKARYA", "PKWU"], weak: &["KEWIRAUSAHAAN"], filler: &["KEWIRAUSAHAAN"] },
    Group { short: "FISIKA", strong: &["FISIKA", "PHYSICS"], weak: &[], filler: &[] },
    Group { short: "KIMIA", strong: &["KIMIA", "CHEMISTRY"], weak: &[], filler: &[] },
    Group { short: "BIOLOGI", strong: &["BIOLOGI", "BIOLOGY"], weak: &[], filler: &[] },
    Group { short: "EKONOMI", strong: &["EKONOMI", "ECONOMICS"], weak: &["ECONOMY"], filler: &[] },
    Group { short: "GEOGRAFI", strong: &["GEOGRAFI", "GEOGRAPHY"], weak: &[], filler: &[] },
    Group { short: "SEJARAH", strong: &["SEJARAH", "HISTORY"], weak: &[], filler: &[] },
    Group { short: "SOSIOLOGI", strong: &["SOSIOLOGI", "SOCIOLOGY"], weak: &["SOS"], filler: &[] },
    Group { short: "ANTROPOLOGI", strong: &["ANTROPOLOGI", "ANTHROPOLOGY"], weak: &[], filler: &[] },
    Group { short: "B. BALI", strong: &["BAHASA DAERAH BALI", "BAHASA AKSARA SASTRA BALI"], weak: &[], filler: &[] },
];

/// Mapel bahasa: nama pendek baku dan nama bahasanya. Dikenali sesudah kata "Bahasa"/"Bhs"/"B."
/// (boleh disingkat minimal 3 huruf: "B. Ind", "Bhs. Ingg"), atau kalau nama bahasa itu sendirian.
const LANGUAGES: [(&str, &[&str]); 9] = [
    ("B. INDO", &["INDONESIA", "INDONESIAN"]),
    ("B. ING", &["INGGRIS", "ENGLISH"]),
    ("B. BALI", &["BALI", "BALINESE", "DAERAH"]),
    ("B. JEPANG", &["JEPANG", "JAPANESE"]),
    ("B. MANDARIN", &["MANDARIN", "CHINESE", "TIONGHOA"]),
    ("B. JERMAN", &["JERMAN", "GERMAN"]),
    ("B. PRANCIS", &["PRANCIS", "PERANCIS", "FRENCH"]),
    ("B. ARAB", &["ARAB", "ARABIC"]),
    ("B. KOREA", &["KOREA", "KOREAN"]),
];

/// Kata umum yang tidak membedakan mapel.
const FILLER: [&str; 17] = [
    "MATA", "PELAJARAN", "MAPEL", "BIDANG", "STUDI", "SUBJECT", "NILAI", "THE", "PENDIDIKAN", "EDUCATION", "UMUM", "WAJIB",
    "TERPADU", "INTEGRATED", "TINGKAT", "LANGUAGE", "LANGUAGES",
];

/// Kata pembeda yang ditulis bermacam-macam: (kata baku, kelompok yang dimaksud kalau ditulis sendirian, tulisan).
const VARIANTS: [(&str, &str, &[&str]); 11] = [
    ("LANJUT", "", &["LANJUT", "LANJUTAN", "PEMINATAN", "MINAT", "ADVANCED", "TL"]),
    ("HINDU", "AGAMA", &["HINDU", "HINDUISM"]),
    ("ISLAM", "AGAMA", &["ISLAM", "ISLAMIC"]),
    ("KRISTEN", "AGAMA", &["KRISTEN", "PROTESTAN", "CHRISTIAN"]),
    ("KATOLIK", "AGAMA", &["KATOLIK", "KATHOLIK", "CATHOLIC"]),
    ("BUDDHA", "AGAMA", &["BUDDHA", "BUDHA", "BUDDHISM"]),
    ("KHONGHUCU", "AGAMA", &["KHONGHUCU", "KONGHUCU"]),
    ("RUPA", "SENI", &["RUPA", "VISUAL"]),
    ("MUSIK", "SENI", &["MUSIK", "MUSIC"]),
    ("TARI", "SENI", &["TARI", "DANCE"]),
    ("TEATER", "SENI", &["TEATER", "THEATRE", "THEATER", "DRAMA"]),
];

/// Kata di nama file, nama sheet, dan judul tabel yang jelas bukan nama mapel.
const TEXT_NOISE: [&str; 36] = [
    "REKAP", "REKAPITULASI", "DAFTAR", "LEGER", "DATA", "TABEL", "FILE", "SHEET", "TEMPLATE", "SISWA", "PH", "NH", "UH", "PTS",
    "STS", "SAS", "PAS", "UTS", "UAS", "PSTS", "PSAS", "ULANGAN", "HARIAN", "PENILAIAN", "SUMATIF", "FORMATIF", "TENGAH", "AKHIR",
    "GANJIL", "GENAP", "TAHUN", "AJARAN", "TP", "SD", "SMP", "SMA",
];

const GRADES: [&str; 12] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"];

type Identity = BTreeSet<String>;

fn is_grade(w: &str) -> bool {
    GRADES.contains(&w) || w.parse::<u32>().is_ok_and(|n| (1..=12).contains(&n))
}

/// Nama bahasa dari kata yang boleh disingkat: "INDO" → "B. INDO". `None` kalau bukan bahasa atau
/// singkatannya bisa berarti dua bahasa.
fn language(word: &str) -> Option<&'static str> {
    if word.chars().count() < 3 {
        return None;
    }
    let mut hits = LANGUAGES.iter().filter(|(_, names)| names.iter().any(|n| n.starts_with(word)));
    let first = hits.next()?;
    hits.next().is_none().then_some(first.0)
}

/// Kata yang dikenal modul ini (untuk memaklumi salah ketik satu huruf).
fn vocabulary() -> impl Iterator<Item = &'static str> {
    GROUPS
        .iter()
        .flat_map(|g| g.strong.iter().chain(g.weak).chain(g.filler))
        .chain(LANGUAGES.iter().flat_map(|(_, n)| n.iter()))
        .chain(VARIANTS.iter().flat_map(|(_, _, w)| w.iter()))
        .chain(FILLER.iter())
        .flat_map(|p| p.split(' '))
}

/// Beda satu huruf (salah, kurang, atau lebih satu) atau dua huruf bersebelahan tertukar.
fn one_typo(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[start..], &b[start..]);
    if ra.is_empty() && rb.is_empty() {
        return true;
    }
    if a.len() == b.len() {
        return ra[1..] == rb[1..] || (ra.len() > 1 && ra[0] == rb[1] && ra[1] == rb[0] && ra[2..] == rb[2..]);
    }
    if a.len() > b.len() { ra[1..] == *rb } else { *ra == rb[1..] }
}

/// Teks → kata-kata yang sudah dirapikan: singkatan dibuka ("BHS" → "BAHASA", "PAH" → "AGAMA HINDU"),
/// kata yang menempel dipisah ("BINDO" → "BAHASA INDO"), keterangan kelas/semester dibuang.
fn words(text: &str, fix_typos: bool) -> Vec<String> {
    let raw: Vec<String> = normalize_name(text).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
    // "I.P.A" → "IPA", "P.J.O.K" → "PJOK"
    let letter = |w: &String| w.len() == 1 && w.chars().all(|c| c.is_ascii_alphabetic());
    let mut joined: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let run = raw[i..].iter().take_while(|w| letter(w)).count();
        if run >= 2 {
            joined.push(raw[i..i + run].concat());
            i += run;
        } else {
            joined.push(raw[i].clone());
            i += 1;
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < joined.len() {
        let w = joined[i].as_str();
        let next = joined.get(i + 1).map(String::as_str).unwrap_or("");
        i += 1;
        match w {
            "DAN" | "AND" => {}
            // "Kelas IX-1" / "Semester 1" bukan bagian nama mapel
            "KELAS" | "KLS" | "GRADE" if is_grade(next) => {
                i += 1;
                if joined.get(i).is_some_and(|s| s.len() <= 2) {
                    i += 1;
                }
            }
            "SEMESTER" | "SMT" | "SEM" => {
                if is_grade(next) || matches!(next, "GANJIL" | "GENAP") {
                    i += 1;
                }
            }
            "BAHASA" | "BHS" | "BHSA" | "BAHSA" | "BHASA" | "BASA" => out.push("BAHASA".into()),
            "B" if language(next).is_some() => out.push("BAHASA".into()),
            _ if fix_typos && w.len() >= 5 && one_typo(w, "BAHASA") && language(next).is_some() => out.push("BAHASA".into()),
            "BIN" => out.extend(["BAHASA".into(), "INDONESIA".into()]),
            "BIG" => out.extend(["BAHASA".into(), "INGGRIS".into()]),
            "PEND" | "PENDD" | "PDDKN" => out.push("PENDIDIKAN".into()),
            "PAH" | "PAHBP" => out.extend(["AGAMA".into(), "HINDU".into()]),
            "PAI" | "PAIBP" => out.extend(["AGAMA".into(), "ISLAM".into()]),
            "P" | "PP" if next == "KN" => {
                out.push("PKN".into());
                i += 1;
            }
            "OLAH" if next == "RAGA" => {
                out.push("OLAHRAGA".into());
                i += 1;
            }
            "MUATAN" if next == "LOKAL" => {
                out.push("MULOK".into());
                i += 1;
            }
            _ => {
                let known = vocabulary().any(|v| v == w);
                let glued = ["BAHASA", "BHS", "B"].iter().filter_map(|p| w.strip_prefix(p)).find(|rest| language(rest).is_some());
                if known {
                    out.push(w.to_string());
                } else if let Some(rest) = glued {
                    out.extend(["BAHASA".to_string(), rest.to_string()]);
                } else if let Some(v) = (fix_typos && w.len() >= 6).then(|| vocabulary().find(|v| v.len() >= 6 && one_typo(w, v))).flatten() {
                    out.push(v.to_string());
                } else {
                    out.push(w.to_string());
                }
            }
        }
    }
    out
}

/// Pisahkan kelompok mapel yang disebut di antara kata-kata: (kelompok, sisa kata).
fn take_groups(words: &[String]) -> (BTreeSet<&'static str>, Vec<String>) {
    let mut found = BTreeSet::new();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < words.len() {
        // frasa terpanjang dulu: "Computer Science" = Informatika, bukan IPA
        let phrase = GROUPS
            .iter()
            .flat_map(|g| g.strong.iter().map(move |p| (g.short, p.split(' ').count(), *p)))
            .filter(|(_, n, p)| i + n <= words.len() && words[i..i + n].join(" ") == *p)
            .max_by_key(|(_, n, _)| *n);
        if let Some((short, n, _)) = phrase {
            found.insert(short);
            i += n;
            continue;
        }
        // "Bahasa Indonesia", "Bahasa dan Sastra Indonesia"
        let name_at = i + 1 + usize::from(words.get(i + 1).is_some_and(|w| w == "SASTRA"));
        match words.get(name_at).filter(|_| words[i] == "BAHASA").and_then(|w| language(w)) {
            Some(lang) => {
                found.insert(lang);
                i = name_at + 1;
            }
            None => {
                rest.push(words[i].clone());
                i += 1;
            }
        }
    }
    (found, rest)
}

/// Kelompok untuk judul yang tinggal satu kata: "Indo", "Olahraga", "Matem", "PendidikanPancasila".
fn single_word_group(w: &str) -> Option<&'static str> {
    let exact = GROUPS
        .iter()
        .find(|g| g.strong.iter().chain(g.weak).any(|p| p.replace(' ', "") == w))
        .map(|g| g.short)
        .or_else(|| LANGUAGES.iter().find(|(_, n)| n.contains(&w)).map(|(s, _)| *s));
    if exact.is_some() || w.chars().count() < 3 {
        return exact;
    }
    // singkatan dengan memotong kata, asal hanya bisa berarti satu mapel
    let mut hits: BTreeSet<&'static str> = GROUPS
        .iter()
        .filter(|g| g.strong.iter().chain(g.weak).any(|p| !p.contains(' ') && p.starts_with(w)))
        .map(|g| g.short)
        .collect();
    hits.extend(LANGUAGES.iter().filter(|(_, n)| n.iter().any(|p| p.starts_with(w))).map(|(s, _)| *s));
    if hits.len() == 1 { hits.pop_first() } else { None }
}

fn variant(w: &str) -> Option<(&'static str, &'static str)> {
    VARIANTS.iter().find(|(_, _, forms)| forms.contains(&w)).map(|(base, group, _)| (*base, *group))
}

fn identity_of(words: &[String]) -> Identity {
    let mut words = words.to_vec();
    if words.iter().any(|w| w == "LANGUAGE") {
        // "Language and Literature: Bahasa Indonesia", "Language Acquisition: English"
        words.retain(|w| !matches!(w.as_str(), "LITERATURE" | "ACQUISITION"));
    }
    let (mut found, rest) = take_groups(&words);
    let extra: Vec<&str> = GROUPS.iter().filter(|g| found.contains(g.short)).flat_map(|g| g.filler.iter().copied()).collect();
    let mut out = Identity::new();
    let mut plain: Vec<String> = Vec::new();
    let mut implied = "";
    for w in rest.into_iter().filter(|w| !FILLER.contains(&w.as_str()) && !extra.contains(&w.as_str())) {
        match variant(&w) {
            Some((base, group)) => {
                implied = if group.is_empty() { implied } else { group };
                out.insert(base.to_string());
            }
            None if w == "INDONESIAN" && !found.is_empty() => plain.push("INDONESIA".into()),
            None => plain.push(w),
        }
    }
    // "Mulok Bahasa Bali" = Bahasa Bali, tetapi "Mulok" saja tetap nama mapel
    if plain.len() + found.len() > 1 {
        plain.retain(|w| w != "MULOK");
    }
    if found.is_empty() {
        match plain.as_slice() {
            // "Hindu" saja = Agama Hindu, "Seni" tidak perlu ditulis untuk "Musik"
            [] if !implied.is_empty() => {
                found.insert(implied);
            }
            [only] => {
                if let Some(g) = single_word_group(only) {
                    found.insert(g);
                    plain.clear();
                }
            }
            _ => {}
        }
    }
    out.extend(found.iter().map(|g| format!("@{g}")));
    out.extend(plain);
    out
}

/// Identitas judul/nama mapel. Kosong kalau tulisannya bukan nama mapel ("Nilai", "Semester 1").
fn identity(label: &str) -> Identity {
    identity_of(&words(label, true))
}

fn groups(id: &Identity) -> Vec<&String> {
    id.iter().filter(|w| w.starts_with('@')).collect()
}

fn same(a: &Identity, b: &Identity) -> bool {
    !a.is_empty() && a == b
}

/// Salah satunya lebih umum: "Agama" dan "Agama Hindu", "Seni Budaya" dan "Seni Tari".
fn broader(a: &Identity, b: &Identity) -> bool {
    ["AGAMA", "SENI"].iter().any(|g| {
        let tag = format!("@{g}");
        let kinds = |id: &Identity| id.iter().filter(|w| variant(w).is_some_and(|(_, of)| of == *g)).count();
        let base = |id: &Identity| id.iter().filter(|w| variant(w).is_none_or(|(_, of)| of != *g)).cloned().collect::<Identity>();
        a.contains(&tag) && b.contains(&tag) && base(a) == base(b) && (kinds(a) == 0) != (kinds(b) == 0)
    })
}

/// Dua tulisan untuk mapel yang sama? "B. INDO" = "Bahasa Indonesia".
pub fn same_subject(a: &str, b: &str) -> bool {
    same(&identity(a), &identity(b))
}

/// Apakah seluruh tulisan ini nama mata pelajaran yang dikenal? Nama sheet "IPA" bukan kelas "I-PA",
/// tetapi "XI IPA 1" memang nama kelas.
pub fn is_subject(text: &str) -> bool {
    let id = identity(text);
    !groups(&id).is_empty() && id.iter().all(|w| w.starts_with('@') || variant(w).is_some())
}

/// Apakah tulisan ini berisi nama mapel? "Nilai", "Semester 1", dan kotak template yang belum diisi: tidak.
pub fn names_something(text: &str) -> bool {
    !is_placeholder(text) && !identity(text).is_empty()
}

pub fn is_placeholder(text: &str) -> bool {
    normalize_name(text) == normalize_name(PLACEHOLDER)
}

/// Judul bawah berulang sesudah judul lain ("PH, PTS, PH") = mapel berikutnya, yang namanya belum ditulis
/// di atasnya. Tanpa ini nilainya ikut masuk ke mapel di sebelah kirinya. "PH, PH, PTS" tetap satu mapel.
pub fn starts_over(seen: &[String], next: &str) -> bool {
    !next.is_empty() && seen.last().is_some_and(|l| l != next) && seen.iter().any(|s| s == next)
}

// ---------------------------------------------------------------- mencocokkan judul ke mapel

/// Mapel di Pengaturan yang sudah diurai. "Sumber nilai" boleh berisi beberapa nama: "B. Indo / Indonesia".
struct Known {
    key: String,
    sources: Vec<(String, Identity)>,
    name_key: String,
    name_id: Identity,
}

impl Known {
    fn new(s: &SubjectConfig) -> Self {
        let mut sources = vec![(canonical_key(&s.source_key), identity(&s.source_key))];
        if s.source_key.contains(['/', ',', ';', '|']) {
            sources.extend(s.source_key.split(['/', ',', ';', '|']).map(|p| (canonical_key(p), identity(p))));
        }
        sources.retain(|(k, _)| !k.is_empty());
        Known { key: canonical_key(&s.source_key), sources, name_key: canonical_key(&s.name), name_id: identity(&s.name) }
    }

    /// Nama di rapor ikut dipakai, kecuali "Sumber nilai" jelas menunjuk mapel lain
    /// (nama "Science (IPA)" dengan sumber "BIOLOGI" tidak mengambil kolom "IPA").
    fn name_counts(&self, label: &Identity) -> bool {
        let src = groups(&self.sources[0].1);
        src.is_empty() || src == groups(label)
    }

    /// Seberapa yakin judul ini mapel ini (0 = persis). `None` = bukan.
    fn rank(&self, key: &str, id: &Identity) -> Option<usize> {
        if self.sources.is_empty() || key.is_empty() {
            return None;
        }
        if self.sources.iter().any(|(k, _)| k == key) {
            Some(0)
        } else if self.name_key == key {
            Some(1)
        } else if self.sources.iter().any(|(_, s)| same(s, id)) {
            Some(2)
        } else if self.name_counts(id) && same(&self.name_id, id) {
            Some(3)
        } else if self.sources.iter().any(|(_, s)| broader(s, id)) || (self.name_counts(id) && broader(&self.name_id, id)) {
            Some(4)
        } else {
            None
        }
    }
}
const RANKS: usize = 5;

/// Pasangkan judul-judul dari SATU file ke mapel: untuk tiap judul, indeks mapelnya atau `None`.
/// Yang persis didahulukan, dan satu mapel hanya diisi satu judul: kalau file punya kolom "IPA" dan
/// "SCIENCE", nilai keduanya tidak tercampur.
pub fn assign(subjects: &[SubjectConfig], labels: &[String]) -> Vec<Option<usize>> {
    let known: Vec<Known> = subjects.iter().map(Known::new).collect();
    let keys: Vec<String> = labels.iter().map(|l| canonical_key(l)).collect();
    let ids: Vec<Identity> = labels.iter().map(|l| identity(l)).collect();
    let mut out: Vec<Option<usize>> = vec![None; labels.len()];
    let mut taken: BTreeMap<&str, &str> = BTreeMap::new(); // kunci mapel → judul yang memakainya
    let mut stuck: HashSet<&str> = HashSet::new();
    for rank in 0..RANKS {
        let mut want: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new(); // mapel → judul yang memintanya
        let mut pick: BTreeMap<&str, usize> = BTreeMap::new();
        let open: Vec<usize> = (0..labels.len()).filter(|&i| out[i].is_none() && !stuck.contains(keys[i].as_str())).collect();
        for i in open {
            let hits: Vec<usize> = (0..known.len())
                .filter(|&k| known[k].rank(&keys[i], &ids[i]) == Some(rank) && taken.get(known[k].key.as_str()).is_none_or(|l| *l == keys[i]))
                .collect();
            let distinct: BTreeSet<&str> = hits.iter().map(|&k| known[k].key.as_str()).collect();
            match distinct.len() {
                0 => {}
                1 => {
                    pick.insert(&keys[i], hits[0]);
                    want.entry(known[hits[0]].key.as_str()).or_default().insert(&keys[i]);
                }
                _ => {
                    stuck.insert(&keys[i]); // dua mapel sama-sama cocok: guru yang memilih
                }
            }
        }
        for (subject, askers) in want {
            if askers.len() > 1 {
                stuck.extend(askers);
                continue;
            }
            let label = askers.into_iter().next().unwrap_or_default();
            taken.insert(subject, label);
            for i in (0..labels.len()).filter(|&i| keys[i] == label) {
                out[i] = pick.get(label).copied();
            }
        }
    }
    out
}

/// Mapel di Pengaturan untuk satu judul.
pub fn find<'a>(subjects: &'a [SubjectConfig], label: &str) -> Option<&'a SubjectConfig> {
    assign(subjects, &[label.to_string()])[0].map(|i| &subjects[i])
}

/// Nama penyimpanan untuk judul-judul dari satu file: "Sumber nilai" mapel di Pengaturan; kalau mapelnya
/// belum ada di Pengaturan, judul setara yang pernah diimpor; selain itu judulnya sendiri.
pub fn storage_labels(data: &AppData, labels: &[String]) -> Vec<String> {
    let linked = assign(&data.settings.subjects, labels);
    let others: Vec<SubjectConfig> = off_report_labels(data)
        .into_iter()
        .map(|c| SubjectConfig { name: c.clone(), source_key: c, ..Default::default() })
        .collect();
    let rest: Vec<String> = labels.iter().zip(&linked).filter(|(_, l)| l.is_none()).map(|(s, _)| s.clone()).collect();
    let mut earlier = assign(&others, &rest).into_iter();
    labels
        .iter()
        .zip(linked)
        .map(|(label, link)| match link {
            Some(i) => data.settings.subjects[i].source_key.trim().to_string(),
            None => match earlier.next().flatten() {
                Some(i) => others[i].source_key.clone(),
                None => label.trim().to_string(),
            },
        })
        .collect()
}

/// Judul kolom yang pernah diimpor dan mapelnya belum ada di Pengaturan.
pub fn off_report_labels(data: &AppData) -> Vec<String> {
    data.score_columns.iter().filter(|c| names_something(c) && find(&data.settings.subjects, c).is_none()).cloned().collect()
}

/// Mapel di Pengaturan yang disebut di nama sheet, nama file, atau judul tabel ("Nilai Bhs Indo IX-1").
/// `None` kalau tidak ada atau lebih dari satu.
pub fn mentioned<'a>(subjects: &'a [SubjectConfig], text: &str) -> Option<&'a SubjectConfig> {
    let w = words(text, false);
    let plain = format!(" {} ", normalize_name(text));
    let seen = [whole_text_identity(&w), text_identity(&w)];
    // mapel di luar daftar baku ("Tata Boga"): namanya harus tertulis utuh
    let literal = |t: &str, id: &Identity| {
        let n = normalize_name(t);
        groups(id).is_empty() && n.len() >= 3 && plain.contains(&format!(" {n} "))
    };
    let known: Vec<(Known, &SubjectConfig)> =
        subjects.iter().filter(|s| !canonical_key(&s.source_key).is_empty()).map(|s| (Known::new(s), s)).collect();
    for level in 0..3 {
        let mut hits: BTreeMap<&str, &SubjectConfig> = BTreeMap::new();
        for (k, s) in &known {
            let any = |test: &dyn Fn(&Identity, &Identity) -> bool| {
                seen.iter().any(|t| k.sources.iter().any(|(_, i)| test(i, t)) || (k.name_counts(t) && test(&k.name_id, t)))
            };
            let hit = match level {
                0 => any(&same),
                1 => literal(&s.source_key, &k.sources[0].1) || literal(&s.name, &k.name_id),
                _ => any(&broader),
            };
            if hit {
                hits.entry(k.key.as_str()).or_insert(s);
            }
        }
        match hits.len() {
            0 => {}
            1 => return hits.into_values().next(),
            _ => return None,
        }
    }
    None
}

/// Nama pendek baku mapel yang disebut di teks, untuk mapel yang belum ada di Pengaturan ("Nilai Matematika" → "MAT").
pub fn mentioned_group(text: &str) -> Option<String> {
    let w = words(text, false);
    [whole_text_identity(&w), text_identity(&w)].iter().find_map(|id| match groups(id).as_slice() {
        [only] if id.len() == 1 => Some(only.trim_start_matches('@').to_string()),
        _ => None,
    })
}

/// Teks dianggap nama mapel seluruhnya setelah kata "nilai", "rekap", kelas, dan angka dibuang.
fn whole_text_identity(words: &[String]) -> Identity {
    let core: Vec<String> = words
        .iter()
        .filter(|w| !TEXT_NOISE.contains(&w.as_str()) && !is_grade(w) && !w.chars().all(|c| c.is_ascii_digit()))
        .cloned()
        .collect();
    identity_of(&core)
}

/// Hanya mapel yang jelas disebut di dalam kalimat, beserta pembedanya ("Matematika Peminatan").
fn text_identity(words: &[String]) -> Identity {
    let (found, rest) = take_groups(words);
    let mut out: Identity = found.iter().map(|g| format!("@{g}")).collect();
    for w in &rest {
        if let Some((base, group)) = variant(w) {
            if !found.is_empty() && (group.is_empty() || found.contains(group)) {
                out.insert(base.to_string());
            }
        } else if found.contains("SEJARAH") && w.starts_with("INDONESIA") {
            out.insert("INDONESIA".into());
        }
    }
    out
}

/// Judul kolom rekap dan mapel di rapor yang dipasangkan, untuk ditampilkan sebelum impor.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SubjectLink {
    /// Judul kolom di file.
    pub label: String,
    /// Nama mapel di rapor.
    pub subject: String,
}

/// (pasangan judul → mapel rapor, mapel rapor yang kolomnya tidak ada di file).
pub fn links(settings: &Settings, labels: &[String]) -> (Vec<SubjectLink>, Vec<String>) {
    let found = assign(&settings.subjects, labels);
    let mut links = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for (label, i) in labels.iter().zip(found) {
        let Some(i) = i else { continue };
        let key = canonical_key(&settings.subjects[i].source_key);
        for s in settings.subjects.iter().filter(|s| canonical_key(&s.source_key) == key) {
            links.push(SubjectLink { label: label.clone(), subject: s.name.clone() });
        }
        used.insert(key);
    }
    let missing = settings.subjects.iter().filter(|s| !used.contains(&canonical_key(&s.source_key))).map(|s| s.name.clone()).collect();
    (links, missing)
}

// ---------------------------------------------------------------- merapikan Pengaturan & nilai tersimpan

/// "Sumber nilai" yang dikosongkan diisi sendiri dari nama di rapor: "Language: English" → "B. ING",
/// mapel di luar daftar baku → namanya sendiri.
pub fn fill_sources(subjects: &mut [SubjectConfig]) {
    for i in 0..subjects.len() {
        if !canonical_key(&subjects[i].source_key).is_empty() {
            continue;
        }
        let id = identity(&subjects[i].name);
        let short = match groups(&id).as_slice() {
            [only] if id.len() == 1 => only.trim_start_matches('@').to_string(),
            _ => String::new(),
        };
        let name = subjects[i].name.trim().to_string();
        let free = |c: &String| !canonical_key(c).is_empty() && !subjects.iter().any(|s| canonical_key(&s.source_key) == canonical_key(c));
        if let Some(c) = [short, name].into_iter().find(free) {
            subjects[i].source_key = c;
        }
    }
}

/// Catat "Sumber nilai" yang sudah punya nilai, supaya nilainya tetap dikenali sesudah sumbernya diganti.
/// Dipanggil sebelum Pengaturan diganti.
pub fn remember_sources(data: &mut AppData) {
    data.score_columns = labels_with_scores(data);
}

/// Semua judul nilai yang dikenal data ini: yang pernah diimpor + "Sumber nilai" yang sudah berisi nilai.
pub fn labels_with_scores(data: &AppData) -> Vec<String> {
    let stored: HashSet<&String> = data.students.iter().flat_map(|s| s.scores.keys()).collect();
    let mut out = data.score_columns.clone();
    for s in &data.settings.subjects {
        let key = canonical_key(&s.source_key);
        if stored.contains(&key) && !out.iter().any(|c| canonical_key(c) == key) {
            out.push(s.source_key.trim().to_string());
        }
    }
    out
}

/// Satukan nilai yang tersimpan dengan tulisan lain ke mapelnya di Pengaturan, mis. nilai dari kolom
/// "B. INDO" setelah "Sumber nilai" diganti menjadi "Indo". Nilai hanya dipindah kalau tidak ada siswa
/// yang nilainya berbeda di kedua kolom; kalau ada, semuanya dibiarkan. Mengembalikan jumlah kolom yang disatukan.
pub fn relink(data: &mut AppData) -> usize {
    let claimed: HashSet<String> = data.settings.subjects.iter().map(|s| canonical_key(&s.source_key)).filter(|k| !k.is_empty()).collect();
    let stored: BTreeSet<String> = data.students.iter().flat_map(|s| s.scores.keys()).filter(|k| !claimed.contains(*k)).cloned().collect();
    // sumber tujuan → kunci-kunci yang sebenarnya mapel itu
    let mut moves: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in stored {
        let label = data.score_columns.iter().find(|c| canonical_key(c) == key).cloned().unwrap_or_else(|| key.clone());
        if let Some(s) = find(&data.settings.subjects, &label) {
            moves.entry(s.source_key.trim().to_string()).or_default().push(key);
        }
    }
    let mut done = 0;
    for (source, keys) in moves {
        let target = canonical_key(&source);
        let clash = data.students.iter().any(|s| {
            let entries: Vec<_> = keys.iter().chain([&target]).filter_map(|k| s.scores.get(k)).collect();
            [0, 1, 2, 3].iter().any(|slot| {
                let vals: Vec<f64> = entries.iter().filter_map(|e| [e.ph, e.pts, e.manual, e.sas][*slot]).collect();
                vals.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-9)
            })
        });
        if clash {
            continue;
        }
        for s in &mut data.students {
            for k in &keys {
                let Some(old) = s.scores.remove(k) else { continue };
                let e = s.scores.entry(target.clone()).or_default();
                e.ph = e.ph.or(old.ph);
                e.pts = e.pts.or(old.pts);
                e.manual = e.manual.or(old.manual);
                e.sas = e.sas.or(old.sas);
            }
        }
        data.score_columns.retain(|c| !keys.contains(&canonical_key(c)));
        if !data.score_columns.iter().any(|c| canonical_key(c) == target) {
            data.score_columns.push(source);
        }
        done += keys.len();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ScoreEntry, Student};

    fn sub(name: &str, source: &str) -> SubjectConfig {
        SubjectConfig { id: canonical_key(name), name: name.into(), source_key: source.into(), indicator: String::new() }
    }

    #[test]
    fn many_spellings_of_bahasa_indonesia_are_one_subject() {
        let forms = [
            "B. INDO", "B.Indo", "b indo", "BINDO", "Indo", "indonesia", "Bahasa Indo", "bahasa Indo", "Bahasa Indonesia",
            "BAHASA INDONESIA", "Bhs. Indonesia", "Bhs Indo", "B. Indonesia", "B.Ind", "BIN", "Mapel Bahasa Indonesia", "Indonesian",
            "Language: Bahasa Indonesia", "Language and Literature: Bahasa Indonesia", "Bahasa Indonesa", "Bahasa Indoensia",
            "BAHASAINDONESIA", "Nilai B. Indo", "Bahasa Indonesia Kelas IX-1", "Bahasa dan Sastra Indonesia", "Bahas Indonesia",
        ];
        for a in forms {
            for b in forms {
                assert!(same_subject(a, b), "{a} = {b}: {:?} / {:?}", identity(a), identity(b));
            }
        }
    }

    #[test]
    fn other_subjects_with_their_usual_spellings() {
        for group in [
            &["B. ING", "Inggris", "Bahasa Inggris", "Bhs. Inggris", "English", "Language: English", "B.Ingg", "BING", "Bahasa Ingris"][..],
            &["MAT", "Matematika", "MTK", "Mathematics", "Math", "Matematika (Umum)", "Matematika Wajib", "Matem", "Matemtika"],
            &["IPA", "Science", "Science (IPA)", "Sains", "Ilmu Pengetahuan Alam", "IPA Terpadu", "I.P.A"],
            &["IPS", "Ilmu Pengetahuan Sosial", "Social Studies", "IPS Terpadu"],
            &["IPAS", "Ilmu Pengetahuan Alam dan Sosial"],
            &["PJOK", "Penjas", "Penjaskes", "Olahraga", "Olah Raga", "Pendidikan Jasmani, Olahraga, dan Kesehatan", "Physical Education"],
            &["PANCASILA", "PPKn", "PKn", "P.Kn", "Pendidikan Pancasila", "Pendidikan Pancasila dan Kewarganegaraan"],
            &["AGAMA", "Pendidikan Agama", "Pend. Agama dan Budi Pekerti", "Religion"],
            &["Agama Hindu", "PAH", "Pendidikan Agama Hindu dan Budi Pekerti", "Hindu", "Pend. Agama Hindu & BP"],
            &["SENI", "Seni Budaya", "SBdP", "Senbud", "Seni Budaya dan Prakarya", "Arts"],
            &["Seni Tari", "Tari", "Seni Budaya (Tari)"],
            &["INFORMATIKA", "TIK", "Komputer", "Computer Science", "Informatics"],
            &["KKA", "Koding dan Kecerdasan Artifisial", "Koding", "Koding & KA"],
            &["B. BALI", "Bahasa Bali", "Bhs. Bali", "Bali", "Bahasa Daerah", "Mulok Bahasa Bali", "Bahasa, Aksara, dan Sastra Bali"],
            &["PRAKARYA", "Prakarya dan Kewirausahaan", "PKWU"],
            &["Matematika Peminatan", "Matematika Tingkat Lanjut", "MTK Peminatan", "Mat Lanjut"],
            &["Sejarah", "History"],
            &["Tata Boga", "Mapel Tata Boga", "TATA  BOGA"],
            &["Mulok", "Muatan Lokal"],
        ] {
            for w in group.windows(2) {
                assert!(same_subject(w[0], w[1]), "{} = {}: {:?} / {:?}", w[0], w[1], identity(w[0]), identity(w[1]));
            }
        }
    }

    #[test]
    fn different_subjects_stay_different() {
        for (a, b) in [
            ("Bahasa Indonesia", "Bahasa Inggris"),
            ("Bahasa Indonesia", "Sejarah Indonesia"),
            ("Bahasa Indonesia", "Bahasa Indonesia Tingkat Lanjut"),
            ("Matematika", "Matematika Peminatan"),
            ("Agama Hindu", "Agama Islam"),
            ("Seni Tari", "Seni Musik"),
            ("IPA", "IPS"),
            ("IPA", "IPAS"),
            ("IPA", "IPA/IPS"),
            ("IPA", "Fisika"),
            ("Informatika", "KKA"),
            ("Science", "Computer Science"),
            ("Seni Budaya", "Prakarya"),
            ("Bahasa Bali", "Bahasa Indonesia"),
            ("Bahasa Inggris", "English Conversation"),
            ("Tata Boga", "Tata Busana"),
            ("Mulok", "Bahasa Bali"),
            ("Sosiologi", "IPS"),
            ("", ""),
            ("Nilai", "Mata Pelajaran"),
        ] {
            assert!(!same_subject(a, b), "{a} ≠ {b}: {:?} / {:?}", identity(a), identity(b));
        }
    }

    #[test]
    fn every_way_teachers_fill_the_source_finds_the_column() {
        // laporan guru: "Sumber nilai" diisi bahasa Indo / Indo / Indonesia, judul di Excel lain lagi
        for source in ["B. INDO", "bahasa Indo", "Indo", "Indonesia", "Bahasa Indonesia", "Bhs. Indonesia", "B. Indo / Indonesia"] {
            let cfg = vec![sub("Science (IPA)", "IPA"), sub("Language: Bahasa Indonesia", source), sub("Language: English", "B. ING")];
            for label in ["B. INDO", "INDO", "INDONESIA", "BAHASA INDO", "BAHASA INDONESIA", "BHS. INDONESIA", "BINDO"] {
                assert_eq!(find(&cfg, label).map(|s| s.name.as_str()), Some("Language: Bahasa Indonesia"), "sumber {source:?}, kolom {label:?}");
            }
        }
    }

    #[test]
    fn school_recap_titles_do_not_get_mixed_up() {
        let labels: Vec<String> =
            ["AGAMA", "PANCASILA", "B. INDO", "MAT", "IPA", "IPS", "B. ING", "PJOK", "INFORMATIKA", "KKA", "SENI", "B. BALI"].map(String::from).to_vec();
        let cfg = vec![
            sub("Science", "Sains"),
            sub("Bahasa Indonesia", "Indo"),
            sub("English", "Inggris"),
            sub("Balinese", "Bali"),
            sub("Arts", "Seni Budaya"),
            sub("Religion", "Pendidikan Agama Hindu dan Budi Pekerti"),
            sub("Coding", "Koding"),
            sub("ICT", "TIK"),
            sub("Mathematics", "Matematika"),
            sub("Civics", "PPKn"),
            sub("PE", "Olahraga"),
            sub("Social Studies", "IPS"),
        ];
        let got: Vec<Option<&str>> = assign(&cfg, &labels).into_iter().map(|i| i.map(|i| cfg[i].name.as_str())).collect();
        assert_eq!(
            got,
            ["Religion", "Civics", "Bahasa Indonesia", "Mathematics", "Science", "Social Studies", "English", "PE", "ICT", "Coding", "Arts", "Balinese"]
                .map(Some)
        );
    }

    #[test]
    fn one_subject_takes_only_one_column_of_a_file() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // yang persis menang, kolom satunya tidak ikut tercampur
        assert_eq!(assign(&[sub("Science (IPA)", "IPA")], &l(&["SCIENCE", "IPA"])), [None, Some(0)]);
        // dua kolom sama-sama hanya mirip: tidak menebak
        assert_eq!(assign(&[sub("Sains", "Sains")], &l(&["SCIENCE", "IPA"])), [None, None]);
        // dua mapel di Pengaturan sama-sama cocok: tidak menebak
        assert_eq!(assign(&[sub("Science", "Science"), sub("IPA", "IPA")], &l(&["Ilmu Pengetahuan Alam"])), [None]);
        // judul yang sama di beberapa kolom tetap satu judul
        assert_eq!(assign(&[sub("Math", "MAT")], &l(&["Matematika", "MATEMATIKA"])), [Some(0), Some(0)]);
        // "Agama" di rapor, guru agama menulis "Agama Hindu"
        assert_eq!(assign(&[sub("Religion", "AGAMA")], &l(&["Agama Hindu"])), [Some(0)]);
        assert_eq!(assign(&[sub("Agama Islam", "Agama Islam")], &l(&["Agama Hindu"])), [None]);
        // nama di rapor dipakai kalau sumbernya tidak menunjuk mapel lain
        assert_eq!(assign(&[sub("Science (IPA)", "BIOLOGI")], &l(&["IPA"])), [None]);
        assert_eq!(assign(&[sub("Science (IPA)", "kolom 3")], &l(&["IPA"])), [Some(0)]);
        // mapel tanpa sumber tidak ikut dicocokkan
        assert_eq!(assign(&[sub("Math", "")], &l(&["MAT", ""])), [None, None]);
    }

    #[test]
    fn subject_is_found_in_file_and_sheet_names_but_not_in_letterheads() {
        let cfg = vec![sub("Science (IPA)", "IPA"), sub("Language: Bahasa Indonesia", "Indonesia"), sub("Balinese", "Bali"), sub("PE", "Olahraga"), sub("Culinary", "Tata Boga")];
        let hit = |t: &str| mentioned(&cfg, t).map(|s| s.name.clone());
        assert_eq!(hit("Nilai PTS Bhs Indo kelas IX-1 2026").as_deref(), Some("Language: Bahasa Indonesia"));
        assert_eq!(hit("Indonesia").as_deref(), Some("Language: Bahasa Indonesia"));
        assert_eq!(hit("DAFTAR NILAI INDONESIA KELAS 9").as_deref(), Some("Language: Bahasa Indonesia"));
        assert_eq!(hit("Nilai IPA").as_deref(), Some("Science (IPA)"));
        assert_eq!(hit("Nilai Tata Boga X-B").as_deref(), Some("Culinary"));
        assert_eq!(hit("PEMERINTAH PROVINSI BALI"), None);
        assert_eq!(hit("KEMENTERIAN PENDIDIKAN REPUBLIK INDONESIA"), None);
        assert_eq!(hit("DINAS PENDIDIKAN, PEMUDA DAN OLAHRAGA KABUPATEN BULELENG"), None);
        assert_eq!(hit("Nilai IPA dan Bahasa Indonesia"), None, "dua mapel: guru yang memilih");
        assert_eq!(hit("Nilai Sejarah Indonesia"), None);
        assert_eq!(hit("Sheet1"), None);
        assert_eq!(mentioned(&[sub("Math", "MAT")], "Nilai Matematika Peminatan XI").map(|s| &s.name), None);
        assert_eq!(mentioned_group("Nilai Matematika 9-1").as_deref(), Some("MAT"));
        assert_eq!(mentioned_group("Rekap nilai kelas 9"), None);
    }

    #[test]
    fn empty_source_is_filled_from_the_report_name() {
        let mut v = vec![
            sub("Science (IPA)", ""),
            sub("Language: Bahasa Indonesia", " "),
            sub("Mathematics", "MAT"),
            sub("Math Club", ""),
            sub("Matematika", ""),
            sub("Agama Hindu", ""),
            sub("Tata Boga", ""),
        ];
        fill_sources(&mut v);
        let got: Vec<&str> = v.iter().map(|s| s.source_key.as_str()).collect();
        assert_eq!(got, ["IPA", "B. INDO", "MAT", "Math Club", "Matematika", "Agama Hindu", "Tata Boga"]);
    }

    fn data(subjects: Vec<SubjectConfig>, columns: &[&str], scores: &[&[(&str, f64)]]) -> AppData {
        let mut d = AppData::default();
        d.settings.subjects = subjects;
        d.score_columns = columns.iter().map(|c| c.to_string()).collect();
        d.students = scores
            .iter()
            .enumerate()
            .map(|(i, list)| Student {
                id: i.to_string(),
                scores: list.iter().map(|(k, v)| (canonical_key(k), ScoreEntry { ph: Some(*v), ..Default::default() })).collect(),
                ..Default::default()
            })
            .collect();
        d
    }

    #[test]
    fn scores_follow_when_the_source_is_renamed() {
        // rekap diimpor sebagai "B. INDO", lalu guru mengganti sumber menjadi "Indo"
        let mut d = data(vec![sub("Bahasa Indonesia", "Indo")], &["B. INDO", "MAT"], &[&[("B. INDO", 80.0), ("MAT", 70.0)], &[("B. INDO", 90.0)]]);
        assert_eq!(relink(&mut d), 1);
        assert_eq!(d.students[0].scores["INDO"].ph, Some(80.0));
        assert_eq!(d.students[1].scores["INDO"].ph, Some(90.0));
        assert!(!d.students[0].scores.contains_key("BINDO"));
        assert_eq!(d.students[0].scores["MAT"].ph, Some(70.0), "mapel lain tidak berubah");
        assert_eq!(d.score_columns, ["MAT", "Indo"]);
        assert_eq!(relink(&mut d), 0);

        // nilai yang diketik tanpa impor: judulnya dicatat sebelum sumber diganti
        let mut d = data(vec![sub("Agama", "Pend. Agama Hindu")], &[], &[&[("Pend. Agama Hindu", 88.0)]]);
        remember_sources(&mut d);
        d.settings.subjects[0].source_key = "Agama Hindu".into();
        assert_eq!(relink(&mut d), 1);
        assert_eq!(d.students[0].scores["AGAMAHINDU"].ph, Some(88.0));
    }

    #[test]
    fn scores_are_never_merged_when_they_disagree() {
        let mut d = data(vec![sub("Science", "Sains")], &["IPA", "SCIENCE"], &[&[("IPA", 80.0), ("SCIENCE", 95.0)]]);
        let before = serde_json::to_string(&d).unwrap();
        assert_eq!(relink(&mut d), 0);
        assert_eq!(serde_json::to_string(&d).unwrap(), before);
        // dua kelas menulis judul berbeda untuk mapel yang sama: disatukan
        let mut d = data(vec![sub("Bahasa Indonesia", "B. INDO")], &["Bhs Indonesia", "Indo"], &[&[("Bhs Indonesia", 80.0)], &[("Indo", 95.0)]]);
        assert_eq!(relink(&mut d), 2);
        assert_eq!((d.students[0].scores["BINDO"].ph, d.students[1].scores["BINDO"].ph), (Some(80.0), Some(95.0)));
    }

    #[test]
    fn scores_outside_the_report_keep_one_name() {
        let d = data(vec![sub("Bahasa Indonesia", "Indo")], &["MAT", "Indo"], &[]);
        let l: Vec<String> = ["Matematika", "B. INDO", "Tata Boga"].map(String::from).to_vec();
        assert_eq!(storage_labels(&d, &l), ["MAT", "Indo", "Tata Boga"]);
    }

    #[test]
    fn links_for_the_wizard() {
        let mut d = AppData::default();
        d.settings.subjects = vec![sub("Science (IPA)", "IPA"), sub("Bahasa Indonesia", "indo"), sub("Mathematics", "MAT")];
        let (links, missing) = links(&d.settings, &["B. INDO".into(), "IPA".into(), "SENI".into()]);
        assert_eq!(links.iter().map(|l| format!("{} > {}", l.label, l.subject)).collect::<Vec<_>>(), ["B. INDO > Bahasa Indonesia", "IPA > Science (IPA)"]);
        assert_eq!(missing, ["Mathematics"]);
    }

    #[test]
    fn placeholder_and_class_like_names() {
        assert!(is_placeholder("tulis nama mapel"));
        assert!(!names_something("Tulis nama mapel") && !names_something("Semester 1") && names_something("Tata Boga"));
        assert!(is_subject("IPA") && is_subject("Informatika") && is_subject("Indo"));
        assert!(!is_subject("IX-1") && !is_subject("I-C") && !is_subject("X-B") && !is_subject("XI IPA 1"));
        assert!(names_something("Mulok"));
    }
}
