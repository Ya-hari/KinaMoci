#!/usr/bin/env bash
# 薬と病名の一覧(data/medical/names.tsv)の元データを取得する。
#
# 使い方: scripts/fetch/medical.sh [出力先]
#   出力先の既定は work/sources/medical
#
# できるもの(作り方は scripts/corpus/medical_names.py):
#   ippan-ip.xlsx・ippan-bs.xlsx  一般名処方マスタ(厚生労働省。公共データ利用規約 1.0)
#   manbyo.csv                    万病辞書 2021-06 版(奈良先端科学技術大学院大学 ソーシャル・コンピューティング研究室。CC BY 4.0)
#   wikidata-drug.tsv・wikidata-disease.tsv・wikidata-label-*.tsv  Wikidata の日本語の名前(CC0 1.0)
#
# 一般名処方マスタと万病辞書は、sha256 を scripts/fetch/medical.sha256 と比べる。
# Wikidata は毎日変わるので、比べない(一覧を作った日は THIRD-PARTY-NOTICES.md に書く)。
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="${1:-$root/work/sources/medical}"
mkdir -p "$out"

mhlw="https://www.mhlw.go.jp/seisakunitsuite/bunya/kenkou_iryou/iryouhoken/dl"
curl -fsSL --retry 3 -o "$out/ippan-ip.xlsx" "$mhlw/ippanmeishohoumaster_261204.xlsx"
curl -fsSL --retry 3 -o "$out/ippan-bs.xlsx" "$mhlw/ippanmeishohoumaster_bs_261113.xlsx"

curl -fsSL --retry 3 -o "$out/manbyo.zip" "https://sociocom.naist.jp/download/manbyo_202106/?wpdmdl=3284"
python3 - "$out/manbyo.zip" "$out/manbyo.csv" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    name = next(n for n in z.namelist() if n.endswith("MANBYO_20210602.csv"))
    open(sys.argv[2], "wb").write(z.read(name))
PY
rm "$out/manbyo.zip"

(cd "$out" && sha256sum -c "$root/scripts/fetch/medical.sha256")

# 薬は ATC・DrugBank、病気は ICD-10・ICD-11・Disease Ontology・OMIM・MeSH の番号が付いている項目
wikidata() {
  local query="SELECT DISTINCT ?i ?l WHERE { VALUES ?p { $2 } ?i ?p ?id . { ?i rdfs:label ?l } UNION { ?i skos:altLabel ?l } FILTER(LANG(?l) = 'ja') }"
  curl -fsS --retry 3 --max-time 120 -G -A "dictionary-build-script" -H "Accept: text/tab-separated-values" \
    --data-urlencode "query=$query" -o "$out/wikidata-$1.tsv" https://query.wikidata.org/sparql
  echo "wikidata-$1.tsv: $(wc -l < "$out/wikidata-$1.tsv") 行"
}
wikidata drug "wdt:P267 wdt:P715"
wikidata disease "wdt:P494 wdt:P7329 wdt:P699 wdt:P492 wdt:P486"
# 医療のパックに入れる語は、正式な名前(label)だけ。別名(altLabel)には、俗語や差別の言葉が混ざる
# 体の部位は TA98・UBERON・FMA、検査は LOINC の番号が付いている項目
labels() {
  local query="SELECT DISTINCT ?i ?l WHERE { VALUES ?p { $2 } ?i ?p ?id . ?i rdfs:label ?l FILTER(LANG(?l) = 'ja') }"
  curl -fsS --retry 3 --max-time 120 -G -A "dictionary-build-script" -H "Accept: text/tab-separated-values" \
    --data-urlencode "query=$query" -o "$out/wikidata-label-$1.tsv" https://query.wikidata.org/sparql
  echo "wikidata-label-$1.tsv: $(wc -l < "$out/wikidata-label-$1.tsv") 行"
}
labels drug "wdt:P267 wdt:P715"
labels disease "wdt:P494 wdt:P7329 wdt:P699 wdt:P492 wdt:P486"
labels anatomy "wdt:P1323 wdt:P1554 wdt:P1402"
labels test "wdt:P4338"
echo "完了"
