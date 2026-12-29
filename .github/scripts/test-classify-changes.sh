#!/usr/bin/env bash
# classify-changes.sh の仕分けを確かめる。CI の changes ジョブが、仕分ける前に実行する。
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
expect "rust scripts installer deps fcitx5 linux_packages codeql_rust" .github/scripts/classify-changes.sh
expect "codeql_rust" .github/workflows/codeql.yml
expect "rust scripts installer deps fcitx5 linux_packages" .gitattributes
expect "rust scripts installer deps fcitx5 linux_packages" something-new.txt
# 文書とコードが一緒なら、コードの分が動く
expect "rust codeql_rust" README.md crates/kinamoci-core/src/lib.rs

[ "$bad" = 0 ] && echo "classify-changes: OK"
exit "$bad"
