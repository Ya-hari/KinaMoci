#!/usr/bin/env bash
# JMdict(日本語と英語の部分だけの JMdict_e)を取得する。
#
# 使い方: scripts/fetch/jmdict.sh [出力先]
#   出力先の既定は work/sources/jmdict
#
# できるもの:
#   JMdict_e.gz  元データ(XML)
#   LICENCE.txt  EDRDG のライセンスの文書(配布元のページから、文だけを取り出したもの)。辞書パックの META に同梱する
#
# このデータは毎日作られ、古い版は配られない。そのため、sha256(scripts/fetch/jmdict.sha256)は、
# sources.toml の revision(データの中の日付)のもの。版が変わっていたら、エラーにして止める。
# ライセンスの決まりで、各マイナー版の前に新しくする(docs/dev/release.md)。そのときは JMDICT_UPDATE=1 を付けて動かし、
# sha256 と、出てきた日付(sources.toml の revision)を直すこと。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/jmdict}"
sums="$root/scripts/fetch/jmdict.sha256"

if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1 | tr -d '\\'; }
else
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

mkdir -p "$out"
file="$out/JMdict_e.gz"
expected="$(awk '{print $1}' "$sums")"
if [ -f "$file" ] && [ "$(sha256 "$file")" = "$expected" ]; then
  echo "  取得済み  JMdict_e.gz"
else
  curl -fsSL --retry 3 -o "$file.part" "http://ftp.edrdg.org/pub/Nihongo/JMdict_e.gz"
  actual="$(sha256 "$file.part")"
  if [ "$actual" != "$expected" ] && [ "${JMDICT_UPDATE:-0}" != 1 ]; then
    rm -f "$file.part"
    echo "sha256 が違います($actual)。データが更新されています。新しい版を使うなら、JMDICT_UPDATE=1 を付けて動かし、" >&2
    echo "sources.toml の revision を直してください" >&2
    exit 1
  fi
  gzip -t "$file.part"
  mv "$file.part" "$file"
  [ "$actual" = "$expected" ] || echo "$actual  JMdict_e.gz" > "$sums"
  echo "  取得      JMdict_e.gz"
fi
# 日付は、ファイルのはじめのほうにある(head で切ると gzip が失敗扱いになるので、最後まで読む)
echo "  データの日付: $(gzip -dc "$file" | sed -n 's/.*JMdict created: \([0-9-]*\).*/\1/p')"

# ライセンスの文書
curl -fsSL --retry 3 -A "Mozilla/5.0" "https://www.edrdg.org/edrdg/licence.html" | python3 -I -c '
import html, re, sys
text = re.sub(r"<(script|style).*?</\1>", "", sys.stdin.buffer.read().decode("utf-8", "replace"), flags=re.S)
text = html.unescape(re.sub(r"<[^>]+>", "", text))
sys.stdout.buffer.write((re.sub(r"\n\s*\n+", "\n\n", text).strip() + "\n").encode())
' > "$out/LICENCE.txt.part"
if ! tr '\n' ' ' < "$out/LICENCE.txt.part" | grep -Eq "Attribution-ShareAlike +Licence +\(V4\.0\)"; then
  echo "ライセンスの文書に CC BY-SA 4.0 の文が見つかりません。条件が変わっていないか、確かめてください" >&2
  exit 1
fi
mv "$out/LICENCE.txt.part" "$out/LICENCE.txt"
echo "完了"
