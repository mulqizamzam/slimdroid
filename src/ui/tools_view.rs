use crate::adb::reveal_in_file_manager;
use crate::app::{MediaKindFilter, MediaSort, PendingMediaModal, Slimdroid, ToolsSubTab};
use crate::history::media_backups_dir;
use crate::i18n::{Language, tr};
use crate::models::{
    MediaFileEntry, MediaKind, format_bytes, format_epoch_date, format_relative_age,
};
use crate::ui::{
    ThemeColors, ToolIconKind, badge, card_frame, primary_button, subtle_card_frame, tool_icon,
};
use chrono::Local;
use egui::{Color32, CornerRadius, Frame, Margin, Pos2, ProgressBar, RichText, Stroke, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use std::path::Path;

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;

    // Fast automatic background scan on first visit to Cache or Memory when device is connected
    if app.active_device_info.is_some() && !app.is_busy() {
        match app.tools_subtab {
            ToolsSubTab::Cache if !app.cache_auto_scanned => {
                app.cache_auto_scanned = true;
                app.trigger_scan_caches();
            }
            ToolsSubTab::Memory if !app.memory_auto_scanned => {
                app.memory_auto_scanned = true;
                app.trigger_scan_memory();
            }
            _ => {}
        }
    }

    // Section Header
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Device Tools & Optimizer",
                        "Device Tools & Optimizer",
                    ))
                    .size(19.0)
                    .strong(),
                );
                badge(
                    ui,
                    tr(lang, "NON-ROOT • AMAN", "NON-ROOT • SAFE"),
                    c.green,
                    c.green_bg,
                );
            });
            ui.label(
                RichText::new(tr(
                    lang,
                    "Pilih utilitas pembersihan di bawah — memantau cache, RAM, dan file foto/video terbesar secara real-time via ADB.",
                    "Select a maintenance utility below — inspect caches, live RAM, and largest photos/videos over ADB.",
                ))
                .size(12.0)
                .color(c.muted),
            );
        });
    });

    ui.add_space(10.0);

    // 3 Proportional Interactive Tool Deck Cards (replaces plain selector buttons!)
    render_tool_deck_cards(app, ui, &c, lang);

    ui.add_space(12.0);

    if app.active_device_info.is_none() {
        card_frame(&c).show(ui, |ui| {
            ui.horizontal(|ui| {
                tool_icon(ui, ToolIconKind::Cache, 40.0, c.muted, c.bg_card_alt, false);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Perangkat Android Belum Terhubung",
                            "No Android Device Connected",
                        ))
                        .size(14.5)
                        .strong(),
                    );
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Sambungkan HP Android lewat USB / Wi-Fi ADB dan selesaikan Quick Debloat Wizard di atas untuk mengaktifkan semua fitur Tools.",
                            "Connect an Android phone via USB / Wi-Fi ADB and finish the Quick Debloat Wizard above to unlock all Tools.",
                        ))
                        .size(12.0)
                        .color(c.text_secondary),
                    );
                });
            });
        });
        return;
    }

    match app.tools_subtab {
        ToolsSubTab::Cache => render_cache_cleaner(app, ui, &c, lang),
        ToolsSubTab::Memory => render_memory_cleaner(app, ui, &c, lang),
        ToolsSubTab::Media => render_media_cleaner(app, ui, &c, lang),
    }
}

struct ToolCardSpec<'a> {
    tab: ToolsSubTab,
    icon: ToolIconKind,
    title: &'a str,
    subtitle: &'a str,
    accent: Color32,
    icon_bg: Color32,
    pill_text: String,
    pill_fg: Color32,
    pill_bg: Color32,
    metric_left: String,
    metric_right: String,
    progress: Option<f32>,
}

fn render_tool_deck_cards(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    // 1) Cache card live telemetry
    let storage_ref = app
        .cache_report
        .as_ref()
        .and_then(|r| r.storage.as_ref())
        .or_else(|| {
            app.active_device_info
                .as_ref()
                .and_then(|d| d.storage.as_ref())
        });
    let (cache_pill, cache_p_fg, cache_p_bg, cache_left, cache_prog) = if let Some(st) = storage_ref
    {
        let (fg, bg) = if st.use_percent >= 88 {
            (c.red, c.red_bg)
        } else if st.use_percent >= 72 {
            (c.amber, c.amber_bg)
        } else {
            (c.green, c.green_bg)
        };
        (
            format!("{}% DISK", st.use_percent),
            fg,
            bg,
            format!("{} / {}", st.used, st.size),
            Some((st.use_percent as f32 / 100.0).clamp(0.0, 1.0)),
        )
    } else {
        (
            "pm trim".into(),
            c.green,
            c.green_bg,
            tr(lang, "Storage siap dipindai", "Storage ready").into(),
            None,
        )
    };
    let cache_right = if let Some(freed) = app.last_cache_freed_bytes
        && freed > 0
    {
        format!("+{} {}", format_bytes(freed), tr(lang, "bebas", "freed"))
    } else if let Some(rep) = &app.cache_report {
        format!(
            "{} ({})",
            format_bytes(rep.total_external_bytes),
            rep.external_caches.len()
        )
    } else {
        tr(lang, "Auto-scan siap", "Ready to scan").into()
    };

    // 2) Memory card live telemetry
    let (mem_pill, mem_p_fg, mem_p_bg, mem_left, mem_right, mem_prog) =
        if let Some(rep) = &app.memory_report {
            let pct = rep.ram.used_percent();
            let (fg, bg) = if pct >= 85 {
                (c.red, c.red_bg)
            } else if pct >= 70 {
                (c.amber, c.amber_bg)
            } else {
                (c.accent, c.blue_bg)
            };
            let right = if let Some(dkb) = app.last_memory_delta_kb
                && dkb > 0
            {
                format!(
                    "+{} {}",
                    format_bytes(dkb as u64 * 1024),
                    tr(lang, "bebas", "freed")
                )
            } else {
                format!(
                    "{} {}",
                    rep.processes.len(),
                    tr(lang, "proses aktif", "active procs")
                )
            };
            (
                format!("{pct}% RAM"),
                fg,
                bg,
                format!(
                    "{} {}",
                    format_bytes(rep.ram.available_kb * 1024),
                    tr(lang, "tersedia", "free")
                ),
                right,
                Some((pct as f32 / 100.0).clamp(0.0, 1.0)),
            )
        } else {
            (
                "LIVE RAM".into(),
                c.accent,
                c.blue_bg,
                tr(lang, "Pantau /proc/meminfo", "Live /proc/meminfo").into(),
                tr(lang, "am kill-all siap", "am kill-all ready").into(),
                None,
            )
        };

    // 3) Media card live telemetry
    let (media_pill, media_p_fg, media_p_bg, media_left, media_right) = if app.media_scanned {
        let total_b: u64 = app.media_files.iter().map(|m| m.size_bytes).sum();
        let vid_n = app
            .media_files
            .iter()
            .filter(|m| m.kind == MediaKind::Video)
            .count();
        let img_n = app.media_files.len().saturating_sub(vid_n);
        (
            format!("{} FILE", app.media_files.len()),
            c.amber,
            c.amber_bg,
            format!("{} Video • {} {}", vid_n, img_n, tr(lang, "Foto", "Photos")),
            format_bytes(total_b),
        )
    } else {
        (
            tr(lang, "FOTO & VIDEO", "PHOTO & VIDEO").into(),
            c.amber,
            c.amber_bg,
            if app.settings.auto_backup_media {
                tr(lang, "Backup PC: AKTIF", "PC Backup: ON").into()
            } else {
                tr(lang, "Backup PC: OFF", "PC Backup: OFF").into()
            },
            tr(lang, "Cek terakhir akses", "Last accessed sort").into(),
        )
    };

    let specs = [
        ToolCardSpec {
            tab: ToolsSubTab::Cache,
            icon: ToolIconKind::Cache,
            title: "Cache Cleaner",
            subtitle: tr(
                lang,
                "Bersihkan cache aplikasi & .thumbnails",
                "Purge app caches & .thumbnails",
            ),
            accent: c.green,
            icon_bg: c.green_bg,
            pill_text: cache_pill,
            pill_fg: cache_p_fg,
            pill_bg: cache_p_bg,
            metric_left: cache_left,
            metric_right: cache_right,
            progress: cache_prog,
        },
        ToolCardSpec {
            tab: ToolsSubTab::Memory,
            icon: ToolIconKind::Memory,
            title: "Memory Cleaner",
            subtitle: tr(
                lang,
                "Optimalkan RAM & hentikan app berat",
                "Optimize RAM & stop heavy apps",
            ),
            accent: c.accent,
            icon_bg: c.blue_bg,
            pill_text: mem_pill,
            pill_fg: mem_p_fg,
            pill_bg: mem_p_bg,
            metric_left: mem_left,
            metric_right: mem_right,
            progress: mem_prog,
        },
        ToolCardSpec {
            tab: ToolsSubTab::Media,
            icon: ToolIconKind::Media,
            title: tr(lang, "Media Terbesar", "Largest Media"),
            subtitle: tr(
                lang,
                "Foto, gambar & video + terakhir akses",
                "Photos, images & videos + last access",
            ),
            accent: c.amber,
            icon_bg: c.amber_bg,
            pill_text: media_pill,
            pill_fg: media_p_fg,
            pill_bg: media_p_bg,
            metric_left: media_left,
            metric_right: media_right,
            progress: None,
        },
    ];

    let mut next_tab = app.tools_subtab;

    ui.columns(3, |cols| {
        for (idx, spec) in specs.iter().enumerate() {
            let ui = &mut cols[idx];
            let selected = app.tools_subtab == spec.tab;

            let card_bg = if selected {
                if c.dark {
                    Color32::from_rgb(24, 33, 47)
                } else {
                    Color32::from_rgb(242, 248, 255)
                }
            } else {
                c.bg_card
            };
            let card_stroke = if selected {
                Stroke::new(1.6, spec.accent)
            } else {
                Stroke::new(1.0, c.border)
            };

            let inner = Frame::new()
                .fill(card_bg)
                .stroke(card_stroke)
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_min_height(92.0);
                    ui.set_width(ui.available_width());

                    // Top row: Vector Icon + Title/Subtitle + Status Pill
                    ui.horizontal(|ui| {
                        tool_icon(ui, spec.icon, 42.0, spec.accent, spec.icon_bg, selected);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(spec.title)
                                        .size(14.5)
                                        .strong()
                                        .color(if selected { c.text } else { c.text_secondary }),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        badge(ui, &spec.pill_text, spec.pill_fg, spec.pill_bg);
                                    },
                                );
                            });
                            ui.add_space(1.0);
                            ui.label(RichText::new(spec.subtitle).size(11.5).color(c.muted));
                        });
                    });

                    ui.add_space(10.0);

                    // Consistent 4.5px telemetry bar across all 3 cards for exact visual alignment
                    if let Some(frac) = spec.progress {
                        ui.add(
                            ProgressBar::new(frac)
                                .desired_height(4.5)
                                .corner_radius(CornerRadius::same(3))
                                .fill(spec.pill_fg),
                        );
                    } else {
                        let (bar_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 4.5),
                            egui::Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(bar_rect, CornerRadius::same(3), c.border);
                        let fill_w = if selected {
                            bar_rect.width() * 0.45
                        } else {
                            bar_rect.width() * 0.22
                        };
                        let active_bar = egui::Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new(fill_w, bar_rect.height()),
                        );
                        ui.painter().rect_filled(
                            active_bar,
                            CornerRadius::same(3),
                            spec.accent
                                .linear_multiply(if selected { 0.85 } else { 0.45 }),
                        );
                    }
                    ui.add_space(6.0);

                    // Bottom live telemetry footer
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&spec.metric_left)
                                .size(11.5)
                                .strong()
                                .color(if selected { c.text } else { c.text_secondary }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(&spec.metric_right)
                                    .size(11.5)
                                    .strong()
                                    .color(spec.accent),
                            );
                        });
                    });
                });

            let resp = ui.interact(
                inner.response.rect,
                ui.scope_id().with(("tool_deck_card", idx)),
                egui::Sense::click(),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if !selected {
                    ui.painter().rect_stroke(
                        inner.response.rect,
                        CornerRadius::same(11),
                        Stroke::new(1.2, spec.accent.linear_multiply(0.65)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            // Sleek active accent indicator strip along the top edge
            if selected {
                let r = inner.response.rect;
                let bar = egui::Rect::from_min_max(
                    Pos2::new(r.left() + 18.0, r.top() + 1.0),
                    Pos2::new(r.right() - 18.0, r.top() + 4.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), spec.accent);
            }
            if resp.clicked() {
                next_tab = spec.tab;
            }
        }
    });

    app.tools_subtab = next_tab;
}

// ============================================================================
// 1. CACHE CLEANER
// ============================================================================

fn render_cache_cleaner(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    let busy = app.is_busy();

    // Primary 1-Click System Cache Hero Card
    card_frame(c).show(ui, |ui| {
        ui.horizontal(|ui| {
            tool_icon(ui, ToolIconKind::Cache, 38.0, c.green, c.green_bg, true);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Pembersihan Cache Sistem Menyeluruh (`pm trim-caches`)",
                            "System-Wide App Cache Clean (`pm trim-caches`)",
                        ))
                        .size(14.5)
                        .strong(),
                    );
                    badge(
                        ui,
                        tr(lang, "100% AMAN • TANPA HAPUS LOGIN", "100% SAFE • KEEPS LOGINS"),
                        c.green,
                        c.green_bg,
                    );
                    if let Some(freed) = app.last_cache_freed_bytes
                        && freed > 0
                    {
                        badge(
                            ui,
                            &format!("+{} {}", format_bytes(freed), tr(lang, "dibebaskan", "freed")),
                            c.accent,
                            c.blue_bg,
                        );
                    }
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Membersihkan seluruh cache sementara aplikasi (/data/data/*/cache) lewat API resmi Android. Akun login, chat, dan file pribadi tetap 100% aman.",
                        "Purges temporary app caches (/data/data/*/cache) via official Android PackageManager API. Logins, chats, and user files stay 100% untouched.",
                    ))
                    .size(12.0)
                    .color(c.text_secondary),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lbl = if app.dry_run {
                    tr(lang, "Simulasi Trim Cache", "Simulate Trim Cache")
                } else {
                    tr(lang, "Bersihkan Semua Cache", "Clean All App Caches")
                };
                if primary_button(ui, c, lbl, !busy, c.accent_btn).clicked() {
                    app.trigger_trim_system_caches();
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr(lang, "Scan Ulang Cache", "Rescan Caches")),
                    )
                    .clicked()
                {
                    app.trigger_scan_caches();
                }
            });
        });
    });

    ui.add_space(8.0);

    // External Cache & Thumbnails table
    let entries = app
        .cache_report
        .as_ref()
        .map(|r| r.external_caches.clone())
        .unwrap_or_default();

    let selected_targets: Vec<(String, u64)> = entries
        .iter()
        .filter(|e| app.selected_cache_paths.contains(&e.path))
        .map(|e| (e.path.clone(), e.size_bytes))
        .collect();
    let sel_bytes: u64 = selected_targets.iter().map(|(_, s)| *s).sum();

    let table_h = (ui.available_height() - 62.0).max(160.0);

    Frame::new()
        .fill(c.bg_card_alt)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            if app.cache_report.is_none() {
                ui.set_min_height(table_h);
                ui.vertical_centered(|ui| {
                    ui.add_space(34.0);
                    tool_icon(ui, ToolIconKind::Cache, 50.0, c.green, c.green_bg, true);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Memindai Folder Cache Eksternal & Thumbnails",
                            "Inspect External Cache & Thumbnails Folders",
                        ))
                        .size(14.5)
                        .strong(),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Mendeteksi cache di /sdcard/Android/data/*/cache, .thumbnails, dan log sistem.",
                            "Detects caches in /sdcard/Android/data/*/cache, .thumbnails, and system logs.",
                        ))
                        .size(12.0)
                        .color(c.muted),
                    );
                    ui.add_space(12.0);
                    if primary_button(
                        ui,
                        c,
                        tr(lang, "Mulai Scan Cache Eksternal", "Start External Cache Scan"),
                        !busy,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.trigger_scan_caches();
                    }
                });
            } else if entries.is_empty() {
                ui.set_min_height(table_h);
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    badge(ui, tr(lang, "BERSIH", "CLEAN"), c.green, c.green_bg);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Tidak ditemukan folder cache eksternal besar pada penyimpanan perangkat.",
                            "No large external cache folders found on device storage.",
                        ))
                        .color(c.text_secondary),
                    );
                });
            } else {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .min_scrolled_height(table_h)
                    .max_scroll_height(table_h)
                    .column(Column::exact(36.0))
                    .column(Column::remainder().at_least(280.0))
                    .column(Column::initial(155.0).at_least(120.0))
                    .column(Column::initial(105.0).at_least(86.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| {
                            let visible_paths: Vec<String> =
                                entries.iter().map(|e| e.path.clone()).collect();
                            let all_selected = !visible_paths.is_empty()
                                && visible_paths
                                    .iter()
                                    .all(|p| app.selected_cache_paths.contains(p));
                            let mut all = all_selected;
                            if ui
                                .add_enabled(
                                    !visible_paths.is_empty(),
                                    egui::Checkbox::without_text(&mut all),
                                )
                                .on_hover_text(tr(
                                    lang,
                                    "Pilih / batal pilih semua folder cache yang terlihat.",
                                    "Select / deselect every visible cache folder.",
                                ))
                                .changed()
                            {
                                for path in &visible_paths {
                                    if all {
                                        app.selected_cache_paths.insert(path.clone());
                                    } else {
                                        app.selected_cache_paths.remove(path);
                                    }
                                }
                            }
                        });
                        header.col(|ui| {
                            let scanned_tag = app
                                .cache_report
                                .as_ref()
                                .map(|r| format!("  •  {}", r.scanned_at))
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "{} ({}){scanned_tag}",
                                    tr(lang, "Folder Cache Eksternal", "External Cache Folder"),
                                    entries.len()
                                ))
                                .size(11.5)
                                .strong()
                                .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Kategori", "Category"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Ukuran", "Size"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                    })
                    .body(|body| {
                        body.rows(42.0, entries.len(), |mut row| {
                            let item = &entries[row.index()];
                            row.col(|ui| {
                                let mut chk = app.selected_cache_paths.contains(&item.path);
                                if ui.checkbox(&mut chk, "").changed() {
                                    if chk {
                                        app.selected_cache_paths.insert(item.path.clone());
                                    } else {
                                        app.selected_cache_paths.remove(&item.path);
                                    }
                                }
                            });
                            row.col(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&item.label).strong().size(12.5));
                                    ui.label(
                                        RichText::new(&item.path)
                                            .monospace()
                                            .size(10.5)
                                            .color(c.muted),
                                    );
                                });
                            });
                            row.col(|ui| {
                                badge(ui, &item.category, c.accent, c.blue_bg);
                            });
                            row.col(|ui| {
                                let col = if item.size_bytes >= 50 * 1024 * 1024 {
                                    c.red
                                } else if item.size_bytes >= 10 * 1024 * 1024 {
                                    c.amber
                                } else {
                                    c.text_secondary
                                };
                                ui.label(
                                    RichText::new(format_bytes(item.size_bytes))
                                        .strong()
                                        .size(12.0)
                                        .color(col),
                                );
                            });
                        });
                    });
            }
        });

    ui.add_space(6.0);

    // Bottom Cache action bar
    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !entries.is_empty(),
                        egui::Button::new(tr(lang, "Pilih Semua", "Select All")),
                    )
                    .clicked()
                {
                    for e in &entries {
                        app.selected_cache_paths.insert(e.path.clone());
                    }
                }
                if ui
                    .add_enabled(
                        !app.selected_cache_paths.is_empty(),
                        egui::Button::new("Reset"),
                    )
                    .clicked()
                {
                    app.selected_cache_paths.clear();
                }
                if ui
                    .add_enabled(
                        !entries.is_empty(),
                        egui::Button::new(tr(lang, "Export CSV", "Export CSV")),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Simpan hasil scan cache ke file CSV di folder exports.",
                        "Save the cache scan result to a CSV file in exports.",
                    ))
                    .clicked()
                {
                    match crate::history::write_cache_csv_report(&entries) {
                        Ok(path) => {
                            app.log(format!("Cache scan CSV exported: {}", path.display()));
                            app.toast = Some((
                                format!(
                                    "{}: {}",
                                    tr(lang, "CSV cache diexport", "Cache CSV exported"),
                                    path.display()
                                ),
                                c.green,
                            ));
                            reveal_in_file_manager(&path, true);
                        }
                        Err(e) => app.toast = Some((e, c.red)),
                    }
                }
                ui.separator();
                ui.checkbox(&mut app.dry_run, "Dry Run");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_clean = !busy && !selected_targets.is_empty();
                    let btn_lbl = if app.dry_run {
                        format!(
                            "{} ({} • ~{})",
                            tr(lang, "Simulasi Hapus Cache", "Simulate Clean"),
                            selected_targets.len(),
                            format_bytes(sel_bytes)
                        )
                    } else {
                        format!(
                            "{} ({} • ~{})",
                            tr(lang, "Hapus Cache Terpilih", "Clean Selected Cache"),
                            selected_targets.len(),
                            format_bytes(sel_bytes)
                        )
                    };
                    if primary_button(
                        ui,
                        c,
                        &btn_lbl,
                        can_clean,
                        if app.dry_run {
                            c.accent_btn
                        } else {
                            c.danger_btn
                        },
                    )
                    .clicked()
                    {
                        app.trigger_clean_external_caches(selected_targets);
                    }
                });
            });
        });
}

// ============================================================================
// 2. MEMORY CLEANER (RAM)
// ============================================================================

fn render_memory_cleaner(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    let busy = app.is_busy();

    // Compact live RAM telemetry banner + 1-Click Optimizer Hero Card
    card_frame(c).show(ui, |ui| {
        ui.horizontal(|ui| {
            tool_icon(ui, ToolIconKind::Memory, 38.0, c.accent, c.blue_bg, true);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Optimasi Memori Latar Belakang (`am kill-all`)",
                            "Background RAM Optimizer (`am kill-all`)",
                        ))
                        .size(14.5)
                        .strong(),
                    );
                    badge(
                        ui,
                        tr(lang, "PROSES SISTEM DIKUNCI", "SYSTEM PROCESSES LOCKED"),
                        c.green,
                        c.green_bg,
                    );
                    if let Some(dkb) = app.last_memory_delta_kb
                        && dkb > 0
                    {
                        badge(
                            ui,
                            &format!(
                                "+{} RAM {}",
                                format_bytes(dkb as u64 * 1024),
                                tr(lang, "dibebaskan", "freed")
                            ),
                            c.green,
                            c.green_bg,
                        );
                    }
                });
                ui.add_space(2.0);
                if let Some(rep) = &app.memory_report {
                    let r = &rep.ram;
                    ui.label(
                        RichText::new(format!(
                            "Total {}  •  {}: {} ({}%)  •  {}: {}  •  Cached: {}  •  Swap: {}  ({})",
                            format_bytes(r.total_kb * 1024),
                            tr(lang, "Terpakai", "Used"),
                            format_bytes(r.used_kb() * 1024),
                            r.used_percent(),
                            tr(lang, "Tersedia", "Available"),
                            format_bytes(r.available_kb * 1024),
                            format_bytes(r.cached_kb * 1024),
                            format_bytes(r.swap_total_kb * 1024),
                            rep.scanned_at
                        ))
                        .size(11.5)
                        .color(c.text_secondary),
                    );
                } else {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Menutup proses background yang aman dibersihkan tanpa mematikan aplikasi yang sedang Anda buka atau layanan inti sistem.",
                            "Safely terminates killable background processes without disrupting foreground apps or core system daemons.",
                        ))
                        .size(12.0)
                        .color(c.text_secondary),
                    );
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let lbl = if app.dry_run {
                    tr(lang, "Simulasi Optimasi RAM", "Simulate Optimize RAM")
                } else {
                    tr(lang, "Optimalkan RAM Sekarang", "Optimize RAM Now")
                };
                if primary_button(ui, c, lbl, !busy, c.accent_btn).clicked() {
                    app.trigger_optimize_memory();
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr(lang, "Refresh RAM", "Refresh RAM")),
                    )
                    .clicked()
                {
                    app.trigger_scan_memory();
                }
            });
        });

        if let Some(rep) = &app.memory_report {
            let pct = rep.ram.used_percent();
            let bar_col = if pct >= 85 {
                c.red
            } else if pct >= 70 {
                c.amber
            } else {
                c.accent
            };
            ui.add_space(7.0);
            ui.add(
                ProgressBar::new((pct as f32 / 100.0).clamp(0.0, 1.0))
                    .desired_height(7.0)
                    .corner_radius(CornerRadius::same(4))
                    .fill(bar_col),
            );
        }
    });

    ui.add_space(8.0);

    let procs = app
        .memory_report
        .as_ref()
        .map(|r| r.processes.clone())
        .unwrap_or_default();

    let selected_pkgs: Vec<String> = app.selected_memory_pkgs.iter().cloned().collect();
    let sel_ram_bytes: u64 = procs
        .iter()
        .filter(|p| app.selected_memory_pkgs.contains(&p.package_name))
        .map(|p| p.rss_kb * 1024)
        .sum();
    let mut single_stop: Option<String> = None;

    let table_h = (ui.available_height() - 62.0).max(160.0);

    Frame::new()
        .fill(c.bg_card_alt)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            if app.memory_report.is_none() {
                ui.set_min_height(table_h);
                ui.vertical_centered(|ui| {
                    ui.add_space(34.0);
                    tool_icon(ui, ToolIconKind::Memory, 50.0, c.accent, c.blue_bg, true);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Analisis Pemakaian RAM & Proses Aktif",
                            "Live RAM & Active Process Analyzer",
                        ))
                        .size(14.5)
                        .strong(),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Klik 'Mulai Scan RAM' untuk melihat aplikasi pemakan memori terberat dan force-stop secara selektif.",
                            "Click 'Start RAM Scan' to inspect top memory-heavy apps and force-stop selectively.",
                        ))
                        .size(12.0)
                        .color(c.muted),
                    );
                    ui.add_space(12.0);
                    if primary_button(
                        ui,
                        c,
                        tr(lang, "Mulai Scan RAM", "Start RAM Scan"),
                        !busy,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.trigger_scan_memory();
                    }
                });
            } else {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .min_scrolled_height(table_h)
                    .max_scroll_height(table_h)
                    .column(Column::exact(44.0))
                    .column(Column::remainder().at_least(250.0))
                    .column(Column::initial(82.0).at_least(68.0))
                    .column(Column::initial(112.0).at_least(90.0))
                    .column(Column::initial(115.0).at_least(95.0))
                    .column(Column::initial(96.0).at_least(80.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| {
                            let selectable: Vec<String> = procs
                                .iter()
                                .filter(|p| !p.is_system_protected)
                                .map(|p| p.package_name.clone())
                                .collect();
                            let all_selected = !selectable.is_empty()
                                && selectable
                                    .iter()
                                    .all(|p| app.selected_memory_pkgs.contains(p));
                            let mut all = all_selected;
                            if ui
                                .add_enabled(
                                    !selectable.is_empty(),
                                    egui::Checkbox::without_text(&mut all),
                                )
                                .on_hover_text(tr(
                                    lang,
                                    "Pilih / batal pilih semua proses yang boleh dihentikan (proses sistem dikunci).",
                                    "Select / deselect every stoppable process (system processes stay locked).",
                                ))
                                .changed()
                            {
                                for pkg in &selectable {
                                    if all {
                                        app.selected_memory_pkgs.insert(pkg.clone());
                                    } else {
                                        app.selected_memory_pkgs.remove(pkg);
                                    }
                                }
                            }
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    tr(lang, "Proses / Aplikasi Aktif", "Running App / Process"),
                                    procs.len()
                                ))
                                .size(11.5)
                                .strong()
                                .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Proses", "Procs"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new("RAM (RSS)")
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Tipe", "Type"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Aksi", "Action"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                    })
                    .body(|body| {
                        body.rows(42.0, procs.len(), |mut row| {
                            let proc = &procs[row.index()];
                            row.col(|ui| {
                                if proc.is_system_protected {
                                    ui.label(RichText::new("LOCK").size(9.5).strong().color(c.red));
                                } else {
                                    let mut chk =
                                        app.selected_memory_pkgs.contains(&proc.package_name);
                                    if ui.checkbox(&mut chk, "").changed() {
                                        if chk {
                                            app.selected_memory_pkgs
                                                .insert(proc.package_name.clone());
                                        } else {
                                            app.selected_memory_pkgs.remove(&proc.package_name);
                                        }
                                    }
                                }
                            });
                            row.col(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&proc.label).strong().size(12.5));
                                    ui.label(
                                        RichText::new(&proc.package_name)
                                            .monospace()
                                            .size(10.5)
                                            .color(c.muted),
                                    );
                                });
                            });
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(format!("{}x", proc.process_count))
                                        .size(11.5)
                                        .color(c.muted),
                                );
                            });
                            row.col(|ui| {
                                let bytes = proc.rss_kb * 1024;
                                let col = if bytes >= 250 * 1024 * 1024 {
                                    c.red
                                } else if bytes >= 120 * 1024 * 1024 {
                                    c.amber
                                } else {
                                    c.text_secondary
                                };
                                ui.label(
                                    RichText::new(format_bytes(bytes))
                                        .strong()
                                        .size(12.0)
                                        .color(col),
                                );
                            });
                            row.col(|ui| {
                                if proc.is_system_protected {
                                    badge(ui, "System Core", c.red, c.red_bg);
                                } else if proc.is_third_party {
                                    badge(ui, "User App", c.accent, c.blue_bg);
                                } else {
                                    badge(ui, "System App", c.muted, c.bg_card);
                                }
                            });
                            row.col(|ui| {
                                if !proc.is_system_protected
                                    && ui
                                        .add_enabled(!busy, egui::Button::new("Force Stop").small())
                                        .clicked()
                                {
                                    single_stop = Some(proc.package_name.clone());
                                }
                            });
                        });
                    });
            }
        });

    ui.add_space(6.0);

    // Bottom RAM action bar
    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !procs.is_empty(),
                        egui::Button::new(tr(
                            lang,
                            "Pilih App User Berat (>150 MB)",
                            "Select Heavy User Apps (>150 MB)",
                        )),
                    )
                    .clicked()
                {
                    for p in &procs {
                        if !p.is_system_protected && p.is_third_party && p.rss_kb >= 150 * 1024 {
                            app.selected_memory_pkgs.insert(p.package_name.clone());
                        }
                    }
                }
                if ui
                    .add_enabled(
                        !app.selected_memory_pkgs.is_empty(),
                        egui::Button::new("Reset"),
                    )
                    .clicked()
                {
                    app.selected_memory_pkgs.clear();
                }
                if ui
                    .add_enabled(
                        !procs.is_empty(),
                        egui::Button::new(tr(lang, "Export CSV", "Export CSV")),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Simpan daftar proses yang berjalan ke file CSV di folder exports.",
                        "Save the running process list to a CSV file in exports.",
                    ))
                    .clicked()
                {
                    match crate::history::write_processes_csv_report(&procs) {
                        Ok(path) => {
                            app.log(format!("Process list CSV exported: {}", path.display()));
                            app.toast = Some((
                                format!(
                                    "{}: {}",
                                    tr(lang, "CSV proses diexport", "Process CSV exported"),
                                    path.display()
                                ),
                                c.green,
                            ));
                            reveal_in_file_manager(&path, true);
                        }
                        Err(e) => app.toast = Some((e, c.red)),
                    }
                }
                ui.separator();
                ui.checkbox(&mut app.dry_run, "Dry Run");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_stop = !busy && !selected_pkgs.is_empty();
                    let btn_lbl = format!(
                        "{} ({} • ~{})",
                        tr(lang, "Force Stop Terpilih", "Force Stop Selected"),
                        selected_pkgs.len(),
                        format_bytes(sel_ram_bytes)
                    );
                    if primary_button(
                        ui,
                        c,
                        &btn_lbl,
                        can_stop,
                        if app.dry_run {
                            c.accent_btn
                        } else {
                            c.danger_btn
                        },
                    )
                    .clicked()
                    {
                        app.trigger_force_stop_selected(selected_pkgs);
                    }
                });
            });
        });

    if let Some(pkg) = single_stop {
        app.trigger_force_stop_selected(vec![pkg]);
    }
}

// ============================================================================
// 3. MEDIA CLEANER (LARGEST PHOTOS / IMAGES / VIDEOS + LAST ACCESSED TIME)
// ============================================================================

fn render_media_cleaner(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    let busy = app.is_busy();
    let now_secs = Local::now().timestamp();

    let total_count = app.media_files.len();
    let video_count = app
        .media_files
        .iter()
        .filter(|m| m.kind == MediaKind::Video)
        .count();
    let img_count = total_count.saturating_sub(video_count);
    let total_bytes: u64 = app.media_files.iter().map(|m| m.size_bytes).sum();

    let selected_entries: Vec<MediaFileEntry> = app
        .media_files
        .iter()
        .filter(|m| app.selected_media_paths.contains(&m.path))
        .cloned()
        .collect();
    let sel_bytes: u64 = selected_entries.iter().map(|m| m.size_bytes).sum();

    // Optional last media clean banner
    if let Some(res) = app.last_media_result.clone() {
        subtle_card_frame(c).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                badge(
                    ui,
                    if res.dry_run { "DRY RUN" } else { "SELESAI" },
                    c.green,
                    c.green_bg,
                );
                ui.label(
                    RichText::new(format!(
                        "{}: {} backup, {} dihapus (~{}){}",
                        tr(lang, "Hasil Terakhir", "Last Result"),
                        res.backed_up_count,
                        res.deleted_count,
                        format_bytes(res.bytes_reclaimed),
                        if res.failed_count > 0 {
                            format!(" • {} gagal", res.failed_count)
                        } else {
                            String::new()
                        }
                    ))
                    .size(12.0),
                );
                if let Some(dir) = &res.backup_root_dir
                    && !res.dry_run
                    && ui
                        .small_button(tr(lang, "Buka Folder Backup", "Open Backup Folder"))
                        .clicked()
                {
                    reveal_in_file_manager(Path::new(dir), false);
                }
            });
        });
        ui.add_space(6.0);
    }

    // Filter & Scan toolbar
    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if primary_button(
                    ui,
                    c,
                    tr(lang, "Scan Media HP", "Scan Device Media"),
                    !busy,
                    c.accent_btn,
                )
                .clicked()
                {
                    app.trigger_scan_media();
                }

                egui::ComboBox::from_id_salt("media_min_mb_combo")
                    .width(96.0)
                    .selected_text(format!(">= {} MB", app.media_min_mb))
                    .show_ui(ui, |ui| {
                        for mb in [1u64, 5, 10, 50, 100] {
                            ui.selectable_value(&mut app.media_min_mb, mb, format!(">= {mb} MB"));
                        }
                    });

                ui.separator();

                ui.selectable_value(
                    &mut app.media_kind_filter,
                    MediaKindFilter::All,
                    tr(lang, "Semua", "All"),
                );
                ui.selectable_value(
                    &mut app.media_kind_filter,
                    MediaKindFilter::VideoOnly,
                    format!("Video ({video_count})"),
                );
                ui.selectable_value(
                    &mut app.media_kind_filter,
                    MediaKindFilter::ImageOnly,
                    format!("{} ({img_count})", tr(lang, "Foto", "Photos")),
                );

                ui.separator();

                egui::ComboBox::from_id_salt("media_sort_combo")
                    .width(172.0)
                    .selected_text(format!(
                        "{}: {}",
                        tr(lang, "Urut", "Sort"),
                        app.media_sort.label(lang)
                    ))
                    .show_ui(ui, |ui| {
                        for s in [
                            MediaSort::Largest,
                            MediaSort::OldestAccess,
                            MediaSort::NewestAccess,
                            MediaSort::NameAsc,
                        ] {
                            ui.selectable_value(&mut app.media_sort, s, s.label(lang));
                        }
                    });

                ui.add(
                    egui::TextEdit::singleline(&mut app.media_search)
                        .desired_width(178.0)
                        .hint_text(tr(
                            lang,
                            "Cari folder / nama file (bisa beberapa kata)...",
                            "Search folder / filename (multiple words allowed)...",
                        )),
                );
                if !app.media_search.is_empty() && ui.small_button("✕").clicked() {
                    app.media_search.clear();
                }
                if ui
                    .add_enabled(
                        app.media_scanned && !app.media_files.is_empty(),
                        egui::Button::new(tr(lang, "Export CSV", "Export CSV")),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Simpan hasil scan media ke file CSV di folder exports.",
                        "Save the media scan result to a CSV file in the exports folder.",
                    ))
                    .clicked()
                {
                    match crate::history::write_media_csv_report(&app.media_files) {
                        Ok(path) => {
                            app.log(format!("Media scan CSV exported: {}", path.display()));
                            app.toast = Some((
                                format!(
                                    "{}: {}",
                                    tr(lang, "CSV media diexport", "Media CSV exported"),
                                    path.display()
                                ),
                                c.green,
                            ));
                            reveal_in_file_manager(&path, true);
                        }
                        Err(e) => app.toast = Some((e, c.red)),
                    }
                }

                if app.media_scanned {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        badge(
                            ui,
                            &format!("Total: {}", format_bytes(total_bytes)),
                            c.amber,
                            c.amber_bg,
                        );
                    });
                }
            });
        });

    ui.add_space(6.0);

    // Filter + Sort visible media indices
    let q = app.media_search.trim().to_lowercase();
    let mut visible: Vec<usize> = app
        .media_files
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            let kind_ok = match app.media_kind_filter {
                MediaKindFilter::All => true,
                MediaKindFilter::VideoOnly => m.kind == MediaKind::Video,
                MediaKindFilter::ImageOnly => m.kind == MediaKind::Image,
            };
            if !kind_ok {
                return false;
            }
            m.matches_search(&q)
        })
        .map(|(i, _)| i)
        .collect();

    match app.media_sort {
        MediaSort::Largest => {
            visible.sort_by(|&a, &b| {
                app.media_files[b]
                    .size_bytes
                    .cmp(&app.media_files[a].size_bytes)
            });
        }
        MediaSort::OldestAccess => {
            visible.sort_by(|&a, &b| {
                app.media_files[a]
                    .effective_access_epoch()
                    .cmp(&app.media_files[b].effective_access_epoch())
            });
        }
        MediaSort::NewestAccess => {
            visible.sort_by(|&a, &b| {
                app.media_files[b]
                    .effective_access_epoch()
                    .cmp(&app.media_files[a].effective_access_epoch())
            });
        }
        MediaSort::NameAsc => {
            visible.sort_by(|&a, &b| {
                app.media_files[a]
                    .file_name
                    .to_lowercase()
                    .cmp(&app.media_files[b].file_name.to_lowercase())
            });
        }
    }

    let mut preview_path: Option<String> = None;
    let table_h = (ui.available_height() - 62.0).max(165.0);

    Frame::new()
        .fill(c.bg_card_alt)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            if !app.media_scanned {
                ui.set_min_height(table_h);
                ui.vertical_centered(|ui| {
                    ui.add_space(32.0);
                    tool_icon(ui, ToolIconKind::Media, 54.0, c.amber, c.amber_bg, true);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Pindai Foto, Gambar & Video Terbesar",
                            "Scan Largest Photos, Images & Videos",
                        ))
                        .size(15.0)
                        .strong(),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Memindai DCIM, Pictures, Movies, WhatsApp, Telegram, ScreenRecorder & Download — lengkap dengan ukuran + tanggal terakhir diakses.",
                            "Scans DCIM, Pictures, Movies, WhatsApp, Telegram, ScreenRecorder & Download — with exact size + last accessed timestamp.",
                        ))
                        .size(12.0)
                        .color(c.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Aman: tersedia tombol Lihat (Preview) di PC & opsi Backup ke PC otomatis sebelum hapus.",
                            "Safe by default: includes PC quick Preview & automatic Backup-to-PC before deleting.",
                        ))
                        .size(11.5)
                        .color(c.green),
                    );
                    ui.add_space(14.0);
                    if primary_button(
                        ui,
                        c,
                        tr(lang, "Mulai Scan Media Terbesar", "Start Large Media Scan"),
                        !busy,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.trigger_scan_media();
                    }
                });
            } else if visible.is_empty() {
                ui.set_min_height(table_h);
                ui.vertical_centered(|ui| {
                    ui.add_space(44.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Tidak ada file media yang cocok dengan filter saat ini.",
                            "No media files match the current filter.",
                        ))
                        .color(c.muted),
                    );
                });
            } else {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .min_scrolled_height(table_h)
                    .max_scroll_height(table_h)
                    .column(Column::exact(36.0))
                    .column(Column::remainder().at_least(250.0))
                    .column(Column::initial(95.0).at_least(80.0))
                    .column(Column::initial(95.0).at_least(80.0))
                    .column(Column::initial(185.0).at_least(155.0))
                    .column(Column::initial(84.0).at_least(72.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| {
                            let visible_paths: Vec<String> = visible
                                .iter()
                                .filter_map(|i| app.media_files.get(*i).map(|m| m.path.clone()))
                                .collect();
                            let all_selected = !visible_paths.is_empty()
                                && visible_paths
                                    .iter()
                                    .all(|p| app.selected_media_paths.contains(p));
                            let mut all = all_selected;
                            if ui
                                .add_enabled(
                                    !visible_paths.is_empty(),
                                    egui::Checkbox::without_text(&mut all),
                                )
                                .on_hover_text(tr(
                                    lang,
                                    "Pilih / batal pilih semua file media yang terlihat.",
                                    "Select / deselect every visible media file.",
                                ))
                                .changed()
                            {
                                for path in &visible_paths {
                                    if all {
                                        app.selected_media_paths.insert(path.clone());
                                    } else {
                                        app.selected_media_paths.remove(path);
                                    }
                                }
                            }
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({})",
                                    tr(lang, "Nama File & Folder", "File & Folder"),
                                    visible.len()
                                ))
                                .size(11.5)
                                .strong()
                                .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Tipe", "Type"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Ukuran", "Size"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new(tr(lang, "Terakhir Diakses", "Last Accessed"))
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                        header.col(|ui| {
                            ui.label(
                                RichText::new("Preview")
                                    .size(11.5)
                                    .strong()
                                    .color(c.text_secondary),
                            );
                        });
                    })
                    .body(|body| {
                        body.rows(44.0, visible.len(), |mut row| {
                            let item = &app.media_files[visible[row.index()]];
                            let path_clone = item.path.clone();

                            row.col(|ui| {
                                let mut chk = app.selected_media_paths.contains(&path_clone);
                                if ui.checkbox(&mut chk, "").changed() {
                                    if chk {
                                        app.selected_media_paths.insert(path_clone.clone());
                                    } else {
                                        app.selected_media_paths.remove(&path_clone);
                                    }
                                }
                            });

                            row.col(|ui| {
                                let tip = format!(
                                    "{}\nTerakhir diakses: {}\nTerakhir diubah: {}",
                                    item.path,
                                    format_epoch_date(item.last_access_epoch),
                                    format_epoch_date(item.modified_epoch),
                                );
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&item.file_name).strong().size(12.5))
                                        .on_hover_text(&tip);
                                    ui.label(
                                        RichText::new(&item.folder_display)
                                            .size(10.5)
                                            .color(c.muted),
                                    )
                                    .on_hover_text(&tip);
                                });
                            });

                            row.col(|ui| {
                                let (fg, bg) = match item.kind {
                                    MediaKind::Video => (c.amber, c.amber_bg),
                                    MediaKind::Image => (c.blue, c.blue_bg),
                                };
                                badge(
                                    ui,
                                    &format!("{} {}", item.kind.short_badge(lang), item.extension),
                                    fg,
                                    bg,
                                );
                            });

                            row.col(|ui| {
                                let col = if item.size_bytes >= 200 * 1024 * 1024 {
                                    c.red
                                } else if item.size_bytes >= 50 * 1024 * 1024 {
                                    c.amber
                                } else {
                                    c.text_secondary
                                };
                                ui.label(
                                    RichText::new(format_bytes(item.size_bytes))
                                        .strong()
                                        .size(12.0)
                                        .color(col),
                                );
                            });

                            row.col(|ui| {
                                let access_ts = item.effective_access_epoch();
                                let age_days = now_secs.saturating_sub(access_ts) / 86_400;
                                let age_col = if age_days >= 180 {
                                    c.red
                                } else if age_days >= 90 {
                                    c.amber
                                } else {
                                    c.muted
                                };
                                let tip = format!(
                                    "Akses (atime): {}\nModifikasi (mtime): {}",
                                    format_epoch_date(item.last_access_epoch),
                                    format_epoch_date(item.modified_epoch)
                                );
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(format_epoch_date(access_ts)).size(11.5),
                                    )
                                    .on_hover_text(&tip);
                                    ui.label(
                                        RichText::new(format_relative_age(
                                            access_ts, now_secs, lang,
                                        ))
                                        .size(10.5)
                                        .color(age_col),
                                    )
                                    .on_hover_text(&tip);
                                });
                            });

                            row.col(|ui| {
                                if ui
                                    .add_enabled(
                                        !busy,
                                        egui::Button::new(tr(lang, "Lihat", "View")).small(),
                                    )
                                    .on_hover_text(tr(
                                        lang,
                                        "Unduh sementara & buka di Preview / QuickTime untuk cek isi file sebelum dihapus.",
                                        "Pull temporarily & open in system viewer to inspect before deleting.",
                                    ))
                                    .clicked()
                                {
                                    preview_path = Some(path_clone);
                                }
                            });
                        });
                    });
            }
        });

    ui.add_space(6.0);

    // Bottom Media safety action bar
    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(
            1.0,
            if selected_entries.is_empty() {
                c.border
            } else {
                c.border_strong
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let has_sel = !selected_entries.is_empty() && !busy;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        app.media_scanned,
                        egui::Button::new(tr(lang, "Video > 100 MB", "Videos > 100 MB")),
                    )
                    .clicked()
                {
                    for m in &app.media_files {
                        if m.kind == MediaKind::Video && m.size_bytes >= 100 * 1024 * 1024 {
                            app.selected_media_paths.insert(m.path.clone());
                        }
                    }
                }
                if ui
                    .add_enabled(
                        app.media_scanned,
                        egui::Button::new(tr(lang, "> 90 Hari", "> 90 Days Old")),
                    )
                    .clicked()
                {
                    for m in &app.media_files {
                        let age_days =
                            now_secs.saturating_sub(m.effective_access_epoch()) / 86_400;
                        if age_days >= 90 {
                            app.selected_media_paths.insert(m.path.clone());
                        }
                    }
                }
                if ui
                    .add_enabled(
                        !app.selected_media_paths.is_empty(),
                        egui::Button::new("Reset"),
                    )
                    .clicked()
                {
                    app.selected_media_paths.clear();
                }

                ui.separator();

                if ui
                    .checkbox(
                        &mut app.settings.auto_backup_media,
                        tr(lang, "Backup ke PC dulu", "Backup to PC first"),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Sangat disarankan: salin foto/video ke folder backup Slimdroid di komputer sebelum dihapus dari HP.",
                        "Highly recommended: pull files to Slimdroid backup folder on your computer before deleting from phone.",
                    ))
                    .changed()
                {
                    app.persist_settings();
                }
                ui.checkbox(&mut app.dry_run, "Dry Run");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let del_lbl = if app.dry_run {
                        format!(
                            "{} ({} • ~{})",
                            tr(lang, "Simulasi Hapus", "Simulate Delete"),
                            selected_entries.len(),
                            format_bytes(sel_bytes)
                        )
                    } else {
                        format!(
                            "{} ({} • ~{})",
                            tr(lang, "Hapus Media", "Delete Media"),
                            selected_entries.len(),
                            format_bytes(sel_bytes)
                        )
                    };
                    if primary_button(
                        ui,
                        c,
                        &del_lbl,
                        has_sel,
                        if app.dry_run { c.accent_btn } else { c.danger_btn },
                    )
                    .clicked()
                    {
                        app.pending_media_modal = Some(PendingMediaModal {
                            files: selected_entries.clone(),
                            backup_to_pc: app.settings.auto_backup_media,
                            delete_from_phone: true,
                        });
                    }

                    if ui
                        .add_enabled(
                            has_sel,
                            egui::Button::new(format!(
                                "{} ({})",
                                tr(lang, "Backup Saja", "Backup Only"),
                                selected_entries.len()
                            )),
                        )
                        .clicked()
                    {
                        app.pending_media_modal = Some(PendingMediaModal {
                            files: selected_entries.clone(),
                            backup_to_pc: true,
                            delete_from_phone: false,
                        });
                    }

                    if ui
                        .button(tr(lang, "Folder Backup", "Backup Folder"))
                        .clicked()
                    {
                        let d = media_backups_dir();
                        let _ = std::fs::create_dir_all(&d);
                        reveal_in_file_manager(&d, false);
                    }
                });
            });
        });

    if let Some(rp) = preview_path {
        app.trigger_preview_media(rp);
    }
}
