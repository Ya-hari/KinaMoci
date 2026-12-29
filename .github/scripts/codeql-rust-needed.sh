#!/usr/bin/env bash
# main への push で、CodeQL の Rust の解析が要るかを「rust=true|false」で出す。
# 使い方: codeql-rust-needed.sh <push の前> <push の後> [いまの main の先頭]
# - 前と後を比べて、Rust に関わるファイル(classify-changes.sh の codeql_rust)が変わったときだけ要る
# - release-please の、版の番号だけの変更では要らない
# - 比べられないときは、要る
# - main がもう先に進んでいて、そこでも Rust が変わっていれば、新しいほうの実行に任せる
#   (古い実行があとから始まって、新しい解析を止めないように)
# 条件を変えたら、test-classify-changes.sh も直す。
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"

# release-please の版上げだけか。Cargo.toml と Cargo.lock の変わった行が、全部
# 「version = "前の版"」→「version = "新しい版"」のとき。外の crate の版上げは、checksum の行も変わるので当てはまらない
version_only() { # 前 後 変わったファイルの一覧
  local old new
  if grep -q '\.rs$' <<< "$3"; then return 1; fi
  old="$(git show "$1:.release-please-manifest.json" 2>/dev/null | sed -nE 's/.*"\.": *"([^"]+)".*/\1/p')" || return 1
  new="$(git show "$2:.release-please-manifest.json" 2>/dev/null | sed -nE 's/.*"\.": *"([^"]+)".*/\1/p')" || return 1
  if [ -z "$old" ] || [ -z "$new" ] || [ "$old" = "$new" ]; then return 1; fi
  git diff -U0 --no-renames --no-color --no-ext-diff "$1" "$2" -- 'Cargo.toml' '*/Cargo.toml' 'Cargo.lock' '*/Cargo.lock' |
    awk -v old="-version = \"$old\"" -v new="+version = \"$new\"" '
      { sub(/\r$/, "") }
      /^diff --git / { body = 0; next }
      /^@@ / { body = 1; next }
      !body { next }
      $0 == old { o++; next }
      $0 == new { n++; next }
      { other = 1 }
      END { exit !(!other && o > 0 && o == n) }'
}

# 2 つのコミットの間で、Rust が変わったか。yes・no・unknown(比べられない)
rust_changed() { # 前 後
  local files flag
  files="$(git -c core.quotePath=false diff --name-only --no-renames "$1" "$2" -- 2>/dev/null)" || { echo unknown; return; }
  flag="$(bash "$here/classify-changes.sh" <<< "$files" | sed -n 's/^codeql_rust=//p')"
  if [ "$flag" = false ]; then echo no
  elif version_only "$1" "$2" "$files"; then echo no
  else echo yes; fi
}

before="${1:-}" after="${2:-}" tip="${3:-}"
rust=true
if [ "$(rust_changed "$before" "$after")" = no ]; then
  rust=false
elif [ -n "$tip" ] && [ "$tip" != "$after" ] && [ "$(rust_changed "$after" "$tip")" = yes ]; then
  echo "main がもう先に進んでいるので、新しいほうの実行に任せる" >&2
  rust=false
fi
echo "rust=$rust"
