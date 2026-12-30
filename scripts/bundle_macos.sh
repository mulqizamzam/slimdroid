#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Slimdroid"
BUNDLE_DIR="$ROOT_DIR/dist/$APP_NAME.app"
BIN_PATH="$ROOT_DIR/target/release/$APP_NAME"
CARGO_BIN="${CARGO:-$HOME/.cargo/bin/cargo}"

echo "==> Building release binary ($APP_NAME)..."
"$CARGO_BIN" build --release --offline --manifest-path "$ROOT_DIR/Cargo.toml"

echo "==> Creating macOS .app bundle at $BUNDLE_DIR..."
rm -rf "$BUNDLE_DIR"
mkdir -p "$BUNDLE_DIR/Contents/MacOS" "$BUNDLE_DIR/Contents/Resources"

cp "$BIN_PATH" "$BUNDLE_DIR/Contents/MacOS/$APP_NAME"
chmod +x "$BUNDLE_DIR/Contents/MacOS/$APP_NAME"
python3 - "$ROOT_DIR/Cargo.toml" "$ROOT_DIR/scripts/Info.plist" "$BUNDLE_DIR/Contents/Info.plist" <<'PY'
import plistlib, re, sys

cargo, src, dst = sys.argv[1:4]
version = re.search(r'^version\s*=\s*"([^"]+)"', open(cargo).read(), re.M).group(1)
with open(src, "rb") as fh:
    plist = plistlib.load(fh)
plist["CFBundleVersion"] = version
plist["CFBundleShortVersionString"] = version
with open(dst, "wb") as fh:
    plistlib.dump(plist, fh)
PY

echo "==> Generating macOS .icns icon..."
python3 "$ROOT_DIR/scripts/make_icon.py" "$BUNDLE_DIR/Contents/Resources/Slimdroid.icns"

if command -v codesign >/dev/null 2>&1; then
    echo "==> Ad-hoc signing $APP_NAME.app..."
    codesign --force --deep --sign - "$BUNDLE_DIR" 2>/dev/null || true
fi

echo "==> Done! App bundle created at: $BUNDLE_DIR"
echo "    Launch with: open \"$BUNDLE_DIR\""
