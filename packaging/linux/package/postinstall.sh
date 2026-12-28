#!/bin/sh
# .deb と .rpm を入れたあとに動く。初めて入れたときだけ、サーバーを全員に登録する。
# 更新のときは何もしない(管理者が登録を外していたら、そのままにする)
set -e

case "$1" in
    configure) [ -z "$2" ] || exit 0 ;; # deb: 2 つ目は、前に入っていた版
    1) ;;                               # rpm: 入っている数
    *) exit 0 ;;
esac

# その場では起動できない(root で動いていて、使う人のセッションがないため)。次のログインから動く
if command -v systemctl >/dev/null 2>&1; then
    systemctl --global enable kinamoci-server.service >/dev/null 2>&1 ||
        echo "KinaMoci: サーバーを登録できませんでした。使う人ごとに systemctl --user enable --now kinamoci-server.service を動かしてください" >&2
fi

cat <<'MESSAGE'
KinaMoci を入れました。
  1. ログインし直します
  2. fcitx5-configtool で、入力メソッドの一覧から KinaMoci を足します
前に install.sh で入れた人は、先に ~/.local/share/kinamoci/uninstall.sh を動かし、
足した環境変数(FCITX_ADDON_DIRS など)も消してください。古いほうが使われることがあります。
設定・ユーザー辞書・学習は残ります。
MESSAGE
