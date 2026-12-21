#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BUNDLE_DIR="${ROOT_DIR}/target/macos-bundle"
APP_SRC="${BUNDLE_DIR}/WallFrame.app"
DMG_NAME="WallFrame-1.0.0-arm64.dmg"
DMG_OUT="${BUNDLE_DIR}/${DMG_NAME}"
STAGE_DIR="${BUNDLE_DIR}/dmg-stage"

if [ ! -d "${APP_SRC}" ]; then
  bash "${ROOT_DIR}/scripts/build-macos-app.sh"
fi

rm -rf "${STAGE_DIR}" "${DMG_OUT}"
mkdir -p "${STAGE_DIR}"

cp -R "${APP_SRC}" "${STAGE_DIR}/WallFrame.app"
ln -s /Applications "${STAGE_DIR}/Applications"

# Strip any quarantine / Finder metadata attributes from the staging bundle.
xattr -cr "${STAGE_DIR}/WallFrame.app" 2>/dev/null || true

# Re-sign inner executables, nested saver bundle, and outer app bundle strictly (ad-hoc).
codesign --force --sign - "${STAGE_DIR}/WallFrame.app/Contents/MacOS/wallframe-tools"
codesign --force --deep --sign - "${STAGE_DIR}/WallFrame.app/Contents/Resources/WallFrame.saver"
codesign --force --deep --sign - "${STAGE_DIR}/WallFrame.app"
codesign --verify --deep --strict --verbose=2 "${STAGE_DIR}/WallFrame.app"

cat > "${STAGE_DIR}/LISEZ-MOI.txt" <<'TXT'
WallFrame 1.0.0 (macOS Apple Silicon)
=====================================

Installation :
1. Glisse-depose "WallFrame.app" dans le dossier "Applications".
2. Ouvre WallFrame depuis Applications.

Si macOS affiche une alerte "developpeur non identifie" (app non notarisee) :
- Methode 1 (Recommandee) :
  1. Essaie d'ouvrir WallFrame une premiere fois (clique sur "OK" / "Termine").
  2. Ouvre Reglages Systeme -> Confidentialite et securite.
  3. Descends jusqu'au message WallFrame et clique sur "Ouvrir quand meme".

- Methode 2 (Terminal, une seule commande) :
  xattr -cr /Applications/WallFrame.app
TXT

# Create compressed read-only DMG (UDZO / zlib level 9).
hdiutil create \
  -volname "WallFrame" \
  -srcfolder "${STAGE_DIR}" \
  -ov \
  -format UDZO \
  -imagekey zlib-level=9 \
  "${DMG_OUT}"

rm -rf "${STAGE_DIR}"

hdiutil verify "${DMG_OUT}"
ls -lh "${DMG_OUT}"
echo "DMG ready: ${DMG_OUT}"
