#!/usr/bin/env bash
set -euo pipefail

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
BINARY="target/release/rusty-shot"
APPDIR="AppDir"
OUT_DIR="dist"
OUT_FILE="${OUT_DIR}/Rusty-Shot-${VERSION}-x86_64.AppImage"

if [ ! -f "${BINARY}" ]; then
  echo "Error: ${BINARY} not found. Run 'cargo build --release --locked' first." >&2
  exit 1
fi

rm -rf "${APPDIR}"
mkdir -p \
  "${APPDIR}/usr/bin" \
  "${APPDIR}/usr/share/applications" \
  "${APPDIR}/usr/share/icons/hicolor/256x256/apps" \
  "${OUT_DIR}"

cp "${BINARY}" "${APPDIR}/usr/bin/rusty-shot"
chmod +x "${APPDIR}/usr/bin/rusty-shot"
cp packaging/rusty-shot.desktop "${APPDIR}/rusty-shot.desktop"
cp packaging/rusty-shot.desktop "${APPDIR}/usr/share/applications/rusty-shot.desktop"
cp assets/icon.png "${APPDIR}/rusty-shot.png"
cp assets/icon.png "${APPDIR}/usr/share/icons/hicolor/256x256/apps/rusty-shot.png"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="${HERE}/usr/bin:${PATH}"
exec "${HERE}/usr/bin/rusty-shot" "$@"
EOF
chmod +x "${APPDIR}/AppRun"

if command -v appimagetool >/dev/null 2>&1; then
  TOOL="$(command -v appimagetool)"
else
  TOOL="./appimagetool"
  if [ ! -x "${TOOL}" ]; then
    curl -fsSL -o "${TOOL}" \
      "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
    chmod +x "${TOOL}"
  fi
fi

ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${TOOL}" --comp zstd "${APPDIR}" "${OUT_FILE}"
echo "Built ${OUT_FILE}"