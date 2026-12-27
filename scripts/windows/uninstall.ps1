# KinaMoci の入力メソッドの登録を消す。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\uninstall.ps1          # 登録を消す
#   scripts\windows\uninstall.ps1 -Clean   # さらに、コピーしたもの・スタートメニュー・「アプリと機能」の項目も消す(使用中のものは残る)
#   scripts\windows\uninstall.ps1 -Force   # KinaMoci 以外に使える日本語の入力メソッドがなくても、消す
#   scripts\windows\uninstall.ps1 -RemoveUserData  # 解除できたら、学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・ダウンロードしたモデル(音声入力と zenz)も消す(既定は残す。設定とログは残る)
#   scripts\windows\uninstall.ps1 -Pause   # 終わったときに、Enter を待つ(「アプリと機能」から実行するとき)
#   -Report: 窓を出さずに昇格し、段階・記録・失敗の理由・注意を「##」の行で出す。Enter を待たない。記録は %TEMP%\KinaMoci-uninstall.log に残る。
# 「アプリと機能」の「アンインストール」は、kinamoci-settings.exe --uninstall を実行する。それが %ProgramFiles%\KinaMoci\scripts\ の
# このスクリプトを -Clean -Report で動かして、結果をメッセージで出す(設定画面がないときは、このスクリプトを -Clean -Pause で実行する)。
#
# 入力できなくならないための決まり:
#  - 始める前に(昇格する前の、使っている本人のプロセスで)、KinaMoci 以外に使える日本語の入力メソッドがあるかを確かめる。
#    なければ、何も変更せずに止まる(-Force で、承知のうえで進める)
#  - regsvr32 の終了コードを見る。消えなかったものがあれば、COM のクラスと TSF の入力メソッドを別々に、直接消す。
#    それでも残ったら、失敗(終了コード 1)にして、復旧の案内を出す
#  - 終わったあとで、昇格する前の、本人のプロセスで、選択中の入力メソッドの記録を確かめる。使えないものを指していれば、
#    注意(終了コード 2)にして、復旧の案内を出す
#  - -Clean は、登録が消えたときだけ行う。サーバーの実行ファイルを消すので、先に、本人のサーバーを止める
#  - 登録が消えたら、更新の確かめの登録(HKLM の Run、kinamoci: のリンク、通知のアプリの名前)と、ログオンのときの起動(タスクスケジューラの \KinaMoci\ と、HKCU の Run)を外して、サーバーを止める。設定(%APPDATA%\KinaMoci)は消さない
#
# 終了コード: 0 = 消えた / 1 = 失敗(登録が残った、など)/ 2 = 消えたが、選択中の入力メソッドの記録に注意がある
# -Report で昇格した側だけは、親に結果を伝えるために、3 = 登録が残った / 16 以上 = 消えたが注意がある(下の $ElevatedWarnings の和)
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。
param(
    [switch]$Clean,
    # KinaMoci 以外に使える日本語の入力メソッドがなくても、消す
    [switch]$Force,
    # 解除できたら、いまの利用者の学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・ダウンロードしたモデルも消す。昇格した側には渡さない(別の管理者の %APPDATA% になりうる)
    [switch]$RemoveUserData,
    # 終わったときに、使っている本人のウィンドウで、Enter を待つ
    [switch]$Pause,
    # 昇格し直した側のウィンドウで動いているとき(終わったときに、結果が読めるよう、Enter を待つ。事前の確認は、昇格の前に済んでいる)
    [switch]$Elevated,
    # 窓を出さずに動かすとき(kinamoci-settings.exe --uninstall)
    [switch]$Report,
    # 昇格した側が、段階と記録を書くファイルの名前に使う(昇格した側が書く場所を、引数で変えられないように、形を決める)
    [ValidatePattern('^([0-9a-f]{32})?$')][string]$RunId = ''
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\server.ps1"
. "$PSScriptRoot\appentry.ps1"

$ReportEnabled = [bool]$Report
# 失敗したときの理由(##ERROR)
$errorCode = 'unknown'
$warnings = @()
function Add-Warning([string]$code) { if ($script:warnings -notcontains $code) { $script:warnings += $code } }
# 昇格した側の注意は、終了コードで親に伝える(インストール先を消すので、ファイルは置かない)
$ElevatedWarnings = [ordered]@{ leftover = 1; task = 2; startmenu = 4; entry = 8; update = 16 }

$elevatedLog = Join-Path (Get-InstallRoot) 'uninstall.log'
if ($Report) {
    if ($Elevated) {
        New-Item -ItemType Directory -Force (Get-InstallRoot) | Out-Null
        Get-ChildItem -LiteralPath (Get-InstallRoot) -File -Filter 'uninstall-progress-*.txt' | Remove-Item -Force -ErrorAction SilentlyContinue
        $ReportFile = Join-Path (Get-InstallRoot) "uninstall-progress-$RunId.txt"
        $log = $elevatedLog
    } else {
        $log = Join-Path $env:TEMP 'KinaMoci-uninstall.log'
    }
    try { Start-Transcript -LiteralPath $log -Force | Out-Null } catch { Write-Host "記録を残せません: $_" }
}

# 本人のサーバーを止める(使っている本人のプロセスで。ほかのユーザーのサーバーは、そのユーザーが止める)。
function Stop-ServerSide {
    if (-not $script:ctl) { return }
    if ((Test-ServerRunning $script:ctl) -eq $true) {
        Send-Report 'STEP' 'stopserver'
        if (Stop-KinaMociServer $script:ctl) { Write-Host 'サーバーを止めました。'; Send-Report 'LOG' 'server-stopped' }
        else {
            Write-Host 'サーバーを止められませんでした(固まっているおそれ。タスクマネージャーで kinamoci-server を終了してください)。' -ForegroundColor Yellow
            Add-Warning 'serverstop'
        }
    }
}

# 登録を消したあとの、本人側の後片付け: ログオンのときの起動を外して、サーバーを止める。
function Remove-ServerSide {
    # タスクは、昇格した側(Invoke-Unregister のあと)で消す。ここは、前の版の Run
    try { if (Remove-ServerRun) { Write-Host 'ログオンのときの起動を外しました(HKCU の Run)。'; Send-Report 'LOG' 'task-removed' } }
    catch { Write-Host "ログオンのときの起動を外せませんでした: $_" -ForegroundColor Yellow }
    Stop-ServerSide
}

# -RemoveUserData のとき、登録が消えたあとで、本人のプロセスで呼ぶ。
function Remove-SelectedUserData {
    if (-not $RemoveUserData) { return }
    if (-not (Stop-LeftoverServer)) {
        Write-Host 'サーバーが動いたままなので、学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・モデルは消していません。' -ForegroundColor Yellow
        Add-Warning 'datakept'
        return
    }
    $left = @(Remove-UserData)
    if ($left.Count -gt 0) {
        foreach ($f in $left) { Write-Host "消せませんでした: $f" -ForegroundColor Yellow }
        Add-Warning 'datakept'
        return
    }
    Write-Host '学習の記録・打ち間違いの記録・ユーザー辞書・取り込んだ辞書・モデルを消しました。'
    Send-Report 'LOG' 'data-removed'
}

function Wait-Enter {
    if ($Elevated -and -not $Report) { Read-Host '結果を読んだら、Enter を押すと閉じます' | Out-Null }
}

function Exit-Script([int]$code) {
    if (-not $Elevated) {
        foreach ($w in $script:warnings) { Send-Report 'WARN' $w }
        if ($Pause -and -not $Report) { Read-Host '結果を読んだら、Enter を押すと閉じます' | Out-Null }
    }
    exit $code
}

# 解除のあとで、選択中の入力メソッドの記録が、使えないものを指していないかを確かめる(読むだけ)。0 = 問題なし、2 = 注意。
function Invoke-PostCheck {
    Write-Host '--- 解除後の確認(選択中の入力メソッド)'
    Send-Report 'STEP' 'verify'
    # ファイル(status.ps1)は呼ばない。-Clean は、インストール先のスクリプトも消すため
    if (Test-SelectedProfile) { Send-Report 'LOG' 'selected-ok'; return 0 }
    Add-Warning 'selected'
    Write-Host '  どの入力メソッドも使えなくなったときは、Win+Space で入力メソッドを選び直すか、Win+R で ctfmon を実行してください。'
    return 2
}

# 登録を消す。消えなければ、例外にする。
function Invoke-Unregister {
    $reg = Get-KinaMociRegistration
    if (-not ($reg.Com -or $reg.Tip)) {
        Write-Host '登録されていません。'
        return
    }
    if ($reg.DllExists) {
        $code = Invoke-Regsvr32 $reg.DllPath -Unregister
        if ($code -ne 0) {
            Write-Host "regsvr32 /u が失敗しました(終了コード $code): $($reg.DllPath)。残っているキーを、直接消します。" -ForegroundColor Yellow
        } else {
            Write-Host "登録を消しました: $($reg.DllPath)"
        }
    } else {
        Write-Host "登録されている DLL が見つかりません($($reg.DllPath))。キーを直接消します。" -ForegroundColor Yellow
    }
    # 消えなかったものを、COM のクラスと TSF の入力メソッドで別々に、直接消す(片方だけ残っていても消せる)
    foreach ($k in @("HKLM:\SOFTWARE\Microsoft\CTF\TIP\$ClsidKinaMoci", "HKLM:\SOFTWARE\Classes\CLSID\$ClsidKinaMoci")) {
        if (Test-Path $k) {
            try { Remove-Item $k -Recurse -Force -ErrorAction Stop; Write-Host "キーを消しました: $k" }
            catch { Write-Host "キーを消せませんでした: $k ($_)" -ForegroundColor Red }
        }
    }
    $left = Get-KinaMociRegistration
    if ($left.Com -or $left.Tip) {
        $names = @()
        if ($left.Com) { $names += 'COM のクラス(HKLM\SOFTWARE\Classes\CLSID)' }
        if ($left.Tip) { $names += 'TSF の入力メソッド(HKLM\SOFTWARE\Microsoft\CTF\TIP)' }
        Write-RecoveryHint
        throw "登録が残っています: $($names -join '、')。サインアウトして、もう一度実行してください。"
    }
    Write-Host '登録は、残っていません。' -ForegroundColor Green
}

# サーバーを止めるための ctl(登録を消すと、場所が分からなくなるので、先に探しておく)
$ctl = $null
try {
    if (-not $Elevated) {
        Send-Report 'STEP' 'check'
        $ctl = Find-KinaMociCtl
        # 事前の確認は、使っている本人のプロセスで行う(昇格した側の HKCU は、別の管理者のものになりうる)
        $reg = Get-KinaMociRegistration
        if (($reg.Com -or $reg.Tip) -and -not $Force -and (Get-OtherJapaneseImeCount) -eq 0) {
            Write-Host '止めました(何も変更していません): KinaMoci 以外に、使える日本語の入力メソッドがありません。' -ForegroundColor Red
            Write-Host '  解除すると、どの入力メソッドも使えなくなるおそれがあります。'
            Write-Host '  先に、Microsoft IME を足してください(「設定 > 時刻と言語 > 言語と地域 > 日本語 > 言語のオプション > キーボードの追加」、'
            Write-Host '  または、スタートメニューの「KinaMoci の復旧」の段 2)。承知のうえで進めるときは、-Force を付けてください。'
            Write-Host '  KinaMoci を止めるだけなら、%LOCALAPPDATA%\KinaMoci\disable というファイルを作ります(docs\recovery.md)。'
            Send-Report 'ERROR' 'noime'
            Exit-Script 1
        }
        if (($reg.Com -or $reg.Tip) -and -not $Force) { Send-Report 'LOG' 'check-ime' }
    }
    if (-not (Test-Admin)) {
        Write-Host '管理者権限が必要です。昇格して、もう一度実行します...'
        $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Elevated')
        if ($Clean) { $argList += '-Clean' }
        if ($Force) { $argList += '-Force' }
        if ($Report) {
            $RunId = [guid]::NewGuid().ToString('N')
            $argList += @('-Report', '-RunId', $RunId)
        }
        # -Clean は、サーバーの実行ファイルを消すので、先に止める(動いたままだと、消せない)
        if ($Clean) { Stop-ServerSide }
        Send-Report 'STEP' 'admin'
        $errorCode = 'uac'
        $child = Start-Elevated $argList -Hidden:$Report
        $errorCode = 'unknown'
        if ($Report) {
            # 昇格した側が書いた段階と記録を、順に流す
            $progress = Join-Path (Get-InstallRoot) "uninstall-progress-$RunId.txt"
            $shown = 0
            do {
                $done = $child.HasExited
                $lines = @(Read-ReportLines $progress)
                for (; $shown -lt $lines.Count; $shown++) { Write-Host $lines[$shown] }
                if (-not $done) { Start-Sleep -Milliseconds 100 }
            } until ($done)
        }
        $child.WaitForExit()
        $code = $child.ExitCode
        if ($Report) {
            # 昇格した側の記録を、本人の記録にまとめる(注意のないときは、消されている)
            Get-Content -LiteralPath $elevatedLog -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  [admin] $_" }
            if ($code -ge 16) {
                foreach ($w in $ElevatedWarnings.Keys) { if (($code - 16) -band $ElevatedWarnings[$w]) { Add-Warning $w } }
                $code = 0
            }
            if ($code -ne 0) {
                Send-Report 'ERROR' $(if ($code -eq 3) { 'register' } else { 'unknown' })
                Exit-Script 1
            }
        }
        if ($code -ne 0) { Exit-Script $code }
        Remove-ServerSide
        Remove-SelectedUserData
        # 解除の後の確認は、昇格する前の、使っている本人のプロセスで行う
        if ((Invoke-PostCheck) -ne 0) { Write-RecoveryHint; Exit-Script 2 }
        Exit-Script 0
    }

    if (-not $Elevated -and $Clean) { Stop-ServerSide }
    # ここまで来たのは、管理者の確認が通ったあと
    Send-Report 'LOG' 'admin-ok'
    Send-Report 'STEP' 'unregister'
    $errorCode = 'register'
    Invoke-Unregister
    $errorCode = 'unknown'
    Send-Report 'LOG' 'unregistered'
    try { if ((Remove-ServerTasks) -gt 0) { Write-Host 'ログオンのときの起動を外しました(タスクスケジューラの \KinaMoci\)。'; Send-Report 'LOG' 'task-removed' } }
    catch {
        Write-Host "ログオンのときの起動のタスクを消せませんでした: $_(タスクスケジューラの KinaMoci フォルダから消してください)" -ForegroundColor Yellow
        Add-Warning 'task'
    }
    try { if (Unregister-UpdateCheck) { Write-Host '更新の確かめの登録を外しました。'; Send-Report 'LOG' 'update-removed' } }
    catch {
        Write-Host "更新の確かめの登録を消せませんでした: $_" -ForegroundColor Yellow
        Add-Warning 'update'
    }

    if ($Clean) {
        Send-Report 'STEP' 'remove'
        try { Remove-StartMenuShortcuts; Send-Report 'LOG' 'shortcuts-removed' }
        catch {
            Write-Host "スタートメニューのショートカットを消せませんでした: $_" -ForegroundColor Yellow
            Add-Warning 'startmenu'
        }
        $left = Remove-InstallFiles
        try { if (Remove-UninstallEntry) { Write-Host '「アプリと機能」の項目を消しました。'; Send-Report 'LOG' 'entry-removed' } }
        catch {
            Write-Host "「アプリと機能」の項目を消せませんでした: $_" -ForegroundColor Yellow
            Add-Warning 'entry'
        }
        foreach ($p in $left) { Write-Host "使用中のため残しました: $p(サインアウトか再起動のあとで、手で消せます)" -ForegroundColor Yellow }
        if ($left.Count -gt 0) { Add-Warning 'leftover' }
    }
    if (-not $Elevated) {
        Remove-ServerSide
        Remove-SelectedUserData
        if ((Invoke-PostCheck) -ne 0) { Write-RecoveryHint; Exit-Script 2 }
    }
    if ($Elevated -and $Report) {
        # 親が段階と記録を読み終わるのを待ってから、そのファイルを消す
        Start-Sleep -Milliseconds 700
        Remove-Item -LiteralPath $ReportFile -Force -ErrorAction SilentlyContinue
        $mask = 0
        foreach ($w in $warnings) { if ($ElevatedWarnings.Contains($w)) { $mask = $mask -bor $ElevatedWarnings[$w] } }
        if ($mask -ne 0) { exit (16 + $mask) }
        # 注意がなければ、記録は残さない。残っていると、インストール先のフォルダが消えない
        try { Stop-Transcript | Out-Null } catch { }
        Remove-Item -LiteralPath $elevatedLog -Force -ErrorAction SilentlyContinue
        $root = Get-InstallRoot
        if ((Test-Path -LiteralPath $root) -and -not (Get-ChildItem -LiteralPath $root -Force)) { Remove-Item -LiteralPath $root -Force -ErrorAction SilentlyContinue }
        exit 0
    }
    Wait-Enter
    Exit-Script 0
}
catch {
    Write-Host "失敗しました: $_" -ForegroundColor Red
    Write-Host $_.ScriptStackTrace
    if ($Elevated -and $Report -and $errorCode -eq 'register') { exit 3 }
    Send-Report 'ERROR' $errorCode
    Wait-Enter
    Exit-Script 1
}
