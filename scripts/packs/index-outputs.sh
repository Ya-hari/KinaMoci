#!/usr/bin/env bash
# 一覧を実際に取ってみるときの、KinaMoci の版・品詞の体系・パックの ID を、GITHUB_OUTPUT の形で出す(packs.yml)。
# 使い方: index-outputs.sh <index.json> rc|stable
set -euo pipefail
version=$(jq -r '[.packs[].ime_min] | max_by(split(".") | map(tonumber))' "$1")
[ "$2" = stable ] || version="$version-rc.1" # 先行版の KinaMoci は、rc の一覧を読む
echo "version=$version"
echo "pos=$(jq -r '.packs[0].pos_system_id' "$1")"
echo "ids=$(jq -r '[.packs[].id] | join(" ")' "$1")"
