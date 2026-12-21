#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="WallFrame.app"
OUT_DIR="${ROOT_DIR}/target/macos-bundle"
APP_DIR="${OUT_DIR}/${APP_NAME}"
CONTENTS="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS}/MacOS"
RESOURCES_DIR="${CONTENTS}/Resources"

SAVER_NAME="WallFrame.saver"
SAVER_DIR="${OUT_DIR}/${SAVER_NAME}"
SAVER_CONTENTS="${SAVER_DIR}/Contents"
SAVER_MACOS="${SAVER_CONTENTS}/MacOS"

rm -rf "${APP_DIR}" "${SAVER_DIR}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}" "${SAVER_MACOS}"

# Build native AVFoundation macOS Screensaver bundle (WallFrame.saver)
clang -fobjc-arc -bundle \
  -framework ScreenSaver \
  -framework AVFoundation \
  -framework CoreMedia \
  -framework QuartzCore \
  -framework AppKit \
  -framework Foundation \
  -arch arm64 \
  -mmacosx-version-min=13.0 \
  "${ROOT_DIR}/crates/macos-app/screensaver/WallFrameSaver.m" \
  -o "${SAVER_MACOS}/WallFrame"

cat > "${SAVER_CONTENTS}/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>WallFrame</string>
  <key>CFBundleExecutable</key>
  <string>WallFrame</string>
  <key>CFBundleIdentifier</key>
  <string>com.wallframe.saver</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>WallFrame</string>
  <key>CFBundlePackageType</key>
  <string>BNDL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.0</string>
  <key>CFBundleVersion</key>
  <string>1.0.0</string>
  <key>NSPrincipalClass</key>
  <string>WallFrameSaverView</string>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "${SAVER_DIR}"

# Generate macOS AppIcon.icns from WallFrame's own icon.png
SRC_ICON="${ROOT_DIR}/crates/macos-app/assets/icon.png"
sips -s format icns "${SRC_ICON}" --out "${RESOURCES_DIR}/AppIcon.icns" >/dev/null

cp "${ROOT_DIR}/target/release/frame-rust" "${MACOS_DIR}/WallFrame"
cp "${ROOT_DIR}/target/release/frame-tools" "${MACOS_DIR}/wallframe-tools"
cp -R "${SAVER_DIR}" "${RESOURCES_DIR}/${SAVER_NAME}"
chmod +x "${MACOS_DIR}/WallFrame" "${MACOS_DIR}/wallframe-tools"

cat > "${CONTENTS}/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>WallFrame</string>
  <key>CFBundleExecutable</key>
  <string>WallFrame</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.wallframe.app</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>WallFrame</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.0</string>
  <key>CFBundleVersion</key>
  <string>1.0.0</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "${APP_DIR}"
echo "Built ${APP_DIR} and ${SAVER_DIR}"
