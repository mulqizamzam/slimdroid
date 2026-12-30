use crate::models::{
    ActionResultRecord, AppSettings, BackupImportSummary, DebloatAction, DebloatSession,
    DeviceHistory, DeviceInfo, HistoryStore, PackageEntry, Preset, PresetExportFile, format_bytes,
    sanitize_protected_packages,
};
use crate::models::{is_valid_package_name, is_windows_reserved_filename};
use crate::presets::lookup_package_meta;
use chrono::Local;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub fn history_dir() -> PathBuf {
    if let Some(base) = dirs::data_dir() {
        base.join("Slimdroid")
    } else {
        PathBuf::from(".slimdroid")
    }
}

/// Sanitises an external identifier (device serial) for use inside one file name.
pub fn safe_file_component(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = out.trim_matches('.');
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn history_file_path() -> PathBuf {
    history_dir().join("history.json")
}

pub fn settings_file_path() -> PathBuf {
    history_dir().join("settings.json")
}

pub fn uad_cache_path() -> PathBuf {
    history_dir().join("uad_lists.json")
}

pub fn apk_backups_dir() -> PathBuf {
    history_dir().join("apk_backups")
}

pub fn media_backups_dir() -> PathBuf {
    history_dir().join("media_backups")
}

/// One APK-backup package folder (`apk_backups/<serial>/<package>/`).
pub struct ApkBackupEntry {
    pub serial: String,
    pub package_name: String,
    pub file_count: usize,
    pub size_bytes: u64,
}

/// One per-device media backup folder (`media_backups/<serial>/`).
pub struct MediaBackupEntry {
    pub device_dir: String,
    pub size_bytes: u64,
}

/// Aggregate view of every local backup folder Slimdroid owns.
pub struct BackupOverview {
    pub apk_entries: Vec<ApkBackupEntry>,
    pub apk_total_bytes: u64,
    pub media_devices: Vec<MediaBackupEntry>,
    pub media_total_bytes: u64,
}

impl BackupOverview {
    /// Combined footprint of APK backups and media backups on this computer.
    pub fn total_bytes(&self) -> u64 {
        self.apk_total_bytes.saturating_add(self.media_total_bytes)
    }
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// Walks `root/<serial>/<package>/` and collects APK backup folders. Symlinks
/// are skipped so a crafted link inside the data dir cannot inflate or redirect
/// the scan. Entries are sorted by size (largest first) then name.
pub fn scan_backup_overview(root: &Path) -> BackupOverview {
    let mut apk_entries = Vec::new();
    let mut apk_total_bytes = 0u64;
    let apk_root = root.join("apk_backups");
    if let Ok(serials) = fs::read_dir(&apk_root) {
        for serial_entry in serials.flatten() {
            let serial_path = serial_entry.path();
            if serial_path.is_symlink() || !serial_path.is_dir() {
                continue;
            }
            let serial_name = serial_entry.file_name().to_string_lossy().to_string();
            let Ok(pkgs) = fs::read_dir(&serial_path) else {
                continue;
            };
            for pkg_entry in pkgs.flatten() {
                let pkg_path = pkg_entry.path();
                if pkg_path.is_symlink() || !pkg_path.is_dir() {
                    continue;
                }
                let file_count = fs::read_dir(&pkg_path)
                    .map(|it| {
                        it.flatten()
                            .filter(|e| {
                                e.path().extension().and_then(|s| s.to_str()) == Some("apk")
                            })
                            .count()
                    })
                    .unwrap_or(0);
                if file_count == 0 {
                    continue;
                }
                let size_bytes = dir_size_bytes(&pkg_path);
                apk_total_bytes = apk_total_bytes.saturating_add(size_bytes);
                apk_entries.push(ApkBackupEntry {
                    serial: serial_name.clone(),
                    package_name: pkg_entry.file_name().to_string_lossy().to_string(),
                    file_count,
                    size_bytes,
                });
            }
        }
    }
    apk_entries.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.serial.cmp(&b.serial))
            .then_with(|| a.package_name.cmp(&b.package_name))
    });

    let mut media_devices = Vec::new();
    let mut media_total_bytes = 0u64;
    let media_root = root.join("media_backups");
    if let Ok(devices) = fs::read_dir(&media_root) {
        for dev in devices.flatten() {
            let p = dev.path();
            if p.is_symlink() || !p.is_dir() {
                continue;
            }
            let size_bytes = dir_size_bytes(&p);
            media_total_bytes = media_total_bytes.saturating_add(size_bytes);
            media_devices.push(MediaBackupEntry {
                device_dir: dev.file_name().to_string_lossy().to_string(),
                size_bytes,
            });
        }
    }
    media_devices.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.device_dir.cmp(&b.device_dir))
    });

    BackupOverview {
        apk_entries,
        apk_total_bytes,
        media_devices,
        media_total_bytes,
    }
}

/// Deletes one APK backup package folder, refusing anything whose canonical
/// path is not a direct `<apk_backups>/<serial>/<package>` child.
pub fn delete_apk_backup(serial: &str, package_name: &str) -> Result<u64, String> {
    if !is_valid_package_name(package_name) {
        return Err(format!("Nama paket tidak valid: {package_name}"));
    }
    if serial.is_empty()
        || serial.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || serial == "."
        || serial == ".."
    {
        return Err("Serial perangkat tidak valid.".to_string());
    }
    let root = apk_backups_dir();
    let target = root.join(serial).join(package_name);
    if !target.is_dir() || target.is_symlink() {
        return Err("Folder backup APK tidak ditemukan.".to_string());
    }
    let canon_root =
        fs::canonicalize(&root).map_err(|e| format!("Root backup tidak valid: {e}"))?;
    let canon_target =
        fs::canonicalize(&target).map_err(|e| format!("Folder backup tidak valid: {e}"))?;
    if !canon_target.starts_with(&canon_root)
        || canon_target.components().count() != canon_root.components().count() + 2
    {
        return Err("Folder backup berada di luar folder Slimdroid.".to_string());
    }
    let freed = dir_size_bytes(&canon_target);
    fs::remove_dir_all(&canon_target).map_err(|e| format!("Gagal menghapus backup: {e}"))?;
    // Drop the now-empty serial folder, ignoring failures (it may hold other packages).
    let _ = fs::remove_dir(root.join(serial));
    Ok(freed)
}

/// Deletes the media backup folder of one device under `media_backups/`.
pub fn delete_media_backup(device_dir: &str) -> Result<u64, String> {
    if device_dir.is_empty()
        || device_dir.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || device_dir == "."
        || device_dir == ".."
    {
        return Err("Nama folder perangkat tidak valid.".to_string());
    }
    let root = media_backups_dir();
    let target = root.join(device_dir);
    if !target.is_dir() || target.is_symlink() {
        return Err("Folder backup media tidak ditemukan.".to_string());
    }
    let canon_root =
        fs::canonicalize(&root).map_err(|e| format!("Root backup tidak valid: {e}"))?;
    let canon_target =
        fs::canonicalize(&target).map_err(|e| format!("Folder backup tidak valid: {e}"))?;
    if !canon_target.starts_with(&canon_root)
        || canon_target.components().count() != canon_root.components().count() + 1
    {
        return Err("Folder backup berada di luar folder Slimdroid.".to_string());
    }
    let freed = dir_size_bytes(&canon_target);
    fs::remove_dir_all(&canon_target).map_err(|e| format!("Gagal menghapus backup media: {e}"))?;
    Ok(freed)
}

pub fn media_preview_dir() -> PathBuf {
    std::env::temp_dir().join("slimdroid_media_preview")
}

pub fn presets_export_dir() -> PathBuf {
    history_dir().join("presets")
}

pub fn exports_dir() -> PathBuf {
    history_dir().join("exports")
}

pub fn load_settings() -> AppSettings {
    const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;
    let path = settings_file_path();
    let Ok(meta) = fs::metadata(&path) else {
        return AppSettings::default();
    };
    if meta.len() > MAX_SETTINGS_BYTES {
        return AppSettings::default();
    }
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<AppSettings>(&text) {
            Ok(mut parsed) => {
                parsed.protected_packages = sanitize_protected_packages(&parsed.protected_packages);
                parsed
            }
            Err(_) => {
                // Keep the unreadable file instead of silently overwriting user
                // settings on the next save.
                let backup = path.with_extension("json.corrupt");
                let _ = fs::copy(&path, backup);
                AppSettings::default()
            }
        },
        Err(_) => AppSettings::default(),
    }
}

fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(&tmp)
        .map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
    f.write_all(bytes)
        .map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
    f.flush()
        .map_err(|e| format!("Gagal flush file sementara: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Gagal menyimpan {}: {e}", path.display()))?;
    Ok(())
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_file_path();
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Gagal serialize settings: {e}"))?;
    write_private_atomic(&path, json.as_bytes())
}

pub fn load_history() -> HistoryStore {
    let path = history_file_path();
    load_history_from(&path)
}

pub fn load_history_from(path: &PathBuf) -> HistoryStore {
    const MAX_HISTORY_FILE_BYTES: u64 = 64 * 1024 * 1024;
    let Ok(meta) = fs::metadata(path) else {
        return HistoryStore::default();
    };
    if meta.len() > MAX_HISTORY_FILE_BYTES {
        return HistoryStore::default();
    }
    match fs::read_to_string(path) {
        Ok(content) => match serde_json::from_str(&content) {
            Ok(store) => store,
            Err(_) => {
                let backup = path.with_extension("json.corrupt");
                let _ = fs::copy(path, backup);
                HistoryStore::default()
            }
        },
        Err(_) => HistoryStore::default(),
    }
}

/// Removes one device profile from history. Session records are dropped with
/// it, but the files under `apk_backups/` and `media_backups/` are left on
/// disk because they are the user's only restore source; the Backup Manager
/// lists and deletes those explicitly.
pub fn remove_device_from_history(store: &mut HistoryStore, serial: &str) -> bool {
    store.devices.remove(serial).is_some()
}

/// Removes one session from a saved device profile. The device entry and all
/// other sessions are kept, and backup files on disk are untouched; callers are
/// expected to confirm with the user because the removed session is no longer
/// available for Undo Session or Retry Failed.
pub fn remove_session_from_history(
    store: &mut HistoryStore,
    serial: &str,
    session_id: &str,
) -> bool {
    let Some(device) = store.devices.get_mut(serial) else {
        return false;
    };
    let before = device.sessions.len();
    device.sessions.retain(|s| s.id != session_id);
    device.sessions.len() != before
}

pub fn save_history(store: &HistoryStore) -> Result<PathBuf, String> {
    let path = history_file_path();
    save_history_to(store, &path)?;
    Ok(path)
}

pub fn save_history_to(store: &HistoryStore, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| format!("Gagal serialize history JSON: {e}"))?;
    write_private_atomic(path, json.as_bytes())
}

pub fn upsert_device_snapshot(
    store: &mut HistoryStore,
    info: &DeviceInfo,
    packages: &[PackageEntry],
) {
    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let installed_names: Vec<String> = packages
        .iter()
        .filter(|p| p.is_installed_u0)
        .map(|p| p.package_name.clone())
        .collect();

    let entry = store
        .devices
        .entry(info.serial.clone())
        .or_insert_with(|| DeviceHistory {
            serial: info.serial.clone(),
            brand: info.brand.clone(),
            model: info.model.clone(),
            device_codename: info.device_codename.clone(),
            os_display: info.os_display.clone(),
            android_version: info.android_version.clone(),
            first_seen: now.clone(),
            last_seen: now.clone(),
            initial_package_count: installed_names.len(),
            initial_packages_snapshot: installed_names.clone(),
            sessions: Vec::new(),
        });

    entry.brand = info.brand.clone();
    entry.model = info.model.clone();
    entry.device_codename = info.device_codename.clone();
    entry.os_display = info.os_display.clone();
    entry.android_version = info.android_version.clone();
    entry.last_seen = now;
    if entry.initial_packages_snapshot.is_empty() && !installed_names.is_empty() {
        entry.initial_package_count = installed_names.len();
        entry.initial_packages_snapshot = installed_names;
    }
}

const MAX_SESSIONS_PER_DEVICE: usize = 500;
pub(crate) const MAX_CUSTOM_PRESETS: usize = 200;

/// Builds the timestamped prefix of a custom preset id from its slug.
fn base_preset_id(slug: &str) -> String {
    format!("custom_{slug}_{}", Local::now().format("%H%M%S"))
}

/// Returns `base`, or `base_2`, `base_3`, ... when another custom preset
/// already uses that id. A preset is deleted by id, so two presets created in
/// the same second with the same name must never share one.
fn unique_preset_id(existing: &[Preset], base: &str) -> String {
    if !existing.iter().any(|p| p.id == base) {
        return base.to_string();
    }
    for n in 2..=999 {
        let candidate = format!("{base}_{n}");
        if !existing.iter().any(|p| p.id == candidate) {
            return candidate;
        }
    }
    base.to_string()
}

/// Keeps the newest `MAX_SESSIONS_PER_DEVICE` sessions ordered by timestamp so
/// an imported backup cannot grow history.json without bound.
fn cap_sessions(sessions: &mut Vec<DebloatSession>) {
    if sessions.len() <= MAX_SESSIONS_PER_DEVICE {
        return;
    }
    sessions.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.id.cmp(&b.id)));
    let excess = sessions.len() - MAX_SESSIONS_PER_DEVICE;
    sessions.drain(0..excess);
}

pub fn record_session(
    store: &mut HistoryStore,
    info: &DeviceInfo,
    preset_name: Option<String>,
    dry_run: bool,
    results: Vec<ActionResultRecord>,
) {
    let now = Local::now();
    let timestamp = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let session_id = format!("sess_{}", now.format("%Y%m%d_%H%M%S_%3f"));

    let entry = store
        .devices
        .entry(info.serial.clone())
        .or_insert_with(|| DeviceHistory {
            serial: info.serial.clone(),
            brand: info.brand.clone(),
            model: info.model.clone(),
            device_codename: info.device_codename.clone(),
            os_display: info.os_display.clone(),
            android_version: info.android_version.clone(),
            first_seen: timestamp.clone(),
            last_seen: timestamp.clone(),
            initial_package_count: 0,
            initial_packages_snapshot: Vec::new(),
            sessions: Vec::new(),
        });

    entry.last_seen = timestamp.clone();
    entry.os_display = info.os_display.clone();

    if !dry_run {
        for r in &results {
            if r.success
                && matches!(
                    r.action,
                    DebloatAction::RestoreExisting | DebloatAction::Enable
                )
            {
                for prev_sess in &mut entry.sessions {
                    for prev_rec in &mut prev_sess.results {
                        if prev_rec.package_name == r.package_name {
                            prev_rec.restored = true;
                        }
                    }
                }
            }
        }
    }

    entry.sessions.push(DebloatSession {
        id: session_id,
        timestamp,
        preset_name,
        dry_run,
        results,
    });
    // Bound the per-device log so an install used for years cannot grow
    // history.json (and every backup ZIP) without limit.
    cap_sessions(&mut entry.sessions);
}

/// Saves one user-authored custom preset. Returns `false` when nothing was
/// added (blank name or the custom-preset cap is reached) so the caller can
/// report it instead of claiming success.
pub fn save_custom_preset(store: &mut HistoryStore, name: String, packages: Vec<String>) -> bool {
    let name = name.trim().chars().take(120).collect::<String>();
    if name.is_empty() {
        return false;
    }
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(48)
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let slug = if slug.is_empty() || is_windows_reserved_filename(&slug) {
        format!("preset_{}", slug)
    } else {
        slug
    };
    let id = unique_preset_id(&store.custom_presets, &base_preset_id(&slug));
    let mut seen = std::collections::HashSet::new();
    let packages: Vec<String> = packages
        .into_iter()
        .filter(|p| is_valid_package_name(p) && seen.insert(p.clone()))
        .collect();
    if store.custom_presets.len() >= MAX_CUSTOM_PRESETS {
        return false;
    }
    store.custom_presets.push(Preset {
        id,
        name,
        subtitle: format!("Custom preset ({} packages)", packages.len()),
        description: "User-saved custom preset in Slimdroid.".into(),
        target_brands: vec!["all".into()],
        packages,
        include_auto_detected_games: false,
        is_custom: true,
    });
    true
}

/// Duplicates a preset as a new user-owned custom preset. The copy drops any
/// invalid or bootloop-blocked package (so duplicating a built-in preset never
/// produces a custom preset that still lists a critical package) and gets a
/// fresh unique id plus a "(Copy)" suffix. Returns `None` when the custom-preset
/// cap is reached.
pub fn duplicate_preset_as_custom(store: &mut HistoryStore, preset: &Preset) -> Option<String> {
    if store.custom_presets.len() >= MAX_CUSTOM_PRESETS {
        return None;
    }
    let base_name: String = preset.name.trim().chars().take(100).collect();
    let name = format!("{base_name} (Copy)");
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(48)
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let slug = if slug.is_empty() || is_windows_reserved_filename(&slug) {
        format!("preset_{}", slug)
    } else {
        slug
    };
    let id = unique_preset_id(&store.custom_presets, &base_preset_id(&slug));
    let mut seen = std::collections::HashSet::new();
    let packages: Vec<String> = preset
        .packages
        .iter()
        .filter(|p| {
            is_valid_package_name(p)
                && !lookup_package_meta(p)
                    .map(|m| m.safety.is_blocked())
                    .unwrap_or(false)
                && seen.insert((*p).clone())
        })
        .cloned()
        .collect();
    store.custom_presets.push(Preset {
        id: id.clone(),
        name,
        subtitle: format!("Custom preset ({} packages)", packages.len()),
        description: preset.description.clone(),
        target_brands: preset.target_brands.clone(),
        packages,
        include_auto_detected_games: false,
        is_custom: true,
    });
    Some(id)
}

/// Neutralises the characters that would reshape a Markdown table: `|` would
/// start a new column and a newline would end the row. Labels, raw adb output
/// and paths can come from an imported history, so they are treated as
/// untrusted text rather than pasted into the document verbatim.
fn md_table_cell(value: &str) -> String {
    value.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// Same for a heading, bullet or paragraph line: only line breaks are unsafe
/// there, and collapsing them keeps one record on one line.
fn md_inline(value: &str) -> String {
    value.replace(['\r', '\n'], " ")
}

pub fn export_device_markdown(device: &DeviceHistory) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "# Slimdroid Debloat Report — {} {}\n\n",
        md_inline(&device.brand),
        md_inline(&device.model)
    ));
    md.push_str(&format!("- **Serial:** `{}`\n", md_inline(&device.serial)));
    md.push_str(&format!(
        "- **Codename:** `{}`\n",
        md_inline(&device.device_codename)
    ));
    md.push_str(&format!(
        "- **OS / ROM:** {}\n",
        md_inline(&device.os_display)
    ));
    md.push_str(&format!(
        "- **Android:** {}\n",
        md_inline(&device.android_version)
    ));
    md.push_str(&format!(
        "- **First Seen:** {}\n",
        md_inline(&device.first_seen)
    ));
    md.push_str(&format!(
        "- **Last Activity:** {}\n\n",
        md_inline(&device.last_seen)
    ));

    let active = device.active_debloated_packages();
    md.push_str(&format!(
        "## Currently Debloated Packages ({})\n\n",
        active.len()
    ));
    if active.is_empty() {
        md.push_str("_No packages currently debloated._\n\n");
    } else {
        md.push_str("| Package | Label | Action | Size | Type | Restore Method |\n");
        md.push_str("|---|---|---|---|---|---|\n");
        for rec in &active {
            let restore_cmd = if rec.action == DebloatAction::Disable {
                format!("`adb shell pm enable --user 0 {}`", rec.package_name)
            } else if rec.is_system {
                format!(
                    "`adb shell cmd package install-existing {}`",
                    rec.package_name
                )
            } else if let Some(bdir) = &rec.backup_apk_dir {
                let bdir = resolve_record_backup_dir(&device.serial, rec, bdir);
                format!("1-Click Restore from APK backup (`{}`)", bdir.display())
            } else {
                "_Reinstall via Play Store_".to_string()
            };
            md.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | {} |\n",
                md_table_cell(&rec.package_name),
                md_table_cell(&rec.label),
                rec.action.label(),
                format_bytes(rec.size_bytes),
                if rec.is_system { "System" } else { "3rd-Party" },
                md_table_cell(&restore_cmd)
            ));
        }
        md.push('\n');
    }

    md.push_str("## Session History\n\n");
    for sess in device.sessions.iter().rev() {
        let ok = sess.results.iter().filter(|r| r.success).count();
        let mode = if sess.dry_run { " [DRY RUN]" } else { "" };
        md.push_str(&format!(
            "### {} — {}{} ({}/{} succeeded)\n",
            md_inline(&sess.timestamp),
            md_inline(sess.preset_name.as_deref().unwrap_or("Manual Selection")),
            mode,
            ok,
            sess.results.len()
        ));
        for r in &sess.results {
            let icon = if r.success { "OK" } else { "FAIL" };
            let bkp = if r.backup_apk_dir.is_some() {
                " [APK backed up]"
            } else {
                ""
            };
            md.push_str(&format!(
                "- [{}] `{}` ({}) — {}{} (`{}`)\n",
                icon,
                md_inline(&r.package_name),
                md_inline(&r.label),
                r.action.label(),
                bkp,
                md_inline(&r.raw_output)
            ));
        }
        md.push('\n');
    }
    md
}

pub fn write_device_report(device: &DeviceHistory) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(
        &dir,
        &format!("Slimdroid_{}_{stamp}", safe_file_component(&device.serial)),
        "md",
    );
    let content = export_device_markdown(device);
    fs::write(&path, content).map_err(|e| format!("Gagal menulis laporan: {e}"))?;
    Ok(path)
}

/// Keeps a value safe to place in a comment line: strips control characters
/// (including newlines) so a label from an imported backup cannot break out of
/// the comment and inject a command.
fn shell_safe_comment(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Keeps a serial safe to interpolate into a double-quoted default: only
/// characters real ADB serials use (`A-Z a-z 0-9 - _ . :`) survive, so `$`, backticks
/// and quotes from an untrusted history import can never expand in the shell.
fn shell_safe_serial_or_empty(serial: &str) -> String {
    serial
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        .collect()
}

/// Like `shell_safe_serial_or_empty`, but reports whether the serial is usable.
fn shell_safe_serial(serial: &str) -> String {
    let out = shell_safe_serial_or_empty(serial);
    if out.is_empty() {
        "ANDROID_SERIAL".to_string()
    } else {
        out
    }
}

/// Quotes one argument for a POSIX shell script. Single quotes make every byte
/// literal; embedded single quotes are closed, escaped and reopened.
fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Renders a POSIX shell script that restores the currently debloated packages
/// of one device using plain `adb`, so the device can be recovered even without
/// Slimdroid. The serial defaults to the saved one but can be overridden with the
/// first argument (e.g. after a factory reset the serial may differ).
pub fn export_restore_script(device: &DeviceHistory) -> String {
    let mut out = String::new();
    out.push_str("#!/usr/bin/env sh\n");
    out.push_str(&format!(
        "# Slimdroid restore script — {} {} (serial: {})\n",
        shell_safe_comment(&device.brand),
        shell_safe_comment(&device.model),
        shell_safe_comment(&device.serial)
    ));
    out.push_str(&format!(
        "# Generated: {}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    out.push_str("# Usage: sh <this file> [adb_serial]\n");
    out.push_str("# Requires Android platform-tools (adb) on PATH, or set ADB=/path/to/adb.\n");
    out.push_str("set -e\n");
    out.push_str("ADB=\"${ADB:-adb}\"\n");
    out.push_str(&format!(
        "SERIAL=\"${{1:-{}}}\"\n",
        shell_safe_serial_or_empty(&device.serial)
    ));
    out.push_str("run_adb() {\n");
    out.push_str("  if [ -n \"$SERIAL\" ]; then\n");
    out.push_str("    \"$ADB\" -s \"$SERIAL\" \"$@\"\n");
    out.push_str("  else\n");
    out.push_str("    \"$ADB\" \"$@\"\n");
    out.push_str("  fi\n");
    out.push_str("}\n");
    out.push('\n');
    let mut active = device.active_debloated_packages();
    active.sort_by(|a, b| a.package_name.cmp(&b.package_name));
    out.push_str(&format!("# {} package(s) to restore\n", active.len()));
    for rec in &active {
        out.push_str(&format!("# {}\n", shell_safe_comment(&rec.label)));
        // A package name is interpolated unquoted into the generated command,
        // so an imported history entry with shell metacharacters must never
        // reach an executable line.
        if !is_valid_package_name(&rec.package_name) {
            out.push_str(&format!(
                "# Skipped invalid package name: {}\n",
                shell_safe_comment(&rec.package_name)
            ));
            continue;
        }
        if rec.action == DebloatAction::Disable {
            out.push_str(&format!(
                "run_adb shell pm enable --user 0 {}\n",
                rec.package_name
            ));
        } else if rec.is_system {
            out.push_str(&format!(
                "run_adb shell cmd package install-existing {}\n",
                rec.package_name
            ));
        } else if let Some(bdir) = &rec.backup_apk_dir {
            // Pick `install -r` for a single APK and `install-multiple -r` for
            // split APKs, mirroring Slimdroid's own restore path: older adb builds
            // reject install-multiple with one argument. A record imported from
            // another computer keeps that machine's absolute path, so the
            // locally resolved folder is preferred when it exists.
            let resolved = resolve_record_backup_dir(&device.serial, rec, bdir);
            let bdir = resolved.to_string_lossy();
            out.push_str(&format!(
                "set -- {}/*.apk\n",
                shell_single_quote(bdir.trim_end_matches('/'))
            ));
            out.push_str("if [ ! -f \"$1\" ]; then\n");
            out.push_str(&format!(
                "  echo {} >&2\n",
                shell_single_quote(&format!(
                    "No APK backups found for {}; reinstall it manually.",
                    shell_safe_comment(&rec.package_name)
                ))
            ));
            out.push_str("elif [ \"$#\" -eq 1 ]; then\n");
            out.push_str("  run_adb install -r \"$1\"\n");
            out.push_str("else\n");
            out.push_str("  run_adb install-multiple -r \"$@\"\n");
            out.push_str("fi\n");
        } else {
            out.push_str(&format!(
                "# Reinstall {} from Play Store (no local APK backup)\n",
                rec.package_name
            ));
        }
    }
    if active.is_empty() {
        out.push_str("# Nothing to restore.\n");
    }
    out
}

/// Packages the history still records as debloated/disabled but that are
/// installed and enabled again on the live device — typical after an OTA
/// update, a restore from cloud backup, or a manual reinstall by the user.
/// Sorted by package id so the result is deterministic.
pub fn rebloated_packages(
    device: &DeviceHistory,
    live: &[crate::models::PackageEntry],
) -> Vec<String> {
    let mut out: Vec<String> = device
        .active_debloated_packages()
        .into_iter()
        .filter(|rec| {
            live.iter()
                .any(|p| p.package_name == rec.package_name && p.is_installed_u0 && !p.is_disabled)
        })
        .map(|rec| rec.package_name)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Returns the folder a record's APKs are read from on this computer: the
/// stored path when it is a direct child of Slimdroid's own backup root, else
/// the locally derived `apk_backups/<serial>/<package>` folder when it exists.
/// Used by the restore script and the copy-paste command lines so both point at
/// files that are actually present after a backup was imported or copied from
/// another computer.
pub(crate) fn resolve_record_backup_dir(
    serial: &str,
    rec: &ActionResultRecord,
    stored: &str,
) -> PathBuf {
    crate::adb::resolve_backup_apk_dir(
        &apk_backups_dir(),
        serial,
        &rec.package_name,
        Path::new(stored),
    )
    .unwrap_or_else(|| PathBuf::from(stored))
}

/// Returns only the executable `adb` command lines for the currently debloated
/// packages of one device, sorted by package name, without the script header.
/// Used for "Copy commands" so the lines can be pasted straight into a shell.
pub fn restore_command_lines(device: &DeviceHistory) -> Vec<String> {
    let mut active = device.active_debloated_packages();
    active.sort_by(|a, b| a.package_name.cmp(&b.package_name));
    let serial = shell_safe_serial(&device.serial);
    // An empty sanitised serial means the history entry has no usable serial;
    // omit `-s` so adb falls back to its single connected device.
    let target = if serial == "ANDROID_SERIAL" {
        String::new()
    } else {
        format!(" -s {serial}")
    };
    let mut out = Vec::new();
    for rec in &active {
        if !is_valid_package_name(&rec.package_name) {
            out.push(format!(
                "# Skipped invalid package name: {}",
                shell_safe_comment(&rec.package_name)
            ));
            continue;
        }
        if rec.action == DebloatAction::Disable {
            out.push(format!(
                "adb{target} shell pm enable --user 0 {}",
                rec.package_name
            ));
        } else if rec.is_system {
            out.push(format!(
                "adb{target} shell cmd package install-existing {}",
                rec.package_name
            ));
        } else if let Some(bdir) = &rec.backup_apk_dir {
            // A history.json from another computer stores that machine's
            // absolute path. Use the locally resolved folder when it exists,
            // so the pasted commands point at files that are really here;
            // otherwise keep the stored path (the glob then fails loudly on
            // the user's machine instead of silently doing nothing).
            let bdir_path = resolve_record_backup_dir(&device.serial, rec, bdir);
            let bdir = bdir_path.to_string_lossy();
            // Match the runtime branch in the generated script: older adb
            // builds reject install-multiple with a single APK, so one file
            // must be installed with plain `install -r`. The directory is read
            // here only for the count; the glob still expands on the user's
            // machine, so a missing/renamed folder stays a shell-level error.
            let mut apk_count = 0usize;
            if let Ok(entries) = fs::read_dir(&bdir_path) {
                for e in entries.flatten() {
                    if e.path().extension().and_then(|s| s.to_str()) == Some("apk") {
                        apk_count += 1;
                    }
                }
            }
            let subcmd = if apk_count == 1 {
                "install"
            } else {
                "install-multiple"
            };
            out.push(format!(
                "adb{target} {subcmd} -r {}/*.apk",
                shell_single_quote(bdir.trim_end_matches('/'))
            ));
        } else {
            // Not restorable from this machine: say so instead of silently
            // dropping the package from the pasted lines.
            out.push(format!(
                "# {}: no APK backup on this machine — reinstall it manually",
                rec.package_name
            ));
        }
    }
    out
}

/// Join of `restore_command_lines` with newlines, ready for the clipboard.
pub fn restore_commands_text(device: &DeviceHistory) -> String {
    restore_command_lines(device).join("\n")
}

/// Writes the restore script into `exports/`.
pub fn write_restore_script_report(device: &DeviceHistory) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(
        &dir,
        &format!(
            "Slimdroid_Restore_{}_{stamp}",
            safe_file_component(&device.serial)
        ),
        "sh",
    );
    fs::write(&path, export_restore_script(device))
        .map_err(|e| format!("Gagal menulis skrip restore: {e}"))?;
    Ok(path)
}

/// Renders a device diagnostics report (identity, connection state, verdict and
/// every compatibility check with its tip) as Markdown, so a bug report or
/// support ticket can include the exact checklist the app showed.
pub fn export_device_checks_markdown(info: &crate::models::DeviceInfo) -> String {
    use crate::models::CheckLevel;
    let mut md = String::new();
    md.push_str(&format!(
        "# Slimdroid Device Check — {} {}\n\n",
        md_inline(&info.brand),
        md_inline(&info.model)
    ));
    md.push_str(&format!("- **Serial:** `{}`\n", md_inline(&info.serial)));
    md.push_str(&format!(
        "- **Codename:** {}\n",
        md_inline(&info.device_codename)
    ));
    md.push_str(&format!(
        "- **OS / ROM:** {}\n",
        md_inline(&info.os_display)
    ));
    md.push_str(&format!(
        "- **Android:** {} (API {})\n",
        md_inline(&info.android_version),
        info.sdk_int
    ));
    md.push_str(&format!("- **State:** {:?}\n", info.connection_state));
    md.push_str(&format!(
        "- **Verdict:** {}\n",
        info.compatibility.label(crate::i18n::Language::En)
    ));
    if let Some(st) = &info.storage {
        md.push_str(&format!(
            "- **Storage:** {} / {} ({}% used, {} free)\n",
            md_inline(&st.used),
            md_inline(&st.size),
            st.use_percent,
            md_inline(&st.available)
        ));
    }
    md.push_str(&format!(
        "- **Bootloader:** {}\n",
        md_inline(&info.bootloader_state)
    ));
    md.push_str(&format!(
        "- **MDM / Device Owner:** {}\n\n",
        info.mdm_detected
    ));

    let pass = info
        .checks
        .iter()
        .filter(|c| c.level == CheckLevel::Pass)
        .count();
    md.push_str(&format!(
        "## Checklist ({}/{} PASS)\n\n",
        pass,
        info.checks.len()
    ));
    for item in &info.checks {
        let label = match item.level {
            CheckLevel::Pass => "PASS",
            CheckLevel::Warn => "WARN",
            CheckLevel::Fail => "FAIL",
            CheckLevel::Info => "INFO",
        };
        md.push_str(&format!(
            "### [{}] {}\n\n{}\n\n",
            label,
            md_inline(&item.title),
            md_inline(&item.detail)
        ));
        if let Some(hint) = &item.fix_hint {
            md.push_str(&format!("**Tip:** {}\n\n", md_inline(hint)));
        }
    }
    md
}

/// Writes the device check report into `exports/`.
pub fn write_device_checks_report(info: &crate::models::DeviceInfo) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(
        &dir,
        &format!(
            "Slimdroid_Check_{}_{stamp}",
            safe_file_component(&info.serial)
        ),
        "md",
    );
    fs::write(&path, export_device_checks_markdown(info))
        .map_err(|e| format!("Gagal menulis laporan cek: {e}"))?;
    Ok(path)
}

/// Escapes one CSV field per RFC 4180 and neutralises spreadsheet formula
/// prefixes (`=`, `+`, `-`, `@`, tab, CR) so package labels coming from a
/// device or a preset cannot execute as formulas when opened in Excel.
pub fn csv_escape_field(field: &str) -> String {
    let guarded = match field.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{field}"),
        _ => field.to_string(),
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn restore_method_plain(serial: &str, rec: &ActionResultRecord) -> String {
    if rec.action == DebloatAction::Disable {
        format!("adb shell pm enable --user 0 {}", rec.package_name)
    } else if rec.is_system {
        format!(
            "adb shell cmd package install-existing {}",
            rec.package_name
        )
    } else if let Some(bdir) = &rec.backup_apk_dir {
        let bdir = resolve_record_backup_dir(serial, rec, bdir);
        format!("Restore from APK backup ({})", bdir.display())
    } else {
        "Reinstall via Play Store".to_string()
    }
}

/// Renders the currently debloated packages of a device as RFC 4180 CSV for
/// audit/scripting workflows. Columns are stable and documented in README.
/// Single-device output keeps its original 7-column contract (no serial).
pub fn export_device_csv(device: &DeviceHistory) -> String {
    let mut out =
        String::from("package_name,label,action,size_bytes,size_human,kind,restore_method\r\n");
    for rec in device.active_debloated_packages() {
        let row = [
            rec.package_name.clone(),
            rec.label.clone(),
            rec.action.label().to_string(),
            rec.size_bytes.to_string(),
            format_bytes(rec.size_bytes),
            if rec.is_system { "System" } else { "3rd-Party" }.to_string(),
            restore_method_plain(&device.serial, &rec),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Stable tier names used by the package inventory CSV so scripts see the
/// same tokens regardless of the UI language.
fn safety_tier_token(tier: crate::models::SafetyTier) -> &'static str {
    use crate::models::SafetyTier;
    match tier {
        SafetyTier::Safe => "safe",
        SafetyTier::Recommended => "recommended",
        SafetyTier::Caution => "caution",
        SafetyTier::Unknown => "unknown",
        SafetyTier::Critical => "critical",
    }
}

/// Renders an external-cache scan as RFC 4180 CSV, largest first, so the user
/// can see which cache folders dominate before cleaning.
pub fn export_cache_csv(entries: &[crate::models::CacheEntry]) -> String {
    let mut out = String::from("path,label,category,size_bytes,size_human\r\n");
    let mut sorted: Vec<&crate::models::CacheEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.path.cmp(&b.path))
    });
    for e in sorted {
        let row = [
            e.path.clone(),
            e.label.clone(),
            e.category.clone(),
            e.size_bytes.to_string(),
            format_bytes(e.size_bytes),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Renders a running-process scan as RFC 4180 CSV, biggest RSS first.
pub fn export_processes_csv(procs: &[crate::models::RunningProcessInfo]) -> String {
    let mut out = String::from(
        "package_name,label,rss_kb,rss_human,process_count,is_system_protected,is_third_party\r\n",
    );
    let mut sorted: Vec<&crate::models::RunningProcessInfo> = procs.iter().collect();
    sorted.sort_by(|a, b| {
        b.rss_kb
            .cmp(&a.rss_kb)
            .then_with(|| a.package_name.cmp(&b.package_name))
    });
    for p in sorted {
        let row = [
            p.package_name.clone(),
            p.label.clone(),
            p.rss_kb.to_string(),
            format_bytes(p.rss_kb.saturating_mul(1024)),
            p.process_count.to_string(),
            p.is_system_protected.to_string(),
            p.is_third_party.to_string(),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Writes the cache scan CSV into `exports/`.
pub fn write_cache_csv_report(entries: &[crate::models::CacheEntry]) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Cache_{stamp}"), "csv");
    fs::write(&path, export_cache_csv(entries))
        .map_err(|e| format!("Gagal menulis CSV cache: {e}"))?;
    Ok(path)
}

/// Writes the running-process CSV into `exports/`.
pub fn write_processes_csv_report(
    procs: &[crate::models::RunningProcessInfo],
) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Processes_{stamp}"), "csv");
    fs::write(&path, export_processes_csv(procs))
        .map_err(|e| format!("Gagal menulis CSV proses: {e}"))?;
    Ok(path)
}

/// Renders the local backup inventory (APK + media folders) as RFC 4180 CSV so
/// the user can see what is consuming disk before deleting anything.
/// Rows are sorted: APK backups by size desc then serial/package, then media
/// backups by size desc then device dir.
pub fn export_backup_overview_csv(overview: &BackupOverview) -> String {
    let mut out =
        String::from("kind,serial_or_device,package_name,file_count,size_bytes,size_human\r\n");
    let mut apks: Vec<&ApkBackupEntry> = overview.apk_entries.iter().collect();
    apks.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.serial.cmp(&b.serial))
            .then_with(|| a.package_name.cmp(&b.package_name))
    });
    for e in apks {
        let row = [
            "apk".to_string(),
            e.serial.clone(),
            e.package_name.clone(),
            e.file_count.to_string(),
            e.size_bytes.to_string(),
            format_bytes(e.size_bytes),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    let mut media: Vec<&MediaBackupEntry> = overview.media_devices.iter().collect();
    media.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.device_dir.cmp(&b.device_dir))
    });
    for e in media {
        let row = [
            "media".to_string(),
            e.device_dir.clone(),
            String::new(),
            String::new(),
            e.size_bytes.to_string(),
            format_bytes(e.size_bytes),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Writes the backup inventory CSV into `exports/`.
pub fn write_backup_overview_csv_report(overview: &BackupOverview) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Backups_{stamp}"), "csv");
    fs::write(&path, export_backup_overview_csv(overview))
        .map_err(|e| format!("Gagal menulis CSV backup: {e}"))?;
    Ok(path)
}

/// Renders a media scan result as RFC 4180 CSV for auditing large files.
/// Rows are sorted by size (largest first) then name so the output is stable.
pub fn export_media_csv(entries: &[crate::models::MediaFileEntry]) -> String {
    let mut out = String::from(
        "file_name,folder,kind,extension,size_bytes,size_human,last_access_epoch,last_access_iso,modified_epoch,path\r\n",
    );
    let mut sorted: Vec<&crate::models::MediaFileEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.file_name.cmp(&b.file_name))
            .then_with(|| a.path.cmp(&b.path))
    });
    for m in sorted {
        let access = m.effective_access_epoch();
        let row = [
            m.file_name.clone(),
            m.folder_display.clone(),
            match m.kind {
                crate::models::MediaKind::Video => "video".to_string(),
                crate::models::MediaKind::Image => "image".to_string(),
            },
            m.extension.clone(),
            m.size_bytes.to_string(),
            format_bytes(m.size_bytes),
            access.to_string(),
            if access > 0 {
                chrono::DateTime::from_timestamp(access, 0)
                    .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            },
            m.modified_epoch.to_string(),
            m.path.clone(),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Writes the media scan CSV into `exports/`.
pub fn write_media_csv_report(
    entries: &[crate::models::MediaFileEntry],
) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Media_{stamp}"), "csv");
    fs::write(&path, export_media_csv(entries))
        .map_err(|e| format!("Gagal menulis CSV media: {e}"))?;
    Ok(path)
}

/// Renders the current package scan as RFC 4180 CSV for auditing or scripting.
/// Rows are sorted by package name so the output is stable across scans.
pub fn export_packages_csv(packages: &[PackageEntry]) -> String {
    let mut out = String::from(
        "package_name,label,safety,kind,installed_user0,disabled,game,size_bytes,size_human,installer,apk_path,overlay_or_apex\r\n",
    );
    let mut sorted: Vec<&PackageEntry> = packages.iter().collect();
    sorted.sort_by(|a, b| a.package_name.cmp(&b.package_name));
    for p in sorted {
        let row = [
            p.package_name.clone(),
            p.display_label(),
            safety_tier_token(p.effective_safety()).to_string(),
            if p.is_system { "System" } else { "3rd-Party" }.to_string(),
            p.is_installed_u0.to_string(),
            p.is_disabled.to_string(),
            p.is_game_detected().to_string(),
            p.apk_size_bytes.to_string(),
            format_bytes(p.apk_size_bytes),
            p.installer.clone().unwrap_or_default(),
            p.apk_path.clone(),
            p.is_overlay_or_apex().to_string(),
        ];
        out.push_str(
            &row.iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Writes the package inventory CSV into `exports/`.
pub fn write_packages_csv_report(packages: &[PackageEntry]) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Packages_{stamp}"), "csv");
    fs::write(&path, export_packages_csv(packages))
        .map_err(|e| format!("Gagal menulis CSV paket: {e}"))?;
    Ok(path)
}

/// Header for the combined multi-device CSV export (adds a leading `serial`).
pub const ALL_DEVICES_CSV_HEADER: &str =
    "serial,package_name,label,action,size_bytes,size_human,kind,restore_method\r\n";

/// Combined CSV across every saved device. Serial folders are sorted, and each
/// device's packages are sorted by package name, so two exports of the same
/// state diff cleanly (deterministic output for scripted audits).
pub fn export_all_devices_csv(store: &HistoryStore) -> String {
    let mut serials: Vec<&String> = store.devices.keys().collect();
    serials.sort();
    let mut out = String::from(ALL_DEVICES_CSV_HEADER);
    for serial in serials {
        let Some(dev) = store.devices.get(serial) else {
            continue;
        };
        let mut recs = dev.active_debloated_packages();
        recs.sort_by(|a, b| a.package_name.cmp(&b.package_name));
        let mut seen = std::collections::HashSet::new();
        for rec in recs {
            if !seen.insert(rec.package_name.clone()) {
                continue;
            }
            let row = [
                dev.serial.clone(),
                rec.package_name.clone(),
                rec.label.clone(),
                rec.action.label().to_string(),
                rec.size_bytes.to_string(),
                format_bytes(rec.size_bytes),
                if rec.is_system { "System" } else { "3rd-Party" }.to_string(),
                restore_method_plain(&dev.serial, &rec),
            ];
            out.push_str(
                &row.iter()
                    .map(|f| csv_escape_field(f))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            out.push_str("\r\n");
        }
    }
    out
}

/// Combined Markdown report: one document, one section per saved device,
/// ordered by serial for a stable, diffable audit record.
pub fn export_all_devices_markdown(store: &HistoryStore) -> String {
    let mut md = String::from("# Slimdroid Debloat Report — All Devices\n\n");
    md.push_str(&format!("- **Devices:** {}\n\n", store.devices.len()));
    if store.devices.is_empty() {
        md.push_str("_No devices saved._\n");
        return md;
    }
    let mut serials: Vec<&String> = store.devices.keys().collect();
    serials.sort();
    for serial in serials {
        let Some(dev) = store.devices.get(serial) else {
            continue;
        };
        md.push_str(&export_device_markdown(dev));
        md.push_str("\n---\n\n");
    }
    md
}

/// Serialisable row for the combined JSON report: one record per active
/// debloated package, carrying the same facts as the CSV report.
#[derive(serde::Serialize)]
struct AllDevicesJsonPackage {
    package_name: String,
    label: String,
    action: String,
    size_bytes: u64,
    size_human: String,
    kind: String,
    restore_method: String,
}

#[derive(serde::Serialize)]
struct AllDevicesJsonDevice {
    serial: String,
    brand: String,
    model: String,
    os: String,
    android_version: String,
    last_seen: String,
    active_packages: Vec<AllDevicesJsonPackage>,
}

/// Combined JSON report: devices sorted by serial and packages sorted by
/// package name, matching the CSV row content so both formats agree.
pub fn export_all_devices_json(store: &HistoryStore) -> String {
    let mut serials: Vec<&String> = store.devices.keys().collect();
    serials.sort();
    let devices: Vec<AllDevicesJsonDevice> = serials
        .into_iter()
        .filter_map(|serial| store.devices.get(serial))
        .map(|dev| {
            let mut recs = dev.active_debloated_packages();
            recs.sort_by(|a, b| a.package_name.cmp(&b.package_name));
            let mut seen = std::collections::HashSet::new();
            let active_packages = recs
                .into_iter()
                .filter(|r| seen.insert(r.package_name.clone()))
                .map(|rec| AllDevicesJsonPackage {
                    package_name: rec.package_name.clone(),
                    label: rec.label.clone(),
                    action: rec.action.label().to_string(),
                    size_bytes: rec.size_bytes,
                    size_human: format_bytes(rec.size_bytes),
                    kind: if rec.is_system { "System" } else { "3rd-Party" }.to_string(),
                    restore_method: restore_method_plain(&dev.serial, &rec),
                })
                .collect();
            AllDevicesJsonDevice {
                serial: dev.serial.clone(),
                brand: dev.brand.clone(),
                model: dev.model.clone(),
                os: dev.os_display.clone(),
                android_version: dev.android_version.clone(),
                last_seen: dev.last_seen.clone(),
                active_packages,
            }
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "app_version": crate::network::APP_VERSION,
        "devices_total": devices.len(),
        "devices": devices,
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

/// Writes the combined CSV report into `exports/`.
pub fn write_all_devices_csv_report(store: &HistoryStore) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_AllDevices_{stamp}"), "csv");
    fs::write(&path, export_all_devices_csv(store))
        .map_err(|e| format!("Gagal menulis laporan CSV: {e}"))?;
    Ok(path)
}

/// Writes the combined Markdown report into `exports/`.
pub fn write_all_devices_report(store: &HistoryStore) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_AllDevices_{stamp}"), "md");
    fs::write(&path, export_all_devices_markdown(store))
        .map_err(|e| format!("Gagal menulis laporan: {e}"))?;
    Ok(path)
}

/// Writes the combined JSON report into `exports/`.
pub fn write_all_devices_json_report(store: &HistoryStore) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_AllDevices_{stamp}"), "json");
    fs::write(&path, export_all_devices_json(store))
        .map_err(|e| format!("Gagal menulis laporan JSON: {e}"))?;
    Ok(path)
}

pub fn write_device_csv_report(device: &DeviceHistory) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(
        &dir,
        &format!("Slimdroid_{}_{stamp}", safe_file_component(&device.serial)),
        "csv",
    );
    let content = export_device_csv(device);
    fs::write(&path, content).map_err(|e| format!("Gagal menulis laporan CSV: {e}"))?;
    Ok(path)
}

/// Renders the in-app activity console into a plain text audit log: one
/// timestamped line per entry, newline-terminated, with a small header that
/// records when the log was captured.
pub fn format_console_log(lines: &[String]) -> String {
    let mut out = String::from("# Slimdroid ADB Activity Log\n");
    out.push_str(&format!(
        "# Exported: {}\n\n",
        Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Writes the console audit log into `exports/`.
pub fn write_console_log(lines: &[String]) -> Result<PathBuf, String> {
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let path = unique_export_path(&dir, &format!("Slimdroid_Log_{stamp}"), "txt");
    fs::write(&path, format_console_log(lines)).map_err(|e| format!("Gagal menulis log: {e}"))?;
    Ok(path)
}

/// Builds `<dir>/<base>.<ext>` and suffixes `_2`, `_3`, ... when a file with
/// that name already exists, so two exports in the same second never replace
/// each other.
fn unique_export_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let candidate = dir.join(format!("{base}_{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// Builds `Slimdroid_Backup_<timestamp>.zip` and suffixes `_2`, `_3`, ... when
/// a file with that name already exists. Exporting twice in the same second
/// must not overwrite the earlier backup.
fn next_backup_zip_path(dir: &Path) -> PathBuf {
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    unique_export_path(dir, &format!("Slimdroid_Backup_{stamp}"), "zip")
}

/// Exports full Slimdroid data (`history.json`, `settings.json`, `presets/`, `apk_backups/`)
/// into a portable `.zip` archive inside `exports/`.
pub fn export_full_backup_zip() -> Result<PathBuf, String> {
    let base = history_dir();
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let dest = next_backup_zip_path(&dir);
    export_full_backup_zip_from(&base, &dest)
}

/// Like `export_full_backup_zip`, optionally archiving `media_backups/` too.
/// Media backups can be gigabytes of photos and videos, so including them is
/// opt-in and the default archive keeps the original four-root layout.
pub fn export_full_backup_zip_opts(include_media: bool) -> Result<PathBuf, String> {
    let base = history_dir();
    let dir = exports_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder export: {e}"))?;
    let dest = next_backup_zip_path(&dir);
    export_full_backup_zip_from_opts(&base, &dest, include_media)
}

pub fn export_full_backup_zip_from(base_dir: &Path, dest_zip: &Path) -> Result<PathBuf, String> {
    export_full_backup_zip_from_opts(base_dir, dest_zip, false)
}

pub fn export_full_backup_zip_from_opts(
    base_dir: &Path,
    dest_zip: &Path,
    include_media: bool,
) -> Result<PathBuf, String> {
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder backup zip: {e}"))?;
    }
    // Build the archive next to the destination and rename on success, so an
    // interrupted export never leaves a truncated backup in the exports folder.
    let tmp_zip = dest_zip.with_extension("zip.tmp");
    let result = export_full_backup_zip_inner(base_dir, dest_zip, &tmp_zip, include_media);
    if result.is_err() {
        // A failed export must not leave a half-written temp archive behind.
        let _ = fs::remove_file(&tmp_zip);
    }
    result
}

fn export_full_backup_zip_inner(
    base_dir: &Path,
    dest_zip: &Path,
    tmp_zip: &Path,
    include_media: bool,
) -> Result<PathBuf, String> {
    let file = File::create(tmp_zip)
        .map_err(|e| format!("Gagal membuat file backup .zip sementara: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut export_files = 0usize;
    let mut export_bytes = 0u64;
    // A backup without history.json is rejected by `--verify-backup` and by the
    // importer, so refuse to create one instead of writing a ZIP that Slimdroid
    // itself calls broken.
    let history_path = base_dir.join("history.json");
    if !history_path.is_file() || history_path.is_symlink() {
        return Err(
            "history.json tidak ditemukan di folder data; simpan riwayat dulu sebelum backup."
                .into(),
        );
    }
    for top_file in ["history.json", "settings.json"] {
        let p = base_dir.join(top_file);
        if p.is_file() && !p.is_symlink() {
            count_export_file(&p, &mut export_files, &mut export_bytes)?;
            add_file_to_zip(&mut zip, &p, top_file, opts)?;
        }
    }
    for sub in ["presets", "apk_backups"] {
        let sub_dir = base_dir.join(sub);
        if sub_dir.is_dir() {
            add_dir_recursive_to_zip(
                &mut zip,
                base_dir,
                &sub_dir,
                opts,
                &mut export_files,
                &mut export_bytes,
            )?;
        }
    }
    if include_media {
        let sub_dir = base_dir.join("media_backups");
        if sub_dir.is_dir() {
            add_dir_recursive_to_zip(
                &mut zip,
                base_dir,
                &sub_dir,
                opts,
                &mut export_files,
                &mut export_bytes,
            )?;
        }
    }

    zip.finish()
        .map_err(|e| format!("Gagal menutup arsip backup .zip: {e}"))?;
    fs::rename(tmp_zip, dest_zip).map_err(|e| format!("Gagal menyimpan backup .zip final: {e}"))?;
    Ok(dest_zip.to_path_buf())
}

fn add_file_to_zip(
    zip: &mut ZipWriter<File>,
    file_path: &Path,
    archive_name: &str,
    opts: SimpleFileOptions,
) -> Result<(), String> {
    // Stream instead of read-to-Vec: APK backups can be hundreds of MB and
    // buffering the whole file would spike the UI process memory.
    let mut src = File::open(file_path)
        .map_err(|e| format!("Gagal membuka {} untuk backup: {e}", file_path.display()))?;
    zip.start_file(archive_name, opts)
        .map_err(|e| format!("Gagal menambah entry zip {archive_name}: {e}"))?;
    io::copy(&mut src, zip).map_err(|e| format!("Gagal menulis data zip {archive_name}: {e}"))?;
    Ok(())
}

/// Upper bounds for portable backup export. The import side already caps an
/// archive at 1 GiB; exporting more than it can import would produce a file
/// the app itself refuses to read back.
const MAX_EXPORT_FILES: usize = 20_000;
const MAX_EXPORT_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

fn add_dir_recursive_to_zip(
    zip: &mut ZipWriter<File>,
    base_dir: &Path,
    cur_dir: &Path,
    opts: SimpleFileOptions,
    files: &mut usize,
    total_bytes: &mut u64,
) -> Result<(), String> {
    let entries = fs::read_dir(cur_dir)
        .map_err(|e| format!("Gagal membaca folder {}: {e}", cur_dir.display()))?;
    for entry in entries.flatten() {
        let p = entry.path();
        // Never follow symlinks out of the data directory while archiving.
        if p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            add_dir_recursive_to_zip(zip, base_dir, &p, opts, files, total_bytes)?;
        } else if p.is_file() {
            let rel = p
                .strip_prefix(base_dir)
                .map_err(|e| format!("Path error: {e}"))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            // Only archive what `--verify-backup` and the importer accept: .apk
            // under apk_backups/, .json under presets/, and media files under
            // media_backups/. A stray file (a README, a .tmp) would otherwise
            // be shipped inside a backup that Slimdroid itself calls invalid.
            let lower = rel_str.to_ascii_lowercase();
            let allowed = (lower.starts_with("apk_backups/") && lower.ends_with(".apk"))
                || (lower.starts_with("presets/") && lower.ends_with(".json"))
                || (lower.starts_with("media_backups/") && has_media_extension(&lower));
            if !allowed {
                continue;
            }
            count_export_file(&p, files, total_bytes)?;
            add_file_to_zip(zip, &p, &rel_str, opts)?;
        }
    }
    Ok(())
}

/// Accounts for one file before archiving it; fails fast when the backup would
/// exceed the limits the importer accepts.
fn count_export_file(path: &Path, files: &mut usize, total_bytes: &mut u64) -> Result<(), String> {
    *files += 1;
    if *files > MAX_EXPORT_FILES {
        return Err(format!(
            "Backup melebihi batas {} file; hapus backup APK lama lalu coba lagi.",
            MAX_EXPORT_FILES
        ));
    }
    let len = fs::metadata(path)
        .map_err(|e| format!("Gagal membaca ukuran {}: {e}", path.display()))?
        .len();
    *total_bytes = total_bytes.saturating_add(len);
    if *total_bytes > MAX_EXPORT_TOTAL_BYTES {
        return Err(
            "Backup melebihi batas total 1 GiB; hapus backup APK lama lalu coba lagi.".into(),
        );
    }
    Ok(())
}

/// Imports a Slimdroid `.zip` full backup safely (with zip-slip protection), merging device
/// histories, custom presets (sanitizing critical packages), and restoring APK backup folders.
/// Result of auditing a full backup ZIP without importing it. Counts describe
/// what `import_full_backup_zip` would merge; `issues` lists entries the
/// importer would refuse, so a user can spot a tampered or truncated archive
/// before touching local history.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BackupVerifyReport {
    pub entry_count: usize,
    pub total_bytes: u64,
    pub devices: usize,
    pub sessions: usize,
    pub custom_presets: usize,
    pub apk_files: usize,
    pub preset_files: usize,
    /// Media files under `media_backups/` (only archives exported with media).
    pub media_files: usize,
    pub protected_packages: Vec<String>,
    pub has_history_json: bool,
    pub has_settings_json: bool,
    pub issues: Vec<String>,
}

/// Reads and validates a backup archive exactly like the importer, but writes
/// nothing to disk and mutates no state. Every unsafe entry that the importer
/// would reject is reported in `issues`.
/// Local data-directory health summary used by `--doctor`. Read-only: it
/// never repairs, deletes or rewrites anything.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct DataHealthReport {
    pub data_dir: String,
    pub history_present: bool,
    pub history_bytes: u64,
    pub history_corrupt_copy: bool,
    pub settings_present: bool,
    pub devices: usize,
    pub sessions: usize,
    pub custom_presets: usize,
    pub apk_backups: usize,
    pub apk_backup_bytes: u64,
    pub media_backups: usize,
    pub media_backup_bytes: u64,
    pub protected_packages: usize,
    pub uad_cache_present: bool,
    /// Backup folders on disk with no matching saved device/session record.
    pub orphan_apk_backups: usize,
    /// Debloated records that point at a backup folder which no longer exists.
    pub missing_apk_backups: usize,
    /// Records whose package id fails the allowlist (possible tampered history).
    pub invalid_package_records: usize,
    pub issues: Vec<String>,
}

impl DataHealthReport {
    pub fn ok(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Inspects the Slimdroid data directory and returns what it found without
/// changing a single byte on disk.
pub fn data_health_report() -> DataHealthReport {
    let dir = history_dir();
    let store = load_history();
    let settings = load_settings();
    data_health_report_in(&dir, &store, &settings)
}

/// Same as `data_health_report`, but against an explicit data directory and
/// already-loaded state so tests can exercise it without touching real data.
pub fn data_health_report_in(
    dir: &Path,
    store: &HistoryStore,
    settings: &AppSettings,
) -> DataHealthReport {
    let dir = dir.to_path_buf();
    let mut r = DataHealthReport {
        data_dir: dir.display().to_string(),
        ..Default::default()
    };
    let hist_path = dir.join("history.json");
    // A fresh install has neither file; that is not a problem, only a fact.
    if let Ok(meta) = fs::metadata(&hist_path) {
        r.history_present = true;
        r.history_bytes = meta.len();
    }
    if dir.join("history.json.corrupt").is_file() {
        r.history_corrupt_copy = true;
        r.issues
            .push("history.json.corrupt exists from an earlier unreadable file".into());
    }
    // settings.json gets the same `.corrupt` copy when it cannot be parsed, so
    // a missing protection list is reported here instead of silently defaulting.
    if dir.join("settings.json.corrupt").is_file() {
        r.issues.push(
            "settings.json.corrupt exists from an earlier unreadable file; protected packages may have reset"
                .into(),
        );
    }
    r.settings_present = dir.join("settings.json").is_file();
    r.uad_cache_present = uad_cache_path().is_file();

    r.devices = store.devices.len();
    r.sessions = store.devices.values().map(|d| d.sessions.len()).sum();
    r.custom_presets = store.custom_presets.len();
    r.protected_packages = settings.protected_packages.len();

    let overview = scan_backup_overview(&dir);
    r.apk_backups = overview.apk_entries.len();
    r.apk_backup_bytes = overview.apk_total_bytes;
    r.media_backups = overview.media_devices.len();
    r.media_backup_bytes = overview.media_total_bytes;

    // A backup folder is orphaned when no saved record of its serial mentions
    // the package (active or restored) — the files are still usable but the
    // History timeline no longer points at them.
    let mut recorded_keys: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    for (serial, dev) in &store.devices {
        for sess in &dev.sessions {
            for rec in &sess.results {
                recorded_keys.insert((serial.clone(), rec.package_name.clone()));
                if !is_valid_package_name(&rec.package_name) {
                    r.invalid_package_records += 1;
                }
            }
        }
    }
    for entry in &overview.apk_entries {
        if !recorded_keys.contains(&(entry.serial.clone(), entry.package_name.clone())) {
            r.orphan_apk_backups += 1;
        }
    }
    // Debloated third-party packages whose recorded backup folder is gone.
    // A hand-copied history.json may still name another computer's path, so
    // the same local-root resolver that restore_record uses decides whether
    // the folder is actually reachable from this computer.
    let backup_root = dir.join("apk_backups");
    for (serial, dev) in &store.devices {
        for rec in dev.active_debloated_packages() {
            if rec.is_system || rec.action == DebloatAction::Disable {
                continue;
            }
            let Some(bdir) = &rec.backup_apk_dir else {
                continue;
            };
            if crate::adb::resolve_backup_apk_dir(
                &backup_root,
                serial,
                &rec.package_name,
                Path::new(bdir),
            )
            .map(|p| !p.is_dir())
            .unwrap_or(true)
            {
                r.missing_apk_backups += 1;
            }
        }
    }
    if r.invalid_package_records > 0 {
        r.issues.push(format!(
            "{} history record(s) have an invalid package name",
            r.invalid_package_records
        ));
    }
    if r.missing_apk_backups > 0 {
        r.issues.push(format!(
            "{} active debloat record(s) point at a missing APK backup folder",
            r.missing_apk_backups
        ));
    }
    r
}

/// JSON form of the data health report for `--doctor --json`.
pub fn data_health_report_json(r: &DataHealthReport) -> String {
    let mut value = match serde_json::to_value(r) {
        Ok(v) => v,
        Err(_) => return "{}".to_string(),
    };
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "status".into(),
            serde_json::Value::String(if r.ok() { "ok" } else { "issues" }.into()),
        );
    }
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
}

/// JSON form of the backup verify report for `--verify-backup --json`.
pub fn backup_verify_report_json(r: &BackupVerifyReport) -> String {
    let mut value = match serde_json::to_value(r) {
        Ok(v) => v,
        Err(_) => return "{}".to_string(),
    };
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "status".into(),
            serde_json::Value::String(if r.issues.is_empty() { "ok" } else { "issues" }.into()),
        );
    }
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
}

/// One fact per line so `--doctor` output can be grepped.
pub fn format_data_health_report(r: &DataHealthReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("data_dir: {}\n", r.data_dir));
    out.push_str(&format!("history_present: {}\n", r.history_present));
    out.push_str(&format!("history_bytes: {}\n", r.history_bytes));
    out.push_str(&format!(
        "history_corrupt_copy: {}\n",
        r.history_corrupt_copy
    ));
    out.push_str(&format!("settings_present: {}\n", r.settings_present));
    out.push_str(&format!("uad_cache_present: {}\n", r.uad_cache_present));
    out.push_str(&format!("devices: {}\n", r.devices));
    out.push_str(&format!("sessions: {}\n", r.sessions));
    out.push_str(&format!("custom_presets: {}\n", r.custom_presets));
    out.push_str(&format!("protected_packages: {}\n", r.protected_packages));
    out.push_str(&format!("apk_backups: {}\n", r.apk_backups));
    out.push_str(&format!("apk_backup_bytes: {}\n", r.apk_backup_bytes));
    out.push_str(&format!("media_backups: {}\n", r.media_backups));
    out.push_str(&format!("media_backup_bytes: {}\n", r.media_backup_bytes));
    out.push_str(&format!("orphan_apk_backups: {}\n", r.orphan_apk_backups));
    out.push_str(&format!("missing_apk_backups: {}\n", r.missing_apk_backups));
    out.push_str(&format!(
        "invalid_package_records: {}\n",
        r.invalid_package_records
    ));
    out.push_str(&format!(
        "status: {}\n",
        if r.ok() { "ok" } else { "issues" }
    ));
    for issue in &r.issues {
        out.push_str(&format!("issue: {issue}\n"));
    }
    out
}

pub fn verify_full_backup_zip(zip_path: &Path) -> BackupVerifyReport {
    let mut report = BackupVerifyReport::default();
    let Ok(file) = File::open(zip_path) else {
        report.issues.push("cannot open backup file".into());
        return report;
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        report.issues.push("file is not a valid ZIP archive".into());
        return report;
    };
    report.entry_count = archive.len();
    const MAX_HISTORY_JSON_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_SETTINGS_JSON_BYTES: u64 = 1024 * 1024;
    const MAX_EXTRACT_BYTES: u64 = 256 * 1024 * 1024;
    const MAX_TOTAL_EXTRACT_BYTES: u64 = 1024 * 1024 * 1024;

    let mut total_extract = 0u64;
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            report.issues.push(format!("entry #{i} unreadable"));
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Ok(raw_name) = entry.name() else {
            report
                .issues
                .push(format!("entry #{i} has an invalid name"));
            continue;
        };
        let raw_name = raw_name.to_string();
        if raw_name.contains('\\') || raw_name.starts_with('/') {
            report.issues.push(format!("unsafe entry name: {raw_name}"));
            continue;
        }
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            report.issues.push(format!("unsafe path entry #{i}"));
            continue;
        };
        let rel_norm = rel_path.to_string_lossy().replace('\\', "/");
        if entry.is_symlink() {
            report.issues.push(format!("symlink entry: {rel_norm}"));
            continue;
        }
        if rel_norm == "history.json" {
            report.has_history_json = true;
            if entry.size() > MAX_HISTORY_JSON_BYTES {
                report.issues.push("history.json too large".into());
                continue;
            }
            let mut raw = String::new();
            if (&mut entry)
                .take(MAX_HISTORY_JSON_BYTES + 1)
                .read_to_string(&mut raw)
                .is_err()
            {
                report.issues.push("history.json unreadable".into());
                continue;
            }
            match serde_json::from_str::<HistoryStore>(&raw) {
                Ok(imported) => {
                    report.devices = imported
                        .devices
                        .values()
                        .filter(|d| !d.serial.trim().is_empty())
                        .count();
                    report.sessions = imported.devices.values().map(|d| d.sessions.len()).sum();
                    report.custom_presets = imported.custom_presets.len();
                    let invalid: usize = imported
                        .devices
                        .values()
                        .flat_map(|d| d.sessions.iter())
                        .flat_map(|s| s.results.iter())
                        .filter(|r| !is_valid_package_name(&r.package_name))
                        .count();
                    if invalid > 0 {
                        report.issues.push(format!(
                            "history.json contains {invalid} record(s) with an invalid package name"
                        ));
                    }
                }
                Err(_) => report.issues.push("history.json is not valid".into()),
            }
        } else if rel_norm == "settings.json" {
            report.has_settings_json = true;
            if entry.size() > MAX_SETTINGS_JSON_BYTES {
                report.issues.push("settings.json too large".into());
                continue;
            }
            let mut raw = String::new();
            if (&mut entry)
                .take(MAX_SETTINGS_JSON_BYTES + 1)
                .read_to_string(&mut raw)
                .is_err()
            {
                report.issues.push("settings.json unreadable".into());
                continue;
            }
            match serde_json::from_str::<AppSettings>(&raw) {
                Ok(imported) => {
                    report.protected_packages =
                        sanitize_protected_packages(&imported.protected_packages);
                }
                Err(_) => report.issues.push("settings.json is not valid".into()),
            }
        } else if rel_norm.starts_with("apk_backups/")
            || rel_norm.starts_with("presets/")
            || rel_norm.starts_with("media_backups/")
        {
            // Backups contain only files Slimdroid itself wrote: `.apk` under
            // apk_backups/, `.json` under presets/, and media files under
            // media_backups/. Anything else is an attempt to plant arbitrary
            // content in the data directory.
            let lower = rel_norm.to_ascii_lowercase();
            let allowed = (lower.starts_with("apk_backups/") && lower.ends_with(".apk"))
                || (lower.starts_with("presets/") && lower.ends_with(".json"))
                || (lower.starts_with("media_backups/") && has_media_extension(&lower));
            if !allowed {
                report
                    .issues
                    .push(format!("entry not allowed in a backup: {rel_norm}"));
                continue;
            }
            if entry.size() > MAX_EXTRACT_BYTES {
                report.issues.push(format!("{rel_norm} too large"));
                continue;
            }
            if total_extract.saturating_add(entry.size()) > MAX_TOTAL_EXTRACT_BYTES {
                report
                    .issues
                    .push("archive exceeds the 1 GiB total limit".into());
                continue;
            }
            total_extract = total_extract.saturating_add(entry.size());
            report.total_bytes = report.total_bytes.saturating_add(entry.size());
            if rel_norm.ends_with(".apk") {
                report.apk_files += 1;
            } else if rel_norm.starts_with("media_backups/") {
                report.media_files += 1;
            } else {
                // A preset file under presets/ is written by Slimdroid as a
                // PresetExportFile (or a bare Preset). A corrupt JSON would
                // import cleanly and only fail later when the user tries to
                // load it, so verify parses it here.
                let mut raw = String::new();
                if (&mut entry)
                    .take(MAX_EXTRACT_BYTES + 1)
                    .read_to_string(&mut raw)
                    .is_err()
                {
                    report.issues.push(format!("{rel_norm} unreadable"));
                    continue;
                }
                if serde_json::from_str::<PresetExportFile>(&raw).is_err()
                    && serde_json::from_str::<Preset>(&raw).is_err()
                {
                    report
                        .issues
                        .push(format!("preset file is not valid: {rel_norm}"));
                    continue;
                }
                report.preset_files += 1;
            }
        } else {
            report.issues.push(format!("unexpected entry: {rel_norm}"));
        }
    }
    if !report.has_history_json {
        report.issues.push("history.json missing".into());
    }
    report
}

/// One-line-per-fact text used by `--verify-backup` so scripts can grep it.
pub fn format_backup_verify_report(report: &BackupVerifyReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("entries: {}\n", report.entry_count));
    out.push_str(&format!("devices: {}\n", report.devices));
    out.push_str(&format!("sessions: {}\n", report.sessions));
    out.push_str(&format!("custom_presets: {}\n", report.custom_presets));
    out.push_str(&format!("apk_files: {}\n", report.apk_files));
    out.push_str(&format!("preset_files: {}\n", report.preset_files));
    out.push_str(&format!("media_files: {}\n", report.media_files));
    out.push_str(&format!(
        "protected_packages: {}\n",
        report.protected_packages.len()
    ));
    out.push_str(&format!(
        "status: {}\n",
        if report.issues.is_empty() {
            "ok"
        } else {
            "issues"
        }
    ));
    for issue in &report.issues {
        out.push_str(&format!("issue: {issue}\n"));
    }
    out
}

pub fn import_full_backup_zip(
    zip_path: &Path,
    current_store: &mut HistoryStore,
) -> Result<BackupImportSummary, String> {
    let base = history_dir();
    let summary = import_full_backup_zip_into(zip_path, &base, current_store)?;
    save_history(current_store)?;
    Ok(summary)
}

pub fn import_full_backup_zip_into(
    zip_path: &Path,
    base_dir: &Path,
    current_store: &mut HistoryStore,
) -> Result<BackupImportSummary, String> {
    // Import validates and extracts incrementally. Keep a snapshot so a failure
    // halfway through cannot leave the in-memory history mutated without the
    // matching files on disk.
    let snapshot = current_store.clone();
    let mut created_files: Vec<PathBuf> = Vec::new();
    let result =
        import_full_backup_zip_inner(zip_path, base_dir, current_store, &mut created_files, false);
    if result.is_err() {
        *current_store = snapshot;
        // Only remove files this import created; pre-existing files were
        // overwritten in place and stay as they were.
        for path in created_files.into_iter().rev() {
            let _ = fs::remove_file(path);
        }
    }
    result
}

/// What a real import would change, computed by running the same merge on a
/// private copy of the history. Nothing is written to disk and no live state is
/// mutated, so a preview is always safe to run before committing to an import.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BackupImportPreview {
    /// Serials that would be added as brand-new devices.
    pub devices_new: Vec<String>,
    /// Existing serials whose metadata or session list would change.
    pub devices_updated: Vec<String>,
    /// Sessions that would be appended across every device.
    pub sessions_added: usize,
    /// Names of custom presets that would be added (duplicates are skipped).
    pub presets_added: Vec<String>,
    /// APK entries the importer would extract under `apk_backups/`.
    pub apk_files_restored: usize,
    /// Media entries the importer would extract under `media_backups/`.
    pub media_files_restored: usize,
    /// Protected packages recovered from `settings.json` that are not already
    /// in the local protection list.
    pub protected_packages_new: Vec<String>,
    pub would_change: bool,
}

/// Rehearses `import_full_backup_zip` against a clone of the current history
/// and settings. Returns the same errors the real import would return (unsafe
/// entries, bad JSON, oversized payloads), so a caller can tell a preview of a
/// valid archive from a preview that would fail.
pub fn preview_import_backup_zip_into(
    zip_path: &Path,
    base_dir: &Path,
    current_store: &HistoryStore,
    current_settings: &AppSettings,
) -> Result<BackupImportPreview, String> {
    let mut work = current_store.clone();
    let mut created_files: Vec<PathBuf> = Vec::new();
    let summary =
        import_full_backup_zip_inner(zip_path, base_dir, &mut work, &mut created_files, true)?;
    let mut preview = BackupImportPreview {
        presets_added: work
            .custom_presets
            .iter()
            .filter(|p| !current_store.custom_presets.iter().any(|c| c.id == p.id))
            .map(|p| p.name.clone())
            .collect(),
        apk_files_restored: summary.apk_files_restored,
        media_files_restored: summary.media_files_restored,
        protected_packages_new: summary
            .protected_packages
            .iter()
            .filter(|p| !current_settings.protected_packages.iter().any(|c| c == *p))
            .cloned()
            .collect(),
        ..Default::default()
    };
    for (serial, dev) in &work.devices {
        match current_store.devices.get(serial) {
            Some(old) => {
                let old_ids: std::collections::HashSet<&str> =
                    old.sessions.iter().map(|s| s.id.as_str()).collect();
                let added = dev
                    .sessions
                    .iter()
                    .filter(|s| !old_ids.contains(s.id.as_str()))
                    .count();
                let metadata_changed = dev.last_seen != old.last_seen
                    || dev.os_display != old.os_display
                    || dev.android_version != old.android_version
                    || dev.initial_packages_snapshot != old.initial_packages_snapshot;
                if added > 0 || metadata_changed {
                    preview.sessions_added += added;
                    preview.devices_updated.push(serial.clone());
                }
            }
            None => {
                preview.devices_new.push(serial.clone());
                preview.sessions_added += dev.sessions.len();
            }
        }
    }
    preview.devices_new.sort();
    preview.devices_updated.sort();
    preview.would_change = !preview.devices_new.is_empty()
        || !preview.devices_updated.is_empty()
        || !preview.presets_added.is_empty()
        || preview.apk_files_restored > 0
        || preview.media_files_restored > 0
        || !preview.protected_packages_new.is_empty();
    Ok(preview)
}

/// One fact per line so `--preview-import` output can be grepped.
pub fn format_import_preview(r: &BackupImportPreview) -> String {
    let mut out = String::new();
    out.push_str(&format!("devices_new: {}\n", r.devices_new.len()));
    out.push_str(&format!("devices_updated: {}\n", r.devices_updated.len()));
    out.push_str(&format!("sessions_added: {}\n", r.sessions_added));
    out.push_str(&format!("presets_added: {}\n", r.presets_added.len()));
    out.push_str(&format!("apk_files_restored: {}\n", r.apk_files_restored));
    out.push_str(&format!(
        "media_files_restored: {}\n",
        r.media_files_restored
    ));
    out.push_str(&format!(
        "protected_packages_new: {}\n",
        r.protected_packages_new.len()
    ));
    out.push_str(&format!("would_change: {}\n", r.would_change));
    for serial in &r.devices_new {
        out.push_str(&format!("new_device: {serial}\n"));
    }
    for serial in &r.devices_updated {
        out.push_str(&format!("updated_device: {serial}\n"));
    }
    for name in &r.presets_added {
        out.push_str(&format!("new_preset: {name}\n"));
    }
    for pkg in &r.protected_packages_new {
        out.push_str(&format!("new_protected: {pkg}\n"));
    }
    out
}

/// JSON form of the import preview for `--preview-import --json`.
pub fn import_preview_json(r: &BackupImportPreview) -> String {
    let mut value = match serde_json::to_value(r) {
        Ok(v) => v,
        Err(_) => return "{}".to_string(),
    };
    if let Some(obj) = value.as_object_mut() {
        obj.insert("status".into(), serde_json::Value::String("ok".into()));
    }
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
}

/// Extensions the media cleaner scans for; a backup may only carry these
/// under `media_backups/`, so a crafted archive cannot plant executables
/// there and have a later restore push them back to the phone.
pub(crate) fn has_media_extension(lower_path: &str) -> bool {
    const EXTS: [&str; 14] = [
        ".jpg", ".jpeg", ".png", ".webp", ".heic", ".heif", ".gif", ".mp4", ".mkv", ".mov", ".avi",
        ".3gp", ".webm", ".m4v",
    ];
    EXTS.iter().any(|e| lower_path.ends_with(e))
}

/// Drops result records whose package name is not a valid Android package id.
/// A backup archive is untrusted input; keeping such a record would let a
/// crafted `package_name` reach UI text, reports and generated shell lines.
fn sanitize_imported_session(session: &mut DebloatSession) {
    session
        .results
        .retain(|r| is_valid_package_name(&r.package_name));
}

/// Re-points the APK backup folder of imported records at this computer's
/// backup root. `history.json` stores an absolute `backup_apk_dir`, so an
/// archive created on another machine (different user name, drive letter or
/// home directory) would fail `restore_record`'s "must live under our backup
/// root" check even though the APKs themselves were extracted here. The
/// archive layout is `apk_backups/<serial>/<package>/`, matching what
/// `backup_package_apks` writes, so the folder is derived from the serial and
/// package id rather than trusted from the archive.
fn rebase_imported_backup_dirs(session: &mut DebloatSession, serial: &str, base_dir: &Path) {
    for rec in &mut session.results {
        if rec.is_system
            || rec.action != DebloatAction::UninstallUser0
            || rec.backup_apk_dir.is_none()
        {
            continue;
        }
        rec.backup_apk_dir = Some(
            base_dir
                .join("apk_backups")
                .join(crate::adb::safe_path_segment(serial))
                .join(crate::adb::safe_path_segment(&rec.package_name))
                .to_string_lossy()
                .to_string(),
        );
    }
}

fn import_full_backup_zip_inner(
    zip_path: &Path,
    base_dir: &Path,
    current_store: &mut HistoryStore,
    created_files: &mut Vec<PathBuf>,
    dry_run: bool,
) -> Result<BackupImportSummary, String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Gagal membuka file backup {}: {e}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("File bukan arsip ZIP Slimdroid yang valid: {e}"))?;

    let mut devices_merged = 0usize;
    let mut presets_added = 0usize;
    let mut apk_files_restored = 0usize;
    let mut media_files_restored = 0usize;
    let mut protected_packages: Vec<String> = Vec::new();
    let mut total_extracted = 0u64;
    let mut saw_history = false;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Gagal membaca entry ZIP #{i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry
            .name()
            .map_err(|e| format!("Nama entri ZIP #{i} tidak valid: {e}"))?
            .to_string();
        if raw_name.contains('\\') || raw_name.starts_with('/') {
            return Err(format!("Nama entri ZIP tidak aman: {raw_name}"));
        }
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err(format!("Path entri ZIP tidak aman: #{}", i));
        };
        let rel_norm = rel_path.to_string_lossy().replace('\\', "/");

        // Refuse symlink entries outright: they could later be followed by a
        // write into a directory outside the backup folder.
        if entry.is_symlink() {
            return Err(format!("Entri ZIP #{i} adalah symlink; import dibatalkan."));
        }

        if rel_norm == "history.json" {
            saw_history = true;
            // Cap the JSON we read from an untrusted archive to avoid an
            // unbounded allocation from a hostile/corrupt backup file.
            const MAX_HISTORY_JSON_BYTES: u64 = 32 * 1024 * 1024;
            if entry.size() > MAX_HISTORY_JSON_BYTES {
                return Err("history.json di dalam ZIP terlalu besar.".into());
            }
            let mut raw = String::new();
            // `entry.size()` comes from the archive header and can lie; cap the
            // actual stream read as well.
            (&mut entry)
                .take(MAX_HISTORY_JSON_BYTES + 1)
                .read_to_string(&mut raw)
                .map_err(|e| format!("Gagal membaca history.json dari ZIP: {e}"))?;
            if raw.len() as u64 > MAX_HISTORY_JSON_BYTES {
                return Err("history.json di dalam ZIP terlalu besar.".into());
            }
            let imported: HistoryStore = serde_json::from_str(&raw)
                .map_err(|e| format!("Format history.json di dalam ZIP tidak valid: {e}"))?;

            for (serial, imp_dev) in imported.devices {
                if serial.trim().is_empty() {
                    continue;
                }
                devices_merged += 1;
                if let Some(existing) = current_store.devices.get_mut(&serial) {
                    if imp_dev.last_seen > existing.last_seen {
                        existing.last_seen = imp_dev.last_seen;
                        existing.os_display = imp_dev.os_display;
                        existing.android_version = imp_dev.android_version;
                    }
                    if existing.initial_packages_snapshot.is_empty()
                        && !imp_dev.initial_packages_snapshot.is_empty()
                    {
                        existing.initial_package_count = imp_dev.initial_package_count;
                        existing.initial_packages_snapshot = imp_dev.initial_packages_snapshot;
                    }
                    for mut sess in imp_dev.sessions {
                        sanitize_imported_session(&mut sess);
                        rebase_imported_backup_dirs(&mut sess, &serial, base_dir);
                        if !existing.sessions.iter().any(|s| s.id == sess.id) {
                            existing.sessions.push(sess);
                        }
                    }
                    cap_sessions(&mut existing.sessions);
                } else {
                    let mut dev = imp_dev;
                    for sess in &mut dev.sessions {
                        sanitize_imported_session(sess);
                        rebase_imported_backup_dirs(sess, &serial, base_dir);
                    }
                    cap_sessions(&mut dev.sessions);
                    current_store.devices.insert(serial, dev);
                }
            }

            for mut preset in imported.custom_presets {
                let mut seen_pkg = std::collections::HashSet::new();
                preset.packages.retain(|pkg| {
                    is_valid_package_name(pkg)
                        && !lookup_package_meta(pkg)
                            .map(|m| m.safety.is_blocked())
                            .unwrap_or(false)
                        && seen_pkg.insert(pkg.clone())
                });
                let exists = current_store
                    .custom_presets
                    .iter()
                    .any(|p| p.id == preset.id || p.name == preset.name);
                if !exists && current_store.custom_presets.len() < MAX_CUSTOM_PRESETS {
                    current_store.custom_presets.push(preset);
                    presets_added += 1;
                }
            }
        } else if rel_norm == "settings.json" {
            // Backup archives ship settings.json for portability. Only the
            // user's protection list is recovered: it is a safety guard, and
            // restoring it keeps protected packages shielded after a move to a
            // new computer. Everything else stays under this computer's own
            // preferences, so an untrusted archive cannot flip ADB paths or
            // auto-backup switches.
            const MAX_SETTINGS_JSON_BYTES: u64 = 1024 * 1024;
            if entry.size() > MAX_SETTINGS_JSON_BYTES {
                return Err("settings.json di dalam ZIP terlalu besar.".into());
            }
            let mut raw = String::new();
            (&mut entry)
                .take(MAX_SETTINGS_JSON_BYTES + 1)
                .read_to_string(&mut raw)
                .map_err(|e| format!("Gagal membaca settings.json dari ZIP: {e}"))?;
            if raw.len() as u64 > MAX_SETTINGS_JSON_BYTES {
                return Err("settings.json di dalam ZIP terlalu besar.".into());
            }
            let imported: AppSettings = serde_json::from_str(&raw)
                .map_err(|e| format!("Format settings.json di dalam ZIP tidak valid: {e}"))?;
            for pkg in sanitize_protected_packages(&imported.protected_packages) {
                if !protected_packages.contains(&pkg) {
                    protected_packages.push(pkg);
                }
            }
        } else if rel_norm.starts_with("apk_backups/")
            || rel_norm.starts_with("presets/")
            || rel_norm.starts_with("media_backups/")
        {
            // Backups contain only files Slimdroid itself wrote: `.apk` under
            // apk_backups/, `.json` under presets/, and media files under
            // media_backups/. Anything else is an attempt to plant arbitrary
            // content in the data directory.
            let lower = rel_norm.to_ascii_lowercase();
            let allowed = (lower.starts_with("apk_backups/") && lower.ends_with(".apk"))
                || (lower.starts_with("presets/") && lower.ends_with(".json"))
                || (lower.starts_with("media_backups/") && has_media_extension(&lower));
            if !allowed {
                return Err(format!(
                    "Entri ZIP {rel_norm} tidak diizinkan di folder backup."
                ));
            }
            let out_path = base_dir.join(&rel_path);
            // Check every component between base_dir and the file: a symlinked
            // `apk_backups` or `presets` dir would redirect writes outside.
            let mut probe = base_dir.to_path_buf();
            for comp in rel_path.components() {
                probe.push(comp);
                if probe.is_symlink() {
                    return Err(format!(
                        "Target {} atau foldernya adalah symlink; import dibatalkan.",
                        probe.display()
                    ));
                }
            }
            if !dry_run && let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Gagal membuat folder restore: {e}"))?;
            }
            let mut buf = Vec::new();
            // Owner-only permissions on extracted backup/preset files; they can
            // contain device identifiers and package lists, so no group/other read.
            const MAX_EXTRACT_BYTES: u64 = 256 * 1024 * 1024;
            const MAX_TOTAL_EXTRACT_BYTES: u64 = 1024 * 1024 * 1024;
            if entry.size() > MAX_EXTRACT_BYTES {
                return Err(format!(
                    "Entri ZIP {rel_norm} terlalu besar untuk diekstrak."
                ));
            }
            if total_extracted.saturating_add(entry.size()) > MAX_TOTAL_EXTRACT_BYTES {
                return Err("Total isi ZIP melebihi batas 1 GiB.".into());
            }
            (&mut entry)
                .take(MAX_EXTRACT_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("Gagal mengekstrak {rel_norm}: {e}"))?;
            if buf.len() as u64 > MAX_EXTRACT_BYTES {
                return Err(format!(
                    "Entri ZIP {rel_norm} terlalu besar untuk diekstrak."
                ));
            }
            // A preset extracted from an archive must be readable JSON, the
            // same rule `--verify-backup` applies. A corrupt file would
            // otherwise land in presets/ and only fail when the user opens it.
            if rel_norm.starts_with("presets/") {
                let text = String::from_utf8_lossy(&buf);
                if serde_json::from_str::<PresetExportFile>(&text).is_err()
                    && serde_json::from_str::<Preset>(&text).is_err()
                {
                    return Err(format!("File preset dalam ZIP tidak valid: {rel_norm}"));
                }
            }
            total_extracted = total_extracted.saturating_add(buf.len() as u64);
            if total_extracted > MAX_TOTAL_EXTRACT_BYTES {
                return Err("Total isi ZIP melebihi batas 1 GiB.".into());
            }
            if out_path.is_symlink() {
                return Err(format!(
                    "Target {} adalah symlink; import dibatalkan.",
                    out_path.display()
                ));
            }
            if dry_run {
                // Count an APK as restored only when extracting it would
                // actually change the file on disk: re-importing an archive
                // whose backups are already byte-identical previews as no change.
                let identical_existing = fs::metadata(&out_path)
                    .map(|m| m.is_file() && m.len() == buf.len() as u64)
                    .unwrap_or(false)
                    && fs::read(&out_path).map(|cur| cur == buf).unwrap_or(false);
                if rel_norm.ends_with(".apk") && !identical_existing {
                    apk_files_restored += 1;
                }
                if rel_norm.starts_with("media_backups/") && !identical_existing {
                    media_files_restored += 1;
                }
                continue;
            }
            let existed = out_path.exists();
            let tmp_path = out_path.with_extension("part");
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts
                .open(&tmp_path)
                .map_err(|e| format!("Gagal menulis {}: {e}", tmp_path.display()))?;
            if let Err(e) = f.write_all(&buf).and_then(|_| f.flush()).and_then(|_| {
                fs::rename(&tmp_path, &out_path).map_err(|e| std::io::Error::other(e.to_string()))
            }) {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("Gagal menulis {}: {e}", out_path.display()));
            }
            if !existed {
                created_files.push(out_path.clone());
            }
            if rel_norm.ends_with(".apk") {
                apk_files_restored += 1;
            }
            if rel_norm.starts_with("media_backups/") {
                media_files_restored += 1;
            }
        } else {
            // An entry outside every folder Slimdroid writes is exactly what
            // `--verify-backup` reports as "unexpected entry". The importer used
            // to skip such entries silently, so an archive the verifier called
            // dirty still imported cleanly. Fail closed instead: a backup
            // shipped by Slimdroid contains only the roots it exports.
            return Err(format!("Entri ZIP {rel_norm} tidak dikenal dalam backup."));
        }
    }

    if !saw_history {
        return Err(
            "history.json tidak ada di dalam ZIP; arsip bukan backup Slimdroid yang lengkap."
                .into(),
        );
    }
    Ok(BackupImportSummary {
        devices_merged,
        presets_added,
        apk_files_restored,
        media_files_restored,
        protected_packages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AdbConnectionState, CompatibilityStatus, OsFlavor};

    fn sample_device() -> DeviceInfo {
        DeviceInfo {
            serial: "597DYL7X5DYDTGNZ".into(),
            connection_state: AdbConnectionState::Device,
            manufacturer: "Xiaomi".into(),
            brand: "Xiaomi".into(),
            model: "2306EPN60G".into(),
            device_codename: "aristotle".into(),
            product_name: "aristotle_id".into(),
            android_version: "16".into(),
            sdk_int: 36,
            build_incremental: "OS3.0.301.0.WMFIDXM".into(),
            os_flavor: OsFlavor::HyperOS,
            os_display: "HyperOS (OS3.0.301.0.WMFIDXM)".into(),
            bootloader_state: "green".into(),
            users: vec![],
            storage: None,
            mdm_detected: false,
            can_restore_existing: true,
            compatibility: CompatibilityStatus::Supported,
            checks: vec![],
        }
    }

    #[test]
    fn device_checks_markdown_collapses_newlines_in_device_text() {
        let mut dev = sample_device();
        dev.model = "Model\n# Injected Heading".into();
        dev.bootloader_state = "green\nsecond line".into();
        dev.checks = vec![crate::models::CheckItem {
            title: "USB\nDebugging".into(),
            level: crate::models::CheckLevel::Warn,
            detail: "first\nsecond".into(),
            fix_hint: Some("tip\nmore".into()),
        }];
        let md = export_device_checks_markdown(&dev);
        assert!(md.contains("# Slimdroid Device Check — Xiaomi Model # Injected Heading\n"));
        assert!(md.contains("- **Bootloader:** green second line\n"));
        assert!(md.contains("### [WARN] USB Debugging\n"));
        assert!(md.contains("first second\n"));
        assert!(md.contains("**Tip:** tip more\n"));
    }

    #[test]
    fn device_checks_markdown_lists_identity_verdict_and_every_check() {
        let mut dev = sample_device();
        dev.checks = vec![
            crate::models::CheckItem {
                title: "USB Debugging".into(),
                level: crate::models::CheckLevel::Pass,
                detail: "Aktif".into(),
                fix_hint: None,
            },
            crate::models::CheckItem {
                title: "Kebijakan MDM".into(),
                level: crate::models::CheckLevel::Warn,
                detail: "Device Owner terdeteksi".into(),
                fix_hint: Some("Uninstall bisa ditolak".into()),
            },
        ];
        let md = export_device_checks_markdown(&dev);
        assert!(md.starts_with("# Slimdroid Device Check — Xiaomi 2306EPN60G\n"));
        assert!(md.contains("`597DYL7X5DYDTGNZ`"));
        assert!(md.contains("Android:** 16 (API 36)"));
        assert!(md.contains("SUPPORTED — Ready for Full Debloat"));
        assert!(md.contains("## Checklist (1/2 PASS)"));
        assert!(md.contains("### [PASS] USB Debugging"));
        assert!(md.contains("### [WARN] Kebijakan MDM"));
        assert!(md.contains("**Tip:** Uninstall bisa ditolak"));
        assert!(!md.contains("None"));
    }

    #[test]
    fn records_debloat_with_apk_backup_and_tracks_restore() {
        let mut store = HistoryStore::default();
        let dev = sample_device();

        record_session(
            &mut store,
            &dev,
            Some("Anti-Game".into()),
            false,
            vec![
                ActionResultRecord {
                    package_name: "com.xiaomi.glgm".into(),
                    label: "Xiaomi Game Center".into(),
                    action: DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "Success".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 18_500_000,
                },
                ActionResultRecord {
                    package_name: "com.nebula.mahjongtile".into(),
                    label: "Mahjong Tile".into(),
                    action: DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "Success".into(),
                    is_system: false,
                    restored: false,
                    backup_apk_dir: Some("/tmp/backup/mahjong".into()),
                    size_bytes: 95_000_000,
                },
            ],
        );

        assert_eq!(
            store.devices[&dev.serial].active_debloated_packages().len(),
            2
        );

        record_session(
            &mut store,
            &dev,
            Some("Restore".into()),
            false,
            vec![ActionResultRecord {
                package_name: "com.nebula.mahjongtile".into(),
                label: "Mahjong Tile".into(),
                action: DebloatAction::RestoreExisting,
                success: true,
                raw_output: "Success".into(),
                is_system: false,
                restored: true,
                backup_apk_dir: Some("/tmp/backup/mahjong".into()),
                size_bytes: 95_000_000,
            }],
        );

        let remaining = store.devices[&dev.serial].active_debloated_packages();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].package_name, "com.xiaomi.glgm");
    }

    #[test]
    fn full_backup_zip_round_trip_merges_history_presets_and_apks() {
        let src_dir = std::env::temp_dir().join("slimdroid_test_zip_src");
        let dst_dir = std::env::temp_dir().join("slimdroid_test_zip_dst");
        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
        fs::create_dir_all(src_dir.join("apk_backups/SER123/com.demo.game")).unwrap();
        fs::write(
            src_dir.join("apk_backups/SER123/com.demo.game/base.apk"),
            b"fake-apk-bytes",
        )
        .unwrap();

        let mut store = HistoryStore::default();
        let dev = sample_device();
        record_session(
            &mut store,
            &dev,
            Some("Clean".into()),
            false,
            vec![ActionResultRecord {
                package_name: "com.xiaomi.glgm".into(),
                label: "Game Center".into(),
                action: DebloatAction::UninstallUser0,
                success: true,
                raw_output: "Success".into(),
                is_system: true,
                restored: false,
                backup_apk_dir: None,
                size_bytes: 12_000_000,
            }],
        );
        save_custom_preset(
            &mut store,
            "My Clean".into(),
            vec!["com.xiaomi.glgm".into(), "com.miui.securitycenter".into()],
        );
        save_history_to(&store, &src_dir.join("history.json")).unwrap();
        // settings.json is exported too; import must recover the protection
        // list so the safety guard survives moving to a new computer.
        let settings = AppSettings {
            protected_packages: vec![
                "com.example.bank".into(),
                "com.example.bank".into(),
                "bad; rm -rf".into(),
            ],
            ..AppSettings::default()
        };
        fs::write(
            src_dir.join("settings.json"),
            serde_json::to_string_pretty(&settings).unwrap(),
        )
        .unwrap();

        let zip_file = src_dir.join("backup.zip");
        export_full_backup_zip_from(&src_dir, &zip_file).unwrap();
        assert!(zip_file.is_file());

        let mut target_store = HistoryStore::default();
        let summary = import_full_backup_zip_into(&zip_file, &dst_dir, &mut target_store).unwrap();
        assert_eq!(summary.devices_merged, 1);
        assert_eq!(summary.presets_added, 1);
        assert_eq!(summary.apk_files_restored, 1);
        assert_eq!(
            summary.protected_packages,
            vec!["com.example.bank".to_string()]
        );
        // Bootloop-critical package stripped during import!
        assert_eq!(
            target_store.custom_presets[0].packages,
            vec!["com.xiaomi.glgm".to_string()]
        );
        assert!(
            dst_dir
                .join("apk_backups/SER123/com.demo.game/base.apk")
                .is_file()
        );

        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn remove_device_drops_only_the_named_profile() {
        let mut store = HistoryStore::default();
        let dev = sample_device();
        record_session(&mut store, &dev, Some("Clean".into()), false, vec![]);
        let mut other = sample_device();
        other.serial = "OTHER-SERIAL".into();
        record_session(&mut store, &other, Some("Clean".into()), false, vec![]);
        assert!(store.devices.contains_key(&dev.serial));
        assert!(store.devices.contains_key(&other.serial));

        assert!(!remove_device_from_history(&mut store, "missing"));
        assert!(remove_device_from_history(&mut store, &dev.serial));
        assert!(!store.devices.contains_key(&dev.serial));
        assert!(store.devices.contains_key(&other.serial));
    }

    #[test]
    fn backup_import_drops_records_with_invalid_package_names() {
        let dir = std::env::temp_dir().join("slimdroid_test_import_invalid_pkg");
        let _ = fs::remove_dir_all(&dir);
        let base = dir.join("base");
        fs::create_dir_all(&base).unwrap();
        let zip_file = dir.join("evil-pkg.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut store = HistoryStore::default();
            let dev = sample_device();
            let mut rec = ActionResultRecord {
                package_name: "com.a; touch /tmp/x".into(),
                label: "Evil".into(),
                action: DebloatAction::Disable,
                success: true,
                raw_output: "ok".into(),
                is_system: true,
                restored: false,
                backup_apk_dir: None,
                size_bytes: 1,
            };
            let mut good = rec.clone();
            good.package_name = "com.good.app".into();
            rec.label = "Evil".into();
            record_session(&mut store, &dev, None, false, vec![rec, good]);
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            zw.finish().unwrap();
        }
        let mut target = HistoryStore::default();
        let summary = import_full_backup_zip_into(&zip_file, &base, &mut target).unwrap();
        assert_eq!(summary.devices_merged, 1);
        let imported = target.devices.values().next().unwrap();
        let names: Vec<&str> = imported
            .sessions
            .iter()
            .flat_map(|s| s.results.iter())
            .map(|r| r.package_name.as_str())
            .collect();
        assert_eq!(names, vec!["com.good.app"]);
        let verify = verify_full_backup_zip(&zip_file);
        assert!(
            verify
                .issues
                .iter()
                .any(|i| i.contains("invalid package name")),
            "issues: {:?}",
            verify.issues
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn imported_backup_apk_dirs_are_rebased_to_the_local_root() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_rebase");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("backup.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            // A history.json written on another computer: absolute path with a
            // different user name and drive letter.
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(
                &mut store,
                &dev,
                Some("Clean".into()),
                false,
                vec![ActionResultRecord {
                    package_name: "com.demo.game".into(),
                    label: "Demo Game".into(),
                    action: DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "Success".into(),
                    is_system: false,
                    restored: false,
                    backup_apk_dir: Some("C:\\Users\\Other\\AppData\\Roaming\\Slimdroid\\apk_backups\\597DYL7X5DYDTGNZ\\com.demo.game".into()),
                    size_bytes: 1,
                }],
            );
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            zw.start_file("apk_backups/597DYL7X5DYDTGNZ/com.demo.game/base.apk", opts)
                .unwrap();
            zw.write_all(b"fake-apk").unwrap();
            zw.finish().unwrap();
        }
        let dst = dir.join("local_data");
        fs::create_dir_all(&dst).unwrap();
        let mut target = HistoryStore::default();
        import_full_backup_zip_into(&zip_file, &dst, &mut target).unwrap();
        let rec = &target.devices[&dev_serial()].sessions[0].results[0];
        let bdir = rec.backup_apk_dir.as_ref().expect("backup dir kept");
        let expected = dst
            .join("apk_backups")
            .join("597DYL7X5DYDTGNZ")
            .join("com.demo.game");
        assert_eq!(Path::new(bdir), expected.as_path(), "dir was {bdir}");
        assert!(expected.join("base.apk").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_import_reports_changes_without_writing_anything() {
        let dir = std::env::temp_dir().join("slimdroid_test_preview_import");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("backup.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(
                &mut store,
                &dev,
                Some("FromZip".into()),
                false,
                vec![ActionResultRecord {
                    package_name: "com.demo.game".into(),
                    label: "Demo Game".into(),
                    action: DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "Success".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 1,
                }],
            );
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            let settings = AppSettings {
                protected_packages: vec!["com.example.bank".into()],
                ..AppSettings::default()
            };
            zw.start_file("settings.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&settings).unwrap().as_bytes())
                .unwrap();
            zw.start_file("apk_backups/SER123/com.demo.game/base.apk", opts)
                .unwrap();
            zw.write_all(b"fake-apk").unwrap();
            zw.finish().unwrap();
        }
        let live = HistoryStore::default();
        let settings = AppSettings::default();
        let preview = preview_import_backup_zip_into(&zip_file, &dir, &live, &settings).unwrap();
        assert_eq!(preview.devices_new, vec![dev_serial()]);
        assert!(preview.devices_updated.is_empty());
        assert_eq!(preview.sessions_added, 1);
        assert_eq!(preview.apk_files_restored, 1);
        assert_eq!(preview.protected_packages_new, vec!["com.example.bank"]);
        assert!(preview.would_change);
        // Nothing was written: no backup folder, and the live store is untouched.
        assert!(!dir.join("apk_backups").exists());
        assert!(live.devices.is_empty());
        let text = format_import_preview(&preview);
        assert!(text.contains("new_device: 597DYL7X5DYDTGNZ"));
        assert!(text.contains("new_protected: com.example.bank"));
        let json: serde_json::Value = serde_json::from_str(&import_preview_json(&preview)).unwrap();
        assert_eq!(json["status"], "ok");
        assert_eq!(json["would_change"], true);

        // A second preview against a store that already has the device, session
        // and protection (and an archive without APK entries) reports no change.
        // The zip and the live store share the exact session id and timestamps,
        // so only a real merge difference would make the preview report work.
        let zip_no_apk = dir.join("history_only.zip");
        let mut history_stored = HistoryStore::default();
        let dev = sample_device();
        record_session(
            &mut history_stored,
            &dev,
            Some("FromZip".into()),
            false,
            vec![],
        );
        let history_json = serde_json::to_string(&history_stored).unwrap();
        {
            let file = File::create(&zip_no_apk).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(history_json.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        let existing: HistoryStore = serde_json::from_str(&history_json).unwrap();
        let settings = AppSettings {
            protected_packages: vec!["com.example.bank".into()],
            ..AppSettings::default()
        };
        let unchanged =
            preview_import_backup_zip_into(&zip_no_apk, &dir, &existing, &settings).unwrap();
        assert!(!unchanged.would_change);
        assert!(unchanged.devices_new.is_empty());
        assert!(unchanged.devices_updated.is_empty());
        assert_eq!(unchanged.sessions_added, 0);

        // Once the archive has been imported for real, a second preview must
        // report no change even though the ZIP still carries an APK entry: the
        // extracted bytes are already identical on disk.
        let after_dir = dir.join("after_import");
        fs::create_dir_all(&after_dir).unwrap();
        let mut after_store = HistoryStore::default();
        import_full_backup_zip_into(&zip_file, &after_dir, &mut after_store).unwrap();
        let settings = AppSettings {
            protected_packages: vec!["com.example.bank".into()],
            ..AppSettings::default()
        };
        let after =
            preview_import_backup_zip_into(&zip_file, &after_dir, &after_store, &settings).unwrap();
        assert_eq!(after.apk_files_restored, 0);
        assert!(!after.would_change, "preview after import: {after:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    fn dev_serial() -> String {
        sample_device().serial
    }

    #[test]
    fn rebloated_packages_reports_only_packages_active_again() {
        let mut dev = DeviceHistory {
            serial: "SER1".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![
                    crate::models::ActionResultRecord {
                        package_name: "com.back.again".into(),
                        label: "Again".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.still.gone".into(),
                        label: "Gone".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.still.disabled".into(),
                        label: "Disabled".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.already.restored".into(),
                        label: "Restored".into(),
                        action: crate::models::DebloatAction::Enable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: true,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                ],
            }],
        };
        let pkg = |name: &str, installed: bool, disabled: bool| crate::models::PackageEntry {
            package_name: name.into(),
            apk_path: "/x".into(),
            apk_size_bytes: 100,
            is_system: false,
            is_installed_u0: installed,
            is_disabled: disabled,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: false,
            known_meta: None,
            auto_flag_reason: None,
        };
        let live = vec![
            pkg("com.back.again", true, false),
            pkg("com.still.disabled", true, true),
            pkg("com.already.restored", true, false),
        ];
        assert_eq!(rebloated_packages(&dev, &live), vec!["com.back.again"]);
        assert!(rebloated_packages(&dev, &[]).is_empty());

        // A dry-run session must never count as a real debloat.
        dev.sessions[0].dry_run = true;
        assert!(rebloated_packages(&dev, &live).is_empty());
    }

    #[test]
    fn doctor_reports_a_corrupt_settings_copy() {
        let dir = std::env::temp_dir().join("slimdroid_test_doctor_corrupt_settings");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json.corrupt"), b"{not json").unwrap();
        let report = data_health_report_in(&dir, &HistoryStore::default(), &AppSettings::default());
        assert!(!report.ok());
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.contains("settings.json.corrupt")),
            "issues: {:?}",
            report.issues
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_accepts_a_foreign_backup_path_when_the_local_folder_exists() {
        let dir = std::env::temp_dir().join("slimdroid_test_doctor_foreign");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("apk_backups/SER1/com.a.app")).unwrap();
        fs::write(dir.join("apk_backups/SER1/com.a.app/base.apk"), b"x").unwrap();

        let mut store = HistoryStore::default();
        let dev = DeviceHistory {
            serial: "SER1".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![crate::models::ActionResultRecord {
                    package_name: "com.a.app".into(),
                    label: "A".into(),
                    action: crate::models::DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "ok".into(),
                    is_system: false,
                    restored: false,
                    // Path from another computer, but the folder exists here.
                    backup_apk_dir: Some(
                        "C:\\Users\\Other\\AppData\\Roaming\\Slimdroid\\apk_backups\\SER1\\com.a.app"
                            .into(),
                    ),
                    size_bytes: 1,
                }],
            }],
        };
        store.devices.insert("SER1".into(), dev);
        let report = data_health_report_in(&dir, &store, &AppSettings::default());
        assert_eq!(
            report.missing_apk_backups, 0,
            "local folder exists, so restore works"
        );
        assert!(report.ok(), "issues: {:?}", report.issues);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_health_report_flags_orphans_missing_backups_and_bad_names() {
        let dir = std::env::temp_dir().join("slimdroid_test_doctor");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("apk_backups/SER1/com.a.app")).unwrap();
        fs::write(dir.join("apk_backups/SER1/com.a.app/base.apk"), b"x").unwrap();
        fs::create_dir_all(dir.join("apk_backups/SER1/com.orphan.app")).unwrap();
        fs::write(dir.join("apk_backups/SER1/com.orphan.app/base.apk"), b"x").unwrap();

        let mut store = HistoryStore::default();
        let dev = DeviceHistory {
            serial: "SER1".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 2,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![
                    crate::models::ActionResultRecord {
                        package_name: "com.a.app".into(),
                        label: "A".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: Some(
                            dir.join("apk_backups/SER1/com.a.app").display().to_string(),
                        ),
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.gone.app".into(),
                        label: "G".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: Some(
                            dir.join("apk_backups/SER1/com.gone.app")
                                .display()
                                .to_string(),
                        ),
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "not a package!".into(),
                        label: "Bad".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                ],
            }],
        };
        store.devices.insert("SER1".into(), dev);
        let report = data_health_report_in(&dir, &store, &AppSettings::default());
        assert_eq!(report.devices, 1);
        assert_eq!(report.sessions, 1);
        assert_eq!(report.apk_backups, 2);
        assert_eq!(report.orphan_apk_backups, 1, "com.orphan.app has no record");
        assert_eq!(report.missing_apk_backups, 1, "com.gone.app folder is gone");
        assert_eq!(report.invalid_package_records, 1);
        assert!(!report.ok());
        let text = format_data_health_report(&report);
        assert!(text.contains("orphan_apk_backups: 1\n"));
        assert!(text.contains("missing_apk_backups: 1\n"));
        assert!(text.contains("invalid_package_records: 1\n"));
        assert!(text.contains("status: issues\n"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_and_verify_json_include_status_and_facts() {
        let health = DataHealthReport {
            devices: 2,
            sessions: 5,
            apk_backups: 3,
            ..Default::default()
        };
        let json: serde_json::Value =
            serde_json::from_str(&data_health_report_json(&health)).unwrap();
        assert_eq!(json["devices"], 2);
        assert_eq!(json["sessions"], 5);
        assert_eq!(json["apk_backups"], 3);
        assert_eq!(json["status"], "ok");

        let mut health = health;
        health.issues.push("history.json.corrupt exists".into());
        let json: serde_json::Value =
            serde_json::from_str(&data_health_report_json(&health)).unwrap();
        assert_eq!(json["status"], "issues");
        assert_eq!(json["issues"][0], "history.json.corrupt exists");

        let verify = BackupVerifyReport {
            devices: 1,
            issues: vec!["history.json missing".into()],
            ..Default::default()
        };
        let json: serde_json::Value =
            serde_json::from_str(&backup_verify_report_json(&verify)).unwrap();
        assert_eq!(json["devices"], 1);
        assert_eq!(json["status"], "issues");
        assert_eq!(json["issues"][0], "history.json missing");
    }

    #[test]
    fn failed_import_rolls_back_in_memory_store_and_partial_files() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_rollback");
        let _ = fs::remove_dir_all(&dir);
        let base = dir.join("base");
        fs::create_dir_all(&base).unwrap();
        let zip_file = dir.join("partial.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            // Valid history + a new APK, then an entry that must abort the import.
            zw.start_file("history.json", opts).unwrap();
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(&mut store, &dev, Some("FromZip".into()), false, vec![]);
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            zw.start_file("apk_backups/SER123/com.demo.app/base.apk", opts)
                .unwrap();
            zw.write_all(b"fake-apk").unwrap();
            zw.start_file("presets/run.exe", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.finish().unwrap();
        }
        let mut target = HistoryStore::default();
        assert!(import_full_backup_zip_into(&zip_file, &base, &mut target).is_err());
        assert!(target.devices.is_empty(), "in-memory store must roll back");
        assert!(
            !base
                .join("apk_backups/SER123/com.demo.app/base.apk")
                .exists()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_bounds_count_files_and_bytes_before_archiving() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_export_limit");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.json");
        fs::write(&f, b"{}").unwrap();

        let mut files = MAX_EXPORT_FILES;
        let mut bytes = 0u64;
        assert!(count_export_file(&f, &mut files, &mut bytes).is_err());

        let mut files = 0usize;
        let mut bytes = MAX_EXPORT_TOTAL_BYTES;
        assert!(count_export_file(&f, &mut files, &mut bytes).is_err());

        let mut files = 0usize;
        let mut bytes = 0u64;
        assert!(count_export_file(&f, &mut files, &mut bytes).is_ok());
        assert_eq!(files, 1);
        assert_eq!(bytes, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_backup_counts_entries_and_reports_unsafe_ones_without_writing() {
        let dir = std::env::temp_dir().join("slimdroid_test_verify_zip");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.zip");
        {
            let file = File::create(&good).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(&mut store, &dev, Some("FromZip".into()), false, vec![]);
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            zw.start_file("apk_backups/SER123/com.demo.app/base.apk", opts)
                .unwrap();
            zw.write_all(b"fake-apk").unwrap();
            zw.finish().unwrap();
        }
        let report = verify_full_backup_zip(&good);
        assert_eq!(report.devices, 1);
        assert_eq!(report.sessions, 1);
        assert_eq!(report.apk_files, 1);
        assert!(report.has_history_json);
        assert!(
            report.issues.is_empty(),
            "unexpected issues: {:?}",
            report.issues
        );
        let text = format_backup_verify_report(&report);
        assert!(text.contains("status: ok\n"));
        assert!(text.contains("apk_files: 1\n"));

        // A hostile archive must be reported, not silently accepted.
        let bad = dir.join("bad.zip");
        {
            let file = File::create(&bad).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("presets/run.exe", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        let report = verify_full_backup_zip(&bad);
        assert!(!report.issues.is_empty());
        assert!(report.issues.iter().any(|i| i.contains("presets/run.exe")));
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.contains("history.json missing"))
        );
        assert!(format_backup_verify_report(&report).contains("status: issues"));
        // Verification must not create anything.
        assert!(!dir.join("presets").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_refuses_entries_outside_the_exported_roots() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_unexpected");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("extra.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(&mut store, &dev, Some("Clean".into()), false, vec![]);
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            // A file Slimdroid never writes: the verifier calls it "unexpected
            // entry" and the importer must refuse it too, not import cleanly.
            zw.start_file("notes.txt", opts).unwrap();
            zw.write_all(b"hello").unwrap();
            zw.finish().unwrap();
        }
        let report = verify_full_backup_zip(&zip_file);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.contains("unexpected entry: notes.txt")),
            "issues: {:?}",
            report.issues
        );
        let mut store = HistoryStore::default();
        let err = import_full_backup_zip_into(&zip_file, &dir, &mut store).unwrap_err();
        assert!(err.contains("notes.txt"), "err: {err}");
        assert!(store.devices.is_empty(), "store must roll back");
        assert!(!dir.join("notes.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_and_import_refuse_a_corrupt_preset_file() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_bad_preset");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("bad_preset.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let mut store = HistoryStore::default();
            let dev = sample_device();
            record_session(&mut store, &dev, Some("Clean".into()), false, vec![]);
            zw.start_file("history.json", opts).unwrap();
            zw.write_all(serde_json::to_string(&store).unwrap().as_bytes())
                .unwrap();
            // Not JSON at all: the verifier must call it out and the importer
            // must refuse to extract it into presets/.
            zw.start_file("presets/slimdroid_preset_broken.json", opts)
                .unwrap();
            zw.write_all(b"not json").unwrap();
            zw.finish().unwrap();
        }
        let report = verify_full_backup_zip(&zip_file);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i
                    .contains("preset file is not valid: presets/slimdroid_preset_broken.json")),
            "issues: {:?}",
            report.issues
        );
        let mut store = HistoryStore::default();
        let err = import_full_backup_zip_into(&zip_file, &dir, &mut store).unwrap_err();
        assert!(
            err.contains("presets/slimdroid_preset_broken.json"),
            "err: {err}"
        );
        assert!(!dir.join("presets/slimdroid_preset_broken.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_import_rejects_unexpected_file_types_inside_known_folders() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_bad_ext");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("evil.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("presets/run.exe", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        let mut store = HistoryStore::default();
        assert!(import_full_backup_zip_into(&zip_file, &dir, &mut store).is_err());
        assert!(!dir.join("presets/run.exe").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_history_is_backed_up_and_sessions_are_bounded() {
        let dir = std::env::temp_dir().join("slimdroid_test_history_bounds");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let hist = dir.join("history.json");
        fs::write(&hist, b"{ not valid json").unwrap();
        let loaded = load_history_from(&hist);
        assert!(loaded.devices.is_empty());
        assert!(dir.join("history.json.corrupt").is_file());

        let mut store = HistoryStore::default();
        let dev = sample_device();
        for i in 0..505 {
            record_session(&mut store, &dev, Some(format!("Run {i}")), false, vec![]);
        }
        assert_eq!(store.devices[&dev.serial].sessions.len(), 500);
        assert_eq!(
            store.devices[&dev.serial]
                .sessions
                .last()
                .unwrap()
                .preset_name
                .as_deref(),
            Some("Run 504")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_custom_preset_reports_the_cap_instead_of_silently_dropping() {
        let mut store = HistoryStore::default();
        for i in 0..MAX_CUSTOM_PRESETS {
            assert!(save_custom_preset(
                &mut store,
                format!("Preset {i}"),
                vec!["com.demo.app".into()]
            ));
        }
        assert_eq!(store.custom_presets.len(), MAX_CUSTOM_PRESETS);
        assert!(
            !save_custom_preset(
                &mut store,
                "One Too Many".into(),
                vec!["com.demo.app".into()]
            ),
            "the caller must learn that nothing was saved"
        );
        assert_eq!(store.custom_presets.len(), MAX_CUSTOM_PRESETS);
    }

    #[test]
    fn saving_two_presets_with_the_same_name_keeps_distinct_ids() {
        let mut store = HistoryStore::default();
        save_custom_preset(&mut store, "My Preset".into(), vec!["com.demo.app".into()]);
        save_custom_preset(&mut store, "My Preset".into(), vec!["com.demo.app".into()]);
        assert_eq!(store.custom_presets.len(), 2);
        assert_ne!(
            store.custom_presets[0].id, store.custom_presets[1].id,
            "ids: {} vs {}",
            store.custom_presets[0].id, store.custom_presets[1].id
        );
    }

    #[test]
    fn save_custom_preset_drops_invalid_packages_and_blank_names() {
        let mut store = HistoryStore::default();
        assert!(!save_custom_preset(
            &mut store,
            "   ".into(),
            vec!["com.demo.app".into()]
        ));
        assert!(store.custom_presets.is_empty());
        assert!(save_custom_preset(
            &mut store,
            "My Preset".into(),
            vec![
                "com.demo.app".into(),
                "com.demo.app".into(),
                "com.demo.app; reboot".into(),
            ],
        ));
        assert_eq!(store.custom_presets.len(), 1);
        assert_eq!(
            store.custom_presets[0].packages,
            vec!["com.demo.app".to_string()]
        );
    }

    #[test]
    fn duplicate_preset_sanitizes_packages_and_gets_unique_id() {
        let mut store = HistoryStore::default();
        let source = Preset {
            id: "builtin_xiaomi".into(),
            name: "Xiaomi Clean".into(),
            subtitle: "sub".into(),
            description: "desc".into(),
            target_brands: vec!["xiaomi".into()],
            packages: vec![
                "com.demo.app".into(),
                "com.demo.app".into(),
                "com.xiaomi.glgm".into(),
                "bad; reboot".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        };
        let id1 = duplicate_preset_as_custom(&mut store, &source).expect("first copy");
        let id2 = duplicate_preset_as_custom(&mut store, &source).expect("second copy");
        assert_ne!(id1, id2, "duplicate ids would collide in egui id_salt");
        assert_eq!(store.custom_presets.len(), 2);
        let copy = &store.custom_presets[0];
        assert_eq!(copy.name, "Xiaomi Clean (Copy)");
        assert!(copy.is_custom);
        assert!(!copy.include_auto_detected_games);
        assert_eq!(
            copy.packages,
            vec!["com.demo.app".to_string(), "com.xiaomi.glgm".to_string()]
        );
        assert!(!copy.packages.iter().any(|p| p.contains(';')));
    }

    #[test]
    fn restore_script_neutralises_shell_metacharacters_from_untrusted_history() {
        assert_eq!(shell_safe_serial("SER123"), "SER123");
        assert_eq!(shell_safe_serial("192.168.1.5:5555"), "192.168.1.5:5555");
        assert_eq!(shell_safe_serial("x $(rm -rf ~) `id`"), "xrm-rfid");
        assert_eq!(shell_safe_serial("$$$"), "ANDROID_SERIAL");
        assert_eq!(shell_safe_comment("line1\nrm -rf /"), "line1 rm -rf /");

        let device = DeviceHistory {
            serial: "SER $(whoami)".into(),
            brand: "X".into(),
            model: "Y\nrm -rf /".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![crate::models::ActionResultRecord {
                    package_name: "com.a".into(),
                    label: "evil\nreboot".into(),
                    action: crate::models::DebloatAction::Disable,
                    success: true,
                    raw_output: "ok".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 1,
                }],
            }],
        };
        let script = export_restore_script(&device);
        assert!(script.contains("SERIAL=\"${1:-SERwhoami}\""));
        assert!(!script.lines().any(|l| l.trim() == "reboot"));
        // Control characters collapse into the comment; no executed line carries
        // the injected text.
        assert!(
            !script
                .lines()
                .any(|l| !l.trim_start().starts_with('#') && l.contains("rm -rf")),
            "injected text escaped a comment: {script}"
        );
    }

    #[test]
    fn resolve_record_backup_dir_prefers_the_local_folder() {
        // A simulated hand-copied history: the stored path belongs to another
        // computer, while this computer has apk_backups/<serial>/<package>.
        let root = apk_backups_dir();
        let local = root.join("SER_TEST").join("com.demo.app");
        let _ = fs::remove_dir_all(root.join("SER_TEST"));
        fs::create_dir_all(&local).unwrap();
        let rec = ActionResultRecord {
            package_name: "com.demo.app".into(),
            label: "Demo".into(),
            action: DebloatAction::UninstallUser0,
            success: true,
            raw_output: "ok".into(),
            is_system: false,
            restored: false,
            backup_apk_dir: Some("C:\\Users\\Other\\apk_backups\\SER_TEST\\com.demo.app".into()),
            size_bytes: 1,
        };
        let got = resolve_record_backup_dir(
            "SER_TEST",
            &rec,
            "C:\\Users\\Other\\apk_backups\\SER_TEST\\com.demo.app",
        );
        assert_eq!(got, local);
        // Without a local folder the stored path is kept as-is.
        let mut rec_gone = rec.clone();
        rec_gone.package_name = "com.none.app".into();
        let gone = resolve_record_backup_dir("SER_TEST", &rec_gone, "/nowhere/X/com.none.app");
        assert_eq!(gone, PathBuf::from("/nowhere/X/com.none.app"));
        let _ = fs::remove_dir_all(root.join("SER_TEST"));
    }

    #[test]
    fn restore_command_lines_are_plain_adb_and_sorted() {
        let device = DeviceHistory {
            serial: "SER123".into(),
            brand: "Xiaomi".into(),
            model: "Redmi".into(),
            device_codename: "c".into(),
            os_display: "HyperOS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 2,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![
                    crate::models::ActionResultRecord {
                        package_name: "com.z.sys".into(),
                        label: "Z".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.a.dis".into(),
                        label: "A".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.m.third".into(),
                        label: "M".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: Some("/b/SER123/com.m.third/".into()),
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.z.nobackup".into(),
                        label: "NoBackup".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                ],
            }],
        };
        let lines = restore_command_lines(&device);
        assert_eq!(
            lines,
            vec![
                "adb -s SER123 shell pm enable --user 0 com.a.dis",
                "adb -s SER123 install-multiple -r '/b/SER123/com.m.third'/*.apk",
                "# com.z.nobackup: no APK backup on this machine — reinstall it manually",
                "adb -s SER123 shell cmd package install-existing com.z.sys",
            ]
        );
        assert!(restore_commands_text(&device).lines().count() == 4);
    }

    #[test]
    fn restore_script_omits_serial_flag_when_serial_is_unusable() {
        assert_eq!(shell_safe_serial_or_empty("$$$"), "");
        assert_eq!(shell_safe_serial_or_empty("A-B.1:2"), "A-B.1:2");

        let device = DeviceHistory {
            serial: "$$$".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![crate::models::ActionResultRecord {
                    package_name: "com.a".into(),
                    label: "A".into(),
                    action: crate::models::DebloatAction::Disable,
                    success: true,
                    raw_output: "ok".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 1,
                }],
            }],
        };
        let script = export_restore_script(&device);
        assert!(script.contains("SERIAL=\"${1:-}\""));
        assert!(!script.contains("ANDROID_SERIAL"));
        assert!(
            script
                .lines()
                .any(|l| l.starts_with("run_adb shell pm enable --user 0 com.a"))
        );
        // Clipboard lines drop `-s` too instead of emitting a bogus serial.
        assert_eq!(
            restore_command_lines(&device),
            vec!["adb shell pm enable --user 0 com.a".to_string()]
        );
    }

    #[test]
    fn markdown_report_escapes_table_pipes_and_newlines_from_history() {
        let mut store = HistoryStore::default();
        let dev = DeviceHistory {
            serial: "SER_MD".into(),
            brand: "Xiaomi".into(),
            model: "M".into(),
            device_codename: "codename".into(),
            os_display: "HyperOS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![],
        };
        let rec = ActionResultRecord {
            package_name: "com.demo.app".into(),
            label: "Game | Center\nsecond line".into(),
            action: DebloatAction::Disable,
            success: true,
            raw_output: "ok\ninjected".into(),
            is_system: true,
            restored: false,
            backup_apk_dir: None,
            size_bytes: 1,
        };
        let evil_session = DebloatSession {
            id: "sess_evil".into(),
            timestamp: "2026-01-01\n# heading".into(),
            preset_name: Some("P|X".into()),
            dry_run: false,
            results: vec![rec],
        };
        store.devices.insert(dev.serial.clone(), dev);
        // record_session would normalise the session; insert it directly so the
        // hostile metadata reaches the exporter.
        store
            .devices
            .get_mut("SER_MD")
            .unwrap()
            .sessions
            .push(evil_session);
        let md = export_device_markdown(&store.devices["SER_MD"]);
        assert!(md.contains("Game \\| Center second line"), "md: {md}");
        assert!(md.contains("ok injected"), "md: {md}");
        assert!(md.contains("### 2026-01-01 # heading — P|X"), "md: {md}");
        // No row may gain an extra pipe because of a hostile label.
        let row = md
            .lines()
            .find(|l| l.starts_with("| `com.demo.app`"))
            .expect("package row present");
        // 7 column separators plus the one escaped pipe inside the label.
        assert_eq!(row.matches('|').count(), 8, "row: {row}");
        assert_eq!(row.matches("\\|").count(), 1, "row: {row}");
    }

    #[test]
    fn unique_export_path_never_overwrites_an_existing_report() {
        let dir = std::env::temp_dir().join("slimdroid_test_report_names");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first = unique_export_path(&dir, "Slimdroid_AllDevices_20261229_120000", "csv");
        assert_eq!(
            first.file_name().unwrap(),
            "Slimdroid_AllDevices_20261229_120000.csv"
        );
        fs::write(&first, b"x").unwrap();
        let second = unique_export_path(&dir, "Slimdroid_AllDevices_20261229_120000", "csv");
        assert_eq!(
            second.file_name().unwrap(),
            "Slimdroid_AllDevices_20261229_120000_2.csv"
        );
        fs::write(&second, b"x").unwrap();
        let third = unique_export_path(&dir, "Slimdroid_AllDevices_20261229_120000", "csv");
        assert_eq!(
            third.file_name().unwrap(),
            "Slimdroid_AllDevices_20261229_120000_3.csv"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn next_backup_zip_path_never_overwrites_an_existing_archive() {
        let dir = std::env::temp_dir().join("slimdroid_test_backup_names");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first = next_backup_zip_path(&dir);
        fs::write(&first, b"x").unwrap();
        let second = next_backup_zip_path(&dir);
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("_2.zip"));
        fs::write(&second, b"x").unwrap();
        let third = next_backup_zip_path(&dir);
        assert!(third.to_string_lossy().ends_with("_3.zip"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_and_import_require_history_json() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_no_history");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Export: an empty data directory has nothing to back up.
        let dest = dir.join("out.zip");
        let err = export_full_backup_zip_from(&dir, &dest).unwrap_err();
        assert!(err.contains("history.json"), "err: {err}");
        assert!(!dest.exists(), "failed export must not leave an archive");

        // Import: a ZIP that only carries a preset has no history to merge.
        let zip_file = dir.join("only_preset.zip");
        {
            let file = File::create(&zip_file).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("presets/slimdroid_preset_x.json", opts)
                .unwrap();
            zw.write_all(
                br#"{"format":"slimdroid-preset-v1","app":"Slimdroid","exported_at":"","preset":{"id":"x","name":"X","subtitle":"","description":"","target_brands":[],"packages":[],"include_auto_detected_games":false,"is_custom":true}}"#,
            )
            .unwrap();
            zw.finish().unwrap();
        }
        let mut store = HistoryStore::default();
        let err = import_full_backup_zip_into(&zip_file, &dir, &mut store).unwrap_err();
        assert!(err.contains("history.json tidak ada"), "err: {err}");
        assert!(!dir.join("presets/slimdroid_preset_x.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_skips_files_the_verifier_would_reject() {
        let dir = std::env::temp_dir().join("slimdroid_test_export_stray");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("apk_backups/SER123/com.demo.app")).unwrap();
        fs::create_dir_all(dir.join("presets")).unwrap();
        fs::write(dir.join("history.json"), b"{}").unwrap();
        fs::write(dir.join("apk_backups/SER123/com.demo.app/base.apk"), b"apk").unwrap();
        fs::write(
            dir.join("apk_backups/SER123/com.demo.app/notes.txt"),
            b"txt",
        )
        .unwrap();
        fs::write(dir.join("presets/slimdroid_preset_ok.json"), b"{}").unwrap();
        fs::write(dir.join("presets/notes.txt"), b"txt").unwrap();
        let out = dir.join("out.zip");
        export_full_backup_zip_from(&dir, &out).unwrap();
        let names: Vec<String> = {
            let f = File::open(&out).unwrap();
            let mut z = ZipArchive::new(f).unwrap();
            (0..z.len())
                .map(|i| {
                    let e = z.by_index(i).unwrap();
                    e.name().map(|s| s.to_string()).unwrap_or_default()
                })
                .collect()
        };
        assert!(
            names.iter().any(|n| n.ends_with("base.apk")),
            "names: {names:?}"
        );
        assert!(
            names
                .iter()
                .any(|n| n.ends_with("slimdroid_preset_ok.json")),
            "names: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.ends_with("notes.txt")),
            "names: {names:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_with_media_archives_media_backups_only_when_requested() {
        let dir = std::env::temp_dir().join("slimdroid_test_zip_media");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("media_backups/SER123/20260101_120000/DCIM/Camera")).unwrap();
        fs::write(
            dir.join("media_backups/SER123/20260101_120000/DCIM/Camera/IMG_0001.jpg"),
            b"jpeg-bytes",
        )
        .unwrap();
        fs::write(
            dir.join("media_backups/SER123/20260101_120000/DCIM/Camera/clip.mp4"),
            b"mp4-bytes",
        )
        .unwrap();
        fs::write(
            dir.join("history.json"),
            serde_json::to_string(&HistoryStore::default()).unwrap(),
        )
        .unwrap();

        // Default archive keeps the original four-root layout: no media.
        let plain = dir.join("plain.zip");
        export_full_backup_zip_from(&dir, &plain).unwrap();
        let report = verify_full_backup_zip(&plain);
        assert_eq!(report.media_files, 0, "plain backup must not carry media");
        assert!(
            report.issues.is_empty(),
            "unexpected issues: {:?}",
            report.issues
        );

        // Opt-in archive carries media_backups/ and the importer restores it.
        let with_media = dir.join("with_media.zip");
        export_full_backup_zip_from_opts(&dir, &with_media, true).unwrap();
        let report = verify_full_backup_zip(&with_media);
        assert_eq!(report.media_files, 2, "issues: {:?}", report.issues);
        assert!(report.issues.is_empty(), "issues: {:?}", report.issues);

        let dst = dir.join("dst");
        fs::create_dir_all(&dst).unwrap();
        let mut store = HistoryStore::default();
        let summary = import_full_backup_zip_into(&with_media, &dst, &mut store).unwrap();
        assert_eq!(summary.media_files_restored, 2);
        assert!(
            dst.join("media_backups/SER123/20260101_120000/DCIM/Camera/IMG_0001.jpg")
                .is_file()
        );

        // A media entry with a disallowed extension must be refused, so a
        // crafted archive can never plant an executable under media_backups/.
        let evil = dir.join("evil_media.zip");
        {
            let file = File::create(&evil).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("media_backups/SER123/20260101_120000/x.exe", opts)
                .unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.finish().unwrap();
        }
        let report = verify_full_backup_zip(&evil);
        assert!(
            report.issues.iter().any(|i| i.contains("media_backups/"))
                && report.issues.iter().any(|i| i.contains("not allowed")),
            "issues: {:?}",
            report.issues
        );
        let mut store = HistoryStore::default();
        assert!(import_full_backup_zip_into(&evil, &dst, &mut store).is_err());
        assert!(
            !dst.join("media_backups/SER123/20260101_120000/x.exe")
                .exists()
        );

        // Preview reports media too, and a re-preview after import is no change.
        let dup = dir.join("preview_media.zip");
        export_full_backup_zip_from_opts(&dir, &dup, true).unwrap();
        let live = HistoryStore::default();
        let preview = preview_import_backup_zip_into(
            &dup,
            &dir.join("fresh"),
            &live,
            &AppSettings::default(),
        )
        .unwrap();
        assert_eq!(preview.media_files_restored, 2);
        assert!(preview.would_change);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_command_lines_pick_install_for_a_single_apk() {
        let dir = std::env::temp_dir().join("slimdroid_test_cmd_single");
        let _ = fs::remove_dir_all(&dir);
        let single = dir.join("SER1/com.single.app");
        let multi = dir.join("SER1/com.multi.app");
        fs::create_dir_all(&single).unwrap();
        fs::create_dir_all(&multi).unwrap();
        fs::write(single.join("base.apk"), b"x").unwrap();
        fs::write(multi.join("base.apk"), b"x").unwrap();
        fs::write(multi.join("split_config.apk"), b"x").unwrap();

        let rec = |pkg: &str, bdir: &std::path::Path| crate::models::ActionResultRecord {
            package_name: pkg.into(),
            label: pkg.into(),
            action: crate::models::DebloatAction::UninstallUser0,
            success: true,
            raw_output: "ok".into(),
            is_system: false,
            restored: false,
            backup_apk_dir: Some(bdir.display().to_string()),
            size_bytes: 1,
        };
        let device = DeviceHistory {
            serial: "SER1".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 2,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![rec("com.multi.app", &multi), rec("com.single.app", &single)],
            }],
        };
        let lines = restore_command_lines(&device);
        // Sorted by package id: com.multi.app comes before com.single.app.
        assert!(
            lines[0].contains("install-multiple -r ") && lines[0].contains("com.multi.app"),
            "split APK must use install-multiple: {lines:?}"
        );
        assert!(
            lines[1].starts_with("adb -s SER1 install -r ") && lines[1].contains("com.single.app"),
            "single APK must use plain install: {lines:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_script_never_executes_invalid_package_names() {
        let device = DeviceHistory {
            serial: "SER1".into(),
            brand: "X".into(),
            model: "Y".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "15".into(),
            first_seen: "t".into(),
            last_seen: "t".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s".into(),
                timestamp: "t".into(),
                preset_name: None,
                dry_run: false,
                results: vec![crate::models::ActionResultRecord {
                    package_name: "com.a; reboot".into(),
                    label: "A".into(),
                    action: crate::models::DebloatAction::Disable,
                    success: true,
                    raw_output: "ok".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 1,
                }],
            }],
        };
        let script = export_restore_script(&device);
        assert!(script.contains("# Skipped invalid package name: com.a; reboot\n"));
        assert!(
            !script
                .lines()
                .any(|l| !l.trim_start().starts_with('#') && l.contains("reboot")),
            "invalid package reached an executable line: {script}"
        );
        let lines = restore_command_lines(&device);
        assert_eq!(
            lines,
            vec!["# Skipped invalid package name: com.a; reboot".to_string()]
        );
    }

    #[test]
    fn restore_script_lists_packages_sorted_with_correct_adb_commands() {
        let device = DeviceHistory {
            serial: "SER123".into(),
            brand: "Xiaomi".into(),
            model: "Redmi".into(),
            device_codename: "c".into(),
            os_display: "HyperOS".into(),
            android_version: "15".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 3,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s1".into(),
                timestamp: "2026-01-02 10:00".into(),
                preset_name: Some("Clean".into()),
                dry_run: false,
                results: vec![
                    crate::models::ActionResultRecord {
                        package_name: "com.demo.game".into(),
                        label: "Demo Game".into(),
                        action: crate::models::DebloatAction::Disable,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.system.app".into(),
                        label: "App".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 1,
                    },
                    crate::models::ActionResultRecord {
                        package_name: "com.third.party".into(),
                        label: "3P".into(),
                        action: crate::models::DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "ok".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: Some("/home/u/backups/SER123/com.third.party".into()),
                        size_bytes: 1,
                    },
                ],
            }],
        };
        let script = export_restore_script(&device);
        assert!(script.starts_with("#!/usr/bin/env sh\n"));
        assert!(script.contains("SERIAL=\"${1:-SER123}\""));
        assert!(script.contains("run_adb shell pm enable --user 0 com.demo.game"));
        assert!(script.contains("run_adb shell cmd package install-existing com.system.app"));
        assert!(script.contains("set -- '/home/u/backups/SER123/com.third.party'/*.apk"));
        assert!(script.contains("run_adb install -r \"$1\""));
        assert!(script.contains("run_adb install-multiple -r \"$@\""));
        // The helper must pass the serial only when it is non-empty, so a
        // history entry without a usable serial still restores on the single
        // connected device instead of calling `adb -s ""`.
        assert!(script.contains("\"$ADB\" -s \"$SERIAL\" \"$@\""));
        assert!(script.contains("\"$ADB\" \"$@\""));
        // Sorted by package_name for a stable diffable script.
        let i_demo = script.find("com.demo.game").unwrap();
        let i_sys = script.find("com.system.app").unwrap();
        let i_third = script.find("com.third.party").unwrap();
        assert!(i_demo < i_sys && i_sys < i_third);
        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    }

    #[test]
    fn csv_escape_field_handles_quotes_commas_and_formulas() {
        assert_eq!(csv_escape_field("plain"), "plain");
        assert_eq!(csv_escape_field("a,b"), "\"a,b\"");
        assert_eq!(csv_escape_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert!(csv_escape_field("line1\nline2").starts_with('"'));
        assert_eq!(csv_escape_field("=SUM(A1:A2)"), "'=SUM(A1:A2)");
        assert_eq!(csv_escape_field("+cmd|' /C calc'"), "'+cmd|' /C calc'");
        assert_eq!(csv_escape_field("@import"), "'@import");
    }

    #[test]
    fn csv_export_lists_active_debloated_packages_with_stable_header() {
        let device = DeviceHistory {
            serial: "SER123".into(),
            brand: "Xiaomi".into(),
            model: "M".into(),
            device_codename: "codename".into(),
            os_display: "HyperOS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![DebloatSession {
                id: "s1".into(),
                timestamp: "2026-01-02 10:00".into(),
                preset_name: None,
                dry_run: false,
                results: vec![
                    ActionResultRecord {
                        package_name: "com.xiaomi.glgm".into(),
                        label: "Game, \"Center\"".into(),
                        action: DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "Success".into(),
                        is_system: true,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 12_000_000,
                    },
                    ActionResultRecord {
                        package_name: "com.demo.game".into(),
                        label: "=evil".into(),
                        action: DebloatAction::Disable,
                        success: true,
                        raw_output: "Success".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 0,
                    },
                    ActionResultRecord {
                        package_name: "com.demo.restored".into(),
                        label: "Restored".into(),
                        action: DebloatAction::UninstallUser0,
                        success: true,
                        raw_output: "Success".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 0,
                    },
                    ActionResultRecord {
                        package_name: "com.demo.restored".into(),
                        label: "Restored".into(),
                        action: DebloatAction::Enable,
                        success: true,
                        raw_output: "Success".into(),
                        is_system: false,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: 0,
                    },
                ],
            }],
        };
        let csv = export_device_csv(&device);
        let mut lines = csv.lines();
        assert_eq!(
            lines.next(),
            Some("package_name,label,action,size_bytes,size_human,kind,restore_method")
        );
        let rows: Vec<&str> = lines.collect();
        assert_eq!(rows.len(), 2);
        // active_debloated_packages() returns rows sorted by package name.
        let game_row = rows
            .iter()
            .find(|r| r.starts_with("com.demo.game,"))
            .expect("disabled row");
        assert!(game_row.starts_with("com.demo.game,'=evil,Disable,0,"));
        assert!(game_row.contains("adb shell pm enable --user 0 com.demo.game"));
        let xiaomi_row = rows
            .iter()
            .find(|r| r.starts_with("com.xiaomi.glgm,"))
            .expect("uninstall row");
        assert!(
            xiaomi_row.starts_with(
                "com.xiaomi.glgm,\"Game, \"\"Center\"\"\",Debloat (Uninstall),12000000,"
            )
        );
        assert!(xiaomi_row.contains("adb shell cmd package install-existing com.xiaomi.glgm"));
    }

    #[test]
    fn cache_and_process_csv_sort_largest_first_with_stable_headers() {
        use crate::models::{CacheEntry, RunningProcessInfo};
        let caches = vec![
            CacheEntry {
                path: "/sdcard/Android/data/com.a/cache".into(),
                label: "A".into(),
                category: "app".into(),
                size_bytes: 10,
            },
            CacheEntry {
                path: "/sdcard/DCIM/.thumbnails".into(),
                label: "Thumbs".into(),
                category: "media".into(),
                size_bytes: 900,
            },
        ];
        let csv = export_cache_csv(&caches);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "path,label,category,size_bytes,size_human");
        assert!(lines[1].starts_with("/sdcard/DCIM/.thumbnails,Thumbs,media,900,"));
        assert!(lines[2].starts_with("/sdcard/Android/data/com.a/cache,A,app,10,"));

        let procs = vec![
            RunningProcessInfo {
                package_name: "com.small".into(),
                label: "Small".into(),
                rss_kb: 100,
                process_count: 1,
                is_system_protected: false,
                is_third_party: true,
            },
            RunningProcessInfo {
                package_name: "com.big".into(),
                label: "Big".into(),
                rss_kb: 5000,
                process_count: 3,
                is_system_protected: true,
                is_third_party: false,
            },
        ];
        let csv = export_processes_csv(&procs);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "package_name,label,rss_kb,rss_human,process_count,is_system_protected,is_third_party"
        );
        assert!(lines[1].starts_with("com.big,Big,5000,"));
        assert!(lines[1].ends_with(",3,true,false"));
        assert!(lines[2].starts_with("com.small,Small,100,"));
        assert!(lines[2].ends_with(",1,false,true"));
    }

    #[test]
    fn backup_inventory_csv_lists_apks_then_media_by_size() {
        let overview = BackupOverview {
            apk_entries: vec![
                ApkBackupEntry {
                    serial: "SER1".into(),
                    package_name: "com.small".into(),
                    file_count: 1,
                    size_bytes: 10,
                },
                ApkBackupEntry {
                    serial: "SER2".into(),
                    package_name: "com.big".into(),
                    file_count: 2,
                    size_bytes: 900,
                },
            ],
            apk_total_bytes: 910,
            media_devices: vec![MediaBackupEntry {
                device_dir: "SER1".into(),
                size_bytes: 500,
            }],
            media_total_bytes: 500,
        };
        let csv = export_backup_overview_csv(&overview);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "kind,serial_or_device,package_name,file_count,size_bytes,size_human"
        );
        assert!(
            lines[1].starts_with("apk,SER2,com.big,2,900,"),
            "got {}",
            lines[1]
        );
        assert!(
            lines[2].starts_with("apk,SER1,com.small,1,10,"),
            "got {}",
            lines[2]
        );
        assert!(
            lines[3].starts_with("media,SER1,,,500,"),
            "got {}",
            lines[3]
        );
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn media_csv_is_sorted_by_size_and_escapes_names() {
        use crate::models::{MediaFileEntry, MediaKind};
        let entries = vec![
            MediaFileEntry {
                path: "/sdcard/DCIM/a.jpg".into(),
                file_name: "a.jpg".into(),
                folder_display: "DCIM".into(),
                extension: "jpg".into(),
                kind: MediaKind::Image,
                size_bytes: 100,
                last_access_epoch: 0,
                modified_epoch: 0,
            },
            MediaFileEntry {
                path: "/sdcard/DCIM/big,clip.mp4".into(),
                file_name: "big,clip.mp4".into(),
                folder_display: "DCIM".into(),
                extension: "mp4".into(),
                kind: MediaKind::Video,
                size_bytes: 900,
                last_access_epoch: 1_700_000_000,
                modified_epoch: 1_700_000_000,
            },
        ];
        let csv = export_media_csv(&entries);
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap(),
            "file_name,folder,kind,extension,size_bytes,size_human,last_access_epoch,last_access_iso,modified_epoch,path"
        );
        let first = lines.next().unwrap();
        assert!(first.starts_with("\"big,clip.mp4\""), "got: {first}");
        assert!(first.contains(",video,"));
        assert!(first.contains(",900,"));
        assert!(first.contains("2023-11-14"));
        let second = lines.next().unwrap();
        assert!(second.starts_with("a.jpg,"));
        assert!(second.contains(",image,"));
    }

    #[test]
    fn package_inventory_csv_is_sorted_and_neutralises_formulas() {
        let pkgs = vec![
            PackageEntry {
                package_name: "com.b.app".into(),
                apk_path: "/data/app/com.b/base.apk".into(),
                apk_size_bytes: 2048,
                is_system: false,
                is_installed_u0: true,
                is_disabled: false,
                installer: Some("com.store".into()),
                first_install_time: None,
                last_used: None,
                launch_count: 0,
                is_game_flag: false,
                known_meta: None,
                auto_flag_reason: None,
            },
            PackageEntry {
                package_name: "com.a,evil".into(),
                apk_path: "/system/app/A/A.apk".into(),
                apk_size_bytes: 0,
                is_system: true,
                is_installed_u0: true,
                is_disabled: true,
                installer: None,
                first_install_time: None,
                last_used: None,
                launch_count: 0,
                is_game_flag: false,
                known_meta: None,
                auto_flag_reason: None,
            },
        ];
        let csv = export_packages_csv(&pkgs);
        let mut lines = csv.lines();
        assert_eq!(
            lines.next().unwrap(),
            "package_name,label,safety,kind,installed_user0,disabled,game,size_bytes,size_human,installer,apk_path,overlay_or_apex"
        );
        let first = lines.next().unwrap();
        assert!(first.starts_with("\"com.a,evil\""), "got: {first}");
        assert!(first.contains("System"));
        let second = lines.next().unwrap();
        assert!(second.starts_with("com.b.app"), "got: {second}");
    }

    #[test]
    fn removing_a_session_keeps_other_sessions_and_device() {
        let mut store = HistoryStore::default();
        let mut device = DeviceHistory {
            serial: "SER-A".into(),
            brand: "Xiaomi".into(),
            model: "M".into(),
            device_codename: "codename".into(),
            os_display: "HyperOS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![],
        };
        device.sessions = vec![
            DebloatSession {
                id: "s1".into(),
                timestamp: "2026-01-02 10:00".into(),
                preset_name: None,
                dry_run: false,
                results: vec![],
            },
            DebloatSession {
                id: "s2".into(),
                timestamp: "2026-01-02 11:00".into(),
                preset_name: None,
                dry_run: true,
                results: vec![],
            },
        ];
        store.devices.insert("SER-A".into(), device);
        assert!(remove_session_from_history(&mut store, "SER-A", "s1"));
        let dev = &store.devices["SER-A"];
        assert_eq!(dev.sessions.len(), 1);
        assert_eq!(dev.sessions[0].id, "s2");
        assert!(!remove_session_from_history(&mut store, "SER-A", "s1"));
        assert!(!remove_session_from_history(&mut store, "NOPE", "s1"));
    }

    #[test]
    fn console_log_export_keeps_lines_verbatim() {
        let lines = vec![
            "[10:00:01] Scanning packages...".to_string(),
            "[10:00:02] -> Debloat: com.demo.app".to_string(),
        ];
        let text = format_console_log(&lines);
        assert!(text.starts_with("# Slimdroid ADB Activity Log\n"));
        assert!(text.contains("# Exported: "));
        assert!(text.contains("[10:00:01] Scanning packages...\n"));
        assert!(text.contains("[10:00:02] -> Debloat: com.demo.app\n"));
        assert_eq!(format_console_log(&[]).lines().count(), 3);
    }

    #[test]
    fn all_devices_json_is_sorted_and_matches_csv_facts() {
        let mut store = HistoryStore::default();
        for serial in ["SER_B", "SER_A"] {
            store.devices.insert(
                serial.into(),
                DeviceHistory {
                    serial: serial.into(),
                    brand: "Xiaomi".into(),
                    model: "Redmi".into(),
                    device_codename: "c".into(),
                    os_display: "HyperOS".into(),
                    android_version: "15".into(),
                    first_seen: "2026-01-01".into(),
                    last_seen: "2026-01-02".into(),
                    initial_package_count: 1,
                    initial_packages_snapshot: vec![],
                    sessions: vec![crate::models::DebloatSession {
                        id: format!("s_{serial}"),
                        timestamp: "2026-01-02 10:00".into(),
                        preset_name: Some("Clean".into()),
                        dry_run: false,
                        results: vec![
                            crate::models::ActionResultRecord {
                                package_name: "com.z.app".into(),
                                label: "Z".into(),
                                action: crate::models::DebloatAction::Disable,
                                success: true,
                                raw_output: "ok".into(),
                                is_system: true,
                                restored: false,
                                backup_apk_dir: None,
                                size_bytes: 10,
                            },
                            crate::models::ActionResultRecord {
                                package_name: "com.a.app".into(),
                                label: "A".into(),
                                action: crate::models::DebloatAction::UninstallUser0,
                                success: true,
                                raw_output: "ok".into(),
                                is_system: false,
                                restored: false,
                                backup_apk_dir: Some("/b/SER_A/com.a.app".into()),
                                size_bytes: 20,
                            },
                        ],
                    }],
                },
            );
        }
        let json: serde_json::Value =
            serde_json::from_str(&export_all_devices_json(&store)).unwrap();
        assert_eq!(json["devices_total"], 2);
        assert_eq!(json["devices"][0]["serial"], "SER_A");
        assert_eq!(json["devices"][1]["serial"], "SER_B");
        assert_eq!(
            json["devices"][0]["active_packages"][0]["package_name"],
            "com.a.app"
        );
        assert_eq!(
            json["devices"][0]["active_packages"][1]["package_name"],
            "com.z.app"
        );
        assert_eq!(
            json["devices"][0]["active_packages"][1]["restore_method"],
            "adb shell pm enable --user 0 com.z.app"
        );
    }

    #[test]
    fn combined_export_covers_every_device_in_sorted_order() {
        let mut store = HistoryStore::default();
        let mk = |serial: &str, pkg: &str| DeviceHistory {
            serial: serial.into(),
            brand: "B".into(),
            model: "M".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 1,
            initial_packages_snapshot: vec![],
            sessions: vec![DebloatSession {
                id: format!("s_{serial}"),
                timestamp: "2026-01-02 10:00".into(),
                preset_name: None,
                dry_run: false,
                results: vec![ActionResultRecord {
                    package_name: pkg.into(),
                    label: "L".into(),
                    action: DebloatAction::Disable,
                    success: true,
                    raw_output: "ok".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 0,
                }],
            }],
        };
        store
            .devices
            .insert("SER_B".into(), mk("SER_B", "com.b.app"));
        store
            .devices
            .insert("SER_A".into(), mk("SER_A", "com.a.app"));

        let csv = export_all_devices_csv(&store);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "serial,package_name,label,action,size_bytes,size_human,kind,restore_method"
        );
        assert_eq!(lines.len(), 3);
        assert!(lines[1].starts_with("SER_A,com.a.app,"));
        assert!(lines[2].starts_with("SER_B,com.b.app,"));

        let md = export_all_devices_markdown(&store);
        assert!(md.contains("# Slimdroid Debloat Report — All Devices"));
        assert!(md.contains("- **Devices:** 2"));
        assert!(md.contains("com.a.app"));
        assert!(md.contains("com.b.app"));
    }

    #[test]
    fn combined_export_of_empty_store_is_safe() {
        let store = HistoryStore::default();
        let csv = export_all_devices_csv(&store);
        assert_eq!(
            csv.trim_end(),
            "serial,package_name,label,action,size_bytes,size_human,kind,restore_method"
        );
        let md = export_all_devices_markdown(&store);
        assert!(md.contains("_No devices saved._"));
    }

    #[test]
    fn csv_export_of_empty_device_is_header_only() {
        let device = DeviceHistory {
            serial: "SER123".into(),
            brand: "Xiaomi".into(),
            model: "M".into(),
            device_codename: "codename".into(),
            os_display: "HyperOS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![],
        };
        assert_eq!(
            export_device_csv(&device).trim_end(),
            "package_name,label,action,size_bytes,size_human,kind,restore_method"
        );
    }

    #[test]
    fn backup_overview_total_adds_apk_and_media_without_overflow() {
        let o = BackupOverview {
            apk_entries: vec![],
            apk_total_bytes: u64::MAX - 5,
            media_devices: vec![],
            media_total_bytes: 10,
        };
        assert_eq!(o.total_bytes(), u64::MAX);
    }

    #[test]
    fn backup_overview_scans_apk_and_media_folders_and_skips_symlinks() {
        let root = std::env::temp_dir().join("slimdroid_test_backup_overview");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("apk_backups/SER1/com.demo.big")).unwrap();
        fs::write(
            root.join("apk_backups/SER1/com.demo.big/base.apk"),
            vec![0u8; 2048],
        )
        .unwrap();
        fs::write(
            root.join("apk_backups/SER1/com.demo.big/split.apk"),
            vec![0u8; 1024],
        )
        .unwrap();
        fs::create_dir_all(root.join("apk_backups/SER1/com.demo.small")).unwrap();
        fs::write(
            root.join("apk_backups/SER1/com.demo.small/base.apk"),
            vec![0u8; 512],
        )
        .unwrap();
        fs::create_dir_all(root.join("apk_backups/SER1/com.demo.empty")).unwrap();
        fs::create_dir_all(root.join("media_backups/SER1/DCIM")).unwrap();
        fs::write(root.join("media_backups/SER1/DCIM/a.jpg"), vec![0u8; 700]).unwrap();

        let overview = scan_backup_overview(&root);
        assert_eq!(overview.apk_entries.len(), 2);
        assert_eq!(overview.apk_entries[0].package_name, "com.demo.big");
        assert_eq!(overview.apk_entries[0].file_count, 2);
        assert_eq!(overview.apk_entries[0].size_bytes, 3072);
        assert_eq!(overview.apk_entries[1].package_name, "com.demo.small");
        assert_eq!(overview.apk_total_bytes, 3584);
        assert_eq!(overview.media_devices.len(), 1);
        assert_eq!(overview.media_devices[0].device_dir, "SER1");
        assert_eq!(overview.media_devices[0].size_bytes, 700);
        assert_eq!(overview.media_total_bytes, 700);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_overview_missing_root_is_empty() {
        let root = std::env::temp_dir().join("slimdroid_test_backup_missing_dir_xyz");
        let _ = fs::remove_dir_all(&root);
        let overview = scan_backup_overview(&root);
        assert!(overview.apk_entries.is_empty());
        assert_eq!(overview.apk_total_bytes, 0);
        assert_eq!(overview.media_devices.len(), 0);
    }

    #[test]
    fn delete_backup_rejects_traversal_names() {
        assert!(delete_apk_backup("..", "com.demo.app").is_err());
        assert!(delete_apk_backup("SER1", "../escape").is_err());
        assert!(delete_apk_backup("SER1", "com.demo.app; rm -rf").is_err());
        assert!(delete_media_backup("..").is_err());
        assert!(delete_media_backup("a/b").is_err());
    }

    #[test]
    fn safe_file_component_sanitises_serial_for_report_filenames() {
        assert_eq!(safe_file_component("597DYL7X5DYDTGNZ"), "597DYL7X5DYDTGNZ");
        assert_eq!(safe_file_component("192.168.1.5:5555"), "192.168.1.5_5555");
        assert_eq!(safe_file_component("../../evil"), "_.._evil");
        assert_eq!(safe_file_component("a/b\\c"), "a_b_c");
        assert_eq!(safe_file_component(""), "unknown");
        assert_eq!(safe_file_component(".."), "unknown");
    }
}
