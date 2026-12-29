#!/usr/bin/env bash
# ビルド済みのバイナリ・辞書・fcitx5 アドオンを dist/ に .tar.zst でまとめるスクリプト。
# 配布物には、入れるスクリプト(install.sh)と解除のスクリプト(uninstall.sh)も入れる(packaging/linux/ から)。
#
# 使い方:
#   scripts/linux/package.sh [--fcitx5-build DIR] [--data-dir DIR] [--dictool PATH] [--third-party-licenses FILE] [--version VER]

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${REPO_ROOT}/Cargo.toml" | head -n 1)"
FCITX5_BUILD=""
DATA_DIR="${REPO_ROOT}/build"
DICTOOL="${REPO_ROOT}/target/release/kinamoci-dictool"
THIRD_PARTY_LICENSES=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --fcitx5-build)
            FCITX5_BUILD="$2"
            shift 2
            ;;
        --data-dir)
            DATA_DIR="$2"
            shift 2
            ;;
        --dictool)
            DICTOOL="$2"
            shift 2
            ;;
        --third-party-licenses)
            THIRD_PARTY_LICENSES="$2"
            shift 2
            ;;
        --version)
            VERSION="$2"
            shift 2
            ;;
        *)
            echo "不明なオプションです: $1" >&2
            exit 2
            ;;
    esac
done

DATA_FILES=(
    base-mozc.kmdic
    sudachi.kmdic
    jmdict.kmdic
    zipcode.kmdic
    english.kmdic
    english-wiki.kmdic
    english-wiktionary.kmdic
    names.kmdic
    literature.kmdic
    otaku.kmdic
    law.kmdic
    it.kmdic
    medical.kmdic
    mozc.kmcon
    lm.kmlm
    typed-lang.tsv
    wikipedia-spellings.tsv
)

for d in "${DATA_FILES[@]}"; do
    if [[ ! -f "${DATA_DIR}/${d}" ]]; then
        echo "必要な辞書・モデルファイルがありません: ${DATA_DIR}/${d}" >&2
        exit 1
    fi
done

if [[ ! -x "${DICTOOL}" ]]; then
    echo "kinamoci-dictool が見つかりません: ${DICTOOL}" >&2
    exit 1
fi
DICTOOL="$(realpath "${DICTOOL}")"

if ! command -v zstd >/dev/null 2>&1; then
    echo "zstd コマンドが見つかりません" >&2
    exit 1
fi

if [[ -z "${THIRD_PARTY_LICENSES}" ]]; then
    THIRD_PARTY_LICENSES="${REPO_ROOT}/THIRD-PARTY-LICENSES.html"
fi
if [[ ! -f "${THIRD_PARTY_LICENSES}" ]]; then
    echo "ライセンス一覧ファイルが見つかりません: ${THIRD_PARTY_LICENSES}" >&2
    exit 1
fi

if [[ -n "${FCITX5_BUILD}" ]]; then
    for f in kinamoci.so kinamoci.conf kinamoci-im.conf; do
        if [[ ! -f "${FCITX5_BUILD}/${f}" ]]; then
            echo "fcitx5 ビルド成果物がありません: ${FCITX5_BUILD}/${f}" >&2
            exit 1
        fi
    done
fi

PKG_NAME="kinamoci-${VERSION}-linux-x86_64"
STAGE="${REPO_ROOT}/dist/${PKG_NAME}"
ARCHIVE="${REPO_ROOT}/dist/${PKG_NAME}.tar.zst"

rm -rf "${STAGE}"
mkdir -p \
    "${STAGE}/usr/bin" \
    "${STAGE}/usr/share/kinamoci/data" \
    "${STAGE}/usr/lib/systemd/user" \
    "${STAGE}/usr/share/licenses/kinamoci"

install -m 0755 "${REPO_ROOT}/target/release/kinamoci-server" "${STAGE}/usr/bin/"
install -m 0755 "${REPO_ROOT}/target/release/kinamoci-ctl" "${STAGE}/usr/bin/"

for d in "${DATA_FILES[@]}"; do
    install -m 0644 "${DATA_DIR}/${d}" "${STAGE}/usr/share/kinamoci/data/${d}"
done

if [[ -n "${FCITX5_BUILD}" ]]; then
    mkdir -p \
        "${STAGE}/usr/lib/fcitx5" \
        "${STAGE}/usr/share/fcitx5/addon" \
        "${STAGE}/usr/share/fcitx5/inputmethod"
    install -m 0755 "${FCITX5_BUILD}/kinamoci.so" "${STAGE}/usr/lib/fcitx5/"
    install -m 0644 "${FCITX5_BUILD}/kinamoci.conf" "${STAGE}/usr/share/fcitx5/addon/kinamoci.conf"
    install -m 0644 "${FCITX5_BUILD}/kinamoci-im.conf" "${STAGE}/usr/share/fcitx5/inputmethod/kinamoci.conf"
    for theme in kinamoci kinamoci-dark; do
        install -D -m 0644 "${REPO_ROOT}/frontends/fcitx5/data/themes/${theme}/theme.conf" \
            "${STAGE}/usr/share/fcitx5/themes/${theme}/theme.conf"
    done
fi

sed "s|@BINDIR@|/usr/bin|g" \
    "${REPO_ROOT}/packaging/linux/kinamoci-server.service.in" \
    > "${STAGE}/usr/lib/systemd/user/kinamoci-server.service"
chmod 644 "${STAGE}/usr/lib/systemd/user/kinamoci-server.service"

install -m 0644 "${REPO_ROOT}/LICENSE-MIT" "${STAGE}/usr/share/licenses/kinamoci/"
install -m 0644 "${REPO_ROOT}/LICENSE-APACHE" "${STAGE}/usr/share/licenses/kinamoci/"
install -m 0644 "${REPO_ROOT}/THIRD-PARTY-NOTICES.md" "${STAGE}/usr/share/licenses/kinamoci/"
install -m 0644 "${THIRD_PARTY_LICENSES}" "${STAGE}/usr/share/licenses/kinamoci/THIRD-PARTY-LICENSES.html"

(
    cd "${STAGE}/usr/share/kinamoci/data"
    {
        echo "# 辞書と言語モデルのライセンス"
        echo ""
        echo "usr/share/kinamoci/data/ の辞書・連接表・言語モデル(lm.kmlm)・英語の見分けの表(typed-lang.tsv)・英語のつづりの表(wikipedia-spellings.tsv)の出典です。同梱が必要な文書は usr/share/licenses/kinamoci/data/ にあります。"
        echo ""
        "${DICTOOL}" licenses "${DATA_FILES[@]}" --format markdown
    } > "${STAGE}/usr/share/licenses/kinamoci/DATA-LICENSES.md"
    "${DICTOOL}" licenses "${DATA_FILES[@]}" --notices-dir "${STAGE}/usr/share/licenses/kinamoci/data" >/dev/null
)

cat <<EOF > "${STAGE}/SOURCE.txt"
KinaMoci ${VERSION} のソースコード(依存の版は Cargo.lock):
https://github.com/Ya-hari/KinaMoci-ime/tree/v${VERSION}
EOF

# 配布物だけで入れられるように、入れる・解除のスクリプトと、配布物向けの説明を入れる(ソースからのビルドは docs/dev/build-linux.md)
install -m 0644 "${REPO_ROOT}/packaging/linux/README.md" "${STAGE}/README-linux.md"
install -m 0755 "${REPO_ROOT}/packaging/linux/install.sh" "${STAGE}/install.sh"
install -m 0755 "${REPO_ROOT}/packaging/linux/uninstall.sh" "${STAGE}/uninstall.sh"

# 文書のリンクを配布物の形に合わせて直し、開けないリンクがあれば止める
python3 "${REPO_ROOT}/scripts/docs/package_links.py" "${STAGE}" \
    "README-linux.md=packaging/linux/README.md" \
    "usr/share/licenses/kinamoci/THIRD-PARTY-NOTICES.md=THIRD-PARTY-NOTICES.md" \
    "usr/share/licenses/kinamoci/LICENSE-MIT=LICENSE-MIT" \
    "usr/share/licenses/kinamoci/LICENSE-APACHE=LICENSE-APACHE"

tar -C "${REPO_ROOT}/dist" -cf - "${PKG_NAME}" | zstd -T0 -19 -f -o "${ARCHIVE}"
(cd "${REPO_ROOT}/dist" && sha256sum "${PKG_NAME}.tar.zst" > "${PKG_NAME}.tar.zst.sha256")
rm -rf "${STAGE}"

echo "作成しました: ${ARCHIVE}"
cat "${ARCHIVE}.sha256"
