use crate::adb::{
    AdbClient, MediaRestoreItem, MediaRestoreResult, collect_media_restore_items,
    open_file_default, reveal_in_file_manager,
};
use crate::history::{
    BackupOverview, delete_apk_backup, delete_media_backup, duplicate_preset_as_custom,
    export_full_backup_zip_opts, import_full_backup_zip, load_history, load_settings,
    record_session, remove_device_from_history, remove_session_from_history, save_custom_preset,
    save_history, save_settings, scan_backup_overview, upsert_device_snapshot, write_console_log,
};
use crate::i18n::{Language, tr};
use crate::models::{
    ActionResultRecord, AdbDeviceSummary, AppSettings, CacheScanReport, CompletionSummary,
    DebloatAction, DeviceInfo, HistoryStore, KnownPackageMeta, MediaCleanResult, MediaFileEntry,
    MemoryScanReport, PackageEntry, Preset, RamInfo, UpdateCheckInfo, format_bytes,
    is_valid_package_name, sanitize_protected_packages,
};
use crate::network::{
    APP_VERSION, check_latest_github_release, download_official_platform_tools,
    download_release_asset, load_cached_uad_database, sync_uad_database,
};
use crate::presets::{builtin_presets, import_preset_from_file, resolve_preset_matches_excluding};
use crate::ui::{
    ThemeColors, ToolIconKind, about_view, apply_pro_theme, badge, brand_emblem, compat_colors,
    device_view, history_view, kpi_card, packages_view, paint_mini_icon, presets_view,
    primary_button, status_dot, tool_icon, tools_view, wizard_bar,
};
use chrono::Local;
use egui::{Color32, CornerRadius, Frame, Margin, ProgressBar, RichText, ScrollArea, Stroke};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    DeviceCheck,
    Presets,
    Packages,
    History,
    Tools,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsSubTab {
    Cache,
    Memory,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKindFilter {
    All,
    VideoOnly,
    ImageOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaSort {
    Largest,
    OldestAccess,
    NewestAccess,
    NameAsc,
}

impl MediaSort {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Largest => tr(lang, "Terbesar (Ukuran)", "Largest Size"),
            Self::OldestAccess => tr(lang, "Terlama Diakses", "Oldest Accessed"),
            Self::NewestAccess => tr(lang, "Terbaru Diakses", "Recently Accessed"),
            Self::NameAsc => tr(lang, "Nama A-Z", "Name A-Z"),
        }
    }
}

pub struct PendingMediaModal {
    pub files: Vec<MediaFileEntry>,
    pub backup_to_pc: bool,
    pub delete_from_phone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutSubTab {
    AboutAndCredits,
    SupportedDevices,
    Changelog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetFilterMode {
    RecommendedForDevice,
    All,
    CustomOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFilter {
    All,
    GamesAndAuto,
    SafeBloat,
    Caution,
    System,
    ThirdParty,
    DebloatedOrDisabled,
    Selected,
    Protected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbGuideBrand {
    Xiaomi,
    Samsung,
    OppoRealme,
    VivoIqoo,
    InfinixTecno,
    PixelStock,
}

impl UsbGuideBrand {
    pub fn label(self) -> &'static str {
        match self {
            Self::Xiaomi => "Xiaomi / HyperOS",
            Self::Samsung => "Samsung",
            Self::OppoRealme => "Oppo / Realme",
            Self::VivoIqoo => "Vivo / iQOO",
            Self::InfinixTecno => "Infinix / Tecno / Itel",
            Self::PixelStock => "Pixel / Stock",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageSort {
    Safety,
    Largest,
    NameAsc,
    MostUsed,
    LeastUsed,
}

impl PackageSort {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Safety => tr(lang, "Keamanan", "Safety"),
            Self::Largest => tr(lang, "Terbesar (Ukuran)", "Largest Size"),
            Self::NameAsc => tr(lang, "Nama A-Z", "Name A-Z"),
            Self::MostUsed => tr(lang, "Sering Dipakai", "Most Used"),
            Self::LeastUsed => tr(lang, "Jarang Dipakai", "Least Used"),
        }
    }
}

pub struct PendingActionModal {
    pub title: String,
    pub preset_name: Option<String>,
    pub action: DebloatAction,
    pub packages: Vec<String>,
}

/// Backup folder the user asked to delete; confirmed inside a modal before any
/// filesystem mutation happens.
#[derive(Debug, Clone)]
pub enum PendingBackupDelete {
    Apk {
        serial: String,
        package_name: String,
        size_bytes: u64,
    },
    Media {
        device_dir: String,
        size_bytes: u64,
    },
}

enum WorkerEvent {
    FullRefreshDone {
        adb_version: Result<String, String>,
        devices: Result<Vec<AdbDeviceSummary>, String>,
        selected_serial: Option<String>,
        device_info: Option<Box<DeviceInfo>>,
        packages: Result<Vec<PackageEntry>, String>,
    },
    HotplugCheckResult(Vec<AdbDeviceSummary>),
    AdbDownloadDone(Result<String, String>),
    UadSyncDone(Result<(HashMap<String, KnownPackageMeta>, usize), String>),
    UpdateCheckDone {
        silent: bool,
        res: Result<UpdateCheckInfo, String>,
    },
    UpdateDownloadDone(Result<PathBuf, String>),
    WirelessResult(Result<String, String>),
    ActionFinished {
        serial: String,
        preset_name: Option<String>,
        dry_run: bool,
        duration_ms: u128,
        results: Vec<ActionResultRecord>,
    },
    CacheScanDone(Result<CacheScanReport, String>),
    CacheCleanDone {
        freed_bytes: u64,
        dry_run: bool,
        message: String,
    },
    MemoryScanDone(Result<MemoryScanReport, String>),
    MemoryCleanDone {
        before: RamInfo,
        after: RamInfo,
        dry_run: bool,
        message: String,
    },
    MediaScanDone(Result<Vec<MediaFileEntry>, String>),
    MediaPreviewReady(Result<PathBuf, String>),
    MediaProcessDone(Result<MediaCleanResult, String>),
    MediaRestoreDone(Result<MediaRestoreResult, String>),
    LogLine(String),
}

pub struct Slimdroid {
    pub active_tab: ActiveTab,
    pub settings: AppSettings,
    pub adb: AdbClient,
    pub adb_path_input: String,
    pub adb_version_text: String,

    pub devices: Vec<AdbDeviceSummary>,
    pub selected_serial: Option<String>,
    pub active_device_info: Option<DeviceInfo>,
    pub packages: Vec<PackageEntry>,
    pub uad_db: HashMap<String, KnownPackageMeta>,

    pub hide_overlays_and_apex: bool,
    pub dry_run: bool,

    // Top Quick Debloat Wizard
    pub wizard_expanded: bool,
    pub wizard_focused_step: Option<usize>,
    pub wizard_preset_id: String,

    // Wireless ADB & USB Guide modals
    pub show_wireless_modal: bool,
    pub wireless_connect_addr: String,
    pub wireless_pair_addr: String,
    pub wireless_pair_code: String,
    pub show_usb_guide_modal: bool,
    pub usb_guide_brand: UsbGuideBrand,

    // Presets & Packages UI state
    pub preset_filter: PresetFilterMode,
    /// Free-text filter over preset name, description and package list.
    pub preset_search: String,
    pub show_import_preset_bar: bool,
    pub import_preset_path: String,
    pub package_filter: PackageFilter,
    pub package_sort: PackageSort,
    pub search_query: String,
    pub selected_packages: BTreeSet<String>,
    pub show_save_preset_bar: bool,
    pub new_preset_name: String,

    pub history: HistoryStore,
    pub selected_history_serial: Option<String>,
    /// Filter text for the History saved-device master list (serial, brand,
    /// model, OS or codename).
    pub history_search: String,
    pub show_import_backup_bar: bool,
    pub import_backup_path: String,

    // Tools tab state (Cache / Memory / Large Media Cleaner)
    pub tools_subtab: ToolsSubTab,
    pub cache_report: Option<CacheScanReport>,
    pub cache_auto_scanned: bool,
    pub selected_cache_paths: BTreeSet<String>,
    pub last_cache_freed_bytes: Option<u64>,
    pub last_cache_message: Option<String>,
    pub memory_report: Option<MemoryScanReport>,
    pub memory_auto_scanned: bool,
    pub selected_memory_pkgs: BTreeSet<String>,
    pub last_memory_delta_kb: Option<i64>,
    pub last_memory_message: Option<String>,
    pub media_files: Vec<MediaFileEntry>,
    pub media_scanned: bool,
    pub media_min_mb: u64,
    pub media_kind_filter: MediaKindFilter,
    pub media_sort: MediaSort,
    pub media_search: String,
    pub selected_media_paths: BTreeSet<String>,
    pub pending_media_modal: Option<PendingMediaModal>,
    pub last_media_result: Option<MediaCleanResult>,
    /// Files recovered from one device's media backup, and the chosen subset.
    pub media_restore_device: Option<String>,
    pub media_restore_items: Vec<MediaRestoreItem>,
    pub selected_media_restore: BTreeSet<String>,
    pub pending_media_restore_confirm: bool,
    pub last_media_restore_result: Option<MediaRestoreResult>,

    // About & Info + Auto-Update state
    pub about_subtab: AboutSubTab,
    pub supported_search_query: String,
    pub update_check_status: Option<Result<UpdateCheckInfo, String>>,
    pub show_update_modal: bool,
    pub hide_update_banner_session: bool,

    // Backup Manager (APK + media backups)
    pub show_backup_manager: bool,
    pub backup_overview: Option<BackupOverview>,
    /// Search filter for the Backup Manager lists (serial, package or device).
    pub backup_search: String,
    pub pending_delete_backup: Option<PendingBackupDelete>,
    /// Custom preset awaiting explicit deletion confirmation: (id, name).
    pub pending_delete_preset: Option<(String, String)>,
    /// Saved session awaiting deletion confirmation: (serial, session_id, timestamp).
    pub pending_delete_session: Option<(String, String, String)>,
    /// Device profile the user asked to forget; confirmed inside a modal first.
    pub pending_forget_device: Option<String>,

    pub pending_modal: Option<PendingActionModal>,
    pub completion_summary: Option<CompletionSummary>,
    pub toast: Option<(String, Color32)>,
    pub show_console: bool,
    pub logs: Vec<String>,
    /// Multi-word AND filter applied to the console drawer only.
    pub console_filter: String,

    preset_match_cache: HashMap<String, Vec<String>>,
    busy_message: Option<String>,
    hotplug_in_flight: bool,
    last_hotplug_poll: Instant,
    startup_at: Instant,
    update_check_in_flight: bool,
    last_auto_update_attempt: Option<Instant>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

/// Maps a `Ctrl+1`..`Ctrl+6` index to the navigation tab it activates.
/// Kept as a free function so the mapping is unit-testable without an egui UI.
fn tab_for_shortcut(digit: u8) -> Option<ActiveTab> {
    match digit {
        1 => Some(ActiveTab::DeviceCheck),
        2 => Some(ActiveTab::Presets),
        3 => Some(ActiveTab::Packages),
        4 => Some(ActiveTab::History),
        5 => Some(ActiveTab::Tools),
        6 => Some(ActiveTab::About),
        _ => None,
    }
}

/// Result of planning a "Retry Failed" run: the actions that may execute now,
/// the count of failed packages missing from the current scan, and the count
/// skipped because the user protected them.
struct RetryPlan {
    queue: Vec<(PackageEntry, DebloatAction)>,
    missing: usize,
    protected: usize,
}

/// Decides which failed records may be retried against the current scan.
///
/// Protection and bootloop guards are enforced again when the action runs, so
/// this simply drops anything it cannot look up or that the user protected.
fn plan_failed_retry(
    records: &[ActionResultRecord],
    packages: &[PackageEntry],
    protected: &[String],
) -> RetryPlan {
    let mut queue = Vec::new();
    let mut missing = 0usize;
    let mut protected_count = 0usize;
    for rec in records {
        let Some(entry) = packages.iter().find(|p| p.package_name == rec.package_name) else {
            missing += 1;
            continue;
        };
        let guarded = matches!(
            rec.action,
            DebloatAction::UninstallUser0 | DebloatAction::Disable
        ) && protected.iter().any(|p| p == &rec.package_name);
        if guarded {
            protected_count += 1;
            continue;
        }
        queue.push((entry.clone(), rec.action));
    }
    RetryPlan {
        queue,
        missing,
        protected: protected_count,
    }
}

impl Slimdroid {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = load_settings();
        apply_pro_theme(&cc.egui_ctx, settings.dark_mode);

        let adb = AdbClient::detect_default(settings.custom_adb_path.as_deref());
        let adb_path_input = adb.binary.clone();
        let history = load_history();
        let uad_db = load_cached_uad_database();
        let (tx, rx) = mpsc::channel();

        let mut app = Self {
            active_tab: ActiveTab::DeviceCheck,
            settings,
            adb,
            adb_path_input,
            adb_version_text: "Checking ADB...".into(),
            devices: Vec::new(),
            selected_serial: None,
            active_device_info: None,
            packages: Vec::new(),
            uad_db,
            hide_overlays_and_apex: true,
            dry_run: false,
            wizard_expanded: true,
            wizard_focused_step: None,
            wizard_preset_id: String::new(),
            show_wireless_modal: false,
            wireless_connect_addr: String::new(),
            wireless_pair_addr: String::new(),
            wireless_pair_code: String::new(),
            show_usb_guide_modal: false,
            usb_guide_brand: UsbGuideBrand::Xiaomi,
            preset_filter: PresetFilterMode::RecommendedForDevice,
            preset_search: String::new(),
            show_import_preset_bar: false,
            import_preset_path: String::new(),
            package_filter: PackageFilter::All,
            package_sort: PackageSort::Safety,
            search_query: String::new(),
            selected_packages: BTreeSet::new(),
            show_save_preset_bar: false,
            new_preset_name: String::new(),
            history,
            selected_history_serial: None,
            history_search: String::new(),
            show_import_backup_bar: false,
            import_backup_path: String::new(),
            tools_subtab: ToolsSubTab::Cache,
            cache_report: None,
            cache_auto_scanned: false,
            selected_cache_paths: BTreeSet::new(),
            last_cache_freed_bytes: None,
            last_cache_message: None,
            memory_report: None,
            memory_auto_scanned: false,
            selected_memory_pkgs: BTreeSet::new(),
            last_memory_delta_kb: None,
            last_memory_message: None,
            media_files: Vec::new(),
            media_scanned: false,
            media_min_mb: 1,
            media_kind_filter: MediaKindFilter::All,
            media_sort: MediaSort::Largest,
            media_search: String::new(),
            selected_media_paths: BTreeSet::new(),
            pending_media_modal: None,
            last_media_result: None,
            about_subtab: AboutSubTab::AboutAndCredits,
            supported_search_query: String::new(),
            update_check_status: None,
            show_update_modal: false,
            hide_update_banner_session: false,
            show_backup_manager: false,
            backup_overview: None,
            backup_search: String::new(),
            pending_delete_backup: None,
            pending_delete_preset: None,
            pending_delete_session: None,
            media_restore_device: None,
            media_restore_items: Vec::new(),
            selected_media_restore: BTreeSet::new(),
            pending_media_restore_confirm: false,
            last_media_restore_result: None,
            pending_forget_device: None,
            pending_modal: None,
            completion_summary: None,
            toast: None,
            show_console: false,
            logs: Vec::new(),
            console_filter: String::new(),
            preset_match_cache: HashMap::new(),
            busy_message: None,
            hotplug_in_flight: false,
            last_hotplug_poll: Instant::now(),
            startup_at: Instant::now(),
            update_check_in_flight: false,
            last_auto_update_attempt: None,
            tx,
            rx,
        };

        if !app.uad_db.is_empty() {
            let n = app.uad_db.len();
            app.log(format!(
                "Loaded cached UAD-ng community database ({n} packages)."
            ));
        }
        app.log(format!(
            "Slimdroid v{APP_VERSION} ready. Scanning connected Android devices..."
        ));
        app.trigger_full_refresh();
        app
    }

    pub fn colors(&self) -> ThemeColors {
        ThemeColors::from_dark(self.settings.dark_mode)
    }

    pub fn is_busy(&self) -> bool {
        self.busy_message.is_some()
    }

    pub fn persist_settings(&mut self) {
        if let Err(e) = save_settings(&self.settings) {
            self.log(format!("Settings save failed: {e}"));
            let c = self.colors();
            self.toast = Some((
                tr(
                    self.settings.language,
                    "Gagal menyimpan pengaturan",
                    "Failed to save settings",
                )
                .to_string(),
                c.red,
            ));
        }
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let ts = Local::now().format("%H:%M:%S");
        self.logs.push(format!("[{ts}] {}", msg.into()));
        if self.logs.len() > 300 {
            let excess = self.logs.len() - 300;
            self.logs.drain(0..excess);
        }
    }

    pub fn all_presets(&self) -> Vec<Preset> {
        let mut list = builtin_presets();
        list.extend(self.history.custom_presets.clone());
        list
    }

    /// Toggles the user protection flag of one package, persists settings and
    /// rebuilds the preset cache so presets immediately stop offering it.
    pub fn toggle_protected_package(&mut self, pkg: &str) {
        if !is_valid_package_name(pkg) {
            return;
        }
        let was_protected = self.settings.is_package_protected(pkg);
        if was_protected {
            self.settings.unprotect_package(pkg);
        } else {
            self.settings.protected_packages.push(pkg.to_string());
            self.settings.protected_packages =
                sanitize_protected_packages(&self.settings.protected_packages);
            self.selected_packages.remove(pkg);
        }
        let lang = self.settings.language;
        let c = self.colors();
        self.persist_settings();
        self.rebuild_preset_cache();
        if was_protected {
            self.log(format!("Protection removed: {pkg}"));
            self.toast = Some((
                tr(lang, "Proteksi dilepas", "Protection removed").to_string(),
                c.blue,
            ));
        } else {
            self.log(format!("Package protected: {pkg}"));
            self.toast = Some((
                tr(lang, "Paket dilindungi", "Package protected").to_string(),
                c.green,
            ));
        }
    }

    pub fn clear_protected_packages(&mut self) {
        if self.settings.protected_packages.is_empty() {
            return;
        }
        self.settings.protected_packages.clear();
        let lang = self.settings.language;
        let c = self.colors();
        self.persist_settings();
        self.rebuild_preset_cache();
        self.log("All package protections cleared".to_string());
        self.toast = Some((
            tr(lang, "Semua proteksi dihapus", "All protection cleared").to_string(),
            c.blue,
        ));
    }

    pub fn recommended_presets_for_active_device(&self) -> Vec<Preset> {
        let brand_key = self
            .active_device_info
            .as_ref()
            .map(|d| d.os_flavor.brand_key())
            .unwrap_or("all");
        let list: Vec<Preset> = self
            .all_presets()
            .into_iter()
            .filter(|p| brand_key == "all" || p.matches_brand(brand_key))
            .collect();
        if list.is_empty() {
            self.all_presets()
        } else {
            list
        }
    }

    pub fn rebuild_preset_cache(&mut self) {
        self.preset_match_cache.clear();
        for preset in self.all_presets() {
            let names: Vec<String> = resolve_preset_matches_excluding(
                &preset,
                &self.packages,
                &self.settings.protected_packages,
            )
            .into_iter()
            .map(|p| p.package_name.clone())
            .collect();
            self.preset_match_cache.insert(preset.id, names);
        }
        let recs = self.recommended_presets_for_active_device();
        if !recs.iter().any(|p| p.id == self.wizard_preset_id) {
            self.wizard_preset_id = recs
                .iter()
                .find(|p| {
                    self.preset_match_cache
                        .get(&p.id)
                        .map(|v| !v.is_empty())
                        .unwrap_or(false)
                })
                .or_else(|| recs.first())
                .map(|p| p.id.clone())
                .unwrap_or_default();
        }
    }

    pub fn cached_preset_matches(&self, preset_id: &str) -> Vec<String> {
        self.preset_match_cache
            .get(preset_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn wizard_selected_preset_matches(&self) -> Vec<String> {
        self.cached_preset_matches(&self.wizard_preset_id)
    }

    pub fn apply_adb_path(&mut self) {
        let trimmed = self.adb_path_input.trim().to_string();
        if !trimmed.is_empty() {
            let path = Path::new(&trimmed);
            if !path.is_file() {
                let c = self.colors();
                self.toast = Some((
                    tr(
                        self.settings.language,
                        "File ADB tidak ditemukan",
                        "ADB file not found",
                    )
                    .to_string(),
                    c.red,
                ));
                return;
            }
            self.adb = AdbClient::new(trimmed.clone());
            self.settings.custom_adb_path = Some(trimmed.clone());
            self.persist_settings();
            self.log(format!("Using ADB binary: {trimmed}"));
            self.trigger_full_refresh();
        }
    }

    pub fn trigger_download_adb(&mut self) {
        if self.is_busy() {
            return;
        }
        let lang = self.settings.language;
        self.busy_message = Some(
            tr(
                lang,
                "Mengunduh Google Platform-Tools (ADB)...",
                "Downloading official Google Platform-Tools (ADB)...",
            )
            .into(),
        );
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(
                "Downloading official Android Platform-Tools from dl.google.com...".into(),
            ));
            let res = download_official_platform_tools().map(|p| p.to_string_lossy().to_string());
            let _ = tx.send(WorkerEvent::AdbDownloadDone(res));
        });
    }

    pub fn trigger_sync_uad(&mut self) {
        if self.is_busy() {
            return;
        }
        let lang = self.settings.language;
        self.busy_message = Some(
            tr(
                lang,
                "Menyinkronkan database komunitas UAD-ng...",
                "Syncing UAD-ng community package database...",
            )
            .into(),
        );
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(
                "Syncing uad_lists.json from Universal-Debloater-Alliance...".into(),
            ));
            let res = sync_uad_database().map(|(_, count)| (load_cached_uad_database(), count));
            let _ = tx.send(WorkerEvent::UadSyncDone(res));
        });
    }

    pub fn available_update(&self) -> Option<&UpdateCheckInfo> {
        match self.update_check_status.as_ref() {
            Some(Ok(info)) if info.is_newer => Some(info),
            _ => None,
        }
    }

    pub fn trigger_check_updates(&mut self) {
        if self.is_busy() || self.update_check_in_flight {
            return;
        }
        let lang = self.settings.language;
        self.update_check_in_flight = true;
        self.busy_message = Some(
            tr(
                lang,
                "Mengecek rilis terbaru di GitHub...",
                "Checking latest release on GitHub...",
            )
            .into(),
        );
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(
                "Checking GitHub Releases API for latest Slimdroid version...".into(),
            ));
            let res = check_latest_github_release();
            let _ = tx.send(WorkerEvent::UpdateCheckDone { silent: false, res });
        });
    }

    fn trigger_background_update_check(&mut self) {
        if self.update_check_in_flight {
            return;
        }
        self.update_check_in_flight = true;
        self.last_auto_update_attempt = Some(Instant::now());
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = check_latest_github_release();
            let _ = tx.send(WorkerEvent::UpdateCheckDone { silent: true, res });
        });
    }

    pub fn trigger_download_update_installer(&mut self, url: String, filename: String) {
        if self.is_busy() {
            return;
        }
        let lang = self.settings.language;
        self.busy_message = Some(format!(
            "{} {filename}...",
            tr(lang, "Mengunduh update", "Downloading update")
        ));
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "Downloading release asset {filename} from GitHub..."
            )));
            let res = download_release_asset(&url, &filename);
            let _ = tx.send(WorkerEvent::UpdateDownloadDone(res));
        });
    }

    /// Background routine: checks GitHub Releases automatically 3s after launch and every 6 hours
    /// thereafter (with a 30-min backoff if offline), without interrupting the user.
    fn maybe_poll_github_updates(&mut self, ctx: &egui::Context) {
        if !self.settings.auto_check_updates || self.update_check_in_flight {
            return;
        }
        // Wait 3s after launch so ADB scan completes smoothly first
        if self.startup_at.elapsed() < Duration::from_secs(3) {
            ctx.request_repaint_after(Duration::from_secs(3));
            return;
        }
        // Respect 30-minute retry backoff if a previous background check failed (e.g. offline)
        if let Some(last_attempt) = self.last_auto_update_attempt
            && last_attempt.elapsed() < Duration::from_secs(30 * 60)
        {
            return;
        }

        const PERIODIC_INTERVAL_SECS: i64 = 6 * 3600;
        let now_epoch = Local::now().timestamp();
        let overdue = self.settings.last_update_check_epoch <= 0
            || now_epoch.saturating_sub(self.settings.last_update_check_epoch)
                >= PERIODIC_INTERVAL_SECS
            || self.update_check_status.is_none();

        if overdue {
            self.trigger_background_update_check();
        }
    }

    pub fn trigger_wireless_connect(&mut self, addr: String) {
        if self.is_busy() || addr.trim().is_empty() {
            return;
        }
        self.busy_message = Some(format!("Connecting Wi-Fi ADB ({})...", addr.trim()));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "-> adb connect {}",
                addr.trim()
            )));
            let res = adb.connect_wireless(&addr);
            let _ = tx.send(WorkerEvent::WirelessResult(res));
        });
    }

    pub fn trigger_wireless_pair(&mut self, addr: String, code: String) {
        if self.is_busy() || addr.trim().is_empty() || code.trim().is_empty() {
            return;
        }
        self.busy_message = Some(format!("Pairing Wi-Fi ADB ({})...", addr.trim()));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!("-> adb pair {}", addr.trim())));
            let res = adb.pair_wireless(&addr, &code);
            let _ = tx.send(WorkerEvent::WirelessResult(res));
        });
    }

    pub fn trigger_full_refresh(&mut self) {
        if self.is_busy() {
            return;
        }
        let lang = self.settings.language;
        self.busy_message = Some(
            tr(
                lang,
                "Memindai perangkat & paket via ADB...",
                "Scanning device & packages via ADB...",
            )
            .into(),
        );
        let adb = self.adb.clone();
        let preferred_serial = self.selected_serial.clone();
        let include_usage = self.settings.include_usage_stats;
        let uad_db = self.uad_db.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let adb_version = adb.check_version();
            let devices_res = adb.list_devices();

            let mut selected_serial = None;
            let mut device_info = None;
            let mut packages_res = Ok(Vec::new());

            if let Ok(ref devs) = devices_res {
                let chosen = preferred_serial
                    .as_deref()
                    .and_then(|s| devs.iter().find(|d| d.serial == s))
                    .or_else(|| devs.first());

                if let Some(summary) = chosen {
                    selected_serial = Some(summary.serial.clone());
                    let _ = tx.send(WorkerEvent::LogLine(format!(
                        "Inspecting device {}...",
                        summary.serial
                    )));
                    let info = adb.inspect_device(summary);
                    if matches!(
                        info.connection_state,
                        crate::models::AdbConnectionState::Device
                    ) {
                        let _ = tx.send(WorkerEvent::LogLine(format!(
                            "Scanning packages{} on {}...",
                            if include_usage { " + usage stats" } else { "" },
                            info.friendly_title()
                        )));
                        packages_res = adb.scan_packages(&summary.serial, include_usage, &uad_db);
                    }
                    device_info = Some(Box::new(info));
                }
            }

            let _ = tx.send(WorkerEvent::FullRefreshDone {
                adb_version,
                devices: devices_res,
                selected_serial,
                device_info,
                packages: packages_res,
            });
        });
    }

    fn maybe_poll_usb_hotplug(&mut self, ctx: &egui::Context) {
        if !self.settings.auto_watch_usb || self.is_busy() || self.hotplug_in_flight {
            return;
        }
        if self.adb_version_text.starts_with("Error:") {
            return;
        }
        let interval = Duration::from_secs(2);
        if self.last_hotplug_poll.elapsed() >= interval {
            self.last_hotplug_poll = Instant::now();
            self.hotplug_in_flight = true;
            let adb = self.adb.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                if let Ok(devs) = adb.list_devices() {
                    let _ = tx.send(WorkerEvent::HotplugCheckResult(devs));
                } else {
                    let _ = tx.send(WorkerEvent::HotplugCheckResult(Vec::new()));
                }
            });
        }
        // Schedule low-power wakeup in 2s so hotplug triggers even when mouse isn't moving
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    pub fn trigger_execute_modal(&mut self, modal: PendingActionModal) {
        if self.is_busy() {
            return;
        }
        let Some(info) = self.active_device_info.clone() else {
            return;
        };
        let serial = info.serial.clone();
        let dry_run = self.dry_run;
        let auto_backup = self.settings.auto_backup_apk;
        let mut entries: Vec<PackageEntry> = modal
            .packages
            .iter()
            .filter_map(|name| {
                self.packages
                    .iter()
                    .find(|p| &p.package_name == name)
                    .cloned()
            })
            .collect();

        // User-protected packages are never uninstalled or disabled, even if a
        // stale selection or an imported preset slipped them into the modal.
        // Restoring (Enable / RestoreExisting) remains allowed.
        if matches!(
            modal.action,
            DebloatAction::UninstallUser0 | DebloatAction::Disable
        ) {
            let before = entries.len();
            entries.retain(|p| !self.settings.is_package_protected(&p.package_name));
            let skipped = before - entries.len();
            if skipped > 0 {
                self.log(format!("Protected packages skipped: {skipped}"));
                let c = self.colors();
                self.toast = Some((
                    tr(
                        self.settings.language,
                        "Paket dilindungi dilewati",
                        "Protected packages skipped",
                    )
                    .to_string(),
                    c.amber,
                ));
            }
        }

        if entries.is_empty() {
            return;
        }

        self.busy_message = Some(format!(
            "{} ({} pkgs){}",
            modal.action.label(),
            entries.len(),
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        let action = modal.action;
        let preset_name = modal.preset_name;

        thread::spawn(move || {
            let started = Instant::now();
            let mut results = Vec::with_capacity(entries.len());
            for entry in entries {
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "-> {} : {}",
                    action.label(),
                    entry.package_name
                )));
                let rec = adb.execute_package_action(&serial, &entry, action, dry_run, auto_backup);
                let bkp_tag = if rec.backup_apk_dir.is_some() {
                    " [APK backed up]"
                } else {
                    ""
                };
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "   [{}] {}{} ({})",
                    if rec.success { "OK" } else { "FAIL" },
                    rec.package_name,
                    bkp_tag,
                    rec.raw_output
                )));
                results.push(rec);
            }
            let _ = tx.send(WorkerEvent::ActionFinished {
                serial,
                preset_name,
                dry_run,
                duration_ms: started.elapsed().as_millis(),
                results,
            });
        });
    }

    /// Re-runs the actions of records that failed in a saved session.
    ///
    /// Packages missing from the current scan (or user-protected ones) are
    /// skipped with a log line rather than guessed, so a retry can never bypass
    /// the protection and bootloop guards enforced in `execute_package_action`.
    pub fn trigger_retry_failed(&mut self, serial: String, records: Vec<ActionResultRecord>) {
        if self.is_busy() || records.is_empty() {
            return;
        }
        let lang = self.settings.language;
        let c = self.colors();
        if self.active_device_info.as_ref().map(|d| d.serial.as_str()) != Some(serial.as_str()) {
            self.toast = Some((
                tr(
                    lang,
                    "Hubungkan perangkat ini dulu untuk mencoba lagi.",
                    "Connect this device first to retry.",
                )
                .to_string(),
                c.amber,
            ));
            return;
        }

        let RetryPlan {
            queue,
            missing,
            protected,
        } = plan_failed_retry(&records, &self.packages, &self.settings.protected_packages);
        if missing > 0 {
            self.log(format!(
                "Retry skipped: {missing} package(s) not in current scan"
            ));
        }
        if protected > 0 {
            self.log(format!("Retry skipped: {protected} protected package(s)"));
        }
        if queue.is_empty() {
            self.toast = Some((
                tr(
                    lang,
                    "Tidak ada paket yang bisa dicoba lagi (segarkan daftar paket dulu).",
                    "Nothing to retry (refresh the package list first).",
                )
                .to_string(),
                c.amber,
            ));
            return;
        }

        let dry_run = self.dry_run;
        let auto_backup = self.settings.auto_backup_apk;
        self.busy_message = Some(format!(
            "Retrying {} failed package(s) on {}{}...",
            queue.len(),
            serial,
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let started = Instant::now();
            let mut results = Vec::with_capacity(queue.len());
            for (entry, action) in queue {
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "-> Retry {}: {}",
                    action.label(),
                    entry.package_name
                )));
                let res = adb.execute_package_action(&serial, &entry, action, dry_run, auto_backup);
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "   [{}] {} ({})",
                    if res.success { "OK" } else { "FAIL" },
                    res.package_name,
                    res.raw_output
                )));
                results.push(res);
            }
            let _ = tx.send(WorkerEvent::ActionFinished {
                serial,
                preset_name: Some("Retry Failed".into()),
                dry_run,
                duration_ms: started.elapsed().as_millis(),
                results,
            });
        });
    }

    pub fn trigger_restore_records(&mut self, serial: String, records: Vec<ActionResultRecord>) {
        if self.is_busy() || records.is_empty() {
            return;
        }
        let dry_run = self.dry_run;
        self.busy_message = Some(format!(
            "Restoring {} packages on {}{}...",
            records.len(),
            serial,
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let started = Instant::now();
            let mut results = Vec::with_capacity(records.len());
            for rec in records {
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "-> Restore: {}",
                    rec.package_name
                )));
                let res = adb.restore_record(&serial, &rec, dry_run);
                let _ = tx.send(WorkerEvent::LogLine(format!(
                    "   [{}] {} ({})",
                    if res.success { "OK" } else { "FAIL" },
                    res.package_name,
                    res.raw_output
                )));
                results.push(res);
            }
            let _ = tx.send(WorkerEvent::ActionFinished {
                serial,
                preset_name: Some("History Restore".into()),
                dry_run,
                duration_ms: started.elapsed().as_millis(),
                results,
            });
        });
    }

    pub fn create_custom_preset_from_selection(&mut self) {
        let name = self.new_preset_name.trim().to_string();
        if name.is_empty() || self.selected_packages.is_empty() {
            return;
        }
        let pkgs: Vec<String> = self.selected_packages.iter().cloned().collect();
        let lang = self.settings.language;
        let c = self.colors();
        if !save_custom_preset(&mut self.history, name.clone(), pkgs) {
            self.toast = Some((
                tr(
                    lang,
                    "Batas preset kustom tercapai",
                    "Custom preset limit reached",
                )
                .to_string(),
                c.amber,
            ));
            return;
        }
        self.new_preset_name.clear();
        self.rebuild_preset_cache();
        match save_history(&self.history) {
            Ok(_) => {
                self.toast = Some((format!("Preset '{name}' saved!"), c.green));
                self.log(format!("Custom preset '{name}' saved."));
            }
            Err(e) => {
                self.toast = Some((e, c.red));
            }
        }
    }

    pub fn import_preset_from_input(&mut self) {
        let path_str = self.import_preset_path.trim().to_string();
        if path_str.is_empty() {
            return;
        }
        let c = self.colors();
        match import_preset_from_file(Path::new(&path_str)) {
            Ok(mut preset) => {
                // A backup or a shared JSON can create unlimited presets;
                // keep the same cap as save/duplicate so the list stays bounded.
                if self.history.custom_presets.len() >= crate::history::MAX_CUSTOM_PRESETS {
                    self.toast = Some((
                        tr(
                            self.settings.language,
                            "Batas preset kustom tercapai",
                            "Custom preset limit reached",
                        )
                        .to_string(),
                        c.amber,
                    ));
                    return;
                }
                // The importer derives its id from the preset name and the
                // current second, so importing the same file twice quickly
                // would otherwise add two presets sharing one id and deleting
                // one would delete both.
                while self
                    .history
                    .custom_presets
                    .iter()
                    .any(|p| p.id == preset.id)
                {
                    preset.id.push_str("_2");
                }
                let name = preset.name.clone();
                let count = preset.packages.len();
                self.history.custom_presets.push(preset);
                if let Err(e) = save_history(&self.history) {
                    // Roll back the in-memory preset so UI and disk stay consistent.
                    self.history.custom_presets.pop();
                    self.log(format!("Failed to save history: {e}"));
                    self.toast = Some((e, c.red));
                    return;
                }
                self.rebuild_preset_cache();
                self.import_preset_path.clear();
                self.show_import_preset_bar = false;
                self.toast = Some((format!("Imported preset '{name}' ({count} pkgs)!"), c.green));
            }
            Err(e) => {
                self.toast = Some((e, c.red));
            }
        }
    }

    pub fn duplicate_custom_preset(&mut self, preset: Preset) {
        let lang = self.settings.language;
        let c = self.colors();
        let Some(new_id) = duplicate_preset_as_custom(&mut self.history, &preset) else {
            self.toast = Some((
                tr(
                    lang,
                    "Batas preset kustom tercapai",
                    "Custom preset limit reached",
                )
                .to_string(),
                c.amber,
            ));
            return;
        };
        self.rebuild_preset_cache();
        match save_history(&self.history) {
            Ok(_) => {
                self.log(format!("Preset duplicated: {}", preset.name));
                self.toast = Some((
                    tr(lang, "Preset diduplikasi", "Preset duplicated").to_string(),
                    c.green,
                ));
            }
            Err(e) => {
                self.history.custom_presets.retain(|p| p.id != new_id);
                self.rebuild_preset_cache();
                self.log(format!("Failed to save history: {e}"));
                self.toast = Some((e, c.red));
            }
        }
    }

    pub fn delete_custom_preset(&mut self, id: &str) {
        self.history.custom_presets.retain(|p| p.id != id);
        self.rebuild_preset_cache();
        let c = self.colors();
        match save_history(&self.history) {
            Ok(_) => self.toast = Some(("Custom preset deleted.".into(), c.amber)),
            Err(e) => {
                self.log(format!("Failed to save history: {e}"));
                self.toast = Some((e, c.red));
            }
        }
    }

    /// Removes one session from the saved history and persists immediately.
    pub fn delete_history_session(&mut self, serial: &str, session_id: &str) {
        let lang = self.settings.language;
        let c = self.colors();
        if !remove_session_from_history(&mut self.history, serial, session_id) {
            self.toast = Some((
                tr(
                    lang,
                    "Sesi tidak ditemukan di riwayat",
                    "Session not found in history",
                )
                .to_string(),
                c.amber,
            ));
            return;
        }
        match save_history(&self.history) {
            Ok(_) => {
                self.log(format!("History session removed: {serial} / {session_id}"));
                self.toast = Some((
                    tr(lang, "Sesi riwayat dihapus", "History session removed").to_string(),
                    c.blue,
                ));
            }
            Err(e) => {
                self.log(format!("Failed to save history: {e}"));
                self.toast = Some((e, c.red));
            }
        }
    }

    /// Executes a previously confirmed device-profile removal. Backup folders
    /// stay on disk (Backup Manager owns those), and the selection falls back
    /// to the next saved device.
    pub fn forget_history_device(&mut self, serial: &str) {
        let lang = self.settings.language;
        let c = self.colors();
        if !remove_device_from_history(&mut self.history, serial) {
            self.toast = Some((
                tr(
                    lang,
                    "Perangkat tidak ditemukan di riwayat",
                    "Device not found in history",
                )
                .to_string(),
                c.amber,
            ));
            return;
        }
        if self.selected_history_serial.as_deref() == Some(serial) {
            self.selected_history_serial = None;
        }
        match save_history(&self.history) {
            Ok(_) => {
                self.log(format!("Device history removed: {serial}"));
                self.toast = Some((
                    tr(lang, "Riwayat perangkat dihapus", "Device history removed").to_string(),
                    c.blue,
                ));
            }
            Err(e) => {
                self.log(format!("Failed to save history: {e}"));
                self.toast = Some((e, c.red));
            }
        }
    }

    /// Refreshes the Backup Manager overview from disk.
    pub fn refresh_backup_overview(&mut self) {
        self.backup_overview = Some(scan_backup_overview(&crate::history::history_dir()));
    }

    pub fn open_backup_manager(&mut self) {
        self.refresh_backup_overview();
        self.show_backup_manager = true;
    }

    /// Executes a previously confirmed backup-folder deletion and refreshes the
    /// overview. The deletion helpers re-validate paths, so a stale UI entry
    /// can never remove anything outside Slimdroid's own backup folders.
    pub fn apply_backup_delete(&mut self, pending: PendingBackupDelete) {
        let lang = self.settings.language;
        let c = self.colors();
        let result = match &pending {
            PendingBackupDelete::Apk {
                serial,
                package_name,
                ..
            } => delete_apk_backup(serial, package_name),
            PendingBackupDelete::Media { device_dir, .. } => delete_media_backup(device_dir),
        };
        match result {
            Ok(freed) => {
                self.log(format!("Backup deleted ({} freed).", format_bytes(freed)));
                self.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "Backup dihapus", "Backup deleted"),
                        format_bytes(freed)
                    ),
                    c.green,
                ));
            }
            Err(e) => {
                self.log(format!("Backup delete failed: {e}"));
                self.toast = Some((e, c.red));
            }
        }
        self.refresh_backup_overview();
    }

    pub fn export_full_backup_now(&mut self) {
        self.export_full_backup_impl(false);
    }

    /// Exports history + APK backups plus `media_backups/` (photos/videos
    /// already pulled off a phone). Kept as a separate button because media
    /// folders can be gigabytes and most transfers do not need them.
    pub fn export_full_backup_with_media(&mut self) {
        self.export_full_backup_impl(true);
    }

    fn export_full_backup_impl(&mut self, include_media: bool) {
        let c = self.colors();
        let lang = self.settings.language;
        if let Err(e) = save_history(&self.history) {
            self.log(format!("Failed to save history: {e}"));
            self.toast = Some((e, c.red));
            return;
        }
        match export_full_backup_zip_opts(include_media) {
            Ok(path) => {
                self.log(format!("Full backup ZIP exported: {}", path.display()));
                self.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "Full backup tersimpan", "Full backup saved"),
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("backup.zip")
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                self.toast = Some((e, c.red));
            }
        }
    }

    pub fn import_full_backup_from_input(&mut self) {
        let path_str = self.import_backup_path.trim().to_string();
        if path_str.is_empty() {
            return;
        }
        let c = self.colors();
        let lang = self.settings.language;
        match import_full_backup_zip(Path::new(&path_str), &mut self.history) {
            Ok(sum) => {
                let mut merged_protected = 0usize;
                if !sum.protected_packages.is_empty() {
                    let mut combined = self.settings.protected_packages.clone();
                    for pkg in &sum.protected_packages {
                        if !combined.contains(pkg) {
                            combined.push(pkg.clone());
                        }
                    }
                    self.settings.protected_packages = sanitize_protected_packages(&combined);
                    merged_protected = sum.protected_packages.len();
                    self.persist_settings();
                }
                self.rebuild_preset_cache();
                self.import_backup_path.clear();
                self.show_import_backup_bar = false;
                let mut msg = format!(
                    "{}: {} HP, {} preset, {} file APK, {} file media",
                    tr(lang, "Backup berhasil diimpor", "Backup imported"),
                    sum.devices_merged,
                    sum.presets_added,
                    sum.apk_files_restored,
                    sum.media_files_restored
                );
                if merged_protected > 0 {
                    msg.push_str(&format!(
                        ", {}",
                        tr(
                            lang,
                            &format!("{merged_protected} paket dilindungi"),
                            &format!("{merged_protected} protected packages")
                        )
                    ));
                }
                self.log(msg.clone());
                self.toast = Some((msg, c.green));
            }
            Err(e) => {
                self.toast = Some((e, c.red));
            }
        }
    }

    // ==================== TOOLS WORKERS (CACHE / MEMORY / MEDIA) ====================

    pub fn trigger_scan_caches(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        self.busy_message = Some("Scanning external caches...".into());
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "Scanning external caches & thumbnails on {serial}..."
            )));
            let res = adb.scan_external_caches(&serial);
            let _ = tx.send(WorkerEvent::CacheScanDone(res));
        });
    }

    pub fn trigger_trim_system_caches(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let dry_run = self.dry_run;
        self.busy_message = Some(if dry_run {
            "Simulating pm trim-caches...".into()
        } else {
            "Cleaning app caches (pm trim-caches)...".into()
        });
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "-> pm trim-caches 999G{}",
                if dry_run { " [DRY RUN]" } else { "" }
            )));
            match adb.trim_system_caches(&serial, dry_run) {
                Ok((freed, msg)) => {
                    let _ = tx.send(WorkerEvent::LogLine(format!(
                        "   [OK] {msg} (+{})",
                        format_bytes(freed)
                    )));
                    let _ = tx.send(WorkerEvent::CacheCleanDone {
                        freed_bytes: freed,
                        dry_run,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::LogLine(format!("   [FAIL] {e}")));
                    let _ = tx.send(WorkerEvent::CacheCleanDone {
                        freed_bytes: 0,
                        dry_run,
                        message: e,
                    });
                }
            }
        });
    }

    pub fn trigger_clean_external_caches(&mut self, targets: Vec<(String, u64)>) {
        if self.is_busy() || targets.is_empty() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let dry_run = self.dry_run;
        self.busy_message = Some(format!(
            "Cleaning {} cache folders{}...",
            targets.len(),
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(
            move || match adb.clean_external_cache_paths(&serial, &targets, dry_run) {
                Ok((cnt, bytes)) => {
                    let msg = format!(
                        "{cnt} folder cache dibersihkan (~{}){}",
                        format_bytes(bytes),
                        if dry_run { " [DRY RUN]" } else { "" }
                    );
                    let _ = tx.send(WorkerEvent::LogLine(format!("   [OK] {msg}")));
                    let _ = tx.send(WorkerEvent::CacheCleanDone {
                        freed_bytes: bytes,
                        dry_run,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::CacheCleanDone {
                        freed_bytes: 0,
                        dry_run,
                        message: e,
                    });
                }
            },
        );
    }

    pub fn trigger_scan_memory(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        self.busy_message = Some("Scanning RAM & running processes...".into());
        let adb = self.adb.clone();
        let pkgs = self.packages.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "Reading /proc/meminfo & running processes on {serial}..."
            )));
            let res = adb.scan_memory(&serial, &pkgs);
            let _ = tx.send(WorkerEvent::MemoryScanDone(res));
        });
    }

    pub fn trigger_optimize_memory(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let dry_run = self.dry_run;
        self.busy_message = Some(if dry_run {
            "Simulating am kill-all...".into()
        } else {
            "Optimizing background RAM (am kill-all)...".into()
        });
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "-> am kill-all{}",
                if dry_run { " [DRY RUN]" } else { "" }
            )));
            match adb.optimize_memory_kill_all(&serial, dry_run) {
                Ok((before, after, msg)) => {
                    let _ = tx.send(WorkerEvent::MemoryCleanDone {
                        before,
                        after,
                        dry_run,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::MemoryCleanDone {
                        before: RamInfo::default(),
                        after: RamInfo::default(),
                        dry_run,
                        message: e,
                    });
                }
            }
        });
    }

    pub fn trigger_force_stop_selected(&mut self, packages: Vec<String>) {
        if self.is_busy() || packages.is_empty() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let dry_run = self.dry_run;
        self.busy_message = Some(format!(
            "Force-stopping {} apps{}...",
            packages.len(),
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(
            move || match adb.force_stop_packages(&serial, &packages, dry_run) {
                Ok((stopped, before, after)) => {
                    let msg = format!(
                        "{stopped} aplikasi dihentikan (am force-stop){}",
                        if dry_run { " [DRY RUN]" } else { "" }
                    );
                    let _ = tx.send(WorkerEvent::LogLine(format!("   [OK] {msg}")));
                    let _ = tx.send(WorkerEvent::MemoryCleanDone {
                        before,
                        after,
                        dry_run,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::MemoryCleanDone {
                        before: RamInfo::default(),
                        after: RamInfo::default(),
                        dry_run,
                        message: e,
                    });
                }
            },
        );
    }

    pub fn trigger_scan_media(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let min_kb = self.media_min_mb.max(1) * 1024;
        self.busy_message = Some(format!(
            "Scanning photos/videos (>= {} MB)...",
            self.media_min_mb
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "Scanning media files (>= {min_kb} KB) on {serial}..."
            )));
            let res = adb.scan_large_media(&serial, min_kb);
            let _ = tx.send(WorkerEvent::MediaScanDone(res));
        });
    }

    pub fn trigger_preview_media(&mut self, remote_path: String) {
        if self.is_busy() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        self.busy_message = Some("Pulling media preview...".into());
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerEvent::LogLine(format!(
                "Pulling preview: {remote_path}"
            )));
            let res = adb.pull_media_for_preview(&serial, &remote_path);
            let _ = tx.send(WorkerEvent::MediaPreviewReady(res));
        });
    }

    /// Loads the local backup file list of one device's media backup folder.
    /// Does not touch the device; the list is what the user chooses from before
    /// any `adb push` happens.
    pub fn load_media_restore_for_device(&mut self, device_dir: &str) {
        let dir = crate::history::media_backups_dir().join(device_dir);
        self.media_restore_items = collect_media_restore_items(&dir);
        self.media_restore_device = Some(device_dir.to_string());
        self.selected_media_restore.clear();
        self.pending_media_restore_confirm = false;
        self.last_media_restore_result = None;
    }

    /// Restores the selected media backup files back to the connected device.
    /// Refuses to run when no device is connected or nothing is selected; the
    /// ADB layer skips files that already exist on the device.
    pub fn trigger_restore_media(&mut self) {
        if self.is_busy() || self.selected_media_restore.is_empty() {
            return;
        }
        let Some(device_dir) = self.media_restore_device.clone() else {
            return;
        };
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            self.toast = Some((
                tr(
                    self.settings.language,
                    "Hubungkan HP sebelum restore media",
                    "Connect a phone before restoring media",
                )
                .to_string(),
                self.colors().red,
            ));
            return;
        };
        let items: Vec<MediaRestoreItem> = self
            .media_restore_items
            .iter()
            .filter(|i| {
                self.selected_media_restore
                    .contains(&i.local_path.to_string_lossy().to_string())
            })
            .cloned()
            .collect();
        if items.is_empty() {
            return;
        }
        let dry_run = self.dry_run;
        self.busy_message = Some(format!(
            "Restoring {} media file(s){}...",
            items.len(),
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        let base = crate::history::media_backups_dir().join(&device_dir);
        thread::spawn(move || {
            let res = adb.restore_media_files(&serial, &base, &items, dry_run);
            let _ = tx.send(WorkerEvent::MediaRestoreDone(Ok(res)));
        });
    }

    pub fn trigger_process_media(&mut self, modal: PendingMediaModal) {
        if self.is_busy() || modal.files.is_empty() {
            return;
        }
        let Some(serial) = self.active_device_info.as_ref().map(|d| d.serial.clone()) else {
            return;
        };
        let dry_run = self.dry_run;
        self.busy_message = Some(format!(
            "{} ({} files){}...",
            if modal.delete_from_phone {
                if modal.backup_to_pc {
                    "Backup & deleting media"
                } else {
                    "Deleting media"
                }
            } else {
                "Backing up media to PC"
            },
            modal.files.len(),
            if dry_run { " [DRY RUN]" } else { "" }
        ));
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = adb.process_media_files(
                &serial,
                &modal.files,
                modal.backup_to_pc,
                modal.delete_from_phone,
                dry_run,
            );
            let _ = tx.send(WorkerEvent::MediaProcessDone(res));
        });
    }

    fn poll_worker(&mut self) {
        let c = self.colors();
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::LogLine(line) => self.log(line),
                WorkerEvent::HotplugCheckResult(new_devs) => {
                    self.hotplug_in_flight = false;
                    if new_devs != self.devices {
                        self.log(format!(
                            "USB/ADB topology changed ({} -> {} devices), refreshing...",
                            self.devices.len(),
                            new_devs.len()
                        ));
                        self.wizard_focused_step = None;
                        self.trigger_full_refresh();
                    }
                }
                WorkerEvent::AdbDownloadDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(path) => {
                            self.adb_path_input = path.clone();
                            self.adb = AdbClient::new(path.clone());
                            self.settings.custom_adb_path = Some(path.clone());
                            self.persist_settings();
                            self.log(format!("Official Google ADB installed at: {path}"));
                            self.toast = Some((
                                "Google Platform-Tools (ADB) berhasil diunduh & aktif!".into(),
                                c.green,
                            ));
                            self.trigger_full_refresh();
                        }
                        Err(e) => {
                            self.log(format!("Download ADB failed: {e}"));
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::UadSyncDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok((db, count)) => {
                            self.uad_db = db;
                            self.log(format!("UAD-ng database synced: {count} packages."));
                            self.toast = Some((
                                format!("UAD-ng Community DB tersinkron ({count} paket)!"),
                                c.green,
                            ));
                            if self.active_device_info.is_some() {
                                self.trigger_full_refresh();
                            }
                        }
                        Err(e) => {
                            self.log(format!("UAD-ng sync failed: {e}"));
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::UpdateCheckDone { silent, res } => {
                    self.update_check_in_flight = false;
                    if !silent {
                        self.busy_message = None;
                    }
                    match &res {
                        Ok(info) => {
                            self.settings.last_update_check_epoch = Local::now().timestamp();
                            self.persist_settings();
                            if info.is_newer {
                                self.log(format!(
                                    "New Slimdroid update available on GitHub: {} (installed {})",
                                    info.latest_tag, info.current_version
                                ));
                                if !silent {
                                    self.hide_update_banner_session = false;
                                    self.show_update_modal = true;
                                    self.toast = Some((
                                        format!(
                                            "Update Slimdroid {} tersedia di GitHub!",
                                            info.latest_tag
                                        ),
                                        c.amber,
                                    ));
                                }
                            } else {
                                self.log(format!(
                                    "Slimdroid is up to date ({}).",
                                    info.current_version
                                ));
                                if !silent {
                                    self.toast = Some((
                                        format!(
                                            "Slimdroid sudah versi terbaru ({}).",
                                            info.current_version
                                        ),
                                        c.green,
                                    ));
                                }
                            }
                            self.update_check_status = Some(res);
                        }
                        Err(e) => {
                            self.log(format!("Update check skipped/failed: {e}"));
                            if !silent {
                                self.update_check_status = Some(Err(e.clone()));
                                self.toast = Some((e.clone(), c.amber));
                            }
                        }
                    }
                }
                WorkerEvent::UpdateDownloadDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(path) => {
                            let fname = path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Slimdroid update")
                                .to_string();
                            self.log(format!("Update installer downloaded: {}", path.display()));
                            self.toast =
                                Some((format!("Update diunduh ke Downloads: {fname}"), c.green));
                            reveal_in_file_manager(&path, true);
                            #[cfg(target_os = "macos")]
                            if path.extension().and_then(|s| s.to_str()) == Some("dmg") {
                                open_file_default(&path);
                            }
                            self.show_update_modal = false;
                        }
                        Err(e) => {
                            self.log(format!("Update download failed: {e}"));
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::WirelessResult(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(msg) => {
                            self.log(format!("Wireless ADB: {msg}"));
                            self.toast = Some((msg, c.green));
                            self.trigger_full_refresh();
                        }
                        Err(e) => {
                            self.log(format!("Wireless ADB error: {e}"));
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::FullRefreshDone {
                    adb_version,
                    devices,
                    selected_serial,
                    device_info,
                    packages,
                } => {
                    self.busy_message = None;
                    match adb_version {
                        Ok(v) => self.adb_version_text = v,
                        Err(e) => {
                            self.adb_version_text = format!("Error: {e}");
                        }
                    }

                    match devices {
                        Ok(list) => {
                            self.devices = list;
                            self.selected_serial = selected_serial;
                        }
                        Err(e) => {
                            self.devices.clear();
                            self.selected_serial = None;
                            self.log(format!("Failed to list devices: {e}"));
                        }
                    }

                    let prev_serial = self.active_device_info.as_ref().map(|d| d.serial.clone());
                    self.active_device_info = device_info.map(|b| *b);
                    let next_serial = self.active_device_info.as_ref().map(|d| d.serial.clone());
                    if prev_serial != next_serial {
                        self.cache_report = None;
                        self.cache_auto_scanned = false;
                        self.selected_cache_paths.clear();
                        self.memory_report = None;
                        self.memory_auto_scanned = false;
                        self.selected_memory_pkgs.clear();
                        self.media_files.clear();
                        self.media_scanned = false;
                        self.selected_media_paths.clear();
                        self.last_media_result = None;
                    }

                    match packages {
                        Ok(list) => {
                            self.log(format!("Scan finished: {} packages indexed.", list.len()));
                            self.packages = list;
                            if let Some(info) = &self.active_device_info {
                                upsert_device_snapshot(&mut self.history, info, &self.packages);
                                if let Err(e) = save_history(&self.history) {
                                    self.log(format!("Failed to save history: {e}"));
                                }
                            }
                        }
                        Err(e) => {
                            self.packages.clear();
                            self.log(format!("Package scan error: {e}"));
                            self.toast = Some((e, c.red));
                        }
                    }

                    self.rebuild_preset_cache();
                }
                WorkerEvent::ActionFinished {
                    serial,
                    preset_name,
                    dry_run,
                    duration_ms,
                    results,
                } => {
                    self.busy_message = None;
                    let succeeded = results.iter().filter(|r| r.success).count();
                    let total = results.len();
                    let failed = total.saturating_sub(succeeded);
                    let backed_up_apks = results
                        .iter()
                        .filter(|r| r.backup_apk_dir.is_some())
                        .count();
                    let bytes_freed: u64 = results
                        .iter()
                        .filter(|r| {
                            r.success
                                && matches!(
                                    r.action,
                                    DebloatAction::UninstallUser0 | DebloatAction::Disable
                                )
                        })
                        .map(|r| r.size_bytes)
                        .sum();

                    let (dev_title, os_disp) = self
                        .active_device_info
                        .as_ref()
                        .map(|d| (d.friendly_title(), d.os_display.clone()))
                        .unwrap_or_else(|| (serial.clone(), String::new()));

                    if let Some(info) = self.active_device_info.clone()
                        && info.serial == serial
                    {
                        record_session(
                            &mut self.history,
                            &info,
                            preset_name.clone(),
                            dry_run,
                            results.clone(),
                        );
                        if let Err(e) = save_history(&self.history) {
                            self.log(format!("Failed to save history: {e}"));
                        }
                    }

                    self.completion_summary = Some(CompletionSummary {
                        device_title: dev_title,
                        os_display: os_disp,
                        preset_name: preset_name.unwrap_or_else(|| "Manual Selection".into()),
                        dry_run,
                        total,
                        succeeded,
                        failed,
                        backed_up_apks,
                        bytes_freed,
                        duration_ms,
                        packages: results
                            .iter()
                            .filter(|r| r.success)
                            .map(|r| format!("{} ({})", r.label, r.package_name))
                            .collect(),
                    });

                    if !dry_run {
                        self.selected_packages.clear();
                        self.trigger_full_refresh();
                    }
                }
                WorkerEvent::CacheScanDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(rep) => {
                            self.log(format!(
                                "Cache scan done: {} external cache folders ({}).",
                                rep.external_caches.len(),
                                format_bytes(rep.total_external_bytes)
                            ));
                            self.cache_report = Some(rep);
                            self.selected_cache_paths.clear();
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::CacheCleanDone {
                    freed_bytes,
                    dry_run,
                    message,
                } => {
                    self.busy_message = None;
                    self.last_cache_freed_bytes = Some(freed_bytes);
                    self.last_cache_message = Some(message.clone());
                    self.toast = Some((
                        if freed_bytes > 0 {
                            format!("{message} (+{} dibebaskan)", format_bytes(freed_bytes))
                        } else {
                            message
                        },
                        c.green,
                    ));
                    if !dry_run {
                        self.selected_cache_paths.clear();
                        self.trigger_scan_caches();
                    }
                }
                WorkerEvent::MemoryScanDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(rep) => {
                            self.log(format!(
                                "RAM scan done: {}% used ({} available), {} processes.",
                                rep.ram.used_percent(),
                                format_bytes(rep.ram.available_kb * 1024),
                                rep.processes.len()
                            ));
                            self.memory_report = Some(rep);
                            self.selected_memory_pkgs.clear();
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::MemoryCleanDone {
                    before,
                    after,
                    dry_run,
                    message,
                } => {
                    self.busy_message = None;
                    let delta_kb = after.available_kb as i64 - before.available_kb as i64;
                    self.last_memory_delta_kb = Some(delta_kb);
                    self.last_memory_message = Some(message.clone());
                    let toast_msg = if delta_kb > 0 {
                        format!(
                            "{message} (+{} RAM dibebaskan)",
                            format_bytes(delta_kb as u64 * 1024)
                        )
                    } else {
                        message
                    };
                    self.toast = Some((toast_msg, c.green));
                    if !dry_run {
                        self.selected_memory_pkgs.clear();
                        self.trigger_scan_memory();
                    }
                }
                WorkerEvent::MediaScanDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(list) => {
                            let total_b: u64 = list.iter().map(|m| m.size_bytes).sum();
                            self.log(format!(
                                "Media scan done: {} files ({}).",
                                list.len(),
                                format_bytes(total_b)
                            ));
                            self.media_files = list;
                            self.media_scanned = true;
                            self.selected_media_paths.clear();
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::MediaPreviewReady(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(local_path) => {
                            self.log(format!("Opening preview: {}", local_path.display()));
                            open_file_default(&local_path);
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::MediaRestoreDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(summary) => {
                            let msg = format!(
                                "Media restore{}: {} dipulihkan, {} dilewati (sudah ada), {} gagal (~{})",
                                if summary.dry_run { " [DRY RUN]" } else { "" },
                                summary.restored_count,
                                summary.skipped_existing,
                                summary.failed_count,
                                format_bytes(summary.bytes_restored)
                            );
                            self.log(msg.clone());
                            self.toast = Some((msg, c.green));
                            self.pending_media_restore_confirm = false;
                            self.last_media_restore_result = Some(summary);
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
                WorkerEvent::MediaProcessDone(res) => {
                    self.busy_message = None;
                    match res {
                        Ok(summary) => {
                            let msg = format!(
                                "Media selesai{}: {} backup, {} dihapus (~{})",
                                if summary.dry_run { " [DRY RUN]" } else { "" },
                                summary.backed_up_count,
                                summary.deleted_count,
                                format_bytes(summary.bytes_reclaimed)
                            );
                            self.log(msg.clone());
                            let dry = summary.dry_run;
                            let del_cnt = summary.deleted_count;
                            self.last_media_result = Some(summary);
                            self.toast = Some((msg, c.green));
                            if !dry && del_cnt > 0 {
                                self.selected_media_paths.clear();
                                self.trigger_scan_media();
                            }
                        }
                        Err(e) => {
                            self.toast = Some((e, c.red));
                        }
                    }
                }
            }
        }
    }

    /// Closes the modal the user currently sees on top, mirroring the effect
    /// of its Cancel/Close button. Returns true when something was dismissed.
    fn dismiss_topmost_modal(&mut self) -> bool {
        if self.completion_summary.take().is_some() {
            return true;
        }
        if self.pending_delete_preset.take().is_some() {
            return true;
        }
        if self.pending_delete_session.take().is_some() {
            return true;
        }
        if self.pending_forget_device.take().is_some() {
            return true;
        }
        if self.show_backup_manager {
            if self.pending_delete_backup.take().is_some() {
                // First Esc cancels the inline delete confirmation, second
                // Esc closes the manager itself.
                return true;
            }
            self.media_restore_device = None;
            self.pending_media_restore_confirm = false;
            self.show_backup_manager = false;
            return true;
        }
        if self.show_update_modal {
            self.show_update_modal = false;
            return true;
        }
        if self.pending_media_modal.take().is_some() {
            return true;
        }
        if self.show_usb_guide_modal {
            self.show_usb_guide_modal = false;
            return true;
        }
        if self.show_wireless_modal {
            self.show_wireless_modal = false;
            return true;
        }
        self.pending_modal.take().is_some()
    }

    fn any_modal_open(&self) -> bool {
        self.pending_modal.is_some()
            || self.pending_media_modal.is_some()
            || self.pending_delete_backup.is_some()
            || self.pending_forget_device.is_some()
            || self.pending_delete_preset.is_some()
            || self.pending_delete_session.is_some()
            || self.show_wireless_modal
            || self.show_usb_guide_modal
            || self.show_update_modal
            || self.show_backup_manager
            || self.completion_summary.is_some()
    }

    /// Global keyboard shortcuts: `Ctrl+1`..`Ctrl+6` switch tabs, `Ctrl+\``
    /// toggles the ADB console, and `Esc` cancels the topmost modal (never
    /// behind a modal, so a stray key cannot change the page under a dialog).
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.any_modal_open() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.dismiss_topmost_modal();
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Backtick)) {
            self.show_console = !self.show_console;
        }
        for digit in 1u8..=6 {
            let key = match digit {
                1 => egui::Key::Num1,
                2 => egui::Key::Num2,
                3 => egui::Key::Num3,
                4 => egui::Key::Num4,
                5 => egui::Key::Num5,
                _ => egui::Key::Num6,
            };
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key))
                && let Some(tab) = tab_for_shortcut(digit)
            {
                self.active_tab = tab;
            }
        }
    }

    fn render_backdrop(&self, ctx: &egui::Context, id: egui::Id) {
        let screen_rect = ctx.content_rect();
        egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(screen_rect.min)
            .show(ctx, |ui| {
                let _ = ui.allocate_response(screen_rect.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    screen_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(
                        6,
                        9,
                        14,
                        if self.settings.dark_mode { 175 } else { 110 },
                    ),
                );
            });
    }

    fn render_confirmation_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some(modal) = self.pending_modal.take() else {
            return;
        };

        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut keep_open = true;
        let mut confirmed = false;

        let active_used_warnings: Vec<String> = modal
            .packages
            .iter()
            .filter_map(|pkg_name| self.packages.iter().find(|p| &p.package_name == pkg_name))
            .filter(|p| p.launch_count >= 5)
            .map(|p| format!("{} ({}x)", p.display_label(), p.launch_count))
            .collect();

        egui::Window::new(&modal.title)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.dry_run {
                        badge(
                            ui,
                            tr(lang, "MODE SIMULASI (DRY RUN)", "SIMULATION (DRY RUN)"),
                            c.accent,
                            c.blue_bg,
                        );
                    }
                    if self.settings.auto_backup_apk
                        && matches!(modal.action, DebloatAction::UninstallUser0)
                    {
                        badge(
                            ui,
                            tr(lang, "Auto-Backup .apk Aktif", "Auto .apk Backup ON"),
                            c.green,
                            c.green_bg,
                        );
                    }
                });
                ui.add_space(6.0);

                ui.label(
                    RichText::new(format!(
                        "{}: {} ({} {}) — {}",
                        tr(lang, "Aksi", "Action"),
                        modal.action.label(),
                        modal.packages.len(),
                        tr(lang, "paket", "packages"),
                        self.active_device_info
                            .as_ref()
                            .map(|d| d.friendly_title())
                            .unwrap_or_default()
                    ))
                    .size(13.0)
                    .strong(),
                );

                if matches!(
                    modal.action,
                    DebloatAction::UninstallUser0 | DebloatAction::Disable
                ) && !active_used_warnings.is_empty()
                {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(c.amber_bg)
                        .stroke(Stroke::new(1.0, c.amber_border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Peringatan Pemakaian Aktif",
                                    "Active Usage Warning",
                                ))
                                .strong()
                                .color(c.amber),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(
                                        lang,
                                        "Aplikasi berikut tercatat sering Anda buka",
                                        "These apps were actively launched on this device"
                                    ),
                                    active_used_warnings.join(", ")
                                ))
                                .size(12.0),
                            );
                        });
                }

                ui.add_space(8.0);
                Frame::new()
                    .fill(c.bg_card_alt)
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for pkg_name in &modal.packages {
                                let label = self
                                    .packages
                                    .iter()
                                    .find(|p| &p.package_name == pkg_name)
                                    .map(|p| p.display_label())
                                    .unwrap_or_else(|| pkg_name.clone());
                                ui.horizontal(|ui| {
                                    status_dot(ui, c.accent, 2.5);
                                    ui.label(RichText::new(label).strong().size(12.5));
                                    ui.label(
                                        RichText::new(pkg_name)
                                            .monospace()
                                            .size(11.0)
                                            .color(c.muted),
                                    );
                                });
                            }
                        });
                    });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cta_lbl = if self.dry_run {
                            tr(lang, "Jalankan Simulasi", "Run Simulation")
                        } else {
                            tr(lang, "Eksekusi Sekarang", "Execute Now")
                        };
                        let cta_col = if self.dry_run
                            || matches!(
                                modal.action,
                                DebloatAction::RestoreExisting | DebloatAction::Enable
                            ) {
                            c.accent_btn
                        } else {
                            c.danger_btn
                        };
                        if primary_button(ui, &c, cta_lbl, true, cta_col).clicked() {
                            confirmed = true;
                            keep_open = false;
                        }
                        if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                            keep_open = false;
                        }
                    });
                });
            });

        if confirmed {
            self.trigger_execute_modal(modal);
        } else if keep_open {
            self.pending_modal = Some(modal);
        }
    }

    fn render_wireless_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        if !self.show_wireless_modal {
            return;
        }
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut do_connect = None;
        let mut do_pair = None;
        let busy = self.is_busy();

        egui::Window::new(tr(
            lang,
            "Wireless ADB (Wi-Fi Debugging)",
            "Wireless ADB (Wi-Fi Debugging)",
        ))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr(
                    lang,
                    "Hubungkan HP Android tanpa kabel USB (Android 11+ Wireless Debugging pada jaringan Wi-Fi yang sama).",
                    "Connect Android wirelessly without a USB cable (Android 11+ Wireless Debugging on the same Wi-Fi).",
                ))
                .size(12.0)
                .color(c.text_secondary),
            );
            ui.add_space(10.0);

            Frame::new()
                .fill(c.bg_card_alt)
                .stroke(Stroke::new(1.0, c.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Langkah A — Pairing Perangkat Baru (sekali saja)",
                            "Step A — Pair New Device (first time only)",
                        ))
                        .strong()
                        .size(12.5)
                        .color(c.accent),
                    );
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Di HP: Opsi Pengembang -> Wireless Debugging -> Pair device with pairing code.",
                            "On Phone: Developer Options -> Wireless Debugging -> Pair device with pairing code.",
                        ))
                        .size(11.0)
                        .color(c.muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.wireless_pair_addr)
                                .desired_width(185.0)
                                .hint_text("192.168.1.25:37421"),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.wireless_pair_code)
                                .desired_width(110.0)
                                .hint_text("6-digit code"),
                        );
                        let ok = !busy
                            && !self.wireless_pair_addr.trim().is_empty()
                            && !self.wireless_pair_code.trim().is_empty();
                        if primary_button(ui, &c, "Pair", ok, c.accent_btn).clicked() {
                            do_pair = Some((
                                self.wireless_pair_addr.clone(),
                                self.wireless_pair_code.clone(),
                            ));
                        }
                    });
                });

            ui.add_space(10.0);

            Frame::new()
                .fill(c.bg_card_alt)
                .stroke(Stroke::new(1.0, c.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Langkah B — Connect (IP & Port Wireless Debugging)",
                            "Step B — Connect (Wireless Debugging IP & Port)",
                        ))
                        .strong()
                        .size(12.5)
                        .color(c.green),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.wireless_connect_addr)
                                .desired_width(295.0)
                                .hint_text("192.168.1.25:41283"),
                        );
                        let ok = !busy && !self.wireless_connect_addr.trim().is_empty();
                        if primary_button(ui, &c, "Connect", ok, c.accent_btn).clicked() {
                            do_connect = Some(self.wireless_connect_addr.clone());
                            close = true;
                        }
                    });
                });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr(lang, "Tutup", "Close")).clicked() {
                        close = true;
                    }
                });
            });
        });

        if close {
            self.show_wireless_modal = false;
        }
        if let Some((addr, code)) = do_pair {
            self.trigger_wireless_pair(addr, code);
        }
        if let Some(addr) = do_connect {
            self.trigger_wireless_connect(addr);
        }
    }

    fn render_completion_summary_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some(summary) = self.completion_summary.clone() else {
            return;
        };
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut go_history = false;
        let mut copied = false;

        egui::Window::new(tr(lang, "Ringkasan Debloat Selesai", "Debloat Complete"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(500.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand_emblem(ui, &c, 30.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&summary.device_title).size(16.0).strong());
                        ui.label(
                            RichText::new(format!(
                                "{} • {}",
                                summary.os_display, summary.preset_name
                            ))
                            .size(11.5)
                            .color(c.muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if summary.dry_run {
                            badge(ui, "DRY RUN", c.accent, c.blue_bg);
                        } else if summary.failed == 0 {
                            badge(ui, "100% SUKSES", c.green, c.green_bg);
                        } else {
                            badge(ui, &format!("{} FAIL", summary.failed), c.amber, c.amber_bg);
                        }
                    });
                });

                ui.add_space(10.0);
                let freed_text = if summary.bytes_freed > 0 {
                    format!("~{}", format_bytes(summary.bytes_freed))
                } else {
                    "—".to_string()
                };
                ui.columns(4, |cols| {
                    kpi_card(
                        &mut cols[0],
                        &c,
                        tr(lang, "BERHASIL", "SUCCEEDED"),
                        &format!("{}/{}", summary.succeeded, summary.total),
                        tr(lang, "Paket diproses", "Packages processed"),
                        c.green,
                    );
                    kpi_card(
                        &mut cols[1],
                        &c,
                        tr(lang, "ESTIMASI RUANG", "EST. SPACE"),
                        &freed_text,
                        tr(
                            lang,
                            "Ukuran paket dibersihkan",
                            "Cleaned package footprint",
                        ),
                        c.amber,
                    );
                    kpi_card(
                        &mut cols[2],
                        &c,
                        "BACKUP APK",
                        &format!("{}", summary.backed_up_apks),
                        tr(lang, "Siap 1-click restore", "1-click restorable"),
                        c.accent,
                    );
                    kpi_card(
                        &mut cols[3],
                        &c,
                        tr(lang, "DURASI", "DURATION"),
                        &format!("{:.1}s", summary.duration_ms as f64 / 1000.0),
                        tr(lang, "Tersimpan di History", "Saved to History"),
                        c.blue,
                    );
                });

                if !summary.packages.is_empty() {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(c.bg_card_alt)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                                for p in &summary.packages {
                                    ui.label(
                                        RichText::new(format!("✓  {p}"))
                                            .size(11.5)
                                            .color(c.text_secondary),
                                    );
                                }
                            });
                        });
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(tr(lang, "Copy Ringkasan (Share)", "Copy Summary (Share)"))
                        .clicked()
                    {
                        ctx.copy_text(summary.share_text(lang));
                        copied = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            &c,
                            tr(lang, "Lihat History →", "View History →"),
                            true,
                            c.accent_btn,
                        )
                        .clicked()
                        {
                            go_history = true;
                            close = true;
                        }
                        if ui.button(tr(lang, "Tutup", "Close")).clicked() {
                            close = true;
                        }
                    });
                });
            });

        if copied {
            self.toast = Some((
                tr(
                    lang,
                    "Ringkasan disalin ke clipboard (siap share)!",
                    "Summary copied to clipboard!",
                )
                .into(),
                c.green,
            ));
        }
        if go_history {
            self.active_tab = ActiveTab::History;
        }
        if close {
            self.completion_summary = None;
        }
    }

    fn render_usb_guide_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        if !self.show_usb_guide_modal {
            return;
        }
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut open_wireless = false;

        egui::Window::new(tr(
            lang,
            "Panduan Aktifkan USB Debugging per Brand",
            "USB Debugging Setup Guide by Brand",
        ))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_width(580.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr(
                    lang,
                    "Pilih merek HP Android Anda untuk melihat langkah cepat mengaktifkan Developer Options & USB Debugging.",
                    "Select your Android brand below for step-by-step Developer Options & USB Debugging instructions.",
                ))
                .size(12.0)
                .color(c.text_secondary),
            );
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                for b in [
                    UsbGuideBrand::Xiaomi,
                    UsbGuideBrand::Samsung,
                    UsbGuideBrand::OppoRealme,
                    UsbGuideBrand::VivoIqoo,
                    UsbGuideBrand::InfinixTecno,
                    UsbGuideBrand::PixelStock,
                ] {
                    ui.selectable_value(&mut self.usb_guide_brand, b, b.label());
                }
            });
            ui.add_space(8.0);

            let (steps_id, steps_en, note_id, note_en): (
                &[&str],
                &[&str],
                &str,
                &str,
            ) = match self.usb_guide_brand {
                UsbGuideBrand::Xiaomi => (
                    &[
                        "1. Buka Pengaturan (Settings) → Tentang Ponsel (About Phone).",
                        "2. Ketuk 'Versi OS' (HyperOS / MIUI Version) 7 kali hingga muncul 'Anda sekarang pengembang'.",
                        "3. Kembali ke Pengaturan → Setelan Tambahan (Additional Settings) → Opsi Pengembang.",
                        "4. Aktifkan 'USB Debugging' (tunggu hitung mundur peringatan lalu tekan OK).",
                        "5. Colok kabel USB data → ubah mode USB ke 'Transfer File / Android Auto' → tekan 'Allow' pada pop-up RSA di layar HP.",
                    ],
                    &[
                        "1. Open Settings → About Phone.",
                        "2. Tap 'OS Version' (HyperOS / MIUI Version) 7 times until Developer Options is enabled.",
                        "3. Go to Settings → Additional Settings → Developer Options.",
                        "4. Turn ON 'USB Debugging' (accept the countdown warning prompt).",
                        "5. Plug in a USB data cable → choose 'File Transfer' → tap 'Allow' on the RSA prompt.",
                    ],
                    "Tips Xiaomi: Tidak perlu login Mi Account untuk debloat standar (`pm uninstall --user 0`). Jika ingin install APK via ADB/restore 3rd-party, aktifkan juga 'Install via USB'.",
                    "Xiaomi tip: Standard debloating (`pm uninstall --user 0`) works without signing into a Mi Account. Enable 'Install via USB' if you want 1-click 3rd-party APK restore.",
                ),
                UsbGuideBrand::Samsung => (
                    &[
                        "1. Buka Settings → About Phone → Software Information.",
                        "2. Ketuk 'Build Number' 7 kali lalu masukkan PIN/pola layar.",
                        "3. Kembali ke Settings paling bawah → Developer Options.",
                        "4. Aktifkan 'USB Debugging' lalu tekan OK.",
                        "5. Colok USB ke komputer → tekan 'Allow' pada pop-up 'Allow USB debugging?'.",
                    ],
                    &[
                        "1. Open Settings → About Phone → Software Information.",
                        "2. Tap 'Build Number' 7 times and enter your lock screen PIN.",
                        "3. Return to the bottom of Settings → Developer Options.",
                        "4. Toggle 'USB Debugging' ON and confirm.",
                        "5. Connect via USB → tap 'Allow' on the 'Allow USB debugging?' prompt.",
                    ],
                    "Tips Windows: Jika HP Samsung belum muncul di Windows, pasang Samsung Android USB Driver resmi.",
                    "Windows tip: If your Galaxy phone is not detected on Windows, install the official Samsung Android USB Driver.",
                ),
                UsbGuideBrand::OppoRealme => (
                    &[
                        "1. Buka Pengaturan → Tentang Perangkat (About Device) → Versi (Version).",
                        "2. Ketuk 'Nomor Kompilasi' (Build Number) 7 kali.",
                        "3. Kembali ke Pengaturan → Pengaturan Sistem (System Settings) → Opsi Pengembang.",
                        "4. Aktifkan 'USB Debugging' dan (opsional) 'Nonaktifkan Pemantauan Izin' jika ada.",
                        "5. Colok USB → pilih 'Transfer File' → tekan 'Izinkan' pada pop-up RSA.",
                    ],
                    &[
                        "1. Open Settings → About Device → Version.",
                        "2. Tap 'Build Number' 7 times.",
                        "3. Go to Settings → System Settings → Developer Options.",
                        "4. Enable 'USB Debugging' (and optionally 'Disable Permission Monitoring').",
                        "5. Connect USB → select 'Transfer Files' → tap 'Allow' on the phone prompt.",
                    ],
                    "Tips ColorOS/Realme UI: Selalu pilih mode USB 'Transfer File' bukan 'Charge Only'.",
                    "ColorOS/Realme tip: Make sure the USB connection mode is set to 'Transfer Files', not 'Charge Only'.",
                ),
                UsbGuideBrand::VivoIqoo => (
                    &[
                        "1. Buka Pengaturan → Tentang Ponsel → Informasi Perangkat Lunak.",
                        "2. Ketuk 'Nomor Versi / Build Number' 7 kali.",
                        "3. Kembali ke Pengaturan → Sistem → Opsi Pengembang.",
                        "4. Aktifkan 'USB Debugging' dan 'USB Debugging (Pengaturan Keamanan)' bila tersedia.",
                        "5. Colok kabel USB → ubah ke mode 'Transfer File' → setujui izin di layar HP.",
                    ],
                    &[
                        "1. Open Settings → About Phone → Software Information.",
                        "2. Tap 'Software Version / Build Number' 7 times.",
                        "3. Go to Settings → System → Developer Options.",
                        "4. Turn ON 'USB Debugging' (and 'USB Debugging Security Settings' if shown).",
                        "5. Connect USB → choose 'File Transfer' → approve RSA authorization.",
                    ],
                    "Tips Vivo/iQOO: Jika pop-up RSA tidak muncul, matikan lalu nyalakan ulang sakelar USB Debugging.",
                    "Vivo/iQOO tip: If the RSA dialog does not appear, toggle USB Debugging off and back on.",
                ),
                UsbGuideBrand::InfinixTecno => (
                    &[
                        "1. Buka Pengaturan → Ponsel Saya (My Phone).",
                        "2. Ketuk 'Nomor Bentukan / Build Number' 7 kali hingga aktif.",
                        "3. Kembali ke Pengaturan → Sistem (System) → Opsi Pengembang.",
                        "4. Aktifkan 'USB Debugging'.",
                        "5. Colok kabel USB data → pilih 'Transfer File' → tekan 'Izinkan' di layar HP.",
                    ],
                    &[
                        "1. Open Settings → My Phone.",
                        "2. Tap 'Build Number' 7 times.",
                        "3. Return to Settings → System → Developer Options.",
                        "4. Enable 'USB Debugging'.",
                        "5. Connect USB data cable → choose 'File Transfer' → tap 'Allow'.",
                    ],
                    "Tips Infinix/Tecno/Itel: Gunakan kabel USB yang mendukung transfer data (bukan kabel charger saja), lalu pilih preset Transsion Safe Clean di Slimdroid!",
                    "Transsion tip: Use a data-capable USB cable (not charge-only), then pick the Transsion Safe Clean preset in Slimdroid!",
                ),
                UsbGuideBrand::PixelStock => (
                    &[
                        "1. Buka Settings → About Phone.",
                        "2. Ketuk 'Build Number' 7 kali lalu konfirmasi PIN.",
                        "3. Buka Settings → System → Developer Options.",
                        "4. Aktifkan 'USB Debugging'.",
                        "5. Colok USB → tekan 'Allow' pada dialog 'Allow USB debugging?'.",
                    ],
                    &[
                        "1. Open Settings → About Phone.",
                        "2. Tap 'Build Number' 7 times and enter your PIN.",
                        "3. Go to Settings → System → Developer Options.",
                        "4. Toggle 'USB Debugging' ON.",
                        "5. Connect via USB → tap 'Allow' on the prompt.",
                    ],
                    "Tips Android 11+: Tidak punya kabel USB data? Gunakan fitur Wi-Fi ADB (Wireless Debugging) bawaan Slimdroid!",
                    "Android 11+ tip: Don't have a USB data cable handy? Use Slimdroid's built-in Wi-Fi ADB (Wireless Debugging)!",
                ),
            };

            Frame::new()
                .fill(c.bg_card_alt)
                .stroke(Stroke::new(1.0, c.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    let steps = if lang == Language::Id {
                        steps_id
                    } else {
                        steps_en
                    };
                    for s in steps {
                        ui.label(RichText::new(*s).size(12.5).color(c.text));
                        ui.add_space(4.0);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(lang, note_id, note_en))
                            .size(11.5)
                            .color(c.amber),
                    );
                });

            ui.add_space(8.0);
            Frame::new()
                .fill(c.blue_bg)
                .stroke(Stroke::new(1.0, c.accent))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Pengguna Windows: Jika HP belum terdeteksi di Device Manager, pasang OEM USB Driver resmi.",
                                "Windows Users: If your phone does not appear in Device Manager, install the official OEM USB Driver.",
                            ))
                            .size(11.5)
                            .color(c.text_secondary),
                        );
                        ui.hyperlink_to(
                            RichText::new("Google OEM USB Drivers →")
                                .size(11.5)
                                .color(c.accent)
                                .strong(),
                            "https://developer.android.com/studio/run/oem-usb",
                        );
                    });
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(tr(
                        lang,
                        "Pakai Wi-Fi ADB (Tanpa Kabel)",
                        "Use Wi-Fi ADB (No Cable)",
                    ))
                    .clicked()
                {
                    open_wireless = true;
                    close = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(
                        ui,
                        &c,
                        tr(lang, "Mengerti, Tutup", "Got It, Close"),
                        true,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });
        });

        if close {
            self.show_usb_guide_modal = false;
        }
        if open_wireless {
            self.show_wireless_modal = true;
        }
    }

    fn render_media_confirmation_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some(modal) = self.pending_media_modal.take() else {
            return;
        };
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut keep_open = true;
        let mut confirmed = false;
        let total_bytes: u64 = modal.files.iter().map(|f| f.size_bytes).sum();

        let title = if !modal.delete_from_phone {
            tr(
                lang,
                "Konfirmasi Backup Media ke PC",
                "Confirm Media Backup to PC",
            )
        } else if modal.backup_to_pc {
            tr(
                lang,
                "Konfirmasi Backup & Hapus Media",
                "Confirm Backup & Delete Media",
            )
        } else {
            tr(
                lang,
                "Konfirmasi Hapus Permanen Media",
                "Confirm Permanent Media Delete",
            )
        };

        egui::Window::new(title)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.dry_run {
                        badge(ui, "DRY RUN", c.accent, c.blue_bg);
                    }
                    if modal.backup_to_pc {
                        badge(
                            ui,
                            tr(lang, "Backup ke PC: AKTIF", "Backup to PC: ON"),
                            c.green,
                            c.green_bg,
                        );
                    } else if modal.delete_from_phone {
                        badge(
                            ui,
                            tr(lang, "TANPA BACKUP (PERMANEN)", "NO BACKUP (PERMANENT)"),
                            c.red,
                            c.red_bg,
                        );
                    }
                    badge(
                        ui,
                        &format!("{} file • ~{}", modal.files.len(), format_bytes(total_bytes)),
                        c.amber,
                        c.amber_bg,
                    );
                });
                ui.add_space(8.0);

                if modal.delete_from_phone && !modal.backup_to_pc {
                    Frame::new()
                        .fill(c.red_bg)
                        .stroke(Stroke::new(1.0, c.red_border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "PERINGATAN: Foto/video yang dihapus tanpa backup ke PC tidak dapat dikembalikan lewat ADB.",
                                    "WARNING: Deleting photos/videos without PC backup is permanent and cannot be undone via ADB.",
                                ))
                                .strong()
                                .size(12.0)
                                .color(c.red),
                            );
                        });
                    ui.add_space(8.0);
                }

                Frame::new()
                    .fill(c.bg_card_alt)
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                            for f in &modal.files {
                                ui.horizontal(|ui| {
                                    status_dot(ui, c.amber, 2.5);
                                    ui.label(RichText::new(&f.file_name).strong().size(12.0));
                                    ui.label(
                                        RichText::new(format!(
                                            "({}) — {}",
                                            format_bytes(f.size_bytes),
                                            f.folder_display
                                        ))
                                        .size(11.0)
                                        .color(c.muted),
                                    );
                                });
                            }
                        });
                    });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cta_lbl = if self.dry_run {
                            tr(lang, "Jalankan Simulasi", "Run Simulation")
                        } else if !modal.delete_from_phone {
                            tr(lang, "Mulai Backup ke PC", "Start PC Backup")
                        } else if modal.backup_to_pc {
                            tr(lang, "Backup & Hapus Sekarang", "Backup & Delete Now")
                        } else {
                            tr(lang, "Hapus Permanen", "Delete Permanently")
                        };
                        let cta_col = if self.dry_run || !modal.delete_from_phone {
                            c.accent_btn
                        } else {
                            c.danger_btn
                        };
                        if primary_button(ui, &c, cta_lbl, true, cta_col).clicked() {
                            confirmed = true;
                            keep_open = false;
                        }
                        if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                            keep_open = false;
                        }
                    });
                });
            });

        if confirmed {
            self.trigger_process_media(modal);
        } else if keep_open {
            self.pending_media_modal = Some(modal);
        }
    }

    fn render_backup_manager_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        if !self.show_backup_manager {
            return;
        }
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut refresh = false;
        let mut delete_req: Option<PendingBackupDelete> = None;
        let mut confirm_delete = false;
        let mut cancel_delete = false;
        let mut load_restore_dir: Option<String> = None;
        let mut export_csv = false;

        egui::Window::new(tr(lang, "Backup Manager", "Backup Manager"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(620.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Backup APK & media lokal milik Slimdroid.",
                            "Local APK and media backups owned by Slimdroid.",
                        ))
                        .size(12.0)
                        .color(c.muted),
                    );
                });
                ui.add_space(8.0);

                let Some(overview) = self.backup_overview.as_ref() else {
                    ui.label(
                        RichText::new(tr(lang, "Memuat...", "Loading..."))
                            .size(12.0)
                            .color(c.muted),
                    );
                    return;
                };

                ui.horizontal_wrapped(|ui| {
                    badge(
                        ui,
                        &format!(
                            "{} APK • {}",
                            overview.apk_entries.len(),
                            format_bytes(overview.apk_total_bytes)
                        ),
                        c.green,
                        c.green_bg,
                    );
                    badge(
                        ui,
                        &format!(
                            "{} media • {}",
                            overview.media_devices.len(),
                            format_bytes(overview.media_total_bytes)
                        ),
                        c.blue,
                        c.blue_bg,
                    );
                    badge(
                        ui,
                        &format!(
                            "{} {}",
                            tr(lang, "Total", "Total"),
                            format_bytes(overview.total_bytes())
                        ),
                        c.amber,
                        c.amber_bg,
                    );
                    if ui.button(tr(lang, "Segarkan", "Refresh")).clicked() {
                        refresh = true;
                    }
                    if ui.button(tr(lang, "Buka Folder Backup", "Open Backup Folder")).clicked() {
                        let dir = crate::history::history_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        reveal_in_file_manager(&dir, false);
                    }
                    if ui
                        .button(tr(lang, "Export CSV", "Export CSV"))
                        .on_hover_text(tr(
                            lang,
                            "Simpan inventaris backup APK & media ke file CSV di folder exports.",
                            "Save the APK & media backup inventory to a CSV file in exports.",
                        ))
                        .clicked()
                    {
                        export_csv = true;
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.backup_search)
                            .desired_width(240.0)
                            .hint_text(tr(
                                lang,
                                "Cari serial / paket / perangkat...",
                                "Search serial / package / device...",
                            )),
                    );
                    if !self.backup_search.is_empty() && ui.small_button("✕").clicked() {
                        self.backup_search.clear();
                    }
                });
                ui.add_space(6.0);

                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "Backup APK", "APK Backups"))
                            .strong()
                            .size(12.0)
                            .color(c.text_secondary),
                    );
                    if overview.apk_entries.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Belum ada backup APK.",
                                "No APK backups yet.",
                            ))
                            .size(11.0)
                            .color(c.muted),
                        );
                    }
                    let search = self.backup_search.trim().to_string();
                    let visible_apks: Vec<&crate::history::ApkBackupEntry> = overview
                        .apk_entries
                        .iter()
                        .filter(|e| {
                            let haystack = format!("{} {}", e.serial, e.package_name);
                            crate::models::matches_all_tokens(&haystack, &search)
                        })
                        .collect();
                    if !search.trim().is_empty() && visible_apks.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Tidak ada backup APK yang cocok.",
                                "No matching APK backups.",
                            ))
                            .size(11.0)
                            .color(c.muted),
                        );
                    }
                    for entry in visible_apks {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} {} ({})",
                                    entry.serial,
                                    entry.package_name,
                                    format_bytes(entry.size_bytes)
                                ))
                                .size(11.5),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    entry.file_count,
                                    tr(lang, "APK", "APK")
                                ))
                                .size(10.5)
                                .color(c.muted),
                            );
                            if ui
                                .small_button(tr(lang, "Hapus", "Delete"))
                                .on_hover_text(tr(
                                    lang,
                                    "Hapus folder backup APK untuk paket ini.",
                                    "Delete the APK backup folder for this package.",
                                ))
                                .clicked()
                            {
                                delete_req = Some(PendingBackupDelete::Apk {
                                    serial: entry.serial.clone(),
                                    package_name: entry.package_name.clone(),
                                    size_bytes: entry.size_bytes,
                                });
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.label(
                        RichText::new(tr(lang, "Backup Media", "Media Backups"))
                            .strong()
                            .size(12.0)
                            .color(c.text_secondary),
                    );
                    if overview.media_devices.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Belum ada backup media.",
                                "No media backups yet.",
                            ))
                            .size(11.0)
                            .color(c.muted),
                        );
                    }
                    let visible_media: Vec<&crate::history::MediaBackupEntry> = overview
                        .media_devices
                        .iter()
                        .filter(|m| {
                            crate::models::matches_all_tokens(&m.device_dir, &search)
                        })
                        .collect();
                    if !search.trim().is_empty() && visible_media.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Tidak ada backup media yang cocok.",
                                "No matching media backups.",
                            ))
                            .size(11.0)
                            .color(c.muted),
                        );
                    }
                    for media in visible_media {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    media.device_dir,
                                    format_bytes(media.size_bytes)
                                ))
                                .size(11.5),
                            );
                            if ui
                                .small_button(tr(lang, "Pulihkan", "Restore"))
                                .on_hover_text(tr(
                                    lang,
                                    "Pilih file backup lalu dorong kembali ke HP lewat adb push.",
                                    "Pick backup files then push them back to the phone via adb push.",
                                ))
                                .clicked()
                            {
                                load_restore_dir = Some(media.device_dir.clone());
                            }
                            if ui
                                .small_button(tr(lang, "Hapus", "Delete"))
                                .on_hover_text(tr(
                                    lang,
                                    "Hapus folder backup media perangkat ini.",
                                    "Delete this device's media backup folder.",
                                ))
                                .clicked()
                            {
                                delete_req = Some(PendingBackupDelete::Media {
                                    device_dir: media.device_dir.clone(),
                                    size_bytes: media.size_bytes,
                                });
                            }
                        });
                    }
                });

                // Media restore panel: explicitly pick files from the local
                // backup folder, then push them back to the connected phone.
                if let Some(dir) = self.media_restore_device.clone() {
                    ui.add_space(6.0);
                    ui.separator();
                    Frame::new()
                        .fill(c.blue_bg)
                        .stroke(Stroke::new(1.0, c.accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            let active_connected = self.active_device_info.is_some();
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {dir}",
                                        tr(lang, "Pulihkan Media", "Restore Media")
                                    ))
                                    .strong()
                                    .size(12.0),
                                );
                                if !active_connected {
                                    badge(
                                        ui,
                                        tr(lang, "HP TIDAK TERHUBUNG", "NO PHONE CONNECTED"),
                                        c.amber,
                                        c.amber_bg,
                                    );
                                }
                            });
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "File yang sudah ada di HP dilewati, tidak ditimpa.",
                                    "Files already present on the phone are skipped, never overwritten.",
                                ))
                                .size(11.0)
                                .color(c.text_secondary),
                            );
                            ui.add_space(4.0);
                            if self.media_restore_items.is_empty() {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Folder backup ini tidak berisi file media yang bisa dipulihkan.",
                                        "This backup folder has no restorable media files.",
                                    ))
                                    .size(11.5)
                                    .color(c.muted),
                                );
                            } else {
                                ui.horizontal(|ui| {
                                    if ui.small_button(tr(lang, "Pilih Semua", "Select All")).clicked()
                                    {
                                        for item in &self.media_restore_items {
                                            self.selected_media_restore.insert(
                                                item.local_path.to_string_lossy().to_string(),
                                            );
                                        }
                                    }
                                    if ui.small_button(tr(lang, "Kosongkan", "Clear")).clicked() {
                                        self.selected_media_restore.clear();
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {}",
                                            self.selected_media_restore.len(),
                                            self.media_restore_items.len()
                                        ))
                                        .size(11.0)
                                        .color(c.muted),
                                    );
                                });
                                ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                                    for item in &self.media_restore_items {
                                        let key = item.local_path.to_string_lossy().to_string();
                                        let mut checked =
                                            self.selected_media_restore.contains(&key);
                                        if ui
                                            .checkbox(
                                                &mut checked,
                                                format!(
                                                    "{} ({})",
                                                    item.remote_path,
                                                    format_bytes(item.size_bytes)
                                                ),
                                            )
                                            .changed()
                                        {
                                            if checked {
                                                self.selected_media_restore.insert(key);
                                            } else {
                                                self.selected_media_restore.remove(&key);
                                            }
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                                if !self.pending_media_restore_confirm {
                                    let can_restore = active_connected
                                        && !self.is_busy()
                                        && !self.selected_media_restore.is_empty();
                                    if primary_button(
                                        ui,
                                        &c,
                                        &format!(
                                            "{} ({})",
                                            tr(lang, "Restore ke HP", "Restore to Phone"),
                                            self.selected_media_restore.len()
                                        ),
                                        can_restore,
                                        c.accent_btn,
                                    )
                                    .clicked()
                                    {
                                        self.pending_media_restore_confirm = true;
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Restore file terpilih ke HP sekarang? File yang sudah ada akan dilewati.",
                                            "Restore the selected files to the phone now? Existing files will be skipped.",
                                        ))
                                        .size(11.5)
                                        .color(c.text_secondary),
                                    );
                                    ui.horizontal(|ui| {
                                        if primary_button(
                                            ui,
                                            &c,
                                            tr(lang, "Ya, Restore", "Yes, Restore"),
                                            active_connected && !self.is_busy(),
                                            c.accent_btn,
                                        )
                                        .clicked()
                                        {
                                            self.pending_media_restore_confirm = false;
                                            self.trigger_restore_media();
                                        }
                                        if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                                            self.pending_media_restore_confirm = false;
                                        }
                                    });
                                }
                                if let Some(res) = &self.last_media_restore_result {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "{}: {} dipulihkan, {} dilewati, {} gagal (~{})",
                                            tr(lang, "Hasil Terakhir", "Last Result"),
                                            res.restored_count,
                                            res.skipped_existing,
                                            res.failed_count,
                                            format_bytes(res.bytes_restored)
                                        ))
                                        .size(11.0)
                                        .color(c.green),
                                    );
                                }
                            }
                        });
                }

                if let Some(pending) = &self.pending_delete_backup {
                    ui.add_space(8.0);
                    Frame::new()
                        .fill(c.red_bg)
                        .stroke(Stroke::new(1.0, c.red_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            let what = match pending {
                                PendingBackupDelete::Apk {
                                    serial,
                                    package_name,
                                    size_bytes,
                                } => format!(
                                    "{} / {} ({})",
                                    serial,
                                    package_name,
                                    format_bytes(*size_bytes)
                                ),
                                PendingBackupDelete::Media {
                                    device_dir,
                                    size_bytes,
                                } => format!(
                                    "{device_dir} ({})",
                                    format_bytes(*size_bytes)
                                ),
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{}: {what}",
                                    tr(
                                        lang,
                                        "Hapus backup ini permanen?",
                                        "Permanently delete this backup?"
                                    )
                                ))
                                .strong()
                                .color(c.red),
                            );
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "File backup akan dihapus dari komputer ini dan tidak bisa dikembalikan dari Slimdroid.",
                                    "Backup files will be removed from this computer and cannot be restored from Slimdroid.",
                                ))
                                .size(11.0)
                                .color(c.text_secondary),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if primary_button(
                                    ui,
                                    &c,
                                    tr(lang, "Ya, Hapus", "Yes, Delete"),
                                    true,
                                    c.danger_btn,
                                )
                                .clicked()
                                {
                                    confirm_delete = true;
                                }
                                if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                                    cancel_delete = true;
                                }
                            });
                        });
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr(lang, "Tutup", "Close")).clicked() {
                            close = true;
                        }
                    });
                });
            });

        if export_csv {
            // Take the overview out of the borrow so the CSV writer and the UI
            // logger never hold it at the same time.
            let overview = self.backup_overview.take();
            if let Some(overview) = overview {
                match crate::history::write_backup_overview_csv_report(&overview) {
                    Ok(path) => {
                        self.log(format!("Backup inventory CSV exported: {}", path.display()));
                        self.toast = Some((
                            format!(
                                "{}: {}",
                                tr(lang, "CSV backup diexport", "Backup CSV exported"),
                                path.display()
                            ),
                            c.green,
                        ));
                        reveal_in_file_manager(&path, true);
                    }
                    Err(e) => self.toast = Some((e, c.red)),
                }
                self.backup_overview = Some(overview);
            }
        }
        if let Some(dir) = load_restore_dir {
            self.load_media_restore_for_device(&dir);
        }
        if refresh {
            self.refresh_backup_overview();
        }
        if let Some(pending) = delete_req {
            self.pending_delete_backup = Some(pending);
        }
        if cancel_delete {
            self.pending_delete_backup = None;
        }
        if confirm_delete && let Some(pending) = self.pending_delete_backup.take() {
            self.apply_backup_delete(pending);
        }
        if close {
            self.show_backup_manager = false;
            self.pending_delete_backup = None;
        }
    }

    /// Confirms removal of one saved session. Backup files stay on disk, and
    /// the device profile itself is untouched.
    fn render_delete_session_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some((serial, session_id, timestamp)) = self.pending_delete_session.clone() else {
            return;
        };
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(tr(lang, "Hapus Sesi Riwayat?", "Delete History Session?"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(430.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Satu sesi akan dihapus dari riwayat perangkat ini.",
                        "One session will be removed from this device's history.",
                    ))
                    .size(12.0)
                    .color(c.text_secondary),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(timestamp.clone()).strong().size(12.5));
                ui.label(RichText::new(format!("Serial: {serial}")).size(11.0));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Setelah dihapus, sesi ini tidak bisa di-Undo atau di-Retry. File backup APK/media tetap ada di komputer.",
                        "Once removed, this session can no longer be undone or retried. APK/media backup files stay on your computer.",
                    ))
                    .size(11.0)
                    .color(c.muted),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            &c,
                            tr(lang, "Ya, Hapus Sesi", "Yes, Delete Session"),
                            true,
                            c.danger_btn,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });

        if confirm {
            self.pending_delete_session = None;
            self.delete_history_session(&serial, &session_id);
        } else if cancel {
            self.pending_delete_session = None;
        }
    }

    /// Confirms deletion of a custom preset. Built-in presets can never be
    /// deleted, and cancelling leaves the stored list untouched.
    fn render_delete_preset_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some((id, name)) = self.pending_delete_preset.clone() else {
            return;
        };
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(tr(lang, "Hapus Preset Kustom?", "Delete Custom Preset?"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Preset ini akan dihapus dari daftar kustom Anda.",
                        "This preset will be removed from your custom list.",
                    ))
                    .size(12.0)
                    .color(c.text_secondary),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(name.clone()).strong().size(12.5));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Paket di HP tidak berubah; hanya definisi preset yang hilang.",
                        "Nothing on the phone changes; only the preset definition is removed.",
                    ))
                    .size(11.0)
                    .color(c.muted),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            &c,
                            tr(lang, "Ya, Hapus Preset", "Yes, Delete Preset"),
                            true,
                            c.danger_btn,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });

        if confirm {
            self.pending_delete_preset = None;
            self.delete_custom_preset(&id);
        } else if cancel {
            self.pending_delete_preset = None;
        }
    }

    fn render_forget_device_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        let Some(serial) = self.pending_forget_device.clone() else {
            return;
        };
        let c = self.colors();
        let lang = self.settings.language;
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut confirm = false;

        egui::Window::new(tr(
            lang,
            "Hapus Riwayat Perangkat?",
            "Remove Device History?",
        ))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr(
                    lang,
                    "Profil dan seluruh sesi perangkat ini akan dihapus dari history.json.",
                    "This device profile and all of its sessions will be removed from history.json.",
                ))
                .size(12.0)
                .color(c.text_secondary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Serial: {serial}"))
                    .strong()
                    .size(12.0),
            );
            ui.add_space(6.0);
            Frame::new()
                .fill(c.blue_bg)
                .stroke(Stroke::new(1.0, c.accent))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "File backup APK dan media tetap tersimpan di komputer. Hapus terpisah lewat Backup Manager bila ingin membersihkan ruang.",
                            "APK and media backup files stay on this computer. Delete them separately from the Backup Manager to free space.",
                        ))
                        .size(11.0)
                        .color(c.text_secondary),
                    );
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(
                        ui,
                        &c,
                        tr(lang, "Ya, Hapus Riwayat", "Yes, Remove History"),
                        true,
                        c.danger_btn,
                    )
                    .clicked()
                    {
                        confirm = true;
                    }
                    if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                        close = true;
                    }
                });
            });
        });

        if confirm {
            self.pending_forget_device = None;
            self.forget_history_device(&serial);
        } else if close {
            self.pending_forget_device = None;
        }
    }

    fn render_update_available_modal(&mut self, ctx: &egui::Context, backdrop_id: egui::Id) {
        if !self.show_update_modal {
            return;
        }
        let Some(info) = self.available_update().cloned() else {
            self.show_update_modal = false;
            return;
        };

        let c = self.colors();
        let lang = self.settings.language;
        let busy = self.is_busy();
        self.render_backdrop(ctx, backdrop_id);

        let mut close = false;
        let mut dismiss_forever = false;
        let mut trigger_download: Option<(String, String)> = None;

        egui::Window::new(tr(
            lang,
            "Update Slimdroid Tersedia!",
            "Slimdroid Update Available!",
        ))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                brand_emblem(ui, &c, 42.0);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&info.release_name).size(17.0).strong());
                        badge(
                            ui,
                            &format!("{} → {}", info.current_version, info.latest_tag),
                            c.green,
                            c.green_bg,
                        );
                    });
                    let date_note = if info.published_at.is_empty() {
                        tr(lang, "Rilis resmi GitHub", "Official GitHub Release").to_string()
                    } else {
                        format!(
                            "{} • {}",
                            tr(lang, "Dirilis", "Published"),
                            info.published_at
                        )
                    };
                    ui.label(RichText::new(date_note).size(11.5).color(c.muted));
                });
            });

            ui.add_space(10.0);

            // Matched OS binary card
            if let (Some(name), Some(url)) = (&info.asset_name, &info.asset_download_url) {
                Frame::new()
                    .fill(c.blue_bg)
                    .stroke(Stroke::new(1.0, c.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            tool_icon(ui, ToolIconKind::BackupZip, 32.0, c.accent, c.bg_card, true);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Installer Cocok untuk Komputer Anda:",
                                        "Matched Installer for Your Computer:",
                                    ))
                                    .size(11.0)
                                    .color(c.accent)
                                    .strong(),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{name} ({})",
                                        format_bytes(info.asset_size_bytes)
                                    ))
                                    .monospace()
                                    .size(11.5)
                                    .strong(),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if primary_button(
                                        ui,
                                        &c,
                                        tr(lang, "Download Installer", "Download Installer"),
                                        !busy,
                                        c.accent_btn,
                                    )
                                    .clicked()
                                    {
                                        trigger_download = Some((url.clone(), name.clone()));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }

            // Release Notes from GitHub
            ui.label(
                RichText::new(tr(lang, "Catatan Rilis (GitHub):", "Release Notes (GitHub):"))
                    .size(12.0)
                    .strong()
                    .color(c.text_secondary),
            );
            ui.add_space(4.0);
            Frame::new()
                .fill(c.bg_card_alt)
                .stroke(Stroke::new(1.0, c.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                        let notes = if info.release_notes.is_empty() {
                            tr(
                                lang,
                                "Buka halaman GitHub Releases untuk melihat daftar perubahan lengkap.",
                                "Open GitHub Releases to view the full list of changes.",
                            )
                        } else {
                            info.release_notes.as_str()
                        };
                        ui.label(RichText::new(notes).size(12.0).color(c.text_secondary));
                    });
                });

            #[cfg(target_os = "macos")]
            {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Tips macOS: Setelah drag Slimdroid.app baru ke Applications, jalankan `xattr -cr /Applications/Slimdroid.app` jika Gatekeeper muncul.",
                        "macOS tip: After dragging the new Slimdroid.app to Applications, run `xattr -cr /Applications/Slimdroid.app` if prompted by Gatekeeper.",
                    ))
                    .size(11.0)
                    .color(c.muted),
                );
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.hyperlink_to(
                    RichText::new(tr(
                        lang,
                        "Buka GitHub Releases →",
                        "Open GitHub Releases →",
                    ))
                    .color(c.accent)
                    .strong(),
                    &info.release_url,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr(lang, "Ingatkan Nanti", "Remind Later")).clicked() {
                        close = true;
                    }
                    if ui
                        .button(tr(lang, "Abaikan Versi Ini", "Skip This Version"))
                        .clicked()
                    {
                        dismiss_forever = true;
                        close = true;
                    }
                });
            });
        });

        if dismiss_forever {
            self.settings.dismissed_update_tag = Some(info.latest_tag);
            self.persist_settings();
        }
        if close {
            self.show_update_modal = false;
        }
        if let Some((url, name)) = trigger_download {
            self.trigger_download_update_installer(url, name);
        }
    }
}

impl eframe::App for Slimdroid {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_worker();
        self.handle_shortcuts(ui.ctx());
        self.maybe_poll_usb_hotplug(ui.ctx());
        self.maybe_poll_github_updates(ui.ctx());
        if self.is_busy() {
            ui.ctx().request_repaint();
        }

        let c = self.colors();
        let lang = self.settings.language;

        // Top Chrome Bar
        egui::Panel::top("slimdroid_top_bar")
            .frame(
                Frame::new()
                    .fill(c.bg_chrome)
                    .stroke(Stroke::new(1.0, c.border))
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    brand_emblem(ui, &c, 26.0);
                    ui.add_space(2.0);
                    ui.label(RichText::new("Slimdroid").size(16.5).strong().color(c.text));
                    badge(ui, &format!("v{APP_VERSION}"), c.accent, c.blue_bg);

                    if let Some(upd) = self.available_update().cloned() {
                        let upd_btn = egui::Button::new(
                            RichText::new(format!("Update {} ↑", upd.latest_tag))
                                .size(11.0)
                                .strong()
                                .color(c.amber),
                        )
                        .fill(c.amber_bg)
                        .stroke(Stroke::new(1.0, c.amber))
                        .corner_radius(CornerRadius::same(6));
                        if ui
                            .add(upd_btn)
                            .on_hover_text(tr(
                                lang,
                                "Versi baru Slimdroid tersedia di GitHub — klik untuk melihat & mengunduh.",
                                "New Slimdroid release available on GitHub — click to view & download.",
                            ))
                            .clicked()
                        {
                            self.show_update_modal = true;
                        }
                    }

                    ui.separator();

                    let selected_text = self
                        .selected_serial
                        .as_deref()
                        .and_then(|s| self.devices.iter().find(|d| d.serial == s))
                        .map(|d| d.display_name())
                        .unwrap_or_else(|| {
                            tr(lang, "Tidak ada HP terhubung", "No device connected").to_string()
                        });

                    let dot_color = match self.active_device_info.as_ref().map(|d| d.compatibility)
                    {
                        Some(crate::models::CompatibilityStatus::Supported) => c.green,
                        Some(crate::models::CompatibilityStatus::Partial) => c.amber,
                        Some(crate::models::CompatibilityStatus::Unsupported) => c.red,
                        None => c.muted,
                    };
                    status_dot(ui, dot_color, 3.5);

                    let mut changed_serial = None;
                    egui::ComboBox::from_id_salt("device_selector_v1")
                        .width(230.0)
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            if self.devices.is_empty() {
                                ui.label(tr(lang, "Belum ada perangkat ADB", "No ADB devices"));
                            } else {
                                for dev in &self.devices {
                                    let sel = self.selected_serial.as_deref() == Some(&dev.serial);
                                    if ui.selectable_label(sel, dev.display_name()).clicked() {
                                        changed_serial = Some(dev.serial.clone());
                                    }
                                }
                            }
                        });
                    if let Some(new_ser) = changed_serial {
                        self.selected_serial = Some(new_ser);
                        self.wizard_focused_step = None;
                        self.trigger_full_refresh();
                    }

                    if let Some(info) = &self.active_device_info {
                        let (fg, bg, _) = compat_colors(&c, info.compatibility);
                        let short = match info.compatibility {
                            crate::models::CompatibilityStatus::Supported => "SUPPORTED",
                            crate::models::CompatibilityStatus::Partial => "PARTIAL",
                            crate::models::CompatibilityStatus::Unsupported => "NOT READY",
                        };
                        badge(ui, short, fg, bg);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Theme switcher (Dark / Light)
                        let theme_lbl = if self.settings.dark_mode {
                            "Dark"
                        } else {
                            "Light"
                        };
                        if ui
                            .button(theme_lbl)
                            .on_hover_text(tr(
                                lang,
                                "Ganti tema Dark / Light",
                                "Toggle Dark / Light theme",
                            ))
                            .clicked()
                        {
                            self.settings.dark_mode = !self.settings.dark_mode;
                            apply_pro_theme(ui.ctx(), self.settings.dark_mode);
                            self.persist_settings();
                        }

                        // Language switcher (ID / EN)
                        if ui
                            .button(self.settings.language.code())
                            .on_hover_text("Switch Language (Indonesia / English)")
                            .clicked()
                        {
                            self.settings.language = self.settings.language.toggle();
                            self.persist_settings();
                        }

                        if ui
                            .button(if self.show_console {
                                tr(lang, "Tutup Log", "Hide Log")
                            } else {
                                "Console"
                            })
                            .clicked()
                        {
                            self.show_console = !self.show_console;
                        }

                        if ui.button("Wi-Fi ADB").clicked() {
                            self.show_wireless_modal = true;
                        }

                        if ui
                            .add_enabled(!self.is_busy(), egui::Button::new("Refresh"))
                            .clicked()
                        {
                            self.trigger_full_refresh();
                        }

                        if let Some(msg) = &self.busy_message {
                            ui.spinner();
                            ui.label(RichText::new(msg).size(11.5).color(c.accent));
                        }
                    });
                });
            });

        // Bottom Console Drawer
        if self.show_console {
            egui::Panel::bottom("slimdroid_console_panel")
                .resizable(true)
                .default_size(144.0)
                .frame(
                    Frame::new()
                        .fill(if c.dark {
                            Color32::from_rgb(10, 13, 19)
                        } else {
                            Color32::from_rgb(236, 240, 246)
                        })
                        .stroke(Stroke::new(1.0, c.border))
                        .inner_margin(Margin::same(10)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ADB ACTIVITY CONSOLE")
                                .size(11.0)
                                .strong()
                                .color(c.accent),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Clear").clicked() {
                                self.logs.clear();
                                self.console_filter.clear();
                            }
                            if ui
                                .small_button(tr(lang, "Export Log", "Export Log"))
                                .on_hover_text(tr(
                                    lang,
                                    "Simpan isi console ke file teks di folder exports.",
                                    "Write the console contents to a text file in exports.",
                                ))
                                .clicked()
                            {
                                match write_console_log(&self.logs) {
                                    Ok(path) => {
                                        self.log(format!("Log exported: {}", path.display()));
                                        self.toast = Some((
                                            format!(
                                                "{}: {}",
                                                tr(lang, "Log diexport", "Log exported"),
                                                path.display()
                                            ),
                                            c.green,
                                        ));
                                        reveal_in_file_manager(&path, true);
                                    }
                                    Err(e) => self.toast = Some((e, c.red)),
                                }
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.console_filter)
                                .desired_width(220.0)
                                .hint_text(tr(
                                    lang,
                                    "Filter log (beberapa kata)...",
                                    "Filter log (multiple words)...",
                                )),
                        );
                        if !self.console_filter.is_empty() && ui.small_button("✕").clicked() {
                            self.console_filter.clear();
                        }
                        if !self.console_filter.trim().is_empty() {
                            let filter = self.console_filter.trim();
                            let shown = self
                                .logs
                                .iter()
                                .filter(|l| crate::models::matches_all_tokens(l, filter))
                                .count();
                            ui.label(
                                RichText::new(format!("{shown}/{}", self.logs.len()))
                                    .size(10.5)
                                    .color(c.muted),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let filter = self.console_filter.trim();
                            for line in &self.logs {
                                if !filter.is_empty()
                                    && !crate::models::matches_all_tokens(line, filter)
                                {
                                    continue;
                                }
                                ui.label(RichText::new(line).monospace().size(11.0).color(c.muted));
                            }
                        });
                });
        }

        // Left Navigation Sidebar
        egui::Panel::left("slimdroid_sidebar")
            .resizable(false)
            .exact_size(204.0)
            .frame(
                Frame::new()
                    .fill(c.bg_chrome)
                    .stroke(Stroke::new(1.0, c.border))
                    .inner_margin(Margin::same(12)),
            )
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr(lang, "NAVIGASI", "NAVIGATION"))
                        .size(10.5)
                        .strong()
                        .color(c.muted),
                );
                ui.add_space(8.0);

                let active_pkg_n = self.packages.iter().filter(|p| p.is_installed_u0).count();
                let preset_n = self.recommended_presets_for_active_device().len();
                let hist_n = self.history.devices.len();

                let dev_badge = match self.active_device_info.as_ref().map(|d| d.compatibility) {
                    Some(crate::models::CompatibilityStatus::Supported) => Some(("OK", c.green)),
                    Some(crate::models::CompatibilityStatus::Partial) => Some(("!", c.amber)),
                    Some(crate::models::CompatibilityStatus::Unsupported) => Some(("✕", c.red)),
                    None => None,
                };

                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::DeviceCheck,
                    ToolIconKind::ShieldCheck,
                    tr(lang, "Device Check", "Device Check"),
                    dev_badge.map(|(t, col)| (t.to_string(), col)),
                );
                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::Presets,
                    ToolIconKind::Bolt,
                    "Quick Presets",
                    Some((preset_n.to_string(), c.accent)),
                );
                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::Packages,
                    ToolIconKind::Boxes,
                    "Packages",
                    if active_pkg_n > 0 {
                        Some((active_pkg_n.to_string(), c.muted))
                    } else {
                        None
                    },
                );
                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::History,
                    ToolIconKind::HistoryClock,
                    "History",
                    if hist_n > 0 {
                        Some((hist_n.to_string(), c.muted))
                    } else {
                        None
                    },
                );
                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::Tools,
                    ToolIconKind::Cache,
                    "Tools",
                    Some(("3".to_string(), c.green)),
                );

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                let about_badge = if self.available_update().is_some() {
                    Some(("UPDATE".to_string(), c.amber))
                } else {
                    Some((format!("v{APP_VERSION}"), c.accent))
                };
                nav_item(
                    ui,
                    &c,
                    &mut self.active_tab,
                    ActiveTab::About,
                    ToolIconKind::InfoSpark,
                    tr(lang, "About & Info", "About & Info"),
                    about_badge,
                );

                // Anchored bottom status card
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    Frame::new()
                        .fill(c.bg_card_alt)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if let Some(info) = &self.active_device_info {
                                ui.horizontal(|ui| {
                                    status_dot(ui, c.green, 3.0);
                                    ui.label(
                                        RichText::new(info.friendly_title()).strong().size(12.0),
                                    );
                                });
                                ui.label(RichText::new(&info.os_display).size(10.5).color(c.muted));
                                if let Some(st) = &info.storage {
                                    ui.add_space(5.0);
                                    let frac = (st.use_percent as f32 / 100.0).clamp(0.0, 1.0);
                                    ui.add(
                                        ProgressBar::new(frac)
                                            .desired_height(6.0)
                                            .corner_radius(CornerRadius::same(3)),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {} ({}%)",
                                            st.used, st.size, st.use_percent
                                        ))
                                        .size(10.0)
                                        .color(c.muted),
                                    );
                                }
                            } else {
                                ui.horizontal(|ui| {
                                    status_dot(ui, c.muted, 3.0);
                                    ui.label(
                                        RichText::new(tr(lang, "Belum terhubung", "Not connected"))
                                            .size(11.5)
                                            .color(c.muted),
                                    );
                                });
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Colok USB / Wi-Fi ADB",
                                        "Plug USB / Wi-Fi ADB",
                                    ))
                                    .size(10.5)
                                    .color(c.muted),
                                );
                            }
                        });
                });
            });

        // Main Workspace
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(c.bg_canvas)
                    .inner_margin(Margin::same(16)),
            )
            .show(ui, |ui| {
                wizard_bar::render(self, ui);
                ui.add_space(12.0);

                // Automatic GitHub Update Notification Banner (dismissible per session or per version)
                if let Some(upd) = self.available_update().cloned()
                    && !self.hide_update_banner_session
                    && self.settings.dismissed_update_tag.as_deref() != Some(upd.latest_tag.as_str())
                {
                    let busy = self.is_busy();
                    let mut dl_now: Option<(String, String)> = None;
                    let mut open_modal = false;
                    let mut skip_ver = false;

                    Frame::new()
                        .fill(c.amber_bg)
                        .stroke(Stroke::new(1.2, c.amber))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                tool_icon(ui, ToolIconKind::Bolt, 30.0, c.amber, c.bg_card, true);
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        badge(ui, "UPDATE TERSEDIA", c.amber, c.bg_card);
                                        ui.label(
                                            RichText::new(format!(
                                                "Slimdroid {} ({}: {})",
                                                upd.latest_tag,
                                                tr(lang, "terpasang", "installed"),
                                                upd.current_version
                                            ))
                                            .strong()
                                            .size(13.0),
                                        );
                                        if upd.asset_size_bytes > 0 {
                                            badge(
                                                ui,
                                                &format_bytes(upd.asset_size_bytes),
                                                c.text_secondary,
                                                c.bg_card,
                                            );
                                        }
                                    });
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Rilis terbaru tersedia di GitHub. Klik Update untuk melihat catatan rilis & mengunduh installer otomatis.",
                                            "A new GitHub release is ready. Click Update to view release notes & download the matched installer.",
                                        ))
                                        .size(11.5)
                                        .color(c.text_secondary),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("✕")
                                            .on_hover_text(tr(lang, "Tutup sesi ini", "Hide for this session"))
                                            .clicked()
                                        {
                                            self.hide_update_banner_session = true;
                                        }
                                        if ui
                                            .button(tr(lang, "Abaikan", "Skip"))
                                            .on_hover_text(tr(
                                                lang,
                                                "Jangan tampilkan banner lagi untuk versi ini",
                                                "Skip notification for this version",
                                            ))
                                            .clicked()
                                        {
                                            skip_ver = true;
                                        }
                                        if let (Some(name), Some(url)) =
                                            (&upd.asset_name, &upd.asset_download_url)
                                            && ui
                                                .add_enabled(
                                                    !busy,
                                                    egui::Button::new(tr(
                                                        lang,
                                                        "Download Langsung",
                                                        "Direct Download",
                                                    )),
                                                )
                                                .clicked()
                                        {
                                            dl_now = Some((url.clone(), name.clone()));
                                        }
                                        if primary_button(
                                            ui,
                                            &c,
                                            tr(lang, "Lihat & Update", "View & Update"),
                                            true,
                                            c.accent_btn,
                                        )
                                        .clicked()
                                        {
                                            open_modal = true;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(10.0);

                    if skip_ver {
                        self.settings.dismissed_update_tag = Some(upd.latest_tag);
                        self.persist_settings();
                    }
                    if open_modal {
                        self.show_update_modal = true;
                    }
                    if let Some((url, name)) = dl_now {
                        self.trigger_download_update_installer(url, name);
                    }
                }

                if let Some((msg, color)) = self.toast.clone() {
                    Frame::new()
                        .fill(c.bg_card)
                        .stroke(Stroke::new(1.0, color))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                status_dot(ui, color, 3.0);
                                ui.label(RichText::new(msg).color(color).strong().size(12.5));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("✕").clicked() {
                                            self.toast = None;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(10.0);
                }

                match self.active_tab {
                    ActiveTab::DeviceCheck => device_view::render(self, ui),
                    ActiveTab::Presets => presets_view::render(self, ui),
                    ActiveTab::Packages => packages_view::render(self, ui),
                    ActiveTab::History => history_view::render(self, ui),
                    ActiveTab::Tools => tools_view::render(self, ui),
                    ActiveTab::About => about_view::render(self, ui),
                }
            });

        let scope = ui.scope_id();
        self.render_confirmation_modal(ui.ctx(), scope.with("modal_confirm_bg"));
        self.render_wireless_modal(ui.ctx(), scope.with("modal_wireless_bg"));
        self.render_usb_guide_modal(ui.ctx(), scope.with("modal_usb_guide_bg"));
        self.render_media_confirmation_modal(ui.ctx(), scope.with("modal_media_bg"));
        self.render_update_available_modal(ui.ctx(), scope.with("modal_update_bg"));
        self.render_backup_manager_modal(ui.ctx(), scope.with("modal_backup_manager_bg"));
        self.render_forget_device_modal(ui.ctx(), scope.with("modal_forget_device_bg"));
        self.render_delete_preset_modal(ui.ctx(), scope.with("modal_delete_preset_bg"));
        self.render_delete_session_modal(ui.ctx(), scope.with("modal_delete_session_bg"));
        self.render_completion_summary_modal(ui.ctx(), scope.with("modal_summary_bg"));
    }
}

fn nav_item(
    ui: &mut egui::Ui,
    c: &ThemeColors,
    current: &mut ActiveTab,
    target: ActiveTab,
    icon: ToolIconKind,
    label: &str,
    right_badge: Option<(String, Color32)>,
) {
    let selected = *current == target;
    let width = ui.available_width();
    let height = 36.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *current = target;
    }

    let bg = if selected {
        c.blue_bg
    } else if resp.hovered() {
        c.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), bg);

    if selected {
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.top() + 7.0),
            egui::vec2(3.0, height - 14.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), c.accent);
    }

    let icon_col = if selected { c.accent } else { c.muted };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 21.0, rect.center().y),
        egui::vec2(15.0, 15.0),
    );
    paint_mini_icon(painter, icon_rect, icon, icon_col);

    let text_col = if selected { c.text } else { c.text_secondary };
    painter.text(
        egui::pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_col,
    );

    if let Some((b_text, b_col)) = right_badge {
        painter.text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            b_text,
            egui::FontId::proportional(11.0),
            b_col,
        );
    }

    ui.add_space(3.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_digit_maps_to_navigation_tabs() {
        assert_eq!(tab_for_shortcut(1), Some(ActiveTab::DeviceCheck));
        assert_eq!(tab_for_shortcut(2), Some(ActiveTab::Presets));
        assert_eq!(tab_for_shortcut(3), Some(ActiveTab::Packages));
        assert_eq!(tab_for_shortcut(4), Some(ActiveTab::History));
        assert_eq!(tab_for_shortcut(5), Some(ActiveTab::Tools));
        assert_eq!(tab_for_shortcut(6), Some(ActiveTab::About));
        assert_eq!(tab_for_shortcut(0), None);
        assert_eq!(tab_for_shortcut(7), None);
    }

    fn entry(pkg: &str, is_system: bool) -> PackageEntry {
        PackageEntry {
            package_name: pkg.into(),
            apk_path: format!("/system/app/{pkg}.apk"),
            apk_size_bytes: 0,
            is_system,
            is_installed_u0: true,
            is_disabled: false,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: false,
            known_meta: None,
            auto_flag_reason: None,
        }
    }

    fn failed(pkg: &str, action: DebloatAction) -> ActionResultRecord {
        ActionResultRecord {
            package_name: pkg.into(),
            label: pkg.into(),
            action,
            success: false,
            raw_output: "boom".into(),
            is_system: true,
            restored: false,
            backup_apk_dir: None,
            size_bytes: 0,
        }
    }

    #[test]
    fn retry_plan_keeps_failed_actions_and_drops_missing_or_protected() {
        let packages = vec![
            entry("com.a", true),
            entry("com.b", true),
            entry("com.c", true),
        ];
        let records = vec![
            failed("com.a", DebloatAction::UninstallUser0),
            failed("com.b", DebloatAction::Disable),
            failed("com.c", DebloatAction::UninstallUser0),
            failed("com.gone", DebloatAction::UninstallUser0),
        ];
        let plan = plan_failed_retry(&records, &packages, &["com.c".to_string()]);
        assert_eq!(plan.missing, 1);
        assert_eq!(plan.protected, 1);
        let queued: Vec<(String, DebloatAction)> = plan
            .queue
            .iter()
            .map(|(e, a)| (e.package_name.clone(), *a))
            .collect();
        assert_eq!(
            queued,
            vec![
                ("com.a".to_string(), DebloatAction::UninstallUser0),
                ("com.b".to_string(), DebloatAction::Disable),
            ]
        );
    }

    #[test]
    fn retry_plan_still_allows_restore_of_protected_package() {
        let packages = vec![entry("com.a", true)];
        let records = vec![failed("com.a", DebloatAction::RestoreExisting)];
        let plan = plan_failed_retry(&records, &packages, &["com.a".to_string()]);
        assert_eq!(plan.protected, 0);
        assert_eq!(plan.queue.len(), 1);
        assert_eq!(plan.queue[0].1, DebloatAction::RestoreExisting);
    }
}
