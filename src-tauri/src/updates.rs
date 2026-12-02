//! Pembaruan otomatis lewat GitHub Releases (tauri-plugin-updater).
//!
//! Saat dibuka, aplikasi membaca `latest.json` di rilis terbaru GitHub. Kalau versinya lebih baru,
//! guru cukup klik "Perbarui": data dibackup dulu, installer diunduh dan dicek tanda tangannya
//! (kunci publik di `tauri.conf.json`), lalu dipasang dan aplikasi terbuka lagi.
//! Data di folder Dokumen tidak tersentuh; yang diganti hanya program aplikasinya.
//!
//! Untuk uji coba: `ERAPORT_UPDATE_URL` mengganti alamat `latest.json`.

use crate::commands::{lock, AppState};
use serde::Serialize;
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

#[derive(Serialize)]
pub struct UpdateInfo {
    /// Versi baru, mis. "0.2.1".
    pub version: String,
    /// Versi yang sedang terpasang.
    pub current: String,
    /// Catatan rilis ("Apa yang baru").
    pub notes: String,
}

/// Kemajuan pemasangan untuk tampilan.
#[derive(Clone, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum UpdateProgress {
    Backup,
    Download { done: u64, total: Option<u64> },
    Install,
}

fn data_dir_overridden() -> bool {
    std::env::var("ERAPORT_DATA_DIR").is_ok_and(|d| !d.trim().is_empty())
}

fn updater(app: &AppHandle) -> Result<Updater, String> {
    let mut b = app.updater_builder().timeout(Duration::from_secs(60));
    if let Ok(url) = std::env::var("ERAPORT_UPDATE_URL") {
        if !url.trim().is_empty() {
            let url = url.trim().parse().map_err(|e| format!("ERAPORT_UPDATE_URL tidak valid: {e}"))?;
            b = b.endpoints(vec![url]).map_err(|e| e.to_string())?;
        }
    }
    // Folder data diganti lewat ERAPORT_DATA_DIR (uji coba): jangan dibuka ulang otomatis oleh
    // installer, karena aplikasi yang dibuka installer tidak membawa variabel itu dan akan
    // membuka data asli di Dokumen.
    if data_dir_overridden() {
        b = b.restart_after_install(false);
    }
    b.build().map_err(|e| format!("Pembaruan tidak bisa disiapkan: {e}"))
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    updater(app)?
        .check()
        .await
        .map_err(|e| {
            eprintln!("cek pembaruan gagal: {e}");
            "Tidak bisa memeriksa pembaruan. Pastikan laptop tersambung ke internet, lalu coba lagi.".to_string()
        })
}

/// Versi aplikasi yang sedang terpasang.
#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Cek rilis terbaru. `None` = sudah versi terbaru.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    Ok(find(&app).await?.map(|u| UpdateInfo {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone().unwrap_or_default().trim().to_string(),
    }))
}

/// Backup data, unduh, cek tanda tangan, lalu pasang pembaruan.
/// Di Windows installer menutup aplikasi lalu membukanya lagi; di macOS aplikasi dibuka ulang di sini.
#[tauri::command(rename_all = "snake_case")]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>, on_progress: Channel<UpdateProgress>) -> Result<(), String> {
    let update = find(&app).await?.ok_or("Aplikasi sudah versi terbaru.")?;

    let _ = on_progress.send(UpdateProgress::Backup);
    lock(&state)?
        .copy_to_backup("sebelum-pembaruan")
        .map_err(|e| format!("Backup sebelum memperbarui gagal, pembaruan dibatalkan: {e}"))?;

    let mut done: u64 = 0;
    let bytes = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let _ = on_progress.send(UpdateProgress::Download { done, total });
            },
            || {},
        )
        .await
        .map_err(|e| format!("Pembaruan gagal diunduh: {e}"))?;

    let _ = on_progress.send(UpdateProgress::Install);
    // beri waktu tampilan menampilkan "Memasang…" sebelum (di Windows) aplikasi ditutup installer
    tokio_sleep(Duration::from_millis(400)).await;
    update.install(bytes).map_err(|e| format!("Pembaruan gagal dipasang: {e}"))?;

    if !data_dir_overridden() {
        app.restart();
    }
    Ok(())
}

async fn tokio_sleep(d: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d)).await;
}
