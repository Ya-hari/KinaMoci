-- pkg.kinamoci.app から落とされた回数。ファイルの名前と回数だけを残し、時刻、IP アドレス、国、User-Agent は入れない
CREATE TABLE pkg_downloads (
  file TEXT PRIMARY KEY,          -- 例: kinamoci-ime_1.1.0-1_amd64.deb、packs/names/1
  count INTEGER NOT NULL
) WITHOUT ROWID;
