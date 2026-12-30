use crate::adb::reveal_in_file_manager;
use crate::app::{ActiveTab, PackageFilter, PendingActionModal, PresetFilterMode, Slimdroid};
use crate::history::presets_export_dir;
use crate::i18n::{Language, tr};
use crate::models::{DebloatAction, Preset, format_bytes};
use crate::presets::export_preset_to_dir;
use crate::ui::{
    DeckCardSpec, ThemeColors, ToolIconKind, badge, card_frame, deck_card, primary_button,
    safety_badge, subtle_card_frame, tool_icon,
};
use egui::{CornerRadius, Frame, Margin, Pos2, RichText, ScrollArea, Stroke, Ui};

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Quick Debloat Presets").size(19.0).strong());
                badge(
                    ui,
                    tr(lang, "MULTI-BRAND • AMAN", "MULTI-BRAND • SAFE"),
                    c.accent,
                    c.blue_bg,
                );
            });
            ui.label(
                RichText::new(tr(
                    lang,
                    "Preset kurasi aman untuk Xiaomi, Infinix/Tecno, Samsung, Oppo/Realme, Vivo + berbagi JSON komunitas.",
                    "Curated safe presets for Xiaomi, Infinix/Tecno, Samsung, Oppo/Realme, Vivo + JSON sharing.",
                ))
                .size(12.0)
                .color(c.muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr(lang, "Import JSON", "Import JSON")).clicked() {
                app.show_import_preset_bar = !app.show_import_preset_bar;
            }
            ui.checkbox(&mut app.dry_run, tr(lang, "Simulasi (Dry Run)", "Dry Run"))
                .on_hover_text(tr(
                    lang,
                    "Uji coba eksekusi tanpa mengubah apa pun di HP.",
                    "Simulate execution without modifying the device.",
                ));
        });
    });

    if app.show_import_preset_bar {
        ui.add_space(8.0);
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
                            "Path file preset (.json):",
                            "Preset JSON file path:",
                        ))
                        .size(12.0)
                        .strong(),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.import_preset_path)
                            .desired_width((ui.available_width() - 250.0).max(200.0))
                            .hint_text("/path/to/slimdroid_preset_xxx.json"),
                    );
                    let can_imp = !app.import_preset_path.trim().is_empty();
                    if primary_button(ui, &c, "Import", can_imp, c.accent_btn).clicked() {
                        app.import_preset_from_input();
                    }
                    if ui
                        .button(tr(lang, "Folder Preset", "Presets Folder"))
                        .clicked()
                    {
                        let d = presets_export_dir();
                        let _ = std::fs::create_dir_all(&d);
                        reveal_in_file_manager(&d, false);
                    }
                });
            });
    }

    ui.add_space(10.0);

    // 3 Proportional Interactive Preset Category Deck Cards (replaces plain filter buttons!)
    let all_presets = app.all_presets();
    let rec_presets = app.recommended_presets_for_active_device();
    let custom_count = app.history.custom_presets.len();
    let rec_matched_total: usize = rec_presets
        .iter()
        .map(|p| app.cached_preset_matches(&p.id).len())
        .sum();
    let rec_active_presets = rec_presets
        .iter()
        .filter(|p| !app.cached_preset_matches(&p.id).is_empty())
        .count();
    let dev_os_lbl = app
        .active_device_info
        .as_ref()
        .map(|d| d.os_flavor.label())
        .unwrap_or("Multi-Brand Android");

    ui.columns(3, |cols| {
        let s1 = DeckCardSpec {
            icon: ToolIconKind::Bolt,
            title: tr(lang, "Rekomendasi HP Ini", "For This Device"),
            subtitle: dev_os_lbl,
            accent: c.accent,
            icon_bg: c.blue_bg,
            pill_text: format!("{} PRESET", rec_presets.len()),
            pill_fg: c.accent,
            pill_bg: c.blue_bg,
            metric_left: if app.active_device_info.is_some() {
                format!("{rec_matched_total} {}", tr(lang, "paket cocok", "matches"))
            } else {
                tr(lang, "Siap dipindai", "Ready to match").into()
            },
            metric_right: format!("{rec_active_presets} {}", tr(lang, "aktif", "active")),
            progress: Some(if !rec_presets.is_empty() {
                (rec_active_presets as f32 / rec_presets.len() as f32).max(0.15)
            } else {
                0.0
            }),
            selected: app.preset_filter == PresetFilterMode::RecommendedForDevice,
            clickable: true,
        };
        if deck_card(&mut cols[0], &c, "preset_deck_rec", &s1) {
            app.preset_filter = PresetFilterMode::RecommendedForDevice;
        }

        let s2 = DeckCardSpec {
            icon: ToolIconKind::Smartphone,
            title: tr(lang, "Semua Brand OEM", "All OEM Brands"),
            subtitle: "Xiaomi, Infinix, Samsung, Oppo, Vivo",
            accent: c.green,
            icon_bg: c.green_bg,
            pill_text: format!("{} PRESET", all_presets.len()),
            pill_fg: c.green,
            pill_bg: c.green_bg,
            metric_left: if !app.uad_db.is_empty() {
                format!("UAD-ng: {} paket", app.uad_db.len())
            } else {
                tr(lang, "Proteksi bootloop aktif", "Bootloop guard ON").into()
            },
            metric_right: tr(lang, "Multi-Brand", "Multi-Brand").into(),
            progress: None,
            selected: app.preset_filter == PresetFilterMode::All,
            clickable: true,
        };
        if deck_card(&mut cols[1], &c, "preset_deck_all", &s2) {
            app.preset_filter = PresetFilterMode::All;
        }

        let s3 = DeckCardSpec {
            icon: ToolIconKind::BackupZip,
            title: tr(lang, "Preset Kustom & JSON", "Custom & JSON"),
            subtitle: tr(
                lang,
                "Preset buatan sendiri & komunitas",
                "User-saved & community JSON presets",
            ),
            accent: c.amber,
            icon_bg: c.amber_bg,
            pill_text: format!("{custom_count} KUSTOM"),
            pill_fg: c.amber,
            pill_bg: c.amber_bg,
            metric_left: "Format slimdroid-preset-v1".into(),
            metric_right: tr(lang, "Aman tersanitasi", "Auto-sanitized").into(),
            progress: None,
            selected: app.preset_filter == PresetFilterMode::CustomOnly,
            clickable: true,
        };
        if deck_card(&mut cols[2], &c, "preset_deck_custom", &s3) {
            app.preset_filter = PresetFilterMode::CustomOnly;
        }
    });

    ui.add_space(12.0);

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.preset_search)
                .desired_width(280.0)
                .hint_text(tr(
                    lang,
                    "Cari preset (bisa beberapa kata)...",
                    "Search presets (multiple words allowed)...",
                )),
        );
        if !app.preset_search.is_empty() && ui.small_button("✕").clicked() {
            app.preset_search.clear();
        }
    });

    ui.add_space(8.0);

    let brand_key = app
        .active_device_info
        .as_ref()
        .map(|d| d.os_flavor.brand_key().to_string())
        .unwrap_or_else(|| "all".to_string());

    let filtered: Vec<Preset> = all_presets
        .into_iter()
        .filter(|p| match app.preset_filter {
            PresetFilterMode::RecommendedForDevice => {
                brand_key == "all" || p.matches_brand(&brand_key)
            }
            PresetFilterMode::All => true,
            PresetFilterMode::CustomOnly => p.is_custom,
        })
        .filter(|p| p.matches_search(&app.preset_search))
        .collect();

    let has_device = app.active_device_info.is_some();
    let busy = app.is_busy();

    let mut action_select_in_packages: Option<Vec<String>> = None;
    let mut action_quick_debloat: Option<(String, Vec<String>)> = None;
    let mut action_delete_custom: Option<String> = None;
    let mut action_duplicate_preset: Option<Preset> = None;
    let mut action_export_preset: Option<Preset> = None;

    let two_cols = ui.available_width() >= 860.0;

    ScrollArea::vertical()
        .id_salt("presets_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if filtered.is_empty() && !app.preset_search.trim().is_empty() {
                card_frame(&c).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Tidak ada preset yang cocok dengan pencarian.",
                                "No presets match the search.",
                            ))
                            .size(14.0)
                            .strong(),
                        );
                        ui.add_space(6.0);
                        if ui
                            .button(tr(lang, "Kosongkan Pencarian", "Clear Search"))
                            .clicked()
                        {
                            app.preset_search.clear();
                        }
                        ui.add_space(14.0);
                    });
                });
                return;
            }

            if filtered.is_empty() {
                card_frame(&c).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        tool_icon(ui, ToolIconKind::BackupZip, 48.0, c.amber, c.amber_bg, true);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Belum ada preset kustom tersimpan.",
                                "No custom presets saved yet.",
                            ))
                            .size(14.5)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Pilih paket di tab Packages lalu klik '+ Preset', atau import file JSON dari folder community-presets/.",
                                "Select packages in Packages and click '+ Preset', or import a JSON file from community-presets/.",
                            ))
                            .size(12.0)
                            .color(c.text_secondary),
                        );
                        ui.add_space(12.0);
                        if primary_button(
                            ui,
                            &c,
                            tr(lang, "Import Preset (.json)", "Import Preset (.json)"),
                            true,
                            c.accent_btn,
                        )
                        .clicked()
                        {
                            app.show_import_preset_bar = true;
                        }
                        ui.add_space(14.0);
                    });
                });
                return;
            }

            if two_cols {
                for pair in filtered.chunks(2) {
                    ui.columns(2, |cols| {
                        render_preset_card(
                            app,
                            &mut cols[0],
                            &c,
                            lang,
                            &pair[0],
                            has_device,
                            busy,
                            &mut action_select_in_packages,
                            &mut action_quick_debloat,
                            &mut action_delete_custom,
                            &mut action_export_preset,
                            &mut action_duplicate_preset,
                        );
                        if let Some(second) = pair.get(1) {
                            render_preset_card(
                                app,
                                &mut cols[1],
                                &c,
                                lang,
                                second,
                                has_device,
                                busy,
                                &mut action_select_in_packages,
                                &mut action_quick_debloat,
                                &mut action_delete_custom,
                                &mut action_export_preset,
                                &mut action_duplicate_preset,
                            );
                        }
                    });
                    ui.add_space(10.0);
                }
            } else {
                for preset in &filtered {
                    render_preset_card(
                        app,
                        ui,
                        &c,
                        lang,
                        preset,
                        has_device,
                        busy,
                        &mut action_select_in_packages,
                        &mut action_quick_debloat,
                        &mut action_delete_custom,
                        &mut action_export_preset,
                        &mut action_duplicate_preset,
                    );
                    ui.add_space(10.0);
                }
            }
        });

    if let Some(pkgs) = action_select_in_packages {
        app.selected_packages.clear();
        for p in pkgs {
            app.selected_packages.insert(p);
        }
        app.package_filter = PackageFilter::Selected;
        app.active_tab = ActiveTab::Packages;
    }

    if let Some((name, pkgs)) = action_quick_debloat {
        app.pending_modal = Some(PendingActionModal {
            title: format!(
                "{}: {name}",
                tr(lang, "Konfirmasi Quick Debloat", "Confirm Quick Debloat")
            ),
            preset_name: Some(name),
            action: DebloatAction::UninstallUser0,
            packages: pkgs,
        });
    }

    if let Some(del_id) = action_delete_custom {
        let name = app
            .all_presets()
            .into_iter()
            .find(|p| p.id == del_id)
            .map(|p| p.name)
            .unwrap_or_else(|| del_id.clone());
        app.pending_delete_preset = Some((del_id, name));
    }

    if let Some(preset) = action_duplicate_preset {
        app.duplicate_custom_preset(preset);
    }

    if let Some(preset) = action_export_preset {
        match export_preset_to_dir(&preset, &presets_export_dir()) {
            Ok(path) => {
                app.log(format!("Preset exported: {}", path.display()));
                app.toast = Some((
                    format!(
                        "{}: {}",
                        tr(lang, "Preset diexport (siap dibagikan)", "Preset exported"),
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
}

#[allow(clippy::too_many_arguments)]
fn render_preset_card(
    app: &Slimdroid,
    ui: &mut Ui,
    c: &ThemeColors,
    lang: Language,
    preset: &Preset,
    has_device: bool,
    busy: bool,
    action_select: &mut Option<Vec<String>>,
    action_debloat: &mut Option<(String, Vec<String>)>,
    action_delete: &mut Option<String>,
    action_export: &mut Option<Preset>,
    action_duplicate: &mut Option<Preset>,
) {
    let matched_names = app.cached_preset_matches(&preset.id);
    let match_count = matched_names.len();
    let matched_bytes: u64 = matched_names
        .iter()
        .filter_map(|name| app.packages.iter().find(|p| &p.package_name == name))
        .map(|p| p.apk_size_bytes)
        .sum();

    let used_warnings: Vec<String> = matched_names
        .iter()
        .filter_map(|name| app.packages.iter().find(|p| &p.package_name == name))
        .filter(|p| p.launch_count >= 5)
        .map(|p| format!("{} ({}x)", p.display_label(), p.launch_count))
        .collect();

    let (p_icon, p_accent, p_bg) = if preset.is_custom {
        (ToolIconKind::BackupZip, c.amber, c.amber_bg)
    } else if preset.include_auto_detected_games {
        (ToolIconKind::Gamepad, c.amber, c.amber_bg)
    } else {
        (ToolIconKind::ShieldCheck, c.accent, c.blue_bg)
    };

    let has_matches = has_device && match_count > 0;
    let frame_stroke = if has_matches {
        Stroke::new(1.2, p_accent.linear_multiply(0.65))
    } else {
        Stroke::new(1.0, c.border)
    };

    let card = Frame::new()
        .fill(c.bg_card)
        .stroke(frame_stroke)
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_height(174.0);

            ui.horizontal(|ui| {
                tool_icon(ui, p_icon, 38.0, p_accent, p_bg, has_matches);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&preset.name).size(14.5).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if has_device {
                                let (fg, bg) = if match_count == 0 {
                                    (c.green, c.green_bg)
                                } else {
                                    (c.amber, c.amber_bg)
                                };
                                let lbl = if match_count == 0 {
                                    tr(lang, "Bersih ✓", "Clean ✓").to_string()
                                } else if matched_bytes > 0 {
                                    format!("{match_count} • ~{}", format_bytes(matched_bytes))
                                } else {
                                    format!("{match_count} {}", tr(lang, "cocok", "matched"))
                                };
                                badge(ui, &lbl, fg, bg);
                            } else {
                                badge(
                                    ui,
                                    &format!(
                                        "{} {}",
                                        preset.packages.len(),
                                        tr(lang, "aturan", "rules")
                                    ),
                                    c.muted,
                                    c.bg_card_alt,
                                );
                            }
                        });
                    });
                    ui.label(RichText::new(&preset.subtitle).size(11.5).color(c.accent));
                });
            });

            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                if preset.is_custom {
                    badge(ui, "CUSTOM", c.accent, c.blue_bg);
                }
                if preset.include_auto_detected_games {
                    badge(ui, "+ Auto-Detect Game", c.amber, c.amber_bg);
                }
                for b in &preset.target_brands {
                    let lbl = if b == "all" {
                        "Multi-Brand"
                    } else {
                        b.as_str()
                    };
                    badge(ui, lbl, c.muted, c.bg_card_alt);
                }
            });

            ui.add_space(7.0);
            ui.label(
                RichText::new(&preset.description)
                    .size(12.0)
                    .color(c.text_secondary),
            );

            if !used_warnings.is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "Sering dibuka di HP ini", "Actively used on device"),
                        used_warnings.join(", ")
                    ))
                    .size(11.5)
                    .color(c.amber),
                );
            }

            if has_matches {
                ui.add_space(6.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!(
                        "{} {match_count} {}",
                        tr(lang, "Lihat", "Preview"),
                        tr(lang, "paket target", "target packages")
                    ))
                    .size(12.0)
                    .color(c.text_secondary),
                )
                .id_salt(format!("preset_prev_{}", preset.id))
                .show(ui, |ui| {
                    for name in &matched_names {
                        if let Some(entry) = app.packages.iter().find(|p| &p.package_name == name) {
                            subtle_card_frame(c).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    safety_badge(ui, c, entry.effective_safety(), lang);
                                    ui.label(
                                        RichText::new(entry.display_label()).strong().size(12.0),
                                    );
                                    ui.label(
                                        RichText::new(&entry.package_name)
                                            .monospace()
                                            .size(10.5)
                                            .color(c.muted),
                                    );
                                    if entry.apk_size_bytes > 0 {
                                        badge(
                                            ui,
                                            &format_bytes(entry.apk_size_bytes),
                                            c.text_secondary,
                                            c.bg_card,
                                        );
                                    }
                                    if entry.launch_count > 0 {
                                        badge(
                                            ui,
                                            &format!("{}x", entry.launch_count),
                                            c.amber,
                                            c.amber_bg,
                                        );
                                    }
                                });
                            });
                            ui.add_space(2.0);
                        }
                    }
                });
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let can_run = has_device && !busy && match_count > 0;
                let btn_lbl = if app.dry_run {
                    tr(lang, "Simulasi", "Simulate")
                } else {
                    "Quick Debloat"
                };
                let btn_col = if app.dry_run {
                    c.accent_btn
                } else {
                    c.danger_btn
                };
                if primary_button(ui, c, btn_lbl, can_run, btn_col).clicked() {
                    *action_debloat = Some((preset.name.clone(), matched_names.clone()));
                }
                if ui
                    .add_enabled(can_run, egui::Button::new(tr(lang, "Review", "Review")))
                    .clicked()
                {
                    *action_select = Some(matched_names.clone());
                }
                if ui
                    .button("Export JSON")
                    .on_hover_text(tr(
                        lang,
                        "Export preset ini menjadi file JSON agar bisa dibagikan.",
                        "Export this preset as a shareable JSON file.",
                    ))
                    .clicked()
                {
                    *action_export = Some(preset.clone());
                }
                if preset.is_custom && ui.button(tr(lang, "Hapus", "Delete")).clicked() {
                    *action_delete = Some(preset.id.clone());
                }
                if ui
                    .button(tr(lang, "Duplikat", "Duplicate"))
                    .on_hover_text(tr(
                        lang,
                        "Salin preset ini menjadi preset kustom yang bisa diedit dan dibagikan.",
                        "Copy this preset into an editable, shareable custom preset.",
                    ))
                    .clicked()
                {
                    *action_duplicate = Some(preset.clone());
                }
            });
        });

    if has_matches {
        let r = card.response.rect;
        let bar = egui::Rect::from_min_max(
            Pos2::new(r.left() + 18.0, r.top() + 1.0),
            Pos2::new(r.right() - 18.0, r.top() + 3.5),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(2), p_accent);
    }
}
