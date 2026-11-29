# KinaMoci の入力メソッド(kinamoci_tsf.dll)を、この PC に登録する。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\install.ps1                       # target\release\kinamoci_tsf.dll を登録
#   scripts\windows\install.ps1 -Dll C:\path\to.dll   # 別の DLL を登録
# 登録のあとは、scripts\windows\status.ps1 で、登録の状態を確かめられる。
#
# DLL は、中身のハッシュ名のフォルダ(%ProgramFiles%\KinaMoci\<ハッシュ>\)にコピーしてから登録する。
# 使用中の DLL は上書きできないが、作り直すたびに別のフォルダになるので、アプリを閉じなくても登録し直せる。
# 登録すると、「キーボードの追加」の一覧と Win+Space に、「日本語 - KinaMoci」が出る。既定の入力メソッドは変えない。
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること。BOM がないと、Windows PowerShell 5.1(powershell.exe)が
# 日本語を旧コードとして読んで、構文エラーになる(昇格し直すときは、5.1 で動く)。
param(
    [string]$Dll = (Join-Path $PSScriptRoot '..\..\target\release\kinamoci_tsf.dll'),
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
        # 引数は、空白を含むパス(例: C:\Users\SHO TAKAHASHI\...)で分かれないよう、引用符で囲む
        $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Dll', "`"$((Resolve-Path $Dll).Path)`"", '-Elevated')
        $child = Start-Process powershell -Verb RunAs -ArgumentList $argList -Wait -PassThru
        exit $child.ExitCode
    }

    $Dll = (Resolve-Path $Dll).Path
    $hash = (Get-FileHash $Dll -Algorithm SHA256).Hash.Substring(0, 12).ToLower()
    $dest = Join-Path $env:ProgramFiles "KinaMoci\$hash"
    New-Item -ItemType Directory -Force $dest | Out-Null
    $target = Join-Path $dest 'kinamoci_tsf.dll'
    Copy-Item $Dll $target -Force
    Write-Host "DLL をコピーしました: $target"

    # 前に登録した DLL があれば、先に登録を消す(CLSID が同じなので、上書きされるだけでも動くが、きれいにしておく)
    $clsid = '{2CAD496E-FA02-4ADF-997C-75CF3CB88486}'
    $clsidKey = "HKLM:\SOFTWARE\Classes\CLSID\$clsid\InprocServer32"
    if (Test-Path $clsidKey) {
        $old = (Get-ItemProperty $clsidKey).'(default)'
        if ($old -and (Test-Path $old) -and ($old -ne $target)) {
            Start-Process regsvr32 -ArgumentList '/s', '/u', "`"$old`"" -Wait
        }
    }

    $p = Start-Process regsvr32 -ArgumentList '/s', "`"$target`"" -Wait -PassThru
    if ($p.ExitCode -ne 0) {
        throw "regsvr32 が失敗しました(終了コード $($p.ExitCode))。ログ: $env:LOCALAPPDATA\KinaMoci\log\tsf.log"
    }

    # 登録できたか、最低限の確認(くわしくは status.ps1)
    $missing = @()
    if (-not (Test-Path "HKLM:\SOFTWARE\Classes\CLSID\$clsid\InprocServer32")) { $missing += 'COM のクラス(HKLM\SOFTWARE\Classes\CLSID)' }
    if (-not (Test-Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$clsid")) { $missing += 'TSF の入力メソッド(HKLM\SOFTWARE\Microsoft\CTF\TIP)' }
    if ($missing.Count -gt 0) {
        throw "regsvr32 は成功と答えましたが、次の登録が見つかりません: $($missing -join '、')"
    }
    Write-Host "登録しました: $target" -ForegroundColor Green
    Write-Host '「設定 > 時刻と言語 > 言語と地域 > 日本語 > キーボードの追加」か、Win+Space で、「日本語 - KinaMoci」を選びます。'
    Write-Host '元に戻すには、Win+Space で元の入力メソッド(Google 日本語入力など)を選ぶか、uninstall.ps1 を実行します。状態は status.ps1 で確かめられます。'
    Wait-Enter
}
catch {
    Write-Host "失敗しました: $_" -ForegroundColor Red
    Write-Host $_.ScriptStackTrace
    Wait-Enter
    exit 1
}