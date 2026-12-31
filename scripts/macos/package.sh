#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${REPO_ROOT}/Cargo.toml" | head -n 1)"
DATA_DIR="${REPO_ROOT}/build"
SKIP_RUST_BUILD=0
ARCH_MODE="universal"

while [[ $# -gt 0 ]]; do
    case "$1" in
        --version)
            VERSION="$2"
            shift 2
            ;;
        --data-dir)
            DATA_DIR="$2"
            shift 2
            ;;
        --skip-rust-build)
            SKIP_RUST_BUILD=1
            shift
            ;;
        --arch)
            ARCH_MODE="$2"
            shift 2
            ;;
        *)
            echo "不明なオプションです: $1" >&2
            exit 2
            ;;
    esac
done

SDK_PATH="$(xcrun --show-sdk-path)"
STAGE_ROOT="${REPO_ROOT}/build/macos-stage"
APP_BUNDLE="${STAGE_ROOT}/KinaMoci.app"
DIST_DIR="${REPO_ROOT}/dist"

rm -rf "${STAGE_ROOT}"
mkdir -p "${STAGE_ROOT}" "${DIST_DIR}"

RUST_REMAP_FLAGS="--remap-path-prefix=${REPO_ROOT}=/src --remap-path-prefix=${HOME}=/home -C strip=symbols"

build_rust_target() {
    local target="$1"
    echo "==> Building Rust server & ctl (${target})"
    RUSTFLAGS="${RUST_REMAP_FLAGS}" \
        cargo build --release --locked --target "${target}" -p kinamoci-server
}

if [[ "${SKIP_RUST_BUILD}" -eq 0 ]]; then
    case "${ARCH_MODE}" in
        universal)
            build_rust_target "x86_64-apple-darwin"
            build_rust_target "aarch64-apple-darwin"
            ;;
        x86_64)
            build_rust_target "x86_64-apple-darwin"
            ;;
        arm64)
            build_rust_target "aarch64-apple-darwin"
            ;;
        *)
            echo "未対応の --arch です: ${ARCH_MODE}" >&2
            exit 2
            ;;
    esac
fi

mkdir -p \
    "${APP_BUNDLE}/Contents/MacOS" \
    "${APP_BUNDLE}/Contents/Resources/data" \
    "${APP_BUNDLE}/Contents/Resources/licenses"

install_rust_bin() {
    local name="$1"
    local dst="${APP_BUNDLE}/Contents/MacOS/${name}"
    case "${ARCH_MODE}" in
        universal)
            lipo -create \
                "${REPO_ROOT}/target/x86_64-apple-darwin/release/${name}" \
                "${REPO_ROOT}/target/aarch64-apple-darwin/release/${name}" \
                -output "${dst}"
            ;;
        x86_64)
            cp "${REPO_ROOT}/target/x86_64-apple-darwin/release/${name}" "${dst}"
            ;;
        arm64)
            cp "${REPO_ROOT}/target/aarch64-apple-darwin/release/${name}" "${dst}"
            ;;
    esac
    chmod 0755 "${dst}"
    strip -x "${dst}" 2>/dev/null || true
}

install_rust_bin "kinamoci-server"
install_rust_bin "kinamoci-ctl"

SWIFT_SOURCES=("${REPO_ROOT}"/frontends/macos/Sources/*.swift)
build_swift_arch() {
    local swift_arch="$1"
    local out_bin="$2"
    echo "==> Building Swift frontend (${swift_arch})"
    swiftc -O \
        -sdk "${SDK_PATH}" \
        -target "${swift_arch}-apple-macos12.0" \
        -file-prefix-map "${REPO_ROOT}=/src" \
        -file-prefix-map "${HOME}=/home" \
        -framework AppKit \
        -framework InputMethodKit \
        -framework Carbon \
        "${SWIFT_SOURCES[@]}" \
        -o "${out_bin}"
    strip -x "${out_bin}" 2>/dev/null || true
}

case "${ARCH_MODE}" in
    universal)
        build_swift_arch "x86_64" "${STAGE_ROOT}/KinaMoci-x86_64"
        build_swift_arch "arm64" "${STAGE_ROOT}/KinaMoci-arm64"
        lipo -create \
            "${STAGE_ROOT}/KinaMoci-x86_64" \
            "${STAGE_ROOT}/KinaMoci-arm64" \
            -output "${APP_BUNDLE}/Contents/MacOS/KinaMoci"
        ;;
    x86_64)
        build_swift_arch "x86_64" "${APP_BUNDLE}/Contents/MacOS/KinaMoci"
        ;;
    arm64)
        build_swift_arch "arm64" "${APP_BUNDLE}/Contents/MacOS/KinaMoci"
        ;;
esac
chmod 0755 "${APP_BUNDLE}/Contents/MacOS/KinaMoci"

sed "s|@VERSION@|${VERSION}|g" \
    "${REPO_ROOT}/frontends/macos/Info.plist.in" \
    > "${APP_BUNDLE}/Contents/Info.plist"

ICONSET_DIR="${STAGE_ROOT}/KinaMoci.iconset"
mkdir -p "${ICONSET_DIR}"
ICONS_SRC="${REPO_ROOT}/assets/brand/icons"
cp "${ICONS_SRC}/kinamoci-16.png"  "${ICONSET_DIR}/icon_16x16.png"
cp "${ICONS_SRC}/kinamoci-32.png"  "${ICONSET_DIR}/icon_16x16@2x.png"
cp "${ICONS_SRC}/kinamoci-32.png"  "${ICONSET_DIR}/icon_32x32.png"
cp "${ICONS_SRC}/kinamoci-64.png"  "${ICONSET_DIR}/icon_32x32@2x.png"
cp "${ICONS_SRC}/kinamoci-128.png" "${ICONSET_DIR}/icon_128x128.png"
cp "${ICONS_SRC}/kinamoci-256.png" "${ICONSET_DIR}/icon_128x128@2x.png"
cp "${ICONS_SRC}/kinamoci-256.png" "${ICONSET_DIR}/icon_256x256.png"
cp "${ICONS_SRC}/kinamoci-512.png" "${ICONSET_DIR}/icon_256x256@2x.png"
cp "${ICONS_SRC}/kinamoci-512.png" "${ICONSET_DIR}/icon_512x512.png"
iconutil -c icns "${ICONSET_DIR}" -o "${APP_BUNDLE}/Contents/Resources/KinaMoci.icns"
cp "${ICONS_SRC}/kinamoci-32.png" "${APP_BUNDLE}/Contents/Resources/KinaMociMenu.png"

for lproj in ja.lproj en.lproj; do
    if [[ -d "${REPO_ROOT}/frontends/macos/Resources/${lproj}" ]]; then
        cp -R "${REPO_ROOT}/frontends/macos/Resources/${lproj}" "${APP_BUNDLE}/Contents/Resources/"
    fi
done

if [[ ! -f "${DATA_DIR}/base-mozc.kmdic" || ! -f "${DATA_DIR}/mozc.kmcon" ]]; then
    echo "必要な辞書ファイルがありません: ${DATA_DIR}/base-mozc.kmdic, ${DATA_DIR}/mozc.kmcon" >&2
    exit 1
fi
echo "==> Bundling dictionaries from ${DATA_DIR}"
BUNDLED_DATA=()
for d in base-mozc.kmdic mozc.kmcon sudachi.kmdic zipcode.kmdic english.kmdic lm.kmlm; do
    if [[ -f "${DATA_DIR}/${d}" ]]; then
        cp "${DATA_DIR}/${d}" "${APP_BUNDLE}/Contents/Resources/data/"
        BUNDLED_DATA+=("${d}")
    fi
done

cp "${REPO_ROOT}/LICENSE-MIT" "${APP_BUNDLE}/Contents/Resources/licenses/"
cp "${REPO_ROOT}/LICENSE-APACHE" "${APP_BUNDLE}/Contents/Resources/licenses/"
cp "${REPO_ROOT}/THIRD-PARTY-NOTICES.md" "${APP_BUNDLE}/Contents/Resources/licenses/"
if [[ -f "${REPO_ROOT}/THIRD-PARTY-LICENSES.html" ]]; then
    cp "${REPO_ROOT}/THIRD-PARTY-LICENSES.html" "${APP_BUNDLE}/Contents/Resources/licenses/"
fi
DICTOOL="${REPO_ROOT}/target/release/kinamoci-dictool"
if [[ -x "${DICTOOL}" ]]; then
    (
        cd "${APP_BUNDLE}/Contents/Resources/data"
        {
            echo "# 辞書と言語モデルのライセンス"
            echo ""
            "${DICTOOL}" licenses "${BUNDLED_DATA[@]}" --format markdown
        } > "${APP_BUNDLE}/Contents/Resources/licenses/DATA-LICENSES.md"
        "${DICTOOL}" licenses "${BUNDLED_DATA[@]}" --notices-dir "${APP_BUNDLE}/Contents/Resources/licenses/data" >/dev/null
    )
else
    if [[ -f "${REPO_ROOT}/work/sources/mozc/LICENSE" ]]; then
        cp "${REPO_ROOT}/work/sources/mozc/LICENSE" "${APP_BUNDLE}/Contents/Resources/licenses/mozc-LICENSE"
    fi
    if [[ -f "${REPO_ROOT}/work/sources/mozc/src/data/dictionary_oss/README.txt" ]]; then
        cp "${REPO_ROOT}/work/sources/mozc/src/data/dictionary_oss/README.txt" \
            "${APP_BUNDLE}/Contents/Resources/licenses/mozc-dictionary-README.txt"
    fi
fi

cat <<EOF > "${APP_BUNDLE}/Contents/Resources/SOURCE.txt"
KinaMoci ${VERSION} のソースコード(依存の版は Cargo.lock):
https://github.com/Ya-hari/KinaMoci-ime/tree/v${VERSION}
EOF

xattr -cr "${APP_BUNDLE}" 2>/dev/null || true
codesign --force --sign - "${APP_BUNDLE}/Contents/MacOS/kinamoci-server"
codesign --force --sign - "${APP_BUNDLE}/Contents/MacOS/kinamoci-ctl"
codesign --force --sign - "${APP_BUNDLE}/Contents/MacOS/KinaMoci"
codesign --force --sign - --identifier com.kinamoci.inputmethod.KinaMoci "${APP_BUNDLE}"

PKG_BASE="KinaMoci-${VERSION}-macos-${ARCH_MODE}"
DMG_STAGE="${STAGE_ROOT}/dmg-root"
mkdir -p "${DMG_STAGE}"
cp -R "${APP_BUNDLE}" "${DMG_STAGE}/KinaMoci.app"
cp "${REPO_ROOT}/docs/guide/macos.md" "${DMG_STAGE}/README-macOS.txt"

DMG_PATH="${DIST_DIR}/${PKG_BASE}.dmg"
ZIP_PATH="${DIST_DIR}/${PKG_BASE}.zip"
SHA_PATH="${DIST_DIR}/${PKG_BASE}.sha256"

rm -f "${DMG_PATH}" "${ZIP_PATH}" "${SHA_PATH}"

echo "==> Creating DMG: ${DMG_PATH}"
hdiutil create \
    -volname "KinaMoci ${VERSION}" \
    -srcfolder "${DMG_STAGE}" \
    -ov -format UDZO \
    "${DMG_PATH}" >/dev/null

echo "==> Creating ZIP: ${ZIP_PATH}"
ditto -c -k --sequesterRsrc --keepParent "${APP_BUNDLE}" "${ZIP_PATH}"

(
    cd "${DIST_DIR}"
    shasum -a 256 "${PKG_BASE}.dmg" "${PKG_BASE}.zip" > "${PKG_BASE}.sha256"
)

echo "作成しました:"
ls -lh "${DMG_PATH}" "${ZIP_PATH}"
cat "${SHA_PATH}"
