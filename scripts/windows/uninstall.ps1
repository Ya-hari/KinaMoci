# KinaMoci の入力メソッドの登録を消す。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\uninstall.ps1          # 登録を消す
#   scripts\windows\uninstall.ps1 -Clean   # さらに、コピーした DLL のフォルダも消す(使用中のものは消せずに残る)
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。
param(
    [switch]$Clean,
    # 昇格し直した側のウィンドウで動いているとき(終わったときに、結果が読めるよう、Enter を待つ)
    [switch]$Elevated
)
$ErrorActionPreference = 'Stop'

function Wait-Enter {
    if ($Elevated) { Read-Host '結果を読んだら、Enter を押すと閉じます' | Out-Null }
}

try {
    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        Write-Host '管理者権限が必要です。昇格して、もう一度実行します...'
        $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Elevated')
        if ($Clean) { $argList += '-Clean' }
        $child = Start-Process powershell -Verb RunAs -ArgumentList $argList -Wait -PassThru
        exit $child.ExitCode
    }

    $clsid = '{2CAD496E-FA02-4ADF-997C-75CF3CB88486}'
    $clsidKey = "HKLM:\SOFTWARE\Classes\CLSID\$clsid\InprocServer32"
    if (Test-Path $clsidKey) {
        $dll = (Get-ItemProperty $clsidKey).'(default)'
        if ($dll -and (Test-Path $dll)) {
            Start-Process regsvr32 -ArgumentList '/s', '/u', "`"$dll`"" -Wait
            Write-Host "登録を消しました: $dll"
        } else {
            Write-Host "登録されている DLL が見つかりません($dll)。レジストリのキーだけを消します。"
            Remove-Item "HKLM:\SOFTWARE\Classes\CLSID\$clsid" -Recurse -Force
            if (Test-Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$clsid") {
                Remove-Item "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$clsid" -Recurse -Force
            }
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
    # 解除のあとで、選択中の入力メソッドの記録が、使えないものを指していないかを確かめる(読むだけ)
    Write-Host '--- 解除後の確認(選択中の入力メソッド)'
    & "$PSScriptRoot\status.ps1" -OnlySelectedProfile
    Wait-Enter
}
catch {
    Write-Host "失敗しました: $_" -ForegroundColor Red
    Write-Host $_.ScriptStackTrace
    Wait-Enter
    exit 1
}