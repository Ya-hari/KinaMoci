# KinaMoci の入力メソッドの登録を消す。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\uninstall.ps1          # 登録を消す
#   scripts\windows\uninstall.ps1 -Clean   # さらに、コピーした DLL のフォルダも消す(使用中のものは消せずに残る)
param([switch]$Clean)
$ErrorActionPreference = 'Stop'

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host '管理者権限が必要です。昇格して、もう一度実行します...'
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $PSCommandPath)
    if ($Clean) { $argList += '-Clean' }
    Start-Process powershell -Verb RunAs -ArgumentList $argList -Wait
    exit 0
}

$clsidKey = 'HKLM:\SOFTWARE\Classes\CLSID\{2CAD496E-FA02-4ADF-997C-75CF3CB88486}\InprocServer32'
if (Test-Path $clsidKey) {
    $dll = (Get-ItemProperty $clsidKey).'(default)'
    if ($dll -and (Test-Path $dll)) {
        Start-Process regsvr32 -ArgumentList '/s', '/u', "`"$dll`"" -Wait
        Write-Host "登録を消しました: $dll"
    } else {
        Write-Host "登録されている DLL が見つかりません($dll)。レジストリのキーだけを消します。"
        Remove-Item 'HKLM:\SOFTWARE\Classes\CLSID\{2CAD496E-FA02-4ADF-997C-75CF3CB88486}' -Recurse -Force
    }
} else {
    Write-Host '登録されていません。'
}

if ($Clean) {
    $root = Join-Path $env:ProgramFiles 'KinaMoci'
    if (Test-Path $root) {
        Get-ChildItem $root -Directory | ForEach-Object {
            try { Remove-Item $_.FullName -Recurse -Force -ErrorAction Stop; Write-Host "削除: $($_.FullName)" }
            catch { Write-Host "使用中のため残しました: $($_.FullName)(アプリを閉じるか、再起動のあとに消えます)" }
        }
    }
}
