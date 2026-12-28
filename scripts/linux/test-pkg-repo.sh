#!/usr/bin/env bash
# pkg-repo.py を、その場で作った鍵と、中身のない小さなパッケージで確かめる。R2 は使わず、手元のフォルダに置く。
# 使い方: test-pkg-repo.sh <出力先(ないフォルダ)>     終わったあと、出力先を HTTP で出せば、test-repo.sh で入れてみることができる
# 要るもの: nfpm、apt-ftparchive(apt-utils)、createrepo_c、rpm、gpg、python3
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
site=$1
[[ ! -e "$site" ]] || { echo "もうあります: $site" >&2; exit 2; }
mkdir -p "$site"
site=$(cd "$site" && pwd)
work=$(mktemp -d)
trap 'gpgconf --homedir "$work/owner" --kill all; gpgconf --homedir "$work/actions" --kill all; rm -rf "$work"' EXIT
fail() { echo "NG: $1" >&2; exit 1; }
refuse() { # 理由の一部 コマンド…
    local want=$1 out
    shift
    if out=$("$@" 2>&1); then fail "断るはずが、通りました: $want"; fi
    grep -qF "$want" <<<"$out" || fail "「$want」で断るはずが: $out"
}
repo() { python3 "$here/pkg-repo.py" "$@"; }

# 持ち主の鍵の代わり: 主鍵(証明だけ)と、署名用の副鍵。形は本物と同じ RSA 4096
export PKG_GPG_PASSPHRASE='test pass'
owner() { GNUPGHOME="$work/owner" gpg --batch --quiet --pinentry-mode loopback --passphrase "$PKG_GPG_PASSPHRASE" "$@"; }
fingerprints() { owner --list-keys --with-colons "$1" | awk -F: '$1 == "fpr" { print $10 }'; }
install -d -m 0700 "$work/owner" "$work/actions"
owner --quick-gen-key 'KinaMoci Test' rsa4096 cert never
primary=$(fingerprints 'KinaMoci Test' | sed -n 1p)
owner --quick-add-key "$primary" rsa4096 sign 1y
signing=$(fingerprints "$primary" | sed -n 2p)
key="$work/key.asc"
owner --armor --export "$primary" > "$key"
owner --quick-gen-key 'Someone Else' rsa4096 cert never
owner --armor --export 'Someone Else' > "$work/other.asc"
export GNUPGHOME="$work/actions"
keys=(--public-key "$key" --signing-key "$signing")

echo "== 鍵の確かめ"
refuse '決めた指紋と違います' repo check-key --public-key "$work/other.asc" --primary "$primary" --signing-key "$signing"
owner --armor --export-secret-keys "$primary" > "$work/secret.asc"
refuse '秘密鍵が入っています' repo check-key --public-key "$work/secret.asc" --primary "$primary" --signing-key "$signing"
PKG_GPG_SUBKEY=$(cat "$work/secret.asc") refuse '主鍵の秘密鍵' repo import-key --primary "$primary" "${keys[@]}"
gpgconf --kill all
rm -rf "$GNUPGHOME"
install -d -m 0700 "$GNUPGHOME"
PKG_GPG_SUBKEY=$(owner --armor --export-secret-subkeys "$signing!") repo import-key --primary "$primary" "${keys[@]}"

make() { # 版 先行版の印 出力先
    mkdir -p "$3"
    printf '%s\n' 'name: kinamoci-ime' 'arch: amd64' 'version_schema: none' "version: $1" "prerelease: \"$2\"" 'release: "1"' \
        'maintainer: test' 'description: test' > "$work/nfpm.yaml"
    for format in deb rpm; do nfpm package --config "$work/nfpm.yaml" --packager "$format" --target "$3/" >/dev/null; done
    repo sign-rpm "${keys[@]}" "$3"/*.rpm >/dev/null
}
publish() { # 通道 フォルダ
    repo publish --store "$site" --channel "$1" --repo-file "$here/../../packaging/linux/repo/kinamoci.repo" "${keys[@]}" "$2"/*.deb "$2"/*.rpm
}
release() { make "$1" "$2" "$work/$1$2"; publish "$3" "$work/$1$2" >/dev/null; }
later() { find "$site" -type f -exec touch -d "$1" {} +; } # 置いたファイルを、全部古くする
debs() { (cd "$site/apt/pool/main/k/kinamoci-ime" && ls) | sed 's/kinamoci-ime_//; s/-1_amd64.deb//' | sort -V | tr '\n' ' '; }
rpms() { (cd "$site/rpm/$1/x86_64/Packages" && ls) | sed 's/kinamoci-ime-//; s/-1.x86_64.rpm//' | sort -V | tr '\n' ' '; }
listed() { sed -n 's/^Version: \(.*\)-1$/\1/p' "$site/apt/dists/$1/main/binary-amd64/Packages" | sort -V | tr '\n' ' '; }
same() { [[ "$1" == "$2" ]] || fail "$3: 「$1」(「$2」のはず)"; }

echo "== 署名のない .rpm と、通道の違う版は断る"
mkdir "$work/unsigned"
make 1.0.0 '' "$work/signed"
printf '%s\n' 'name: kinamoci-ime' 'arch: amd64' 'version: 1.0.0' 'release: "1"' 'maintainer: test' 'description: x' > "$work/nfpm.yaml"
for format in deb rpm; do nfpm package --config "$work/nfpm.yaml" --packager "$format" --target "$work/unsigned/" >/dev/null; done
refuse '署名を確かめられません' publish stable "$work/unsigned"
refuse '置く名前ではありません' publish rc "$work/signed"
[[ -z "$(find "$site" -type f)" ]] || fail "断ったのに、置きました"

echo "== 残す数。外れたものは、すぐには消さない"
for v in 1.1.0 1.1.1 1.2.0; do release "$v" '' stable; done
release 1.10.0 '' stable # 文字の順では 1.2.0 より前
same "$(listed stable)" '1.1.1 1.2.0 1.10.0 ' '目次(stable)'
same "$(debs)" '1.1.0 1.1.1 1.2.0 1.10.0 ' '外れた直後の .deb'
same "$(rpms stable)" '1.1.0 1.1.1 1.2.0 1.10.0 ' '外れた直後の .rpm'

echo "== 1 日たつ前に次を出しても、消さない"
release 1.10.1 '' stable
same "$(debs)" '1.1.0 1.1.1 1.2.0 1.10.0 1.10.1 ' '1 日たつ前の .deb'

echo "== 1 日たったら、前から外れていたものだけを消す(今回外れた 1.2.0 は残す)"
later '2 days ago'
release 1.10.2 '' stable
same "$(listed stable)" '1.10.0 1.10.1 1.10.2 ' '1 日たったあとの目次'
same "$(debs)" '1.2.0 1.10.0 1.10.1 1.10.2 ' '1 日たったあとの .deb'
same "$(rpms stable)" '1.2.0 1.10.0 1.10.1 1.10.2 ' '1 日たったあとの .rpm'
same "$(find "$site/apt/dists/stable/main/binary-amd64/by-hash/SHA256" -type f | wc -l)" 6 'by-hash の数'
same "$(find "$site/rpm/stable/x86_64/repodata" -type f -name '*-*' | wc -l)" 9 'repodata の数'

echo "== rc は別に数え、stable に触らない"
for n in 1 2 3; do release 1.11.0 "rc.$n" rc; done
same "$(listed rc)" '1.11.0~rc.2 1.11.0~rc.3 ' '目次(rc)'
same "$(listed stable)" '1.10.0 1.10.1 1.10.2 ' 'rc を出したあとの stable'
same "$(rpms rc)" '1.11.0~rc.1 1.11.0~rc.2 1.11.0~rc.3 ' 'rc の .rpm'
later '2 days ago'
publish rc "$work/1.11.0rc.3" >/dev/null
same "$(rpms rc)" '1.11.0~rc.2 1.11.0~rc.3 ' '1 日たったあとの rc の .rpm'
same "$(debs)" '1.2.0 1.10.0 1.10.1 1.10.2 1.11.0~rc.2 1.11.0~rc.3 ' 'rc を消したあとの .deb'

echo "== 同じ版のやり直しは通り、中身の違う同じ名前と、古い版は断る"
before=$(sha256sum "$site/apt/pool/main/k/kinamoci-ime/kinamoci-ime_1.10.2-1_amd64.deb")
publish stable "$work/1.10.2" >/dev/null
same "$(sha256sum "$site/apt/pool/main/k/kinamoci-ime/kinamoci-ime_1.10.2-1_amd64.deb")" "$before" 'やり直したあとの中身'
cp -R "$work/1.10.2" "$work/changed"
echo x >> "$work/changed/kinamoci-ime_1.10.2-1_amd64.deb"
refuse '中身の違うファイル' publish stable "$work/changed"
refuse '版より古い' publish stable "$work/1.1.0"

echo "== 署名と公開鍵"
gpgv --keyring "$site/keys/kinamoci-archive-keyring.gpg" "$site/apt/dists/stable/InRelease" 2>/dev/null || fail 'InRelease の署名'
gpgv --keyring "$site/keys/kinamoci-archive-keyring.gpg" "$site/rpm/rc/x86_64/repodata/repomd.xml.asc" "$site/rpm/rc/x86_64/repodata/repomd.xml" 2>/dev/null ||
    fail 'repomd.xml の署名'
if grep -rlq 'PRIVATE KEY' "$site"; then fail '秘密鍵が、置き場所に出ています'; fi

echo "== 試し: S3 の形でも、test/ の下だけに置き、消したら何も残らない"
mkdir -p "$work/bin" "$work/s3/bucket/apt"
echo keep > "$work/s3/bucket/apt/keep"
# aws s3api の代わり。バケットを、手元のフォルダに見立てる
cat > "$work/bin/aws" <<'EOS'
#!/usr/bin/env python3
import datetime, json, os, pathlib, shutil, sys
op, rest = sys.argv[2], sys.argv[3:]
opts, files = {}, []
while rest:
    a = rest.pop(0)
    if a.startswith("--"):
        opts[a] = rest.pop(0)
    else:
        files.append(a)
root = pathlib.Path(os.environ["FAKE_S3"], opts["--bucket"])
if op == "list-objects-v2":
    found = [p for p in root.rglob("*") if p.is_file() and p.relative_to(root).as_posix().startswith(opts["--prefix"])]
    time = lambda p: datetime.datetime.fromtimestamp(p.stat().st_mtime, datetime.timezone.utc).isoformat()
    print(json.dumps({"Contents": [{"Key": p.relative_to(root).as_posix(), "LastModified": time(p)} for p in found]}))
    sys.exit()
path = root / opts["--key"]
if op == "get-object":
    shutil.copyfile(path, files[0])
elif op == "put-object":
    if opts.get("--if-none-match") == "*" and path.exists():
        sys.exit("PreconditionFailed")
    path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(opts["--body"], path)
elif op == "delete-object":
    path.unlink()
else:
    sys.exit(f"unknown: {op}")
EOS
chmod +x "$work/bin/aws"
export FAKE_S3="$work/s3"
trial=s3://bucket/test/1-1
outside() { (cd "$work/s3/bucket" && find . -type f -not -path './test/1-1/*' | tr '\n' ' '); }
for _ in 1 2; do PATH="$work/bin:$PATH" site=$trial publish stable "$work/1.10.2" >/dev/null; done
same "$(outside)" './apt/keep ' '試しの場所の外'
[[ -f "$work/s3/bucket/test/1-1/apt/dists/stable/InRelease" ]] || fail '試しの場所に、目次がありません'
PATH="$work/bin:$PATH" repo check-trial --store "$trial" --public-key "$key" "$work/1.10.2"/*.deb
for bad in s3://bucket s3://bucket/test s3://bucket/test/ s3://bucket/apt s3://bucket/test/../apt; do
    PATH="$work/bin:$PATH" refuse '試しの場所は' repo clean-trial --store "$bad"
done
PATH="$work/bin:$PATH" repo clean-trial --store "$trial"
same "$(cd "$work/s3/bucket" && find . -type f | tr '\n' ' ')" './apt/keep ' '試しを消したあと'

echo 'test-pkg-repo.sh: OK'
