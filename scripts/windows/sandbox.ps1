# Windows サンドボックスの中で、KinaMoci の入力メソッドを登録して試す(本体の PC には何もインストールしない)。
# 最初の登録の確認用。サンドボックスは重いので、これで問題がなければ、あとは本体で install.ps1 を使う。
#
# 使い方: scripts\windows\sandbox.ps1     (先に cargo build --release -p kinamoci-tsf)
# サンドボックスが開くと、PowerShell が登録して、メモ帳が開く。メモ帳で Win+Space を押して「日本語 - KinaMoci」を選び、
# ローマ字を打つ(docs\dev\windows.md の「試すこと」を参照)。
# 共有するのは、DLL・サーバー・登録のスクリプトだけを置いた target\sandbox-stage(読み取り専用)と、辞書のある build\(読み取り専用。コピーしない)。リポジトリ全体(work\ など)は渡さない。
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$dll = Join-Path $root 'target\release\kinamoci_tsf.dll'
$server = Join-Path $root 'target\release\kinamoci-server.exe'
$ctl = Join-Path $root 'target\release\kinamoci-ctl.exe'
$data = Join-Path $root 'build'
if (-not (Test-Path $dll)) { throw "$dll がありません。先に cargo build --release -p kinamoci-tsf -p kinamoci-server を実行してください" }
foreach ($f in @($server, $ctl)) { if (-not (Test-Path $f)) { throw "$f がありません。先に cargo build --release -p kinamoci-tsf -p kinamoci-server を実行してください" } }
if (-not (Test-Path $data)) { throw "辞書のフォルダ $data がありません" }

$stage = Join-Path $root 'target\sandbox-stage'
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $dll $stage
Copy-Item $server $stage
Copy-Item $ctl $stage
Copy-Item (Join-Path $PSScriptRoot 'server.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'uninstall.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'status.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'common.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'recover.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'recover.cmd') $stage

$wsb = Join-Path $root 'target\kinamoci.wsb'
@"
<Configuration>
  <Networking>Disable</Networking>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$stage</HostFolder>
      <SandboxFolder>C:\KinaMoci</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
    <MappedFolder>
      <HostFolder>$data</HostFolder>
      <SandboxFolder>C:\KinaMociData</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>powershell -NoExit -ExecutionPolicy Bypass -Command "&amp; C:\KinaMoci\install.ps1 -Dll C:\KinaMoci\kinamoci_tsf.dll -Server C:\KinaMoci\kinamoci-server.exe -Ctl C:\KinaMoci\kinamoci-ctl.exe -DataDir C:\KinaMociData -AllowNoMicrosoftIme; Start-Process notepad"</Command>
  </LogonCommand>
</Configuration>
"@ | Set-Content -Encoding UTF8 $wsb
Write-Host "サンドボックスを開きます: $wsb"
Start-Process $wsb
