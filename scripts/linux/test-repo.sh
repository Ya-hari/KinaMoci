#!/usr/bin/env bash
# apt か dnf の置き場所から、使う人と同じ手順で入れて確かめる。コンテナの中で、root で動かす(手元の PC では動かさない)。
# 使い方: test-repo.sh <https://pkg.kinamoci.app> <stable|rc> <入るはずの版(1.1.0、1.1.0~rc.1)>
set -euo pipefail
base=$1
channel=$2
want=$3-1
[[ -f /run/.containerenv || -f /.dockerenv ]] || { echo "コンテナの中で動かしてください" >&2; exit 2; }

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get -qq update
    apt-get -qq install -y --no-install-recommends ca-certificates curl >/dev/null
    keyring=/usr/share/keyrings/kinamoci-archive-keyring.gpg
    curl -fsSL -o "$keyring" "$base/keys/kinamoci-archive-keyring.gpg"
    printf '%s\n' 'Types: deb' "URIs: $base/apt" "Suites: $channel" 'Components: main' 'Architectures: amd64' \
        "Signed-By: $keyring" > /etc/apt/sources.list.d/kinamoci.sources
    # 署名や目次が合わないと、apt は警告だけで続けることがあるので、エラーにする
    apt-get -o APT::Update::Error-Mode=any update
    apt-get install -y --no-install-recommends kinamoci-ime
    got=$(dpkg-query -W -f '${Version}' kinamoci-ime)
else
    curl -fsSL "$base/rpm/kinamoci.repo" | sed "s|https://pkg.kinamoci.app|$base|" > /etc/yum.repos.d/kinamoci.repo
    repo=kinamoci
    if [[ "$channel" == rc ]]; then repo=kinamoci-rc; fi
    dnf -y --setopt=install_weak_deps=False --enable-repo="$repo" install kinamoci-ime
    got=$(rpm -q --qf '%{VERSION}-%{RELEASE}' kinamoci-ime)
fi
[[ "$got" == "$want" ]] || { echo "NG: 入った版が $got です($want のはず)" >&2; exit 1; }
echo "test-repo.sh: OK($channel $got)"
