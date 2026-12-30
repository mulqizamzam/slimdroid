use crate::app::{ActiveTab, PendingActionModal, Slimdroid};
use crate::i18n::{Language, tr};
use crate::models::{AdbConnectionState, CompatibilityStatus, DebloatAction, format_bytes};
use crate::ui::{ThemeColors, badge, paint_step_circle, primary_button, status_dot};
use egui::{CornerRadius, Frame, Margin, Pos2, RichText, Stroke, Ui, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Done,
    Active,
    Warn,
    Error,
    Pending,
}

#[derive(Debug, Clone)]
struct WizardStepMeta {
    index: usize,
    title: &'static str,
    short_status: String,
    state: StepState,
    guidance: String,
    tip: Option<String>,
}

fn compute_steps(app: &Slimdroid, lang: Language) -> (Vec<WizardStepMeta>, usize) {
    let adb_ok = !app.adb_version_text.starts_with("Error:")
        && !app.adb_version_text.starts_with("Checking")
        && !app.adb_version_text.starts_with("Mengecek");
    let adb_checking = app.adb_version_text.starts_with("Mengecek")
        || app.adb_version_text.starts_with("Checking");

    let has_any_device = !app.devices.is_empty();
    let conn_state = app
        .active_device_info
        .as_ref()
        .map(|d| d.connection_state.clone())
        .or_else(|| app.devices.first().map(|d| d.state.clone()));

    let usb_auth_ok = matches!(conn_state, Some(AdbConnectionState::Device));
    let compat = app.active_device_info.as_ref().map(|d| d.compatibility);
    let support_ok = matches!(
        compat,
        Some(CompatibilityStatus::Supported | CompatibilityStatus::Partial)
    );
    let packages_scanned = !app.packages.is_empty();

    // Step 1: ADB Engine
    let s1 = if adb_checking {
        WizardStepMeta {
            index: 0,
            title: "1. ADB Engine",
            short_status: tr(lang, "Memeriksa...", "Checking...").into(),
            state: StepState::Active,
            guidance: tr(
                lang,
                "Mendeteksi Android Debug Bridge (ADB) di komputer Anda...",
                "Detecting Android Debug Bridge (ADB) on your machine...",
            )
            .into(),
            tip: None,
        }
    } else if adb_ok {
        WizardStepMeta {
            index: 0,
            title: "1. ADB Engine",
            short_status: tr(lang, "Siap", "Ready").into(),
            state: StepState::Done,
            guidance: format!(
                "{} ({}).",
                tr(lang, "ADB terdeteksi aktif", "ADB detected and ready"),
                app.adb.binary
            ),
            tip: None,
        }
    } else {
        WizardStepMeta {
            index: 0,
            title: "1. ADB Engine",
            short_status: tr(lang, "Belum ada", "Missing").into(),
            state: StepState::Error,
            guidance: tr(
                lang,
                "Binary ADB belum ditemukan. Klik tombol di kanan untuk unduh Google Platform-Tools otomatis.",
                "ADB binary not found. Click the button on the right to auto-download official Google Platform-Tools.",
            )
            .into(),
            tip: Some(
                tr(
                    lang,
                    "Gratis & resmi dari dl.google.com (~12 MB), otomatis tersimpan di folder data Slimdroid.",
                    "Official Google binary from dl.google.com (~12 MB), automatically unpacked into Slimdroid data folder.",
                )
                .into(),
            ),
        }
    };

    // Step 2: Deteksi Device
    let s2 = if !adb_ok {
        WizardStepMeta {
            index: 1,
            title: tr(lang, "2. Deteksi HP", "2. Detect Phone"),
            short_status: tr(lang, "Menunggu ADB", "Waiting ADB").into(),
            state: StepState::Pending,
            guidance: tr(
                lang,
                "Selesaikan instalasi / konfigurasi ADB terlebih dahulu.",
                "Complete ADB setup first.",
            )
            .into(),
            tip: None,
        }
    } else if has_any_device {
        let count = app.devices.len();
        let name = app
            .active_device_info
            .as_ref()
            .map(|d| d.friendly_title())
            .or_else(|| app.devices.first().and_then(|d| d.model.clone()))
            .unwrap_or_else(|| "Android".into());
        WizardStepMeta {
            index: 1,
            title: tr(lang, "2. Deteksi HP", "2. Detect Phone"),
            short_status: if count > 1 {
                format!("{name} (+{})", count - 1)
            } else {
                name.clone()
            },
            state: StepState::Done,
            guidance: format!(
                "{}: {name}.",
                tr(lang, "Perangkat terdeteksi", "Device detected")
            ),
            tip: None,
        }
    } else {
        WizardStepMeta {
            index: 1,
            title: tr(lang, "2. Deteksi HP", "2. Detect Phone"),
            short_status: tr(lang, "Colok USB / Wi-Fi", "Plug USB / Wi-Fi").into(),
            state: StepState::Active,
            guidance: tr(
                lang,
                "Belum ada HP Android terdeteksi. Colokkan kabel USB data atau gunakan tombol Wi-Fi ADB.",
                "No Android phone detected yet. Plug in a USB data cable or connect via Wi-Fi ADB.",
            )
            .into(),
            tip: Some(
                tr(
                    lang,
                    "Auto-Detect aktif: begitu HP dicolokkan (mode Transfer File / MTP), Wizard otomatis lanjut ke langkah 3.",
                    "Live Auto-Detect enabled: as soon as you plug in (File Transfer / MTP), Wizard advances automatically.",
                )
                .into(),
            ),
        }
    };

    // Step 3: USB Debugging
    let s3 = if !has_any_device {
        WizardStepMeta {
            index: 2,
            title: "3. USB Debugging",
            short_status: tr(lang, "Menunggu HP", "Waiting Phone").into(),
            state: StepState::Pending,
            guidance: tr(
                lang,
                "Aktifkan Opsi Pengembang -> USB Debugging di HP Android Anda.",
                "Enable Developer Options -> USB Debugging on your Android phone.",
            )
            .into(),
            tip: Some(
                tr(
                    lang,
                    "Xiaomi/HyperOS: Tentang Ponsel -> ketuk Versi OS 7x -> Opsi Pengembang -> aktifkan USB Debugging.",
                    "Xiaomi/HyperOS: About Phone -> tap OS Version 7x -> Developer Options -> enable USB Debugging.",
                )
                .into(),
            ),
        }
    } else {
        match conn_state {
            Some(AdbConnectionState::Device) => WizardStepMeta {
                index: 2,
                title: "3. USB Debugging",
                short_status: tr(lang, "Terotorisasi", "Authorized").into(),
                state: StepState::Done,
                guidance: tr(
                    lang,
                    "USB Debugging aktif dan RSA key komputer sudah diizinkan di HP.",
                    "USB Debugging is enabled and RSA authorization is approved.",
                )
                .into(),
                tip: None,
            },
            Some(AdbConnectionState::Unauthorized) => WizardStepMeta {
                index: 2,
                title: "3. USB Debugging",
                short_status: tr(lang, "Perlu Izin di HP", "Tap Allow on Phone").into(),
                state: StepState::Error,
                guidance: tr(
                    lang,
                    "HP berstatus UNAUTHORIZED — setujui pop-up izin USB Debugging di layar HP Anda.",
                    "Device is UNAUTHORIZED — accept the USB Debugging RSA prompt on your phone screen.",
                )
                .into(),
                tip: Some(
                    tr(
                        lang,
                        "Centang 'Always allow from this computer' lalu tekan Allow. Wizard akan otomatis hijau begitu disetujui.",
                        "Check 'Always allow from this computer' and tap Allow. Wizard turns green automatically.",
                    )
                    .into(),
                ),
            },
            _ => WizardStepMeta {
                index: 2,
                title: "3. USB Debugging",
                short_status: "Offline".into(),
                state: StepState::Warn,
                guidance: tr(
                    lang,
                    "Koneksi ADB offline. Cabut-pasang kabel USB atau matikan lalu aktifkan ulang USB Debugging.",
                    "ADB connection is offline. Replug the USB cable or toggle USB Debugging off and on.",
                )
                .into(),
                tip: None,
            },
        }
    };

    // Step 4: Cek Support
    let s4 = if !usb_auth_ok {
        WizardStepMeta {
            index: 3,
            title: tr(lang, "4. Cek Support", "4. Support Check"),
            short_status: tr(lang, "Menunggu Izin", "Waiting Auth").into(),
            state: StepState::Pending,
            guidance: tr(
                lang,
                "Menunggu otorisasi USB Debugging untuk membaca kompatibilitas ROM & SDK.",
                "Waiting for USB Debugging authorization to inspect ROM & SDK compatibility.",
            )
            .into(),
            tip: None,
        }
    } else if let Some(info) = &app.active_device_info {
        match info.compatibility {
            CompatibilityStatus::Supported => WizardStepMeta {
                index: 3,
                title: tr(lang, "4. Cek Support", "4. Support Check"),
                short_status: format!(
                    "{} • API {}",
                    info.os_flavor
                        .label()
                        .split(' ')
                        .next()
                        .unwrap_or("Android"),
                    info.sdk_int
                ),
                state: StepState::Done,
                guidance: format!(
                    "{}: {} (Android {}, API {}).",
                    tr(
                        lang,
                        "Siap debloat non-root & 1-click restore",
                        "Ready for non-root debloat & 1-click restore"
                    ),
                    info.os_display,
                    info.android_version,
                    info.sdk_int
                ),
                tip: None,
            },
            CompatibilityStatus::Partial => WizardStepMeta {
                index: 3,
                title: tr(lang, "4. Cek Support", "4. Support Check"),
                short_status: tr(lang, "Support (Catatan)", "Partial").into(),
                state: StepState::Warn,
                guidance: format!(
                    "{} — {}",
                    info.os_display,
                    tr(
                        lang,
                        "mendukung debloat dengan catatan MDM/SDK (lihat Device Check).",
                        "supported with MDM/SDK notes (see Device Check)."
                    )
                ),
                tip: None,
            },
            CompatibilityStatus::Unsupported => WizardStepMeta {
                index: 3,
                title: tr(lang, "4. Cek Support", "4. Support Check"),
                short_status: tr(lang, "Terblokir", "Blocked").into(),
                state: StepState::Error,
                guidance: tr(
                    lang,
                    "Akses Package Manager (`pm`) terblokir atau tidak memenuhi syarat.",
                    "Package Manager (`pm`) access is blocked or unsupported.",
                )
                .into(),
                tip: None,
            },
        }
    } else {
        WizardStepMeta {
            index: 3,
            title: tr(lang, "4. Cek Support", "4. Support Check"),
            short_status: tr(lang, "Memindai...", "Scanning...").into(),
            state: StepState::Active,
            guidance: tr(
                lang,
                "Memeriksa SDK, Package Manager, MDM, dan ROM perangkat...",
                "Inspecting SDK, Package Manager, MDM policy, and ROM...",
            )
            .into(),
            tip: None,
        }
    };

    // Step 5: Quick Debloat
    let s5 = if support_ok && packages_scanned {
        let matched = app.wizard_selected_preset_matches();
        if matched.is_empty() {
            WizardStepMeta {
                index: 4,
                title: "5. Quick Debloat",
                short_status: tr(lang, "Bersih ✓", "Clean ✓").into(),
                state: StepState::Done,
                guidance: tr(
                    lang,
                    "Preset terpilih sudah bersih di HP ini. Pilih preset lain atau buka tab Packages.",
                    "Selected preset is already clean on this device. Choose another preset or open Packages.",
                )
                .into(),
                tip: None,
            }
        } else {
            WizardStepMeta {
                index: 4,
                title: "5. Quick Debloat",
                short_status: format!("{} ({})", tr(lang, "Siap", "Ready"), matched.len()),
                state: StepState::Active,
                guidance: format!(
                    "{} ({} {}).",
                    tr(
                        lang,
                        "HP siap didebloat! Pilih preset lalu klik Quick Debloat",
                        "Device ready! Choose a preset and click Quick Debloat"
                    ),
                    matched.len(),
                    tr(lang, "paket cocok", "packages matched")
                ),
                tip: None,
            }
        }
    } else if support_ok {
        WizardStepMeta {
            index: 4,
            title: "5. Quick Debloat",
            short_status: tr(lang, "Scan Paket...", "Scanning...").into(),
            state: StepState::Active,
            guidance: tr(
                lang,
                "Membaca daftar paket terpasang...",
                "Reading installed packages...",
            )
            .into(),
            tip: None,
        }
    } else {
        WizardStepMeta {
            index: 4,
            title: "5. Quick Debloat",
            short_status: tr(lang, "Terkunci", "Locked").into(),
            state: StepState::Pending,
            guidance: tr(
                lang,
                "Lengkapi langkah 1–4 sampai HP siap agar Quick Debloat aktif.",
                "Complete steps 1–4 until your device is ready to unlock Quick Debloat.",
            )
            .into(),
            tip: None,
        }
    };

    let steps = vec![s1, s2, s3, s4, s5];
    let auto_focus = steps
        .iter()
        .position(|s| s.state != StepState::Done)
        .unwrap_or(4);
    (steps, auto_focus)
}

pub fn render(app: &mut Slimdroid, ui: &mut Ui) {
    let c = app.colors();
    let lang = app.settings.language;
    let (steps, auto_focus) = compute_steps(app, lang);
    let focused_idx = app.wizard_focused_step.unwrap_or(auto_focus).min(4);
    let focused = &steps[focused_idx];

    let ready_to_debloat = steps[3].state == StepState::Done || steps[3].state == StepState::Warn;
    let accent_border = if ready_to_debloat {
        c.green_border
    } else if steps.iter().any(|s| s.state == StepState::Error) {
        c.red_border
    } else {
        c.border_strong
    };

    Frame::new()
        .fill(c.bg_wizard)
        .stroke(Stroke::new(1.0, accent_border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            // Row 1: Header + live hotplug badge + collapse toggle
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("QUICK DEBLOAT WIZARD")
                        .size(11.0)
                        .strong()
                        .color(c.accent),
                );
                if ready_to_debloat {
                    badge(
                        ui,
                        tr(lang, "DEVICE SIAP DIDEBLOAT", "DEVICE READY TO DEBLOAT"),
                        c.green,
                        c.green_bg,
                    );
                } else if app.is_busy() {
                    badge(
                        ui,
                        tr(lang, "MEMINDAI...", "SCANNING..."),
                        c.accent,
                        c.blue_bg,
                    );
                } else {
                    badge(
                        ui,
                        &format!("{} {} / 5", tr(lang, "LANGKAH", "STEP"), auto_focus + 1),
                        c.amber,
                        c.amber_bg,
                    );
                }

                if app.settings.auto_watch_usb {
                    ui.add_space(4.0);
                    status_dot(ui, c.green, 2.5);
                    ui.label(
                        RichText::new(tr(lang, "Auto-Detect USB", "USB Live Watch"))
                            .size(10.5)
                            .color(c.muted),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_lbl = if app.wizard_expanded {
                        tr(lang, "Ringkas ▴", "Compact ▴")
                    } else {
                        tr(lang, "Perluas ▾", "Expand ▾")
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(toggle_lbl).size(11.5).color(c.muted))
                                .frame(false),
                        )
                        .clicked()
                    {
                        app.wizard_expanded = !app.wizard_expanded;
                    }
                    if app.wizard_focused_step.is_some()
                        && ui
                            .add(
                                egui::Button::new(RichText::new("Auto").size(11.0).color(c.accent))
                                    .frame(false),
                            )
                            .clicked()
                    {
                        app.wizard_focused_step = None;
                    }
                });
            });

            ui.add_space(8.0);

            // Row 2: 5-step vector stepper
            let total_w = ui.available_width();
            let step_count = steps.len();
            let step_w = (total_w / step_count as f32).max(120.0);
            let stepper_h = 46.0;
            let (stepper_rect, _) =
                ui.allocate_exact_size(Vec2::new(total_w, stepper_h), egui::Sense::hover());

            let circle_r = 12.5;
            let circle_y = stepper_rect.top() + 14.0;

            let painter = ui.painter();
            for (i, step) in steps.iter().enumerate().take(step_count - 1) {
                let x1 = stepper_rect.left() + step_w * (i as f32 + 0.5) + circle_r + 6.0;
                let x2 = stepper_rect.left() + step_w * ((i + 1) as f32 + 0.5) - circle_r - 6.0;
                if x2 > x1 {
                    let line_col = match step.state {
                        StepState::Done => c.green,
                        StepState::Warn => c.amber,
                        StepState::Error => c.red,
                        _ => c.border_strong,
                    };
                    painter.line_segment(
                        [Pos2::new(x1, circle_y), Pos2::new(x2, circle_y)],
                        Stroke::new(2.0, line_col.linear_multiply(0.75)),
                    );
                }
            }

            let mut clicked_step = None;
            for (i, step) in steps.iter().enumerate() {
                let seg_rect = egui::Rect::from_min_size(
                    Pos2::new(stepper_rect.left() + step_w * i as f32, stepper_rect.top()),
                    Vec2::new(step_w, stepper_h),
                );
                let resp = ui.interact(
                    seg_rect,
                    ui.scope_id().with(("wiz_step", i)),
                    egui::Sense::click(),
                );
                if resp.clicked() {
                    clicked_step = Some(i);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                let cx = seg_rect.center().x;
                let is_sel = i == focused_idx;
                paint_step_circle(
                    ui.painter(),
                    &c,
                    Pos2::new(cx, circle_y),
                    circle_r,
                    i + 1,
                    step.state,
                    is_sel || resp.hovered(),
                );

                let title_col = if is_sel {
                    c.text
                } else if step.state == StepState::Done {
                    c.text_secondary
                } else {
                    c.muted
                };
                ui.painter().text(
                    Pos2::new(cx, circle_y + 18.0),
                    egui::Align2::CENTER_TOP,
                    step.title,
                    egui::FontId::proportional(11.5),
                    title_col,
                );
                let status_col = match step.state {
                    StepState::Done => c.green,
                    StepState::Active => c.accent,
                    StepState::Warn => c.amber,
                    StepState::Error => c.red,
                    StepState::Pending => c.muted,
                };
                ui.painter().text(
                    Pos2::new(cx, circle_y + 31.0),
                    egui::Align2::CENTER_TOP,
                    &step.short_status,
                    egui::FontId::proportional(10.5),
                    status_col,
                );
            }

            if let Some(i) = clicked_step {
                app.wizard_focused_step = Some(i);
            }

            // Row 3: Contextual guidance / action launchpad
            if app.wizard_expanded {
                ui.add_space(10.0);
                Frame::new()
                    .fill(c.bg_card_alt)
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        if ready_to_debloat && focused_idx == 4 {
                            render_quick_debloat_launchpad(app, ui, &c, lang);
                        } else {
                            render_step_guidance(app, ui, &c, lang, focused, ready_to_debloat);
                        }
                    });
            }
        });
}

fn render_step_guidance(
    app: &mut Slimdroid,
    ui: &mut Ui,
    c: &ThemeColors,
    lang: Language,
    step: &WizardStepMeta,
    ready_to_debloat: bool,
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(&step.guidance).strong().size(12.5));
            if let Some(tip) = &step.tip {
                ui.add_space(2.0);
                ui.label(RichText::new(tip).size(11.5).color(c.amber));
            }
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = app.is_busy();
            if ready_to_debloat {
                if primary_button(
                    ui,
                    c,
                    tr(lang, "Lanjut ke Quick Debloat →", "Go to Quick Debloat →"),
                    !busy,
                    c.accent_btn,
                )
                .clicked()
                {
                    app.wizard_focused_step = Some(4);
                }
            } else if step.index == 0 && step.state == StepState::Error {
                if primary_button(
                    ui,
                    c,
                    tr(
                        lang,
                        "Download ADB Resmi Otomatis",
                        "Auto-Download Official ADB",
                    ),
                    !busy,
                    c.accent_btn,
                )
                .clicked()
                {
                    app.trigger_download_adb();
                }
                if ui.button(tr(lang, "Atur Manual", "Set Path")).clicked() {
                    app.active_tab = ActiveTab::DeviceCheck;
                }
            } else {
                if primary_button(
                    ui,
                    c,
                    if busy {
                        tr(lang, "Memindai...", "Scanning...")
                    } else {
                        tr(lang, "Cek Koneksi", "Check Connection")
                    },
                    !busy,
                    c.accent_btn,
                )
                .clicked()
                {
                    app.trigger_full_refresh();
                }

                if (step.index == 1 || step.index == 2)
                    && ui
                        .button(tr(lang, "Hubungkan Wi-Fi ADB", "Connect Wi-Fi ADB"))
                        .clicked()
                {
                    app.show_wireless_modal = true;
                }

                if (step.index == 1 || step.index == 2)
                    && ui
                        .button(tr(lang, "Panduan USB per Brand", "USB Guide by Brand"))
                        .clicked()
                {
                    app.show_usb_guide_modal = true;
                }
            }

            if (step.index == 1 || step.index == 2)
                && ready_to_debloat
                && ui
                    .button(tr(lang, "Panduan USB per Brand", "USB Guide"))
                    .clicked()
            {
                app.show_usb_guide_modal = true;
            }

            if step.index == 3
                && app.active_device_info.is_some()
                && ui
                    .button(tr(lang, "Detail Diagnostik", "Diagnostics"))
                    .clicked()
            {
                app.active_tab = ActiveTab::DeviceCheck;
            }
        });
    });
}

fn render_quick_debloat_launchpad(
    app: &mut Slimdroid,
    ui: &mut Ui,
    c: &ThemeColors,
    lang: Language,
) {
    let presets = app.recommended_presets_for_active_device();
    if presets.is_empty() {
        return;
    }

    let current_id = app.wizard_preset_id.clone();
    let active_preset = presets
        .iter()
        .find(|p| p.id == current_id)
        .or_else(|| presets.first())
        .cloned();

    let Some(preset) = active_preset else {
        return;
    };
    app.wizard_preset_id = preset.id.clone();

    let matched_names = app.wizard_selected_preset_matches();
    let match_count = matched_names.len();
    let matched_bytes: u64 = matched_names
        .iter()
        .filter_map(|name| app.packages.iter().find(|p| &p.package_name == name))
        .map(|p| p.apk_size_bytes)
        .sum();
    let busy = app.is_busy();

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr(lang, "Preset Cepat:", "Quick Preset:"))
                .strong()
                .color(c.text_secondary),
        );

        let mut new_preset_id = None;
        egui::ComboBox::from_id_salt("wizard_preset_combo")
            .width(305.0)
            .selected_text(format!(
                "{} ({} {})",
                preset.name,
                match_count,
                tr(lang, "cocok", "matched")
            ))
            .show_ui(ui, |ui| {
                for p in &presets {
                    let cnt = app.cached_preset_matches(&p.id).len();
                    let label = format!("{} ({} {})", p.name, cnt, tr(lang, "cocok", "matched"));
                    if ui.selectable_label(p.id == preset.id, label).clicked() {
                        new_preset_id = Some(p.id.clone());
                    }
                }
            });
        if let Some(id) = new_preset_id {
            app.wizard_preset_id = id;
        }

        if matched_bytes > 0 {
            badge(
                ui,
                &format!("~{}", format_bytes(matched_bytes)),
                c.amber,
                c.amber_bg,
            );
        }

        ui.checkbox(&mut app.dry_run, "Dry Run").on_hover_text(tr(
            lang,
            "Simulasi tanpa menghapus apa pun di HP.",
            "Simulate without modifying anything on the phone.",
        ));

        if app.settings.auto_backup_apk {
            badge(ui, "APK Backup ON", c.green, c.green_bg);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let can_run = !busy && match_count > 0;
            let cta_text = if match_count == 0 {
                tr(lang, "Sudah Bersih ✓", "Already Clean ✓").to_string()
            } else if app.dry_run {
                format!("{} ({match_count})", tr(lang, "Simulasi", "Simulate"))
            } else {
                format!(
                    "Quick Debloat ({match_count} {})",
                    tr(lang, "paket", "pkgs")
                )
            };
            let btn_fill = if match_count == 0 {
                c.green_bg
            } else if app.dry_run {
                c.accent_btn
            } else {
                c.danger_btn
            };

            if primary_button(ui, c, &cta_text, can_run, btn_fill).clicked() {
                app.pending_modal = Some(PendingActionModal {
                    title: format!(
                        "{}: {}",
                        tr(lang, "Konfirmasi Quick Debloat", "Confirm Quick Debloat"),
                        preset.name
                    ),
                    preset_name: Some(preset.name.clone()),
                    action: DebloatAction::UninstallUser0,
                    packages: matched_names.clone(),
                });
            }

            if ui
                .add_enabled(
                    can_run,
                    egui::Button::new(tr(lang, "Review Paket", "Review Packages")),
                )
                .clicked()
            {
                app.selected_packages.clear();
                for p in matched_names {
                    app.selected_packages.insert(p);
                }
                app.package_filter = crate::app::PackageFilter::Selected;
                app.active_tab = ActiveTab::Packages;
            }
        });
    });
}
