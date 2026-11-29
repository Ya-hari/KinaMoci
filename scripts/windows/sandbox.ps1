# Windows サンドボックスの中で、KinaMoci の入力メソッドを登録して試す(本体の PC には何もインストールしない)。
# 最初の登録の確認用。サンドボックスは重いので、これで問題がなければ、あとは本体で install.ps1 を使う。
#
# 使い方: scripts\windows\sandbox.ps1     (先に cargo build --release -p kinamoci-tsf)
# サンドボックスが開くと、PowerShell が登録して、メモ帳が開く。メモ帳で Win+Space を押して「日本語 - KinaMoci」を選び、
# ローマ字を打つ(docs\windows.md の「試すこと」を参照)。
# 共有するのは、DLL と登録のスクリプトだけを置いた target\sandbox-stage(読み取り専用)。リポジトリ全体(work\ など)は渡さない。
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$dll = Join-Path $root 'target\release\kinamoci_tsf.dll'
if (-not (Test-Path $dll)) { throw "$dll がありません。先に cargo build --release -p kinamoci-tsf を実行してください" }

$stage = Join-Path $root 'target\sandbox-stage'
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $dll $stage
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'uninstall.ps1') $stage
Copy-Item (Join-Path $PSScriptRoot 'status.ps1') $stage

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
  </MappedFolders>
  <LogonCommand>
    <Command>powershell -NoExit -ExecutionPolicy Bypass -Command "&amp; C:\KinaMoci\install.ps1 -Dll C:\KinaMoci\kinamoci_tsf.dll; Start-Process notepad"</Command>
  </LogonCommand>
</Configuration>
"@ | Set-Content -Encoding UTF8 $wsb
Write-Host "サンドボックスを開きます: $wsb"
Start-Process $wsb
