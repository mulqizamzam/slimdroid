use crate::app::{PackageFilter, PackageSort, PendingActionModal, Slimdroid};
use crate::i18n::tr;
use crate::models::{DebloatAction, PackageCategory, SafetyTier, format_bytes};
use crate::ui::{
    DeckCardSpec, ToolIconKind, badge, card_frame, deck_card, primary_button, safety_badge,
    tool_icon,
};
use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use egui_extras::{Column, TableBuilder};

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;
    // Deferred UI mutations (protection toggle / clear) are applied after the
    // table closure so the mutable borrow of `app` stays valid.
    let mut protect_toggle: Option<String> = None;
    let mut clear_protection_request = false;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Manajemen Paket & Manual Debloat",
                        "Package Manager & Manual Debloat",
                    ))
                    .size(19.0)
                    .strong(),
                );
                badge(
                    ui,
                    tr(lang, "BOOTLOOP GUARD AKTIF", "BOOTLOOP GUARD ON"),
                    c.green,
                    c.green_bg,
                );
            });
            ui.label(
                RichText::new(tr(
                    lang,
                    "Paket kritis penyebab bootloop otomatis dikunci. Klik kartu kategori di bawah untuk filter cepat atau sortir berdasarkan ukuran APK.",
                    "Bootloop-critical packages are locked automatically. Click a deck card below to filter or sort by APK size.",
                ))
                .size(12.0)
                .color(c.muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let can_export_pkgs = !app.packages.is_empty();
            if ui
                .add_enabled(
                    can_export_pkgs,
                    egui::Button::new(tr(lang, "Export CSV", "Export CSV")),
                )
                .on_hover_text(tr(
                    lang,
                    "Simpan daftar paket hasil scan ke file CSV di folder exports.",
                    "Save the scanned package list to a CSV file in the exports folder.",
                ))
                .clicked()
            {
                match crate::history::write_packages_csv_report(&app.packages) {
                    Ok(path) => {
                        app.log(format!("Package inventory CSV exported: {}", path.display()));
                        app.toast = Some((
                            format!(
                                "{}: {}",
                                tr(lang, "Inventaris paket diexport", "Package inventory exported"),
                                path.display()
                            ),
                            c.green,
                        ));
                        crate::adb::reveal_in_file_manager(&path, true);
                    }
                    Err(e) => app.toast = Some((e, c.red)),
                }
            }
            ui.checkbox(
                &mut app.hide_overlays_and_apex,
                tr(lang, "Sembunyikan Overlay/APEX", "Hide Overlay/APEX"),
            );
            egui::ComboBox::from_id_salt("pkg_sort_combo")
                .width(164.0)
                .selected_text(format!(
                    "{}: {}",
                    tr(lang, "Urut", "Sort"),
                    app.package_sort.label(lang)
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.package_sort,
                        PackageSort::Safety,
                        PackageSort::Safety.label(lang),
                    );
                    ui.selectable_value(
                        &mut app.package_sort,
                        PackageSort::Largest,
                        PackageSort::Largest.label(lang),
                    );
                    ui.selectable_value(
                        &mut app.package_sort,
                        PackageSort::NameAsc,
                        PackageSort::NameAsc.label(lang),
                    );
                    ui.selectable_value(
                        &mut app.package_sort,
                        PackageSort::MostUsed,
                        PackageSort::MostUsed.label(lang),
                    );
                    ui.selectable_value(
                        &mut app.package_sort,
                        PackageSort::LeastUsed,
                        PackageSort::LeastUsed.label(lang),
                    );
                });
        });
    });

    if app.active_device_info.is_none() {
        ui.add_space(10.0);
        card_frame(&c).show(ui, |ui| {
            ui.horizontal(|ui| {
                tool_icon(ui, ToolIconKind::Boxes, 40.0, c.muted, c.bg_card_alt, false);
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
                            "Sambungkan HP Android dan selesaikan Quick Debloat Wizard di atas untuk melihat daftar paket.",
                            "Connect an Android phone and finish the Quick Debloat Wizard above to inspect packages.",
                        ))
                        .size(12.0)
                        .color(c.text_secondary),
                    );
                });
            });
        });
        return;
    }

    ui.add_space(10.0);

    // Precompute live telemetry for the 4 Interactive Filter Deck Cards
    let mut active_n = 0usize;
    let mut sys_n = 0usize;
    let mut user_n = 0usize;
    let mut active_bytes = 0u64;
    let mut game_n = 0usize;
    let mut game_bytes = 0u64;
    let mut safe_n = 0usize;
    let mut safe_bytes = 0u64;
    let mut sel_bytes = 0u64;

    for p in &app.packages {
        if app.hide_overlays_and_apex && p.is_overlay_or_apex() {
            continue;
        }
        if app.selected_packages.contains(&p.package_name) {
            sel_bytes = sel_bytes.saturating_add(p.apk_size_bytes);
        }
        if !p.is_installed_u0 {
            continue;
        }
        active_n += 1;
        active_bytes = active_bytes.saturating_add(p.apk_size_bytes);
        if p.is_system {
            sys_n += 1;
        } else {
            user_n += 1;
        }
        if p.is_game_detected() {
            game_n += 1;
            game_bytes = game_bytes.saturating_add(p.apk_size_bytes);
        }
        if matches!(
            p.effective_safety(),
            SafetyTier::Safe | SafetyTier::Recommended
        ) {
            safe_n += 1;
            safe_bytes = safe_bytes.saturating_add(p.apk_size_bytes);
        }
    }
    let sel_n = app.selected_packages.len();

    // 4 Proportional Interactive Filter Deck Cards (consistent with Tools & Device Check!)
    ui.columns(4, |cols| {
        let s1 = DeckCardSpec {
            icon: ToolIconKind::Boxes,
            title: tr(lang, "Semua Paket", "All Packages"),
            subtitle: &format!("{sys_n} {} • {user_n} User", tr(lang, "Sistem", "System")),
            accent: c.accent,
            icon_bg: c.blue_bg,
            pill_text: format!("{active_n} AKTIF"),
            pill_fg: c.accent,
            pill_bg: c.blue_bg,
            metric_left: if active_bytes > 0 {
                format_bytes(active_bytes)
            } else {
                "User 0".into()
            },
            metric_right: tr(lang, "Tampilkan semua", "Show all").into(),
            progress: None,
            selected: app.package_filter == PackageFilter::All,
            clickable: true,
        };
        if deck_card(&mut cols[0], &c, "pkg_deck_all", &s1) {
            app.package_filter = PackageFilter::All;
        }

        let g_accent = if game_n > 0 { c.amber } else { c.green };
        let g_bg = if game_n > 0 { c.amber_bg } else { c.green_bg };
        let s2 = DeckCardSpec {
            icon: ToolIconKind::Gamepad,
            title: tr(lang, "Game & Auto", "Games & Auto"),
            subtitle: tr(
                lang,
                "Game bawaan & auto-install",
                "Preinstalled & auto games",
            ),
            accent: g_accent,
            icon_bg: g_bg,
            pill_text: format!("{game_n} GAME"),
            pill_fg: g_accent,
            pill_bg: g_bg,
            metric_left: if game_bytes > 0 {
                format!("~{}", format_bytes(game_bytes))
            } else {
                tr(lang, "Bersih", "Clean").into()
            },
            metric_right: tr(lang, "Filter game", "Filter games").into(),
            progress: Some(if active_n > 0 {
                (game_n as f32 / 12.0).clamp(0.0, 1.0)
            } else {
                0.0
            }),
            selected: app.package_filter == PackageFilter::GamesAndAuto,
            clickable: true,
        };
        if deck_card(&mut cols[1], &c, "pkg_deck_games", &s2) {
            app.package_filter = PackageFilter::GamesAndAuto;
        }

        let s3 = DeckCardSpec {
            icon: ToolIconKind::ShieldCheck,
            title: tr(lang, "Bloat Aman", "Safe Bloat"),
            subtitle: tr(
                lang,
                "Aman & Disarankan (0 risiko)",
                "Safe & Recommended tiers",
            ),
            accent: c.green,
            icon_bg: c.green_bg,
            pill_text: format!("{safe_n} AMAN"),
            pill_fg: c.green,
            pill_bg: c.green_bg,
            metric_left: if safe_bytes > 0 {
                format!("~{}", format_bytes(safe_bytes))
            } else {
                format!("{safe_n} paket")
            },
            metric_right: tr(lang, "Anti-bootloop", "Bootloop-safe").into(),
            progress: Some(if active_n > 0 {
                (safe_n as f32 / active_n as f32 * 4.0).clamp(0.0, 1.0)
            } else {
                0.0
            }),
            selected: app.package_filter == PackageFilter::SafeBloat,
            clickable: true,
        };
        if deck_card(&mut cols[2], &c, "pkg_deck_safe", &s3) {
            app.package_filter = PackageFilter::SafeBloat;
        }

        let sel_accent = if sel_n > 0 { c.red } else { c.muted };
        let sel_bg = if sel_n > 0 { c.red_bg } else { c.bg_card_alt };
        let s4 = DeckCardSpec {
            icon: ToolIconKind::Bolt,
            title: tr(lang, "Antrean Terpilih", "Selected Queue"),
            subtitle: if app.settings.auto_backup_apk {
                tr(lang, "Auto-Backup .apk aktif", "Auto .apk Backup ON")
            } else {
                tr(lang, "Siap debloat / preset", "Ready to debloat / save")
            },
            accent: sel_accent,
            icon_bg: sel_bg,
            pill_text: format!("{sel_n} DIPILIH"),
            pill_fg: sel_accent,
            pill_bg: sel_bg,
            metric_left: if sel_bytes > 0 {
                format!("~{}", format_bytes(sel_bytes))
            } else {
                tr(lang, "Belum ada pilihan", "None selected").into()
            },
            metric_right: tr(lang, "Review antrean", "Review queue").into(),
            progress: Some(if active_n > 0 && sel_n > 0 {
                (sel_n as f32 / 20.0).clamp(0.12, 1.0)
            } else {
                0.0
            }),
            selected: app.package_filter == PackageFilter::Selected,
            clickable: true,
        };
        if deck_card(&mut cols[3], &c, "pkg_deck_sel", &s4) {
            app.package_filter = PackageFilter::Selected;
        }
    });

    ui.add_space(8.0);

    // Search + Secondary Filter Chips
    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.search_query)
                        .desired_width(280.0)
                        .hint_text(tr(
                            lang,
                            "Cari paket (bisa beberapa kata), GetApps, Palm Store...",
                            "Search packages (multiple words allowed), GetApps, Palm Store...",
                        )),
                );
                if !app.search_query.is_empty() && ui.small_button("✕").clicked() {
                    app.search_query.clear();
                }

                ui.separator();
                ui.label(
                    RichText::new(tr(lang, "Filter Lanjutan:", "More Filters:"))
                        .size(11.5)
                        .color(c.muted),
                );
                ui.selectable_value(
                    &mut app.package_filter,
                    PackageFilter::Caution,
                    tr(lang, "Hati-hati", "Caution"),
                );
                ui.selectable_value(
                    &mut app.package_filter,
                    PackageFilter::System,
                    tr(lang, "Sistem", "System"),
                );
                ui.selectable_value(&mut app.package_filter, PackageFilter::ThirdParty, "User");
                ui.selectable_value(
                    &mut app.package_filter,
                    PackageFilter::DebloatedOrDisabled,
                    tr(lang, "Terdebloat / Disabled", "Removed / Disabled"),
                );
                ui.selectable_value(
                    &mut app.package_filter,
                    PackageFilter::Protected,
                    tr(lang, "Dilindungi", "Protected"),
                );
                let protected_count = app.settings.protected_packages.len();
                if protected_count > 0 {
                    ui.separator();
                    badge(
                        ui,
                        &format!(
                            "{} {}",
                            protected_count,
                            tr(lang, "dilindungi", "protected")
                        ),
                        c.blue,
                        c.blue_bg,
                    );
                    if ui
                        .small_button(tr(lang, "Hapus semua proteksi", "Clear protection"))
                        .clicked()
                    {
                        clear_protection_request = true;
                    }
                }
            });
        });

    if clear_protection_request {
        app.clear_protected_packages();
    }

    ui.add_space(6.0);

    let q = app.search_query.trim().to_lowercase();
    let mut visible_indices: Vec<usize> = app
        .packages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            if app.hide_overlays_and_apex && p.is_overlay_or_apex() {
                return false;
            }
            let matches_filter = match app.package_filter {
                PackageFilter::All => p.is_installed_u0,
                PackageFilter::GamesAndAuto => p.is_installed_u0 && p.is_game_detected(),
                PackageFilter::SafeBloat => {
                    p.is_installed_u0
                        && matches!(
                            p.effective_safety(),
                            SafetyTier::Safe | SafetyTier::Recommended
                        )
                }
                PackageFilter::Caution => {
                    p.is_installed_u0 && p.effective_safety() == SafetyTier::Caution
                }
                PackageFilter::System => p.is_installed_u0 && p.is_system,
                PackageFilter::ThirdParty => p.is_installed_u0 && !p.is_system,
                PackageFilter::DebloatedOrDisabled => !p.is_installed_u0 || p.is_disabled,
                PackageFilter::Selected => app.selected_packages.contains(&p.package_name),
                PackageFilter::Protected => app.settings.is_package_protected(&p.package_name),
            };
            if !matches_filter {
                return false;
            }
            p.matches_search(&q)
        })
        .map(|(idx, _)| idx)
        .collect();

    match app.package_sort {
        PackageSort::Safety => {}
        PackageSort::Largest => {
            visible_indices.sort_by(|&a, &b| {
                app.packages[b]
                    .apk_size_bytes
                    .cmp(&app.packages[a].apk_size_bytes)
                    .then_with(|| {
                        app.packages[a]
                            .package_name
                            .cmp(&app.packages[b].package_name)
                    })
            });
        }
        PackageSort::NameAsc => {
            visible_indices.sort_by(|&a, &b| {
                app.packages[a]
                    .display_label()
                    .to_lowercase()
                    .cmp(&app.packages[b].display_label().to_lowercase())
            });
        }
        PackageSort::MostUsed => {
            visible_indices.sort_by(|&a, &b| {
                app.packages[b]
                    .launch_count
                    .cmp(&app.packages[a].launch_count)
                    .then_with(|| {
                        app.packages[a]
                            .package_name
                            .cmp(&app.packages[b].package_name)
                    })
            });
        }
        PackageSort::LeastUsed => {
            visible_indices.sort_by(|&a, &b| {
                app.packages[a]
                    .launch_count
                    .cmp(&app.packages[b].launch_count)
                    .then_with(|| {
                        app.packages[a]
                            .package_name
                            .cmp(&app.packages[b].package_name)
                    })
            });
        }
    }

    // Packages the user can safely bulk-select from the current view: visible,
    // installed, not bootloop-locked and not user-protected. Used by the header
    // select-all checkbox so it never selects a blocked or protected package.
    let selectable_visible: Vec<String> = visible_indices
        .iter()
        .map(|&i| &app.packages[i])
        .filter(|p| {
            p.is_installed_u0
                && !p.effective_safety().is_blocked()
                && !app.settings.is_package_protected(&p.package_name)
        })
        .map(|p| p.package_name.clone())
        .collect();
    let all_visible_selected = !selectable_visible.is_empty()
        && selectable_visible
            .iter()
            .all(|n| app.selected_packages.contains(n));

    let bottom_bar_h = if app.show_save_preset_bar { 96.0 } else { 54.0 };
    let table_h = (ui.available_height() - bottom_bar_h).max(160.0);

    Frame::new()
        .fill(c.bg_card_alt)
        .stroke(Stroke::new(1.0, c.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .min_scrolled_height(table_h)
                .max_scroll_height(table_h)
                .column(Column::exact(36.0))
                .column(Column::remainder().at_least(235.0))
                .column(Column::initial(114.0).at_least(92.0))
                .column(Column::initial(118.0).at_least(96.0))
                .column(Column::initial(82.0).at_least(68.0))
                .column(Column::initial(140.0).at_least(114.0))
                .column(Column::initial(88.0).at_least(74.0))
                .header(26.0, |mut header| {
                    header.col(|ui| {
                        let mut all = all_visible_selected;
                        let tip = tr(
                            lang,
                            "Pilih / batal pilih semua paket aman yang terlihat.",
                            "Select / deselect every safe visible package.",
                        );
                        if ui
                            .add_enabled(
                                !selectable_visible.is_empty(),
                                egui::Checkbox::without_text(&mut all),
                            )
                            .on_hover_text(tip)
                            .changed()
                        {
                            for name in &selectable_visible {
                                if all {
                                    app.selected_packages.insert(name.clone());
                                } else {
                                    app.selected_packages.remove(name);
                                }
                            }
                        }
                    });
                    header.col(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} ({})",
                                tr(lang, "Aplikasi & Paket", "App & Package"),
                                visible_indices.len()
                            ))
                            .size(11.5)
                            .strong()
                            .color(c.text_secondary),
                        );
                    });
                    header.col(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Keamanan", "Safety"))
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
                    header.col(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Sumber & Usage", "Source & Usage"))
                                .size(11.5)
                                .strong()
                                .color(c.text_secondary),
                        );
                    });
                    header.col(|ui| {
                        ui.label(
                            RichText::new("Status")
                                .size(11.5)
                                .strong()
                                .color(c.text_secondary),
                        );
                    });
                })
                .body(|body| {
                    body.rows(44.0, visible_indices.len(), |mut row| {
                        let pkg = &app.packages[visible_indices[row.index()]];
                        let pkg_name = pkg.package_name.clone();
                        let safety = pkg.effective_safety();
                        let is_blocked = safety.is_blocked();
                        let is_protected = app.settings.is_package_protected(&pkg_name);

                        row.col(|ui| {
                            if is_blocked {
                                ui.label(RichText::new("LOCK").size(9.5).strong().color(c.red))
                                    .on_hover_text(pkg.description());
                            } else if is_protected {
                                ui.label(RichText::new("PROT").size(9.5).strong().color(c.blue))
                                    .on_hover_text(tr(
                                        lang,
                                        "Dilindungi dari debloat massal",
                                        "Protected from bulk debloat",
                                    ));
                            } else {
                                let mut checked = app.selected_packages.contains(&pkg_name);
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        app.selected_packages.insert(pkg_name.clone());
                                    } else {
                                        app.selected_packages.remove(&pkg_name);
                                    }
                                }
                            }
                        });

                        row.col(|ui| {
                            let tip = format!("{}\nPath: {}", pkg.description(), pkg.apk_path);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(pkg.display_label()).strong().size(12.5),
                                    )
                                    .on_hover_text(&tip);
                                    if pkg.known_meta.as_ref().map(|m| m.from_uad).unwrap_or(false)
                                    {
                                        ui.label(
                                            RichText::new("UAD").size(9.5).strong().color(c.blue),
                                        );
                                    }
                                    let protect_lbl = if is_protected {
                                        tr(lang, "Buka Proteksi", "Unprotect")
                                    } else {
                                        tr(lang, "Lindungi", "Protect")
                                    };
                                    if ui
                                        .small_button(protect_lbl)
                                        .on_hover_text(tr(
                                            lang,
                                            "Kecualikan paket ini dari preset dan debloat massal.",
                                            "Exclude this package from presets and bulk debloat.",
                                        ))
                                        .clicked()
                                    {
                                        protect_toggle = Some(pkg_name.clone());
                                    }
                                });
                                ui.label(
                                    RichText::new(&pkg.package_name)
                                        .monospace()
                                        .size(11.0)
                                        .color(c.muted),
                                )
                                .on_hover_text(&tip);
                            });
                        });

                        row.col(|ui| {
                            safety_badge(ui, &c, safety, lang);
                        });

                        row.col(|ui| {
                            let cat = pkg.effective_category();
                            let color = match cat {
                                PackageCategory::Game => c.amber,
                                PackageCategory::AdsAndTelemetry
                                | PackageCategory::StoreAndAutoInstall => c.red,
                                _ => c.text_secondary,
                            };
                            ui.label(RichText::new(cat.label(lang)).size(11.5).color(color));
                        });

                        row.col(|ui| {
                            let sz = pkg.apk_size_bytes;
                            let sz_col = if sz >= 200 * 1024 * 1024 {
                                c.red
                            } else if sz >= 60 * 1024 * 1024 {
                                c.amber
                            } else if sz > 0 {
                                c.text_secondary
                            } else {
                                c.muted
                            };
                            ui.label(RichText::new(format_bytes(sz)).size(11.5).color(sz_col));
                        });

                        row.col(|ui| {
                            ui.vertical(|ui| {
                                let (inst_lbl, inst_col) = match pkg.installer.as_deref() {
                                    Some("com.xiaomi.mipicks") => ("GetApps (mipicks)", c.amber),
                                    Some("com.transsion.sk") => ("Palm Store", c.amber),
                                    Some("com.android.vending") => ("Play Store", c.muted),
                                    Some("com.google.android.packageinstaller") => {
                                        ("Sideload APK", c.blue)
                                    }
                                    Some(other) => (other, c.amber),
                                    None if pkg.is_system => ("System ROM", c.muted),
                                    None => ("Preinstall / Shell", c.muted),
                                };
                                ui.label(RichText::new(inst_lbl).size(11.0).color(inst_col));

                                let (u_lbl, u_col) = if pkg.launch_count >= 10 {
                                    (
                                        format!(
                                            "{}x {}",
                                            pkg.launch_count,
                                            tr(lang, "dipakai (aktif)", "launches (active)")
                                        ),
                                        c.green,
                                    )
                                } else if pkg.launch_count > 0 {
                                    (
                                        format!(
                                            "{}x {}",
                                            pkg.launch_count,
                                            tr(lang, "dipakai", "launches")
                                        ),
                                        c.blue,
                                    )
                                } else {
                                    (tr(lang, "0x dipakai", "0 launches").to_string(), c.muted)
                                };
                                ui.label(RichText::new(u_lbl).size(10.5).color(u_col));
                            });
                        });

                        row.col(|ui| {
                            let status = pkg.status_badge(lang);
                            let (fg, bg) = if !pkg.is_installed_u0 {
                                (c.red, c.red_bg)
                            } else if pkg.is_disabled {
                                (c.amber, c.amber_bg)
                            } else {
                                (c.green, c.green_bg)
                            };
                            badge(ui, status, fg, bg);
                        });
                    });
                });
        });

    ui.add_space(6.0);

    Frame::new()
        .fill(c.bg_card)
        .stroke(Stroke::new(
            1.0,
            if app.selected_packages.is_empty() {
                c.border
            } else {
                c.border_strong
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let busy = app.is_busy();
            let selected_vec: Vec<String> = app.selected_packages.iter().cloned().collect();
            let sel_count = selected_vec.len();
            let has_sel = sel_count > 0 && !busy;

            ui.horizontal(|ui| {
                if ui
                    .button(tr(lang, "Pilih Bloat Aman", "Select Safe Bloat"))
                    .clicked()
                {
                    for p in &app.packages {
                        if p.is_bulk_selectable(&app.settings.protected_packages)
                            && (matches!(
                                p.effective_safety(),
                                SafetyTier::Safe | SafetyTier::Recommended
                            ) || p.is_game_detected())
                        {
                            app.selected_packages.insert(p.package_name.clone());
                        }
                    }
                }
                if ui
                    .add_enabled(sel_count > 0, egui::Button::new("Reset"))
                    .clicked()
                {
                    app.selected_packages.clear();
                    app.show_save_preset_bar = false;
                }
                if ui
                    .add_enabled(sel_count > 0, egui::Button::new("+ Preset"))
                    .clicked()
                {
                    app.show_save_preset_bar = !app.show_save_preset_bar;
                }

                ui.separator();
                ui.checkbox(&mut app.dry_run, "Dry Run");
                if ui
                    .checkbox(&mut app.settings.auto_backup_apk, "APK Backup")
                    .on_hover_text(tr(
                        lang,
                        "Auto-backup file .apk sebelum uninstall aplikasi pihak ketiga.",
                        "Auto-backup .apk files before uninstalling 3rd-party apps.",
                    ))
                    .changed()
                {
                    app.persist_settings();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let size_tag = if sel_bytes > 0 {
                        format!(" • ~{}", format_bytes(sel_bytes))
                    } else {
                        String::new()
                    };
                    let main_lbl = if app.dry_run {
                        format!(
                            "{} ({sel_count}{size_tag})",
                            tr(lang, "Simulasi", "Simulate")
                        )
                    } else {
                        format!(
                            "{} ({sel_count}{size_tag})",
                            tr(lang, "Debloat Terpilih", "Debloat Selected")
                        )
                    };
                    let main_col = if app.dry_run {
                        c.accent_btn
                    } else {
                        c.danger_btn
                    };
                    if primary_button(ui, &c, &main_lbl, has_sel, main_col).clicked() {
                        app.pending_modal = Some(PendingActionModal {
                            title: tr(
                                lang,
                                "Konfirmasi Debloat (Uninstall --user 0)",
                                "Confirm Debloat (Uninstall --user 0)",
                            )
                            .into(),
                            preset_name: None,
                            action: DebloatAction::UninstallUser0,
                            packages: selected_vec.clone(),
                        });
                    }

                    if ui
                        .add_enabled(has_sel, egui::Button::new(format!("Disable ({sel_count})")))
                        .clicked()
                    {
                        app.pending_modal = Some(PendingActionModal {
                            title: tr(lang, "Konfirmasi Disable Paket", "Confirm Disable Packages")
                                .into(),
                            preset_name: None,
                            action: DebloatAction::Disable,
                            packages: selected_vec.clone(),
                        });
                    }

                    if ui
                        .add_enabled(
                            has_sel,
                            egui::Button::new(
                                RichText::new(format!("Restore ({sel_count})")).color(if has_sel {
                                    c.green
                                } else {
                                    c.muted
                                }),
                            ),
                        )
                        .clicked()
                    {
                        app.pending_modal = Some(PendingActionModal {
                            title: tr(
                                lang,
                                "Konfirmasi Restore Paket Sistem",
                                "Confirm Restore System Packages",
                            )
                            .into(),
                            preset_name: None,
                            action: DebloatAction::RestoreExisting,
                            packages: selected_vec,
                        });
                    }
                });
            });

            if app.show_save_preset_bar {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "Nama Preset Kustom:", "Custom Preset Name:"))
                            .size(12.0)
                            .color(c.text_secondary),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_preset_name)
                            .desired_width(240.0)
                            .hint_text("e.g. Xiaomi Clean Work"),
                    );
                    let can_save =
                        !app.selected_packages.is_empty() && !app.new_preset_name.trim().is_empty();
                    if primary_button(
                        ui,
                        &c,
                        tr(lang, "Simpan Preset", "Save Preset"),
                        can_save,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.create_custom_preset_from_selection();
                        app.show_save_preset_bar = false;
                    }
                    if ui.button(tr(lang, "Batal", "Cancel")).clicked() {
                        app.show_save_preset_bar = false;
                    }
                });
            }
        });

    if let Some(pkg) = protect_toggle {
        app.toggle_protected_package(&pkg);
    }
}
