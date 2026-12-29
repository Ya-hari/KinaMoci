#!/usr/bin/env bash
# .deb か .rpm を、実際に入れて、更新して、消して確かめる。コンテナの中で、root で動かす(手元の PC では動かさない)。
#
# 使い方: test-package.sh <前の版のパッケージ> <新しい版のパッケージ> <.tar.zst を展開したフォルダ>
#
# 確かめること: 入る、中身が .tar.zst と同じ、アドオンが読み込める形、サーバーが動く、全員への登録、更新、消せる、入れ直せる
# 確かめないこと: デスクトップで文字を打つところ
set -euo pipefail
old=$(realpath "$1")
new=$(realpath "$2")
tree=$(realpath "$3")
[[ -f /run/.containerenv || -f /.dockerenv ]] || { echo "コンテナの中で動かしてください" >&2; exit 2; }

fail() { echo "NG: $1" >&2; exit 1; }
step() { echo; echo "== $1"; }
wants=/etc/systemd/user/default.target.wants/kinamoci-server.service

case "$new" in
    *.deb)
        addon=/usr/lib/x86_64-linux-gnu/fcitx5/kinamoci.so
        export DEBIAN_FRONTEND=noninteractive
        prepare() { apt-get -qq update && apt-get -qq install -y --no-install-recommends systemd >/dev/null; }
        install_pkg() { apt-get install -y --no-install-recommends "$1"; }
        remove_pkg() { apt-get remove -y kinamoci-ime; }
        installed() { [[ "$(dpkg-query -W -f '${Status}' kinamoci-ime 2>/dev/null)" == "install ok installed" ]]; }
        version() { dpkg-query -W -f '${Version}' kinamoci-ime; }
        expected() { dpkg-deb -f "$1" Version; }
        ;;
    *.rpm)
        addon=/usr/lib64/fcitx5/kinamoci.so
        prepare() { dnf -q -y --setopt=install_weak_deps=False install systemd util-linux diffutils findutils; }
        # 署名は、公開するとき(docs/dev/pkg.md の 4 章)に付ける
        install_pkg() { dnf -y --setopt=install_weak_deps=False --setopt=localpkg_gpgcheck=False install "$1"; }
        remove_pkg() { dnf -y remove kinamoci-ime; }
        installed() { rpm -q kinamoci-ime >/dev/null 2>&1; }
        version() { rpm -q --qf '%{VERSION}-%{RELEASE}' kinamoci-ime; }
        expected() { rpm -qp --qf '%{VERSION}-%{RELEASE}' "$1" 2>/dev/null; }
        ;;
    *) fail "知らない形式です: $new" ;;
esac

# .tar.zst の中の場所 → 入る場所
place() { if [[ "$1" == usr/lib/fcitx5/kinamoci.so ]]; then echo "$addon"; else echo "/$1"; fi; }
files() { (cd "$tree" && find usr -type f | sort); }

step "準備"
prepare
useradd -m tester
runtime=/tmp/kinamoci-runtime
install -d -m 0700 -o tester "$runtime"
as_user() { runuser -u tester -- env HOME=/home/tester XDG_RUNTIME_DIR="$runtime" "$@"; }

step "入れる: $(basename "$old")"
install_pkg "$old"
[[ "$(version)" == "$(expected "$old")" ]] || fail "版が違います: $(version)"
[[ -L "$wants" ]] || fail "サーバーが、全員に登録されていません"

step "中身が .tar.zst と同じこと"
n=0
while IFS= read -r f; do
    p=$(place "$f")
    [[ -f "$p" ]] || fail "入っていません: $p"
    cmp -s "$tree/$f" "$p" || fail "中身が違います: $p"
    [[ "$(stat -c '%a %U:%G' "$p")" == "$(stat -c %a "$tree/$f") root:root" ]] || fail "権限が違います: $p($(stat -c '%a %U:%G' "$p"))"
    n=$((n + 1))
done < <(files)
[[ "$n" -gt 10 ]] || fail "確かめたファイルが少なすぎます: $n"
echo "$n 個: OK"

step "アドオンとプログラムの、要るライブラリがそろっていること"
for f in "$addon" /usr/bin/kinamoci-server /usr/bin/kinamoci-ctl; do
    out=$(ldd -r "$f" 2>&1) || fail "$f: $out"
    ! grep -E 'not found|undefined symbol' <<<"$out" || fail "$f を読み込めません"
done
# fcitx5 が、同じ場所からほかのアドオンを読んでいること(場所の間違いに気づくため)
[[ "$(find "$(dirname "$addon")" -name '*.so' | wc -l)" -gt 1 ]] || fail "fcitx5 のアドオンの場所が違います: $addon"

step "サービスの書き方"
as_user systemd-analyze --user verify /usr/lib/systemd/user/kinamoci-server.service

step "サーバーが動くこと"
as_user kinamoci-server >/tmp/server.log 2>&1 &
for _ in $(seq 60); do
    if as_user kinamoci-ctl status >/tmp/status.log 2>&1; then break; fi
    sleep 0.5
done
cat /tmp/status.log
as_user kinamoci-ctl status >/dev/null || { cat /tmp/server.log; fail "サーバーが動きません"; }
as_user kinamoci-ctl stop --wait-ms 10000 || fail "サーバーが止まりません"
wait

step "更新する: $(basename "$new")(管理者が外した登録は、外れたまま)"
systemctl --global disable kinamoci-server.service
install_pkg "$new"
[[ "$(version)" == "$(expected "$new")" ]] || fail "更新されていません: $(version)"
[[ ! -e "$wants" && ! -L "$wants" ]] || fail "更新で、登録が戻りました"
systemctl --global enable kinamoci-server.service

step "消す(使う人のデータは残る)"
as_user mkdir -p /home/tester/.config/kinamoci
as_user touch /home/tester/.config/kinamoci/user-dictionary.tsv
remove_pkg
! installed || fail "消えていません"
[[ ! -e "$wants" && ! -L "$wants" ]] || fail "登録が残っています"
while IFS= read -r f; do
    [[ ! -e "$(place "$f")" ]] || fail "残っています: $(place "$f")"
done < <(files)
for d in /usr/share/kinamoci /usr/share/licenses/kinamoci /usr/share/fcitx5/themes/kinamoci /usr/share/fcitx5/themes/kinamoci-dark \
    /usr/lib/systemd/user/kinamoci-server.service.d; do
    [[ ! -e "$d" ]] || fail "フォルダが残っています: $d"
done
[[ -f /home/tester/.config/kinamoci/user-dictionary.tsv ]] || fail "使う人のデータが消えました"

step "入れ直す(また登録される)"
install_pkg "$new"
[[ -L "$wants" ]] || fail "入れ直したあと、登録されていません"
remove_pkg
! installed || fail "消えていません"

echo
echo "test-package.sh: OK($(basename "$new"))"
