mod adb;
mod app;
mod history;
mod i18n;
mod models;
mod network;
mod presets;
mod ui;

use adb::AdbClient;
use app::Slimdroid;
use i18n::Language;
use network::{init_tls, load_cached_uad_database};
use presets::{builtin_presets, resolve_preset_matches_excluding};

fn main() -> eframe::Result {
    init_tls();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Slimdroid v{}", network::APP_VERSION);
        return Ok(());
    }
    if args.iter().any(|a| a == "--check") {
        let json = args.iter().any(|a| a == "--json");
        run_cli_check(json);
        return Ok(());
    }
    if args.iter().any(|a| a == "--history") {
        let json = args.iter().any(|a| a == "--json");
        run_cli_history(json);
        return Ok(());
    }
    if let Some(fmt) = report_flag_value(&args) {
        run_cli_report(&fmt);
        return Ok(());
    }
    if args.iter().any(|a| a == "--backup") {
        let with_media = args.iter().any(|a| a == "--with-media");
        run_cli_backup(with_media);
        return Ok(());
    }
    if args.iter().any(|a| a == "--presets") {
        let json = args.iter().any(|a| a == "--json");
        run_cli_presets(json);
        return Ok(());
    }
    if let Some(serial) = restore_script_flag_value(&args) {
        run_cli_restore_script(&serial);
        return Ok(());
    }
    if let Some(path) = import_flag_value(&args) {
        run_cli_import(&path);
        return Ok(());
    }
    if let Some(path) = preview_import_flag_value(&args) {
        let json = args.iter().any(|a| a == "--json");
        run_cli_preview_import(&path, json);
        return Ok(());
    }
    if let Some(path) = verify_backup_flag_value(&args) {
        let json = args.iter().any(|a| a == "--json");
        run_cli_verify_backup(&path, json);
        return Ok(());
    }
    if let Some(pkg) = explain_flag_value(&args) {
        let json = args.iter().any(|a| a == "--json");
        run_cli_explain(&pkg, json);
        return Ok(());
    }
    if let Some(pkg) = package_flag_value(&args, "--protect") {
        run_cli_protect(&pkg, true);
        return Ok(());
    }
    if let Some(pkg) = package_flag_value(&args, "--unprotect") {
        run_cli_protect(&pkg, false);
        return Ok(());
    }
    if args.iter().any(|a| a == "--protections") {
        let json = args.iter().any(|a| a == "--json");
        run_cli_protections(json);
        return Ok(());
    }
    if args.iter().any(|a| a == "--doctor") {
        let json = args.iter().any(|a| a == "--json");
        run_cli_doctor(json);
        return Ok(());
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_cli_help();
        return Ok(());
    }

    // No argument opens the desktop UI. Every recognised flag returns above,
    // so an argument still present here is a typo or an incomplete flag (for
    // example `--json` alone or `--histroy`). Launching the GUI would hang a
    // headless script and hide the mistake, so fail fast with exit code 2.
    if let Some(bad) = args.first() {
        eprintln!("Slimdroid: unrecognized or incomplete argument: {bad}");
        eprintln!(
            "Run `Slimdroid --help` for the list of options; run without arguments to open the app."
        );
        std::process::exit(2);
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Slimdroid — Android Debloater")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([980.0, 660.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Slimdroid",
        options,
        Box::new(|cc| Ok(Box::new(Slimdroid::new(cc)))),
    )
}

/// Extracts the format of `--report <md|csv>` (also accepts `--report=md`).
/// Returns None when the flag is absent or the format is unknown; an unknown
/// format is handled by `report_flag_value` reporting it on stderr.
fn report_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--report" {
            let value = args.get(i + 1).map(|s| s.to_ascii_lowercase());
            match value.as_deref() {
                Some("md") | Some("markdown") => return Some("md".into()),
                Some("csv") => return Some("csv".into()),
                Some("json") => return Some("json".into()),
                other => {
                    eprintln!(
                        "Slimdroid: --report needs 'md', 'csv' or 'json' (got {:?})",
                        other.unwrap_or("nothing")
                    );
                    std::process::exit(2);
                }
            }
        }
        if let Some(value) = a.strip_prefix("--report=") {
            match value.to_ascii_lowercase().as_str() {
                "md" | "markdown" => return Some("md".into()),
                "csv" => return Some("csv".into()),
                "json" => return Some("json".into()),
                other => {
                    eprintln!(
                        "Slimdroid: --report needs 'md', 'csv' or 'json' (got {:?})",
                        other
                    );
                    std::process::exit(2);
                }
            }
        }
        i += 1;
    }
    None
}

/// Extracts the serial from `--restore-script <serial>` (also `--restore-script=<serial>`).
/// A missing value prints usage to stderr and exits 2 so a script can tell the
/// two failure modes apart from an unknown serial (exit 1).
fn restore_script_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--restore-script" {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: --restore-script needs a device serial");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix("--restore-script=") {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: --restore-script needs a device serial");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Prints the standalone restore script for one saved device to stdout so it
/// can be redirected (`Slimdroid --restore-script SER > restore.sh`). Offline:
/// reads only local history.
fn run_cli_restore_script(serial: &str) {
    let store = history::load_history();
    match store.devices.get(serial) {
        Some(dev) => print!("{}", history::export_restore_script(dev)),
        None => {
            let mut serials: Vec<&String> = store.devices.keys().collect();
            serials.sort();
            eprintln!(
                "Slimdroid: no saved device with serial {:?} (known: {})",
                serial,
                if serials.is_empty() {
                    "none".to_string()
                } else {
                    serials
                        .into_iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            );
            std::process::exit(1);
        }
    }
}

/// Extracts the package id from `--explain <package>` (also `=` form).
fn explain_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--explain" {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: --explain needs a package id");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix("--explain=") {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: --explain needs a package id");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Offline explanation of one package id: what Slimdroid knows about it
/// (builtin metadata or cached UAD-ng entry), which builtin/custom presets
/// list it, and whether the saved protection list covers it. Reads only local
/// files; never touches ADB or the network.
fn run_cli_explain(pkg: &str, json_out: bool) {
    if !models::is_valid_package_name(pkg) {
        eprintln!("Slimdroid: not a valid Android package id: {pkg}");
        std::process::exit(1);
    }
    let uad = load_cached_uad_database();
    let meta = presets::lookup_package_meta_with_uad(pkg, &uad);
    let store = history::load_history();
    let settings = history::load_settings();
    let protected = settings.protected_packages.iter().any(|p| p == pkg);
    let mut listed_in: Vec<String> = presets::builtin_presets()
        .into_iter()
        .filter(|p| p.packages.iter().any(|q| q == pkg))
        .map(|p| p.id)
        .collect();
    listed_in.extend(
        store
            .custom_presets
            .iter()
            .filter(|p| p.packages.iter().any(|q| q == pkg))
            .map(|p| p.id.clone()),
    );
    listed_in.sort();

    if json_out {
        let value = serde_json::json!({
            "package": pkg,
            "known": meta.is_some(),
            "label": meta.as_ref().map(|m| m.label.clone()),
            "category": meta.as_ref().map(|m| m.category.label(Language::En)),
            "safety": meta.as_ref().map(|m| m.safety.label(Language::En)),
            "blocked": meta.as_ref().map(|m| m.safety.is_blocked()).unwrap_or(false),
            "from_uad": meta.as_ref().map(|m| m.from_uad).unwrap_or(false),
            "description": meta.as_ref().map(|m| m.description.clone()),
            "protected": protected,
            "listed_in": listed_in,
            "uad_cache": !uad.is_empty(),
        });
        match serde_json::to_string_pretty(&value) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("JSON error: {e}"),
        }
        return;
    }

    println!("package: {pkg}");
    match &meta {
        Some(m) => {
            println!(
                "known: yes{}",
                if m.from_uad { " (UAD-ng cache)" } else { "" }
            );
            println!("label: {}", m.label);
            println!("category: {}", m.category.label(Language::En));
            println!("safety: {}", m.safety.label(Language::En));
            println!("blocked: {}", m.safety.is_blocked());
            println!("description: {}", m.description);
        }
        None => println!("known: no (not in builtin DB or the local UAD-ng cache)"),
    }
    println!("protected: {protected}");
    if listed_in.is_empty() {
        println!("listed_in: (no preset)");
    } else {
        println!("listed_in: {}", listed_in.join(", "));
    }
}

/// Extracts a package-id argument for a flag that needs one, in both
/// `--flag value` and `--flag=value` forms. A missing value exits 2 so scripts
/// can tell a usage error from a rejected package id (1).
fn package_flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == flag {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: {flag} needs a package id");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix(&format!("{flag}=")) {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: {flag} needs a package id");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Adds or removes one package from the persisted protection list. The list is
/// the guard the UI uses to keep a package out of bulk debloat and presets, so
/// a headless script can shield banking/messaging packages before running.
/// Exit 1 for an invalid package id, 0 otherwise (idempotent on a no-op).
fn run_cli_protect(pkg: &str, protect: bool) {
    if !models::is_valid_package_name(pkg) {
        eprintln!("Slimdroid: not a valid Android package id: {pkg}");
        std::process::exit(1);
    }
    let mut settings = history::load_settings();
    let changed = if protect {
        if settings.protected_packages.iter().any(|p| p == pkg) {
            false
        } else {
            settings.protected_packages.push(pkg.to_string());
            settings.protected_packages =
                models::sanitize_protected_packages(&settings.protected_packages);
            true
        }
    } else {
        settings.unprotect_package(pkg)
    };
    if changed && let Err(e) = history::save_settings(&settings) {
        eprintln!("Slimdroid: failed to save settings: {e}");
        std::process::exit(1);
    }
    let state = if protect {
        if changed {
            "protected"
        } else {
            "already protected"
        }
    } else if changed {
        "unprotected"
    } else {
        "not protected"
    };
    println!("{state}: {pkg}");
}

/// Prints the saved protection list, one package per line, so a script can
/// audit which packages are shielded before it runs anything.
fn run_cli_protections(json_out: bool) {
    let settings = history::load_settings();
    if json_out {
        let value = serde_json::json!({
            "count": settings.protected_packages.len(),
            "protected_packages": settings.protected_packages,
        });
        match serde_json::to_string_pretty(&value) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("JSON error: {e}"),
        }
        return;
    }
    println!("protected: {}", settings.protected_packages.len());
    for pkg in &settings.protected_packages {
        println!("{pkg}");
    }
}

/// Extracts the ZIP path from `--verify-backup <file.zip>` (also `=` form).
fn verify_backup_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--verify-backup" {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: --verify-backup needs a backup .zip path");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix("--verify-backup=") {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: --verify-backup needs a backup .zip path");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Prints a read-only health summary of the local Slimdroid data directory
/// (history, settings, backups on disk). Exit 0 when no issue was found, 1
/// otherwise, so a support script can branch on it.
fn run_cli_doctor(json_out: bool) {
    let report = history::data_health_report();
    if json_out {
        println!("{}", history::data_health_report_json(&report));
    } else {
        print!("{}", history::format_data_health_report(&report));
    }
    if !report.ok() {
        std::process::exit(1);
    }
}

/// Audits a backup ZIP without importing it and prints one fact per line.
/// Exit 0 when the archive has no issues, 1 when it has issues or cannot be
/// read, 2 when the path argument is missing.
fn run_cli_verify_backup(zip_path: &str, json_out: bool) {
    let path = std::path::PathBuf::from(zip_path);
    if !path.is_file() {
        eprintln!("Slimdroid: backup not found: {}", path.display());
        std::process::exit(1);
    }
    let report = history::verify_full_backup_zip(&path);
    if json_out {
        println!("{}", history::backup_verify_report_json(&report));
    } else {
        print!("{}", history::format_backup_verify_report(&report));
    }
    if !report.issues.is_empty() {
        std::process::exit(1);
    }
}

/// Extracts the ZIP path from `--import <file.zip>` (also `--import=<file.zip>`).
/// A missing value exits 2 so scripts can distinguish usage errors (2) from an
/// import failure (1).
fn import_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--import" {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: --import needs a backup .zip path");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix("--import=") {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: --import needs a backup .zip path");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Extracts the ZIP path from `--preview-import <file.zip>` (also `=` form).
/// A missing value exits 2, mirroring `--import`.
fn preview_import_flag_value(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--preview-import" {
            match args.get(i + 1).map(|s| s.trim()) {
                Some(s) if !s.is_empty() => return Some(s.to_string()),
                _ => {
                    eprintln!("Slimdroid: --preview-import needs a backup .zip path");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = a.strip_prefix("--preview-import=") {
            let v = v.trim();
            if v.is_empty() {
                eprintln!("Slimdroid: --preview-import needs a backup .zip path");
                std::process::exit(2);
            }
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Rehearses a full backup import and prints what would change, without writing
/// to disk or touching live state. Exit 0 when the archive imports cleanly, 1
/// when it would fail or the file is missing.
fn run_cli_preview_import(zip_path: &str, json_out: bool) {
    let path = std::path::PathBuf::from(zip_path);
    if !path.is_file() {
        eprintln!("Slimdroid: backup not found: {}", path.display());
        std::process::exit(1);
    }
    let store = history::load_history();
    let settings = history::load_settings();
    let base = history::history_dir();
    match history::preview_import_backup_zip_into(&path, &base, &store, &settings) {
        Ok(preview) => {
            if json_out {
                println!("{}", history::import_preview_json(&preview));
            } else {
                print!("{}", history::format_import_preview(&preview));
            }
        }
        Err(e) => {
            eprintln!("Slimdroid: preview failed: {e}");
            std::process::exit(1);
        }
    }
}

/// Imports a full backup ZIP headlessly (same merge rules as the UI button:
/// history merged, APK backups extracted under the app data dir, settings and
/// protected packages preserved) and prints a one-line summary on stdout.
/// Exits 1 on any failure so a script can branch on it.
fn run_cli_import(zip_path: &str) {
    let path = std::path::PathBuf::from(zip_path);
    if !path.is_file() {
        eprintln!("Slimdroid: backup not found: {}", path.display());
        std::process::exit(1);
    }
    let mut store = history::load_history();
    match history::import_full_backup_zip(&path, &mut store) {
        Ok(summary) => {
            // Mirror the UI import: recover protected packages into settings so
            // the safety guard travels with the archive.
            let mut merged_protected = 0usize;
            if !summary.protected_packages.is_empty() {
                let mut settings = history::load_settings();
                let mut combined = settings.protected_packages.clone();
                for pkg in &summary.protected_packages {
                    if !combined.contains(pkg) {
                        combined.push(pkg.clone());
                    }
                }
                settings.protected_packages = models::sanitize_protected_packages(&combined);
                merged_protected = summary.protected_packages.len();
                if let Err(e) = history::save_settings(&settings) {
                    eprintln!("Slimdroid: import merged history but failed to save settings: {e}");
                    std::process::exit(1);
                }
            }
            println!(
                "imported: {} device(s) merged, {} preset(s) added, {} APK file(s) restored, {} media file(s) restored, {} protected package(s)",
                summary.devices_merged,
                summary.presets_added,
                summary.apk_files_restored,
                summary.media_files_restored,
                merged_protected
            );
        }
        Err(e) => {
            eprintln!("Slimdroid: import failed: {e}");
            std::process::exit(1);
        }
    }
}

/// Prints every builtin and saved custom preset (id, brand targets, package
/// count and package ids) so a script can audit what Slimdroid would remove.
/// Offline: reads only local history and the compiled-in presets.
fn run_cli_presets(json_out: bool) {
    let store = history::load_history();
    let mut all = presets::builtin_presets();
    all.extend(store.custom_presets.clone());
    if json_out {
        #[derive(serde::Serialize)]
        struct CliPreset<'a> {
            id: &'a str,
            name: &'a str,
            is_custom: bool,
            target_brands: &'a [String],
            package_count: usize,
            packages: &'a [String],
            include_auto_detected_games: bool,
        }
        let rows: Vec<CliPreset<'_>> = all
            .iter()
            .map(|p| CliPreset {
                id: &p.id,
                name: &p.name,
                is_custom: p.is_custom,
                target_brands: &p.target_brands,
                package_count: p.packages.len(),
                packages: &p.packages,
                include_auto_detected_games: p.include_auto_detected_games,
            })
            .collect();
        match serde_json::to_string_pretty(&rows) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("JSON error: {e}"),
        }
        return;
    }
    println!(
        "Slimdroid v{} — {} preset(s)",
        network::APP_VERSION,
        all.len()
    );
    for p in &all {
        println!(
            "{} [{}] {} packages{}",
            p.id,
            if p.is_custom { "custom" } else { "builtin" },
            p.packages.len(),
            if p.include_auto_detected_games {
                " + auto-detected games"
            } else {
                ""
            }
        );
    }
}

/// Creates a full backup ZIP (history, settings, presets, APK backups) inside
/// the exports folder without opening the UI. `--with-media` also archives
/// `media_backups/` (photos/videos pulled off the phone before deletion). On
/// failure it prints the error to stderr and exits 1 so a scheduled script can
/// detect it.
fn run_cli_backup(with_media: bool) {
    let result = if with_media {
        history::export_full_backup_zip_opts(true)
    } else {
        history::export_full_backup_zip()
    };
    match result {
        Ok(path) => println!("{}", path.display()),
        Err(e) => {
            eprintln!("Slimdroid: backup failed: {e}");
            std::process::exit(1);
        }
    }
}

/// Prints the combined all-device report to stdout so it can be piped or
/// committed. Reads only local history; never touches ADB or the network.
fn run_cli_report(fmt: &str) {
    let store = history::load_history();
    match fmt {
        "csv" => print!("{}", history::export_all_devices_csv(&store)),
        "json" => println!("{}", history::export_all_devices_json(&store)),
        _ => print!("{}", history::export_all_devices_markdown(&store)),
    }
}

fn print_cli_help() {
    println!("Slimdroid v{} — Android Debloater", network::APP_VERSION);
    println!("Usage: Slimdroid [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --check    Run headless ADB/device diagnostic and exit");
    println!("  --history  Print saved device history summary (offline) and exit");
    println!("  --report <md|csv|json>  Print the combined all-device report to stdout and exit");
    println!(
        "  --backup   Write a full backup ZIP into exports/ and print its path (add --with-media to archive photos/videos)"
    );
    println!("  --import <file.zip>  Import a full backup ZIP headlessly (merges history)");
    println!("  --preview-import <file.zip>  Show what an import would change without writing");
    println!("  --verify-backup <file.zip>  Audit a backup ZIP without importing it");
    println!("  --doctor   Report local data-directory health (read-only)");
    println!("  --protect <package>  Add one package to the saved protection list");
    println!("  --unprotect <package>  Remove one package from the saved protection list");
    println!("  --protections  List the saved protection list (offline)");
    println!("  --explain <package>  Explain one package id offline (metadata, tier, presets)");
    println!("  --presets  List builtin + custom presets (offline) and exit");
    println!("  --restore-script <serial>  Print the adb restore script for one saved device");
    println!(
        "  --json     With --check/--history/--doctor/--verify-backup/--explain/--preview-import/--protections: emit JSON"
    );
    println!("  -V, --version Print version and exit");
    println!("  -h, --help Show this help and exit");
    println!("  (none)     Launch the desktop UI");
}

#[derive(serde::Serialize)]
struct CliReport {
    app_version: &'static str,
    adb_binary: String,
    adb_version: Option<String>,
    adb_error: Option<String>,
    uad_packages: usize,
    devices_error: Option<String>,
    devices: Vec<CliDeviceReport>,
}

#[derive(serde::Serialize)]
struct CliDeviceReport {
    serial: String,
    display_name: String,
    state: String,
    verdict: String,
    os: String,
    android_version: String,
    sdk_int: u32,
    storage: Option<models::StorageInfo>,
    checks: Vec<models::CheckItem>,
    packages_total: Option<usize>,
    packages_active: Option<usize>,
    scan_error: Option<String>,
    games: Vec<CliGame>,
    preset_matches: Vec<CliPresetMatch>,
    /// Packages history still counts as debloated but that are active again.
    rebloated: Vec<String>,
}

#[derive(serde::Serialize)]
struct CliGame {
    package_name: String,
    label: String,
    installer: Option<String>,
    launches: u32,
}

#[derive(serde::Serialize)]
struct CliPresetMatch {
    preset: String,
    matched: usize,
}

fn run_cli_check(json_out: bool) {
    let settings = history::load_settings();
    let adb = AdbClient::detect_default(settings.custom_adb_path.as_deref());
    let uad_db = load_cached_uad_database();

    // Read the saved history once for the whole run so each device can be
    // compared against what Slimdroid last debloated on it.
    let saved_history = history::load_history();
    let version_res = adb.check_version();
    let adb_version = match &version_res {
        Ok(v) => Some(v.clone()),
        Err(_) => None,
    };
    let adb_error = version_res.err();

    let devices_res = adb.list_devices();
    let mut report = CliReport {
        app_version: network::APP_VERSION,
        adb_binary: adb.binary.clone(),
        adb_version: adb_version.clone(),
        adb_error: adb_error.clone(),
        uad_packages: uad_db.len(),
        devices_error: devices_res.as_ref().err().cloned(),
        devices: Vec::new(),
    };

    let devices = match &devices_res {
        Ok(d) => Some(d.clone()),
        Err(_) => None,
    };

    if let Some(devs) = &devices {
        for dev in devs {
            let info = adb.inspect_device(dev);
            let mut dev_report = CliDeviceReport {
                serial: dev.serial.clone(),
                display_name: dev.display_name(),
                state: dev.state.label().to_string(),
                verdict: info.compatibility.label(Language::En).to_string(),
                os: info.os_display.clone(),
                android_version: info.android_version.clone(),
                sdk_int: info.sdk_int,
                storage: info.storage.clone(),
                checks: info.checks.clone(),
                packages_total: None,
                packages_active: None,
                scan_error: None,
                games: Vec::new(),
                preset_matches: Vec::new(),
                rebloated: Vec::new(),
            };

            if matches!(info.connection_state, models::AdbConnectionState::Device) {
                match adb.scan_packages(&dev.serial, true, &uad_db) {
                    Ok(pkgs) => {
                        dev_report.packages_total = Some(pkgs.len());
                        dev_report.packages_active =
                            Some(pkgs.iter().filter(|p| p.is_installed_u0).count());
                        for g in pkgs
                            .iter()
                            .filter(|p| p.is_installed_u0 && p.is_game_detected())
                        {
                            dev_report.games.push(CliGame {
                                package_name: g.package_name.clone(),
                                label: g.display_label(),
                                installer: g.installer.clone(),
                                launches: g.launch_count,
                            });
                        }
                        if let Some(saved) = saved_history.devices.get(&dev.serial) {
                            dev_report.rebloated = history::rebloated_packages(saved, &pkgs);
                        }
                        for preset in builtin_presets()
                            .into_iter()
                            .filter(|p| p.matches_brand(info.os_flavor.brand_key()))
                        {
                            let m = resolve_preset_matches_excluding(
                                &preset,
                                &pkgs,
                                &settings.protected_packages,
                            );
                            dev_report.preset_matches.push(CliPresetMatch {
                                preset: preset.name.clone(),
                                matched: m.len(),
                            });
                        }
                    }
                    Err(e) => dev_report.scan_error = Some(e),
                }
            }
            report.devices.push(dev_report);
        }
    }

    if json_out {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("JSON error: {e}"),
        }
    } else {
        println!("Slimdroid v{} Diagnostic Check", report.app_version);
        println!("ADB binary : {}", report.adb_binary);
        println!("UAD-ng DB  : {} cached packages", report.uad_packages);
        match &report.adb_version {
            Some(v) => println!("ADB version: {v}"),
            None => eprintln!(
                "ADB error  : {}",
                report.adb_error.as_deref().unwrap_or("unknown")
            ),
        }

        if let Some(err) = &report.devices_error {
            eprintln!("Failed to list devices: {err}");
        } else if report.devices.is_empty() {
            println!("No Android devices connected.");
        } else {
            for dev in &report.devices {
                println!("\n=== Device: {} ({}) ===", dev.display_name, dev.state);
                println!("Verdict    : {}", dev.verdict);
                println!(
                    "OS         : {} | Android {} (API {})",
                    dev.os, dev.android_version, dev.sdk_int
                );
                if let Some(st) = &dev.storage {
                    println!(
                        "Storage    : {} / {} ({}% used, {} free)",
                        st.used, st.size, st.use_percent, st.available
                    );
                }
                for c in &dev.checks {
                    println!("  [{:?}] {} — {}", c.level, c.title, c.detail);
                }
                if let Some(err) = &dev.scan_error {
                    eprintln!("Scan packages error: {err}");
                }
                if let (Some(total), Some(active)) = (dev.packages_total, dev.packages_active) {
                    println!("Packages   : {total} total ({active} active User 0)");
                    println!("Games/Auto : {}", dev.games.len());
                    for g in &dev.games {
                        println!(
                            "  - {} [{}] (installer={:?}, launches={})",
                            g.package_name, g.label, g.installer, g.launches
                        );
                    }
                    if !dev.rebloated.is_empty() {
                        println!("Refloated  : {}", dev.rebloated.len());
                        for r in &dev.rebloated {
                            println!("  - {r}");
                        }
                    }
                    println!("Matching Quick Presets:");
                    for m in &dev.preset_matches {
                        println!("  - {} => {} packages matched", m.preset, m.matched);
                    }
                }
            }
        }
    }

    if adb_version.is_none() || report.devices_error.is_some() {
        std::process::exit(1);
    }
}

#[derive(serde::Serialize)]
struct CliHistoryReport {
    app_version: &'static str,
    history_file: String,
    devices_total: usize,
    devices: Vec<CliHistoryDevice>,
}

#[derive(serde::Serialize)]
struct CliHistoryDevice {
    serial: String,
    brand: String,
    model: String,
    os: String,
    android_version: String,
    first_seen: String,
    last_seen: String,
    initial_package_count: usize,
    sessions: usize,
    active_debloated: usize,
}

fn build_history_report(store: &models::HistoryStore, history_file: &str) -> CliHistoryReport {
    let mut serials: Vec<&String> = store.devices.keys().collect();
    serials.sort();
    let devices: Vec<CliHistoryDevice> = serials
        .into_iter()
        .filter_map(|serial| store.devices.get(serial))
        .map(|dev| CliHistoryDevice {
            serial: dev.serial.clone(),
            brand: dev.brand.clone(),
            model: dev.model.clone(),
            os: dev.os_display.clone(),
            android_version: dev.android_version.clone(),
            first_seen: dev.first_seen.clone(),
            last_seen: dev.last_seen.clone(),
            initial_package_count: dev.initial_package_count,
            sessions: dev.sessions.len(),
            active_debloated: dev.active_debloated_packages().len(),
        })
        .collect();
    CliHistoryReport {
        app_version: network::APP_VERSION,
        history_file: history_file.to_string(),
        devices_total: devices.len(),
        devices,
    }
}

fn run_cli_history(json_out: bool) {
    let store = history::load_history();
    let path = history::history_file_path();
    let report = build_history_report(&store, &path.to_string_lossy());
    if json_out {
        match serde_json::to_string_pretty(&report) {
            Ok(s) => println!("{s}"),
            Err(e) => eprintln!("JSON error: {e}"),
        }
        return;
    }
    println!("Slimdroid v{} Device History", network::APP_VERSION);
    println!("History file : {}", report.history_file);
    println!("Devices      : {}", report.devices_total);
    for dev in &report.devices {
        println!("\n- {} {} [{}]", dev.brand, dev.model, dev.serial);
        println!(
            "  OS: {} | Android {} | Sessions: {} | Active debloated: {}",
            dev.os, dev.android_version, dev.sessions, dev.active_debloated
        );
        println!("  Seen: {} -> {}", dev.first_seen, dev.last_seen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_flag_accepts_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            import_flag_value(&a(&["--import", "backup.zip"])),
            Some("backup.zip".into())
        );
        assert_eq!(
            import_flag_value(&a(&["--import=C:\\tmp\\b.zip"])),
            Some("C:\\tmp\\b.zip".into())
        );
        assert_eq!(import_flag_value(&a(&["--history"])), None);
    }

    #[test]
    fn explain_flag_accepts_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            explain_flag_value(&a(&["--explain", "com.miui.hybrid"])),
            Some("com.miui.hybrid".into())
        );
        assert_eq!(
            explain_flag_value(&a(&["--explain=com.miui.hybrid"])),
            Some("com.miui.hybrid".into())
        );
        assert_eq!(explain_flag_value(&a(&["--history"])), None);
    }

    #[test]
    fn protect_flags_accept_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            package_flag_value(&a(&["--protect", "com.example.bank"]), "--protect"),
            Some("com.example.bank".into())
        );
        assert_eq!(
            package_flag_value(&a(&["--protect=com.example.bank"]), "--protect"),
            Some("com.example.bank".into())
        );
        assert_eq!(
            package_flag_value(&a(&["--unprotect", "com.x"]), "--unprotect"),
            Some("com.x".into())
        );
        // The other flag's value is never picked up.
        assert_eq!(
            package_flag_value(
                &a(&["--protect", "com.a", "--unprotect", "com.b"]),
                "--unprotect"
            ),
            Some("com.b".into())
        );
        assert_eq!(package_flag_value(&a(&["--history"]), "--protect"), None);
    }

    #[test]
    fn preview_import_flag_accepts_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            preview_import_flag_value(&a(&["--preview-import", "b.zip"])),
            Some("b.zip".into())
        );
        assert_eq!(
            preview_import_flag_value(&a(&["--preview-import=b.zip"])),
            Some("b.zip".into())
        );
        assert_eq!(preview_import_flag_value(&a(&["--history"])), None);
    }

    #[test]
    fn verify_backup_flag_accepts_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            verify_backup_flag_value(&a(&["--verify-backup", "b.zip"])),
            Some("b.zip".into())
        );
        assert_eq!(
            verify_backup_flag_value(&a(&["--verify-backup=b.zip"])),
            Some("b.zip".into())
        );
        assert_eq!(verify_backup_flag_value(&a(&["--history"])), None);
    }

    #[test]
    fn restore_script_flag_accepts_space_and_equals_forms() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            restore_script_flag_value(&a(&["--restore-script", "SER1"])),
            Some("SER1".into())
        );
        assert_eq!(
            restore_script_flag_value(&a(&["--restore-script=SER2"])),
            Some("SER2".into())
        );
        assert_eq!(restore_script_flag_value(&a(&["--history"])), None);
    }

    #[test]
    fn cli_report_serializes_stable_fields() {
        let report = CliReport {
            app_version: "9.9.9",
            adb_binary: "adb".into(),
            adb_version: None,
            adb_error: Some("missing".into()),
            uad_packages: 3,
            devices_error: None,
            devices: vec![CliDeviceReport {
                serial: "SER1".into(),
                display_name: "Pixel".into(),
                state: "device".into(),
                verdict: "Supported".into(),
                os: "Android 15".into(),
                android_version: "15".into(),
                sdk_int: 35,
                storage: None,
                checks: vec![],
                packages_total: Some(10),
                packages_active: Some(8),
                scan_error: None,
                games: vec![CliGame {
                    package_name: "com.demo.game".into(),
                    label: "Demo Game".into(),
                    installer: Some("com.vending".into()),
                    launches: 4,
                }],
                preset_matches: vec![CliPresetMatch {
                    preset: "Safe".into(),
                    matched: 2,
                }],
                rebloated: vec!["com.back.again".into()],
            }],
        };
        let value = serde_json::to_value(&report).expect("report must serialize");
        assert_eq!(value["app_version"], "9.9.9");
        assert_eq!(value["uad_packages"], 3);
        assert!(value.get("devices_error").is_some());
        assert!(value["adb_version"].is_null());
        let dev = &value["devices"][0];
        assert_eq!(dev["serial"], "SER1");
        assert_eq!(dev["sdk_int"], 35);
        assert_eq!(dev["games"][0]["launches"], 4);
        assert_eq!(dev["preset_matches"][0]["matched"], 2);
        assert_eq!(dev["rebloated"][0], "com.back.again");
        // Field names are load-bearing for scripts consuming --check --json.
        for key in [
            "serial",
            "display_name",
            "state",
            "verdict",
            "os",
            "android_version",
            "sdk_int",
            "storage",
            "checks",
            "packages_total",
            "packages_active",
            "scan_error",
            "games",
            "rebloated",
            "preset_matches",
        ] {
            assert!(dev.get(key).is_some(), "missing key {key}");
        }
    }

    #[test]
    fn report_flag_accepts_space_and_equals_forms() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            report_flag_value(&args(&["--report", "md"])),
            Some("md".into())
        );
        assert_eq!(
            report_flag_value(&args(&["--report", "CSV"])),
            Some("csv".into())
        );
        assert_eq!(
            report_flag_value(&args(&["--report=markdown"])),
            Some("md".into())
        );
        assert_eq!(
            report_flag_value(&args(&["--report", "json"])),
            Some("json".into())
        );
        assert_eq!(
            report_flag_value(&args(&["--report=JSON"])),
            Some("json".into())
        );
        assert_eq!(report_flag_value(&args(&["--history"])), None);
    }

    #[test]
    fn cli_history_report_is_sorted_and_counts_packages() {
        let mut store = models::HistoryStore::default();
        let mk = |serial: &str| models::DeviceHistory {
            serial: serial.into(),
            brand: "B".into(),
            model: "M".into(),
            device_codename: "c".into(),
            os_display: "OS".into(),
            android_version: "16".into(),
            first_seen: "2026-01-01".into(),
            last_seen: "2026-01-02".into(),
            initial_package_count: 5,
            initial_packages_snapshot: vec![],
            sessions: vec![],
        };
        store.devices.insert("SER_Z".into(), mk("SER_Z"));
        store.devices.insert("SER_A".into(), mk("SER_A"));
        let report = build_history_report(&store, "/tmp/history.json");
        assert_eq!(report.devices_total, 2);
        assert_eq!(report.devices[0].serial, "SER_A");
        assert_eq!(report.devices[1].serial, "SER_Z");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["devices"][0]["sessions"], 0);
        assert_eq!(json["devices"][0]["active_debloated"], 0);
        assert!(json["history_file"].is_string());
    }
}
