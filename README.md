# E-Raport — National Plus Class

Aplikasi desktop (Windows) untuk merekap nilai siswa ke template rapor
*Student Progress Report* (National Plus Class / IB Enrichment Program).
Dibuat dengan **Tauri 2** (Rust + tampilan HTML/JS biasa, tanpa framework).

Satu laptop operator memegang data. Guru dan fasilitator cukup menyerahkan nilai
dalam format Excel yang sudah biasa dipakai, atau mengisinya langsung di aplikasi. Kalau beberapa guru
memakai aplikasi di laptop masing-masing, Pengaturan cukup diisi satu guru lalu dibagikan lewat satu file.

## Panduan untuk guru

- `panduan/Panduan-Lengkap-E-Raport.pdf`: panduan lengkap (40 halaman, bergambar) untuk semua fitur.
  Sumbernya `Panduan-Lengkap-E-Raport.html`, dengan gambar di `panduan/gambar/` (data siswa fiktif).
- `panduan/Panduan-Guru-E-Raport.pdf`: ringkasan 2 halaman untuk dicetak dan ditempel.
- Video tutorial `Tutorial-E-Raport.mp4` (±26 menit, bernarasi) **tidak disimpan di repo** karena ukurannya besar.
  Bagikan lewat flashdisk, Google Drive, atau YouTube (unlisted). Bagian template nilai mapel di video masih
  memakai susunan lama, dan berbagi pengaturan belum ada di video.

## Template Excel baku untuk guru

Folder `template-excel/` berisi empat template kosong yang **sama untuk SD, SMP, dan SMA**:
`Template 1 - Data Siswa`, `Template 2 - Nilai Mapel`, `Template 3 - Nilai Proyek` (satu file per proyek),
dan `Template 4 - Absensi`. Lima kolom pertama selalu No · Nama Siswa · NIS · NISN · Kelas. File yang diisi
guru langsung terbaca impor aplikasi. Setiap file punya sheet *Petunjuk*.

Di **Template 2** nama mapel ditulis di kotak kuning, tepat di atas kolom PH dan PTS / SAS-nya. Ada 12 kotak siap
pakai, jadi guru yang memegang beberapa mapel cukup melanjutkan ke kotak sebelahnya; kotak yang tidak dipakai
dibiarkan. Susunan lama (satu file satu mapel, `Mata pelajaran:` di baris 2) masih bisa diimpor.

Template yang sama juga bisa disimpan dari aplikasi (tombol **Template Excel** di Data siswa, Nilai mapel,
dan tab Nilai proyek), opsional dengan daftar siswa sudah tercantum. Kode: `src-tauri/src/templates.rs`,
`ui/js/template-modal.js`. Membuat ulang file di `template-excel/` setelah mengubah susunannya:
`ERAPORT_TEMPLATE_DIR=../template-excel cargo test --lib generate_standard_templates -- --ignored`.

## Alur kerja

1. **Data Siswa**: impor dari ekspor Dapodik (`.xls`/`.xlsx`), **atau ketik langsung di aplikasi**
   (*Buat kelas baru* / *Buka lembar <kelas>*): lembar seperti Excel di dalam halaman (bukan pop-up)
   berisi Nama, NIS, NISN, L/P, dan **Sakit/Izin/Alpa** (+/− menambah/mengurangi satu hari; % kehadiran
   dihitung dari hari efektif). Tersimpan otomatis, juga saat pindah halaman. Enter = baris berikutnya,
   salin-tempel beberapa baris/kolom dari Excel, urutan baris = nomor absen (geser ↑/↓, Alt+↑/↓). *Kelola kelas → Ekspor ke Excel*
   menyimpan daftar siswa (No, Nama, NIS, NISN, L/P, Kelas) yang bisa diimpor lagi, mis. di laptop
   guru lain (`src-tauri/src/roster.rs`). Yang disimpan hanya nama, NIS, NISN, jenis kelamin, agama, dan kelas. Pada baris mapel Agama, pilih agama di kolom Indikator lalu ketik capaian pembelajarannya. Pilih “Semua siswa” untuk mengisi indikator umum.
2. **Nilai Mapel**: impor rekap nilai (kolom `NAMA SISWA` + baris `PH`/`PTS`, seperti sheet
   *Data Nilai Kls 7 8,9*). Nama yang disingkat atau salah ketik dicocokkan otomatis
   dan dilaporkan untuk dicek. Nilai juga bisa diedit langsung di tabel.
   **Nama mapel tidak harus sama persis** (`src-tauri/src/subjects.rs`): `B. INDO`, "Indo", "Indonesia", dan
   "Bahasa Indonesia" dianggap mapel yang sama, baik di judul kolom Excel, di kotak kuning template, maupun di
   Pengaturan → Mapel → *Sumber nilai* (boleh dikosongkan). Jendela impor menampilkan setiap mapel diisi dari
   kolom mana. Kalau nama mapelnya tidak ditulis di Excel, aplikasi menanyakannya.
   File guru yang susunannya lain (judul satu baris "IPA PH", satu sheet per mapel dengan
   NH 1/NH 2/Rata-rata NH/PTS, angka berkoma, kelas di judul atau nama sheet) dibaca lewat
   *Atur kolom sendiri* (`src-tauri/src/score_import.rs`): kolom ditebak, bisa dikoreksi, beberapa
   kolom PH dirata-rata, siswa dicocokkan lewat NISN/NIS lalu nama, ada ringkasan sebelum diterapkan.
   Penulisan kelas yang berbeda ("9.1", "Kelas IX 1") disamakan dengan kelas yang sudah ada ("IX-1").
3. **Isi Rapor** (tab *Per siswa* dan *Nilai proyek*; tab *Tabel kelas* sengaja dihapus supaya
   tidak membingungkan guru): ATL (bagian 1), proyek/UOI + narasi (bagian 2), kehadiran, dan indikator
   khusus siswa (opsional). Predikat diklik (EE/ME/AE/BE) atau diketik sebagai angka (`92`).
   Isian tersimpan otomatis.
   - **Form Excel untuk fasilitator/wali kelas**: tombol *Buat form Excel* membuat file .xlsx
     berisi daftar siswa (kelas & nama terkunci, ID tersembunyi) dengan kolom ATL, proyek +
     narasi, dan/atau kehadiran. Isian yang sudah ada ikut tercantum. Setelah diisi, *Impor form*
     menampilkan pratinjau (berapa isian berubah, isian lama yang tertimpa, isian yang tidak
     terbaca) sebelum diterapkan. Sel kosong tidak menghapus data; urutan baris boleh diubah.
   - **Nilai proyek** (tab di Isi rapor): satu proyek × satu kelas — Understanding, Inquiry, narasi;
     tempel dari Excel, atau *Impor nilai proyek dari Excel* (`src-tauri/src/project_import.rs`): kolom
     ditebak dari judul/isi (EE/E/angka), proyek ditebak dari nama sheet/judul, nama dicocokkan
     (persis → singkatan → nama dipendekkan → mirip), pratinjau perubahan & isian yang tertimpa
     sebelum diterapkan; sel kosong tidak menghapus. *Hapus nilai proyek…* mengosongkan satu proyek
     (atau semua proyek) di kelas yang dipilih; narasinya boleh disimpan, data dibackup dulu.
   - **Indikator ATL per predikat**: Pengaturan → ATL, tiap atribut punya teks untuk EE/ME/AE/BE
     (`AtlConfig.levels`); rapor mencetak teks sesuai predikat siswa, kosong = indikator umum.
   - **Kotak identitas siswa**: Pengaturan → Kotak identitas siswa. Label tiap baris (Student Name,
     Grade / Class, Student ID, Homeroom Teacher, Academic Year, Attendance) bebas diganti, bisa
     disembunyikan dan diurutkan; kelas bisa "Grade 9 (IX-1)" atau "IX-1", nomor induk bisa NIS+NISN,
     NIS saja, atau NISN saja (`Settings.info_fields`, template: `st.info`).
   - **Bank kalimat narasi**: kalimat bahasa Inggris siap pakai per predikat + "langkah
     berikutnya"; {name}, {their}, {theme} diisi otomatis (kata ganti dari jenis kelamin).
4. **Cetak Rapor**: pratinjau per kelas, lalu cetak atau *Save as PDF*. Satu siswa per halaman baru.
   - **PDF per siswa**: satu file per siswa (`01 Nama Siswa.pdf`) lewat Microsoft Edge mode
     headless (selalu ada di Windows 10/11), ±12 detik per kelas.
   - **Leger Excel**: sheet *Rekap* (sebaran predikat per mapel/kelas, baris *Semua kelas*), satu sheet
     per kelas, dan sheet *Catatan* (rincian yang belum lengkap per siswa). Sheet kelas siap cetak
     mendatar dalam **2 halaman** (ukuran kertas dari Pengaturan): halaman 1 = identitas + nilai mapel
     (PH, PTS, Akhir, Pred.) + rata-rata kelas; halaman 2 = No/Nama lagi + ATL, proyek, S/I/A/Hadir,
     ringkasan "Belum lengkap". Ada keterangan arti warna, tanda tangan kepala sekolah & wali kelas di
     tiap halaman, judul kolom berulang, dan nomor halaman.
   - **Data siswa format bebas** (SD, SMA, daftar dari guru): kalau file bukan ekspor Dapodik,
     aplikasi menebak baris judul (juga judul 2 baris/sel digabung), kolom Nama, NIS/Induk, NISN,
     L/P, Kelas — dari judul kolom **dan** isinya (10 digit = NISN). Kelas ditebak dari kolom kelas,
     judul tabel ("KELAS : IC"), nama sheet, atau nama file ("KELAS XB") → `I-C`, `X-B`.
     Pratinjau + pilihan kolom bisa dikoreksi sebelum impor (`src-tauri/src/student_flex.rs`).
     Siswa lama dicocokkan lewat NISN, lalu NIS **hanya bila kelas/nama juga cocok** (NIS hanya unik
     per sekolah), lalu nama + kelas.
   - **Jenjang SD / SMP / SMA** (`src-tauri/src/levels.rs`): tiap jenjang punya folder data sendiri
     (siswa, pengaturan/kop/kepala sekolah/mapel/indikator/proyek, wali kelas, tanda tangan, backup,
     arsip). SMP = folder utama `Dokumen\E-Raport` (data lama tidak dipindah), SD = `…\SD`,
     SMA = `…\SMA`; jenjang terakhir diingat di `jenjang.json`. Pemilih jenjang di sidebar; jenjang
     baru bisa menyalin pengaturan (tanpa identitas sekolah/kepala sekolah/kelas). "Pindahkan kelas…"
     memindahkan kelas antar jenjang (keduanya dibackup dulu). Impor & pemulihan memperingatkan bila
     kelas/backup tampaknya milik jenjang lain. Kata sandi aplikasi berlaku untuk semua jenjang.
5. **Data & arsip** — *Kata sandi aplikasi* (opsional): aplikasi meminta kata sandi saat dibuka,
   terkunci otomatis jika tidak dipakai (default 10 menit) dan bisa dikunci dengan Ctrl+L.
   Kata sandi & kode pemulihan disimpan sebagai hash Argon2id di `keamanan.json` (terpisah dari
   `data.json`, tidak ikut backup). Selama terkunci semua perintah data ditolak di sisi Rust;
   5× salah → harus menunggu. Lupa kata sandi → 6 angka dari **Google Authenticator** di HP
   (opsional, dihubungkan lewat kode QR di Data & arsip; TOTP RFC 6238, tanpa internet, jam laptop
   diberi kelonggaran ±1 menit dan jam yang meleset dilaporkan; `src-tauri/src/totp.rs`), atau kode
   pemulihan (ditampilkan sekali saat dipasang; disarankan difoto dengan HP). Catatan: file data/backup **tidak dienkripsi**; kunci ini melindungi pemakaian aplikasi.
   Juga: backup ke flashdisk (aplikasi mengingatkan kalau ada perubahan yang belum
   di-backup), pulihkan dari backup/arsip (data sekarang selalu diamankan dulu), dan *mulai
   semester baru* (data diarsipkan; pengaturan dibawa; nilai & isian dikosongkan).
6. **Pengaturan**: logo sekolah, identitas rapor, kotak identitas siswa, rumus & rentang predikat, daftar mapel (bisa lebih dari 3),
   atribut ATL, 7 proyek, wali kelas, ukuran kertas, dan desain rapor kustom.
   - **Tanda tangan** (wali kelas per kelas + kepala sekolah): pilih posisinya (kepala sekolah di kiri sebagai
     bawaan, atau wali kelas di kiri; `Settings.homeroom_on_left`) dengan pratinjau langsung, lalu *tanda tangan basah*
     (ruang dikosongkan) atau *digital*. Tanda tangan digital bisa dari foto/scan kertas
     (latar kertas dihapus otomatis), tempel screenshot (Ctrl+V), atau digambar langsung.
     Disimpan sebagai PNG transparan di data aplikasi (ikut backup). Template kustom lama
     perlu disalin ulang dari desain bawaan agar memuat tanda tangan dan mengikuti pilihan posisinya
     (`signature_order`).
   - **Berbagi pengaturan antar guru** (`src-tauri/src/sharing.rs`, `ui/js/share-settings.js`): *Bagikan ke
     guru lain…* menyimpan semua Pengaturan satu jenjang ke satu file `.eraport` (isinya JSON); *Terima dari
     guru lain…* menampilkan isi file dan akibatnya di laptop itu, lalu memakainya.
     - Tidak ikut: siswa, nilai, kata sandi, dan `template-rapor.html` (HTML dari orang lain bisa menjalankan
       skrip di atas data siswa). Gambar tanda tangan bisa tidak disertakan.
     - Isi file menggantikan isi di laptop penerima, dengan tiga pengecualian: yang kosong di file tidak
       menghapus teks yang sudah diketik; mapel, ATL, dan proyek yang sama disatukan, dan yang sudah dipakai
       siswa tetap ada; "Nilai kedua" dan hari efektif tidak diganti kalau sudah dipakai di sana.
     - Wali kelas untuk kelas yang belum ada disimpan dulu (`AppData.homerooms`) dan terisi begitu siswanya
       diimpor.
     - Backup (`.json`) juga bisa dipilih; yang diambil hanya pengaturannya.
     - Memindahkan satu kelas ke laptop guru lain (form Excel + *Sertakan salinan data lengkap*): terima dulu
       pengaturannya, baru *Impor form*.

## Aturan nilai (bisa diubah di Pengaturan)

| Predikat | Rentang |
|---|---|
| EE — Exceeding Expectations | 96–100 |
| ME — Meeting Expectations | 91–95 |
| AE — Approaching Expectations | 86–90 |
| BE — Below Expectations | 80–85 |

- Nilai akhir = 50% PH + 50% PTS, lalu dibulatkan (85,5 → 86).
- Nama nilai kedua bisa diganti per jenjang di **Pengaturan → Rumus & predikat → Nilai kedua**
  (PTS / STS / SAS / PAS), mis. SD yang tidak melaksanakan PTS memakai **SAS**. Tabel nilai, leger,
  dan template Excel ikut memakai nama itu. Nilai tengah semester (PTS/STS) dan akhir semester
  (SAS/PAS) **disimpan terpisah**: mengganti PTS → PAS membuat kolomnya kosong sampai nilai PAS diisi
  atau diimpor (nilai PTS tetap tersimpan dan muncul lagi kalau diganti kembali ke PTS).
- **Impor Excel mengikuti file**: kalau file berisi PTS, yang diimpor PTS dan "Nilai kedua" di
  Pengaturan ikut berganti ke PTS. Kalau file berisi lebih dari satu (mis. PTS dan PAS), wizard
  menanyakan mana yang dipakai; hanya kolom itu yang diimpor. Kolom "PTS / SAS" di template baku
  masuk ke nilai kedua yang sedang dipakai.
- Salah impor? **Nilai mapel → Kosongkan nilai PAS…** menghapus nilai kedua yang sedang dipakai di
  kelas yang dipilih (PH dan nilai lainnya tidak berubah; data dibackup dulu). Untuk nilai proyek:
  **Isi rapor → Nilai proyek → Hapus nilai proyek…**
- Nilai proyek boleh ditulis EE/ME/AE/BE, huruf awalnya, atau angka 0–100; angka dijadikan predikat
  dengan rentang yang sama (mis. 92 → ME).
- Predikat ditentukan dari **batas bawah**, jadi tidak ada nilai yang "jatuh di celah".
- Nilai **di bawah 80** tetap dicetak BE, tetapi ditandai di aplikasi karena aturannya belum ditentukan.
- Rentang predikat dicetak sebagai keterangan di bawah bagian 3 rapor.

## Menjalankan (developer)

Prasyarat: Rust (MSVC), Node.js, Visual Studio Build Tools (C++), dan WebView2 (sudah ada di Windows 10/11).

```bash
npm install          # hanya untuk Tauri CLI
npm run dev          # jalankan aplikasi
npm run build        # buat installer → src-tauri/target/release/bundle/nsis/ (tanpa file pembaruan)
npm run rilis -- 0.2.1 "catatan"   # rilis untuk guru, lihat "Pembaruan otomatis" di bawah
cd src-tauri && cargo test   # unit test (termasuk impor file contoh di berkas_atau_template/)
```

Mengecek desain rapor tanpa membuka aplikasi:

```bash
cd src-tauri
cargo run --example contoh_rapor -- "../berkas_atau_template/Contoh rekap nilai siswa.xls" contoh.html IX-1 2
```

Untuk uji coba tanpa mengganggu data asli, jalankan dengan variabel lingkungan
`ERAPORT_DATA_DIR=<folder lain>`. `ERAPORT_UPDATE_URL=<alamat latest.json>` mengganti alamat
pemeriksaan pembaruan (untuk uji coba pembaruan).

## Pembaruan otomatis & merilis versi baru

Setiap kali dibuka (dan tersambung ke internet), E-Raport membaca
`https://github.com/Kanee18/E-rapor-smp-lab-undiksha/releases/latest/download/latest.json`.
Kalau ada versi yang lebih baru, muncul jendela **Pembaruan tersedia** beserta catatan rilisnya.
Guru cukup klik **Perbarui sekarang**: data dibackup (`backup\sebelum-pembaruan-*.json`),
pembaruan diunduh, tanda tangannya dicek, lalu dipasang dan aplikasi terbuka lagi. Data di
Dokumen tidak berubah. Tanpa internet tidak muncul apa-apa. Di **Data & arsip → Versi aplikasi**
ada nomor versi dan tombol **Cek pembaruan**. Berlaku untuk Windows dan Mac.

**Persiapan sekali saja (pemilik repo):**
1. Kunci tanda tangan pembaruan ada di `C:\Users\<nama>\.tauri\e-raport-updater.key` (tanpa kata
   sandi; kunci publiknya ada di `src-tauri/tauri.conf.json`). **Simpan salinannya di tempat aman**
   (mis. flashdisk). Kalau kunci ini hilang, aplikasi yang sudah terpasang tidak bisa diperbarui lagi
   dan guru harus memasang ulang secara manual. Jangan pernah di-commit.
2. GitHub → repo → **Settings → Secrets and variables → Actions → New repository secret**:
   nama `TAURI_SIGNING_PRIVATE_KEY`, isinya seluruh isi file `e-raport-updater.key`.
3. Repo harus **public**, karena aplikasi mengunduh pembaruan dari Releases tanpa login.

**Merilis versi baru** (setelah semua perubahan di-commit):

```bash
npm run rilis -- 0.2.1 "Nilai kedua bisa diganti SAS. Perbaikan impor Excel."
```

Perintah ini mengganti nomor versi di semua file, membuat commit + tag `v0.2.1` (catatannya
tampil di jendela pembaruan guru), lalu push. Workflow **Rilis** (`.github/workflows/release.yml`)
kemudian menjalankan unit test, membuat installer Windows dan Mac, menandatanganinya, dan
menerbitkannya di **Releases** beserta `latest.json` (±30 menit, pantau di tab **Actions**).
Kalau ada yang gagal, rilis tidak diterbitkan dan aplikasi guru tidak terpengaruh.

Pemasangan pertama (atau guru baru): unduh installer dari halaman **Releases** repo
(`E-Raport_<versi>_x64-setup.exe` untuk Windows, `.dmg` untuk Mac). Versi 0.1.0 belum bisa
memeriksa pembaruan, jadi guru yang masih memakai 0.1.0 perlu memasang versi baru secara manual
sekali; setelah itu pembaruan berjalan dari dalam aplikasi.

## Versi MacBook

Aplikasi Mac hanya bisa dibuat di macOS, jadi dibuat di server macOS GitHub. Untuk guru, file
`.dmg` (satu file untuk Mac Intel dan Apple Silicon, macOS 11 ke atas) ikut terbit otomatis di
**Releases** setiap rilis (lihat "Pembaruan otomatis" di atas), dan pembaruan berikutnya berjalan
dari dalam aplikasi seperti di Windows.

Build uji tanpa merilis: GitHub → **Actions** → **Build macOS** → **Run workflow**
(`.github/workflows/build-macos.yml`). Setelah ±20 menit, unduh dari bagian *Artifacts*:
`E-Raport-macOS` (`.dmg`) dan `uji-macos-screenshot` (aplikasi dibuka di server macOS). Workflow
juga menjalankan semua unit test di macOS, termasuk membuat PDF lewat Chrome.

Memasang di MacBook guru:
1. Buka file `.dmg`, seret **E-Raport** ke folder **Applications**.
2. Aplikasi belum ditandatangani Apple (perlu akun Apple Developer, $99/tahun), jadi saat pertama
   dibuka macOS menolak ("tidak dapat memverifikasi…"). Klik **Selesai**, lalu buka
   **Pengaturan Sistem → Privasi & Keamanan**, gulir ke bawah, klik **Tetap Buka** (Open Anyway),
   masukkan kata sandi Mac. Cukup sekali; pembaruan dari dalam aplikasi seharusnya tidak memunculkan
   peringatan ini lagi. (Cara cepat lewat Terminal: `xattr -cr /Applications/E-Raport.app`.)
3. Saat diminta akses ke folder **Dokumen**, klik **Izinkan** (data tersimpan di Dokumen/E-Raport).

Perbedaan di Mac: tombol pintas memakai ⌘ (⌘L mengunci aplikasi). **Cetak / Simpan PDF** membuat
PDF lalu membukanya di Preview (⌘P untuk mencetak), karena dialog cetak di dalam WebKit macOS tidak
bisa diandalkan. PDF dibuat lewat Google Chrome/Edge/Chromium/Brave; tanpa itu rapor dibuka di Safari
untuk dicetak dari sana, dan "PDF per siswa" meminta guru memasang Google Chrome.
Data dan backup bisa dipindah antara Windows dan Mac (formatnya sama).

## Data

Semua data ada di **`Dokumen\E-Raport\`**:

- `data.json`: seluruh data (siswa, nilai, isian rapor, pengaturan), ditulis secara atomik.
- `backup\harian-YYYY-MM-DD.json`: salinan otomatis setiap hari aplikasi dibuka (30 hari terakhir).
  `backup\sebelum-pulih-*.json`, `sebelum-terima-pengaturan-*.json`, `sebelum-semester-baru-*.json`,
  `sebelum-hapus-nilai-proyek-*.json`, dan `sebelum-*` lainnya: salinan sebelum data diganti atau dihapus.
- `arsip\<nama>.json`: data semester yang sudah diarsipkan.
- `form\`: form Excel untuk fasilitator.
- Backup ke flashdisk tersimpan di `<flashdisk>\E-Raport backup\`.
- `template-rapor.html` (opsional): desain rapor kustom. Buat lewat Pengaturan → Desain rapor.

Untuk pindah laptop: pasang E-Raport di laptop baru, pilih jenjangnya, lalu **Data & arsip →
Pilih file backup…** dan pilih file backup dari flashdisk (satu file per jenjang). Bisa juga
dengan menyalin seluruh folder di atas. Kalau yang dipindahkan hanya pengaturannya, pakai
**Pengaturan → Bagikan ke guru lain…**; siswa dan nilai di laptop tujuan tidak berubah.

## Struktur kode

```
src-tauri/src/
  model.rs      struktur data + nilai bawaan (predikat, ATL, mapel, 7 proyek)
  grading.rs    rumus nilai akhir & konversi angka → predikat
  names.rs      pencocokan nama (persis / singkatan / salah ketik)
  importer.rs   baca Excel (calamine), deteksi sheet & kelas, gabung ke data
  subjects.rs   mengenali mapel yang sama walau ditulis berbeda (B. INDO = Bahasa Indonesia)
  score_import.rs    impor nilai mapel dari Excel guru dengan susunan bebas (kolom ditebak)
  templates.rs  template Excel baku untuk guru
  forms.rs      form Excel untuk fasilitator (rust_xlsxwriter) + impor kembali
  leger.rs      leger kelas + rekap predikat ke Excel
  roster.rs     daftar kelas yang diisi di aplikasi + ekspor daftar siswa ke Excel
  project_import.rs  impor nilai proyek dari Excel guru (kolom ditebak) + hapus nilai proyek
  pdf.rs        PDF per siswa lewat Edge headless
  view.rs       hasil hitungan per siswa (dipakai layar & rapor)
  report.rs     render rapor HTML (minijinja) dari templates/report.html
  store.rs      simpan/muat data.json + backup
  settings.rs   periksa & rapikan isian Pengaturan sebelum dipakai
  sharing.rs    berbagi Pengaturan antar guru (file .eraport) + gabung dengan isi laptop penerima
  commands.rs   perintah yang dipanggil dari tampilan
ui/             tampilan (HTML/CSS/JS modul, tanpa build step)
```

## Belum diputuskan (perlu konfirmasi kepala sekolah)

1. Nilai di bawah 80: tetap BE, atau ada predikat/aturan lain? Di data contoh, 42 dari 79
   siswa kelas 9 punya minimal satu nilai akhir < 80 (rumus 50% PH + 50% PTS).
2. Sumber nilai angka: rata-rata PH & PTS, bobot lain, atau nilai akhir semester?
3. Proyek: tiap siswa ikut 1 dari 7 proyek, atau rapor memuat ketujuhnya?
   (Aplikasi mendukung keduanya.)
4. Mapel bagian 3: cukup IPA, B. Indonesia, B. Inggris dulu? Apakah satu baris per mapel
   atau dipecah per aspek (Reading/Writing)?
5. Judul/kop rapor: template asli bertuliskan *IB Primary Years Programme / Grade 3*,
   yang tidak cocok untuk SMP. Saat ini dipakai "National Plus Class — IB Enrichment Program".
6. Indikator mapel bawaan masih **contoh** dan perlu diganti dengan indikator resmi sekolah.

## Rencana berikutnya

- Lihat daftar "Belum diputuskan" di atas; sesuaikan aturan setelah ada keputusan kepala sekolah.
