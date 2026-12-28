#!/bin/sh
# .deb と .rpm を消す前に動く。サーバーの登録を外す。更新のときは何もしない。
# 使う人の設定・ユーザー辞書・学習には触らない
set -e

case "$1" in
    remove | 0) ;; # deb は remove、rpm は残る数
    *) exit 0 ;;
esac

if command -v systemctl >/dev/null 2>&1; then
    systemctl --global disable kinamoci-server.service >/dev/null 2>&1 || true
fi
