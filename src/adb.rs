use crate::history::{apk_backups_dir, media_backups_dir, media_preview_dir};
use crate::models::{
    ActionResultRecord, AdbConnectionState, AdbDeviceSummary, CacheEntry, CacheScanReport,
    CheckItem, CheckLevel, CompatibilityStatus, DebloatAction, DeviceInfo, KnownPackageMeta,
    MediaCleanResult, MediaFileEntry, MediaKind, MemoryScanReport, OsFlavor, PackageEntry, RamInfo,
    RunningProcessInfo, StorageInfo, UserProfileInfo, is_valid_package_name,
    is_windows_reserved_filename,
};
use crate::network::managed_adb_path;
use crate::presets::{
    detect_auto_game_or_bloat, lookup_package_meta, lookup_package_meta_with_uad,
};
use chrono::Local;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct AdbClient {
    pub binary: String,
}

impl AdbClient {
    pub fn new(binary: String) -> Self {
        Self { binary }
    }

    pub fn detect_default(custom: Option<&str>) -> Self {
        if let Some(c) = custom
            && !c.trim().is_empty()
            && Path::new(c.trim()).is_file()
        {
            return Self {
                binary: c.trim().to_string(),
            };
        }
        Self {
            binary: find_adb_binary().unwrap_or_else(|| {
                if cfg!(target_os = "windows") {
                    "adb.exe".to_string()
                } else {
                    "adb".to_string()
                }
            }),
        }
    }

    pub fn check_version(&self) -> Result<String, String> {
        let out = self.run(&["version"])?;
        Ok(out.lines().next().unwrap_or("adb ready").trim().to_string())
    }

    pub fn run(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new(&self.binary)
            .args(args)
            .output()
            .map_err(|e| format!("Gagal menjalankan ADB ({}): {e}", self.binary))?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        if output.status.success() {
            Ok(stdout)
        } else {
            let msg = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else if !stdout.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                format!("ADB exit code {:?}", output.status.code())
            };
            Err(msg)
        }
    }

    pub fn shell(&self, serial: &str, shell_args: &[&str]) -> Result<String, String> {
        let mut args = vec!["-s", serial, "shell"];
        args.extend_from_slice(shell_args);
        self.run(&args)
    }

    /// Executes an ADB shell command and returns stdout even if some sub-paths return non-zero.
    fn shell_lossy(&self, serial: &str, shell_args: &[&str]) -> String {
        let mut args = vec!["-s", serial, "shell"];
        args.extend_from_slice(shell_args);
        match Command::new(&self.binary).args(&args).output() {
            Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
            Err(_) => String::new(),
        }
    }

    pub fn list_devices(&self) -> Result<Vec<AdbDeviceSummary>, String> {
        let out = self.run(&["devices", "-l"])?;
        Ok(parse_adb_devices(&out))
    }

    /// Android 11+ Wireless Debugging pairing (`adb pair IP:PORT CODE`).
    pub fn pair_wireless(&self, host_port: &str, pairing_code: &str) -> Result<String, String> {
        let host_port = host_port.trim();
        let pairing_code = pairing_code.trim();
        if !is_valid_host_port(host_port) || !is_valid_pairing_code(pairing_code) {
            return Err("Alamat pairing atau kode pairing tidak valid.".into());
        }
        let out = self.run(&["pair", host_port, pairing_code])?;
        if out.to_lowercase().contains("successfully paired") {
            Ok(out.trim().to_string())
        } else {
            Err(out.trim().to_string())
        }
    }

    /// Connect to Wireless ADB (`adb connect IP:PORT`).
    pub fn connect_wireless(&self, host_port: &str) -> Result<String, String> {
        let host_port = host_port.trim();
        if !is_valid_host_port(host_port) {
            return Err("Alamat ADB Wi-Fi tidak valid (format IP:PORT).".into());
        }
        let out = self.run(&["connect", host_port])?;
        let low = out.to_lowercase();
        if low.contains("connected to") || low.contains("already connected") {
            Ok(out.trim().to_string())
        } else {
            Err(out.trim().to_string())
        }
    }

    /// Pulls all APK files (base + split APKs) of a package to local backup directory.
    pub fn backup_package_apks(&self, serial: &str, package_name: &str) -> Result<PathBuf, String> {
        if !is_valid_package_name(package_name) {
            return Err(format!("Nama paket tidak valid: {package_name}"));
        }
        let path_out = self.shell(serial, &["pm", "path", package_name])?;
        let remote_paths: Vec<String> = path_out
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("package:")
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty())
            .collect();

        if remote_paths.is_empty() {
            return Err(format!("Path APK untuk {package_name} tidak ditemukan."));
        }

        let target_dir = apk_backups_dir()
            .join(safe_path_segment(serial))
            .join(safe_path_segment(package_name));
        fs::create_dir_all(&target_dir)
            .map_err(|e| format!("Gagal membuat folder backup APK: {e}"))?;

        for (idx, remote) in remote_paths.iter().enumerate() {
            let filename = Path::new(remote)
                .file_name()
                .and_then(|s| s.to_str())
                .map(safe_path_segment)
                .unwrap_or_else(|| format!("split_{idx}.apk"));
            let local_dest = target_dir.join(filename);
            let local_str = local_dest.to_string_lossy().to_string();
            self.run(&["-s", serial, "pull", remote, &local_str])?;
        }

        Ok(target_dir)
    }

    /// Reads device specs & evaluates whether this Android phone supports safe ADB debloating.
    pub fn inspect_device(&self, summary: &AdbDeviceSummary) -> DeviceInfo {
        let mut checks = Vec::new();

        match &summary.state {
            AdbConnectionState::Device => {
                checks.push(CheckItem {
                    title: "Koneksi & Otorisasi ADB".into(),
                    level: CheckLevel::Pass,
                    detail: format!(
                        "Perangkat {} terhubung ({}) & terotorisasi.",
                        summary.serial,
                        if summary.is_wireless() {
                            "Wi-Fi"
                        } else {
                            "USB"
                        }
                    ),
                    fix_hint: None,
                });
            }
            AdbConnectionState::Unauthorized => {
                checks.push(CheckItem {
                    title: "Koneksi & Otorisasi ADB".into(),
                    level: CheckLevel::Fail,
                    detail: "Perangkat terdeteksi tetapi statusnya UNAUTHORIZED.".into(),
                    fix_hint: Some(
                        "Buka layar HP Anda lalu tekan 'Allow / Izinkan' pada pop-up RSA USB Debugging."
                            .into(),
                    ),
                });
                return DeviceInfo {
                    serial: summary.serial.clone(),
                    connection_state: summary.state.clone(),
                    manufacturer: String::new(),
                    brand: String::new(),
                    model: summary.model.clone().unwrap_or_default(),
                    device_codename: summary.device_codename.clone().unwrap_or_default(),
                    product_name: summary.product.clone().unwrap_or_default(),
                    android_version: "?".into(),
                    sdk_int: 0,
                    build_incremental: String::new(),
                    os_flavor: OsFlavor::Other,
                    os_display: "Unauthorized".into(),
                    bootloader_state: "?".into(),
                    users: vec![],
                    storage: None,
                    mdm_detected: false,
                    can_restore_existing: false,
                    compatibility: CompatibilityStatus::Unsupported,
                    checks,
                };
            }
            AdbConnectionState::Offline | AdbConnectionState::Other(_) => {
                checks.push(CheckItem {
                    title: "Koneksi & Otorisasi ADB".into(),
                    level: CheckLevel::Fail,
                    detail: format!("Status koneksi ADB: {}.", summary.state.label()),
                    fix_hint: Some(
                        "Cabut-pasang kabel USB, ubah mode USB ke File Transfer (MTP), atau aktifkan ulang USB Debugging."
                            .into(),
                    ),
                });
                return DeviceInfo {
                    serial: summary.serial.clone(),
                    connection_state: summary.state.clone(),
                    manufacturer: String::new(),
                    brand: String::new(),
                    model: summary.model.clone().unwrap_or_default(),
                    device_codename: summary.device_codename.clone().unwrap_or_default(),
                    product_name: summary.product.clone().unwrap_or_default(),
                    android_version: "?".into(),
                    sdk_int: 0,
                    build_incremental: String::new(),
                    os_flavor: OsFlavor::Other,
                    os_display: "Offline".into(),
                    bootloader_state: "?".into(),
                    users: vec![],
                    storage: None,
                    mdm_detected: false,
                    can_restore_existing: false,
                    compatibility: CompatibilityStatus::Unsupported,
                    checks,
                };
            }
        }

        let props = self
            .shell(&summary.serial, &["getprop"])
            .map(|s| parse_getprop(&s))
            .unwrap_or_default();

        let prop = |k: &str| props.get(k).cloned().unwrap_or_default();
        let manufacturer = prop("ro.product.manufacturer");
        let brand = prop("ro.product.brand");
        let model = {
            let m = prop("ro.product.marketname");
            if !m.is_empty() {
                m
            } else {
                let m2 = prop("ro.product.model");
                if !m2.is_empty() {
                    m2
                } else {
                    summary.model.clone().unwrap_or_default()
                }
            }
        };
        let device_codename = {
            let d = prop("ro.product.device");
            if !d.is_empty() {
                d
            } else {
                summary.device_codename.clone().unwrap_or_default()
            }
        };
        let product_name = {
            let p = prop("ro.product.name");
            if !p.is_empty() {
                p
            } else {
                summary.product.clone().unwrap_or_default()
            }
        };
        let android_version = prop("ro.build.version.release");
        let sdk_int: u32 = prop("ro.build.version.sdk").parse().unwrap_or(0);
        let build_incremental = prop("ro.build.version.incremental");
        let bootloader_state = {
            let v = prop("ro.boot.verifiedbootstate");
            if v.is_empty() {
                "unknown".to_string()
            } else {
                v
            }
        };

        let (os_flavor, os_display) = detect_os_flavor(&props, &brand, &build_incremental);

        let mut has_fail = false;
        let mut has_warn = false;
        let can_restore_existing = sdk_int >= 28;

        if sdk_int >= 28 {
            checks.push(CheckItem {
                title: "Versi Android & Fitur Restore".into(),
                level: CheckLevel::Pass,
                detail: format!(
                    "Android {} (API {}) — Mendukung debloat non-root (`--user 0`) & 1-click restore (`install-existing`).",
                    android_version, sdk_int
                ),
                fix_hint: None,
            });
        } else if sdk_int >= 21 {
            has_warn = true;
            checks.push(CheckItem {
                title: "Versi Android & Fitur Restore".into(),
                level: CheckLevel::Warn,
                detail: format!(
                    "Android {} (API {}) — Mendukung uninstall `--user 0`, namun `install-existing` mungkin terbatas (< Android 9).",
                    android_version, sdk_int
                ),
                fix_hint: Some(
                    "Gunakan aksi 'Disable' untuk aplikasi sistem jika ragu agar mudah diaktifkan kembali."
                        .into(),
                ),
            });
        } else {
            has_fail = true;
            checks.push(CheckItem {
                title: "Versi Android & Fitur Restore".into(),
                level: CheckLevel::Fail,
                detail: format!(
                    "API {} terlalu lama untuk metode ADB user-0 debloat.",
                    sdk_int
                ),
                fix_hint: Some("Dibutuhkan minimal Android 5.0 (API 21).".into()),
            });
        }

        match self.shell(&summary.serial, &["pm", "path", "android"]) {
            Ok(out) if out.contains("package:") => {
                checks.push(CheckItem {
                    title: "Akses Package Manager (`pm`)".into(),
                    level: CheckLevel::Pass,
                    detail: "Shell Package Manager merespons normal & siap mengeksekusi perintah debloat.".into(),
                    fix_hint: None,
                });
            }
            Ok(out) => {
                has_fail = true;
                checks.push(CheckItem {
                    title: "Akses Package Manager (`pm`)".into(),
                    level: CheckLevel::Fail,
                    detail: format!("Respons `pm` tidak sesuai: {}", out.trim()),
                    fix_hint: Some("Pastikan perangkat tidak dalam mode Recovery/Fastboot.".into()),
                });
            }
            Err(e) => {
                has_fail = true;
                checks.push(CheckItem {
                    title: "Akses Package Manager (`pm`)".into(),
                    level: CheckLevel::Fail,
                    detail: format!("Gagal mengakses `pm`: {e}"),
                    fix_hint: Some(
                        "Periksa izin USB Debugging (Security Settings) di Developer Options."
                            .into(),
                    ),
                });
            }
        }

        let mdm_detected = match self.shell(&summary.serial, &["dumpsys", "device_policy"]) {
            Ok(dp) => {
                let has_owner = (dp.contains("Device Owner:")
                    && !dp.contains("Device Owner: null"))
                    || dp.contains("Profile Owner (");
                if has_owner {
                    has_warn = true;
                    checks.push(CheckItem {
                        title: "Kebijakan MDM / Device Owner".into(),
                        level: CheckLevel::Warn,
                        detail: "Terdeteksi Device/Profile Owner (MDM/Work Profile/Family Link). Beberapa paket mungkin menolak di-uninstall.".into(),
                        fix_hint: Some(
                            "Jika muncul error DELETE_FAILED_OWNER_BLOCKED, paket dilindungi kebijakan admin perangkat."
                                .into(),
                        ),
                    });
                } else {
                    checks.push(CheckItem {
                        title: "Kebijakan MDM / Device Owner".into(),
                        level: CheckLevel::Pass,
                        detail: "Tidak ada blokir MDM / Device Owner aktif.".into(),
                        fix_hint: None,
                    });
                }
                has_owner
            }
            Err(_) => {
                checks.push(CheckItem {
                    title: "Kebijakan MDM / Device Owner".into(),
                    level: CheckLevel::Info,
                    detail:
                        "Tidak dapat membaca device_policy (umumnya aman untuk debloat standar)."
                            .into(),
                    fix_hint: None,
                });
                false
            }
        };

        let users = self
            .shell(&summary.serial, &["pm", "list", "users"])
            .map(|s| parse_users(&s))
            .unwrap_or_default();

        if users.len() > 1 {
            let names: Vec<String> = users
                .iter()
                .map(|u| format!("User {} ({})", u.id, u.name))
                .collect();
            checks.push(CheckItem {
                title: "Multi-User / Dual Apps".into(),
                level: CheckLevel::Info,
                detail: format!(
                    "Terdeteksi {} profil: {}. Slimdroid hanya menyentuh User 0 agar Dual Apps tetap aman.",
                    users.len(),
                    names.join(", ")
                ),
                fix_hint: None,
            });
        } else {
            checks.push(CheckItem {
                title: "Profil User Android".into(),
                level: CheckLevel::Pass,
                detail: "Single user (User 0) aktif.".into(),
                fix_hint: None,
            });
        }

        match os_flavor {
            OsFlavor::HyperOS | OsFlavor::Miui => {
                checks.push(CheckItem {
                    title: format!("Deteksi ROM: {os_display}"),
                    level: CheckLevel::Pass,
                    detail: "Profil keamanan Xiaomi/HyperOS aktif — paket rawan bootloop (SecurityCenter, FindDevice, PackageInstaller, GPU Driver, Daemon) otomatis dikunci.".into(),
                    fix_hint: None,
                });
            }
            OsFlavor::OneUi | OsFlavor::ColorOs | OsFlavor::FuntouchOs | OsFlavor::Transsion => {
                checks.push(CheckItem {
                    title: format!("Deteksi ROM: {os_display}"),
                    level: CheckLevel::Pass,
                    detail: format!(
                        "Preset khusus {} & proteksi launcher sistem aktif.",
                        os_flavor.label()
                    ),
                    fix_hint: None,
                });
            }
            _ => {
                checks.push(CheckItem {
                    title: format!("Deteksi ROM: {os_display}"),
                    level: CheckLevel::Info,
                    detail: "Gunakan preset Universal atau sinkronisasi database UAD-ng untuk cakupan paket penuh.".into(),
                    fix_hint: None,
                });
            }
        }

        checks.push(CheckItem {
            title: "Keamanan Bootloader / Non-Root".into(),
            level: CheckLevel::Info,
            detail: format!(
                "Verified Boot: '{}' — Debloat ADB bekerja 100% tanpa root & tanpa unlock bootloader (partisi sistem tetap utuh).",
                bootloader_state
            ),
            fix_hint: None,
        });

        let storage = self
            .shell(&summary.serial, &["df", "-h", "/data"])
            .ok()
            .and_then(|s| parse_df_data(&s));

        let compatibility = if has_fail {
            CompatibilityStatus::Unsupported
        } else if has_warn {
            CompatibilityStatus::Partial
        } else {
            CompatibilityStatus::Supported
        };

        DeviceInfo {
            serial: summary.serial.clone(),
            connection_state: summary.state.clone(),
            manufacturer,
            brand,
            model,
            device_codename,
            product_name,
            android_version,
            sdk_int,
            build_incremental,
            os_flavor,
            os_display,
            bootloader_state,
            users,
            storage,
            mdm_detected,
            can_restore_existing,
            compatibility,
            checks,
        }
    }

    pub fn scan_packages(
        &self,
        serial: &str,
        include_usage: bool,
        uad_db: &HashMap<String, KnownPackageMeta>,
    ) -> Result<Vec<PackageEntry>, String> {
        let third_out = self.shell(serial, &["pm", "list", "packages", "-3", "-i", "-f"])?;
        let sys_out = self.shell(serial, &["pm", "list", "packages", "-s", "-f"])?;
        let disabled_out = self
            .shell(serial, &["pm", "list", "packages", "-d"])
            .unwrap_or_default();
        let all_u_out = self
            .shell(serial, &["pm", "list", "packages", "-u", "-f"])
            .unwrap_or_default();

        let disabled_set: HashSet<String> = disabled_out
            .lines()
            .filter_map(|l| {
                l.trim()
                    .strip_prefix("package:")
                    .map(|s| s.trim().to_string())
            })
            .collect();

        let mut map: BTreeMap<String, PackageEntry> = BTreeMap::new();

        for line in third_out.lines() {
            if let Some((path, pkg, inst)) = parse_pm_list_line(line) {
                let is_disabled = disabled_set.contains(&pkg);
                map.insert(
                    pkg.clone(),
                    PackageEntry {
                        package_name: pkg,
                        apk_path: path,
                        apk_size_bytes: 0,
                        is_system: false,
                        is_installed_u0: true,
                        is_disabled,
                        installer: inst,
                        first_install_time: None,
                        last_used: None,
                        launch_count: 0,
                        is_game_flag: false,
                        known_meta: None,
                        auto_flag_reason: None,
                    },
                );
            }
        }

        for line in sys_out.lines() {
            if let Some((path, pkg, inst)) = parse_pm_list_line(line) {
                let is_disabled = disabled_set.contains(&pkg);
                map.entry(pkg.clone()).or_insert_with(|| PackageEntry {
                    package_name: pkg,
                    apk_path: path,
                    apk_size_bytes: 0,
                    is_system: true,
                    is_installed_u0: true,
                    is_disabled,
                    installer: inst,
                    first_install_time: None,
                    last_used: None,
                    launch_count: 0,
                    is_game_flag: false,
                    known_meta: None,
                    auto_flag_reason: None,
                });
            }
        }

        for line in all_u_out.lines() {
            if let Some((path, pkg, _)) = parse_pm_list_line(line) {
                map.entry(pkg.clone()).or_insert_with(|| PackageEntry {
                    package_name: pkg,
                    apk_path: path,
                    apk_size_bytes: 0,
                    is_system: true,
                    is_installed_u0: false,
                    is_disabled: false,
                    installer: None,
                    first_install_time: None,
                    last_used: None,
                    launch_count: 0,
                    is_game_flag: false,
                    known_meta: None,
                    auto_flag_reason: None,
                });
            }
        }

        if let Ok(dump) = self.shell(serial, &["dumpsys", "package", "packages"]) {
            enrich_from_dumpsys_packages(&dump, &mut map);
        }

        if include_usage && let Ok(usage) = self.shell(serial, &["dumpsys", "usagestats"]) {
            enrich_from_usagestats(&usage, &mut map);
        }

        self.enrich_apk_sizes(serial, &mut map);

        for entry in map.values_mut() {
            entry.known_meta = lookup_package_meta_with_uad(&entry.package_name, uad_db);
            entry.auto_flag_reason = detect_auto_game_or_bloat(
                &entry.package_name,
                entry.is_system,
                entry.is_game_flag,
                entry.installer.as_deref(),
            );
        }

        let mut list: Vec<PackageEntry> = map.into_values().collect();
        list.sort_by(|a, b| {
            a.effective_safety()
                .cmp(&b.effective_safety())
                .then_with(|| b.is_game_detected().cmp(&a.is_game_detected()))
                .then_with(|| a.package_name.cmp(&b.package_name))
        });
        Ok(list)
    }

    pub fn execute_package_action(
        &self,
        serial: &str,
        entry: &PackageEntry,
        action: DebloatAction,
        dry_run: bool,
        auto_backup_apk: bool,
    ) -> ActionResultRecord {
        let label = entry.display_label();

        if !is_valid_package_name(&entry.package_name) {
            return ActionResultRecord {
                package_name: entry.package_name.clone(),
                label,
                action,
                success: false,
                raw_output: "Nama paket tidak valid; aksi dibatalkan.".into(),
                is_system: entry.is_system,
                restored: false,
                backup_apk_dir: None,
                size_bytes: entry.apk_size_bytes,
            };
        }

        if matches!(
            action,
            DebloatAction::UninstallUser0 | DebloatAction::Disable
        ) && entry.effective_safety().is_blocked()
        {
            return ActionResultRecord {
                package_name: entry.package_name.clone(),
                label,
                action,
                success: false,
                raw_output: "DIBLOKIR OLEH SLIMDROID: Paket kritis berisiko bootloop/rusak sistem."
                    .into(),
                is_system: entry.is_system,
                restored: false,
                backup_apk_dir: None,
                size_bytes: entry.apk_size_bytes,
            };
        }

        if dry_run {
            let backup_note = if matches!(action, DebloatAction::UninstallUser0)
                && !entry.is_system
                && auto_backup_apk
            {
                " (+ auto-backup APK)"
            } else {
                ""
            };
            let simulated_cmd = match action {
                DebloatAction::UninstallUser0 if entry.is_system => {
                    format!("[DRY RUN] pm uninstall -k --user 0 {}", entry.package_name)
                }
                DebloatAction::UninstallUser0 => {
                    format!(
                        "[DRY RUN] pm uninstall --user 0 {}{backup_note}",
                        entry.package_name
                    )
                }
                DebloatAction::Disable => {
                    format!("[DRY RUN] pm disable-user --user 0 {}", entry.package_name)
                }
                DebloatAction::Enable => {
                    format!("[DRY RUN] pm enable --user 0 {}", entry.package_name)
                }
                DebloatAction::RestoreExisting => {
                    format!(
                        "[DRY RUN] cmd package install-existing {}",
                        entry.package_name
                    )
                }
            };
            return ActionResultRecord {
                package_name: entry.package_name.clone(),
                label,
                action,
                success: true,
                raw_output: simulated_cmd,
                is_system: entry.is_system,
                restored: matches!(
                    action,
                    DebloatAction::RestoreExisting | DebloatAction::Enable
                ),
                backup_apk_dir: None,
                size_bytes: entry.apk_size_bytes,
            };
        }

        // Auto-backup 3rd-party APK(s) before uninstalling so even non-system apps can 1-Click Restore!
        // If the user enabled auto-backup and it fails, abort the uninstall instead of
        // silently deleting an app that can no longer be restored.
        let mut backup_apk_dir = None;
        if matches!(action, DebloatAction::UninstallUser0) && !entry.is_system && auto_backup_apk {
            match self.backup_package_apks(serial, &entry.package_name) {
                Ok(dir) => backup_apk_dir = Some(dir.to_string_lossy().to_string()),
                Err(e) => {
                    return ActionResultRecord {
                        package_name: entry.package_name.clone(),
                        label,
                        action,
                        success: false,
                        raw_output: format!("Auto-backup APK gagal; uninstall dibatalkan: {e}"),
                        is_system: entry.is_system,
                        restored: false,
                        backup_apk_dir: None,
                        size_bytes: entry.apk_size_bytes,
                    };
                }
            }
        }

        let res = match action {
            DebloatAction::UninstallUser0 => {
                if entry.is_system {
                    self.shell(
                        serial,
                        &["pm", "uninstall", "-k", "--user", "0", &entry.package_name],
                    )
                } else {
                    self.shell(
                        serial,
                        &["pm", "uninstall", "--user", "0", &entry.package_name],
                    )
                }
            }
            DebloatAction::Disable => self.shell(
                serial,
                &["pm", "disable-user", "--user", "0", &entry.package_name],
            ),
            DebloatAction::Enable => self.shell(
                serial,
                &["pm", "enable", "--user", "0", &entry.package_name],
            ),
            DebloatAction::RestoreExisting => {
                let first = self.shell(
                    serial,
                    &[
                        "cmd",
                        "package",
                        "install-existing",
                        "--user",
                        "0",
                        &entry.package_name,
                    ],
                );
                match first {
                    Ok(out) if out.to_lowercase().contains("installed") => {
                        let _ = self.shell(
                            serial,
                            &["pm", "enable", "--user", "0", &entry.package_name],
                        );
                        Ok(out)
                    }
                    _ => {
                        let fallback =
                            self.shell(serial, &["pm", "install-existing", &entry.package_name]);
                        if fallback.is_ok() {
                            let _ = self.shell(
                                serial,
                                &["pm", "enable", "--user", "0", &entry.package_name],
                            );
                        }
                        fallback
                    }
                }
            }
        };

        match res {
            Ok(out) => {
                let trimmed = out.trim().to_string();
                let lower = trimmed.to_lowercase();
                let ok = match action {
                    DebloatAction::UninstallUser0 => lower.contains("success"),
                    DebloatAction::Disable => {
                        lower.contains("new state: disabled") || lower.contains("success")
                    }
                    DebloatAction::Enable => {
                        lower.contains("new state: enabled") || lower.contains("success")
                    }
                    DebloatAction::RestoreExisting => {
                        lower.contains("installed") || lower.contains("success")
                    }
                };
                ActionResultRecord {
                    package_name: entry.package_name.clone(),
                    label,
                    action,
                    success: ok,
                    raw_output: trimmed,
                    is_system: entry.is_system,
                    restored: ok
                        && matches!(
                            action,
                            DebloatAction::RestoreExisting | DebloatAction::Enable
                        ),
                    backup_apk_dir,
                    size_bytes: entry.apk_size_bytes,
                }
            }
            Err(err) => ActionResultRecord {
                package_name: entry.package_name.clone(),
                label,
                action,
                success: false,
                raw_output: err,
                is_system: entry.is_system,
                restored: false,
                backup_apk_dir,
                size_bytes: entry.apk_size_bytes,
            },
        }
    }

    fn enrich_apk_sizes(&self, serial: &str, map: &mut BTreeMap<String, PackageEntry>) {
        // 1) For /data/app/ apps (3rd-party & updated system apps), query total dir footprint via `du -sk`
        //    so split APKs + native .so libs are accurately counted.
        let mut dir_to_pkg: HashMap<String, String> = HashMap::new();
        let mut data_dirs: Vec<String> = Vec::new();
        let mut sys_path_to_pkg: HashMap<String, String> = HashMap::new();
        let mut sys_paths: Vec<String> = Vec::new();

        for (pkg, entry) in map.iter() {
            if !entry.is_installed_u0 || entry.is_overlay_or_apex() {
                continue;
            }
            if !is_safe_shell_path(&entry.apk_path) {
                continue;
            }
            if entry.apk_path.starts_with("/data/app/") {
                if let Some(parent) = Path::new(&entry.apk_path).parent().and_then(|p| p.to_str())
                    && is_safe_shell_path(parent)
                {
                    let parent_s = parent.to_string();
                    dir_to_pkg.insert(parent_s.clone(), pkg.clone());
                    data_dirs.push(parent_s);
                }
            } else if entry.apk_path.ends_with(".apk") {
                sys_path_to_pkg.insert(entry.apk_path.clone(), pkg.clone());
                sys_paths.push(entry.apk_path.clone());
            }
        }

        for chunk in data_dirs.chunks(75) {
            let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 2);
            args.push("du");
            args.push("-sk");
            for d in chunk {
                args.push(d.as_str());
            }
            let out = self.shell_lossy(serial, &args);
            for (dir, bytes) in parse_du_sk_output(&out) {
                if let Some(pkg) = dir_to_pkg.get(&dir)
                    && let Some(entry) = map.get_mut(pkg)
                {
                    entry.apk_size_bytes = bytes;
                }
            }
        }

        for chunk in sys_paths.chunks(75) {
            let mut args: Vec<&str> = Vec::with_capacity(chunk.len() + 3);
            args.push("stat");
            args.push("-c");
            args.push("%s %n");
            for p in chunk {
                args.push(p.as_str());
            }
            let out = self.shell_lossy(serial, &args);
            for (path, bytes) in parse_stat_bytes_output(&out) {
                if let Some(pkg) = sys_path_to_pkg.get(&path)
                    && let Some(entry) = map.get_mut(pkg)
                    && entry.apk_size_bytes == 0
                {
                    entry.apk_size_bytes = bytes;
                }
            }
        }
    }

    /// Restores system packages via `install-existing`, OR 3rd-party packages via backed-up `.apk`s!
    pub fn restore_record(
        &self,
        serial: &str,
        rec: &ActionResultRecord,
        dry_run: bool,
    ) -> ActionResultRecord {
        if !is_valid_package_name(&rec.package_name) {
            return ActionResultRecord {
                package_name: rec.package_name.clone(),
                label: rec.label.clone(),
                action: DebloatAction::RestoreExisting,
                success: false,
                raw_output: "Nama paket tidak valid; restore dibatalkan.".into(),
                is_system: rec.is_system,
                restored: false,
                backup_apk_dir: rec.backup_apk_dir.clone(),
                size_bytes: rec.size_bytes,
            };
        }

        // 3rd-party restore from backed-up APK directory
        if !rec.is_system
            && rec.action == DebloatAction::UninstallUser0
            && let Some(dir_str) = &rec.backup_apk_dir
        {
            let dir = Path::new(dir_str);
            let backup_root = apk_backups_dir();
            // A history.json restored from an untrusted backup must not point
            // the installer at an arbitrary directory: only a direct
            // `<backups>/<serial>/<package>` folder under our backup root is
            // valid. A hand-copied history from another computer may carry
            // that machine's absolute path, so the locally derived folder is
            // tried as a fallback when it really exists.
            let Some(dir) = resolve_backup_apk_dir(&backup_root, serial, &rec.package_name, dir)
            else {
                return ActionResultRecord {
                    package_name: rec.package_name.clone(),
                    label: rec.label.clone(),
                    action: DebloatAction::RestoreExisting,
                    success: false,
                    raw_output: "Backup APK directory is outside Slimdroid backups.".into(),
                    is_system: false,
                    restored: false,
                    backup_apk_dir: rec.backup_apk_dir.clone(),
                    size_bytes: rec.size_bytes,
                };
            };
            let dir = dir.as_path();
            let apks = collect_apk_files(dir);
            if !apks.is_empty() {
                if dry_run {
                    return ActionResultRecord {
                        package_name: rec.package_name.clone(),
                        label: rec.label.clone(),
                        action: DebloatAction::RestoreExisting,
                        success: true,
                        raw_output: format!(
                            "[DRY RUN] adb install ({} APK dari backup)",
                            apks.len()
                        ),
                        is_system: false,
                        restored: true,
                        backup_apk_dir: rec.backup_apk_dir.clone(),
                        size_bytes: rec.size_bytes,
                    };
                }

                let mut args: Vec<String> = vec!["-s".into(), serial.into()];
                if apks.len() == 1 {
                    args.push("install".into());
                    args.push("-r".into());
                    args.push(apks[0].clone());
                } else {
                    args.push("install-multiple".into());
                    args.push("-r".into());
                    args.extend(apks);
                }
                let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                return match self.run(&arg_refs) {
                    Ok(out) => {
                        let ok = out.to_lowercase().contains("success");
                        ActionResultRecord {
                            package_name: rec.package_name.clone(),
                            label: rec.label.clone(),
                            action: DebloatAction::RestoreExisting,
                            success: ok,
                            raw_output: out.trim().to_string(),
                            is_system: false,
                            restored: ok,
                            backup_apk_dir: rec.backup_apk_dir.clone(),
                            size_bytes: rec.size_bytes,
                        }
                    }
                    Err(e) => ActionResultRecord {
                        package_name: rec.package_name.clone(),
                        label: rec.label.clone(),
                        action: DebloatAction::RestoreExisting,
                        success: false,
                        raw_output: e,
                        is_system: false,
                        restored: false,
                        backup_apk_dir: rec.backup_apk_dir.clone(),
                        size_bytes: rec.size_bytes,
                    },
                };
            }
        }

        let dummy = PackageEntry {
            package_name: rec.package_name.clone(),
            apk_path: String::new(),
            apk_size_bytes: rec.size_bytes,
            is_system: rec.is_system,
            is_installed_u0: false,
            is_disabled: rec.action == DebloatAction::Disable,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: false,
            known_meta: lookup_package_meta(&rec.package_name),
            auto_flag_reason: None,
        };
        let action = if rec.action == DebloatAction::Disable {
            DebloatAction::Enable
        } else {
            DebloatAction::RestoreExisting
        };
        let mut out = self.execute_package_action(serial, &dummy, action, dry_run, false);
        if !rec.label.is_empty() {
            out.label = rec.label.clone();
        }
        out.backup_apk_dir = rec.backup_apk_dir.clone();
        out
    }

    // ==================== TOOLS: CACHE, MEMORY & MEDIA CLEANERS ====================

    pub fn get_data_free_kb(&self, serial: &str) -> Option<u64> {
        let out = self.shell(serial, &["df", "-k", "/data"]).ok()?;
        parse_df_avail_kb(&out)
    }

    /// Scans internal storage info + external cache directories (`/sdcard/Android/data/*/cache`,
    /// `.thumbnails`, MIUI debug logs) safely without touching user media or app logins.
    pub fn scan_external_caches(&self, serial: &str) -> Result<CacheScanReport, String> {
        let storage = self
            .shell(serial, &["df", "-h", "/data"])
            .ok()
            .and_then(|s| parse_df_data(&s));

        let cmd = "du -sk /sdcard/DCIM/.thumbnails /sdcard/Pictures/.thumbnails /sdcard/Movies/.thumbnails /sdcard/MIUI/debug_log /sdcard/Android/data/*/cache /sdcard/Android/data/*/files/cache 2>/dev/null || true";
        let out = self.shell_lossy(serial, &[cmd]);
        let mut entries: Vec<CacheEntry> = parse_du_sk_output(&out)
            .into_iter()
            .filter(|(p, bytes)| *bytes >= 16 * 1024 && is_safe_cache_delete_path(p))
            .map(|(path, size_bytes)| {
                let (label, category) = classify_cache_path(&path);
                CacheEntry {
                    path,
                    label,
                    category,
                    size_bytes,
                }
            })
            .collect();
        entries.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
        let total_external_bytes: u64 = entries.iter().map(|e| e.size_bytes).sum();

        Ok(CacheScanReport {
            storage,
            external_caches: entries,
            total_external_bytes,
            scanned_at: Local::now().format("%H:%M:%S").to_string(),
        })
    }

    /// Runs official Android `pm trim-caches 999G` to safely purge internal app caches across the phone.
    /// Returns `(estimated_bytes_freed, raw_output)`.
    pub fn trim_system_caches(&self, serial: &str, dry_run: bool) -> Result<(u64, String), String> {
        if dry_run {
            return Ok((
                0,
                "[DRY RUN] adb shell pm trim-caches 999G (aman, tanpa menghapus login/data)".into(),
            ));
        }
        let before_kb = self.get_data_free_kb(serial).unwrap_or(0);
        let out = self
            .shell(serial, &["pm", "trim-caches", "999G"])
            .or_else(|_| self.shell(serial, &["pm", "trim-caches", "128G"]))?;
        let after_kb = self.get_data_free_kb(serial).unwrap_or(before_kb);
        let freed_bytes = after_kb.saturating_sub(before_kb).saturating_mul(1024);
        let msg = if out.trim().is_empty() {
            "pm trim-caches selesai".to_string()
        } else {
            out.trim().to_string()
        };
        Ok((freed_bytes, msg))
    }

    /// Safely deletes selected external cache folders (strictly verified by `is_safe_cache_delete_path`).
    pub fn clean_external_cache_paths(
        &self,
        serial: &str,
        targets: &[(String, u64)],
        dry_run: bool,
    ) -> Result<(usize, u64), String> {
        let mut cleaned = 0usize;
        let mut bytes_total = 0u64;
        for (path, sz) in targets {
            if !is_safe_cache_delete_path(path) {
                continue;
            }
            if dry_run {
                cleaned += 1;
                bytes_total = bytes_total.saturating_add(*sz);
                continue;
            }
            let quoted = shell_single_quote(path);
            // `.[!.]*` and `..?*` cover dotfiles without ever naming `.`/`..`,
            // which GNU rm refuses (exit 1) and Android toolbox rm may follow.
            // Listing the folder afterwards is the proof it was really emptied:
            // counting before checking would report freed bytes on a permission error.
            let cmd = format!(
                "rm -rf -- {quoted}/* {quoted}/.[!.]* {quoted}/..?* 2>/dev/null; ls -A -- {quoted} 2>/dev/null"
            );
            if let Ok(left) = self.shell(serial, &[&cmd])
                && left.trim().is_empty()
            {
                cleaned += 1;
                bytes_total = bytes_total.saturating_add(*sz);
            }
        }
        Ok((cleaned, bytes_total))
    }

    /// Reads `/proc/meminfo` and top RAM-consuming processes (`ps -A -o PID,RSS,NAME`).
    pub fn scan_memory(
        &self,
        serial: &str,
        known_packages: &[PackageEntry],
    ) -> Result<MemoryScanReport, String> {
        let mem_raw = self.shell(serial, &["cat", "/proc/meminfo"])?;
        let ram = parse_proc_meminfo(&mem_raw);

        let ps_raw = self.shell_lossy(serial, &["ps -A -o PID,RSS,NAME 2>/dev/null || ps"]);
        let processes = parse_ps_memory_processes(&ps_raw, known_packages);

        Ok(MemoryScanReport {
            ram,
            processes,
            scanned_at: Local::now().format("%H:%M:%S").to_string(),
        })
    }

    /// Runs `am kill-all` to safely release cached background RAM and measures before/after `/proc/meminfo`.
    pub fn optimize_memory_kill_all(
        &self,
        serial: &str,
        dry_run: bool,
    ) -> Result<(RamInfo, RamInfo, String), String> {
        let before = self
            .shell(serial, &["cat", "/proc/meminfo"])
            .map(|s| parse_proc_meminfo(&s))
            .unwrap_or_default();
        if dry_run {
            return Ok((
                before.clone(),
                before,
                "[DRY RUN] adb shell am kill-all".into(),
            ));
        }
        let out = self.shell(serial, &["am", "kill-all"])?;
        std::thread::sleep(std::time::Duration::from_millis(450));
        let after = self
            .shell(serial, &["cat", "/proc/meminfo"])
            .map(|s| parse_proc_meminfo(&s))
            .unwrap_or_else(|_| before.clone());
        let msg = if out.trim().is_empty() {
            "Background processes dibersihkan (am kill-all)".to_string()
        } else {
            out.trim().to_string()
        };
        Ok((before, after, msg))
    }

    /// Force-stops selected non-critical apps (`am force-stop <pkg>`) and measures RAM reclaimed.
    pub fn force_stop_packages(
        &self,
        serial: &str,
        packages: &[String],
        dry_run: bool,
    ) -> Result<(usize, RamInfo, RamInfo), String> {
        let before = self
            .shell(serial, &["cat", "/proc/meminfo"])
            .map(|s| parse_proc_meminfo(&s))
            .unwrap_or_default();
        let mut stopped = 0usize;
        for pkg in packages {
            if !is_valid_package_name(pkg) || is_protected_memory_process(pkg) {
                continue;
            }
            if !dry_run && self.shell(serial, &["am", "force-stop", pkg]).is_err() {
                continue;
            }
            stopped += 1;
        }
        if !dry_run && stopped > 0 {
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        let after = if dry_run {
            before.clone()
        } else {
            self.shell(serial, &["cat", "/proc/meminfo"])
                .map(|s| parse_proc_meminfo(&s))
                .unwrap_or_else(|_| before.clone())
        };
        Ok((stopped, before, after))
    }

    /// Scans user photos, images, and videos across `/sdcard` media directories with size,
    /// last access timestamp (`atime`), and last modified timestamp (`mtime`).
    pub fn scan_large_media(
        &self,
        serial: &str,
        min_size_kb: u64,
    ) -> Result<Vec<MediaFileEntry>, String> {
        let size_arg = format!("+{}k", min_size_kb.max(100));
        let cmd = format!(
            "for d in /sdcard/DCIM /sdcard/Pictures /sdcard/Movies /sdcard/Download /sdcard/Android/media /sdcard/WhatsApp /sdcard/Telegram /sdcard/Documents /sdcard/ScreenRecorder /sdcard/MIUI/Gallery; do \
             [ -d \"$d\" ] && find \"$d\" -maxdepth 6 -type f ! -path '*/.thumbnails/*' ! -name '.trashed-*' \
             \\( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' -o -iname '*.heic' -o -iname '*.heif' -o -iname '*.gif' \
             -o -iname '*.mp4' -o -iname '*.mkv' -o -iname '*.mov' -o -iname '*.avi' -o -iname '*.3gp' -o -iname '*.webm' -o -iname '*.m4v' \\) \
             -size {size_arg} -exec stat -c '%s|%X|%Y|%n' {{}} + 2>/dev/null; \
             done; true"
        );
        let out = self.shell_lossy(serial, &[&cmd]);
        let mut list = parse_media_stat_output(&out);
        list.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));
        Ok(list)
    }

    /// Pulls a single media file into temp preview directory so the user can inspect it before deleting.
    pub fn pull_media_for_preview(
        &self,
        serial: &str,
        remote_path: &str,
    ) -> Result<PathBuf, String> {
        if !is_safe_media_path(remote_path) {
            return Err("Path media tidak valid.".into());
        }
        let dir = media_preview_dir().join(safe_path_segment(serial));
        fs::create_dir_all(&dir).map_err(|e| format!("Gagal membuat folder preview: {e}"))?;
        let fname = Path::new(remote_path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(safe_path_segment)
            .unwrap_or_else(|| "preview_media".to_string());
        // Namespace the cached copy so two media files sharing a basename
        // (e.g. IMG_0001.jpg in different folders) cannot overwrite each other.
        let dest = dir.join(format!(
            "{}__{}",
            Local::now().format("%Y%m%d_%H%M%S_%3f"),
            fname
        ));
        let dest_str = dest.to_string_lossy().to_string();
        self.run(&["-s", serial, "pull", remote_path, &dest_str])?;
        prune_preview_dir(&dir, 20);
        Ok(dest)
    }

    /// Optionally backs up selected media files to PC (`media_backups/<serial>/...`) and/or deletes
    /// them from the device, then triggers Android MediaStore refresh.
    pub fn process_media_files(
        &self,
        serial: &str,
        files: &[MediaFileEntry],
        backup_to_pc: bool,
        delete_from_phone: bool,
        dry_run: bool,
    ) -> Result<MediaCleanResult, String> {
        let mut backed_up_count = 0usize;
        let mut deleted_count = 0usize;
        let mut failed_count = 0usize;
        let mut bytes_reclaimed = 0u64;

        let backup_root = if backup_to_pc {
            let root = media_backups_dir()
                .join(safe_path_segment(serial))
                .join(Local::now().format("%Y%m%d_%H%M%S").to_string());
            if !dry_run {
                fs::create_dir_all(&root)
                    .map_err(|e| format!("Gagal membuat folder backup media: {e}"))?;
            }
            Some(root)
        } else {
            None
        };

        for item in files {
            if !is_safe_media_path(&item.path) {
                failed_count += 1;
                continue;
            }

            // 1) Optional backup to PC BEFORE deleting
            if let Some(ref root) = backup_root {
                if dry_run {
                    backed_up_count += 1;
                } else {
                    let Some(local_dest) = media_backup_destination(root, &item.path) else {
                        failed_count += 1;
                        continue;
                    };
                    if let Some(parent) = local_dest.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let local_str = local_dest.to_string_lossy().to_string();
                    match self.run(&["-s", serial, "pull", &item.path, &local_str]) {
                        Ok(_) => backed_up_count += 1,
                        Err(_) => {
                            failed_count += 1;
                            // Safety: abort deleting this file if backup was requested and failed!
                            continue;
                        }
                    }
                }
            }

            // 2) Delete from Android storage if requested
            if delete_from_phone {
                if dry_run {
                    deleted_count += 1;
                    bytes_reclaimed = bytes_reclaimed.saturating_add(item.size_bytes);
                } else {
                    let quoted = shell_single_quote(&item.path);
                    // Verify the file is gone before counting it as reclaimed:
                    // `rm` can return 0 while SELinux/read-only storage refused it.
                    let rm_cmd = format!("rm -f -- {quoted} 2>/dev/null; [ ! -e {quoted} ]");
                    match self.shell(serial, &[&rm_cmd]) {
                        Ok(_) => {
                            deleted_count += 1;
                            bytes_reclaimed = bytes_reclaimed.saturating_add(item.size_bytes);
                        }
                        Err(_) => failed_count += 1,
                    }
                }
            }
        }

        // 3) Refresh Android MediaStore so Gallery immediately removes deleted thumbnails
        if delete_from_phone && !dry_run && deleted_count > 0 {
            let _ = self.shell_lossy(
                serial,
                &["content call --uri content://media --method scan_volume --arg external_primary 2>/dev/null || true"],
            );
        }

        Ok(MediaCleanResult {
            backed_up_count,
            deleted_count,
            failed_count,
            bytes_reclaimed,
            backup_root_dir: backup_root.map(|p| p.to_string_lossy().to_string()),
            dry_run,
        })
    }
    /// Restores media files from the PC backup back to the device with `adb push`.
    ///
    /// Safety rules:
    /// - Never overwrites a file that already exists on the device: each target is
    ///   probed first and skipped when present, so a restore cannot clobber a newer
    ///   photo the user has since taken.
    /// - Paths are re-derived from the backup root, never from UI text.
    /// - Supports dry run for a preview count.
    pub fn restore_media_files(
        &self,
        serial: &str,
        device_dir: &Path,
        items: &[MediaRestoreItem],
        dry_run: bool,
    ) -> MediaRestoreResult {
        let mut restored_count = 0usize;
        let mut skipped_existing = 0usize;
        let mut failed_count = 0usize;
        let mut bytes_restored = 0u64;

        for item in items {
            let Some(remote_path) = media_restore_remote_path(device_dir, &item.local_path) else {
                failed_count += 1;
                continue;
            };
            if !is_safe_media_path(&remote_path) {
                failed_count += 1;
                continue;
            }
            let quoted = shell_single_quote(&remote_path);
            let exists = self
                .shell(serial, &[&format!("[ -e {quoted} ] && echo yes")])
                .map(|o| o.trim() == "yes")
                .unwrap_or(false);
            if exists {
                skipped_existing += 1;
                continue;
            }
            if dry_run {
                restored_count += 1;
                bytes_restored = bytes_restored.saturating_add(item.size_bytes);
                continue;
            }
            if let Some(parent) = remote_path.rsplit_once('/').map(|(p, _)| p) {
                let _ = self.shell(
                    serial,
                    &[&format!("mkdir -p {}", shell_single_quote(parent))],
                );
            }
            let local_str = item.local_path.to_string_lossy().to_string();
            match self.run(&["-s", serial, "push", &local_str, &remote_path]) {
                Ok(_) => {
                    restored_count += 1;
                    bytes_restored = bytes_restored.saturating_add(item.size_bytes);
                }
                Err(_) => failed_count += 1,
            }
        }

        if !dry_run && restored_count > 0 {
            let _ = self.shell_lossy(
            serial,
            &["content call --uri content://media --method scan_volume --arg external_primary 2>/dev/null || true"],
        );
        }

        MediaRestoreResult {
            restored_count,
            skipped_existing,
            failed_count,
            bytes_restored,
            dry_run,
        }
    }
}

pub fn collect_apk_files(dir: &Path) -> Vec<String> {
    let mut apks = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("apk") {
                apks.push(p.to_string_lossy().to_string());
            }
        }
    }
    apks.sort();
    apks
}

/// Cross-platform ADB binary discovery (Slimdroid managed > macOS/Windows/Linux SDK > PATH).
pub fn find_adb_binary() -> Option<String> {
    let managed = managed_adb_path();
    if managed.is_file() {
        return Some(managed.to_string_lossy().to_string());
    }

    let mut candidates = Vec::new();
    if let Some(home) = dirs::home_dir() {
        #[cfg(target_os = "macos")]
        {
            candidates.push(
                home.join("Library/Android/sdk/platform-tools/adb")
                    .to_string_lossy()
                    .to_string(),
            );
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(local_app) = dirs::data_local_dir() {
                candidates.push(
                    local_app
                        .join("Android\\Sdk\\platform-tools\\adb.exe")
                        .to_string_lossy()
                        .to_string(),
                );
            }
            candidates.push(
                home.join("AppData\\Local\\Android\\Sdk\\platform-tools\\adb.exe")
                    .to_string_lossy()
                    .to_string(),
            );
        }
        #[cfg(target_os = "linux")]
        {
            candidates.push(
                home.join("Android/Sdk/platform-tools/adb")
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }

    #[cfg(target_os = "macos")]
    candidates.extend([
        "/opt/homebrew/bin/adb".to_string(),
        "/usr/local/bin/adb".to_string(),
        "/opt/homebrew/Caskroom/android-platform-tools/latest/platform-tools/adb".to_string(),
    ]);

    #[cfg(target_os = "linux")]
    candidates.extend(["/usr/bin/adb".to_string(), "/usr/local/bin/adb".to_string()]);

    for path in candidates {
        if Path::new(&path).is_file() {
            return Some(path);
        }
    }

    let lookup_cmd = if cfg!(target_os = "windows") {
        "where"
    } else {
        "which"
    };
    if let Ok(output) = Command::new(lookup_cmd).arg("adb").output()
        && output.status.success()
        && let Some(first) = String::from_utf8_lossy(&output.stdout).lines().next()
    {
        let p = first.trim();
        if !p.is_empty() {
            return Some(p.to_string());
        }
    }
    None
}

/// Opens a file with the OS default viewer (Preview/QuickTime on macOS, default app on Win/Linux).
pub fn open_file_default(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        // `cmd /C start` re-parses the command line, so a path containing
        // `&`, `^` or `%` must be passed quoted via raw_arg (never as a plain
        // argument, which std would leave unquoted and cmd would interpret).
        use std::os::windows::process::CommandExt;
        let quoted = format!("\"{}\"", path.display());
        let _ = Command::new("cmd")
            .args(["/C", "start", ""])
            .raw_arg(quoted)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

/// Opens a file or folder in Finder (macOS), Explorer (Windows), or File Manager (Linux).
pub fn reveal_in_file_manager(path: &Path, is_file: bool) {
    #[cfg(target_os = "macos")]
    {
        if is_file {
            let _ = Command::new("open").arg("-R").arg(path).spawn();
        } else {
            let _ = Command::new("open").arg(path).spawn();
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if is_file {
            // explorer requires the exact `/select,"<path>"` token; std would
            // wrap the whole combined argument in quotes when the path has spaces.
            let _ = Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", path.display()))
                .spawn();
        } else {
            let _ = Command::new("explorer").arg(path).spawn();
        }
    }
    #[cfg(target_os = "linux")]
    {
        let target = if is_file {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}

pub fn parse_adb_devices(output: &str) -> Vec<AdbDeviceSummary> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("List of devices") || trimmed.starts_with('*')
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state_str) = parts.next() else {
            continue;
        };
        let state = match state_str {
            "device" => AdbConnectionState::Device,
            "unauthorized" => AdbConnectionState::Unauthorized,
            "offline" => AdbConnectionState::Offline,
            other => AdbConnectionState::Other(other.to_string()),
        };

        let mut product = None;
        let mut model = None;
        let mut device_codename = None;
        let mut transport_id = None;

        for token in parts {
            if let Some(v) = token.strip_prefix("product:") {
                product = Some(v.to_string());
            } else if let Some(v) = token.strip_prefix("model:") {
                model = Some(v.to_string());
            } else if let Some(v) = token.strip_prefix("device:") {
                device_codename = Some(v.to_string());
            } else if let Some(v) = token.strip_prefix("transport_id:") {
                transport_id = Some(v.to_string());
            }
        }

        devices.push(AdbDeviceSummary {
            serial: serial.to_string(),
            state,
            product,
            model,
            device_codename,
            transport_id,
        });
    }
    devices
}

fn parse_getprop(output: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('[')
            && let Some((key, val_part)) = rest.split_once("]: [")
            && let Some(val) = val_part.strip_suffix(']')
        {
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}

fn detect_os_flavor(
    props: &HashMap<String, String>,
    brand: &str,
    incremental: &str,
) -> (OsFlavor, String) {
    let brand_l = brand.to_lowercase();
    if let Some(mi_os) = props.get("ro.mi.os.version.name")
        && !mi_os.is_empty()
    {
        return (
            OsFlavor::HyperOS,
            format!("HyperOS {mi_os} ({incremental})"),
        );
    }
    if incremental.starts_with("OS")
        && (brand_l.contains("xiaomi") || brand_l.contains("redmi") || brand_l.contains("poco"))
    {
        return (OsFlavor::HyperOS, format!("HyperOS ({incremental})"));
    }
    if let Some(miui) = props.get("ro.miui.ui.version.name")
        && !miui.is_empty()
    {
        return (OsFlavor::Miui, format!("MIUI {miui} ({incremental})"));
    }
    if let Some(oneui) = props.get("ro.build.version.oneui")
        && !oneui.is_empty()
    {
        return (OsFlavor::OneUi, format!("Samsung One UI ({oneui})"));
    }
    if brand_l.contains("samsung") {
        return (OsFlavor::OneUi, format!("Samsung One UI ({incremental})"));
    }
    if brand_l.contains("infinix") || brand_l.contains("tecno") || brand_l.contains("itel") {
        let os = props
            .get("ro.os_product.version")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| incremental.to_string());
        return (OsFlavor::Transsion, format!("Transsion XOS/HiOS ({os})"));
    }
    if brand_l.contains("oppo") || brand_l.contains("realme") || brand_l.contains("oneplus") {
        return (
            OsFlavor::ColorOs,
            format!("ColorOS / OxygenOS ({incremental})"),
        );
    }
    if brand_l.contains("vivo") || brand_l.contains("iqoo") {
        return (
            OsFlavor::FuntouchOs,
            format!("Vivo Funtouch OS ({incremental})"),
        );
    }
    if brand_l.contains("motorola") || brand_l.contains("moto") {
        return (OsFlavor::Motorola, format!("Motorola ({incremental})"));
    }
    if brand_l.contains("nothing") {
        return (OsFlavor::Nothing, format!("Nothing OS ({incremental})"));
    }
    if brand_l.contains("google") {
        return (
            OsFlavor::StockAndroid,
            format!("Pixel / Stock ({incremental})"),
        );
    }
    (OsFlavor::Other, format!("{brand} ({incremental})"))
}

fn parse_users(output: &str) -> Vec<UserProfileInfo> {
    let mut users = Vec::new();
    for line in output.lines() {
        let t = line.trim();
        if let Some(start) = t.find("UserInfo{")
            && let Some(end) = t[start..].find('}')
        {
            let inner = &t[start + 9..start + end];
            let parts: Vec<&str> = inner.split(':').collect();
            if parts.len() >= 2
                && let Ok(id) = parts[0].parse::<u32>()
            {
                users.push(UserProfileInfo {
                    id,
                    name: parts[1].to_string(),
                    running: t.contains("running"),
                });
            }
        }
    }
    users
}

fn parse_df_avail_kb(output: &str) -> Option<u64> {
    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4
            && let Ok(avail) = cols[3].parse::<u64>()
        {
            return Some(avail);
        }
    }
    None
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `adb connect/pair` forwards the endpoint to the ADB server, so a leading `-`
/// would be parsed as an option rather than an address.
pub fn is_valid_host_port(s: &str) -> bool {
    if s.is_empty() || s.len() > 255 || s.starts_with('-') {
        return false;
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((host, port)) = s.rsplit_once(':') else {
        return false;
    };
    if host.is_empty() || port.is_empty() || port.len() > 5 {
        return false;
    }
    if !port.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let port_num: u32 = port.parse().unwrap_or(0);
    if port_num == 0 || port_num > 65535 {
        return false;
    }
    host.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

pub fn is_valid_pairing_code(code: &str) -> bool {
    let len = code.len();
    (len == 6 || len == 8) && code.chars().all(|c| c.is_ascii_digit())
}

/// Makes an arbitrary external string usable as one local path component.
/// Keeps normal ADB serials (`emulator-5554`, `192.168.1.5_5555`) and package
/// names (`com.example.app`) unchanged while neutralising separators, drive
/// prefixes, control characters and Windows-reserved trailing dots/spaces.
pub(crate) fn safe_path_segment(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if c == '/'
                || c == '\\'
                || c == ':'
                || c == '*'
                || c == '?'
                || c == '"'
                || c == '<'
                || c == '>'
                || c == '|'
                || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() || out == "." || out == ".." {
        "_".to_string()
    } else if is_windows_reserved_filename(&out) {
        format!("_{out}")
    } else {
        out
    }
}

/// Validates a record's stored APK backup directory against Slimdroid's own
/// backup root. Only a direct `<root>/<serial>/<package>` child is accepted.
/// When the stored path belongs to another computer (a hand-copied
/// `history.json`), the folder Slimdroid would have written locally for this
/// serial and package is used instead — but only if it exists, and the path
/// is derived locally rather than read from the record.
pub(crate) fn resolve_backup_apk_dir(
    backup_root: &Path,
    serial: &str,
    package: &str,
    stored: &Path,
) -> Option<PathBuf> {
    let depth = backup_root.components().count();
    if stored.starts_with(backup_root) && stored.components().count() == depth + 2 {
        return Some(stored.to_path_buf());
    }
    let local = backup_root
        .join(safe_path_segment(serial))
        .join(safe_path_segment(package));
    local.is_dir().then_some(local)
}

/// Maps a validated device media path into `root`, sanitising every segment so
/// a crafted filename can never escape the backup directory on any platform.
fn media_backup_destination(root: &Path, remote_path: &str) -> Option<PathBuf> {
    if !is_safe_media_path(remote_path) {
        return None;
    }
    let rel = remote_path
        .trim_start_matches("/sdcard/")
        .trim_start_matches("/storage/emulated/0/");
    let mut dest = root.to_path_buf();
    for seg in rel
        .split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
    {
        dest.push(safe_path_segment(seg));
    }
    if dest == root { None } else { Some(dest) }
}

/// One local media backup file paired with the device path it should return to.
/// `device_serial` is the serial folder name recorded under `media_backups/`.
#[derive(Debug, Clone)]
pub struct MediaRestoreItem {
    pub local_path: PathBuf,
    pub remote_path: String,
    pub size_bytes: u64,
}

/// Maps a local backup file back to its device path.
///
/// Layout written by `process_media_files` is always
/// `media_backups/<serial>/<timestamp>/<relative path under /sdcard>`; a backup
/// made with a different timestamp or an older layout still works because only
/// the path segments after the timestamp folder are treated as device-relative.
/// Returns `None` when the relative path is empty or contains a segment that
/// would be unsafe on the device (`..`, empty, control chars).
fn media_restore_remote_path(root: &Path, local_file: &Path) -> Option<String> {
    let rel = local_file.strip_prefix(root).ok()?;
    let mut parts = rel.components().filter_map(|c| c.as_os_str().to_str());
    // Skip the `<timestamp>` folder created by process_media_files.
    parts.next()?;
    let mut device_rel = String::new();
    for part in parts {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return None;
        }
        if part.chars().any(|c| c.is_control()) {
            return None;
        }
        if !device_rel.is_empty() {
            device_rel.push('/');
        }
        device_rel.push_str(part);
    }
    if device_rel.is_empty() {
        return None;
    }
    Some(format!("/sdcard/{device_rel}"))
}

/// Collects every regular file inside one device's media backup folder, sorted
/// by path, so the UI can show a stable list and restore an explicit subset.
/// Symlinks are skipped; files whose path cannot be mapped back to a safe
/// device path are excluded.
pub fn collect_media_restore_items(device_dir: &Path) -> Vec<MediaRestoreItem> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<MediaRestoreItem>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_symlink() {
                continue;
            }
            if p.is_dir() {
                walk(root, &p, out);
            } else if let Some(remote_path) = media_restore_remote_path(root, &p) {
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(MediaRestoreItem {
                    local_path: p,
                    remote_path,
                    size_bytes,
                });
            }
        }
    }
    let mut items = Vec::new();
    if device_dir.is_dir() && !device_dir.is_symlink() {
        walk(device_dir, device_dir, &mut items);
    }
    items.sort_by(|a, b| a.remote_path.cmp(&b.remote_path));
    items
}

/// Outcome of `restore_media_files`, mirroring `MediaCleanResult` so the UI can
/// report one consistent summary line.
#[derive(Debug, Clone)]
pub struct MediaRestoreResult {
    pub restored_count: usize,
    pub skipped_existing: usize,
    pub failed_count: usize,
    pub bytes_restored: u64,
    pub dry_run: bool,
}

pub fn is_safe_cache_delete_path(path: &str) -> bool {
    let p = path.trim();
    if p.contains("..") || p.chars().any(|c| c.is_control()) || p.contains('\\') {
        return false;
    }
    let rel = p
        .strip_prefix("/sdcard/")
        .or_else(|| p.strip_prefix("/storage/emulated/0/"));
    let Some(rel) = rel else {
        return false;
    };
    if rel.is_empty()
        || rel
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return false;
    }
    p.ends_with("/cache") || p.ends_with("/.thumbnails") || p.ends_with("/MIUI/debug_log")
}

pub fn is_safe_media_path(path: &str) -> bool {
    let p = path.trim();
    if p.contains("..") || p.chars().any(|c| c.is_control()) {
        return false;
    }
    if !(p.starts_with("/sdcard/") || p.starts_with("/storage/emulated/0/")) {
        return false;
    }
    let rel = p
        .strip_prefix("/sdcard/")
        .or_else(|| p.strip_prefix("/storage/emulated/0/"));
    let Some(rel) = rel else {
        return false;
    };
    if rel.is_empty()
        || rel
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return false;
    }
    !(p.starts_with("/sdcard/Android/data/")
        || p.starts_with("/sdcard/Android/obb/")
        || p.starts_with("/storage/emulated/0/Android/data/")
        || p.starts_with("/storage/emulated/0/Android/obb/"))
}

fn classify_cache_path(path: &str) -> (String, String) {
    if path.ends_with("/.thumbnails") {
        let parent = path
            .trim_start_matches("/sdcard/")
            .trim_end_matches("/.thumbnails");
        return (format!("Thumbnails ({parent})"), "Thumbnail Cache".into());
    }
    if path.ends_with("/MIUI/debug_log") {
        return ("MIUI / HyperOS Debug Logs".into(), "System Log".into());
    }
    if let Some(rest) = path.strip_prefix("/sdcard/Android/data/")
        && let Some(pkg) = rest.split('/').next()
    {
        let label = lookup_package_meta(pkg)
            .map(|m| m.label)
            .unwrap_or_else(|| pkg.rsplit('.').next().unwrap_or(pkg).to_string());
        return (format!("{label} ({pkg})"), "App External Cache".into());
    }
    (path.to_string(), "External Cache".into())
}

pub fn parse_proc_meminfo(output: &str) -> RamInfo {
    let mut info = RamInfo::default();
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(val_str) = parts.next() else {
            continue;
        };
        let Ok(kb) = val_str.parse::<u64>() else {
            continue;
        };
        match key {
            "MemTotal:" => info.total_kb = kb,
            "MemFree:" => info.free_kb = kb,
            "MemAvailable:" => info.available_kb = kb,
            "Cached:" => info.cached_kb = kb,
            "SwapTotal:" => info.swap_total_kb = kb,
            "SwapFree:" => info.swap_free_kb = kb,
            _ => {}
        }
    }
    if info.available_kb == 0 && info.free_kb > 0 {
        info.available_kb = info.free_kb.saturating_add(info.cached_kb);
    }
    info
}

pub fn is_protected_memory_process(pkg: &str) -> bool {
    if !pkg.contains('.') || !is_valid_package_name(pkg) {
        return true; // native/kernel daemons like system_server, surfaceflinger, adbd
    }
    if let Some(meta) = lookup_package_meta(pkg)
        && meta.safety.is_blocked()
    {
        return true;
    }
    matches!(
        pkg,
        "com.android.systemui"
            | "com.android.phone"
            | "com.android.settings"
            | "com.android.launcher3"
            | "com.google.android.gms"
            | "com.google.android.gsf"
            | "com.google.android.inputmethod.latin"
            | "com.miui.home"
            | "com.miui.securitycenter"
            | "com.xiaomi.finddevice"
            | "com.sec.android.app.launcher"
            | "com.oppo.launcher"
            | "com.bbk.launcher2"
            | "com.transsion.XOSLauncher"
            | "com.transsion.hilauncher"
    ) || pkg.starts_with("android.")
        || pkg.starts_with("com.android.providers.")
        || pkg.starts_with("com.qualcomm.")
        || pkg.starts_with("com.mediatek.")
        || pkg.starts_with("vendor.")
}

pub fn parse_ps_memory_processes(
    output: &str,
    known_packages: &[PackageEntry],
) -> Vec<RunningProcessInfo> {
    let pkg_lookup: HashMap<&str, &PackageEntry> = known_packages
        .iter()
        .map(|p| (p.package_name.as_str(), p))
        .collect();

    let mut agg: HashMap<String, (u64, usize)> = HashMap::new();
    for line in output.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        // Skip header (`PID RSS NAME`)
        let Ok(_pid) = cols[0].parse::<u32>() else {
            continue;
        };
        let Ok(rss_kb) = cols[1].parse::<u64>() else {
            continue;
        };
        if rss_kb < 4096 {
            continue; // ignore tiny < 4 MB daemons
        }
        let raw_name = cols[2].trim();
        if raw_name.starts_with('[') || raw_name.is_empty() {
            continue;
        }
        let base_pkg = raw_name.split(':').next().unwrap_or(raw_name).to_string();
        let entry = agg.entry(base_pkg).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(rss_kb);
        entry.1 += 1;
    }

    let mut list: Vec<RunningProcessInfo> = agg
        .into_iter()
        .map(|(pkg, (rss_kb, process_count))| {
            let entry_opt = pkg_lookup.get(pkg.as_str()).copied();
            let is_third_party = entry_opt.map(|e| !e.is_system).unwrap_or(false);
            let label = entry_opt
                .map(|e| e.display_label())
                .or_else(|| lookup_package_meta(&pkg).map(|m| m.label))
                .unwrap_or_else(|| pkg.rsplit('.').next().unwrap_or(&pkg).to_string());
            let is_system_protected = is_protected_memory_process(&pkg);
            RunningProcessInfo {
                package_name: pkg,
                label,
                rss_kb,
                process_count,
                is_system_protected,
                is_third_party,
            }
        })
        .collect();

    list.sort_by_key(|a| std::cmp::Reverse(a.rss_kb));
    list.truncate(80);
    list
}

pub fn parse_media_stat_output(output: &str) -> Vec<MediaFileEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut results = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Format: `size|atime|mtime|path` (splitn(4) preserves any `|` inside filenames!)
        let mut parts = trimmed.splitn(4, '|');
        let (Some(sz_s), Some(at_s), Some(mt_s), Some(path_s)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(size_bytes) = sz_s.trim().parse::<u64>() else {
            continue;
        };
        let last_access_epoch = at_s.trim().parse::<i64>().unwrap_or(0);
        let modified_epoch = mt_s.trim().parse::<i64>().unwrap_or(0);
        let path = path_s.trim().to_string();
        if path.is_empty() || !seen.insert(path.clone()) {
            continue;
        }

        let p = Path::new(&path);
        let file_name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path)
            .to_string();
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let kind = match ext.as_str() {
            "mp4" | "mkv" | "mov" | "avi" | "3gp" | "webm" | "m4v" => MediaKind::Video,
            "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "gif" => MediaKind::Image,
            _ => continue,
        };
        let folder_display = p
            .parent()
            .and_then(|d| d.to_str())
            .unwrap_or("/sdcard")
            .trim_start_matches("/sdcard/")
            .trim_start_matches("/storage/emulated/0/")
            .to_string();

        results.push(MediaFileEntry {
            path,
            file_name,
            folder_display,
            extension: ext.to_uppercase(),
            kind,
            size_bytes,
            last_access_epoch,
            modified_epoch,
        });
    }
    results
}

fn parse_df_data(output: &str) -> Option<StorageInfo> {
    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 5 {
            let pct = cols[4].trim_end_matches('%').parse::<u8>().unwrap_or(0);
            return Some(StorageInfo {
                size: cols[1].to_string(),
                used: cols[2].to_string(),
                available: cols[3].to_string(),
                use_percent: pct,
            });
        }
    }
    None
}

pub fn parse_pm_list_line(line: &str) -> Option<(String, String, Option<String>)> {
    let rest = line.trim().strip_prefix("package:")?;
    let (main_part, installer) = if let Some((left, inst_part)) = rest.split_once("installer=") {
        let inst = inst_part.trim();
        let inst_opt = if inst.is_empty() || inst == "null" {
            None
        } else {
            Some(inst.to_string())
        };
        (left.trim(), inst_opt)
    } else {
        (rest.trim(), None)
    };

    let (apk_path, pkg) = main_part.rsplit_once('=')?;
    if !is_valid_package_name(pkg) {
        return None;
    }
    Some((apk_path.to_string(), pkg.to_string(), installer))
}

fn enrich_from_dumpsys_packages(dump: &str, map: &mut BTreeMap<String, PackageEntry>) {
    let active_section = dump
        .split("\nHidden system packages:")
        .next()
        .unwrap_or(dump);

    let mut current_pkg: Option<String> = None;
    let mut in_user0 = false;

    for line in active_section.lines() {
        if let Some(rest) = line.strip_prefix("  Package [") {
            if let Some((pkg, _)) = rest.split_once(']') {
                current_pkg = Some(pkg.to_string());
                in_user0 = false;
            }
            continue;
        }
        let Some(pkg) = current_pkg.as_deref() else {
            continue;
        };
        let Some(entry) = map.get_mut(pkg) else {
            continue;
        };

        let trimmed = line.trim();
        if let Some(flags) = trimmed.strip_prefix("flags=[") {
            if flags.contains("IS_GAME") {
                entry.is_game_flag = true;
            }
        } else if let Some(cat) = trimmed.strip_prefix("category=") {
            if cat.trim() == "0" {
                entry.is_game_flag = true;
            }
        } else if let Some(inst) = trimmed.strip_prefix("installerPackageName=") {
            let v = inst.trim();
            if entry.installer.is_none() && !v.is_empty() && v != "null" {
                entry.installer = Some(v.to_string());
            }
        } else if trimmed.starts_with("User 0:") {
            in_user0 = true;
        } else if trimmed.starts_with("User ") {
            in_user0 = false;
        } else if in_user0 && let Some(ts) = trimmed.strip_prefix("firstInstallTime=") {
            entry.first_install_time = Some(ts.trim().to_string());
        }
    }
}

fn enrich_from_usagestats(usage: &str, map: &mut BTreeMap<String, PackageEntry>) {
    let u0 = usage.split("\nuser=999").next().unwrap_or(usage);
    let Some(idx) = u0.find("In-memory yearly stats") else {
        return;
    };
    let section = &u0[idx..];

    for line in section.lines() {
        if let Some(p_idx) = line.find("package=") {
            let rest = &line[p_idx + 8..];
            let pkg = rest.split_whitespace().next().unwrap_or("");
            let Some(entry) = map.get_mut(pkg) else {
                continue;
            };
            if let Some(lc) = extract_attr(line, "appLaunchCount=")
                && let Ok(n) = lc.parse::<u32>()
                && n > entry.launch_count
            {
                entry.launch_count = n;
            }
            if let Some(lt) = extract_quoted_attr(line, "lastTimeUsed=\"")
                && !lt.starts_with("1970")
            {
                let replace = entry
                    .last_used
                    .as_deref()
                    .map(|cur| lt > cur)
                    .unwrap_or(true);
                if replace {
                    entry.last_used = Some(lt.to_string());
                }
            }
        }
    }
}

fn is_safe_shell_path(p: &str) -> bool {
    !p.is_empty()
        && p.starts_with('/')
        && !p.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '\'' | '"' | ';' | '|' | '&' | '$' | '`' | '\\')
        })
}

/// Keeps the preview cache bounded: names start with a sortable timestamp, so
/// dropping everything after the newest `keep` entries never grows unbounded.
fn prune_preview_dir(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
        .collect();
    names.sort();
    if names.len() <= keep {
        return;
    }
    let excess = names.len() - keep;
    for name in names.into_iter().take(excess) {
        let _ = fs::remove_file(dir.join(name));
    }
}

pub fn parse_du_sk_output(output: &str) -> HashMap<String, u64> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        if let (Some(kb_str), Some(path_part)) = (parts.next(), parts.next())
            && let Ok(kb) = kb_str.trim().parse::<u64>()
        {
            let path = path_part.trim();
            if !path.is_empty() {
                map.insert(path.to_string(), kb.saturating_mul(1024));
            }
        }
    }
    map
}

pub fn parse_stat_bytes_output(output: &str) -> HashMap<String, u64> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((size_str, path_part)) = trimmed.split_once(' ')
            && let Ok(bytes) = size_str.trim().parse::<u64>()
        {
            let path = path_part.trim();
            if !path.is_empty() {
                map.insert(path.to_string(), bytes);
            }
        }
    }
    map
}

fn extract_attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let idx = line.find(key)?;
    line[idx + key.len()..].split_whitespace().next()
}

fn extract_quoted_attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pm_list_with_base64_padding_and_installer() {
        let line = "package:/data/app/~~FRLi0Fav-AcZ6_5IXdKsdg==/com.nebula.mahjongtile-uXxL2wTVGlfsGF_nJOLSqw==/base.apk=com.nebula.mahjongtile  installer=com.xiaomi.mipicks";
        let (path, pkg, inst) = parse_pm_list_line(line).unwrap();
        assert_eq!(pkg, "com.nebula.mahjongtile");
        assert_eq!(inst.as_deref(), Some("com.xiaomi.mipicks"));
        assert!(path.ends_with("/base.apk"));
    }

    #[test]
    fn parses_usb_and_wireless_adb_devices() {
        let out = "List of devices attached\n597DYL7X5DYDTGNZ device usb:1-1 product:aristotle_id model:2306EPN60G device:aristotle transport_id:6\n192.168.1.45:37891 device model:Infinix_X6833\nABCD1234 unauthorized\n";
        let devs = parse_adb_devices(out);
        assert_eq!(devs.len(), 3);
        assert!(!devs[0].is_wireless());
        assert!(devs[1].is_wireless());
        assert!(devs[1].display_name().contains("[Wi-Fi]"));
        assert_eq!(devs[2].state, AdbConnectionState::Unauthorized);
    }

    #[test]
    fn detects_transsion_and_hyperos_flavors() {
        let mut p = HashMap::new();
        p.insert("ro.mi.os.version.name".into(), "OS3.0".into());
        let (fl, _) = detect_os_flavor(&p, "Xiaomi", "OS3.0.301.0.WMFIDXM");
        assert_eq!(fl, OsFlavor::HyperOS);

        let p2 = HashMap::new();
        let (fl2, _) = detect_os_flavor(&p2, "Infinix", "X6833-V123");
        assert_eq!(fl2, OsFlavor::Transsion);
    }

    #[test]
    fn parses_du_sk_and_stat_apk_sizes() {
        let du_out = "114479\t/data/app/~~abc==/com.demo.game-xyz==\n908532\t/data/app/~~def==/com.big.app-123==\n";
        let du_map = parse_du_sk_output(du_out);
        assert_eq!(
            du_map.get("/data/app/~~abc==/com.demo.game-xyz=="),
            Some(&(114479 * 1024))
        );
        assert_eq!(
            du_map.get("/data/app/~~def==/com.big.app-123=="),
            Some(&(908532 * 1024))
        );

        let stat_out = "42543297 /product/app/MiBrowser/MiBrowser.apk\n";
        let stat_map = parse_stat_bytes_output(stat_out);
        assert_eq!(
            stat_map.get("/product/app/MiBrowser/MiBrowser.apk"),
            Some(&42543297)
        );
        assert_eq!(crate::models::format_bytes(42543297), "40.6 MB");
        assert_eq!(crate::models::format_bytes(0), "—");
    }

    #[test]
    fn parses_meminfo_ps_and_protects_critical_processes() {
        let mem = "MemTotal: 8000000 kB\nMemFree: 200000 kB\nMemAvailable: 3000000 kB\nCached: 2500000 kB\nSwapTotal: 4000000 kB\nSwapFree: 3500000 kB\n";
        let ram = parse_proc_meminfo(mem);
        assert_eq!(ram.total_kb, 8_000_000);
        assert_eq!(ram.used_kb(), 5_000_000);
        assert_eq!(ram.used_percent(), 63);

        let ps = "  PID   RSS NAME\n 2655 515304 system_server\n 6797 473884 com.instagram.barcelona\n 6799 20000 com.instagram.barcelona:push\n 4044 224624 com.android.systemui\n";
        let procs = parse_ps_memory_processes(ps, &[]);
        assert_eq!(procs.len(), 3);
        assert!(procs[0].is_system_protected); // system_server
        assert_eq!(procs[1].package_name, "com.instagram.barcelona");
        assert_eq!(procs[1].rss_kb, 493_884);
        assert_eq!(procs[1].process_count, 2);
        assert!(!procs[1].is_system_protected);
        assert!(procs[2].is_system_protected); // systemui
    }

    #[test]
    fn parses_media_stat_and_enforces_cache_path_guard() {
        let raw = "13037560|1767741325|1767741339|/sdcard/DCIM/Camera/clip 01.mp4\n2643195|1758479414|1758479413|/sdcard/Pictures/photo.JPG\n";
        let items = parse_media_stat_output(raw);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].kind, MediaKind::Video);
        assert_eq!(items[0].file_name, "clip 01.mp4");
        assert_eq!(items[0].folder_display, "DCIM/Camera");
        assert_eq!(items[0].last_access_epoch, 1767741325);
        assert_eq!(items[1].kind, MediaKind::Image);
        assert_eq!(items[1].extension, "JPG");

        assert!(is_safe_cache_delete_path(
            "/sdcard/Android/data/com.google.android.apps.maps/cache"
        ));
        assert!(is_safe_cache_delete_path("/sdcard/DCIM/.thumbnails"));
        assert!(!is_safe_cache_delete_path("/sdcard/DCIM/Camera"));
        assert!(!is_safe_cache_delete_path("/sdcard/../system/cache"));
        assert!(is_safe_media_path("/sdcard/DCIM/Camera/clip 01.mp4"));
        assert!(!is_safe_media_path(
            "/storage/emulated/0/Android/data/com.demo/files/a.mp4"
        ));
        assert!(!is_safe_media_path(
            "/storage/emulated/0/Android/obb/com.demo/a.obb"
        ));
        assert!(!is_safe_media_path("/factory/secret.mp4"));
    }

    #[test]
    fn path_sanitisers_block_traversal_and_platform_separators() {
        assert_eq!(safe_path_segment("emulator-5554"), "emulator-5554");
        assert_eq!(safe_path_segment("com.demo.app"), "com.demo.app");
        assert_eq!(safe_path_segment("../../etc"), ".._.._etc");
        assert_eq!(safe_path_segment("C:\\evil"), "C__evil");
        assert_eq!(safe_path_segment("name. "), "name");
        assert_eq!(safe_path_segment(""), "_");

        let root = Path::new("/tmp/backups");
        let dest = media_backup_destination(root, "/sdcard/DCIM/Camera/clip 01.mp4")
            .expect("valid media path");
        assert!(dest.starts_with(root));
        assert_eq!(dest, root.join("DCIM").join("Camera").join("clip 01.mp4"));
        assert!(media_backup_destination(root, "/sdcard/../etc/passwd").is_none());
        assert_eq!(safe_path_segment("CON"), "_CON");
        assert_eq!(safe_path_segment("nul.txt"), "_nul.txt");
    }

    #[test]
    fn resolve_backup_apk_dir_accepts_own_root_and_falls_back_locally() {
        let root = std::env::temp_dir().join("slimdroid_test_resolve_backup_dir");
        let _ = fs::remove_dir_all(&root);
        let in_root = root.join("SER1").join("com.demo.app");
        fs::create_dir_all(&in_root).unwrap();
        // A path that is already a direct child of the backup root is used as-is.
        assert_eq!(
            resolve_backup_apk_dir(&root, "SER1", "com.demo.app", &in_root),
            Some(in_root.clone())
        );
        // A foreign absolute path falls back to the locally derived folder,
        // which exists here.
        let foreign = Path::new(
            "C:\\Users\\Other\\AppData\\Roaming\\Slimdroid\\apk_backups\\SER1\\com.demo.app",
        );
        assert_eq!(
            resolve_backup_apk_dir(&root, "SER1", "com.demo.app", foreign),
            Some(in_root.clone())
        );
        // A foreign path with no matching local folder is still refused.
        assert_eq!(
            resolve_backup_apk_dir(&root, "SER1", "com.gone.app", foreign),
            None
        );
        // ...and so is a folder deeper than `<root>/<serial>/<package>`.
        let too_deep = root.join("SER1").join("com.demo.app").join("nested");
        fs::create_dir_all(&too_deep).unwrap();
        assert_eq!(
            resolve_backup_apk_dir(&root, "SER9", "com.other.app", &too_deep),
            None
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn media_restore_remote_path_round_trips_backup_layout() {
        let root = Path::new("/tmp/media_backups/SER1");
        let local = root
            .join("20260101_120000")
            .join("DCIM")
            .join("Camera")
            .join("clip 01.mp4");
        assert_eq!(
            media_restore_remote_path(root, &local).as_deref(),
            Some("/sdcard/DCIM/Camera/clip 01.mp4")
        );
        // A file directly in the device folder has no relative path -> refused.
        assert!(media_restore_remote_path(root, &root.join("loose.bin")).is_none());
        // Files outside the device backup root are never mapped.
        assert!(media_restore_remote_path(root, Path::new("/etc/passwd")).is_none());
        // A crafted `..` segment in the path is rejected.
        let bad = root.join("20260101_120000").join("..").join("evil.jpg");
        assert!(media_restore_remote_path(root, &bad).is_none());
    }

    #[test]
    fn collect_media_restore_items_skips_symlinks_and_sorts() {
        let dir = std::env::temp_dir().join("slimdroid_test_media_restore_items");
        let _ = fs::remove_dir_all(&dir);
        let stamp = dir.join("20260101_120000");
        fs::create_dir_all(stamp.join("DCIM")).unwrap();
        fs::write(stamp.join("DCIM/b.jpg"), b"bb").unwrap();
        fs::write(stamp.join("a.jpg"), b"a").unwrap();
        let items = collect_media_restore_items(&dir);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].remote_path, "/sdcard/DCIM/b.jpg");
        assert_eq!(items[1].remote_path, "/sdcard/a.jpg");
        assert_eq!(items[0].size_bytes, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_malformed_package_names_from_untrusted_sources() {
        assert!(
            parse_pm_list_line(
                "package:/data/app/x/base.apk=com.demo.app  installer=com.android.vending"
            )
            .is_some()
        );
        assert!(
            parse_pm_list_line("package:/data/app/x/base.apk=com.demo;rm -rf /sdcard").is_none()
        );
        assert!(
            parse_pm_list_line("package:/data/app/x/base.apk=com.demo.app; touch /tmp/pwned")
                .is_none()
        );
        assert!(!is_protected_memory_process("com.demo.app"));
        assert!(!is_protected_memory_process("com.instagram.barcelona"));
        assert!(is_protected_memory_process("com.demo.app; reboot"));
        assert!(is_protected_memory_process("system_server"));
    }

    #[test]
    fn preview_cache_is_pruned_to_newest_entries() {
        let dir = std::env::temp_dir().join("slimdroid_test_preview_prune");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..25 {
            fs::write(dir.join(format!("202601{i:02}_000000_000__a.jpg")), b"x").unwrap();
        }
        prune_preview_dir(&dir, 20);
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left.len(), 20);
        assert!(left[0].starts_with("20260105_"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wireless_endpoints_reject_options_and_bad_ports() {
        assert!(is_valid_host_port("192.168.1.5:5555"));
        assert!(is_valid_host_port("phone.local:37891"));
        assert!(is_valid_host_port("[fe80::1]:5555"));
        assert!(!is_valid_host_port("-s"));
        assert!(!is_valid_host_port("--pair"));
        assert!(!is_valid_host_port("192.168.1.5"));
        assert!(!is_valid_host_port("192.168.1.5:0"));
        assert!(!is_valid_host_port("192.168.1.5:99999"));
        assert!(!is_valid_host_port("192.168.1.5:55a5"));
        assert!(!is_valid_host_port("host:5555; rm -rf /"));
        assert!(is_valid_pairing_code("123456"));
        assert!(is_valid_pairing_code("12345678"));
        assert!(!is_valid_pairing_code("12345"));
        assert!(!is_valid_pairing_code("-12345"));
    }

    #[test]
    fn media_guard_rejects_control_chars_and_empty_segments() {
        assert!(is_safe_media_path("/sdcard/DCIM/Camera/photo.jpg"));
        assert!(!is_safe_media_path("/sdcard/DCIM//photo.jpg"));
        assert!(!is_safe_media_path("/sdcard/"));
        assert!(!is_safe_media_path("/sdcard/DCIM/photo.jpg\nrm -rf /"));
        assert!(!is_safe_media_path("/sdcard/DCIM/./photo.jpg"));
        assert!(!is_safe_media_path("/sdcard/Android/data/com.demo/a.mp4"));
    }
}
