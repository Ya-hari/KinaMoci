# KinaMoci の入力メソッド(kinamoci_tsf.dll)を、この PC に登録する。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\install.ps1                       # target\release\kinamoci_tsf.dll を登録
#   scripts\windows\install.ps1 -Dll C:\path\to.dll   # 別の DLL を登録
#
# DLL は、中身のハッシュ名のフォルダ(%ProgramFiles%\KinaMoci\<ハッシュ>\)にコピーしてから登録する。
# 使用中の DLL は上書きできないが、作り直すたびに別のフォルダになるので、アプリを閉じなくても登録し直せる。
# 登録すると、Win+Space の一覧に「日本語 - KinaMoci」が出る。既定の入力メソッドは変えない。
param(
    [string]$Dll = (Join-Path $PSScriptRoot '..\..\target\release\kinamoci_tsf.dll')
)
$ErrorActionPreference = 'Stop'

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host '管理者権限が必要です。昇格して、もう一度実行します...'
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath, '-Dll', (Resolve-Path $Dll).Path)
    Start-Process powershell -Verb RunAs -ArgumentList $argList -Wait
    exit 0
}

$Dll = (Resolve-Path $Dll).Path
$hash = (Get-FileHash $Dll -Algorithm SHA256).Hash.Substring(0, 12).ToLower()
$dest = Join-Path $env:ProgramFiles "KinaMoci\$hash"
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $Dll (Join-Path $dest 'kinamoci_tsf.dll') -Force
$target = Join-Path $dest 'kinamoci_tsf.dll'

# 前に登録した DLL があれば、先に登録を消す(CLSID が同じなので、上書きされるだけでも動くが、きれいにしておく)
$clsidKey = 'HKLM:\SOFTWARE\Classes\CLSID\{2CAD496E-FA02-4ADF-997C-75CF3CB88486}\InprocServer32'
if (Test-Path $clsidKey) {
    $old = (Get-ItemProperty $clsidKey).'(default)'
    if ($old -and (Test-Path $old) -and ($old -ne $target)) {
        Start-Process regsvr32 -ArgumentList '/s', '/u', "`"$old`"" -Wait
    }
}

$p = Start-Process regsvr32 -ArgumentList '/s', "`"$target`"" -Wait -PassThru
if ($p.ExitCode -ne 0) {
    Write-Host "登録に失敗しました(regsvr32 の終了コード $($p.ExitCode))。ログ: $env:LOCALAPPDATA\KinaMoci\log\tsf.log" -ForegroundColor Red
    exit $p.ExitCode
}
Write-Host "登録しました: $target"
Write-Host 'Win+Space で「日本語 - KinaMoci」を選ぶと使えます。元に戻すには、Win+Space で Microsoft IME を選ぶか、uninstall.ps1 を実行します。'
