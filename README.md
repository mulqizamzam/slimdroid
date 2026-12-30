# Slimdroid — Safe, Fast Android Debloater Desktop App

[![CI](https://github.com/mulqizamzam/slimdroid/actions/workflows/ci.yml/badge.svg)](https://github.com/mulqizamzam/slimdroid/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mulqizamzam/slimdroid?include_prereleases&label=Release)](https://github.com/mulqizamzam/slimdroid/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-34d399.svg)](LICENSE)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui-38bdf8.svg)](https://www.rust-lang.org/)

**Slimdroid** is a lightweight, 100% pure-Rust desktop application (**macOS, Windows, and Linux**) for safely debloating Android phones via ADB — **no root, no unlocked bootloader, and full 1-click restore**.

> **Bahasa Indonesia:** Aplikasi desktop ringan (100% Rust) untuk mengecek kesiapan debloat HP Android, menghapus game/iklan/bloatware bawaan secara aman tanpa root, lengkap dengan Quick Debloat Wizard 5-langkah, preset multi-brand, auto-backup `.apk`, history perangkat + 1-click restore, serta info **Supported Devices**, **Changelog**, dan **Cek Update** langsung di dalam aplikasi.

**Quick Links:** [Download Releases](https://github.com/mulqizamzam/slimdroid/releases) • [Community Presets](community-presets/) • [Supported Devices](SUPPORTED_DEVICES.md) • [Changelog](CHANGELOG.md) • [Contributing](CONTRIBUTING.md) • [Report Bug / Request Preset](https://github.com/mulqizamzam/slimdroid/issues)

---

## Screenshots

| Quick Debloat Wizard & Device Check | Quick Presets & Package Manager |
|---|---|
| ![Slimdroid Device Check & Wizard](docs/screenshots/overview.png) | ![Slimdroid Quick Presets](docs/screenshots/presets.png) |
| ![Slimdroid Package Manager & Sizes](docs/screenshots/packages.png) | ![Slimdroid History & Snapshot Diff](docs/screenshots/history.png) |

---

## Core Highlights (6 Pillars)

1. **5-Step Top Quick Debloat Wizard & Zero-Friction ADB**
   - Guides you step by step: **ADB Engine → Detect Phone → USB Debugging → Support Check → Quick Debloat**.
   - **Auto-Download Official Google ADB (`platform-tools`)** in 1 click if ADB is not installed on your computer.
   - **Per-Brand USB Debugging Guide** built into Wizard Steps 2 & 3 (Xiaomi/HyperOS, Samsung, Oppo/Realme, Vivo/iQOO, Infinix/Tecno/Itel, Pixel + Windows USB Driver link).
   - **Real-Time USB Hotplug Auto-Detection**: Wizard automatically updates as soon as you plug in a USB cable or tap *Allow* on your phone.
   - **Wireless ADB (Wi-Fi Debugging)**: Built-in Android 11+ `adb pair` & `adb connect` modal — no USB data cable required.

2. **Device Debloat Support Scanner**
   - Checks ADB authorization, Android SDK/API & `install-existing` restore support, Package Manager (`pm`) access, MDM/Device Owner locks, Multi-User / Dual Apps (`XSpace`), ROM flavor, and internal storage health.

3. **Curated Multi-Brand Quick Presets + UAD-ng Community Sync**
   - Out-of-the-box safe presets for **Xiaomi / Redmi / POCO (HyperOS 2 & 3 / MIUI)**, **Infinix / Tecno / Itel (Transsion XOS/HiOS)**, **Samsung One UI**, **Oppo / Realme / OnePlus (ColorOS)**, **Vivo / iQOO (Funtouch OS)**, **Google & Microsoft Light Clean**, and **Universal Games & Partner Bloat**.
   - **1-Click UAD-ng Sync**: Optionally sync 1,500+ community package definitions from [Universal Android Debloater Next Generation](https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation).
   - **Shareable JSON Presets**: Export & import `.json` presets safely (bootloop-critical packages are stripped automatically). Re-exporting a preset with the same name writes `slimdroid_preset_<slug>_2.json` instead of overwriting the previous file, via a temp file plus rename.

4. **Bootloop Protection & Active-Usage Guard**
   - Critical OEM & Android packages are **hard-locked** against accidental removal (see [SUPPORTED_DEVICES.md](SUPPORTED_DEVICES.md)).
   - **Protected Packages:** shield any package you still need (banking, messaging, launchers) with the per-row **Protect** button in the `Packages` tab. Protected packages are excluded from presets, *Select Safe Bloat*, and are blocked from uninstall/disable in the confirmation flow; restore/retry is always possible. Manage or clear the list from `Device Check → Protected Packages`.
   - Reads Android usage stats (`usagestats`) and warns before removing apps you actively use, plus a **Dry Run (Simulation)** mode.

5. **APK Size Estimator, Snapshot Diff, Full `.zip` Backup & 1-Click Restore**
   - Displays **APK & native footprint (MB/GB)** per package with **Largest Size** sorting and **Estimated Space Freed** in the shareable completion card.
   - **Snapshot Diff (`Before vs Now`)** detects apps or games auto-installed silently after your first scan, with 1-click **Select in Packages**.
   - **Refloat detection:** packages still recorded as debloated but active again on the device (OTA update or reinstall) are listed in History and exposed as `rebloated` in `--check --json`.
   - Every phone scanned or debloated is saved to persistent history (`history.json`), browsable even offline, with **Full Backup Export/Import (`.zip`)** for moving to a new computer.
   - **Portable restore paths:** importing a backup re-derives each 3rd-party record's APK backup folder from the archive layout (`apk_backups/<serial>/<package>`), so 1-Click Restore keeps working after a move to another computer instead of failing the backup-root guard. A hand-copied `history.json` gets the same treatment at restore time, but only when the locally derived folder actually exists; every other path outside the backup root is still refused. The generated restore script, Copy Commands and the Markdown/CSV/JSON reports resolve through the same rule, so they never print a folder that only exists on an old machine. The History Restore button uses that resolver too, so a record imported from another computer stays restorable when the APK folder is present locally.
   - **Full Backup with media:** `--backup --with-media` / the **Export + Media** button also archives `media_backups/` (photos and videos already pulled off the phone). Verification, import and preview accept that root but only for image/video extensions, and count only files that would actually change on disk.
   - Automatically pulls `.apk` backups (including split APKs) for 3rd-party apps before uninstalling, enabling **1-click restore for both system and 3rd-party apps**, plus Markdown and **RFC 4180 CSV** report export (`package_name,label,action,size_bytes,size_human,kind,restore_method`). Markdown reports escape history text: `|` is escaped inside table cells and newlines in labels, adb output, serials, timestamps and preset names are collapsed to one line, so an imported history cannot reshape the report.
   - **Undo Session:** each session in the `History` timeline can be reverted with **Undo Session (Restore All)**, restoring every successful uninstall/disable of that session while skipping already-restored records and dry-run sessions.
  - **Backup Manager:** inspect every local APK and media backup (size, file count, device) and delete individual backup folders after an explicit confirmation. Paths are re-validated against Slimdroid's own backup roots before deletion.
  - **Portable protection list:** importing a Full Backup recovers the saved `protected_packages` (sanitised and merged with the local list) so the package guard survives moving to a new computer; other local preferences are never overwritten by an archive.
  - **Forget Device:** remove a saved device profile and its sessions from `history.json` with a confirmation modal. Local APK/media backup files stay on disk for restore and are managed separately in the Backup Manager.
  - **History search:** filter the saved-device list by serial, brand, model, OS or codename, plus session preset names and package ids/labels; the selected device stays visible.
  - **Duplicate preset:** copy any built-in or custom preset into a new editable, shareable custom preset (sanitised, unique id, `(Copy)` suffix).
  - **Import / Export preset:** share a preset as JSON; imported files are sanitised (invalid package names, bootloop-blocked packages) and get a unique `custom_` id, so importing the same file twice never creates two presets that collide on id. Saving, duplicating and importing all respect the 200 custom-preset cap and tell the user when it is reached.
  - **Restore Media:** push backed-up photos/videos from `media_backups/<device>/` back to the phone (explicit file selection, never overwrites existing files).
  - **Preset search:** filter the preset list by name, description or package id.
  - **Combined report export:** one `.md`/`.csv`/`.json` covering every saved device (`Slimdroid_AllDevices_<timestamp>`), with a `serial` column in CSV.
  - **`--history` CLI:** offline JSON/plain summary of saved device history (`Slimdroid --history [--json]`).
  - **`--report` CLI:** print the combined all-device Markdown/CSV/JSON report to stdout for piping (`Slimdroid --report md|csv|json`).
  - **`--backup` CLI:** write a full backup ZIP into `exports/` headlessly and print the path. Add `--with-media` to include `media_backups/`.
  - **`--protect` / `--unprotect` / `--protections` CLI:** manage the saved `protected_packages` guard list headlessly (`--protections --json` emits `{count, protected_packages}`); the flags accept both `--protect com.foo` and `--protect=com.foo`.
  - **`--import` CLI:** import a full backup ZIP headlessly with the same merge rules as the History button.
  - **`--verify-backup` CLI:** audit a backup ZIP (counts + unsafe entries) without importing it; `--json` emits the report as an object.
  - **`--preview-import` CLI:** dry-run a backup ZIP import and print what would change (devices, sessions, presets, APKs, protected packages) without writing anything; `--json` emits the same facts.
  - **Verify ZIP button:** the History import bar audits the archive (counts + issues) before importing it.
  - **`--doctor` CLI:** read-only summary of the local data directory (history, settings, backups, orphans, invalid records) with `status: ok|issues`; `--json` emits the same facts as an object. `missing_apk_backups` uses the same local-root resolver as 1-Click Restore, so a path inherited from another computer counts as missing only when no usable local folder exists. A `history.json.corrupt` or `settings.json.corrupt` left by an unreadable file is reported as an issue.
  - **CLI argument discipline:** every recognised flag runs its handler; an unknown or incomplete argument (`--histroy`, `--json` alone) exits 2 with a message instead of falling through to the GUI. Running with no arguments still opens the app.
  - **`--presets` CLI:** list builtin + custom presets (plain or `--json`) for audit scripts.
  - **`--explain` CLI:** explain one package id offline (metadata/tier, protection status, presets listing it).
  - **`--restore-script` CLI:** print the standalone adb restore script for one saved device (`Slimdroid --restore-script <serial>`).
  - **Restore script export:** write a plain `adb` shell script from History to restore packages without Slimdroid.
  - **Restore script hardening:** serial/model/label and package ids from imported history are sanitised before entering the generated script; invalid package ids are skipped with a comment.
  - **Backup import sanitisation:** records with an invalid package id are dropped during import and reported by `--verify-backup`. Import fails closed on any entry outside the exported roots (`history.json`, `settings.json`, `apk_backups/`, `presets/`, `media_backups/`), the same set `--verify-backup` calls an unexpected entry. A file under `presets/` must parse as `PresetExportFile` or `Preset` JSON; a corrupt preset is reported (`preset file is not valid`) and refused on import. Export applies the same allowlist, so a stray file in a backup folder never makes `--backup` produce an archive its own verifier would reject. Both export and import require `history.json`, so `--backup` never writes an archive that `--verify-backup` calls `history.json missing`, and import refuses a ZIP with nothing to merge. Export names are unique: a second backup within the same second becomes `Slimdroid_Backup_<timestamp>_2.zip` instead of replacing the first. Every other report writer under `exports/` uses the same collision-safe naming, so back-to-back exports never overwrite each other.
  - **Copy restore commands:** copy the plain `adb` restore lines for one device to the clipboard from its History card; single-APK backups use `install -r`, split APKs use `install-multiple -r`.
  - **Restore script fallback:** the generated script omits `-s` when the saved serial is unusable, so it still works on the single connected device.
  - **Device check report:** the compatibility checklist can be exported to Markdown with every check and tip. Device-supplied text (brand, model, serial, OS, storage, bootloader, check titles/details/tips) is collapsed to one line so it cannot inject Markdown headings or break the list.
  - **Keyboard shortcuts:** `Ctrl+1..6` jump between tabs, `Ctrl+\`` toggles the console, `Esc` cancels the topmost modal.
  - **Safe preset deletion:** deleting a custom preset asks for confirmation in a modal (built-ins can never be deleted).
  - **Console log export:** save the ADB activity console to `exports/Slimdroid_Log_<timestamp>.txt`.
  - **Retry Failed:** re-run only the failed packages of a saved session from the History timeline.
  - **Package inventory CSV:** export the scanned package list from the Packages header.
  - **Multi-word package search:** every whitespace-separated token must match the id, label, description, installer or APK path.
  - **Multi-word preset search:** every token must match the preset name, subtitle, description or listed packages.
  - **Multi-word history search:** every token must match the device, its sessions or the packages they touched.
  - **Multi-word media search:** every token must match the media file name, folder, extension or path.
  - **Unified AND search:** every search box (Packages, Presets, History, Media, Supported Devices) uses the same multi-word rule.
  - **Protected package chips:** see every protected package and release one without clearing the whole list.
  - **Media select-all:** the Largest Media table header selects or clears every visible file.
  - **Cache select-all:** the Cache Cleaner table header selects or clears every listed cache folder.
  - **RAM select-all:** the Memory Cleaner header selects every stoppable process (locked system processes excluded).
  - **Media scan CSV:** export the Largest Media scan result from its toolbar.
  - **Backup inventory CSV:** export APK + media backup sizes from the Backup Manager.
  - **Backup Manager search:** filter APK backups by serial/package and media backups by device folder.
  - **Backup total badge:** see the summed APK + media backup footprint in Backup Manager.
  - **Console filter:** filter the ADB activity console with multi-word AND; Export Log still writes the full console.
  - **Cache & process CSV:** export cache folders and running processes from the Tools action bars.
  - **Delete a session:** remove one saved session from the History timeline after confirmation (backups on disk stay).
  - **Select-all checkbox:** the `Packages` table header selects or clears all safe visible packages at once (filter/search aware, never bootloop-locked or protected ones).

6. **Device Tools Suite (Cache, Memory & Largest Media Cleaner)**
   - **Cache Cleaner:** 1-click safe internal app cache purge (`pm trim-caches`) + external cache & `.thumbnails` cleaner with before/after storage reclaimed.
   - **Memory Cleaner (RAM):** Live RAM meter, 1-click `am kill-all` background optimizer, and top RAM-consuming app list for selective `am force-stop` with system process locks.
   - **Largest Media Cleaner (Photos / Images / Videos):** Lists your largest photos & videos with exact **Last Accessed** date & relative age, quick **Preview on PC**, **Auto-Backup to PC before delete**, and MediaStore rescan.

7. **Global UX, Community Presets, In-App Info & Update Checker**
   - Live **ID / EN** language switcher and **Dark / Light** theme switcher.
   - Ready-to-import community presets in [`community-presets/`](community-presets/) (`xiaomi-hyperos-antigame-id.json`, `xiaomi-hyperos-safe-clean.json`, `infinix-tecno-transsion-clean.json`, `samsung-oneui-safe-clean.json`).
   - Built-in **About & Credits**, searchable **Supported Devices** matrix, **In-App Changelog**, **Check for Updates**, and shareable completion summary card.

---

## Supported Devices

Slimdroid supports **any Android 5.0+ device** with USB Debugging enabled (Android 9.0+ recommended for 1-click system restore, Android 11+ for Wireless ADB). Dedicated presets and bootloop locks are included for **Xiaomi/HyperOS**, **Infinix/Tecno/Itel (Transsion)**, **Samsung One UI**, **Oppo/Realme/OnePlus**, **Vivo/iQOO**, and **Google Pixel/Stock**.

See the full compatibility table and verified hardware reports in **[SUPPORTED_DEVICES.md](SUPPORTED_DEVICES.md)**.

---

## Download & Installation

Download prebuilt binaries (~7–10 MB) + `SHA256SUMS.txt` from **[GitHub Releases](https://github.com/mulqizamzam/slimdroid/releases)**:
- **macOS (Apple Silicon / Intel):** `Slimdroid-vX.Y.Z-macos-arm64.dmg` or `x64.dmg`
- **Windows (x64):** `Slimdroid-vX.Y.Z-windows-x64.zip`
- **Linux (x64):** `Slimdroid-vX.Y.Z-linux-x64.tar.gz`
- **Checksums:** `SHA256SUMS.txt` (verify integrity with `shasum -a 256 -c SHA256SUMS.txt` on macOS/Linux or `Get-FileHash` in Windows PowerShell)

> **macOS Gatekeeper Note (Unsigned Open-Source App):**
> Because this open-source build is ad-hoc signed rather than Apple-notarized, macOS may show *"Slimdroid cannot be verified"*. After dragging `Slimdroid.app` to Applications, run once in Terminal:
> ```bash
> xattr -cr /Applications/Slimdroid.app
> ```
> Then open `Slimdroid.app` normally.

> **Windows SmartScreen Note (Unsigned Open-Source Binary):**
> Windows Defender SmartScreen may show *"Windows protected your PC"* on a freshly built open-source `.exe`. Click **More info → Run anyway** (you can verify the SHA-256 hash against `SHA256SUMS.txt` or inspect the transparent GitHub Actions build log first). If your Android phone is not detected on Windows, install your brand's official [Android OEM USB Driver](https://developer.android.com/studio/run/oem-usb) or use **Wi-Fi ADB**.

---

## Build from Source

Requires Rust 1.85+ (`rustup` recommended):

```bash
git clone https://github.com/mulqizamzam/slimdroid.git
cd slimdroid

# Run unit tests & lints
cargo test
cargo clippy --all-targets -- -D warnings

# Run GUI directly
cargo run --release

# Or run read-only CLI diagnostic check
cargo run --release -- --check

# Machine-readable diagnostics for scripts/CI
cargo run --release -- --check --json
```

### Package macOS `.app` Bundle
```bash
chmod +x scripts/bundle_macos.sh
./scripts/bundle_macos.sh
open dist/Slimdroid.app
```

---

## Safety, Privacy & Emergency Recovery
- **100% Local & Private:** Slimdroid never tracks you or sends device data to any server. Optional automatic update checks query only GitHub's public Releases API (and can be toggled off anytime in Settings / About); other network calls happen *only* when you explicitly click **Download ADB** or **Sync UAD-ng**.
- **Non-Root & Reversible:** Uses standard ADB `--user 0` commands without modifying read-only system partitions.
- **Manual Restore Command (if ever needed):**
  ```bash
  # Restore a system package
  adb shell cmd package install-existing <package.name>
  # Re-enable a disabled package
  adb shell pm enable --user 0 <package.name>
  ```

---

## Changelog

See **[CHANGELOG.md](CHANGELOG.md)** or view the **Changelog** tab directly inside Slimdroid.

## Credits & Acknowledgements
- **Author:** Mulqizamzam ([@mulqizamzam](https://github.com/mulqizamzam))
- Built with **[Rust](https://www.rust-lang.org/)** and **[eframe / egui](https://github.com/emilk/egui)** by Emil Ernerfeldt
- Optional community package database powered by **[Universal Android Debloater Next Generation (UAD-ng)](https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation)**
- ADB powered by **[Google Android Platform-Tools](https://developer.android.com/tools/releases/platform-tools)**
- Crates: `ureq`, `rustls` (`ring`), `zip`, `serde`, `chrono`, `dirs`

## Contributing & License
Pull requests for new brand presets, bootloop-safety rules, and translations are welcome! See **[CONTRIBUTING.md](CONTRIBUTING.md)**.

Licensed under the **[MIT License](LICENSE)**.
