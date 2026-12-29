#!/usr/bin/env bash
# classify-changes.sh の仕分けと、codeql-rust-needed.sh の判定を確かめる。CI の changes ジョブが、仕分ける前に実行する。
set -euo pipefail
cd "$(dirname "$0")"

bad=0

# expect "動くはずのもの(空白区切り)" ファイル...
expect() {
  local want="$1" got
  shift
  got="$(printf '%s\n' "$@" | bash classify-changes.sh | sed -n 's/=true$//p' | tr '\n' ' ')"
  if [ "${got% }" != "$want" ]; then
    echo "NG: $* -> '${got% }' (expected '$want')"
    bad=1
  fi
}

expect "" README.md docs/ci.md ROADMAP.md assets/brand/og.png
expect "" scripts/docs/check_links.py
expect "installer" LICENSE-MIT
expect "installer" LICENSE-APACHE
expect "" CHANGELOG.md .release-please-manifest.json
expect "" .github/workflows/release.yml scripts/fetch/mozc.sh
expect "" web/package.json web/src/pages/Top.tsx web/tsconfig.json .github/workflows/web.yml
expect "rust codeql_rust" crates/kinamoci-core/src/lib.rs
expect "codeql_rust" experiments/zenz-eval/src/main.rs
expect "rust" data/testdict/mini.tsv
expect "rust" sources.toml
expect "rust codeql_rust" build-support/version_info.rs
expect "rust deps codeql_rust" Cargo.lock
expect "rust deps codeql_rust" crates/kinamoci-tsf/Cargo.toml
expect "deps" deny.toml
expect "scripts installer" scripts/windows/install.ps1
expect "scripts installer" packaging/kinamoci.iss
expect "rust scripts installer" packaging/check-version-info.ps1
expect "rust scripts installer" packaging/package.ps1
expect "rust linux_packages" scripts/linux/package.sh
expect "installer" assets/brand/icons/kinamoci-64.png
expect "fcitx5" frontends/fcitx5/src/kinamoci.cpp
expect "linux_packages" packaging/linux/package/nfpm.yaml scripts/linux/test-package.sh
expect "rust scripts installer deps fcitx5 linux_packages" .github/workflows/ci.yml
expect "rust scripts installer deps fcitx5 linux_packages" .github/scripts/classify-changes.sh
expect "" .github/workflows/codeql.yml
expect "rust deps codeql_rust" Cargo.toml .github/workflows/codeql.yml
expect "rust scripts installer deps fcitx5 linux_packages" .gitattributes
expect "rust scripts installer deps fcitx5 linux_packages" something-new.txt
# 文書とコードが一緒なら、コードの分が動く
expect "rust codeql_rust" README.md crates/kinamoci-core/src/lib.rs

# CodeQL の Rust の解析が要るか。小さなリポジトリを作って、push の前と後を比べる
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
here="$PWD"
git -C "$repo" init -q
git -C "$repo" config user.name test
git -C "$repo" config user.email test@example.com
git -C "$repo" config commit.gpgsign false
git -C "$repo" config core.autocrlf false
git -C "$repo" config core.hooksPath /dev/null

put() { mkdir -p "$(dirname "$repo/$1")"; printf '%s\n' "${@:2}" > "$repo/$1"; }
commit() { git -C "$repo" add -A; git -C "$repo" commit -q -m x; git -C "$repo" rev-parse HEAD; }
needed() { # true|false 説明 前 後 [main の先頭]
  local got
  got="$(cd "$repo" && bash "$here/codeql-rust-needed.sh" "${@:3}" 2>/dev/null)"
  if [ "$got" != "rust=$1" ]; then echo "NG: $2 -> '$got' (expected '$1')"; bad=1; fi
}
cargo() { # 自分の版 外の crate の版 checksum
  put .release-please-manifest.json "{\".\":\"$1\"}"
  put Cargo.toml '[workspace.package]' "version = \"$1\""
  put Cargo.lock '[[package]]' 'name = "kinamoci-core"' "version = \"$1\"" '[[package]]' 'name = "other"' "version = \"$2\"" "checksum = \"$3\""
  put crates/kinamoci-zenz/Cargo.lock '[[package]]' "version = \"$1\""
}

cargo 1.0.0 1.0.0 aaa; put src/lib.rs 'fn a() {}'; put README.md a; base="$(commit)"
put README.md b; docs="$(commit)"
put src/lib.rs 'fn b() {}'; code="$(commit)"
put README.md c; docs2="$(commit)"
cargo 1.1.0 1.0.0 aaa; put CHANGELOG.md 1.1.0; release="$(commit)"
cargo 1.1.0 1.1.0 bbb; dep="$(commit)"
git -C "$repo" checkout -q "$docs2"
cargo 1.1.0 1.1.0 bbb; release_dep="$(commit)"
git -C "$repo" checkout -q "$docs2"
cargo 1.1.0 1.0.0 aaa; put src/lib.rs 'fn c() {}'; release_code="$(commit)"

needed false "文書だけ" "$base" "$docs"
needed true "コード" "$docs" "$code"
needed true "1 回の push に複数のコミット。最後は文書だけ" "$base" "$docs2"
needed false "版の番号だけ" "$docs2" "$release"
needed true "外の crate の版上げ" "$release" "$dep"
needed true "版の番号と、外の crate の版上げ" "$docs2" "$release_dep"
needed true "版の番号と、コード" "$docs2" "$release_code"
needed true "前のコミットがない(はじめての push)" 0000000000000000000000000000000000000000 "$code"
needed true "前のコミットを取れない" 1111111111111111111111111111111111111111 "$docs"
needed true "前が空" "" "$docs"
needed true "main が進んだが、文書だけ" "$docs" "$code" "$docs2"
needed true "main が進んだが、版の番号だけ" "$docs" "$code" "$release"
needed false "main が進み、そこでも Rust が変わった(新しいほうに任せる)" "$docs" "$code" "$dep"
needed true "main の先頭と比べられない" "$docs" "$code" 1111111111111111111111111111111111111111

[ "$bad" = 0 ] && echo "classify-changes: OK"
exit "$bad"
