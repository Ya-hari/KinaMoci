# apt と dnf の置き場所(pkg.kinamoci.app)に置くもの

- `kinamoci.repo`: dnf の設定ファイル。`rpm/kinamoci.repo` に置く
- `kinamoci-archive-keyring.asc`: 署名を確かめる公開鍵。`keys/` に置く。`.gpg` は、これから作る(中身は同じ)

公開鍵のファイルがない間は、`pkg.yml` は公開しない。置くときは、秘密鍵ではないことと、指紋を確かめる(`pkg.yml` も確かめる)。

| 鍵 | 指紋 |
|---|---|
| 主鍵 | `F7BAA111CC032A4A459AC829D9A6F9FEBB67DFDF` |
| 署名用の副鍵(2028-12-27 まで) | `E26EBFB811DDB9D7C362B6F017E17F16AC7E5119` |

副鍵を替えるときは、このファイルと、`pkg.yml` の `SIGNING_KEY` を直す。
