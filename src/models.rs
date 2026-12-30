use crate::i18n::{Language, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Case-insensitive AND search: every whitespace-separated token of `query`
/// must appear in `haystack`. An empty or blank query matches everything.
/// Shared by the UI search boxes so they all follow the same rule.
pub fn matches_all_tokens(haystack: &str, query: &str) -> bool {
    let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    if tokens.is_empty() {
        return true;
    }
    let haystack = haystack.to_lowercase();
    tokens.iter().all(|tok| haystack.contains(tok.as_str()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: Language,
    pub dark_mode: bool,
    pub auto_backup_apk: bool,
    pub auto_backup_media: bool,
    pub include_usage_stats: bool,
    pub auto_watch_usb: bool,
    pub auto_check_updates: bool,
    pub dismissed_update_tag: Option<String>,
    pub last_update_check_epoch: i64,
    pub custom_adb_path: Option<String>,
    /// Packages the user explicitly shielded from bulk debloat, presets and
    /// single-package uninstall/disable actions. Restoring is always allowed.
    pub protected_packages: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::Id,
            dark_mode: true,
            auto_backup_apk: true,
            auto_backup_media: true,
            include_usage_stats: true,
            auto_watch_usb: true,
            auto_check_updates: true,
            dismissed_update_tag: None,
            last_update_check_epoch: 0,
            custom_adb_path: None,
            protected_packages: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn is_package_protected(&self, package_name: &str) -> bool {
        self.protected_packages.iter().any(|p| p == package_name)
    }

    /// Removes one package from the protection list and returns whether it was
    /// present. The list stays sanitised afterwards so a later save cannot
    /// persist an invalid or duplicate entry.
    pub fn unprotect_package(&mut self, package_name: &str) -> bool {
        let before = self.protected_packages.len();
        self.protected_packages.retain(|p| p != package_name);
        before != self.protected_packages.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdbConnectionState {
    Device,
    Unauthorized,
    Offline,
    Other(String),
}

impl AdbConnectionState {
    pub fn label(&self) -> &str {
        match self {
            Self::Device => "Authorized",
            Self::Unauthorized => "Unauthorized",
            Self::Offline => "Offline",
            Self::Other(s) => s.as_str(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdbDeviceSummary {
    pub serial: String,
    pub state: AdbConnectionState,
    pub product: Option<String>,
    pub model: Option<String>,
    pub device_codename: Option<String>,
    pub transport_id: Option<String>,
}

impl AdbDeviceSummary {
    pub fn display_name(&self) -> String {
        let wireless = if self.serial.contains(':') {
            " [Wi-Fi]"
        } else {
            ""
        };
        match (&self.model, &self.device_codename) {
            (Some(m), Some(d)) => format!("{m} ({d}){wireless} [{}]", self.serial),
            (Some(m), None) => format!("{m}{wireless} [{}]", self.serial),
            _ => format!("{}{wireless}", self.serial),
        }
    }

    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':')
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityStatus {
    Supported,
    Partial,
    Unsupported,
}

impl CompatibilityStatus {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Supported => tr(
                lang,
                "SUPPORTED — Siap Debloat Penuh",
                "SUPPORTED — Ready for Full Debloat",
            ),
            Self::Partial => tr(
                lang,
                "PARTIAL — Support dengan Catatan",
                "PARTIAL — Supported with Notes",
            ),
            Self::Unsupported => tr(
                lang,
                "NOT READY — Belum Support / Terblokir",
                "NOT READY — Not Ready / Blocked",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckLevel {
    Pass,
    Warn,
    Fail,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckItem {
    pub title: String,
    pub level: CheckLevel,
    pub detail: String,
    pub fix_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileInfo {
    pub id: u32,
    pub name: String,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageInfo {
    pub size: String,
    pub used: String,
    pub available: String,
    pub use_percent: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OsFlavor {
    HyperOS,
    Miui,
    OneUi,
    ColorOs,
    FuntouchOs,
    Transsion,
    Motorola,
    Nothing,
    StockAndroid,
    Other,
}

impl OsFlavor {
    pub fn label(self) -> &'static str {
        match self {
            Self::HyperOS => "Xiaomi HyperOS",
            Self::Miui => "Xiaomi MIUI",
            Self::OneUi => "Samsung One UI",
            Self::ColorOs => "Oppo / Realme / OnePlus (ColorOS)",
            Self::FuntouchOs => "Vivo / iQOO (Funtouch OS)",
            Self::Transsion => "Infinix / Tecno / Itel (XOS / HiOS)",
            Self::Motorola => "Motorola MyUX / Hello UI",
            Self::Nothing => "Nothing OS",
            Self::StockAndroid => "Google Pixel / Stock Android",
            Self::Other => "Android OEM",
        }
    }

    pub fn brand_key(self) -> &'static str {
        match self {
            Self::HyperOS | Self::Miui => "xiaomi",
            Self::OneUi => "samsung",
            Self::ColorOs => "oppo",
            Self::FuntouchOs => "vivo",
            Self::Transsion => "transsion",
            Self::Motorola => "motorola",
            Self::Nothing => "nothing",
            Self::StockAndroid => "google",
            Self::Other => "generic",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub serial: String,
    pub connection_state: AdbConnectionState,
    pub manufacturer: String,
    pub brand: String,
    pub model: String,
    pub device_codename: String,
    pub product_name: String,
    pub android_version: String,
    pub sdk_int: u32,
    pub build_incremental: String,
    pub os_flavor: OsFlavor,
    pub os_display: String,
    pub bootloader_state: String,
    pub users: Vec<UserProfileInfo>,
    pub storage: Option<StorageInfo>,
    pub mdm_detected: bool,
    pub can_restore_existing: bool,
    pub compatibility: CompatibilityStatus,
    pub checks: Vec<CheckItem>,
}

impl DeviceInfo {
    pub fn friendly_title(&self) -> String {
        if self.brand.is_empty() && self.model.is_empty() {
            self.serial.clone()
        } else if self
            .model
            .to_lowercase()
            .starts_with(&self.brand.to_lowercase())
        {
            self.model.clone()
        } else {
            format!("{} {}", self.brand, self.model)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SafetyTier {
    Safe,
    Recommended,
    Caution,
    Unknown,
    Critical,
}

impl SafetyTier {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Safe => tr(lang, "Aman", "Safe"),
            Self::Recommended => tr(lang, "Disarankan", "Recommended"),
            Self::Caution => tr(lang, "Hati-hati", "Caution"),
            Self::Unknown => tr(lang, "User / Lainnya", "User / Other"),
            Self::Critical => tr(lang, "Kritis (Blokir)", "Critical (Locked)"),
        }
    }

    pub fn is_blocked(self) -> bool {
        matches!(self, Self::Critical)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PackageCategory {
    Game,
    AdsAndTelemetry,
    StoreAndAutoInstall,
    OemBloat,
    PartnerBloat,
    GoogleOptional,
    MicrosoftOptional,
    SystemCore,
    UserApp,
}

impl PackageCategory {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Game => "Game",
            Self::AdsAndTelemetry => tr(lang, "Iklan & Telemetry", "Ads & Telemetry"),
            Self::StoreAndAutoInstall => tr(lang, "Store / Auto-Install", "Store / Auto-Install"),
            Self::OemBloat => "OEM Bloat",
            Self::PartnerBloat => tr(lang, "Partner Preinstall", "Partner Preinstall"),
            Self::GoogleOptional => tr(lang, "Google Opsional", "Google Optional"),
            Self::MicrosoftOptional => tr(lang, "Microsoft Opsional", "Microsoft Optional"),
            Self::SystemCore => tr(lang, "Sistem Inti", "Core System"),
            Self::UserApp => tr(lang, "Aplikasi User", "User App"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownPackageMeta {
    pub package_name: String,
    pub label: String,
    pub category: PackageCategory,
    pub safety: SafetyTier,
    pub description: String,
    #[serde(default)]
    pub from_uad: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageEntry {
    pub package_name: String,
    pub apk_path: String,
    #[serde(default)]
    pub apk_size_bytes: u64,
    pub is_system: bool,
    pub is_installed_u0: bool,
    pub is_disabled: bool,
    pub installer: Option<String>,
    pub first_install_time: Option<String>,
    pub last_used: Option<String>,
    pub launch_count: u32,
    pub is_game_flag: bool,
    pub known_meta: Option<KnownPackageMeta>,
    pub auto_flag_reason: Option<String>,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes == 0 {
        "—".to_string()
    } else if (bytes as f64) < MB {
        format!("{:.0} KB", (bytes as f64 / KB).max(1.0))
    } else if (bytes as f64) < GB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.2} GB", bytes as f64 / GB)
    }
}

/// Android package names and remote shell identifiers must never contain shell
/// metacharacters. ADB forwards `shell` arguments through the device's `sh`,
/// so this strict allowlist is what keeps package names from being reinterpreted
/// as commands when an imported preset or backup supplies them.
pub fn is_valid_package_name(pkg: &str) -> bool {
    if pkg.is_empty() || pkg.len() > 255 {
        return false;
    }
    if pkg == "android" {
        return true;
    }
    let mut segments = 0usize;
    for seg in pkg.split('.') {
        segments += 1;
        if seg.is_empty() {
            return false;
        }
        if !seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    segments >= 2
}

/// Upper bound on user-protected package entries kept in `settings.json`.
pub const MAX_PROTECTED_PACKAGES: usize = 500;

/// Normalises a user-supplied protection list: trims entries, drops anything
/// that is not a valid Android package name, removes duplicates and caps the
/// size so a corrupted settings file cannot bloat memory or the UI.
pub fn sanitize_protected_packages(list: &[String]) -> Vec<String> {
    let mut seen = BTreeMap::new();
    for raw in list {
        if seen.len() >= MAX_PROTECTED_PACKAGES {
            break;
        }
        let trimmed = raw.trim();
        if is_valid_package_name(trimmed) {
            seen.insert(trimmed.to_string(), ());
        }
    }
    seen.into_keys().collect()
}

/// Windows refuses to create files whose stem is a reserved DOS device name
/// (`CON`, `NUL`, `COM1`, ...), so sanitised path components must avoid them.
pub fn is_windows_reserved_filename(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.as_bytes()[3].is_ascii_digit()
        && stem.as_bytes()[3] != b'0'
}

impl PackageEntry {
    pub fn effective_safety(&self) -> SafetyTier {
        if let Some(meta) = &self.known_meta {
            return meta.safety;
        }
        if self.auto_flag_reason.is_some() && !self.is_system {
            return SafetyTier::Safe;
        }
        if self.is_system && self.is_overlay_or_apex() {
            return SafetyTier::Critical;
        }
        SafetyTier::Unknown
    }

    pub fn effective_category(&self) -> PackageCategory {
        if let Some(meta) = &self.known_meta {
            return meta.category;
        }
        if self.is_game_detected() {
            return PackageCategory::Game;
        }
        if self.is_system {
            PackageCategory::SystemCore
        } else {
            PackageCategory::UserApp
        }
    }

    pub fn is_bulk_selectable(&self, protected: &[String]) -> bool {
        self.is_installed_u0
            && !self.effective_safety().is_blocked()
            && !protected.iter().any(|name| name == &self.package_name)
    }

    pub fn display_label(&self) -> String {
        if let Some(meta) = &self.known_meta {
            return meta.label.clone();
        }
        self.package_name
            .rsplit('.')
            .next()
            .unwrap_or(&self.package_name)
            .to_string()
    }

    pub fn description(&self) -> String {
        if let Some(meta) = &self.known_meta {
            return meta.description.clone();
        }
        if let Some(reason) = &self.auto_flag_reason {
            return reason.clone();
        }
        if self.is_system {
            format!("System package ({})", self.apk_path)
        } else {
            match &self.installer {
                Some(inst) => format!("3rd-party app (installer: {inst})"),
                None => "3rd-party / sideloaded app".to_string(),
            }
        }
    }

    pub fn is_overlay_or_apex(&self) -> bool {
        self.apk_path.contains("/overlay/")
            || self.apk_path.starts_with("/apex/")
            || self.package_name == "android"
            || self.package_name.contains(".overlay")
    }

    pub fn is_game_detected(&self) -> bool {
        if let Some(meta) = &self.known_meta
            && matches!(meta.category, PackageCategory::Game)
        {
            return true;
        }
        self.is_game_flag || self.auto_flag_reason.is_some()
    }

    /// Multi-word AND search over the fields the Packages table shows:
    /// package id, label, description, installer and APK path.
    ///
    /// Every whitespace-separated token must appear somewhere; an empty query
    /// matches everything. This keeps "xiaomi game" working for typing habits
    /// that do not match the field order exactly.
    pub fn matches_search(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {} {}",
            self.package_name,
            self.display_label(),
            self.description(),
            self.installer.as_deref().unwrap_or(""),
            self.apk_path,
        );
        matches_all_tokens(&haystack, query)
    }

    pub fn status_badge(&self, lang: Language) -> &'static str {
        if !self.is_installed_u0 {
            "Uninstalled"
        } else if self.is_disabled {
            "Disabled"
        } else {
            tr(lang, "Aktif", "Active")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DebloatAction {
    UninstallUser0,
    Disable,
    Enable,
    RestoreExisting,
}

impl DebloatAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::UninstallUser0 => "Debloat (Uninstall)",
            Self::Disable => "Disable",
            Self::Enable => "Enable",
            Self::RestoreExisting => "Restore",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub target_brands: Vec<String>,
    pub packages: Vec<String>,
    pub include_auto_detected_games: bool,
    pub is_custom: bool,
}

impl Preset {
    pub fn matches_brand(&self, brand_key: &str) -> bool {
        self.target_brands
            .iter()
            .any(|b| b == "all" || b == brand_key)
    }

    /// Case-insensitive multi-word (AND) search over the preset's identity,
    /// description and the packages it lists. Empty query matches everything;
    /// every whitespace-separated token must appear somewhere in the preset.
    pub fn matches_search(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.name,
            self.subtitle,
            self.description,
            self.packages.join(" ")
        );
        matches_all_tokens(&haystack, query)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetExportFile {
    pub format: String,
    pub app: String,
    pub exported_at: String,
    pub preset: Preset,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResultRecord {
    pub package_name: String,
    pub label: String,
    pub action: DebloatAction,
    pub success: bool,
    pub raw_output: String,
    pub is_system: bool,
    pub restored: bool,
    #[serde(default)]
    pub backup_apk_dir: Option<String>,
    #[serde(default)]
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebloatSession {
    pub id: String,
    pub timestamp: String,
    pub preset_name: Option<String>,
    pub dry_run: bool,
    pub results: Vec<ActionResultRecord>,
}

impl DebloatSession {
    /// Returns the successful uninstall/disable records of this session that
    /// can be undone, skipping dry runs and records already restored.
    pub fn undo_records(&self) -> Vec<ActionResultRecord> {
        if self.dry_run {
            return Vec::new();
        }
        self.results
            .iter()
            .filter(|r| {
                r.success
                    && !r.restored
                    && matches!(
                        r.action,
                        DebloatAction::UninstallUser0 | DebloatAction::Disable
                    )
            })
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceHistory {
    pub serial: String,
    pub brand: String,
    pub model: String,
    pub device_codename: String,
    pub os_display: String,
    pub android_version: String,
    pub first_seen: String,
    pub last_seen: String,
    pub initial_package_count: usize,
    pub initial_packages_snapshot: Vec<String>,
    pub sessions: Vec<DebloatSession>,
}

impl DeviceHistory {
    /// Case-insensitive match used by the History master-list search box.
    /// Empty query matches everything. Covers serial, brand, model, OS display
    /// and codename, plus session preset names and declined package ids so the
    /// user can answer "which phone did I remove com.foo from?"
    pub fn matches_search(&self, query: &str) -> bool {
        // One haystack per device covers identity, session preset names and the
        // packages touched in sessions, so multi-word queries can mix fields
        // ("redmi game" = brand + package) while every token still must match.
        let mut haystack = format!(
            "{} {} {} {} {} {}",
            self.serial,
            self.brand,
            self.model,
            self.os_display,
            self.device_codename,
            self.android_version,
        );
        for sess in &self.sessions {
            if let Some(p) = &sess.preset_name {
                haystack.push(' ');
                haystack.push_str(p);
            }
            for r in &sess.results {
                haystack.push(' ');
                haystack.push_str(&r.package_name);
                haystack.push(' ');
                haystack.push_str(&r.label);
            }
        }
        matches_all_tokens(&haystack, query)
    }
    pub fn active_debloated_packages(&self) -> Vec<ActionResultRecord> {
        let mut latest: BTreeMap<String, ActionResultRecord> = BTreeMap::new();
        for session in &self.sessions {
            if session.dry_run {
                continue;
            }
            for rec in &session.results {
                if !rec.success {
                    continue;
                }
                match rec.action {
                    DebloatAction::UninstallUser0 | DebloatAction::Disable => {
                        let mut copy = rec.clone();
                        copy.restored = false;
                        latest.insert(rec.package_name.clone(), copy);
                    }
                    DebloatAction::RestoreExisting | DebloatAction::Enable => {
                        if let Some(existing) = latest.get_mut(&rec.package_name) {
                            existing.restored = true;
                        }
                    }
                }
            }
        }
        latest.into_values().filter(|r| !r.restored).collect()
    }

    pub fn total_sessions_executed(&self) -> usize {
        self.sessions.iter().filter(|s| !s.dry_run).count()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryStore {
    pub version: u32,
    pub devices: BTreeMap<String, DeviceHistory>,
    pub custom_presets: Vec<Preset>,
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self {
            version: 1,
            devices: BTreeMap::new(),
            custom_presets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdateCheckInfo {
    pub current_version: String,
    pub latest_tag: String,
    pub release_name: String,
    pub release_notes: String,
    pub published_at: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub asset_size_bytes: u64,
    pub is_newer: bool,
}

#[derive(Debug, Clone)]
pub struct BackupImportSummary {
    pub devices_merged: usize,
    pub presets_added: usize,
    pub apk_files_restored: usize,
    /// Media files extracted under `media_backups/` (only present when the
    /// archive was created with media included).
    pub media_files_restored: usize,
    /// Normalised protected-package list recovered from `settings.json` in the
    /// archive. The caller merges it into the live settings after a successful
    /// import so the backup's safety guard survives a move to a new computer.
    pub protected_packages: Vec<String>,
}

// ==================== DEVICE TOOLS (CACHE / MEMORY / MEDIA) ====================

#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub path: String,
    pub label: String,
    pub category: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CacheScanReport {
    pub storage: Option<StorageInfo>,
    pub external_caches: Vec<CacheEntry>,
    pub total_external_bytes: u64,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct RamInfo {
    pub total_kb: u64,
    pub available_kb: u64,
    pub free_kb: u64,
    pub cached_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
}

impl RamInfo {
    pub fn used_kb(&self) -> u64 {
        self.total_kb.saturating_sub(self.available_kb)
    }

    pub fn used_percent(&self) -> u8 {
        if self.total_kb == 0 {
            return 0;
        }
        ((self.used_kb() as f64 / self.total_kb as f64) * 100.0).round() as u8
    }
}

#[derive(Debug, Clone)]
pub struct RunningProcessInfo {
    pub package_name: String,
    pub label: String,
    pub rss_kb: u64,
    pub process_count: usize,
    pub is_system_protected: bool,
    pub is_third_party: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryScanReport {
    pub ram: RamInfo,
    pub processes: Vec<RunningProcessInfo>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
}

impl MediaKind {
    pub fn short_badge(self, lang: Language) -> &'static str {
        match self {
            Self::Image => tr(lang, "FOTO", "IMAGE"),
            Self::Video => "VIDEO",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MediaFileEntry {
    pub path: String,
    pub file_name: String,
    pub folder_display: String,
    pub extension: String,
    pub kind: MediaKind,
    pub size_bytes: u64,
    /// Last access timestamp in UNIX seconds (`stat %X`), falls back to `mtime` if zero.
    pub last_access_epoch: i64,
    /// Last modified timestamp in UNIX seconds (`stat %Y`).
    pub modified_epoch: i64,
}

impl MediaFileEntry {
    pub fn effective_access_epoch(&self) -> i64 {
        if self.last_access_epoch > 0 {
            self.last_access_epoch
        } else {
            self.modified_epoch
        }
    }

    /// Multi-word AND search over file name, folder, extension and full path.
    /// Empty query matches everything.
    pub fn matches_search(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.file_name, self.folder_display, self.extension, self.path
        );
        matches_all_tokens(&haystack, query)
    }
}

#[derive(Debug, Clone)]
pub struct MediaCleanResult {
    pub backed_up_count: usize,
    pub deleted_count: usize,
    pub failed_count: usize,
    pub bytes_reclaimed: u64,
    pub backup_root_dir: Option<String>,
    pub dry_run: bool,
}

pub fn format_epoch_date(epoch_secs: i64) -> String {
    use chrono::{Local, TimeZone};
    if epoch_secs <= 0 {
        return "—".to_string();
    }
    match Local.timestamp_opt(epoch_secs, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "—".to_string(),
    }
}

pub fn format_relative_age(epoch_secs: i64, now_secs: i64, lang: Language) -> String {
    if epoch_secs <= 0 {
        return tr(lang, "Tidak diketahui", "Unknown").to_string();
    }
    let diff = now_secs.saturating_sub(epoch_secs);
    if diff < 3600 {
        let mins = (diff / 60).max(1);
        match lang {
            Language::Id => format!("{mins} mnt lalu"),
            Language::En => format!("{mins}m ago"),
        }
    } else if diff < 86_400 {
        let hrs = diff / 3600;
        match lang {
            Language::Id => format!("{hrs} jam lalu"),
            Language::En => format!("{hrs}h ago"),
        }
    } else {
        let days = diff / 86_400;
        if days == 1 {
            tr(lang, "Kemarin", "Yesterday").to_string()
        } else if days < 60 {
            match lang {
                Language::Id => format!("{days} hari lalu"),
                Language::En => format!("{days}d ago"),
            }
        } else if days < 365 {
            let months = days / 30;
            match lang {
                Language::Id => format!("{months} bln lalu ({days} hr)"),
                Language::En => format!("{months}mo ago ({days}d)"),
            }
        } else {
            let years = days / 365;
            match lang {
                Language::Id => format!(">{years} thn lalu ({days} hr)"),
                Language::En => format!(">{years}y ago ({days}d)"),
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompletionSummary {
    pub device_title: String,
    pub os_display: String,
    pub preset_name: String,
    pub dry_run: bool,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub backed_up_apks: usize,
    pub bytes_freed: u64,
    pub duration_ms: u128,
    pub packages: Vec<String>,
}

impl CompletionSummary {
    pub fn share_text(&self, lang: Language) -> String {
        let mode = if self.dry_run { " [Dry Run]" } else { "" };
        let space_part = if self.bytes_freed > 0 {
            format!(
                " • ~{} {}",
                format_bytes(self.bytes_freed),
                tr(lang, "dibebaskan", "freed")
            )
        } else {
            String::new()
        };
        match lang {
            Language::Id => format!(
                "Slimdroid Debloat Selesai{mode}\nHP: {} ({})\nPreset: {}\nHasil: {}/{} paket berhasil ({} backup APK{space_part}) dalam {:.1} detik\nRepo: https://github.com/mulqizamzam/slimdroid",
                self.device_title,
                self.os_display,
                self.preset_name,
                self.succeeded,
                self.total,
                self.backed_up_apks,
                self.duration_ms as f64 / 1000.0
            ),
            Language::En => format!(
                "Slimdroid Debloat Complete{mode}\nDevice: {} ({})\nPreset: {}\nResult: {}/{} packages succeeded ({} APK backups{space_part}) in {:.1}s\nRepo: https://github.com/mulqizamzam/slimdroid",
                self.device_title,
                self.os_display,
                self.preset_name,
                self.succeeded,
                self.total,
                self.backed_up_apks,
                self.duration_ms as f64 / 1000.0
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_name_validator_rejects_shell_and_path_input() {
        assert!(is_valid_package_name("com.example.app"));
        assert!(is_valid_package_name("com.transsion.XOSLauncher"));
        assert!(is_valid_package_name("android"));
        assert!(is_valid_package_name(
            "com.google.android.trichromelibrary_1234567890"
        ));
        assert!(!is_valid_package_name(""));
        assert!(!is_valid_package_name("android."));
        assert!(!is_valid_package_name(".com.example"));
        assert!(!is_valid_package_name("com..example"));
        assert!(!is_valid_package_name("single"));
        assert!(!is_valid_package_name("com.example; rm -rf /sdcard"));
        assert!(!is_valid_package_name("com.example`id`"));
        assert!(!is_valid_package_name("com.example/../../etc"));
        assert!(!is_valid_package_name(&"a".repeat(256)));
    }

    #[test]
    fn windows_reserved_filename_detection() {
        assert!(is_windows_reserved_filename("CON"));
        assert!(is_windows_reserved_filename("nul.txt"));
        assert!(is_windows_reserved_filename("COM1.log"));
        assert!(is_windows_reserved_filename("LPT9"));
        assert!(!is_windows_reserved_filename("COM0"));
        assert!(!is_windows_reserved_filename("console.txt"));
        assert!(!is_windows_reserved_filename("com.example.app"));
    }

    #[test]
    fn bulk_selectable_skips_blocked_protected_and_uninstalled() {
        let entry = |name: &str| PackageEntry {
            package_name: name.to_string(),
            apk_path: String::new(),
            apk_size_bytes: 0,
            is_system: false,
            is_installed_u0: true,
            is_disabled: false,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: false,
            known_meta: None,
            auto_flag_reason: None,
        };
        let normal = entry("com.demo.app");
        assert!(normal.is_bulk_selectable(&[]));
        assert!(!normal.is_bulk_selectable(&["com.demo.app".to_string()]));

        let mut uninstalled = entry("com.demo.gone");
        uninstalled.is_installed_u0 = false;
        assert!(!uninstalled.is_bulk_selectable(&[]));

        let mut critical = entry("com.android.systemui");
        critical.known_meta = Some(KnownPackageMeta {
            package_name: "com.android.systemui".into(),
            label: "System UI".into(),
            category: PackageCategory::SystemCore,
            safety: SafetyTier::Critical,
            description: String::new(),
            from_uad: false,
        });
        assert!(!critical.is_bulk_selectable(&[]));
    }

    #[test]
    fn protected_packages_are_sanitised_and_deduplicated() {
        let input = vec![
            "  com.example.keep  ".to_string(),
            "com.example.keep".to_string(),
            "com.example.second".to_string(),
            "bad; rm -rf".to_string(),
            "".to_string(),
            "single".to_string(),
        ];
        let out = sanitize_protected_packages(&input);
        assert_eq!(out, vec!["com.example.keep", "com.example.second"]);
    }

    #[test]
    fn protected_packages_are_capped() {
        let input: Vec<String> = (0..MAX_PROTECTED_PACKAGES + 25)
            .map(|i| format!("com.example.pkg{i}"))
            .collect();
        let out = sanitize_protected_packages(&input);
        assert_eq!(out.len(), MAX_PROTECTED_PACKAGES);
    }

    #[test]
    fn old_settings_without_protected_field_load_cleanly() {
        let legacy = r#"{
            "language": "En",
            "dark_mode": false,
            "auto_backup_apk": true,
            "auto_backup_media": true,
            "include_usage_stats": true,
            "auto_watch_usb": true,
            "auto_check_updates": false
        }"#;
        let settings: AppSettings = serde_json::from_str(legacy).expect("legacy settings");
        assert!(settings.protected_packages.is_empty());
        assert!(!settings.is_package_protected("com.example.keep"));
    }

    #[test]
    fn preset_search_matches_name_description_and_packages() {
        let p = Preset {
            id: "builtin_x".into(),
            name: "Xiaomi Clean".into(),
            subtitle: "Safe bloat".into(),
            description: "Removes GetApps and Game Center".into(),
            target_brands: vec!["xiaomi".into()],
            packages: vec!["com.xiaomi.glgm".into()],
            include_auto_detected_games: false,
            is_custom: false,
        };
        assert!(p.matches_search(""));
        assert!(p.matches_search("  "));
        assert!(p.matches_search("xiaomi"));
        assert!(p.matches_search("GETAPPS"));
        assert!(p.matches_search("glgm"));
        assert!(!p.matches_search("samsung"));
    }

    #[test]
    fn preset_search_requires_every_token() {
        let preset = Preset {
            id: "t".into(),
            name: "Xiaomi Clean Work".into(),
            subtitle: "For work phones".into(),
            description: "Removes ads and game center".into(),
            target_brands: vec!["xiaomi".into()],
            packages: vec!["com.xiaomi.glgm".into(), "com.miui.ads".into()],
            include_auto_detected_games: false,
            is_custom: false,
        };
        assert!(preset.matches_search("xiaomi clean"));
        assert!(preset.matches_search("GAME ads"));
        assert!(preset.matches_search("xiaomi com.miui.ads"));
        assert!(!preset.matches_search("xiaomi samsung"));
        assert!(preset.matches_search(""));
        assert!(preset.matches_search("   "));
    }

    #[test]
    fn matches_all_tokens_is_and_and_case_insensitive() {
        assert!(matches_all_tokens("Xiaomi HyperOS 2.0", ""));
        assert!(matches_all_tokens("Xiaomi HyperOS 2.0", "   "));
        assert!(matches_all_tokens("Xiaomi HyperOS 2.0", "xiaomi hyperos"));
        assert!(matches_all_tokens("Xiaomi HyperOS 2.0", "HYPEROS 2.0"));
        assert!(!matches_all_tokens("Xiaomi HyperOS 2.0", "xiaomi samsung"));
    }

    #[test]
    fn media_search_requires_every_token_and_is_case_insensitive() {
        let m = MediaFileEntry {
            path: "/storage/emulated/0/DCIM/Camera/VID_2026.mp4".into(),
            file_name: "VID_2026.mp4".into(),
            folder_display: "DCIM/Camera".into(),
            extension: "mp4".into(),
            kind: MediaKind::Video,
            size_bytes: 1024,
            last_access_epoch: 0,
            modified_epoch: 0,
        };
        assert!(m.matches_search(""));
        assert!(m.matches_search("vid"));
        assert!(m.matches_search("dcim mp4"));
        assert!(m.matches_search("CAMERA 2026"));
        assert!(!m.matches_search("dcim jpg"));
    }

    #[test]
    fn unprotect_package_removes_one_entry_only() {
        let mut s = AppSettings {
            protected_packages: vec!["com.a".into(), "com.b".into()],
            ..Default::default()
        };
        assert!(s.unprotect_package("com.a"));
        assert_eq!(s.protected_packages, vec!["com.b".to_string()]);
        assert!(!s.is_package_protected("com.a"));
        assert!(!s.unprotect_package("com.a"));
        assert!(s.is_package_protected("com.b"));
    }

    #[test]
    fn package_search_requires_every_token_and_is_case_insensitive() {
        let pkg = PackageEntry {
            package_name: "com.xiaomi.glgm".into(),
            apk_path: "/product/app/GameCenter/GameCenter.apk".into(),
            apk_size_bytes: 0,
            is_system: true,
            is_installed_u0: true,
            is_disabled: false,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: true,
            known_meta: None,
            auto_flag_reason: None,
        };
        assert!(pkg.matches_search(""));
        assert!(pkg.matches_search("   "));
        assert!(pkg.matches_search("glgm"));
        assert!(pkg.matches_search("XIAOMI game"));
        assert!(pkg.matches_search("com.xiaomi product"));
        assert!(!pkg.matches_search("xiaomi samsung"));
        assert!(!pkg.matches_search("com.samsung"));
    }

    #[test]
    fn device_history_search_matches_identity_fields() {
        let dev = DeviceHistory {
            serial: "SER-ABC123".into(),
            brand: "Xiaomi".into(),
            model: "Redmi Note 13".into(),
            device_codename: "sapphire".into(),
            os_display: "HyperOS 2.0".into(),
            android_version: "15".into(),
            first_seen: "2026-12-29".into(),
            last_seen: "2026-12-29".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![],
        };
        assert!(dev.matches_search(""));
        assert!(dev.matches_search("   "));
        assert!(dev.matches_search("abc123"));
        assert!(dev.matches_search("redmi"));
        assert!(dev.matches_search("SAPPHIRE"));
        assert!(dev.matches_search("hyperos"));
        assert!(dev.matches_search("xiaomi"));
        assert!(!dev.matches_search("samsung"));
    }

    #[test]
    fn device_history_search_matches_sessions_and_packages() {
        let dev = DeviceHistory {
            serial: "SER-PKG".into(),
            brand: "Xiaomi".into(),
            model: "Redmi Note 13".into(),
            device_codename: "sapphire".into(),
            os_display: "HyperOS 2.0".into(),
            android_version: "15".into(),
            first_seen: "2026-12-29".into(),
            last_seen: "2026-12-29".into(),
            initial_package_count: 0,
            initial_packages_snapshot: vec![],
            sessions: vec![crate::models::DebloatSession {
                id: "s1".into(),
                timestamp: "2026-12-29 10:00".into(),
                preset_name: Some("Xiaomi Clean Work".into()),
                dry_run: false,
                results: vec![crate::models::ActionResultRecord {
                    package_name: "com.xiaomi.glgm".into(),
                    label: "Game Center".into(),
                    action: crate::models::DebloatAction::UninstallUser0,
                    success: true,
                    raw_output: "Success".into(),
                    is_system: true,
                    restored: false,
                    backup_apk_dir: None,
                    size_bytes: 0,
                }],
            }],
        };
        assert!(dev.matches_search("clean work"));
        // Multi-word queries can mix identity and session fields (AND).
        assert!(dev.matches_search("redmi clean"));
        assert!(dev.matches_search("xiaomi game center"));
        assert!(!dev.matches_search("redmi samsung"));
        assert!(dev.matches_search("com.xiaomi.glgm"));
        assert!(dev.matches_search("game center"));
        assert!(!dev.matches_search("com.samsung.bixby"));
    }

    #[test]
    fn session_undo_records_skip_dry_run_and_restored() {
        let rec =
            |name: &str, action: DebloatAction, success: bool, restored: bool| ActionResultRecord {
                package_name: name.to_string(),
                label: name.to_string(),
                action,
                success,
                raw_output: String::new(),
                is_system: false,
                restored,
                backup_apk_dir: None,
                size_bytes: 0,
            };
        let session = DebloatSession {
            id: "s1".into(),
            timestamp: "t".into(),
            preset_name: None,
            dry_run: false,
            results: vec![
                rec("com.example.a", DebloatAction::UninstallUser0, true, false),
                rec("com.example.b", DebloatAction::Disable, true, false),
                rec("com.example.c", DebloatAction::UninstallUser0, false, false),
                rec("com.example.d", DebloatAction::UninstallUser0, true, true),
                rec("com.example.e", DebloatAction::Enable, true, false),
            ],
        };
        let undo: Vec<String> = session
            .undo_records()
            .into_iter()
            .map(|r| r.package_name)
            .collect();
        assert_eq!(undo, vec!["com.example.a", "com.example.b"]);

        let dry = DebloatSession {
            dry_run: true,
            ..session
        };
        assert!(dry.undo_records().is_empty());
    }
}
