#!/usr/bin/env bash
# KinaMoci の Linux 版(配布物の .tar.zst)を入れるスクリプト。ビルドはしない。
# 配布物を展開したフォルダの中で動かす。同じ場所に入れ直すと、更新になる。
#
# 使い方:
#   ./install.sh [--prefix DIR] [--no-systemd]
#
#   --prefix DIR   入れる場所(既定: ~/.local)。/usr/local などに入れるときは sudo で動かす
#   --no-systemd   systemd のユーザーサービスを登録しない(サーバーは自分で起動する)
#
# 入れるもの:
#   DIR/bin/kinamoci-server, kinamoci-ctl
#   DIR/share/kinamoci/data/        辞書と言語モデル
#   DIR/share/kinamoci/uninstall.sh 解除のスクリプト(展開したフォルダを消したあとも使える)
#   DIR/lib/fcitx5/kinamoci.so と DIR/share/fcitx5/{addon,inputmethod}/kinamoci.conf
#   DIR/share/fcitx5/themes/{kinamoci,kinamoci-dark}/  候補の窓のテーマ(fcitx5 の設定で選ぶ)
#   DIR/share/licenses/kinamoci/    ライセンス
#   systemd のユーザーサービス(~/.config/systemd/user/kinamoci-server.service。root のときは /etc/systemd/user/)

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="${HERE}/usr"
PREFIX="${HOME}/.local"
USE_SYSTEMD=1

while [[ $# -gt 0 ]]; do
    case "$1" in
        --prefix)
            if [[ $# -lt 2 || -z "$2" ]]; then
                echo "--prefix には、入れる場所を付けてください" >&2
                exit 2
            fi
            PREFIX="$2"
            shift 2
            ;;
        --no-systemd)
            USE_SYSTEMD=0
            shift
            ;;
        -h|--help)
            sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "不明なオプションです: $1" >&2
            exit 2
            ;;
    esac
done

# 入れる場所は、絶対パスにそろえる(サービスの ExecStart に書くため)
case "${PREFIX}" in
    /*) ;;
    *) PREFIX="$(pwd)/${PREFIX}" ;;
esac
PREFIX="${PREFIX%/}"
if [[ -z "${PREFIX}" || "${PREFIX}" == "/usr" ]]; then
    echo "${PREFIX:-/} には入れません(ディストリのパッケージの場所のため)。/usr/local か ~/.local を使ってください" >&2
    exit 2
fi

if [[ "$(uname -m)" != "x86_64" ]]; then
    echo "この配布物は x86_64 用です(この PC: $(uname -m))。ソースからビルドしてください" >&2
    exit 1
fi

for f in \
    bin/kinamoci-server \
    bin/kinamoci-ctl \
    lib/fcitx5/kinamoci.so \
    share/fcitx5/addon/kinamoci.conf \
    share/fcitx5/inputmethod/kinamoci.conf \
    share/fcitx5/themes/kinamoci/theme.conf \
    share/fcitx5/themes/kinamoci-dark/theme.conf \
    lib/systemd/user/kinamoci-server.service; do
    if [[ ! -f "${SRC}/${f}" ]]; then
        echo "配布物のファイルが見つかりません: usr/${f}" >&2
        echo "展開した KinaMoci のフォルダの中の install.sh を動かしてください" >&2
        exit 1
    fi
done
if [[ ! -d "${SRC}/share/kinamoci/data" ]]; then
    echo "配布物の辞書が見つかりません: usr/share/kinamoci/data" >&2
    exit 1
fi

# 作り済みのアドオンは、作ったときより古い glibc・libstdc++ では読み込めない。何も変えないうちに確かめる
too_old="$(LC_ALL=C ldd "${SRC}/lib/fcitx5/kinamoci.so" 2>&1 | grep -o "version \`[^']*' not found" | sort -u || true)"
if [[ -n "${too_old}" ]]; then
    echo "このディストリの glibc か libstdc++ が古いため、作り済みのアドオンを使えません。何も入れていません。" >&2
    printf '%s\n' "${too_old}" | sed 's/^/  /' >&2
    echo "ソースからビルドしてください: https://github.com/Ya-hari/KinaMoci-ime/blob/main/docs/dev/build-linux.md" >&2
    exit 1
fi

if ! mkdir -p "${PREFIX}" 2>/dev/null || [[ ! -w "${PREFIX}" ]]; then
    echo "${PREFIX} に書き込めません。sudo で動かすか、--prefix を変えてください" >&2
    exit 1
fi

if [[ "${EUID}" -eq 0 ]]; then
    SYSTEMD_USER_DIR="/etc/systemd/user"
else
    SYSTEMD_USER_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
fi

user_systemd_available() {
    [[ "${EUID}" -ne 0 ]] &&
        command -v systemctl >/dev/null 2>&1 &&
        systemctl --user show-environment >/dev/null 2>&1
}

BINDIR="${PREFIX}/bin"
DATADIR="${PREFIX}/share/kinamoci"

echo "[1/5] 動いているサーバーを止めます(入れ直しのとき)..."
if user_systemd_available && systemctl --user is-active --quiet kinamoci-server.service; then
    systemctl --user stop kinamoci-server.service || true
elif [[ -x "${BINDIR}/kinamoci-ctl" ]]; then
    "${BINDIR}/kinamoci-ctl" stop >/dev/null 2>&1 || true
fi

echo "[2/5] サーバーと辞書を入れます: ${PREFIX}"
install -d "${BINDIR}" "${DATADIR}"
install -m 0755 "${SRC}/bin/kinamoci-server" "${BINDIR}/kinamoci-server"
install -m 0755 "${SRC}/bin/kinamoci-ctl" "${BINDIR}/kinamoci-ctl"
# 古い版の辞書が残らないよう、入れ直す
rm -rf "${DATADIR}/data"
install -d "${DATADIR}/data"
install -m 0644 "${SRC}/share/kinamoci/data/"* "${DATADIR}/data/"
install -m 0755 "${HERE}/uninstall.sh" "${DATADIR}/uninstall.sh"
if [[ -d "${SRC}/share/licenses/kinamoci" ]]; then
    rm -rf "${PREFIX}/share/licenses/kinamoci"
    install -d "${PREFIX}/share/licenses"
    cp -R "${SRC}/share/licenses/kinamoci" "${PREFIX}/share/licenses/kinamoci"
fi

echo "[3/5] fcitx5 のアドオンを入れます..."
install -d "${PREFIX}/lib/fcitx5" "${PREFIX}/share/fcitx5/addon" "${PREFIX}/share/fcitx5/inputmethod"
install -m 0755 "${SRC}/lib/fcitx5/kinamoci.so" "${PREFIX}/lib/fcitx5/kinamoci.so"
install -m 0644 "${SRC}/share/fcitx5/addon/kinamoci.conf" "${PREFIX}/share/fcitx5/addon/kinamoci.conf"
install -m 0644 "${SRC}/share/fcitx5/inputmethod/kinamoci.conf" "${PREFIX}/share/fcitx5/inputmethod/kinamoci.conf"
for theme in kinamoci kinamoci-dark; do
    install -d "${PREFIX}/share/fcitx5/themes/${theme}"
    install -m 0644 "${SRC}/share/fcitx5/themes/${theme}/theme.conf" "${PREFIX}/share/fcitx5/themes/${theme}/theme.conf"
done

echo "[4/5] systemd のユーザーサービスを登録します..."
if [[ "${USE_SYSTEMD}" -eq 1 ]]; then
    install -d "${SYSTEMD_USER_DIR}"
    # ExecStart の行だけを、入れた場所に書き換える(空白を含む場所でも動くよう、引用符で囲む)
    exec_start="ExecStart=\"${BINDIR}/kinamoci-server\""
    exec_start_escaped="$(printf '%s' "${exec_start}" | sed 's/[\\&|]/\\&/g')"
    sed "s|^ExecStart=.*|${exec_start_escaped}|" \
        "${SRC}/lib/systemd/user/kinamoci-server.service" \
        > "${SYSTEMD_USER_DIR}/kinamoci-server.service"
    chmod 0644 "${SYSTEMD_USER_DIR}/kinamoci-server.service"
    if user_systemd_available; then
        systemctl --user daemon-reload
        systemctl --user enable kinamoci-server.service >/dev/null
        systemctl --user restart kinamoci-server.service
        echo "  有効にして、起動しました: kinamoci-server.service"
    elif [[ "${EUID}" -eq 0 ]]; then
        echo "  置きました: ${SYSTEMD_USER_DIR}/kinamoci-server.service"
        echo "  使う人ごとに、次で有効にしてください(root ではなく、その人で):"
        echo "    systemctl --user daemon-reload && systemctl --user enable --now kinamoci-server.service"
    else
        echo "  置きました: ${SYSTEMD_USER_DIR}/kinamoci-server.service"
        echo "  systemd のユーザーセッションが見つからないので、起動はしていません。"
        echo "  ログインし直したあと、次で有効にしてください:"
        echo "    systemctl --user enable --now kinamoci-server.service"
    fi
else
    echo "  登録しませんでした(--no-systemd)。サーバーは、次で起動します:"
    echo "    \"${BINDIR}/kinamoci-server\" &"
fi

echo "[5/5] fcitx5 の設定を確かめます..."
# fcitx5 は、アドオンの本体(.so)を、FCITX_ADDON_DIRS の場所からだけ読む。
# 指定するとディストリの場所が外れるので、ディストリの場所も一緒に書く
addon_dirs="${PREFIX}/lib/fcitx5"
found_system_dir=0
for d in /usr/lib/x86_64-linux-gnu/fcitx5 /usr/lib64/fcitx5 /usr/lib/fcitx5 /usr/local/lib/fcitx5; do
    if [[ -d "${d}" && "${d}" != "${PREFIX}/lib/fcitx5" ]]; then
        addon_dirs="${addon_dirs}:${d}"
        found_system_dir=1
    fi
done

# アドオンの設定ファイル(.conf)は、XDG_DATA_HOME(既定: ~/.local/share)と XDG_DATA_DIRS(既定: /usr/local/share:/usr/share)から探す
need_data_dirs=1
user_data_home="${XDG_DATA_HOME:-${HOME}/.local/share}"
if [[ "${PREFIX}/share" == "${user_data_home%/}" ]]; then
    need_data_dirs=0
fi
IFS=: read -r -a data_dirs <<< "${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
for d in "${data_dirs[@]}"; do
    if [[ "${d%/}" == "${PREFIX}/share" ]]; then
        need_data_dirs=0
    fi
done

current_addon_dirs="${FCITX_ADDON_DIRS:-}"
if [[ "${found_system_dir}" -eq 0 ]]; then
    # ディストリの場所が抜けた値を書き写すと、fcitx5 のほかのアドオンが読めなくなるので、案内しない
    echo "  注意: fcitx5 が見つかりません。ディストリの fcitx5 を入れてから、もう一度 install.sh を動かしてください。"
    echo "  そのとき、要る環境変数を案内します。"
elif [[ ":${current_addon_dirs}:" == *":${PREFIX}/lib/fcitx5:"* && "${need_data_dirs}" -eq 0 ]]; then
    echo "  環境変数は、もう設定されています。"
else
    echo ""
    echo "  [要る設定] fcitx5 が KinaMoci を見つけられるように、ログインのときの環境変数に、次を足してください。"
    echo "  たとえば ~/.config/environment.d/kinamoci.conf に、次の行を書きます:"
    echo ""
    echo "    FCITX_ADDON_DIRS=${addon_dirs}"
    if [[ "${need_data_dirs}" -eq 1 ]]; then
        echo "    XDG_DATA_DIRS=${PREFIX}/share:\${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
    fi
    echo ""
    echo "  ~/.profile に書くときは、行の頭に export を付けます。書いたら、ログインし直してください。"
fi

echo ""
echo "入れました。続きは次のとおりです:"
echo "  1. ログインし直す(環境変数を前に足してあるなら、fcitx5 -r で fcitx5 を起動し直すだけでよい)"
echo "  2. fcitx5-configtool を開き、入力メソッドの一覧から KinaMoci を足す"
echo "状態は ${BINDIR}/kinamoci-ctl status で見られます。"
echo "解除は ${DATADIR}/uninstall.sh です(--prefix を付けて入れたときも、そのまま動きます)。"
