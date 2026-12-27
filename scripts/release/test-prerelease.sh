#!/usr/bin/env bash
# next-prerelease.sh と set-version.sh のテスト。使い方: bash scripts/release/test-prerelease.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
fail=0
tags=$'v0.5.2\nv0.5.10\nlm-v1\nv0.6.0-alpha.2\nv0.6.0-alpha.10\nv0.6.0-alpha.9\nv0.7.0-beta.1\nv0.7.0-alpha.3\nv0x6.0-rc.5\nv0.8.0-alpha.1\nv0.8.0-rc.9\nv0.8.0-rc.10'

next() { # 期待(失敗なら ng) 通道 版
    local got
    got=$(bash "$here/next-prerelease.sh" "$2" "$3" <<<"$tags" 2>/dev/null) || got=ng
    [ "$got" = "$1" ] || { echo "NG: $2 $3 は $1 のはずが $got"; fail=1; }
}
next 0.6.0-alpha.11 alpha 0.6.0   # 数の順で最大の次(9 と 10 を、文字の順で比べない)
next 0.6.0-rc.1 rc 0.6.0          # 「.」を「何でもよい 1 文字」と扱わない(v0x6.0-rc.5)
next 0.8.0-rc.11 rc 0.8.0
next ng alpha 0.8.0               # rc のあとの alpha
next 0.9.0-alpha.1 alpha 0.9.0    # ほかの版の rc は関係ない
next ng beta 0.6.0                # beta は作らない
next ng beta 0.7.0
next ng alpha 0.7.0               # 前に使っていた beta のあとの alpha
next 0.7.0-rc.1 rc 0.7.0          # beta のあとの rc は、新しい版になる
next ng rc 0.5.10                 # もう出した版
next ng alpha 0.5.2               # もう出した版
next ng alpha 0.5.9               # 最新の正式な版(0.5.10)より古い
next 0.5.11-alpha.1 alpha 0.5.11
next ng stable 0.6.0
next ng alpha 0.6
next ng alpha '0.6.0; echo x'
next ng alpha 0.6.0-alpha.1

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
printf '[workspace.package]\nversion = "0.5.2"\n\n[workspace.dependencies]\nserde = "1"\n\n[x]\nversion = "9.9.9"\n' > "$dir/Cargo.toml"
printf '[[package]]\nname = "kinamoci-core"\nversion = "0.5.2"\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n\n[[package]]\nname = "kinamoci-update"\nversion = "0.5.1"\ndependencies = [\n "serde",\n]\n' > "$dir/Cargo.lock"
mkdir -p "$dir/frontends/fcitx5" "$dir/crates/kinamoci-zenz"
printf '[workspace]\n\n[package]\nname = "kinamoci-zenz"\nversion = "0.5.2"\n\n[x]\nversion = "9.9.9"\n' > "$dir/crates/kinamoci-zenz/Cargo.toml"
printf '[[package]]\nname = "kinamoci-zenz"\nversion = "0.5.2"\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n' > "$dir/crates/kinamoci-zenz/Cargo.lock"
printf 'cmake_minimum_required(VERSION 3.16)\n# 0.6.0-beta.1 などの例\nset(KINAMOCI_VERSION "0.5.2") # x-release-please-version\nproject(x VERSION 0.5.2)\n' > "$dir/frontends/fcitx5/CMakeLists.txt"
(cd "$dir" && bash "$here/set-version.sh" 0.6.0-alpha.1 2>/dev/null) || { echo 'NG: set-version.sh が失敗しました'; fail=1; }
[ "$(grep -o '[0-9][0-9.]*[0-9]\(-[a-z]*\.[0-9]*\)\?' "$dir/frontends/fcitx5/CMakeLists.txt" | tr '\n' ' ')" = '3.16 0.6.0-beta.1 0.6.0-alpha.1 0.5.2 ' ] || { echo 'NG: CMakeLists.txt'; cat "$dir/frontends/fcitx5/CMakeLists.txt"; fail=1; }
[ "$(grep -h '^version' "$dir/Cargo.toml" | tr '\n' ' ')" = 'version = "0.6.0-alpha.1" version = "9.9.9" ' ] || { echo 'NG: Cargo.toml'; cat "$dir/Cargo.toml"; fail=1; }
[ "$(grep -h '^version' "$dir/Cargo.lock" | tr '\n' ' ')" = 'version = "0.6.0-alpha.1" version = "1.0.0" version = "0.6.0-alpha.1" ' ] || { echo 'NG: Cargo.lock'; cat "$dir/Cargo.lock"; fail=1; }
[ "$(cat "$dir"/crates/kinamoci-zenz/Cargo.{toml,lock} | grep '^version' | tr '\n' ' ')" = 'version = "0.6.0-alpha.1" version = "9.9.9" version = "0.6.0-alpha.1" version = "1.0.0" ' ] || { echo 'NG: kinamoci-zenz の版'; fail=1; }
for bad in 0.6.0-beta.1 0.6.0-rc 0.6.0-rc1 0.6.0-pre.1; do
    if (cd "$dir" && bash "$here/set-version.sh" "$bad" 2>/dev/null); then echo "NG: $bad を受け付けました"; fail=1; fi
done
(cd "$dir" && bash "$here/set-version.sh" 1.1.0-rc.1 2>/dev/null) || { echo 'NG: 1.1.0-rc.1 で失敗しました'; fail=1; }
[ "$(cat "$dir"/{Cargo.toml,Cargo.lock,crates/kinamoci-zenz/Cargo.toml,crates/kinamoci-zenz/Cargo.lock,frontends/fcitx5/CMakeLists.txt} | grep -c '"1\.1\.0-rc\.1"')" = 6 ] || { echo 'NG: 1.1.0-rc.1 に書き換わっていません'; fail=1; }
# 印のある行がなければ、何も書き換えずに失敗する
sed -i 's/ # x-release-please-version//' "$dir/frontends/fcitx5/CMakeLists.txt"
cp "$dir/Cargo.toml" "$dir/Cargo.toml.before"
if (cd "$dir" && bash "$here/set-version.sh" 0.6.0-alpha.2 2>/dev/null); then echo 'NG: 印のない CMakeLists.txt を受け付けました'; fail=1; fi
cmp -s "$dir/Cargo.toml" "$dir/Cargo.toml.before" || { echo 'NG: 失敗したのに Cargo.toml を書き換えました'; fail=1; }

if [ "$fail" -eq 0 ]; then echo 'test-prerelease.sh: OK'; fi
exit "$fail"
