use crate::adb::reveal_in_file_manager;
use crate::app::{ActiveTab, PackageFilter, Slimdroid, ToolsSubTab};
use crate::i18n::{Language, tr};
use crate::models::{CheckLevel, SafetyTier, format_bytes};
use crate::ui::{
    DeckCardSpec, ThemeColors, ToolIconKind, badge, card_frame, check_colors, compat_colors,
    deck_card, primary_button, subtle_card_frame, tool_icon,
};
use egui::{CornerRadius, Frame, Margin, Pos2, ProgressBar, RichText, ScrollArea, Stroke, Ui};

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;

    ScrollArea::vertical()
        .id_salt("device_check_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Section header
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Diagnostik & Kesiapan Perangkat",
                                "Device Diagnostics & Debloat Readiness",
                            ))
                            .size(19.0)
                            .strong(),
                        );
                        if let Some(info) = &app.active_device_info {
                            let (fg, bg, _) = compat_colors(&c, info.compatibility);
                            badge(ui, info.os_flavor.label(), fg, bg);
                        }
                    });
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Memeriksa koneksi USB/Wi-Fi, otorisasi ADB, kompatibilitas ROM, proteksi bootloop, dan kesehatan storage.",
                            "Verifies USB/Wi-Fi connection, ADB authorization, ROM compatibility, bootloop locks, and storage health.",
                        ))
                        .size(12.0)
                        .color(c.muted),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let busy = app.is_busy();
                    if primary_button(
                        ui,
                        &c,
                        if busy {
                            tr(lang, "Memindai...", "Scanning...")
                        } else {
                            tr(lang, "Scan Ulang HP", "Rescan Device")
                        },
                        !busy,
                        c.accent_btn,
                    )
                    .clicked()
                    {
                        app.trigger_full_refresh();
                    }
                    if ui.button("Wi-Fi ADB").clicked() {
                        app.show_wireless_modal = true;
                    }
                    if ui
                        .button(tr(lang, "Panduan USB", "USB Guide"))
                        .clicked()
                    {
                        app.show_usb_guide_modal = true;
                    }
                });
            });

            ui.add_space(12.0);

            if let Some(info) = app.active_device_info.clone() {
                let active_pkg_count = app.packages.iter().filter(|p| p.is_installed_u0).count();
                let game_pkgs: Vec<_> = app
                    .packages
                    .iter()
                    .filter(|p| p.is_installed_u0 && p.is_game_detected())
                    .collect();
                let game_count = game_pkgs.len();
                let game_bytes: u64 = game_pkgs.iter().map(|p| p.apk_size_bytes).sum();

                let safe_bloat_pkgs: Vec<_> = app
                    .packages
                    .iter()
                    .filter(|p| {
                        p.is_installed_u0
                            && matches!(
                                p.effective_safety(),
                                SafetyTier::Safe | SafetyTier::Recommended
                            )
                    })
                    .collect();
                let safe_bloat_count = safe_bloat_pkgs.len();
                let safe_bloat_bytes: u64 = safe_bloat_pkgs.iter().map(|p| p.apk_size_bytes).sum();

                let pass_n = info
                    .checks
                    .iter()
                    .filter(|it| it.level == CheckLevel::Pass)
                    .count();
                let total_checks = info.checks.len().max(1);

                let (compat_fg, compat_bg, _) = compat_colors(&c, info.compatibility);
                let compat_short = match info.compatibility {
                    crate::models::CompatibilityStatus::Supported => "SUPPORTED",
                    crate::models::CompatibilityStatus::Partial => "PARTIAL",
                    crate::models::CompatibilityStatus::Unsupported => "NOT READY",
                };

                let (disk_pill, disk_fg, disk_bg, disk_sub, disk_left, disk_prog) =
                    if let Some(st) = &info.storage {
                        let (fg, bg) = if st.use_percent >= 88 {
                            (c.red, c.red_bg)
                        } else if st.use_percent >= 72 {
                            (c.amber, c.amber_bg)
                        } else {
                            (c.blue, c.blue_bg)
                        };
                        (
                            format!("{}% DISK", st.use_percent),
                            fg,
                            bg,
                            format!("{} {} / {}", tr(lang, "Sisa", "Free"), st.available, st.size),
                            format!("{} {}", st.used, tr(lang, "terpakai", "used")),
                            Some((st.use_percent as f32 / 100.0).clamp(0.0, 1.0)),
                        )
                    } else {
                        (
                            "—".into(),
                            c.muted,
                            c.bg_card_alt,
                            tr(lang, "Storage internal /data", "Internal storage /data").into(),
                            tr(lang, "Tidak terbaca", "Unavailable").into(),
                            None,
                        )
                    };

                // 4 Proportional Interactive Studio Deck Cards (consistent with Tools!)
                let mut jump_action: Option<(ActiveTab, Option<PackageFilter>, Option<ToolsSubTab>)> =
                    None;

                ui.columns(4, |cols| {
                    let s1 = DeckCardSpec {
                        icon: ToolIconKind::ShieldCheck,
                        title: tr(lang, "Support Debloat", "Debloat Support"),
                        subtitle: &format!("Android {} • API {}", info.android_version, info.sdk_int),
                        accent: compat_fg,
                        icon_bg: compat_bg,
                        pill_text: compat_short.into(),
                        pill_fg: compat_fg,
                        pill_bg: compat_bg,
                        metric_left: format!("{pass_n}/{total_checks} PASS"),
                        metric_right: if info.can_restore_existing {
                            "1-Click Restore".into()
                        } else {
                            "Non-Root".into()
                        },
                        progress: Some(pass_n as f32 / total_checks as f32),
                        selected: true,
                        clickable: false,
                    };
                    deck_card(&mut cols[0], &c, "dev_deck_compat", &s1);

                    let game_accent = if game_count > 0 { c.amber } else { c.green };
                    let game_bg = if game_count > 0 { c.amber_bg } else { c.green_bg };
                    let s2 = DeckCardSpec {
                        icon: ToolIconKind::Gamepad,
                        title: tr(lang, "Game & Auto-Install", "Games & Auto"),
                        subtitle: if game_count > 0 {
                            tr(lang, "Klik untuk review & hapus", "Click to review & clean")
                        } else {
                            tr(lang, "Bebas game bloatware", "No game bloatware found")
                        },
                        accent: game_accent,
                        icon_bg: game_bg,
                        pill_text: format!("{game_count} GAME"),
                        pill_fg: game_accent,
                        pill_bg: game_bg,
                        metric_left: if game_bytes > 0 {
                            format!("~{}", format_bytes(game_bytes))
                        } else {
                            tr(lang, "Bersih", "Clean").into()
                        },
                        metric_right: tr(lang, "Lihat →", "Inspect →").into(),
                        progress: Some(if active_pkg_count > 0 {
                            ((game_count as f32 / 12.0).min(1.0)).max(if game_count > 0 { 0.12 } else { 0.0 })
                        } else {
                            0.0
                        }),
                        selected: false,
                        clickable: true,
                    };
                    if deck_card(&mut cols[1], &c, "dev_deck_games", &s2) {
                        jump_action = Some((
                            ActiveTab::Packages,
                            Some(PackageFilter::GamesAndAuto),
                            None,
                        ));
                    }

                    let s3 = DeckCardSpec {
                        icon: ToolIconKind::Bolt,
                        title: tr(lang, "Bloat Aman", "Safe Bloat"),
                        subtitle: &format!(
                            "{} {active_pkg_count} {}",
                            tr(lang, "Dari", "Out of"),
                            tr(lang, "paket aktif", "active pkgs")
                        ),
                        accent: c.accent,
                        icon_bg: c.blue_bg,
                        pill_text: format!("{safe_bloat_count} AMAN"),
                        pill_fg: c.accent,
                        pill_bg: c.blue_bg,
                        metric_left: if safe_bloat_bytes > 0 {
                            format!("~{}", format_bytes(safe_bloat_bytes))
                        } else {
                            format!("{safe_bloat_count} paket")
                        },
                        metric_right: tr(lang, "Buka Paket →", "Open →").into(),
                        progress: Some(if active_pkg_count > 0 {
                            (safe_bloat_count as f32 / active_pkg_count as f32 * 4.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        }),
                        selected: false,
                        clickable: true,
                    };
                    if deck_card(&mut cols[2], &c, "dev_deck_bloat", &s3) {
                        jump_action = Some((
                            ActiveTab::Packages,
                            Some(PackageFilter::SafeBloat),
                            None,
                        ));
                    }

                    let s4 = DeckCardSpec {
                        icon: ToolIconKind::HardDrive,
                        title: tr(lang, "Storage Internal", "Internal Storage"),
                        subtitle: &disk_sub,
                        accent: disk_fg,
                        icon_bg: disk_bg,
                        pill_text: disk_pill,
                        pill_fg: disk_fg,
                        pill_bg: disk_bg,
                        metric_left: disk_left,
                        metric_right: tr(lang, "Bersihkan →", "Clean →").into(),
                        progress: disk_prog,
                        selected: false,
                        clickable: true,
                    };
                    if deck_card(&mut cols[3], &c, "dev_deck_storage", &s4) {
                        jump_action = Some((ActiveTab::Tools, None, Some(ToolsSubTab::Cache)));
                    }
                });

                if let Some((tab, pkg_f, tool_sub)) = jump_action {
                    if let Some(f) = pkg_f {
                        app.package_filter = f;
                    }
                    if let Some(sub) = tool_sub {
                        app.tools_subtab = sub;
                    }
                    app.active_tab = tab;
                }

                ui.add_space(12.0);

                ui.columns(2, |cols| {
                    cols[0].vertical(|ui| {
                        card_frame(&c).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                tool_icon(
                                    ui,
                                    ToolIconKind::Smartphone,
                                    36.0,
                                    c.accent,
                                    c.blue_bg,
                                    true,
                                );
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Profil Perangkat & ROM",
                                            "Device & ROM Profile",
                                        ))
                                        .size(14.5)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({})",
                                            info.friendly_title(),
                                            info.device_codename
                                        ))
                                        .size(11.5)
                                        .color(c.muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        badge(
                                            ui,
                                            if info.serial.contains(':') {
                                                "WI-FI ADB"
                                            } else {
                                                "USB ADB"
                                            },
                                            c.green,
                                            c.green_bg,
                                        );
                                    },
                                );
                            });
                            ui.add_space(10.0);
                            egui::Grid::new("dev_spec_grid_v2")
                                .num_columns(2)
                                .spacing([16.0, 7.0])
                                .show(ui, |ui| {
                                    spec_row(
                                        ui,
                                        &c,
                                        tr(lang, "Perangkat", "Device"),
                                        &info.friendly_title(),
                                    );
                                    spec_row(
                                        ui,
                                        &c,
                                        "Codename / ROM",
                                        &format!("{} ({})", info.device_codename, info.product_name),
                                    );
                                    spec_row(ui, &c, "Build OS", &info.os_display);
                                    spec_row(ui, &c, "Serial ADB", &info.serial);
                                    spec_row(
                                        ui,
                                        &c,
                                        "1-Click Restore",
                                        if info.can_restore_existing {
                                            tr(
                                                lang,
                                                "Didukung penuh (install-existing)",
                                                "Fully supported (install-existing)",
                                            )
                                        } else {
                                            tr(lang, "Terbatas (API < 28)", "Limited (API < 28)")
                                        },
                                    );
                                    spec_row(ui, &c, "Verified Boot", &info.bootloader_state);
                                });

                            if let Some(st) = &info.storage {
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Kapasitas Penyimpanan",
                                            "Internal Storage",
                                        ))
                                        .size(12.0)
                                        .strong()
                                        .color(c.muted),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} / {} ({} {})",
                                                    st.used,
                                                    st.size,
                                                    st.available,
                                                    tr(lang, "tersedia", "free")
                                                ))
                                                .size(11.5)
                                                .color(c.text_secondary),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                let frac = (st.use_percent as f32 / 100.0).clamp(0.0, 1.0);
                                ui.add(
                                    ProgressBar::new(frac)
                                        .desired_height(8.0)
                                        .corner_radius(CornerRadius::same(4))
                                        .fill(disk_fg),
                                );
                            }

                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(tr(lang, "Profil User Android", "Android User Profiles"))
                                    .size(12.0)
                                    .strong()
                                    .color(c.muted),
                            );
                            ui.add_space(5.0);
                            ui.horizontal_wrapped(|ui| {
                                for u in &info.users {
                                    let lbl = format!(
                                        "User {} • {}{}",
                                        u.id,
                                        u.name,
                                        if u.running { " (running)" } else { "" }
                                    );
                                    badge(ui, &lbl, c.blue, c.blue_bg);
                                }
                                if info.users.is_empty() {
                                    badge(ui, "User 0 • Default", c.blue, c.blue_bg);
                                }
                            });

                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if primary_button(
                                    ui,
                                    &c,
                                    tr(lang, "Buka Quick Presets →", "Open Quick Presets →"),
                                    true,
                                    c.accent_btn,
                                )
                                .clicked()
                                {
                                    app.active_tab = ActiveTab::Presets;
                                }
                                if ui
                                    .button(tr(lang, "Jelajahi Paket →", "Browse Packages →"))
                                    .clicked()
                                {
                                    app.active_tab = ActiveTab::Packages;
                                }
                                if ui
                                    .button(tr(lang, "Buka Tools →", "Open Tools →"))
                                    .clicked()
                                {
                                    app.active_tab = ActiveTab::Tools;
                                }
                            });
                        });

                        ui.add_space(10.0);
                        render_tools_and_settings_card(app, ui, &c, lang);
                    });

                    cols[1].vertical(|ui| {
                        card_frame(&c).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                tool_icon(
                                    ui,
                                    ToolIconKind::ShieldCheck,
                                    36.0,
                                    compat_fg,
                                    compat_bg,
                                    true,
                                );
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Checklist Kompatibilitas Debloat",
                                            "Debloat Compatibility Checklist",
                                        ))
                                        .size(14.5)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new(tr(
                                            lang,
                                            "Verifikasi aman non-root & proteksi anti-bootloop ROM",
                                            "Non-root safety verification & ROM bootloop guard",
                                        ))
                                        .size(11.5)
                                        .color(c.muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        badge(
                                            ui,
                                            &format!("{pass_n}/{total_checks} PASS"),
                                            c.green,
                                            c.green_bg,
                                        );
                                        if ui
                                            .button(tr(lang, "Export (.md)", "Export (.md)"))
                                            .on_hover_text(tr(
                                                lang,
                                                "Simpan hasil checklist ini ke file Markdown di folder exports.",
                                                "Save this checklist result to a Markdown file in exports.",
                                            ))
                                            .clicked()
                                            && let Some(info) = app.active_device_info.clone()
                                        {
                                            match crate::history::write_device_checks_report(&info) {
                                                Ok(path) => {
                                                    app.log(format!(
                                                        "Device check report exported: {}",
                                                        path.display()
                                                    ));
                                                    app.toast = Some((
                                                        format!(
                                                            "{}: {}",
                                                            tr(lang, "Cek device diexport", "Device check exported"),
                                                            path.file_name()
                                                                .and_then(|s| s.to_str())
                                                                .unwrap_or("check.md")
                                                        ),
                                                        c.green,
                                                    ));
                                                    reveal_in_file_manager(&path, true);
                                                }
                                                Err(e) => app.toast = Some((e, c.red)),
                                            }
                                        }
                                    },
                                );
                            });
                            ui.add_space(10.0);

                            for item in &info.checks {
                                let (lbl, fg, bg) = check_colors(&c, item.level);
                                let row = subtle_card_frame(&c).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add_space(4.0);
                                        badge(ui, lbl, fg, bg);
                                        ui.label(RichText::new(&item.title).strong().size(13.0));
                                    });
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(&item.detail)
                                                .size(12.0)
                                                .color(c.text_secondary),
                                        );
                                    });
                                    if let Some(hint) = &item.fix_hint {
                                        ui.add_space(3.0);
                                        ui.horizontal(|ui| {
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}: {hint}",
                                                    tr(lang, "Saran", "Tip")
                                                ))
                                                .size(11.5)
                                                .color(c.amber),
                                            );
                                        });
                                    }
                                });
                                // Sleek left status accent bar on each check card
                                let r = row.response.rect;
                                let bar = egui::Rect::from_min_max(
                                    Pos2::new(r.left() + 1.0, r.top() + 8.0),
                                    Pos2::new(r.left() + 4.0, r.bottom() - 8.0),
                                );
                                ui.painter()
                                    .rect_filled(bar, CornerRadius::same(2), fg);
                                ui.add_space(6.0);
                            }
                        });
                    });
                });
            } else {
                // Sleek onboarding 4-card visual guide when no phone is connected
                card_frame(&c).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        tool_icon(ui, ToolIconKind::Smartphone, 42.0, c.accent, c.blue_bg, true);
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Panduan Koneksi HP Android ke Slimdroid",
                                    "Connect Your Android Phone to Slimdroid",
                                ))
                                .size(16.0)
                                .strong(),
                            );
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Ikuti 4 langkah singkat berikut hingga Quick Debloat Wizard di atas otomatis berubah hijau.",
                                    "Follow these 4 quick steps until the Quick Debloat Wizard above automatically turns green.",
                                ))
                                .size(12.0)
                                .color(c.text_secondary),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(
                                ui,
                                &c,
                                tr(lang, "Panduan USB per Brand", "USB Guide by Brand"),
                                true,
                                c.accent_btn,
                            )
                            .clicked()
                            {
                                app.show_usb_guide_modal = true;
                            }
                        });
                    });

                    ui.add_space(12.0);

                    ui.columns(2, |cols| {
                        onboarding_step(
                            &mut cols[0],
                            &c,
                            ToolIconKind::Smartphone,
                            c.accent,
                            c.blue_bg,
                            tr(lang, "1. Aktifkan Opsi Pengembang", "1. Enable Developer Options"),
                            tr(
                                lang,
                                "Pengaturan -> Tentang Ponsel -> ketuk Build Number / Versi OS 7x.",
                                "Settings -> About Phone -> tap Build Number / OS Version 7 times.",
                            ),
                        );
                        cols[0].add_space(8.0);
                        onboarding_step(
                            &mut cols[0],
                            &c,
                            ToolIconKind::Bolt,
                            c.amber,
                            c.amber_bg,
                            tr(lang, "2. Nyalakan USB Debugging", "2. Turn On USB Debugging"),
                            tr(
                                lang,
                                "Opsi Pengembang -> aktifkan USB Debugging (Xiaomi: aktifkan juga Security Settings).",
                                "Developer Options -> enable USB Debugging (Xiaomi: also enable Security Settings).",
                            ),
                        );

                        onboarding_step(
                            &mut cols[1],
                            &c,
                            ToolIconKind::HardDrive,
                            c.blue,
                            c.blue_bg,
                            tr(lang, "3. Colok USB atau Pakai Wi-Fi ADB", "3. Plug USB or Use Wi-Fi ADB"),
                            tr(
                                lang,
                                "Gunakan kabel data USB (Transfer File / MTP) atau klik tombol 'Wi-Fi ADB' di atas.",
                                "Use a USB data cable (File Transfer / MTP) or click the 'Wi-Fi ADB' button above.",
                            ),
                        );
                        cols[1].add_space(8.0);
                        onboarding_step(
                            &mut cols[1],
                            &c,
                            ToolIconKind::ShieldCheck,
                            c.green,
                            c.green_bg,
                            tr(lang, "4. Setujui Pop-up RSA di HP", "4. Approve RSA Prompt on Phone"),
                            tr(
                                lang,
                                "Centang 'Always allow' lalu tekan Allow. Slimdroid mendeteksi otomatis.",
                                "Check 'Always allow' and tap Allow. Slimdroid auto-detects immediately.",
                            ),
                        );
                    });
                });

                ui.add_space(10.0);
                render_tools_and_settings_card(app, ui, &c, lang);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn onboarding_step(
    ui: &mut Ui,
    c: &ThemeColors,
    icon: ToolIconKind,
    fg: egui::Color32,
    bg: egui::Color32,
    title: &str,
    body: &str,
) {
    subtle_card_frame(c).show(ui, |ui| {
        ui.set_min_height(66.0);
        ui.horizontal(|ui| {
            tool_icon(ui, icon, 34.0, fg, bg, false);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong().color(fg));
                ui.add_space(2.0);
                ui.label(RichText::new(body).size(12.0).color(c.text_secondary));
            });
        });
    });
}

fn render_tools_and_settings_card(
    app: &mut Slimdroid,
    ui: &mut Ui,
    c: &ThemeColors,
    lang: Language,
) {
    let busy = app.is_busy();
    card_frame(c).show(ui, |ui| {
        ui.horizontal(|ui| {
            tool_icon(ui, ToolIconKind::BackupZip, 34.0, c.blue, c.blue_bg, false);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Pengaturan, ADB & Database Komunitas (UAD-ng)",
                        "Settings, ADB & Community Database (UAD-ng)",
                    ))
                    .size(14.0)
                    .strong(),
                );
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Hotplug watcher, auto-backup .apk, binary ADB, dan sinkronisasi database UAD-ng.",
                        "Hotplug watcher, .apk auto-backup, ADB path, and UAD-ng community database sync.",
                    ))
                    .size(11.0)
                    .color(c.muted),
                );
            });
        });
        ui.add_space(10.0);

        let mut prefs_changed = false;
        ui.horizontal_wrapped(|ui| {
            prefs_changed |= ui
                .checkbox(
                    &mut app.settings.auto_watch_usb,
                    tr(lang, "Auto-Detect USB Hotplug", "Auto-Detect USB Hotplug"),
                )
                .changed();
            prefs_changed |= ui
                .checkbox(
                    &mut app.settings.auto_backup_apk,
                    tr(
                        lang,
                        "Auto-Backup .apk (3rd-Party)",
                        "Auto-Backup .apk (3rd-Party)",
                    ),
                )
                .on_hover_text(tr(
                    lang,
                    "Menarik file .apk dari HP sebelum uninstall aplikasi non-sistem agar bisa di-restore 1-klik.",
                    "Pulls .apk backup before uninstalling 3rd-party apps so they can be 1-click restored.",
                ))
                .changed();
            prefs_changed |= ui
                .checkbox(
                    &mut app.settings.include_usage_stats,
                    tr(lang, "Baca Usage Stats", "Read Usage Stats"),
                )
                .changed();
            prefs_changed |= ui
                .checkbox(
                    &mut app.settings.auto_check_updates,
                    tr(lang, "Cek Update GitHub Otomatis", "Auto-Check GitHub Updates"),
                )
                .on_hover_text(tr(
                    lang,
                    "Mengecek rilis terbaru Slimdroid di GitHub secara diam-diam saat start & tiap 6 jam.",
                    "Silently checks GitHub Releases on launch & every 6 hours and notifies you when a newer version is available.",
                ))
                .changed();
        });
        if prefs_changed {
            app.persist_settings();
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        let protected_count = app.settings.protected_packages.len();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(lang, "Paket Dilindungi (Proteksi)", "Protected Packages (Guard)"))
                    .strong()
                    .size(12.0)
                    .color(c.text_secondary),
            );
            if protected_count > 0 {
                badge(
                    ui,
                    &format!("{protected_count} {}", tr(lang, "dilindungi", "protected")),
                    c.blue,
                    c.blue_bg,
                );
            } else {
                badge(
                    ui,
                    tr(lang, "Belum ada", "None yet"),
                    c.muted,
                    c.bg_card_alt,
                );
            }
            if ui
                .add_enabled(
                    protected_count > 0,
                    egui::Button::new(tr(lang, "Hapus Semua Proteksi", "Clear All Protection")),
                )
                .on_hover_text(tr(
                    lang,
                    "Kosongkan daftar paket yang dilindungi dari debloat massal.",
                    "Empty the list of packages shielded from bulk debloat.",
                ))
                .clicked()
            {
                app.clear_protected_packages();
            }
            ui.label(
                RichText::new(tr(
                    lang,
                    "Tandai paket dari tab Paket dengan tombol Lindungi agar tidak pernah ikut preset atau debloat massal.",
                    "Mark packages from the Packages tab with Protect so presets and bulk debloat never touch them.",
                ))
                .size(10.5)
                .color(c.muted),
            );
        });

        // Individual protected packages get a chip with an unprotect button so
        // the user never has to clear the whole list to release one app.
        if protected_count > 0 {
            let mut release: Option<String> = None;
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                for pkg in &app.settings.protected_packages {
                    Frame::new()
                        .fill(c.bg_card_alt)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(pkg).monospace().size(10.5).color(c.text_secondary),
                                );
                                if ui
                                    .small_button("✕")
                                    .on_hover_text(tr(
                                        lang,
                                        "Lepas proteksi paket ini.",
                                        "Remove protection from this package.",
                                    ))
                                    .clicked()
                                {
                                    release = Some(pkg.clone());
                                }
                            });
                        });
                }
            });
            if let Some(pkg) = release {
                app.toggle_protected_package(&pkg);
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("UAD-ng Community DB:")
                    .strong()
                    .size(12.0)
                    .color(c.text_secondary),
            );
            let uad_n = app.uad_db.len();
            if uad_n > 0 {
                badge(
                    ui,
                    &format!("{uad_n} {}", tr(lang, "paket tersinkron", "packages synced")),
                    c.green,
                    c.green_bg,
                );
            } else {
                badge(
                    ui,
                    tr(lang, "Belum disinkron (opsional)", "Not synced yet (optional)"),
                    c.muted,
                    c.bg_card_alt,
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(tr(
                            lang,
                            "Sync Database UAD-ng",
                            "Sync UAD-ng Database",
                        )),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Unduh 1.500+ definisi paket Android komunitas (tetap menjaga kunci bootloop Slimdroid).",
                        "Download 1,500+ community package definitions (Slimdroid bootloop locks always take priority).",
                    ))
                    .clicked()
                {
                    app.trigger_sync_uad();
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("ADB:").strong().size(12.0).color(c.muted));
            ui.add(
                egui::TextEdit::singleline(&mut app.adb_path_input)
                    .desired_width((ui.available_width() - 255.0).max(160.0))
                    .hint_text("/path/to/platform-tools/adb"),
            );
            if ui.button(tr(lang, "Terapkan", "Apply")).clicked() {
                app.apply_adb_path();
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(tr(lang, "Download ADB", "Download ADB")),
                )
                .on_hover_text(tr(
                    lang,
                    "Unduh Google Android Platform-Tools resmi otomatis untuk OS ini.",
                    "Auto-download official Google Android Platform-Tools for this OS.",
                ))
                .clicked()
            {
                app.trigger_download_adb();
            }
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("Status: {}", app.adb_version_text))
                .size(11.0)
                .color(c.muted),
        );
    });
}

fn spec_row(ui: &mut Ui, c: &ThemeColors, key: &str, val: &str) {
    ui.label(RichText::new(key).size(12.0).color(c.muted));
    ui.label(RichText::new(val).size(12.5).strong());
    ui.end_row();
}
