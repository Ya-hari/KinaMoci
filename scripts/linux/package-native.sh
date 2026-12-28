#!/usr/bin/env bash
# 出来上がった .tar.zst の中身を詰め直して、.deb と .rpm を作る。ビルドはしない。
#
# 使い方:
#   scripts/linux/package-native.sh <kinamoci-<版>-linux-x86_64.tar.zst> <出力先> [--format deb|rpm] [--version VER]
#
#   --format   片方だけを作る(省くと両方)
#   --version  版を変える(検査で、更新を試すため。省くと、ファイルの名前の版)
#
# 要るもの: nfpm(scripts/linux/get-nfpm.sh)、zstd、objdump(binutils)、gpg(公開鍵があるとき)
set -euo pipefail

usage() { sed -n '5p' "$0" | sed 's/^# *//' >&2; exit 2; }
[[ $# -ge 2 ]] || usage
archive=$1
out=$2
shift 2
formats=(deb rpm)
version=$(basename "$archive")
version=${version#kinamoci-}
version=${version%-linux-x86_64.tar.zst}
while [[ $# -gt 0 ]]; do
    [[ $# -ge 2 ]] || usage
    case "$1" in
        --format) formats=("$2") ;;
        --version) version=$2 ;;
        *) usage ;;
    esac
    shift 2
done
[[ "$version" =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-((alpha|rc)\.[0-9]+))?$ ]] || { echo "版の形が違います: $version" >&2; exit 1; }
export PKG_VERSION=${BASH_REMATCH[1]} PKG_PRERELEASE=${BASH_REMATCH[3]}

repo=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
tar --zstd -xf "$archive" -C "$stage" --strip-components=1 --no-same-owner
cp -R "$repo/packaging/linux/package" "$stage/package"
# apt の置き場所の公開鍵も、.deb に入れる(鍵を替えたときに、更新で新しい鍵が届くように)
key="$repo/packaging/linux/repo/kinamoci-archive-keyring.asc"
if [[ -f "$key" ]]; then
    gpg --batch --yes --dearmor --output "$stage/package/keyring.gpg" "$key"
    chmod 0644 "$stage/package/keyring.gpg"
    sed -i '/^contents:$/a\  - src: package/keyring.gpg\n    dst: /usr/share/keyrings/kinamoci-archive-keyring.gpg\n    packager: deb' "$stage/package/nfpm.yaml"
fi

# nfpm.yaml に書いた「要る版」より、新しいものが要るバイナリになっていないか(ビルドする OS が新しくなると変わる)。
# w の付いたもの(なくても動く)は数えない。GLIBCXX_3.4.32 は GCC 13.2 の libstdc++
newest() { # 印の頭
    objdump -T "$stage"/usr/bin/* "$stage/usr/lib/fcitx5/kinamoci.so" |
        awk '$2 != "w"' | grep -oE "\(?$1_[0-9.]+" | sed "s/.*_//" | sort -Vu | tail -n 1
}
check() { # 印の頭 上限
    local got
    got=$(newest "$1")
    [[ -n "$got" && "$(printf '%s\n%s\n' "$got" "$2" | sort -V | tail -n 1)" == "$2" ]] ||
        { echo "$1 の $got が要ります(nfpm.yaml は $2 まで)。packaging/linux/package/nfpm.yaml の depends を直してください" >&2; exit 1; }
}
check GLIBC 2.38
check GLIBCXX 3.4.32

# いつ作っても同じ中身になるように、日付を配布物のものにそろえる
SOURCE_DATE_EPOCH=$(stat -c %Y "$stage/SOURCE.txt")
export SOURCE_DATE_EPOCH
cd "$stage"
for format in "${formats[@]}"; do
    nfpm package --config package/nfpm.yaml --packager "$format" --target "$out/"
done
