# 配布する zip の中身を集めて、zip と SHA256SUMS.txt を作る。リリースのワークフローと、手元の確認で使う。
# 登録やインストールは、何もしない(ファイルを、-OutDir に作るだけ)。
#
# 使い方(リポジトリのルートで):
#   cargo build --release -p kinamoci-tsf -p kinamoci-server -p kinamoci-settings -p kinamoci-voice -p kinamoci-dictool
#   (crates\kinamoci-zenz に移って)cargo build --release
#   gh release download onnxruntime-1.32.0 --dir build\onnxruntime   (音声入力の onnxruntime.dll。docs\dev\voice-input.md)
#   (build\ に辞書を作る。README の「辞書を作る」)
#   gh release download lm-v1 --pattern lm.kmlm --dir build   (言語モデル。docs\dev\corpus.md の「配るモデル」)
#   gh release download names-v1 --pattern names.kmdic --dir build   (固有名詞パック。docs\dev\packs.md)
#   gh release download zenz-v1 --pattern 'zenz.gguf*' --dir build   (zenz の補正のモデル)
#   cargo about generate --workspace --locked -o THIRD-PARTY-LICENSES.html packaging/about.hbs
#   cargo about generate --manifest-path crates/kinamoci-zenz/Cargo.toml -c about.toml --locked -o THIRD-PARTY-LICENSES-zenz.html packaging/about.hbs
#   packaging\package.ps1 -Version 0.1.0 -ThirdPartyLicenses THIRD-PARTY-LICENSES.html
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$ThirdPartyLicenses,
    [string]$ZenzLicenses = (Join-Path $PSScriptRoot '..\THIRD-PARTY-LICENSES-zenz.html'),
    [string]$Zenz = (Join-Path $PSScriptRoot '..\crates\kinamoci-zenz\target\release\kinamoci-zenz.exe'),
    # onnxruntime.dll・LICENSE・ThirdPartyNotices.txt のあるフォルダ
    [string]$OnnxRuntimeDir = (Join-Path $PSScriptRoot '..\build\onnxruntime'),
    [string]$BinDir = (Join-Path $PSScriptRoot '..\target\release'),
    [string]$DataDir = (Join-Path $PSScriptRoot '..\build'),
    [string]$OutDir = (Join-Path $PSScriptRoot '..\dist'),
    [string]$SourceUrl = "https://github.com/Ya-hari/KinaMoci-ime/tree/v$Version"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$BinDir = (Resolve-Path $BinDir).Path
$DataDir = (Resolve-Path $DataDir).Path
$ThirdPartyLicenses = (Resolve-Path $ThirdPartyLicenses).Path

$name = "KinaMoci-$Version-windows-x64"
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$pkg = Join-Path $OutDir $name
if (Test-Path $pkg) { throw "すでにあります。消してから実行してください: $pkg" }

# リポジトリから入れた文書。あとで、リンクを配布物の形に合わせて直す
$documents = New-Object System.Collections.Generic.List[string]

# 1 つでも足りなければ、ここで止まる
function Add-File([string]$from, [string]$to) {
    if (-not (Test-Path -LiteralPath $from)) { throw "ファイルがありません: $from" }
    $dest = Join-Path $pkg $to
    New-Item -ItemType Directory -Force (Split-Path $dest) | Out-Null
    Copy-Item -LiteralPath $from -Destination $dest
    if ($from.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) { $documents.Add("$to=$($from.Substring($root.Length + 1))") }
}

$binaries = @('kinamoci_tsf.dll', 'kinamoci-server.exe', 'kinamoci-ctl.exe', 'kinamoci-settings.exe', 'kinamoci-voice.exe' | ForEach-Object { Join-Path $BinDir $_ })
$binaries += $Zenz
foreach ($path in $binaries + (Join-Path $OnnxRuntimeDir 'onnxruntime.dll')) {
    $b = Split-Path -Leaf $path
    Add-File $path "bin\$b"
    # C ランタイムは、静的に取り込む(.cargo/config.toml)。RUSTFLAGS を設定してビルドすると、この設定が効かなくなる
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $pkg "bin\$b")))
    if ($text -match '(?i)vcruntime140|msvcp140') { throw "$b が Visual C++ のランタイムに依存しています(RUSTFLAGS を設定せずにビルドしてください)" }
}

# 版の情報(製品名・版・説明・著作権)が入っていること。コード署名の申し込みで要る
& (Join-Path $PSScriptRoot 'check-version-info.ps1') -Version $Version -Files $binaries

$data = 'base-mozc.kmdic', 'sudachi.kmdic', 'jmdict.kmdic', 'zipcode.kmdic', 'english.kmdic', 'english-wiki.kmdic', 'english-wiktionary.kmdic', 'names.kmdic', 'literature.kmdic', 'otaku.kmdic', 'law.kmdic', 'it.kmdic', 'medical.kmdic', 'mozc.kmcon', 'lm.kmlm', 'typed-lang.tsv', 'wikipedia-spellings.tsv', 'zenz.gguf', 'zenz.gguf.meta.json'
foreach ($d in $data) { Add-File (Join-Path $DataDir $d) "data\$d" }

# bin\ と data\ の SHA-256 の一覧。install.ps1 が、入れ直しのとき、270MB の辞書を読み直さずに「同じ内容か」を決めるのに使う
$manifest = foreach ($f in (Get-ChildItem -LiteralPath (Join-Path $pkg 'bin'), (Join-Path $pkg 'data') -File | Sort-Object FullName)) {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLower(), $f.FullName.Substring($pkg.Length + 1).Replace('\', '/')
}
[IO.File]::WriteAllText((Join-Path $pkg 'manifest.sha256'), (($manifest -join "`n") + "`n"))

foreach ($s in 'install.ps1', 'uninstall.ps1', 'status.ps1', 'recover.ps1', 'recover.cmd', 'common.ps1', 'server.ps1', 'appentry.ps1') {
    Add-File (Join-Path $root "scripts\windows\$s") "scripts\windows\$s"
}
foreach ($s in 'install.cmd', 'uninstall.cmd', 'status.cmd') { Add-File (Join-Path $root "packaging\zip\$s") $s }
Add-File (Join-Path $root 'docs\guide\windows.md') 'INSTALL.md'
Add-File (Join-Path $root 'assets\brand\kinamoci.ico') 'kinamoci.ico'
# install.ps1 が、「アプリと機能」の版に使う
[IO.File]::WriteAllText((Join-Path $pkg 'VERSION'), "$Version`n")
Add-File (Join-Path $root 'docs\guide\recovery.md') 'docs\recovery.md'
Add-File (Join-Path $root 'docs\dev\windows-safety.md') 'docs\windows-safety.md'

Add-File (Join-Path $root 'LICENSE-MIT') 'licenses\LICENSE-MIT'
Add-File (Join-Path $root 'LICENSE-APACHE') 'licenses\LICENSE-APACHE'
Add-File (Join-Path $root 'THIRD-PARTY-NOTICES.md') 'licenses\THIRD-PARTY-NOTICES.md'
Add-File $ThirdPartyLicenses 'licenses\THIRD-PARTY-LICENSES.html'
Add-File $ZenzLicenses 'licenses\THIRD-PARTY-LICENSES-zenz.html'
foreach ($f in 'LICENSE', 'ThirdPartyNotices.txt') { Add-File (Join-Path $OnnxRuntimeDir $f) "licenses\onnxruntime\$f" }

# 辞書の表示と、同梱が必要な文書。パスに手元の場所が出ないように、data の中で実行する
$dictool = Join-Path $BinDir 'kinamoci-dictool.exe'
if (-not (Test-Path -LiteralPath $dictool)) { throw "ファイルがありません: $dictool" }
$previous = [Console]::OutputEncoding
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
Push-Location (Join-Path $pkg 'data')
try {
    # zenz.gguf の出典は、隣の zenz.gguf.meta.json から読む
    $packs = @($data | Where-Object { $_ -notlike '*.meta.json' })
    $markdown = & $dictool licenses @packs --format markdown
    if ($LASTEXITCODE -ne 0) { throw 'kinamoci-dictool licenses が失敗しました' }
    & $dictool licenses @packs --notices-dir (Join-Path $pkg 'licenses\data') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw '同梱する文書を書き出せませんでした' }
} finally {
    Pop-Location
    [Console]::OutputEncoding = $previous
}
$header = @(
    '# 辞書と言語モデルのライセンス', '',
    '`data\` の辞書・連接表・言語モデル(lm.kmlm)・英語の見分けの表(typed-lang.tsv)・英語のつづりの表(wikipedia-spellings.tsv)・zenz の補正のモデル(zenz.gguf)の出典です。同梱が必要な文書は、`licenses\data\` にあります。', ''
)
[IO.File]::WriteAllLines((Join-Path $pkg 'licenses\DATA-LICENSES.md'), [string[]]($header + $markdown))

[IO.File]::WriteAllLines((Join-Path $pkg 'SOURCE.txt'), [string[]]@(
    "KinaMoci $Version のソースコード(依存の版は Cargo.lock):", $SourceUrl,
    'onnxruntime.dll に入っている Eigen(MPL-2.0。修正を当てたもの)のソースコード: 同じリリースの eigen-*.tar.gz',
    'https://github.com/Ya-hari/KinaMoci-ime/releases'
))

# 文書のリンクを配布物の形に合わせて直し、開けないリンクがあれば止める(Python が要る)
& python (Join-Path $root 'scripts\docs\package_links.py') $pkg @documents
if ($LASTEXITCODE -ne 0) { throw '配布物の文書に、開けないリンクがあります' }

$zip = Join-Path $OutDir "$name.zip"
if (Test-Path $zip) { throw "すでにあります。消してから実行してください: $zip" }
# Compress-Archive は使わない(Windows PowerShell 5.1 では、zip の中の区切りが「\」になる)
& (Join-Path $env:SystemRoot 'System32\tar.exe') -a -c -f $zip -C $OutDir $name
if ($LASTEXITCODE -ne 0) { throw 'zip を作れませんでした' }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS.txt'), "$hash  $name.zip`n")
Write-Host "作りました: $zip"
Write-Host "SHA256: $hash"
