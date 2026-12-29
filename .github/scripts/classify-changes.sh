#!/usr/bin/env bash
# 変わったファイル(1 行に 1 つ)を標準入力から読んで、どのジョブを動かすかを「名前=true|false」で出す。
# 分類できないファイルがあれば、全部動かす。条件を変えたら、test-classify-changes.sh も直す。
set -euo pipefail

rust=false scripts=false installer=false deps=false fcitx5=false linux_packages=false codeql_rust=false

all() { rust=true scripts=true installer=true deps=true fcitx5=true linux_packages=true; }

while IFS= read -r f || [ -n "$f" ]; do
  [ -n "$f" ] || continue

  # CodeQL の Rust の解析は、Rust のコードと依存が変わったときだけ(解析の仕組み自体を変えたときも)
  case "$f" in
    *.rs | Cargo.toml | */Cargo.toml | Cargo.lock | */Cargo.lock | .github/workflows/codeql.yml | .github/scripts/*)
      codeql_rust=true ;;
  esac

  # 上から順に、最初に当てはまったものを使う
  case "$f" in
    .github/workflows/ci.yml | .github/scripts/*) all ;;
    .github/*) ;;
    experiments/*) ;; # ワークスペースの外で、CI は扱わない
    web/*) ;;         # 公式サイト。web.yml が扱う
    frontends/fcitx5/*) fcitx5=true ;;
    Cargo.toml | */Cargo.toml | Cargo.lock) rust=true deps=true ;;
    deny.toml | about.toml) deps=true ;;
    packaging/check-version-info.ps1) rust=true scripts=true installer=true ;; # test (windows) も使う
    # 配布物に入れるファイルの一覧。kinamoci-dictool のテストが読む
    scripts/linux/package.sh) rust=true linux_packages=true ;;
    packaging/package.ps1) rust=true scripts=true installer=true ;;
    packaging/linux/* | scripts/linux/*) linux_packages=true ;; # .deb と .rpm
    packaging/* | scripts/windows/*) scripts=true installer=true ;;
    assets/brand/kinamoci.ico | assets/brand/icons/*) installer=true ;; # setup.exe の画像
    LICENSE-MIT | LICENSE-APACHE) installer=true ;;                     # ウィザードの同意の画面と同じ文
    # data/ と sources.toml は、テストが読む
    crates/* | build-support/* | data/* | .cargo/* | rustfmt.toml | sources.toml | *.rs) rust=true ;;
    *.md | docs/* | assets/* | scripts/fetch/* | scripts/corpus/* | scripts/docs/*) ;;
    .gitignore | renovate.json | release-please-config.json | .release-please-manifest.json) ;;
    *) all ;;
  esac
done

printf '%s\n' "rust=$rust" "scripts=$scripts" "installer=$installer" "deps=$deps" "fcitx5=$fcitx5" "linux_packages=$linux_packages" "codeql_rust=$codeql_rust"
