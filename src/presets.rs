use crate::models::{
    KnownPackageMeta, PackageCategory, PackageEntry, Preset, PresetExportFile, SafetyTier,
    is_valid_package_name, is_windows_reserved_filename,
};
use chrono::Local;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

struct RawMeta {
    pkg: &'static str,
    label: &'static str,
    cat: PackageCategory,
    safety: SafetyTier,
    desc: &'static str,
}

const KNOWN_DB: &[RawMeta] = &[
    // ==================== CRITICAL / BOOTLOOP GUARD ====================
    RawMeta {
        pkg: "android",
        label: "Android System Framework",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Inti OS Android. DILARANG dihapus (bootloop).",
    },
    RawMeta {
        pkg: "com.android.systemui",
        label: "System UI",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Antarmuka status bar, notifikasi, lockscreen. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.android.settings",
        label: "Settings",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Pengaturan sistem Android. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.miui.securitycenter",
        label: "Xiaomi Security Center",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "SANGAT KRITIS di MIUI/HyperOS — menghapus ini menyebabkan BOOTLOOP.",
    },
    RawMeta {
        pkg: "com.miui.securityadd",
        label: "MIUI Security Add-on",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Modul pendukung Security Center & App Lock HyperOS. Jangan dihapus.",
    },
    RawMeta {
        pkg: "com.xiaomi.finddevice",
        label: "Xiaomi Find Device",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "SANGAT KRITIS di Xiaomi — menghapus ini memicu BOOTLOOP permanen.",
    },
    RawMeta {
        pkg: "com.miui.home",
        label: "HyperOS / MIUI System Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher & navigasi gesture utama. Menghapus tanpa launcher pengganti menyebabkan sistem macet.",
    },
    RawMeta {
        pkg: "com.miui.global.packageinstaller",
        label: "HyperOS Package Installer",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "SANGAT KRITIS di HyperOS 2/3 — menghapus ini berisiko bootloop & gagal install APK.",
    },
    RawMeta {
        pkg: "com.google.android.packageinstaller",
        label: "Google Package Installer",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Installer APK Android. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.lbe.security.miui",
        label: "MIUI Permission Manager",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Pengelola izin aplikasi HyperOS. Menghapus ini merusak sistem/bootloop.",
    },
    RawMeta {
        pkg: "com.xiaomi.ugd",
        label: "Updatable GPU Driver",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Driver GPU Xiaomi. Menghapus ini merusak grafis & stabilitas perangkat.",
    },
    RawMeta {
        pkg: "com.mi.globallayout",
        label: "MIUI Global Layout",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Konfigurasi layout home screen HyperOS. Berisiko merusak grid launcher.",
    },
    RawMeta {
        pkg: "com.miui.daemon",
        label: "MIUI Daemon",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Berisiko Force Close berulang (Cloud/Settings) pada HyperOS 2 & 3.",
    },
    RawMeta {
        pkg: "com.xiaomi.joyose",
        label: "Xiaomi Joyose",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Mengatur manajemen thermal/performa chipset & layanan SMS di HyperOS.",
    },
    RawMeta {
        pkg: "com.miui.powerkeeper",
        label: "MIUI PowerKeeper",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Pengelola baterai & refresh rate layar. Menghapus bisa merusak pengaturan layar.",
    },
    RawMeta {
        pkg: "com.google.android.gms",
        label: "Google Play Services",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Layanan inti Google (notifikasi, login, banking). DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.android.vending",
        label: "Google Play Store",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Google Play Store utama. Jangan dihapus.",
    },
    RawMeta {
        pkg: "com.google.android.apps.authenticator2",
        label: "Google Authenticator",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Aplikasi 2FA/OTP — diblokir dari penghapusan tidak sengaja demi keamanan akun.",
    },
    RawMeta {
        pkg: "com.sec.android.app.launcher",
        label: "Samsung One UI Home",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher utama Samsung One UI. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.android.launcher",
        label: "System Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher sistem utama. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.transsion.XOSLauncher",
        label: "Infinix XOS Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher utama Infinix XOS. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.transsion.hilauncher",
        label: "Tecno HiOS Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher utama Tecno HiOS. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.oppo.launcher",
        label: "ColorOS System Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher utama Oppo/Realme ColorOS. DILARANG dihapus.",
    },
    RawMeta {
        pkg: "com.bbk.launcher2",
        label: "Vivo System Launcher",
        cat: PackageCategory::SystemCore,
        safety: SafetyTier::Critical,
        desc: "Launcher utama Vivo Funtouch OS. DILARANG dihapus.",
    },
    // ==================== XIAOMI / HYPEROS GAMES & AUTO-INSTALL ====================
    RawMeta {
        pkg: "com.xiaomi.glgm",
        label: "Xiaomi Game Center",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Pusat game bawaan Xiaomi yang menampilkan promo & rekomendasi game.",
    },
    RawMeta {
        pkg: "com.xiaomi.mipicks",
        label: "GetApps (Mi Store)",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Recommended,
        desc: "Toko aplikasi Xiaomi — sumber auto-install game & folder Hot Apps/Games.",
    },
    RawMeta {
        pkg: "com.mi.appfinder",
        label: "Mi App Finder",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Saran aplikasi & game di pencarian global / app drawer HyperOS.",
    },
    RawMeta {
        pkg: "com.mi.globalminusscreen",
        label: "App Vault",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Halaman widget kiri dengan feed iklan, berita & promosi game.",
    },
    RawMeta {
        pkg: "android.autoinstalls.config.Xiaomi.model",
        label: "Play Auto Installs (Xiaomi)",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Stub konfigurasi untuk menginstal aplikasi/game partner secara otomatis.",
    },
    RawMeta {
        pkg: "com.xiaomi.barrage",
        label: "MIUI Barrage",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Notifikasi teks melayang khusus saat bermain game.",
    },
    RawMeta {
        pkg: "com.nebula.mahjongtile",
        label: "Mahjong Tile (Preinstall Game)",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Game puzzle yang terinstal otomatis melalui GetApps.",
    },
    // ==================== XIAOMI / HYPEROS ADS, TELEMETRY & OEM BLOAT ====================
    RawMeta {
        pkg: "com.miui.msa.global",
        label: "MSA (MIUI System Ads)",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Layanan utama penampil iklan di aplikasi bawaan Xiaomi/HyperOS.",
    },
    RawMeta {
        pkg: "com.miui.analytics",
        label: "Xiaomi Analytics",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Layanan telemetry dan pengumpulan data iklan di background.",
    },
    RawMeta {
        pkg: "com.miui.android.fashiongallery",
        label: "Wallpaper Carousel (Glance)",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Carousel iklan, berita & promosi game di layar kunci (lockscreen).",
    },
    RawMeta {
        pkg: "com.miui.videoplayer",
        label: "Mi Video",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Pemutar video bawaan Xiaomi yang sering mengirim notifikasi iklan.",
    },
    RawMeta {
        pkg: "com.miui.yellowpage",
        label: "Xiaomi Yellow Page",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Direktori nomor/caller ID China yang tidak relevan di luar China.",
    },
    RawMeta {
        pkg: "com.miui.bugreport",
        label: "Mi Bug Report",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Pengirim laporan bug & log diagnostik ke server Xiaomi.",
    },
    RawMeta {
        pkg: "com.miui.miservice",
        label: "Services & Feedback",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi umpan balik & bantuan layanan Xiaomi.",
    },
    RawMeta {
        pkg: "com.xiaomi.payment",
        label: "Mi Coin / Payment",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Layanan pembayaran Mi Coin untuk tema/store Xiaomi.",
    },
    RawMeta {
        pkg: "com.miui.tsmclient",
        label: "Mi Wallet / Transit CN",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Layanan kartu transportasi NFC khusus China (aman untuk NFC biasa).",
    },
    RawMeta {
        pkg: "com.miui.vsimcore",
        label: "Mi Roaming (vSIM)",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Layanan roaming virtual SIM bawaan Xiaomi.",
    },
    RawMeta {
        pkg: "com.mi.healthglobal",
        label: "Mi Health (System Stub)",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Recommended,
        desc: "Stub kesehatan bawaan (terpisah dari Mi Fitness / com.xiaomi.wearable).",
    },
    RawMeta {
        pkg: "com.miui.hybrid",
        label: "Quick Apps Service Framework",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Framework aplikasi instan Xiaomi untuk iklan/game tanpa install.",
    },
    RawMeta {
        pkg: "com.miui.hybrid.accessory",
        label: "Quick Apps Accessory",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Komponen pendukung Quick Apps Xiaomi.",
    },
    RawMeta {
        pkg: "com.miui.player",
        label: "Mi Music",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Pemutar musik bawaan Xiaomi. Cek apakah Anda masih sering memakainya.",
    },
    RawMeta {
        pkg: "com.mi.globalbrowser",
        label: "Mi Browser",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Browser bawaan Xiaomi. Hapus hanya jika sudah pakai Chrome/Firefox.",
    },
    RawMeta {
        pkg: "cn.wps.xiaomi.abroad.lite",
        label: "Mi Doc Viewer (WPS Lite)",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Penampil dokumen PDF/Office bawaan Xiaomi. Pastikan ada pengganti sebelum hapus.",
    },
    RawMeta {
        pkg: "com.miui.cleaner",
        label: "Xiaomi Cleaner",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Pembersih cache bawaan (terintegrasi di tombol Cleaner Security).",
    },
    RawMeta {
        pkg: "com.xiaomi.discover",
        label: "System Apps Updater",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Caution,
        desc: "Pembaru aplikasi sistem Xiaomi. Hapus hanya jika tidak ingin update app bawaan.",
    },
    RawMeta {
        pkg: "com.miui.cloudbackup",
        label: "Xiaomi Cloud Backup",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Backup ke Xiaomi Cloud. Hapus jika hanya memakai Google Backup.",
    },
    RawMeta {
        pkg: "com.miui.micloudsync",
        label: "Xiaomi Cloud Sync",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Sinkronisasi Xiaomi Cloud.",
    },
    RawMeta {
        pkg: "com.miui.compass",
        label: "Xiaomi Compass",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Aplikasi kompas bawaan Xiaomi.",
    },
    RawMeta {
        pkg: "com.xiaomi.midrop",
        label: "ShareMe (Mi Drop)",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Aplikasi transfer file Wi-Fi buatan Xiaomi.",
    },
    RawMeta {
        pkg: "com.xiaomi.scanner",
        label: "Xiaomi Scanner",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Caution,
        desc: "Pemindai QR & dokumen bawaan Xiaomi.",
    },
    // ==================== TRANSSION (INFINIX / TECNO / ITEL) BLOAT ====================
    RawMeta {
        pkg: "com.transsion.aha.games",
        label: "AHA Games (Transsion)",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Pusat game promosi & auto-install game di Infinix/Tecno/Itel.",
    },
    RawMeta {
        pkg: "com.transsion.phoenix",
        label: "Phoenix Browser",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Browser bawaan Infinix/Tecno yang agresif mengirim notifikasi iklan.",
    },
    RawMeta {
        pkg: "com.transsion.sk",
        label: "Palm Store (Transsion)",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Recommended,
        desc: "Toko aplikasi bawaan Transsion (sumber folder Hot Apps & Hot Games).",
    },
    RawMeta {
        pkg: "com.transsion.carlcare",
        label: "Carlcare",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi layanan purna jual & promo Transsion.",
    },
    RawMeta {
        pkg: "com.transsion.wezone",
        label: "WeZone",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Layanan game multiplayer/promo bawaan Transsion.",
    },
    RawMeta {
        pkg: "com.transsion.hiparty",
        label: "HiParty",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi party music bawaan Tecno/Infinix.",
    },
    RawMeta {
        pkg: "com.transsion.aivoiceassistant",
        label: "Folax / Ella Voice Assistant",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Recommended,
        desc: "Asisten suara bawaan Infinix/Tecno.",
    },
    RawMeta {
        pkg: "com.transsion.magicshow",
        label: "Magic Show / Visha",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi hiburan/video promosi bawaan Transsion.",
    },
    RawMeta {
        pkg: "com.transsion.boomplay",
        label: "Boomplay Music",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi streaming musik preinstall Transsion.",
    },
    RawMeta {
        pkg: "com.afmobi.boomplayer",
        label: "Boomplay (Preinstall)",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi musik preinstall Transsion.",
    },
    // ==================== UNIVERSAL PARTNER & ADS BLOAT ====================
    RawMeta {
        pkg: "com.amazon.appmanager",
        label: "Amazon App Manager",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Installer preinstall Amazon di background.",
    },
    RawMeta {
        pkg: "com.amazon.mShop.android.shopping",
        label: "Amazon Shopping (Preinstall)",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi belanja Amazon bawaan pabrik.",
    },
    RawMeta {
        pkg: "com.facebook.services",
        label: "Meta Services",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Layanan preinstall/update background Meta (aman untuk FB/IG/WhatsApp).",
    },
    RawMeta {
        pkg: "com.facebook.appmanager",
        label: "Meta App Manager",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Pengelola instalasi background Meta (aman untuk FB/IG/WhatsApp).",
    },
    RawMeta {
        pkg: "com.facebook.system",
        label: "Meta App Installer",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Installer sistem Meta di background (aman untuk FB/IG/WhatsApp).",
    },
    RawMeta {
        pkg: "com.ironsrc.aura.tmo",
        label: "IronSource Aura AppCloud",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Penginstal game/aplikasi promosi otomatis (AppCloud).",
    },
    RawMeta {
        pkg: "com.aura.oobe.samsung",
        label: "Samsung AppCloud (Aura)",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Penginstal game/aplikasi promosi otomatis di perangkat Samsung.",
    },
    RawMeta {
        pkg: "com.aura.oobe.samsung.gl",
        label: "Samsung AppCloud Global",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Penginstal game/aplikasi promosi otomatis global.",
    },
    RawMeta {
        pkg: "com.dti.folderlauncher",
        label: "Mobile Services Manager / AppFlash",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Safe,
        desc: "Promosi game & auto-install aplikasi operator/partner.",
    },
    // ==================== GOOGLE & MICROSOFT OPTIONAL ====================
    RawMeta {
        pkg: "com.microsoft.appmanager",
        label: "Link to Windows",
        cat: PackageCategory::MicrosoftOptional,
        safety: SafetyTier::Recommended,
        desc: "Sinkronisasi HP ke PC Windows (tidak diperlukan jika memakai Mac/Linux).",
    },
    RawMeta {
        pkg: "com.microsoft.deviceintegrationservice",
        label: "Microsoft Device Integration",
        cat: PackageCategory::MicrosoftOptional,
        safety: SafetyTier::Recommended,
        desc: "Layanan pendukung Link to Windows.",
    },
    RawMeta {
        pkg: "com.microsoftsdk.crossdeviceservicebroker",
        label: "Microsoft Cross-Device Broker",
        cat: PackageCategory::MicrosoftOptional,
        safety: SafetyTier::Recommended,
        desc: "Broker latar belakang Link to Windows.",
    },
    RawMeta {
        pkg: "com.google.android.videos",
        label: "Google TV",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Aplikasi film & TV Google bawaan.",
    },
    RawMeta {
        pkg: "com.google.android.apps.youtube.music",
        label: "YouTube Music",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Layanan streaming musik YouTube bawaan.",
    },
    RawMeta {
        pkg: "com.google.android.apps.subscriptions.red",
        label: "Google One",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Aplikasi manajemen langganan penyimpanan Google One.",
    },
    RawMeta {
        pkg: "com.google.android.apps.wellbeing",
        label: "Digital Wellbeing",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Recommended,
        desc: "Pemantau durasi penggunaan layar Google.",
    },
    RawMeta {
        pkg: "com.google.android.projection.gearhead",
        label: "Android Auto",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Caution,
        desc: "Koneksi ke head unit mobil. Jangan hapus jika memakai Android Auto.",
    },
    RawMeta {
        pkg: "com.google.android.apps.tachyon",
        label: "Google Meet",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Caution,
        desc: "Aplikasi video call Google Meet.",
    },
    RawMeta {
        pkg: "com.google.android.feedback",
        label: "Google Feedback Agent",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Pengirim feedback error ke Google.",
    },
    RawMeta {
        pkg: "com.android.dreams.basic",
        label: "Basic Daydreams",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Screensaver bawaan Android.",
    },
    RawMeta {
        pkg: "com.android.dreams.phototable",
        label: "Photo Screensavers",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Screensaver galeri foto bawaan.",
    },
    RawMeta {
        pkg: "com.android.bookmarkprovider",
        label: "Bookmark Provider",
        cat: PackageCategory::GoogleOptional,
        safety: SafetyTier::Safe,
        desc: "Penyedia bookmark bawaan browser lama.",
    },
    RawMeta {
        pkg: "com.android.providers.partnerbookmarks",
        label: "Partner Bookmarks",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Bookmark promosi partner pabrikan/operator.",
    },
    // ==================== SAMSUNG ONE UI BLOAT ====================
    RawMeta {
        pkg: "com.samsung.android.game.gamehome",
        label: "Samsung Gaming Hub",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Launcher & promosi game bawaan Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.android.app.spage",
        label: "Samsung Free",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Feed berita, game instan & iklan di layar kiri Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.android.bixby.agent",
        label: "Bixby Voice",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Recommended,
        desc: "Asisten suara Bixby bawaan Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.android.arzone",
        label: "Samsung AR Zone",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi AR Emoji/Doodle bawaan Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.sree",
        label: "Samsung Global Goals",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi donasi iklan bawaan Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.android.kidsinstaller",
        label: "Samsung Kids Installer",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Installer mode anak Samsung.",
    },
    RawMeta {
        pkg: "com.samsung.android.app.tips",
        label: "Samsung Tips",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Tips & promosi fitur Samsung.",
    },
    // ==================== OPPO / REALME / COLOROS BLOAT ====================
    RawMeta {
        pkg: "com.heytap.market",
        label: "App Market (HeyTap)",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Recommended,
        desc: "Toko aplikasi Oppo/Realme yang sering mendorong auto-install game.",
    },
    RawMeta {
        pkg: "com.nearme.gamecenter",
        label: "Game Center (ColorOS)",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Pusat game & promosi game bawaan Oppo/Realme.",
    },
    RawMeta {
        pkg: "com.oplus.games",
        label: "OPlus Games",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Hub game bawaan ColorOS/OxygenOS.",
    },
    RawMeta {
        pkg: "com.heytap.browser",
        label: "HeyTap Browser",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Browser bawaan ColorOS dengan notifikasi iklan.",
    },
    RawMeta {
        pkg: "com.glance.internet",
        label: "Glance for Realme/Oppo",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Iklan & berita layar kunci Glance.",
    },
    RawMeta {
        pkg: "com.finshell.fin",
        label: "FinShell Pay",
        cat: PackageCategory::PartnerBloat,
        safety: SafetyTier::Safe,
        desc: "Aplikasi keuangan partner bawaan Oppo/Realme.",
    },
    // ==================== VIVO FUNTOUCH OS BLOAT ====================
    RawMeta {
        pkg: "com.vivo.appstore",
        label: "V-Appstore",
        cat: PackageCategory::StoreAndAutoInstall,
        safety: SafetyTier::Recommended,
        desc: "Toko aplikasi Vivo yang mendorong folder Hot Games/Apps.",
    },
    RawMeta {
        pkg: "com.vivo.game",
        label: "Vivo Game Center",
        cat: PackageCategory::Game,
        safety: SafetyTier::Safe,
        desc: "Pusat game bawaan Vivo.",
    },
    RawMeta {
        pkg: "com.vivo.browser",
        label: "Vivo Browser",
        cat: PackageCategory::OemBloat,
        safety: SafetyTier::Safe,
        desc: "Browser bawaan Vivo.",
    },
    RawMeta {
        pkg: "com.vivo.globalsearch",
        label: "Vivo Global Search",
        cat: PackageCategory::AdsAndTelemetry,
        safety: SafetyTier::Safe,
        desc: "Pencarian global dengan saran iklan & game.",
    },
];

pub fn lookup_package_meta(package_name: &str) -> Option<KnownPackageMeta> {
    KNOWN_DB
        .iter()
        .find(|m| m.pkg == package_name)
        .map(|m| KnownPackageMeta {
            package_name: m.pkg.to_string(),
            label: m.label.to_string(),
            category: m.cat,
            safety: m.safety,
            description: m.desc.to_string(),
            from_uad: false,
        })
}

/// Priority lookup:
/// 1. Slimdroid built-in Critical locks ALWAYS win (cannot be overridden by external JSON).
/// 2. Slimdroid built-in curated rules.
/// 3. Optional community UAD-ng database (1,500+ packages).
pub fn lookup_package_meta_with_uad(
    package_name: &str,
    uad_db: &HashMap<String, KnownPackageMeta>,
) -> Option<KnownPackageMeta> {
    if let Some(builtin) = lookup_package_meta(package_name) {
        return Some(builtin);
    }
    uad_db.get(package_name).cloned()
}

pub fn detect_auto_game_or_bloat(
    pkg: &str,
    is_system: bool,
    is_game_flag: bool,
    installer: Option<&str>,
) -> Option<String> {
    if let Some(meta) = lookup_package_meta(pkg)
        && meta.safety == SafetyTier::Critical
    {
        return None;
    }

    let lower = pkg.to_lowercase();
    let oem_store_installers = [
        "com.xiaomi.mipicks",
        "com.xiaomi.glgm",
        "com.heytap.market",
        "com.vivo.appstore",
        "com.transsion.sk",
        "com.transsion.aha.games",
        "com.aura.oobe",
        "com.ironsrc.aura",
    ];

    if !is_system {
        if let Some(inst) = installer {
            let is_oem_store = oem_store_installers.iter().any(|s| inst.starts_with(s));
            let is_oem_util = lower.starts_with("com.miui.")
                || lower.starts_with("com.xiaomi.")
                || lower.starts_with("com.android.");
            if is_oem_store && !is_oem_util {
                return Some(format!(
                    "Auto-installed via {inst} (game / partner bloat candidate)"
                ));
            }
        }
        if is_game_flag {
            return Some("Android GAME flag detected (IS_GAME / category=GAME)".to_string());
        }
        let game_hints = [
            "mahjong",
            "solitaire",
            "blockblast",
            "candycrush",
            "bubbleshooter",
            "slot",
            "casino",
            "domino",
            "ludo",
            "puzzle.tile",
            "royalmatch",
            "woodoku",
            "merge",
            "subwaysurf",
            "freefire",
            "mobile.legends",
        ];
        if game_hints.iter().any(|kw| lower.contains(kw)) {
            return Some("Game package pattern detected".to_string());
        }
    }
    None
}

pub fn builtin_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "xiaomi_antigame".into(),
            name: "Anti-Game & Auto-Install Killer".into(),
            subtitle: "Xiaomi / Redmi / POCO (HyperOS & MIUI)".into(),
            description: "Removes auto-installed games (e.g. Mahjong Tile from GetApps), Game Center, GetApps, App Finder, App Vault, Play Auto Installs, and MIUI Barrage.".into(),
            target_brands: vec!["xiaomi".into()],
            packages: vec![
                "com.xiaomi.glgm".into(),
                "com.xiaomi.mipicks".into(),
                "com.mi.appfinder".into(),
                "com.mi.globalminusscreen".into(),
                "android.autoinstalls.config.Xiaomi.model".into(),
                "com.xiaomi.barrage".into(),
                "com.miui.hybrid".into(),
                "com.miui.hybrid.accessory".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "xiaomi_safe_clean".into(),
            name: "Xiaomi / HyperOS Safe Clean (Recommended)".into(),
            subtitle: "Full safe cleanup — Games, MSA Ads, Analytics, Wallpaper Carousel".into(),
            description: "Cleans game promoters, MSA system ads, Analytics, Wallpaper Carousel/Glance, Mi Video, Yellow Page, Bug Report, Mi Payment/TSM/vSIM, Amazon AppManager, and Meta Services. 100% safe on HyperOS 2 & 3.".into(),
            target_brands: vec!["xiaomi".into()],
            packages: vec![
                "com.xiaomi.glgm".into(),
                "com.xiaomi.mipicks".into(),
                "com.mi.appfinder".into(),
                "com.mi.globalminusscreen".into(),
                "android.autoinstalls.config.Xiaomi.model".into(),
                "com.xiaomi.barrage".into(),
                "com.miui.hybrid".into(),
                "com.miui.hybrid.accessory".into(),
                "com.miui.msa.global".into(),
                "com.miui.analytics".into(),
                "com.miui.android.fashiongallery".into(),
                "com.miui.videoplayer".into(),
                "com.miui.yellowpage".into(),
                "com.miui.bugreport".into(),
                "com.miui.miservice".into(),
                "com.xiaomi.payment".into(),
                "com.miui.tsmclient".into(),
                "com.miui.vsimcore".into(),
                "com.mi.healthglobal".into(),
                "com.amazon.appmanager".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "transsion_safe".into(),
            name: "Infinix / Tecno / Itel (Transsion) Safe Clean".into(),
            subtitle: "XOS / HiOS — AHA Games, Phoenix Browser, Palm Store, Carlcare".into(),
            description: "Cleans aggressive ad browsers, AHA Games, Palm Store auto-installers, Boomplay, and partner bloat on Infinix, Tecno, and Itel devices while protecting XOS/HiOS launchers.".into(),
            target_brands: vec!["transsion".into()],
            packages: vec![
                "com.transsion.aha.games".into(),
                "com.transsion.phoenix".into(),
                "com.transsion.sk".into(),
                "com.transsion.carlcare".into(),
                "com.transsion.wezone".into(),
                "com.transsion.hiparty".into(),
                "com.transsion.aivoiceassistant".into(),
                "com.transsion.magicshow".into(),
                "com.transsion.boomplay".into(),
                "com.afmobi.boomplayer".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "google_ms_light".into(),
            name: "Google & Microsoft Light Clean".into(),
            subtitle: "All Android — Link to Windows, Google TV, YT Music, Google One".into(),
            description: "Removes rarely used Google & Microsoft preinstalls without touching Play Store, Play Services, Gmail, Maps, or YouTube.".into(),
            target_brands: vec!["all".into()],
            packages: vec![
                "com.microsoft.appmanager".into(),
                "com.microsoft.deviceintegrationservice".into(),
                "com.microsoftsdk.crossdeviceservicebroker".into(),
                "com.google.android.videos".into(),
                "com.google.android.apps.youtube.music".into(),
                "com.google.android.apps.subscriptions.red".into(),
                "com.google.android.apps.wellbeing".into(),
                "com.google.android.feedback".into(),
                "com.android.dreams.basic".into(),
                "com.android.dreams.phototable".into(),
                "com.android.bookmarkprovider".into(),
                "com.android.providers.partnerbookmarks".into(),
            ],
            include_auto_detected_games: false,
            is_custom: false,
        },
        Preset {
            id: "universal_games_partner".into(),
            name: "Universal Games & Partner Bloat".into(),
            subtitle: "Multi-Brand — Auto-detect games + Meta/Amazon/AppCloud".into(),
            description: "Works on any Android brand: removes detected games plus Meta background installers, Amazon bloat, IronSource/Aura AppCloud, and partner bookmarks.".into(),
            target_brands: vec!["all".into()],
            packages: vec![
                "com.amazon.appmanager".into(),
                "com.amazon.mShop.android.shopping".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
                "com.ironsrc.aura.tmo".into(),
                "com.aura.oobe.samsung".into(),
                "com.aura.oobe.samsung.gl".into(),
                "com.dti.folderlauncher".into(),
                "com.android.providers.partnerbookmarks".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "samsung_safe".into(),
            name: "Samsung One UI Safe Clean".into(),
            subtitle: "Samsung Galaxy — Gaming Hub, Samsung Free, Bixby, AR Zone, AppCloud".into(),
            description: "Safely removes Samsung Galaxy bloatware without touching Knox, Samsung Pass, or One UI essentials.".into(),
            target_brands: vec!["samsung".into()],
            packages: vec![
                "com.samsung.android.game.gamehome".into(),
                "com.samsung.android.app.spage".into(),
                "com.samsung.android.bixby.agent".into(),
                "com.samsung.android.arzone".into(),
                "com.samsung.sree".into(),
                "com.samsung.android.kidsinstaller".into(),
                "com.samsung.android.app.tips".into(),
                "com.aura.oobe.samsung".into(),
                "com.aura.oobe.samsung.gl".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "coloros_safe".into(),
            name: "Oppo / Realme / ColorOS Safe Clean".into(),
            subtitle: "ColorOS / Realme UI — App Market, Game Center, Glance, FinShell".into(),
            description: "Stops game auto-installs and lockscreen Glance ads on Oppo, Realme, and OnePlus ColorOS devices.".into(),
            target_brands: vec!["oppo".into()],
            packages: vec![
                "com.heytap.market".into(),
                "com.nearme.gamecenter".into(),
                "com.oplus.games".into(),
                "com.heytap.browser".into(),
                "com.glance.internet".into(),
                "com.finshell.fin".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
        Preset {
            id: "vivo_safe".into(),
            name: "Vivo / iQOO Funtouch OS Safe Clean".into(),
            subtitle: "Funtouch OS — V-Appstore, Game Center, Vivo Browser, Global Search".into(),
            description: "Cleans V-Appstore game promos and preinstalled OEM bloat on Vivo & iQOO devices.".into(),
            target_brands: vec!["vivo".into()],
            packages: vec![
                "com.vivo.appstore".into(),
                "com.vivo.game".into(),
                "com.vivo.browser".into(),
                "com.vivo.globalsearch".into(),
                "com.facebook.services".into(),
                "com.facebook.appmanager".into(),
                "com.facebook.system".into(),
            ],
            include_auto_detected_games: true,
            is_custom: false,
        },
    ]
}

/// Resolves which installed packages a preset would act on, dropping packages
/// the user explicitly protected. Skipped packages are simply omitted from the
/// plan; the bootloop guard remains authoritative.
pub fn resolve_preset_matches_excluding<'a>(
    preset: &Preset,
    installed: &'a [PackageEntry],
    protected: &[String],
) -> Vec<&'a PackageEntry> {
    let mut matched = Vec::new();
    for entry in installed {
        if !entry.is_installed_u0 || entry.effective_safety().is_blocked() {
            continue;
        }
        if protected.iter().any(|p| p == &entry.package_name) {
            continue;
        }
        let explicitly_listed = preset.packages.iter().any(|p| p == &entry.package_name);
        let auto_game = preset.include_auto_detected_games && entry.is_game_detected();

        if explicitly_listed || auto_game {
            matched.push(entry);
        }
    }
    matched
}

pub fn export_preset_to_dir(preset: &Preset, dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Gagal membuat folder export preset: {e}"))?;
    let slug: String = preset
        .name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .take(64)
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let slug = if slug.is_empty() {
        "custom".to_string()
    } else if is_windows_reserved_filename(&slug) {
        format!("_{slug}")
    } else {
        slug
    };
    let filename = unique_preset_filename(dir, &format!("slimdroid_preset_{slug}"));
    let path = dir.join(filename);
    let wrapper = PresetExportFile {
        format: "slimdroid-preset-v1".into(),
        app: "Slimdroid".into(),
        exported_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        preset: preset.clone(),
    };
    let json = serde_json::to_string_pretty(&wrapper)
        .map_err(|e| format!("Gagal serialize preset: {e}"))?;
    // Write to a sibling temp file and rename, so an interrupted export never
    // leaves a truncated preset a user might later share.
    let tmp = path.with_extension("json.tmp");
    if let Err(e) = fs::write(&tmp, &json).and_then(|_| fs::rename(&tmp, &path)) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Gagal menulis file preset: {e}"));
    }
    Ok(path)
}

/// Picks `<base>.json`, or `<base>_2.json`, `<base>_3.json`, ... when a
/// previously exported preset already uses that name. Exporting two presets
/// that share a name must not silently overwrite the first file.
fn unique_preset_filename(dir: &Path, base: &str) -> String {
    let first = format!("{base}.json");
    if !dir.join(&first).exists() {
        return first;
    }
    for n in 2..=999 {
        let candidate = format!("{base}_{n}.json");
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    first
}

/// Imports either a `PresetExportFile` wrapper or a bare `Preset` JSON file.
/// Automatically strips any critical bootloop packages for safety.
pub fn import_preset_from_file(path: &Path) -> Result<Preset, String> {
    const MAX_PRESET_FILE_BYTES: u64 = 2 * 1024 * 1024;
    const MAX_PRESET_PACKAGES: usize = 2000;
    let meta =
        fs::metadata(path).map_err(|e| format!("Gagal membaca file {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("Path preset bukan file biasa: {}", path.display()));
    }
    if meta.len() > MAX_PRESET_FILE_BYTES {
        return Err("File preset terlalu besar (maksimal 2 MB).".into());
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Gagal membaca file {}: {e}", path.display()))?;

    let mut preset: Preset = if let Ok(wrapped) = serde_json::from_str::<PresetExportFile>(&raw) {
        wrapped.preset
    } else {
        serde_json::from_str::<Preset>(&raw)
            .map_err(|e| format!("Format JSON preset tidak valid: {e}"))?
    };

    // Security sanitize: accept only well-formed package names and strip any
    // critical bootloop package, regardless of who authored the JSON.
    // Deduplicate so a hostile file cannot inflate the list.
    let mut seen: HashMap<String, ()> = HashMap::new();
    preset.packages.retain(|pkg| {
        let ok = is_valid_package_name(pkg)
            && !lookup_package_meta(pkg)
                .map(|m| m.safety.is_blocked())
                .unwrap_or(false);
        ok && seen.insert(pkg.clone(), ()).is_none()
    });
    preset.packages.truncate(MAX_PRESET_PACKAGES);
    preset.name = preset.name.trim().chars().take(120).collect();
    if preset.name.is_empty() {
        preset.name = "Imported Preset".into();
    }
    preset.subtitle = preset.subtitle.trim().chars().take(200).collect();
    preset.description = preset.description.trim().chars().take(2000).collect();
    preset.target_brands.retain(|b| {
        !b.trim().is_empty()
            && b.len() <= 40
            && b.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    });
    preset.is_custom = true;
    preset.id = format!(
        "imported_{}_{}",
        preset
            .name
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(16)
            .collect::<String>(),
        Local::now().format("%H%M%S")
    );
    Ok(preset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_packages_are_always_blocked_even_with_uad() {
        let mut fake_uad = HashMap::new();
        fake_uad.insert(
            "com.miui.securitycenter".to_string(),
            KnownPackageMeta {
                package_name: "com.miui.securitycenter".into(),
                label: "Bad Override".into(),
                category: PackageCategory::OemBloat,
                safety: SafetyTier::Safe,
                description: "Attempted downgrade".into(),
                from_uad: true,
            },
        );
        let meta = lookup_package_meta_with_uad("com.miui.securitycenter", &fake_uad).unwrap();
        assert!(meta.safety.is_blocked());
        assert!(!meta.from_uad);
    }

    #[test]
    fn transsion_launchers_blocked_and_aha_games_safe() {
        assert!(
            lookup_package_meta("com.transsion.XOSLauncher")
                .unwrap()
                .safety
                .is_blocked()
        );
        assert_eq!(
            lookup_package_meta("com.transsion.aha.games")
                .unwrap()
                .safety,
            SafetyTier::Safe
        );
    }

    #[test]
    fn detects_getapps_and_palmstore_auto_installed_games() {
        assert!(
            detect_auto_game_or_bloat(
                "com.nebula.mahjongtile",
                false,
                false,
                Some("com.xiaomi.mipicks")
            )
            .is_some()
        );
        assert!(
            detect_auto_game_or_bloat(
                "com.some.casino.app",
                false,
                false,
                Some("com.transsion.sk")
            )
            .is_some()
        );
        assert!(
            detect_auto_game_or_bloat(
                "com.miui.weather2",
                false,
                false,
                Some("com.xiaomi.mipicks")
            )
            .is_none()
        );
    }

    #[test]
    fn preset_export_and_import_sanitizes_critical_packages() {
        let tmp_dir = std::env::temp_dir().join("slimdroid_test_presets");
        let unsafe_preset = Preset {
            id: "test".into(),
            name: "Community Test".into(),
            subtitle: "Sub".into(),
            description: "Desc".into(),
            target_brands: vec!["all".into()],
            packages: vec!["com.miui.securitycenter".into(), "com.xiaomi.glgm".into()],
            include_auto_detected_games: false,
            is_custom: true,
        };
        let exported = export_preset_to_dir(&unsafe_preset, &tmp_dir).unwrap();
        let imported = import_preset_from_file(&exported).unwrap();
        assert_eq!(imported.packages, vec!["com.xiaomi.glgm".to_string()]);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn import_preset_rejects_shell_metacharacters_and_dedupes() {
        let tmp = std::env::temp_dir().join("slimdroid_test_preset_bad");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let bad = Preset {
            id: "bad".into(),
            name: "  Evil\nPreset  ".into(),
            subtitle: "s".into(),
            description: "d".into(),
            target_brands: vec!["all".into(), "bad brand".into()],
            packages: vec![
                "com.xiaomi.glgm".into(),
                "com.xiaomi.glgm".into(),
                "com.demo.app; rm -rf /sdcard".into(),
                "com.miui.securitycenter".into(),
            ],
            include_auto_detected_games: false,
            is_custom: true,
        };
        let path = tmp.join("preset.json");
        fs::write(&path, serde_json::to_string(&bad).unwrap()).unwrap();
        let imported = import_preset_from_file(&path).unwrap();
        assert_eq!(imported.packages, vec!["com.xiaomi.glgm".to_string()]);
        assert_eq!(imported.name, "Evil\nPreset");
        assert_eq!(imported.target_brands, vec!["all".to_string()]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn exporting_a_preset_twice_keeps_both_files() {
        let tmp = std::env::temp_dir().join("slimdroid_test_preset_twice");
        let _ = fs::remove_dir_all(&tmp);
        let preset = Preset {
            id: "x".into(),
            name: "Shared Clean".into(),
            subtitle: String::new(),
            description: String::new(),
            target_brands: vec!["all".into()],
            packages: vec!["com.demo.app".into()],
            include_auto_detected_games: false,
            is_custom: true,
        };
        let first = export_preset_to_dir(&preset, &tmp).unwrap();
        let second = export_preset_to_dir(&preset, &tmp).unwrap();
        assert_ne!(first, second, "second export must not overwrite the first");
        assert_eq!(
            first.file_name().unwrap(),
            "slimdroid_preset_shared_clean.json"
        );
        assert_eq!(
            second.file_name().unwrap(),
            "slimdroid_preset_shared_clean_2.json"
        );
        assert!(first.is_file() && second.is_file());
        assert!(
            !tmp.join("slimdroid_preset_shared_clean.json.tmp").exists(),
            "temp file must be renamed away"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn export_preset_with_blank_or_reserved_name_stays_inside_dir() {
        let tmp = std::env::temp_dir().join("slimdroid_test_preset_names");
        let _ = fs::remove_dir_all(&tmp);
        let blank = Preset {
            id: "x".into(),
            name: "   ".into(),
            subtitle: String::new(),
            description: String::new(),
            target_brands: vec!["all".into()],
            packages: vec![],
            include_auto_detected_games: false,
            is_custom: true,
        };
        let path = export_preset_to_dir(&blank, &tmp).unwrap();
        assert_eq!(path.parent(), Some(tmp.as_path()));
        assert_eq!(path.file_name().unwrap(), "slimdroid_preset_custom.json");

        let mut reserved = blank.clone();
        reserved.name = "con".into();
        let path2 = export_preset_to_dir(&reserved, &tmp).unwrap();
        assert_eq!(path2.file_name().unwrap(), "slimdroid_preset__con.json");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_preset_excludes_user_protected_packages() {
        let entry = |name: &str, system: bool| PackageEntry {
            package_name: name.to_string(),
            apk_path: format!("/data/app/{name}/base.apk"),
            apk_size_bytes: 1,
            is_system: system,
            is_installed_u0: true,
            is_disabled: false,
            installer: None,
            first_install_time: None,
            last_used: None,
            launch_count: 0,
            is_game_flag: false,
            known_meta: None,
            auto_flag_reason: None,
        };
        let installed = vec![
            entry("com.xiaomi.glgm", true),
            entry("com.demo.app1", false),
            entry("com.demo.app2", false),
        ];
        let preset = Preset {
            id: "p".into(),
            name: "P".into(),
            subtitle: String::new(),
            description: String::new(),
            target_brands: vec!["all".into()],
            packages: vec![
                "com.xiaomi.glgm".into(),
                "com.demo.app1".into(),
                "com.demo.app2".into(),
            ],
            include_auto_detected_games: false,
            is_custom: true,
        };
        let all = resolve_preset_matches_excluding(&preset, &installed, &[]);
        assert_eq!(all.len(), 3);

        let protected = vec!["com.demo.app1".to_string()];
        let filtered = resolve_preset_matches_excluding(&preset, &installed, &protected);
        let names: Vec<&str> = filtered.iter().map(|e| e.package_name.as_str()).collect();
        assert_eq!(names, vec!["com.xiaomi.glgm", "com.demo.app2"]);
    }
}
