use crate::adb::{collect_apk_files, reveal_in_file_manager};
use crate::app::{ActiveTab, PackageFilter, Slimdroid};
use crate::history::{
    history_dir, write_all_devices_csv_report, write_all_devices_json_report,
    write_all_devices_report, write_device_csv_report, write_device_report,
};
use crate::i18n::tr;
use crate::models::{ActionResultRecord, DebloatAction, format_bytes};
use crate::ui::{
    DeckCardSpec, ToolIconKind, badge, card_frame, deck_card, primary_button, subtle_card_frame,
    tool_icon,
};
use egui::{CornerRadius, Frame, Margin, Pos2, RichText, ScrollArea, Stroke, Ui};
use std::collections::HashSet;

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;
    let mut export_all_md = false;
    let mut export_all_csv = false;
    let mut export_all_json = false;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "History Perangkat & 1-Click Restore",
                        "Device History & 1-Click Restore",
                    ))
                    .size(19.0)
                    .strong(),
                );
                badge(
                    ui,
                    tr(lang, "BACKUP PERMANEN", "PERSISTENT HISTORY"),
                    c.accent,
                    c.blue_bg,
                );
            });
            ui.label(
                RichText::new(tr(
                    lang,
                    "Riwayat permanen setiap HP, Snapshot Diff (Sebelum vs Sekarang), backup .apk, serta export/import Full Backup (.zip).",
                    "Permanent history of every device, Snapshot Diff (Before vs Now), .apk backups, and portable Full Backup (.zip).",
                ))
                .size(12.0)
                .color(c.muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(tr(lang, "Buka Folder History", "Open History Folder"))
                .clicked()
            {
                let dir = history_dir();
                let _ = std::fs::create_dir_all(&dir);
                reveal_in_file_manager(&dir, false);
            }
            if ui
                .button(tr(lang, "Import Backup (.zip)", "Import Backup (.zip)"))
                .clicked()
            {
                app.show_import_backup_bar = !app.show_import_backup_bar;
            }
            if ui
                .button(tr(lang, "Backup Manager", "Backup Manager"))
                .on_hover_text(tr(
                    lang,
                    "Lihat ukuran dan hapus backup APK/media lokal.",
                    "Inspect sizes and delete local APK/media backups.",
                ))
                .clicked()
            {
                app.open_backup_manager();
            }
            if !app.history.devices.is_empty() {
                if ui
                    .button(tr(lang, "Export Semua (.md)", "Export All (.md)"))
                    .on_hover_text(tr(
                        lang,
                        "Satu laporan Markdown berisi seluruh perangkat tersimpan.",
                        "One Markdown report covering every saved device.",
                    ))
                    .clicked()
                {
                    export_all_md = true;
                }
                if ui
                    .button(tr(lang, "Export Semua (.csv)", "Export All (.csv)"))
                    .on_hover_text(tr(
                        lang,
                        "Satu CSV gabungan semua perangkat, berkolom serial.",
                        "One combined CSV of all devices with a serial column.",
                    ))
                    .clicked()
                {
                    export_all_csv = true;
                }
                if ui
                    .button(tr(lang, "Export Semua (.json)", "Export All (.json)"))
                    .on_hover_text(tr(
                        lang,
                        "Satu JSON gabungan semua perangkat untuk otomasi.",
                        "One combined JSON of all devices for automation.",
                    ))
                    .clicked()
                {
                    export_all_json = true;
                }
            }
            if primary_button(
                ui,
                &c,
                tr(lang, "Export Full Backup (.zip)", "Export Backup (.zip)"),
                true,
                c.accent_btn,
            )
            .on_hover_text(tr(
                lang,
                "Backup history.json, settings, custom preset, dan seluruh folder apk_backups ke 1 file ZIP.",
                "Archive history.json, settings, custom presets, and apk_backups into a portable ZIP.",
            ))
            .clicked()
            {
                app.export_full_backup_now();
            }
            if ui
                .add_enabled(
                    !app.is_busy(),
                    egui::Button::new(tr(
                        lang,
                        "Export + Media",
                        "Export + Media",
                    )),
                )
                .on_hover_text(tr(
                    lang,
                    "Ikut arsipkan folder media_backups (foto/video yang sudah di-backup ke PC). Ukurannya bisa besar.",
                    "Also archive media_backups (photos/videos already backed up to this PC). Can be large.",
                ))
                .clicked()
            {
                app.export_full_backup_with_media();
            }
        });
    });

    if app.show_import_backup_bar {
        ui.add_space(6.0);
        Frame::new()
            .fill(c.bg_card)
            .stroke(Stroke::new(1.0, c.accent))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Path file Slimdroid_Backup_*.zip:",
                            "Path to Slimdroid_Backup_*.zip:",
                        ))
                        .size(12.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.import_backup_path)
                            .desired_width(360.0)
                            .hint_text("/Users/.../Slimdroid_Backup_20261228.zip"),
                    );
                    let can_imp = !app.import_backup_path.trim().is_empty();
                    if primary_button(
                        ui,
                        &c,
                        tr(lang, "Impor ZIP", "Import ZIP"),
                        can_imp,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.import_full_backup_from_input();
                    }
                    if ui
                        .add_enabled(
                            can_imp,
                            egui::Button::new(tr(lang, "Periksa ZIP", "Verify ZIP")),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Audit isi arsip tanpa mengimpor: jumlah perangkat, backup, dan entri tidak aman.",
                            "Audit the archive without importing: device count, backups, and unsafe entries.",
                        ))
                        .clicked()
                    {
                        let path = std::path::PathBuf::from(app.import_backup_path.trim());
                        if !path.is_file() {
                            app.toast = Some((
                                format!(
                                    "{}: {}",
                                    tr(lang, "File tidak ditemukan", "File not found"),
                                    path.display()
                                ),
                                c.red,
                            ));
                        } else {
                            let report = crate::history::verify_full_backup_zip(&path);
                            let status = if report.issues.is_empty() {
                                tr(lang, "OK", "OK")
                            } else {
                                tr(lang, "ADA MASALAH", "HAS ISSUES")
                            };
                            let msg = format!(
                                "{} — {} {} • {} {} • {} APK • {} {} • {} {}",
                                status,
                                report.devices,
                                tr(lang, "perangkat", "device(s)"),
                                report.sessions,
                                tr(lang, "sesi", "session(s)"),
                                report.apk_files,
                                report.entry_count,
                                tr(lang, "entri", "entries"),
                                report.issues.len(),
                                tr(lang, "issue", "issue(s)")
                            );
                            app.log(format!("Backup verify: {}", msg));
                            let color = if report.issues.is_empty() { c.green } else { c.amber };
                            app.toast = Some((msg, color));
                            for issue in report.issues.iter().take(5) {
                                app.log(format!("  verify issue: {issue}"));
                            }
                        }
                    }
                    if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                        app.show_import_backup_bar = false;
                    }
                });
            });
    }

    ui.add_space(10.0);

    if app.history.devices.is_empty() {
        card_frame(&c).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                tool_icon(ui, ToolIconKind::HistoryClock, 50.0, c.accent, c.blue_bg, true);
                ui.add_space(10.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Belum ada riwayat perangkat tersimpan.",
                        "No device history saved yet.",
                    ))
                    .size(15.0)
                    .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Begitu HP Android dipindai atau didebloat, profil & daftar paketnya otomatis tersimpan di sini.",
                        "As soon as an Android device is scanned or debloated, its profile and removed packages are saved here.",
                    ))
                    .size(12.0)
                    .color(c.text_secondary),
                );
                ui.add_space(18.0);
            });
        });
        return;
    }

    let mut serials: Vec<String> = app.history.devices.keys().cloned().collect();
    serials.sort_by(|a, b| {
        app.history.devices[b]
            .last_seen
            .cmp(&app.history.devices[a].last_seen)
    });
    // Keep the selected device visible even when a filter is active, otherwise
    // the detail pane would show a device the user cannot see in the list.
    let selected_serial_kept = app.selected_history_serial.clone();
    let filtered_serials: Vec<String> = serials
        .iter()
        .filter(|s| {
            let dev = &app.history.devices[*s];
            dev.matches_search(&app.history_search)
                || selected_serial_kept.as_deref() == Some(s.as_str())
        })
        .cloned()
        .collect();

    if app
        .selected_history_serial
        .as_ref()
        .map(|s| !app.history.devices.contains_key(s))
        .unwrap_or(true)
    {
        app.selected_history_serial = serials.first().cloned();
    }

    let connected_serial = app.active_device_info.as_ref().map(|d| d.serial.clone());

    let mut restore_requests: Vec<(String, ActionResultRecord)> = Vec::new();
    let mut restore_all_request: Option<(String, Vec<ActionResultRecord>)> = None;
    let mut restore_session_request: Option<(String, Vec<ActionResultRecord>)> = None;
    let mut retry_failed_request: Option<(String, Vec<ActionResultRecord>)> = None;
    let mut delete_session_request: Option<(String, String, String)> = None;
    let mut export_serial: Option<String> = None;
    let mut export_csv_serial: Option<String> = None;
    let mut export_script_serial: Option<String> = None;
    let mut copy_commands_serial: Option<String> = None;
    let mut select_in_packages: Vec<String> = Vec::new();

    ui.horizontal_top(|ui| {
        // Left Master List with Vector Smartphone Squircle Icons
        ui.allocate_ui_with_layout(
            egui::vec2(268.0, ui.available_height()),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        tr(lang, "PERANGKAT TERSIMPAN", "SAVED DEVICES"),
                        filtered_serials.len()
                    ))
                    .size(11.0)
                    .strong()
                    .color(c.muted),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut app.history_search)
                        .desired_width(240.0)
                        .hint_text(tr(
                            lang,
                            "Cari serial, merek, model, OS, preset, paket...",
                            "Search serial, brand, model, OS, preset, package...",
                        )),
                );
                if !app.history_search.is_empty() && ui.small_button("✕").clicked() {
                    app.history_search.clear();
                }
                if filtered_serials.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Tidak ada perangkat yang cocok dengan pencarian.",
                            "No saved device matches this search.",
                        ))
                        .size(11.5)
                        .color(c.muted),
                    );
                }
                ScrollArea::vertical()
                    .id_salt("history_devices_master")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for ser in &filtered_serials {
                            let dev = &app.history.devices[ser];
                            let is_sel = app.selected_history_serial.as_deref() == Some(ser);
                            let is_online = connected_serial.as_deref() == Some(ser);
                            let debloated_n = dev.active_debloated_packages().len();

                            let fill = if is_sel {
                                if c.dark {
                                    egui::Color32::from_rgb(24, 33, 47)
                                } else {
                                    egui::Color32::from_rgb(242, 248, 255)
                                }
                            } else {
                                c.bg_card
                            };
                            let stroke = if is_sel {
                                Stroke::new(1.5, c.accent)
                            } else {
                                Stroke::new(1.0, c.border)
                            };

                            let resp = Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_width(244.0);
                                    ui.horizontal(|ui| {
                                        tool_icon(
                                            ui,
                                            ToolIconKind::Smartphone,
                                            34.0,
                                            if is_online { c.green } else { c.muted },
                                            if is_online { c.green_bg } else { c.bg_card_alt },
                                            is_sel,
                                        );
                                        ui.add_space(4.0);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        dev.brand, dev.model
                                                    ))
                                                    .strong()
                                                    .size(13.0),
                                                );
                                                if is_online {
                                                    badge(ui, "LIVE", c.green, c.green_bg);
                                                }
                                            });
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} • {}",
                                                    dev.device_codename, dev.serial
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c.muted),
                                            );
                                        });
                                    });
                                    ui.add_space(7.0);
                                    ui.horizontal(|ui| {
                                        badge(
                                            ui,
                                            &format!(
                                                "{debloated_n} {}",
                                                tr(lang, "terdebloat", "debloated")
                                            ),
                                            if debloated_n > 0 { c.amber } else { c.green },
                                            if debloated_n > 0 {
                                                c.amber_bg
                                            } else {
                                                c.green_bg
                                            },
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        dev.total_sessions_executed(),
                                                        tr(lang, "sesi", "sessions")
                                                    ))
                                                    .size(11.0)
                                                    .color(c.muted),
                                                );
                                            },
                                        );
                                    });
                                });

                            if is_sel {
                                let r = resp.response.rect;
                                let bar = egui::Rect::from_min_max(
                                    Pos2::new(r.left() + 1.0, r.top() + 12.0),
                                    Pos2::new(r.left() + 4.0, r.bottom() - 12.0),
                                );
                                ui.painter()
                                    .rect_filled(bar, CornerRadius::same(2), c.accent);
                            }

                            let click_resp = ui.interact(
                                resp.response.rect,
                                ui.scope_id().with(("hist_dev_card", ser)),
                                egui::Sense::click(),
                            );
                            if click_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if click_resp.clicked() {
                                app.selected_history_serial = Some(ser.clone());
                            }
                            ui.add_space(7.0);
                        }
                    });
            },
        );

        ui.add_space(12.0);

        // Right Detail Pane
        ui.vertical(|ui| {
            let Some(sel_ser) = app.selected_history_serial.clone() else {
                return;
            };
            let Some(dev) = app.history.devices.get(&sel_ser).cloned() else {
                return;
            };
            let is_online = connected_serial.as_deref() == Some(sel_ser.as_str());
            let busy = app.is_busy();
            let active_debloated = dev.active_debloated_packages();
            let restorable: Vec<ActionResultRecord> = active_debloated
                .iter()
                .filter(|r| is_record_restorable(&dev.serial, r))
                .cloned()
                .collect();
            let debloated_bytes: u64 = active_debloated.iter().map(|r| r.size_bytes).sum();

            // Packages the history still counts as debloated but that are
            // installed and enabled again on the live device (OTA/reinstall).
            let rebloated: Vec<String> = if is_online && !app.packages.is_empty() {
                crate::history::rebloated_packages(&dev, &app.packages)
            } else {
                Vec::new()
            };

            // Precompute Snapshot Diff metrics so the top Deck Card is live & informative!
            let (newly_installed_names, removed_count) =
                if is_online && !dev.initial_packages_snapshot.is_empty() && !app.packages.is_empty()
                {
                    let initial_set: HashSet<&str> = dev
                        .initial_packages_snapshot
                        .iter()
                        .map(|s| s.as_str())
                        .collect();
                    let current_set: HashSet<&str> = app
                        .packages
                        .iter()
                        .filter(|p| p.is_installed_u0)
                        .map(|p| p.package_name.as_str())
                        .collect();
                    let new_n: Vec<String> = app
                        .packages
                        .iter()
                        .filter(|p| {
                            p.is_installed_u0 && !initial_set.contains(p.package_name.as_str())
                        })
                        .map(|p| p.package_name.clone())
                        .collect();
                    let rem_n = dev
                        .initial_packages_snapshot
                        .iter()
                        .filter(|pkg| !current_set.contains(pkg.as_str()))
                        .count();
                    (new_n, rem_n)
                } else {
                    (Vec::new(), 0)
                };

            ScrollArea::vertical()
                .id_salt("history_detail_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Selected Device Hero Card
                    card_frame(&c).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            tool_icon(
                                ui,
                                ToolIconKind::Smartphone,
                                40.0,
                                if is_online { c.green } else { c.muted },
                                if is_online { c.green_bg } else { c.bg_card_alt },
                                is_online,
                            );
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} {}", dev.brand, dev.model))
                                            .size(17.5)
                                            .strong(),
                                    );
                                    if is_online {
                                        badge(ui, "ONLINE", c.green, c.green_bg);
                                    } else {
                                        badge(ui, "OFFLINE", c.muted, c.bg_card_alt);
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "{} • Android {} • Serial {} • Update: {}",
                                        dev.os_display, dev.android_version, dev.serial, dev.last_seen
                                    ))
                                    .size(11.5)
                                    .color(c.muted),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(tr(
                                            lang,
                                            "Export Laporan (.md)",
                                            "Export Report (.md)",
                                        ))
                                        .clicked()
                                    {
                                        export_serial = Some(dev.serial.clone());
                                    }
                                    if ui
                                        .button(tr(lang, "Lupakan Perangkat", "Forget Device"))
                                        .on_hover_text(tr(
                                            lang,
                                            "Hapus profil & sesi perangkat ini dari riwayat (file backup tetap ada).",
                                            "Remove this device profile & sessions from history (backup files stay).",
                                        ))
                                        .clicked()
                                    {
                                        app.pending_forget_device = Some(dev.serial.clone());
                                    }
                                    if ui
                                        .button(tr(lang, "Export CSV", "Export CSV"))
                                        .on_hover_text(tr(
                                            lang,
                                            "Ekspor daftar paket terdebloat sebagai CSV (RFC 4180) untuk audit.",
                                            "Export the active debloated package list as RFC 4180 CSV for auditing.",
                                        ))
                                        .clicked()
                                    {
                                        export_csv_serial = Some(dev.serial.clone());
                                    }
                                    if ui
                                        .button(tr(lang, "Skrip Restore (.sh)", "Restore Script (.sh)"))
                                        .on_hover_text(tr(
                                            lang,
                                            "Tulis skrip adb untuk mengembalikan paket tanpa Slimdroid.",
                                            "Write an adb script that restores the packages without Slimdroid.",
                                        ))
                                        .clicked()
                                    {
                                        export_script_serial = Some(dev.serial.clone());
                                    }
                                    if ui
                                        .button(tr(lang, "Salin Perintah", "Copy Commands"))
                                        .on_hover_text(tr(
                                            lang,
                                            "Salin baris perintah adb restore ke clipboard.",
                                            "Copy the adb restore command lines to the clipboard.",
                                        ))
                                        .clicked()
                                    {
                                        copy_commands_serial = Some(dev.serial.clone());
                                    }
                                    if primary_button(
                                        ui,
                                        &c,
                                        &format!(
                                            "{} ({})",
                                            tr(lang, "Restore Semua", "Restore All"),
                                            restorable.len()
                                        ),
                                        is_online && !busy && !restorable.is_empty(),
                                        c.accent_btn,
                                    )
                                    .clicked()
                                    {
                                        restore_all_request =
                                            Some((dev.serial.clone(), restorable.clone()));
                                    }
                                },
                            );
                        });
                    });

                    ui.add_space(10.0);

                    // 3 Proportional Studio Deck Cards (consistent with Tools, Device Check, Presets & Packages!)
                    ui.columns(3, |cols| {
                        let d_accent = if active_debloated.is_empty() {
                            c.green
                        } else {
                            c.amber
                        };
                        let d_bg = if active_debloated.is_empty() {
                            c.green_bg
                        } else {
                            c.amber_bg
                        };
                        let s1 = DeckCardSpec {
                            icon: ToolIconKind::ShieldCheck,
                            title: tr(lang, "Paket Terdebloat", "Debloated Apps"),
                            subtitle: tr(
                                lang,
                                "Saat ini dihapus / nonaktif",
                                "Currently removed / disabled",
                            ),
                            accent: d_accent,
                            icon_bg: d_bg,
                            pill_text: format!("{} PAKET", active_debloated.len()),
                            pill_fg: d_accent,
                            pill_bg: d_bg,
                            metric_left: format!(
                                "{} {}",
                                restorable.len(),
                                tr(lang, "1-Click Restore", "restorable")
                            ),
                            metric_right: if debloated_bytes > 0 {
                                format!("~{}", format_bytes(debloated_bytes))
                            } else {
                                "APK Backup".into()
                            },
                            progress: Some(if !active_debloated.is_empty() {
                                restorable.len() as f32 / active_debloated.len() as f32
                            } else {
                                1.0
                            }),
                            selected: false,
                            clickable: false,
                        };
                        deck_card(&mut cols[0], &c, "hist_deck_debloated", &s1);

                        let s2 = DeckCardSpec {
                            icon: ToolIconKind::HistoryClock,
                            title: tr(lang, "Sesi Eksekusi", "Debloat Sessions"),
                            subtitle: &format!(
                                "{}: {}",
                                tr(lang, "Scan pertama", "First scan"),
                                dev.first_seen.split(' ').next().unwrap_or("")
                            ),
                            accent: c.accent,
                            icon_bg: c.blue_bg,
                            pill_text: format!("{} SESI", dev.total_sessions_executed()),
                            pill_fg: c.accent,
                            pill_bg: c.blue_bg,
                            metric_left: format!(
                                "{}: {}",
                                tr(lang, "Total log", "Total logs"),
                                dev.sessions.len()
                            ),
                            metric_right: "history.json".into(),
                            progress: None,
                            selected: false,
                            clickable: false,
                        };
                        deck_card(&mut cols[1], &c, "hist_deck_sessions", &s2);

                        let (diff_accent, diff_bg, diff_pill, diff_right) = if is_online {
                            if newly_installed_names.is_empty() {
                                (
                                    c.green,
                                    c.green_bg,
                                    tr(lang, "0 BARU ✓", "0 NEW ✓").into(),
                                    format!("-{removed_count} {}", tr(lang, "hapus", "removed")),
                                )
                            } else {
                                (
                                    c.amber,
                                    c.amber_bg,
                                    format!("+{} {}", newly_installed_names.len(), tr(lang, "BARU", "NEW")),
                                    format!("-{removed_count} {}", tr(lang, "hapus", "removed")),
                                )
                            }
                        } else {
                            (
                                c.blue,
                                c.blue_bg,
                                format!("{} AWAL", dev.initial_package_count),
                                tr(lang, "Offline", "Offline").into(),
                            )
                        };
                        let s3 = DeckCardSpec {
                            icon: ToolIconKind::HardDrive,
                            title: "Snapshot Diff",
                            subtitle: tr(
                                lang,
                                "Bandingkan sebelum vs sekarang",
                                "Compare initial vs current",
                            ),
                            accent: diff_accent,
                            icon_bg: diff_bg,
                            pill_text: diff_pill,
                            pill_fg: diff_accent,
                            pill_bg: diff_bg,
                            metric_left: format!(
                                "{} {}",
                                dev.initial_package_count,
                                tr(lang, "paket awal", "initial pkgs")
                            ),
                            metric_right: diff_right,
                            progress: None,
                            selected: is_online && !newly_installed_names.is_empty(),
                            clickable: false,
                        };
                        deck_card(&mut cols[2], &c, "hist_deck_diff", &s3);
                    });

                    ui.add_space(10.0);

                    // Snapshot Diff (Before vs Now) — compares initial snapshot vs live connected packages
                    if is_online && !dev.initial_packages_snapshot.is_empty() && !app.packages.is_empty() {
                        let initial_set: HashSet<&str> = dev
                            .initial_packages_snapshot
                            .iter()
                            .map(|s| s.as_str())
                            .collect();
                        let newly_installed: Vec<_> = app
                            .packages
                            .iter()
                            .filter(|p| {
                                p.is_installed_u0 && !initial_set.contains(p.package_name.as_str())
                            })
                            .collect();

                        card_frame(&c).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                tool_icon(
                                    ui,
                                    ToolIconKind::HardDrive,
                                    34.0,
                                    if newly_installed.is_empty() {
                                        c.green
                                    } else {
                                        c.amber
                                    },
                                    if newly_installed.is_empty() {
                                        c.green_bg
                                    } else {
                                        c.amber_bg
                                    },
                                    !newly_installed.is_empty(),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Snapshot Diff (Sebelum vs Sekarang)",
                                        "Snapshot Diff (Before vs Now)",
                                    ))
                                    .size(14.5)
                                    .strong(),
                                );
                                badge(
                                    ui,
                                    &format!("+{} {}", newly_installed.len(), tr(lang, "Baru", "New")),
                                    if newly_installed.is_empty() {
                                        c.green
                                    } else {
                                        c.amber
                                    },
                                    if newly_installed.is_empty() {
                                        c.green_bg
                                    } else {
                                        c.amber_bg
                                    },
                                );
                                badge(
                                    ui,
                                    &format!("-{removed_count} {}", tr(lang, "Terhapus", "Removed")),
                                    c.accent,
                                    c.blue_bg,
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let selectable_new: Vec<String> = newly_installed
                                            .iter()
                                            .filter(|p| !p.effective_safety().is_blocked())
                                            .map(|p| p.package_name.clone())
                                            .collect();
                                        if !selectable_new.is_empty()
                                            && ui
                                                .button(format!(
                                                    "{} ({})",
                                                    tr(
                                                        lang,
                                                        "Pilih Semua Baru di Packages",
                                                        "Select New in Packages"
                                                    ),
                                                    selectable_new.len()
                                                ))
                                                .clicked()
                                        {
                                            select_in_packages = selectable_new;
                                        }
                                    },
                                );
                            });
                            if !rebloated.is_empty() {
                                ui.add_space(6.0);
                                Frame::new()
                                    .fill(c.amber_bg)
                                    .stroke(Stroke::new(1.0, c.amber))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {} {}",
                                                tr(
                                                    lang,
                                                    "Paket muncul kembali di perangkat:",
                                                    "Packages active again on the device:",
                                                ),
                                                rebloated.len(),
                                                tr(lang, "paket", "package(s)")
                                            ))
                                            .size(12.0)
                                            .strong()
                                            .color(c.amber),
                                        );
                                        ui.label(
                                            RichText::new(tr(
                                                lang,
                                                "Biasanya karena update OTA atau install ulang. Jalankan preset lagi untuk menonaktifkannya.",
                                                "Usually caused by an OTA update or reinstall. Re-run a preset to debloat them again.",
                                            ))
                                            .size(11.0)
                                            .color(c.text_secondary),
                                        );
                                        ui.add_space(4.0);
                                        let shown: Vec<&str> =
                                            rebloated.iter().take(12).map(|s| s.as_str()).collect();
                                        ui.label(
                                            RichText::new(shown.join(", "))
                                                .monospace()
                                                .size(11.0)
                                                .color(c.text_secondary),
                                        );
                                        if rebloated.len() > 12 {
                                            ui.label(
                                                RichText::new(format!(
                                                    "+{} {}",
                                                    rebloated.len() - 12,
                                                    tr(lang, "lainnya", "more")
                                                ))
                                                .size(11.0)
                                                .color(c.muted),
                                            );
                                        }
                                        ui.add_space(4.0);
                                        if ui
                                            .small_button(tr(
                                                lang,
                                                "Pilih di Packages →",
                                                "Select in Packages →",
                                            ))
                                            .clicked()
                                        {
                                            select_in_packages = rebloated.clone();
                                        }
                                    });
                            }

                            ui.add_space(6.0);
                            if newly_installed.is_empty() && removed_count == 0 {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Tidak ada aplikasi baru yang terinstal diam-diam sejak snapshot awal.",
                                        "No newly installed apps detected since the initial device snapshot.",
                                    ))
                                    .size(12.0)
                                    .color(c.muted),
                                );
                            } else if !newly_installed.is_empty() {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Aplikasi baru sejak scan pertama (cek apakah ada game auto-install diam-diam):",
                                        "Apps installed since first scan (check for silent auto-installed games/bloat):",
                                    ))
                                    .size(11.5)
                                    .color(c.text_secondary),
                                );
                                ui.add_space(4.0);
                                for p in newly_installed.iter().take(12) {
                                    subtle_card_frame(&c).show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            badge(ui, "+NEW", c.amber, c.amber_bg);
                                            ui.label(
                                                RichText::new(p.display_label()).strong().size(12.0),
                                            );
                                            ui.label(
                                                RichText::new(&p.package_name)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(c.muted),
                                            );
                                            if p.apk_size_bytes > 0 {
                                                badge(
                                                    ui,
                                                    &format_bytes(p.apk_size_bytes),
                                                    c.text_secondary,
                                                    c.bg_card,
                                                );
                                            }
                                            if p.is_game_detected() {
                                                badge(ui, "GAME", c.red, c.red_bg);
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if !p.effective_safety().is_blocked()
                                                        && ui
                                                            .small_button(tr(
                                                                lang,
                                                                "Pilih →",
                                                                "Select →",
                                                            ))
                                                            .clicked()
                                                    {
                                                        select_in_packages
                                                            .push(p.package_name.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                                if newly_installed.len() > 12 {
                                    ui.label(
                                        RichText::new(format!(
                                            "+{} {}...",
                                            newly_installed.len() - 12,
                                            tr(lang, "paket baru lainnya", "more new packages")
                                        ))
                                        .size(11.0)
                                        .color(c.muted),
                                    );
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }

                    // Debloated Packages Card
                    card_frame(&c).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            tool_icon(
                                ui,
                                ToolIconKind::ShieldCheck,
                                34.0,
                                c.amber,
                                c.amber_bg,
                                !active_debloated.is_empty(),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    tr(lang, "Daftar Paket yang Didebloat", "Debloated Packages"),
                                    active_debloated.len()
                                ))
                                .size(14.5)
                                .strong(),
                            );
                        });
                        ui.add_space(8.0);

                        if active_debloated.is_empty() {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Belum ada paket dalam status terdebloat pada HP ini.",
                                    "No packages are currently debloated on this device.",
                                ))
                                .color(c.muted),
                            );
                        } else {
                            for rec in &active_debloated {
                                let has_apk_backup = has_valid_apk_backup(&dev.serial, rec);
                                subtle_card_frame(&c).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&rec.label).strong().size(12.5),
                                                );
                                                badge(
                                                    ui,
                                                    rec.action.label(),
                                                    c.amber,
                                                    c.amber_bg,
                                                );
                                                badge(
                                                    ui,
                                                    if rec.is_system {
                                                        "System"
                                                    } else {
                                                        "3rd-Party"
                                                    },
                                                    c.muted,
                                                    c.bg_card,
                                                );
                                                if has_apk_backup {
                                                    badge(ui, "APK Backup", c.green, c.green_bg);
                                                }
                                                if rec.size_bytes > 0 {
                                                    badge(
                                                        ui,
                                                        &format_bytes(rec.size_bytes),
                                                        c.text_secondary,
                                                        c.bg_card,
                                                    );
                                                }
                                            });
                                            ui.label(
                                                RichText::new(&rec.package_name)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(c.muted),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if is_record_restorable(&dev.serial, rec) {
                                                    if ui
                                                        .add_enabled(
                                                            is_online && !busy,
                                                            egui::Button::new(
                                                                RichText::new("Restore").color(
                                                                    if is_online && !busy {
                                                                        c.green
                                                                    } else {
                                                                        c.muted
                                                                    },
                                                                ),
                                                            ),
                                                        )
                                                        .on_disabled_hover_text(tr(
                                                            lang,
                                                            "Sambungkan HP ini terlebih dahulu untuk restore.",
                                                            "Connect this phone first to restore.",
                                                        ))
                                                        .clicked()
                                                    {
                                                        restore_requests.push((
                                                            dev.serial.clone(),
                                                            rec.clone(),
                                                        ));
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new(tr(
                                                            lang,
                                                            "Install via Play Store",
                                                            "Reinstall via Play Store",
                                                        ))
                                                        .size(11.0)
                                                        .color(c.muted),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        }
                    });

                    ui.add_space(10.0);

                    // Execution Session Timeline Card
                    card_frame(&c).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            tool_icon(
                                ui,
                                ToolIconKind::HistoryClock,
                                34.0,
                                c.accent,
                                c.blue_bg,
                                false,
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    tr(lang, "Timeline Sesi Eksekusi", "Execution Session Timeline"),
                                    dev.sessions.len()
                                ))
                                .size(14.5)
                                .strong(),
                            );
                        });
                        ui.add_space(8.0);
                        if dev.sessions.is_empty() {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Baru dilakukan pemindaian awal; belum ada sesi eksekusi.",
                                    "Initial snapshot only; no debloat sessions executed yet.",
                                ))
                                .color(c.muted),
                            );
                        } else {
                            for sess in dev.sessions.iter().rev() {
                                let ok_cnt = sess.results.iter().filter(|r| r.success).count();
                                let header = format!(
                                    "{}  •  {}{}  ({}/{} OK)",
                                    sess.timestamp,
                                    sess.preset_name.as_deref().unwrap_or("Manual Selection"),
                                    if sess.dry_run { " [DRY RUN]" } else { "" },
                                    ok_cnt,
                                    sess.results.len()
                                );
                                egui::CollapsingHeader::new(RichText::new(header).size(12.5))
                                    .id_salt(&sess.id)
                                    .show(ui, |ui| {
                                        let undo_recs: Vec<ActionResultRecord> = sess
                                            .undo_records()
                                            .into_iter()
                                            .filter(|r| is_record_restorable(&dev.serial, r))
                                            .collect();
                                        let failed_recs: Vec<ActionResultRecord> = sess
                                            .results
                                            .iter()
                                            .filter(|r| !r.success)
                                            .cloned()
                                            .collect();
                                        ui.horizontal(|ui| {
                                            if ui
                                                .small_button(tr(lang, "Hapus Sesi", "Delete Session"))
                                                .on_hover_text(tr(
                                                    lang,
                                                    "Hapus sesi ini dari riwayat (dengan konfirmasi).",
                                                    "Remove this session from history (with confirmation).",
                                                ))
                                                .clicked()
                                            {
                                                delete_session_request = Some((
                                                    dev.serial.clone(),
                                                    sess.id.clone(),
                                                    sess.timestamp.clone(),
                                                ));
                                            }
                                        });
                                        if !failed_recs.is_empty() {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add_enabled(
                                                        is_online && !busy,
                                                        egui::Button::new(tr(
                                                            lang,
                                                            "Coba Lagi yang Gagal",
                                                            "Retry Failed",
                                                        )),
                                                    )
                                                    .on_hover_text(tr(
                                                        lang,
                                                        "Jalankan ulang aksi untuk paket yang gagal pada sesi ini.",
                                                        "Re-run the action for packages that failed in this session.",
                                                    ))
                                                    .clicked()
                                                {
                                                    retry_failed_request =
                                                        Some((dev.serial.clone(), failed_recs.clone()));
                                                }
                                            });
                                            ui.add_space(4.0);
                                        }
                                        if !undo_recs.is_empty() {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add_enabled(
                                                        is_online && !busy,
                                                        egui::Button::new(tr(
                                                            lang,
                                                            "Undo Sesi (Restore Semua)",
                                                            "Undo Session (Restore All)",
                                                        )),
                                                    )
                                                    .on_hover_text(tr(
                                                        lang,
                                                        "Kembalikan semua paket yang berhasil di-uninstall/disable pada sesi ini.",
                                                        "Restore every package successfully uninstalled/disabled in this session.",
                                                    ))
                                                    .clicked()
                                                {
                                                    restore_session_request =
                                                        Some((dev.serial.clone(), undo_recs));
                                                }
                                            });
                                            ui.add_space(4.0);
                                        }
                                        for r in &sess.results {
                                            ui.horizontal_wrapped(|ui| {
                                                badge(
                                                    ui,
                                                    if r.success { "OK" } else { "FAIL" },
                                                    if r.success { c.green } else { c.red },
                                                    if r.success { c.green_bg } else { c.red_bg },
                                                );
                                                ui.label(
                                                    RichText::new(&r.package_name)
                                                        .monospace()
                                                        .size(11.0),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "({}) — {}",
                                                        r.label,
                                                        r.action.label()
                                                    ))
                                                    .size(11.5),
                                                );
                                                ui.label(
                                                    RichText::new(&r.raw_output)
                                                        .size(10.5)
                                                        .color(c.muted),
                                                );
                                            });
                                        }
                                    });
                            }
                        }
                    });
                });
        });
    });

    if let Some(ser) = export_serial
        && let Some(dev) = app.history.devices.get(&ser)
    {
        match write_device_report(dev) {
            Ok(path) => {
                app.log(format!("Report exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "Laporan diexport", "Report exported"),
                        path.display()
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                app.toast = Some((e, c.red));
            }
        }
    }

    if let Some(ser) = copy_commands_serial
        && let Some(dev) = app.history.devices.get(&ser)
    {
        let text = crate::history::restore_commands_text(dev);
        if text.is_empty() {
            app.toast = Some((
                tr(
                    lang,
                    "Tidak ada perintah restore untuk perangkat ini.",
                    "No restore commands for this device.",
                )
                .to_string(),
                c.amber,
            ));
        } else {
            ui.ctx().copy_text(text.clone());
            app.log(format!(
                "Restore commands copied to clipboard ({} lines).",
                text.lines().count()
            ));
            app.toast = Some((
                format!(
                    "{} ({} {})",
                    tr(lang, "Perintah restore disalin", "Restore commands copied"),
                    text.lines().count(),
                    tr(lang, "baris", "lines")
                ),
                c.green,
            ));
        }
    }

    if let Some(ser) = export_script_serial
        && let Some(dev) = app.history.devices.get(&ser).cloned()
    {
        match crate::history::write_restore_script_report(&dev) {
            Ok(path) => {
                app.log(format!("Restore script exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "Skrip restore diexport", "Restore script exported"),
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("restore.sh")
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => app.toast = Some((e, c.red)),
        }
    }

    if let Some(ser) = export_csv_serial
        && let Some(dev) = app.history.devices.get(&ser)
    {
        match write_device_csv_report(dev) {
            Ok(path) => {
                app.log(format!("CSV exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "CSV diexport", "CSV exported"),
                        path.display()
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                app.toast = Some((e, c.red));
            }
        }
    }

    if export_all_md {
        match write_all_devices_report(&app.history) {
            Ok(path) => {
                app.log(format!("Combined report exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(
                            lang,
                            "Laporan semua perangkat diexport",
                            "All-device report exported"
                        ),
                        path.display()
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                app.toast = Some((e, c.red));
            }
        }
    }

    if export_all_csv {
        match write_all_devices_csv_report(&app.history) {
            Ok(path) => {
                app.log(format!("Combined CSV exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(
                            lang,
                            "CSV semua perangkat diexport",
                            "All-device CSV exported"
                        ),
                        path.display()
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                app.toast = Some((e, c.red));
            }
        }
    }

    if export_all_json {
        match write_all_devices_json_report(&app.history) {
            Ok(path) => {
                app.log(format!("Combined JSON exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(
                            lang,
                            "JSON semua perangkat diexport",
                            "All-device JSON exported"
                        ),
                        path.display()
                    ),
                    c.green,
                ));
                reveal_in_file_manager(&path, true);
            }
            Err(e) => {
                app.toast = Some((e, c.red));
            }
        }
    }

    if !select_in_packages.is_empty() {
        app.selected_packages.clear();
        for p in select_in_packages {
            app.selected_packages.insert(p);
        }
        app.package_filter = PackageFilter::Selected;
        app.active_tab = ActiveTab::Packages;
    }

    if let Some((serial, session_id, timestamp)) = delete_session_request {
        app.pending_delete_session = Some((serial, session_id, timestamp));
    }

    if let Some((serial, failed)) = retry_failed_request {
        app.trigger_retry_failed(serial, failed);
    }

    if let Some((serial, items)) = restore_session_request {
        app.trigger_restore_records(serial, items);
    } else if let Some((serial, items)) = restore_all_request {
        app.trigger_restore_records(serial, items);
    } else if !restore_requests.is_empty() {
        let serial = restore_requests[0].0.clone();
        let items: Vec<ActionResultRecord> = restore_requests.into_iter().map(|(_, r)| r).collect();
        app.trigger_restore_records(serial, items);
    }
}

fn has_valid_apk_backup(serial: &str, rec: &ActionResultRecord) -> bool {
    // Resolve through the same local-root rule as the restore itself: a
    // history copied from another computer stores that machine's absolute
    // path, so checking it verbatim disabled the Restore button even when the
    // APK folder exists locally under apk_backups/<serial>/<package>.
    rec.backup_apk_dir
        .as_deref()
        .map(|d| {
            let resolved = crate::history::resolve_record_backup_dir(serial, rec, d);
            !collect_apk_files(&resolved).is_empty()
        })
        .unwrap_or(false)
}

fn is_record_restorable(serial: &str, rec: &ActionResultRecord) -> bool {
    rec.is_system || rec.action == DebloatAction::Disable || has_valid_apk_backup(serial, rec)
}
