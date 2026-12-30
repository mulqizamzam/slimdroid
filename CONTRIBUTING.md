# Contributing to Slimdroid

Thank you for helping make **Slimdroid** safer and more useful for Android users everywhere!

## Ways to Contribute
1. **Add or improve OEM Presets & Safety Rules** (`src/presets.rs`):
   - Found a preinstalled game, ad daemon, or auto-installer on Xiaomi/HyperOS, Samsung, Oppo/Realme, Vivo, Infinix/Tecno/Itel, Motorola, or Nothing?
   - Found a package that causes **bootloops or Force Closes** on a specific Android / ROM version? Please open an issue or PR immediately so we can mark it `SafetyTier::Critical`!
2. **Test on more devices & OS versions**:
   - Run `Slimdroid --check` and share your device compatibility report.
3. **Improve Translations (`src/i18n.rs`) or UI/UX**.

## Safety First Policy
- **Never** mark a package `Safe` or `Recommended` unless verified on real hardware without breaking Settings, Launcher, Package Installer, Permissions, Telephony, or Boot.
- Bootloop-critical packages **must** be added to `KNOWN_DB` with `SafetyTier::Critical` so they are hard-locked regardless of external database updates or imported presets.

## Local Development
```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo run --release
```

## Submitting a Pull Request
1. Fork `https://github.com/mulqizamzam/slimdroid`
2. Create a feature branch (`git checkout -b feat/add-brand-preset`)
3. Add or update unit tests for any safety/parsing changes
4. Open a PR describing the device model and OS version tested
