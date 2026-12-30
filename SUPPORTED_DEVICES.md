# Supported Devices & Compatibility Matrix

**Slimdroid** works on almost any Android device via standard **Android Debug Bridge (ADB)** without root or an unlocked bootloader.

---

## Android Version Requirements

| Feature | Minimum Android | API Level | Notes |
|---|---|---|---|
| Non-root ADB Debloat (`pm uninstall --user 0` / `pm disable-user`) | Android 5.0+ | API 21+ | Works on locked bootloaders |
| 1-Click System App Restore (`cmd package install-existing`) | Android 9.0+ | API 28+ | Restores system apps without factory reset |
| 3rd-Party APK Auto-Backup & 1-Click Restore (`adb pull` / `adb install`) | Android 5.0+ | API 21+ | Supports both base and split APKs |
| Wireless ADB Pairing (`adb pair IP:PORT CODE`) | Android 11+ | API 30+ | No USB data cable required |

---

## Supported Brands & ROM Ecosystems

| Brand / OEM | OS / ROM | Support Level | Built-In Presets | Bootloop-Locked Packages |
|---|---|---|---|---|
| **Xiaomi / Redmi / POCO** | HyperOS 1 / 2 / 3 & MIUI 12–14 | **Verified Hardware** *(Tested on Xiaomi 13T, HyperOS 3 / Android 16)* | `Anti-Game & Auto-Install Killer`, `Xiaomi / HyperOS Safe Clean` | `com.miui.securitycenter`, `com.miui.securityadd`, `com.xiaomi.finddevice`, `com.miui.global.packageinstaller`, `com.xiaomi.ugd`, `com.miui.home`, `com.lbe.security.miui`, `com.mi.globallayout`, `com.miui.daemon`, `com.xiaomi.joyose`, `com.miui.powerkeeper` |
| **Infinix / Tecno / Itel (Transsion)** | XOS / HiOS / itel OS | **Dedicated Preset** | `Infinix / Tecno / Itel (Transsion) Safe Clean` | `com.transsion.XOSLauncher`, `com.transsion.hilauncher`, SystemUI, PackageInstaller |
| **Samsung Galaxy** | One UI 4 / 5 / 6 / 7 | **Dedicated Preset** | `Samsung One UI Safe Clean` | `com.sec.android.app.launcher`, Knox / Samsung Pass (untouched), Play Services |
| **Oppo / Realme / OnePlus** | ColorOS / Realme UI / OxygenOS | **Dedicated Preset** | `Oppo / Realme / ColorOS Safe Clean` | `com.oppo.launcher`, SystemUI, PackageInstaller |
| **Vivo / iQOO** | Funtouch OS / OriginOS | **Dedicated Preset** | `Vivo / iQOO Funtouch OS Safe Clean` | `com.bbk.launcher2`, SystemUI, PackageInstaller |
| **Google Pixel / Android One / AOSP** | Stock Android 9–16 | **Full Support** | `Google & Microsoft Light Clean`, `Universal Games & Partner Bloat` | Play Services, Play Store, SystemUI, Google Authenticator |
| **Motorola / Nothing / CMF** | MyUX / Hello UI / Nothing OS | **Universal + UAD-ng** | Universal presets + **1-Click UAD-ng Sync** (1,500+ community rules) | Core Android Framework, Launcher, PackageInstaller |
| **ASUS / Sony / Huawei / Honor / Nokia / Others** | ZenUI / ROG UI / EMUI / MagicOS / OEM | **Universal + UAD-ng** | Manual Package Manager + Game Auto-Detector + **UAD-ng Sync** | Core Android Framework, Launcher, PackageInstaller |

---

## Tested Hardware Reports

| Device | Model / Codename | ROM / Android | Status | Notes |
|---|---|---|---|---|
| **Xiaomi 13T** | `2306EPN60G` (`aristotle_id`) | HyperOS `OS3.0.301.0.WMFIDXM` (Android 16 / API 36) | Verified Full Support | Dual Apps (User 999) preserved, GetApps auto-installed games detected & cleaned safely |

Want your phone listed here or need a dedicated preset for your brand?
Open a **[New Device / Preset Request](https://github.com/mulqizamzam/slimdroid/issues/new?template=preset_request.md)** and paste the output of `Slimdroid --check`!
