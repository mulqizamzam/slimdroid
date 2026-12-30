use crate::app::{AboutSubTab, Slimdroid};
use crate::i18n::{Language, tr};
use crate::models::format_epoch_date;
use crate::network::APP_VERSION;
use crate::ui::{
    ThemeColors, badge, brand_emblem, card_frame, kpi_card, primary_button, status_dot,
    subtle_card_frame,
};
use egui::{RichText, ScrollArea, Ui};

struct SupportedBrandEntry {
    brand: &'static str,
    os_rom: &'static str,
    tier_id: &'static str,
    tier_en: &'static str,
    tier_kind: BrandSupportTier,
    examples: &'static str,
    preset_id: &'static str,
    preset_en: &'static str,
    protected_locks: &'static str,
}

#[derive(Clone, Copy)]
enum BrandSupportTier {
    Verified,
    Dedicated,
    Universal,
}

const SUPPORTED_BRANDS: &[SupportedBrandEntry] = &[
    SupportedBrandEntry {
        brand: "Xiaomi / Redmi / POCO",
        os_rom: "HyperOS 1 / 2 / 3 & MIUI 12–14",
        tier_id: "TERUJI LANGSUNG",
        tier_en: "VERIFIED HARDWARE",
        tier_kind: BrandSupportTier::Verified,
        examples: "Xiaomi 13T / 14 / 15, Redmi Note 11–14, POCO X/F/M series",
        preset_id: "Preset khusus: Anti-Game & Auto-Install Killer + HyperOS Safe Clean (MSA, GetApps, Game Center, Wallpaper Carousel).",
        preset_en: "Dedicated presets: Anti-Game & Auto-Install Killer + HyperOS Safe Clean (MSA, GetApps, Game Center, Wallpaper Carousel).",
        protected_locks: "SecurityCenter, FindDevice, GlobalPackageInstaller, GPU Driver (ugd), MiuiHome, AuthManager, Daemon, Joyose",
    },
    SupportedBrandEntry {
        brand: "Infinix / Tecno / Itel (Transsion)",
        os_rom: "XOS / HiOS / itel OS",
        tier_id: "PRESET KHUSUS",
        tier_en: "DEDICATED PRESET",
        tier_kind: BrandSupportTier::Dedicated,
        examples: "Infinix Note / Hot / GT, Tecno Spark / Pova / Camon, Itel RS / S",
        preset_id: "Preset khusus: Transsion Safe Clean (AHA Games, Phoenix Browser, Palm Store, Carlcare, WeZone, Boomplay).",
        preset_en: "Dedicated preset: Transsion Safe Clean (AHA Games, Phoenix Browser, Palm Store, Carlcare, WeZone, Boomplay).",
        protected_locks: "XOSLauncher, HiOS Launcher, SystemUI, PackageInstaller",
    },
    SupportedBrandEntry {
        brand: "Samsung Galaxy",
        os_rom: "One UI 4 / 5 / 6 / 7",
        tier_id: "PRESET KHUSUS",
        tier_en: "DEDICATED PRESET",
        tier_kind: BrandSupportTier::Dedicated,
        examples: "Galaxy S, Z Fold/Flip, A, M, Tab series",
        preset_id: "Preset khusus: Samsung One UI Safe Clean (Gaming Hub, Samsung Free, Bixby Voice, AR Zone, AppCloud Aura).",
        preset_en: "Dedicated preset: Samsung One UI Safe Clean (Gaming Hub, Samsung Free, Bixby Voice, AR Zone, AppCloud Aura).",
        protected_locks: "One UI Home Launcher, Knox / Samsung Pass (tidak disentuh), Play Services",
    },
    SupportedBrandEntry {
        brand: "Oppo / Realme / OnePlus",
        os_rom: "ColorOS / Realme UI / OxygenOS",
        tier_id: "PRESET KHUSUS",
        tier_en: "DEDICATED PRESET",
        tier_kind: BrandSupportTier::Dedicated,
        examples: "Oppo Reno / A / Find, Realme GT / Narzo / C, OnePlus Nord / 12 / 13",
        preset_id: "Preset khusus: ColorOS Safe Clean (HeyTap App Market, Game Center, OPlus Games, Glance, FinShell).",
        preset_en: "Dedicated preset: ColorOS Safe Clean (HeyTap App Market, Game Center, OPlus Games, Glance, FinShell).",
        protected_locks: "ColorOS Launcher (com.oppo.launcher), SystemUI, PackageInstaller",
    },
    SupportedBrandEntry {
        brand: "Vivo / iQOO",
        os_rom: "Funtouch OS / OriginOS",
        tier_id: "PRESET KHUSUS",
        tier_en: "DEDICATED PRESET",
        tier_kind: BrandSupportTier::Dedicated,
        examples: "Vivo V / Y / X series, iQOO Z / Neo / Pro series",
        preset_id: "Preset khusus: Funtouch OS Safe Clean (V-Appstore, Vivo Game Center, Vivo Browser, Global Search).",
        preset_en: "Dedicated preset: Funtouch OS Safe Clean (V-Appstore, Vivo Game Center, Vivo Browser, Global Search).",
        protected_locks: "Vivo Launcher (com.bbk.launcher2), SystemUI, PackageInstaller",
    },
    SupportedBrandEntry {
        brand: "Google Pixel / Android One / AOSP",
        os_rom: "Stock Android 9–16",
        tier_id: "DUKUNGAN PENUH",
        tier_en: "FULL SUPPORT",
        tier_kind: BrandSupportTier::Dedicated,
        examples: "Google Pixel 5–10, Android One, Custom ROM (LineageOS, PixelOS)",
        preset_id: "Preset: Google & Microsoft Light Clean (Google TV, YT Music, Google One, Wellbeing, Screensavers).",
        preset_en: "Preset: Google & Microsoft Light Clean (Google TV, YT Music, Google One, Wellbeing, Screensavers).",
        protected_locks: "Play Services, Play Store, SystemUI, Google Authenticator",
    },
    SupportedBrandEntry {
        brand: "Motorola / Nothing / CMF",
        os_rom: "MyUX / Hello UI / Nothing OS",
        tier_id: "UNIVERSAL + UAD-ng",
        tier_en: "UNIVERSAL + UAD-ng",
        tier_kind: BrandSupportTier::Universal,
        examples: "Moto Edge / G / Razr, Nothing Phone (1)/(2)/(2a), CMF Phone",
        preset_id: "Preset Universal Games & Partner + Sync Database UAD-ng (1.500+ definisi paket komunitas).",
        preset_en: "Universal Games & Partner preset + UAD-ng Community DB Sync (1,500+ package definitions).",
        protected_locks: "System Launcher, SystemUI, PackageInstaller, Play Services",
    },
    SupportedBrandEntry {
        brand: "ASUS / Sony / Huawei / Honor / Lainnya",
        os_rom: "ZenUI / ROG UI / EMUI / MagicOS / OEM Android",
        tier_id: "UNIVERSAL + UAD-ng",
        tier_en: "UNIVERSAL + UAD-ng",
        tier_kind: BrandSupportTier::Universal,
        examples: "ROG Phone, Zenfone, Sony Xperia, Honor Magic, Nokia, Sharp, Lenovo",
        preset_id: "Didukung penuh lewat mode manual + Auto-Detect Game + Sync UAD-ng Community DB.",
        preset_en: "Supported via Manual Manager + Game Auto-Detector + UAD-ng Community DB Sync.",
        protected_locks: "Core Android Framework, SystemUI, PackageInstaller, Play Services",
    },
];

struct ChangelogItem {
    tag: &'static str,
    kind: ChangeKind,
    text_id: &'static str,
    text_en: &'static str,
}

#[derive(Clone, Copy)]
enum ChangeKind {
    Added,
    Improved,
    Security,
}

struct ChangelogRelease {
    version: &'static str,
    date: &'static str,
    headline_id: &'static str,
    headline_en: &'static str,
    items: &'static [ChangelogItem],
}

const CHANGELOG_RELEASES: &[ChangelogRelease] = &[ChangelogRelease {
    version: "v0.1.0",
    date: "2026-12-30",
    headline_id: "Baseline Slimdroid",
    headline_en: "Slimdroid Baseline",
    items: &[
        ChangelogItem {
            tag: "ADDED",
            kind: ChangeKind::Added,
            text_id: "Rilis baseline Slimdroid: debloater Android native Rust untuk macOS, Windows, dan Linux, lengkap dengan preset aman, histori perangkat, backup APK, dan Device Tools Suite.",
            text_en: "Slimdroid baseline release: native Rust Android debloater for macOS, Windows and Linux, with safe presets, device history, APK backups and the Device Tools Suite.",
        },
        ChangelogItem {
            tag: "SECURITY",
            kind: ChangeKind::Security,
            text_id: "Paket bootloop-critical terkunci permanen dan Slimdroid hanya menyentuh User 0, sehingga Dual Apps / XSpace tetap aman.",
            text_en: "Bootloop-critical packages stay permanently locked and Slimdroid only touches User 0, keeping Dual Apps / XSpace safe.",
        },
        ChangelogItem {
            tag: "IMPROVED",
            kind: ChangeKind::Improved,
            text_id: "Antarmuka dua bahasa (ID/EN), tema gelap/terang, About & Credits, matriks Supported Devices, dan pemeriksa update GitHub.",
            text_en: "Bilingual UI (ID/EN), dark/light theme, About & Credits, Supported Devices matrix and the GitHub update checker.",
        },
    ],
}];

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(tr(
                    lang,
                    "Tentang Slimdroid, Daftar HP & Changelog",
                    "About Slimdroid, Supported Devices & Changelog",
                ))
                .size(19.0)
                .strong(),
            );
            ui.label(
                RichText::new(tr(
                    lang,
                    "Informasi proyek open-source, kredit pengembang, kompatibilitas brand HP, dan riwayat rilis.",
                    "Open-source project info, credits, supported Android brands, and version changelog.",
                ))
                .size(12.0)
                .color(c.muted),
            );
        });
    });

    ui.add_space(10.0);

    // Sub-tab segmented navigation
    ui.horizontal(|ui| {
        ui.selectable_value(
            &mut app.about_subtab,
            AboutSubTab::AboutAndCredits,
            tr(lang, "About & Credits", "About & Credits"),
        );
        ui.selectable_value(
            &mut app.about_subtab,
            AboutSubTab::SupportedDevices,
            format!(
                "{} ({})",
                tr(lang, "Supported Devices", "Supported Devices"),
                SUPPORTED_BRANDS.len()
            ),
        );
        ui.selectable_value(
            &mut app.about_subtab,
            AboutSubTab::Changelog,
            format!("Changelog ({})", CHANGELOG_RELEASES.len()),
        );
    });
    ui.add_space(10.0);

    match app.about_subtab {
        AboutSubTab::AboutAndCredits => render_about_and_credits(app, ui, &c, lang),
        AboutSubTab::SupportedDevices => render_supported_devices(app, ui, &c, lang),
        AboutSubTab::Changelog => render_changelog(ui, &c, lang),
    }
}

fn render_about_and_credits(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    let busy = app.is_busy();

    ScrollArea::vertical()
        .id_salt("about_credits_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Hero Brand & Version Card
            card_frame(c).show(ui, |ui| {
                ui.horizontal(|ui| {
                    brand_emblem(ui, c, 46.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Slimdroid").size(22.0).strong());
                            badge(ui, &format!("v{APP_VERSION}"), c.accent, c.blue_bg);
                            badge(ui, "MIT Open Source", c.green, c.green_bg);
                            badge(ui, "100% Pure Rust", c.blue, c.blue_bg);
                        });
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Slimdroid — Tools Desktop Lintas OS untuk Debloat Android Secara Aman Tanpa Root",
                                "Slimdroid — Cross-Platform Desktop Android Debloater Without Root",
                            ))
                            .size(13.0)
                            .color(c.text_secondary),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            c,
                            tr(lang, "Cek Update Sekarang", "Check Updates Now"),
                            !busy,
                            c.accent_btn,
                        )
                        .clicked()
                        {
                            app.trigger_check_updates();
                        }
                    });
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(
                            &mut app.settings.auto_check_updates,
                            tr(
                                lang,
                                "Cek update GitHub otomatis (saat start & tiap 6 jam)",
                                "Auto-check GitHub updates (on startup & every 6 hours)",
                            ),
                        )
                        .changed()
                    {
                        app.persist_settings();
                    }
                    if app.settings.last_update_check_epoch > 0 {
                        ui.label(
                            RichText::new(format!(
                                "• {}: {}",
                                tr(lang, "Terakhir dicek", "Last checked"),
                                format_epoch_date(app.settings.last_update_check_epoch)
                            ))
                            .size(11.0)
                            .color(c.muted),
                        );
                    }
                });

                // Live Update Check Result Banner
                let mut open_upd_modal = false;
                if let Some(res) = &app.update_check_status {
                    ui.add_space(10.0);
                    subtle_card_frame(c).show(ui, |ui| match res {
                        Ok(info) if info.is_newer => {
                            ui.horizontal_wrapped(|ui| {
                                badge(ui, "UPDATE TERSEDIA", c.amber, c.amber_bg);
                                ui.label(
                                    RichText::new(format!(
                                        "{} {} ({}: {})",
                                        tr(lang, "Versi baru tersedia:", "New version available:"),
                                        info.latest_tag,
                                        tr(lang, "terpasang", "installed"),
                                        info.current_version
                                    ))
                                    .strong(),
                                );
                                if ui
                                    .button(tr(
                                        lang,
                                        "Lihat & Download Installer",
                                        "View & Download Installer",
                                    ))
                                    .clicked()
                                {
                                    open_upd_modal = true;
                                }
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
                            });
                        }
                        Ok(info) => {
                            ui.horizontal(|ui| {
                                badge(
                                    ui,
                                    tr(lang, "VERSI TERBARU", "UP TO DATE"),
                                    c.green,
                                    c.green_bg,
                                );
                                ui.label(format!(
                                    "{} ({} / latest {})",
                                    tr(
                                        lang,
                                        "Anda sudah menggunakan Slimdroid versi terbaru.",
                                        "You are running the latest version of Slimdroid."
                                    ),
                                    info.current_version,
                                    info.latest_tag
                                ));
                            });
                        }
                        Err(err) => {
                            ui.horizontal(|ui| {
                                badge(ui, "INFO", c.amber, c.amber_bg);
                                ui.label(RichText::new(err).size(12.0).color(c.text_secondary));
                            });
                        }
                    });
                }
                if open_upd_modal {
                    app.show_update_modal = true;
                }
            });

            ui.add_space(12.0);

            // 2-Column Proportional Details: Creator & Safety vs Open-Source Credits
            ui.columns(2, |cols| {
                // Left column
                cols[0].vertical(|ui| {
                    card_frame(c).show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Pengembang & Tautan Resmi",
                                "Author & Official Links",
                            ))
                            .size(14.5)
                            .strong(),
                        );
                        ui.add_space(8.0);
                        egui::Grid::new("about_author_grid")
                            .num_columns(2)
                            .spacing([14.0, 7.0])
                            .show(ui, |ui| {
                                info_row(ui, c, tr(lang, "Pembuat", "Author"), "Mulqizamzam (@mulqizamzam)");
                                info_row(ui, c, tr(lang, "Lisensi", "License"), "MIT License (Free & Open Source)");
                                info_row(ui, c, tr(lang, "Platform", "Platforms"), "macOS (Apple Silicon & Intel), Windows, Linux");
                                info_row(ui, c, tr(lang, "Filosofi Nama", "Name Meaning"), "Slimdroid = Slim + Android (rampingkan HP dari bloatware)");
                            });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.hyperlink_to(
                                RichText::new("GitHub Repository →").color(c.accent).strong(),
                                "https://github.com/mulqizamzam/slimdroid",
                            );
                            ui.separator();
                            ui.hyperlink_to(
                                RichText::new("Releases & Download →").color(c.accent),
                                "https://github.com/mulqizamzam/slimdroid/releases",
                            );
                            ui.separator();
                            ui.hyperlink_to(
                                RichText::new(tr(lang, "Laporkan Bug / Request Preset →", "Issues & Preset Request →"))
                                    .color(c.accent),
                                "https://github.com/mulqizamzam/slimdroid/issues",
                            );
                        });
                    });

                    ui.add_space(10.0);

                    card_frame(c).show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Komitmen Privasi & Keamanan",
                                "Privacy & Safety Commitment",
                            ))
                            .size(14.5)
                            .strong(),
                        );
                        ui.add_space(8.0);
                        privacy_bullet(
                            ui,
                            c,
                            tr(
                                lang,
                                "100% Lokal & Transparan — Tidak ada analytics, iklan, atau pengiriman data HP ke server mana pun.",
                                "100% Local & Open-Source — Zero telemetry, ads, or phone data uploaded anywhere.",
                            ),
                        );
                        privacy_bullet(
                            ui,
                            c,
                            tr(
                                lang,
                                "Non-Root & Tanpa Unlock Bootloader — Hanya memakai perintah ADB standar (`--user 0`); partisi sistem tetap utuh.",
                                "No Root / No Bootloader Unlock — Uses standard ADB (`--user 0`); read-only system partitions remain intact.",
                            ),
                        );
                        privacy_bullet(
                            ui,
                            c,
                            tr(
                                lang,
                                "Proteksi Bootloop Berlapis — Paket inti OEM dikunci otomatis, ditambah backup .apk & 1-Click Restore.",
                                "Multi-Layer Bootloop Guard — Critical OEM packages are hard-locked, plus .apk backups & 1-Click Restore.",
                            ),
                        );
                    });
                });

                // Right column: Open-Source Credits
                cols[1].vertical(|ui| {
                    card_frame(c).show(ui, |ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Credit & Teknologi Open-Source",
                                "Open-Source Credits & Acknowledgements",
                            ))
                            .size(14.5)
                            .strong(),
                        );
                        ui.add_space(8.0);

                        let credits: &[(&str, &str, &str)] = &[
                            (
                                "Rust Programming Language",
                                "MIT / Apache-2.0",
                                "Performa native cepat, hemat memori, dan aman lintas macOS/Windows/Linux.",
                            ),
                            (
                                "eframe & egui (Emil Ernerfeldt)",
                                "MIT / Apache-2.0",
                                "Immediate-mode GUI native murni Rust untuk antarmuka desktop responsif.",
                            ),
                            (
                                "Universal Android Debloater Next Generation (UAD-ng)",
                                "GPL-3.0 / Community DB",
                                "Inspirasi & sumber opsional database klasifikasi 1.500+ paket Android komunitas.",
                            ),
                            (
                                "Google Android Platform-Tools (ADB)",
                                "Apache-2.0",
                                "Binary resmi Android Debug Bridge untuk komunikasi USB & Wi-Fi Debugging.",
                            ),
                            (
                                "ureq, rustls (ring), zip, serde, chrono, dirs",
                                "MIT / Apache-2.0",
                                "Ekosistem crate Rust untuk HTTPS TLS murni, ekstraksi ZIP, dan penyimpanan history.",
                            ),
                        ];

                        for (name, license, desc) in credits {
                            subtle_card_frame(c).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(*name).strong().size(12.5));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            badge(ui, license, c.muted, c.bg_card);
                                        },
                                    );
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(*desc).size(11.5).color(c.text_secondary),
                                );
                            });
                            ui.add_space(5.0);
                        }
                    });
                });
            });
        });
}

fn render_supported_devices(app: &mut Slimdroid, ui: &mut Ui, c: &ThemeColors, lang: Language) {
    // Requirement KPI Strip
    ui.columns(3, |cols| {
        kpi_card(
            &mut cols[0],
            c,
            tr(lang, "SYARAT MINIMUM DEBLOAT", "MINIMUM FOR DEBLOAT"),
            "Android 5.0+ (API 21)",
            tr(
                lang,
                "Mendukung uninstall --user 0 & disable tanpa root",
                "Supports non-root --user 0 uninstall & disable",
            ),
            c.accent,
        );
        kpi_card(
            &mut cols[1],
            c,
            tr(lang, "SYARAT 1-CLICK RESTORE", "1-CLICK RESTORE SUPPORT"),
            "Android 9.0+ (API 28)",
            tr(
                lang,
                "Restore sistem via install-existing + backup .apk 3rd-party",
                "System restore via install-existing + 3rd-party .apk backup",
            ),
            c.green,
        );
        kpi_card(
            &mut cols[2],
            c,
            tr(lang, "WIRELESS ADB (WI-FI)", "WIRELESS ADB (WI-FI)"),
            "Android 11+ (API 30)",
            tr(
                lang,
                "Pairing kode 6-digit tanpa kabel USB data",
                "6-digit code pairing without a USB cable",
            ),
            c.blue,
        );
    });

    ui.add_space(10.0);

    // Search bar
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(
                lang,
                "Cari brand / ROM / seri HP:",
                "Filter brand / ROM / model:",
            ))
            .size(12.5),
        );
        ui.add(
            egui::TextEdit::singleline(&mut app.supported_search_query)
                .desired_width(290.0)
                .hint_text(tr(
                    lang,
                    "Xiaomi, HyperOS, Infinix, Samsung, Vivo... (bisa beberapa kata)",
                    "Xiaomi, HyperOS, Infinix, Samsung, Vivo... (multiple words allowed)",
                )),
        );
        if !app.supported_search_query.is_empty() && ui.small_button("✕").clicked() {
            app.supported_search_query.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.hyperlink_to(
                RichText::new(tr(
                    lang,
                    "+ Request Preset HP Baru di GitHub →",
                    "+ Request New Device Preset on GitHub →",
                ))
                .color(c.accent)
                .strong(),
                "https://github.com/mulqizamzam/slimdroid/issues/new?template=preset_request.md",
            );
        });
    });

    ui.add_space(8.0);

    let q = app.supported_search_query.trim();
    let matched: Vec<&SupportedBrandEntry> = SUPPORTED_BRANDS
        .iter()
        .filter(|b| {
            let haystack = format!(
                "{} {} {} {} {}",
                b.brand, b.os_rom, b.examples, b.preset_id, b.preset_en
            );
            crate::models::matches_all_tokens(&haystack, q)
        })
        .collect();

    let two_cols = ui.available_width() >= 860.0;

    ScrollArea::vertical()
        .id_salt("supported_devices_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if two_cols {
                for pair in matched.chunks(2) {
                    ui.columns(2, |cols| {
                        render_brand_card(&mut cols[0], c, lang, pair[0]);
                        if let Some(second) = pair.get(1) {
                            render_brand_card(&mut cols[1], c, lang, second);
                        }
                    });
                    ui.add_space(10.0);
                }
            } else {
                for b in &matched {
                    render_brand_card(ui, c, lang, b);
                    ui.add_space(10.0);
                }
            }
        });
}

fn render_brand_card(ui: &mut Ui, c: &ThemeColors, lang: Language, b: &SupportedBrandEntry) {
    card_frame(c).show(ui, |ui| {
        ui.set_min_height(145.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(b.brand).size(15.0).strong());
                ui.label(RichText::new(b.os_rom).size(11.5).color(c.accent));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                let (fg, bg) = match b.tier_kind {
                    BrandSupportTier::Verified => (c.green, c.green_bg),
                    BrandSupportTier::Dedicated => (c.blue, c.blue_bg),
                    BrandSupportTier::Universal => (c.amber, c.amber_bg),
                };
                badge(ui, tr(lang, b.tier_id, b.tier_en), fg, bg);
            });
        });

        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{}: {}",
                tr(lang, "Contoh Seri", "Examples"),
                b.examples
            ))
            .size(11.5)
            .color(c.muted),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(lang, b.preset_id, b.preset_en))
                .size(12.0)
                .color(c.text_secondary),
        );
        ui.add_space(6.0);
        subtle_card_frame(c).show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "{}: {}",
                    tr(lang, "Dikunci Anti-Bootloop", "Bootloop-Locked"),
                    b.protected_locks
                ))
                .size(11.0)
                .color(c.red),
            );
        });
    });
}

fn render_changelog(ui: &mut Ui, c: &ThemeColors, lang: Language) {
    ScrollArea::vertical()
        .id_salt("changelog_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Riwayat Pembaruan Slimdroid",
                        "Slimdroid Release History",
                    ))
                    .size(15.0)
                    .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.hyperlink_to(
                        RichText::new("GitHub Releases →").color(c.accent).strong(),
                        "https://github.com/mulqizamzam/slimdroid/releases",
                    );
                });
            });
            ui.add_space(8.0);

            for (idx, rel) in CHANGELOG_RELEASES.iter().enumerate() {
                card_frame(c).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        badge(
                            ui,
                            rel.version,
                            if idx == 0 { c.green } else { c.accent },
                            if idx == 0 { c.green_bg } else { c.blue_bg },
                        );
                        if idx == 0 {
                            badge(ui, "CURRENT", c.green, c.green_bg);
                        }
                        ui.label(
                            RichText::new(tr(lang, rel.headline_id, rel.headline_en))
                                .size(14.5)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(rel.date).size(11.5).color(c.muted));
                        });
                    });

                    ui.add_space(8.0);
                    for item in rel.items {
                        subtle_card_frame(c).show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let (fg, bg) = match item.kind {
                                    ChangeKind::Added => (c.green, c.green_bg),
                                    ChangeKind::Improved => (c.blue, c.blue_bg),
                                    ChangeKind::Security => (c.amber, c.amber_bg),
                                };
                                badge(ui, item.tag, fg, bg);
                                ui.label(
                                    RichText::new(tr(lang, item.text_id, item.text_en))
                                        .size(12.5)
                                        .color(c.text_secondary),
                                );
                            });
                        });
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(10.0);
            }
        });
}

fn info_row(ui: &mut Ui, c: &ThemeColors, key: &str, val: &str) {
    ui.label(RichText::new(key).size(12.0).color(c.muted));
    ui.label(RichText::new(val).size(12.5).strong());
    ui.end_row();
}

fn privacy_bullet(ui: &mut Ui, c: &ThemeColors, text: &str) {
    ui.horizontal_wrapped(|ui| {
        status_dot(ui, c.green, 2.5);
        ui.label(RichText::new(text).size(12.0).color(c.text_secondary));
    });
    ui.add_space(4.0);
}
