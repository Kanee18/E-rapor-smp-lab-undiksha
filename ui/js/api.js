// Pemanggil perintah Rust (lihat src-tauri/src/commands.rs).
// Nama argumen memakai snake_case karena perintah ditandai rename_all = "snake_case".

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);

export const api = {
  getData: () => invoke('get_data'),
  appVersion: () => invoke('app_version'),
  checkUpdate: () => invoke('check_update'),
  /** @param {object} channel window.__TAURI__.core.Channel untuk kemajuan unduhan */
  installUpdate: (channel) => invoke('install_update', { on_progress: channel }),
  listLevels: () => invoke('list_levels'),
  switchLevel: (id, copySettings) => invoke('switch_level', { id, copy_settings: copySettings }),
  moveClassesToLevel: (classes, target) => invoke('move_classes_to_level', { classes, target }),
  saveSettings: (settings) => invoke('save_settings', { settings }),
  /** Semua Pengaturan jenjang ini → satu file untuk guru lain; null kalau dibatalkan. */
  shareSettings: (signatures) => invoke('share_settings', { signatures }),
  pickSettingsFile: () => invoke('pick_settings_file'),
  inspectSettingsFile: (path) => invoke('inspect_settings_file', { path }),
  applySettingsFile: (path) => invoke('apply_settings_file', { path }),

  studentViews: (className = null) => invoke('student_views', { class_name: className }),
  saveStudentIdentity: (student) => invoke('save_student_identity', { student }),
  deleteStudent: (id) => invoke('delete_student', { id }),
  deleteClasses: (classes) => invoke('delete_classes', { classes }),
  saveClassRoster: (originalClass, className, rows, remove) =>
    invoke('save_class_roster', { original_class: originalClass, class_name: className, rows, remove }),
  saveStudentList: (classes) => invoke('save_student_list', { classes }),
  saveTemplate: (request) => invoke('save_template', { request }),
  setScore: (id, key, ph, second, manual) => invoke('set_score', { id, key, ph, second, manual }),
  saveReportFields: (id, fields) => invoke('save_report_fields', { id, fields }),
  setEffectiveDays: (days) => invoke('set_effective_days', { days }),
  assignProject: (className, projectId) =>
    invoke('assign_project', { class_name: className, project_id: projectId }),

  pickExcelFile: () => invoke('pick_excel_file'),
  scanExcel: (path) => invoke('scan_excel', { path }),
  importStudents: (path, sheet, classes) => invoke('import_students', { path, sheet, classes }),
  inspectStudentSheet: (path, sheet, mapping = null) => invoke('inspect_student_sheet', { path, sheet, mapping }),
  importStudentsMapped: (path, sheet, mapping, classes) => invoke('import_students_mapped', { path, sheet, mapping, classes }),
  /** `second`: nilai kedua yang diimpor (PTS/STS/SAS/PAS) kalau file punya lebih dari satu; null = otomatis. */
  importScores: (path, sheet, classes, second = null) => invoke('import_scores', { path, sheet, classes, second }),
  inspectScoreSheet: (path, sheet, mapping = null, second = null) => invoke('inspect_score_sheet', { path, sheet, mapping, second }),
  importScoresMapped: (path, sheet, mapping, classes, apply, second = null) =>
    invoke('import_scores_mapped', { path, sheet, mapping, classes, apply, second }),
  /** Kosongkan nilai kedua yang sedang dipakai (mis. semua nilai PAS) di kelas yang dipilih. */
  clearSecondScores: (classes) => invoke('clear_second_scores', { classes }),
  inspectProjectSheet: (path, sheet, mapping = null) => invoke('inspect_project_sheet', { path, sheet, mapping }),
  importProjectScores: (path, sheet, mapping, projectId, classes, apply) =>
    invoke('import_project_scores', { path, sheet, mapping, project_id: projectId, classes, apply }),
  /** Hapus nilai proyek di kelas yang dipilih; `projectId` null = semua proyek. */
  clearProjectScores: (projectId, classes, narratives) =>
    invoke('clear_project_scores', { project_id: projectId, classes, narratives }),
  importAttendance: (path, sheet, classes, effectiveDays, emptyAsZero) =>
    invoke('import_attendance', { path, sheet, classes, effective_days: effectiveDays, empty_as_zero: emptyAsZero }),

  renderReport: (ids) => invoke('render_report', { ids }),
  printViaSystem: (ids) => invoke('print_via_system', { ids }),
  exportTemplate: () => invoke('export_template'),
  resetTemplate: () => invoke('reset_template'),
  openDataFolder: () => invoke('open_data_folder'),
  backupNow: () => invoke('backup_now'),

  backupExternal: () => invoke('backup_external'),
  pickBackupFile: () => invoke('pick_backup_file'),
  inspectBackup: (path) => invoke('inspect_backup', { path }),
  restoreBackup: (path) => invoke('restore_backup', { path }),
  listArchives: () => invoke('list_archives'),
  startNewTerm: (options) => invoke('start_new_term', { options }),

  saveForm: (request) => invoke('save_form', { request }),
  saveLeger: (classes) => invoke('save_leger', { classes }),
  pickFolder: (title) => invoke('pick_folder', { title }),
  exportPdfs: (ids, folder) => invoke('export_pdfs', { ids, folder }),
  pickImageFile: (title = null) => invoke('pick_image_file', { title }),
  loadLogo: (path) => invoke('load_logo', { path }),
  loadSignatureSource: (path) => invoke('load_signature_source', { path }),
  importForm: (path, apply) => invoke('import_form', { path, apply }),
  revealPath: (path) => invoke('reveal_path', { path }),

  securityStatus: () => invoke('security_status'),
  securityUnlock: (password) => invoke('security_unlock', { password }),
  securityResetWithRecovery: (code, newPassword) => invoke('security_reset_with_recovery', { code, new_password: newPassword }),
  securityResetWithAuthenticator: (code, newPassword) => invoke('security_reset_with_authenticator', { code, new_password: newPassword }),
  securityAuthenticatorBegin: (current) => invoke('security_authenticator_begin', { current }),
  securityAuthenticatorConfirm: (code) => invoke('security_authenticator_confirm', { code }),
  securityAuthenticatorRemove: (current) => invoke('security_authenticator_remove', { current }),
  securitySetPassword: (current, newPassword) => invoke('security_set_password', { current, new_password: newPassword }),
  securityDisable: (current) => invoke('security_disable', { current }),
  securitySetAutoLock: (minutes) => invoke('security_set_auto_lock', { minutes }),
  securityLock: () => invoke('security_lock'),
};
