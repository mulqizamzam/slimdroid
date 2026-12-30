# Changelog

All notable changes to **Slimdroid** are documented in this file.

## [0.1.0] - 2026-12-30

### Added
- **Initial Slimdroid baseline:** single-commit release of the pure-Rust (`eframe`/`egui`) Android debloater for macOS, Windows and Linux.
- **Device safety first:** ADB authorization checks, device compatibility diagnostics, bootloop-protected package rules, multi-user (`XSpace`) detection that only touches User 0.
- **Debloat presets:** built-in brand presets, custom presets, community preset import/export with unique `slimdroid_preset_<slug>.json` filenames.
- **History & backups:** persistent device history, APK backups, full backup ZIP export/import with preview, verify and restore script.
- **Device Tools Suite:** cache cleaner, memory cleaner and largest media cleaner with backup-before-delete.
- **Global UI/UX:** bilingual ID/EN switcher, dark/light theme, About & Credits, Supported Devices matrix, in-app changelog and GitHub update checker.
- **Cross-platform CI & release:** GitHub Actions CI and multi-OS release workflow for macOS (Apple Silicon & Intel), Windows and Linux.
