# KinaMoci の入力メソッド(kinamoci_tsf.dll)を、この PC に登録する。管理者権限が必要(足りなければ、昇格し直す)。
#
# 使い方:
#   scripts\windows\install.ps1                       # target\release\kinamoci_tsf.dll を登録
#   scripts\windows\install.ps1 -Dll C:\path\to.dll   # 別の DLL を登録
#   scripts\windows\install.ps1 -AllowNoMicrosoftIme  # Microsoft IME が言語リストになくても、登録する(使い捨ての環境用)
#   scripts\windows\install.ps1 -NoServer             # サーバーと辞書を入れずに、DLL だけ登録する(変換はできない。ひらがなで打てるだけ)
#   scripts\windows\install.ps1 -LogonStart off       # ログオンのときに、サーバーを起動しない(入力を始めると、DLL が起動する)
#   scripts\windows\install.ps1 -StartMenu off        # スタートメニューに「KinaMoci の設定」を出さない(「KinaMoci の復旧」は、常に出す)
#   scripts\windows\install.ps1 -UpdateCheck off      # 新しい版が出ていないかを、確かめない(設定画面でも変えられる。docs\dev\update.md)
# 3 つは、指定しなければ、前に入れたときのまま(初めてなら on)。
#   -Report: setup.exe が使う。窓を出さずに昇格し、段階と失敗の理由を「##」の行で出し、Enter を待たない。
#            記録は %TEMP%\KinaMoci-setup.log に残る。
# 先に、cargo build --release -p kinamoci-tsf -p kinamoci-server を実行する。辞書は、既定で、リポジトリの build\(-DataDir で変える)。
# 登録のあとは、scripts\windows\status.ps1 で、登録の状態を確かめられる。
#
# DLL・サーバー(kinamoci-server.exe)・kinamoci-ctl.exe は、中身のハッシュ名のフォルダ(%ProgramFiles%\KinaMoci\<ハッシュ>\)にコピーしてから登録する。
# 辞書は、共通のフォルダ(%ProgramFiles%\KinaMoci\data\)にコピーする(同じ内容なら、コピーしない。一時の名前に書いてから、付け替える)。
# 使用中の DLL は上書きできないが、作り直すたびに別のフォルダになるので、アプリを閉じなくても登録し直せる。
# サーバーの隣に、設定画面(kinamoci-settings.exe)・音声入力(kinamoci-voice.exe と onnxruntime.dll)・zenz の補正(kinamoci-zenz.exe)があれば、同じフォルダにコピーする。
# 登録のあと、解除と復旧のスクリプト・文書・ライセンスをコピーし、「アプリと機能」とスタートメニューに出す(appentry.ps1)。
# 登録すると、「キーボードの追加」の一覧と Win+Space に、「日本語 - KinaMoci」が出る。既定の入力メソッドは変えない。
#
# 入力できなくならないための決まり:
#  - 始める前に(昇格する前の、使っている本人のプロセスで)、Microsoft IME が日本語の言語リストにあるかを確かめる。
#    なければ、何も変更せずに止まる(戻り先がないと、解除したときに、どの入力メソッドも使えなくなるおそれがあるため)
#  - 更新のとき、古い登録を先に消さない(クラス ID が同じなので、上書きで足りる)。登録に失敗したら、
#    更新なら古い DLL を登録し直し、初めての登録なら、途中までの登録とコピーしたフォルダを消す
#  - 古い版のフォルダは、新しい版の登録がそろったあとにだけ消す。1 つ前の版と、使用中の版は残す(Remove-OldVersions)
#    残した版の設定画面は、新しい版のものに置き換える(Update-OldSettings)
#  - 「成功」の判定は、COM のクラス・DLL のパス・TSF の入力メソッド・プロファイル・カテゴリが、全部そろっていること
#  - サーバーが動いていれば、コピーの前に、本人のプロセスで止める(辞書は、動いているサーバーが開いたままなので、置き換えられない)。
#    止められなければ、何も変更せずに止まる。登録が失敗したら、止めたサーバーを、元の場所から起動し直す
#  - 登録が成功したら、ログオンのときの起動(タスクスケジューラの \KinaMoci\。登録できなければ HKCU の Run)を登録し、
#    本人のプロセスでサーバーを起動して、動いたかを確かめる。
#    動かなくても、DLL は、変換なしで動く(終了コード 2 で知らせる)
#
# 終了コード: 0 = 登録して、サーバーも動いた / 1 = 失敗(元に戻した)/ 2 = 登録したが、サーバーは動いていない
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること。BOM がないと、Windows PowerShell 5.1(powershell.exe)が
# 日本語を旧コードとして読んで、構文エラーになる(昇格し直すときは、5.1 で動く)。
param(
    [string]$Dll = (Join-Path $PSScriptRoot '..\..\target\release\kinamoci_tsf.dll'),
    # Microsoft IME が日本語の言語リストになくても、登録する
    [switch]$AllowNoMicrosoftIme,
    # サーバーと辞書を入れない(DLL だけ登録する)
    [switch]$NoServer,
    [string]$Server = (Join-Path $PSScriptRoot '..\..\target\release\kinamoci-server.exe'),
    [string]$Ctl = (Join-Path $PSScriptRoot '..\..\target\release\kinamoci-ctl.exe'),
    [string]$DataDir = (Join-Path $PSScriptRoot '..\..\build'),
    # 昇格し直した側のウィンドウで動いているとき(終わったときに、結果が読めるよう、Enter を待つ。事前の確認は、昇格の前に済んでいる)
    [switch]$Elevated,
    # ログオンのときの起動(タスク)を登録する相手。昇格し直すときに、使っている本人の SID を渡す
    [string]$UserSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value,
    # 追加のタスクと言語。空なら、前に入れたときのまま
    [ValidateSet('', 'on', 'off')][string]$LogonStart = '',
    [ValidateSet('', 'on', 'off')][string]$StartMenu = '',
    [ValidateSet('', 'on', 'off')][string]$UpdateCheck = '',
    [ValidateSet('', 'ja', 'en')][string]$Language = '',
    # setup.exe から動かすとき
    [switch]$Report,
    # 昇格した側が、段階を書くファイルの名前に使う(昇格した側が書く場所を、引数で変えられないように、形を決める)
    [ValidatePattern('^([0-9a-f]{32})?$')][string]$RunId = ''
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\server.ps1"
. "$PSScriptRoot\appentry.ps1"

$ReportEnabled = [bool]$Report
# パッケージの SHA-256 の一覧(あれば)。入れ直しのとき、大きいファイルを読み直さないために使う
Import-HashManifest ([IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..')))
# 失敗したときに、どこで失敗したかを知らせる(##ERROR)
$errorCode = 'unknown'
$elevatedLog = Join-Path (Get-InstallRoot) 'install.log'
if ($Report) {
    if ($Elevated) {
        New-Item -ItemType Directory -Force (Get-InstallRoot) | Out-Null
        Get-ChildItem -LiteralPath (Get-InstallRoot) -File -Filter 'install-progress-*.txt' | Remove-Item -Force -ErrorAction SilentlyContinue
        $ReportFile = Join-Path (Get-InstallRoot) "install-progress-$RunId.txt"
        $log = $elevatedLog
    } else {
        $log = Join-Path $env:TEMP 'KinaMoci-setup.log'
    }
    try { Start-Transcript -LiteralPath $log -Force | Out-Null } catch { Write-Host "記録を残せません: $_" }
}

# プログラムの 1 つをコピーして、記録の欄に出す
function Copy-Program([string]$src, [string]$dest) {
    $what = if (Copy-FileAtomic $src $dest) { 'copied' } else { 'same' }
    Send-Report 'LOG' "$what $(Split-Path -Leaf $dest)"
}

function Wait-Enter {
    if ($Elevated -and -not $Report) { Read-Host '結果を読んだら、Enter を押すと閉じます' | Out-Null }
}

$serverWasRunning = $false
$oldServer = $null

# 登録に失敗したとき、止めたサーバーを、元の場所から起動し直す(使っている本人のプロセスで)。
function Restore-OldServer {
    if ($serverWasRunning -and $oldServer) {
        if (Start-KinaMociServer $oldServer $Ctl) { Write-Host "止めていたサーバーを、起動し直しました: $oldServer" -ForegroundColor Green }
        else { Write-Host "止めていたサーバーを、起動し直せませんでした: $oldServer(打つことはできます。変換はできません。次のログオンで、また起動します)" -ForegroundColor Yellow }
    }
}

# 登録が終わったあとの仕上げ(使っている本人のプロセスで): ログオンのときの起動を登録して、サーバーを起動する。
# 終了コードで終わる(0 = サーバーも動いた、2 = 登録したが、サーバーは動いていない、それ以外は、昇格した側の失敗)。
function Complete-Install([int]$code) {
    if ($code -ne 0) { Restore-OldServer; exit $code }
    # 「更新を確かめる」は、本人の設定。指定がなければ、前のまま
    if ($UpdateCheck) {
        try { Set-UpdateSetting $UpdateCheck; Send-Report 'LOG' "update-$UpdateCheck" }
        catch { Write-Host "「更新を確かめる」の選択を書けませんでした: $_(設定画面で変えられます)" -ForegroundColor Yellow; Send-Report 'WARN' 'update' }
    }
    if ($NoServer) { exit 0 }
    $installed = Get-InstalledServerPaths
    if (-not $installed.Server) {
        Write-Host '登録した DLL の隣に、サーバーが見つかりません。変換はできません(ひらがなで打てます)。' -ForegroundColor Yellow
        Send-Report 'WARN' 'noserver'
        exit 2
    }
    # ログオンのときの起動: 昇格した側が登録したタスクが、新しいサーバーを指していれば、前の Run は外す。
    # タスクがなければ(登録に失敗した)、Run で起動する
    try {
        $task = if ($LogonStart -eq 'on') { Get-ServerTask } else { $null }
        if ($LogonStart -eq 'off') {
            [void](Remove-ServerRun)
            Write-Host 'ログオンのときの起動は、登録していません(入力を始めると、起動します)。'
        } elseif ($task -and $task.Actions[0].Execute -eq $installed.Server) {
            [void](Remove-ServerRun)
            Write-Host "ログオンのときの起動を登録しました(タスクスケジューラの $ServerTaskPath$($task.TaskName))"
            if ($task.State -eq 'Disabled') {
                Write-Host '  このタスクは、無効になっています(前の設定のまま)。ログオンのときには起動しません。' -ForegroundColor Yellow
                Send-Report 'WARN' 'taskdisabled'
            }
        } else {
            Set-ServerRun $installed.Server
            Write-Host "タスクを登録できなかったので、ログオンのときの起動は、HKCU の Run($RunValueName)に登録しました。ログオンの数分後に起動することがあります。" -ForegroundColor Yellow
            Send-Report 'WARN' 'logonrun'
        }
    }
    catch {
        Write-Host "ログオンのときの起動を登録できませんでした: $_" -ForegroundColor Yellow
        Send-Report 'WARN' 'logon'
    }
    Send-Report 'STEP' 'server'
    if (Start-KinaMociServer $installed.Server $installed.Ctl) {
        Write-Host "サーバーが動いています: $((Invoke-Ctl $installed.Ctl @('status')).Output)" -ForegroundColor Green
        Send-Report 'LOG' 'server-running'
        exit 0
    }
    Write-Host 'サーバーが、動きませんでした。変換はできません(ひらがなで打てます)。%LOCALAPPDATA%\KinaMoci\log\server.log を見てください。' -ForegroundColor Yellow
    Send-Report 'WARN' 'noserver'
    exit 2
}

try {
    $stored = Get-InstallChoices
    if (-not $LogonStart) { $LogonStart = $stored.LogonStart }
    if (-not $StartMenu) { $StartMenu = $stored.StartMenu }
    if (-not $Language) { $Language = $stored.Language }
    if (-not $Elevated) {
        Send-Report 'STEP' 'check'
        $errorCode = 'files'
        # 事前の確認は、使っている本人のプロセスで行う(昇格した側の HKCU は、別の管理者のものになりうる)
        if (-not (Test-Path -LiteralPath $Dll)) { throw "DLL が見つかりません: $Dll(先に cargo build --release -p kinamoci-tsf を実行してください)" }
        if (-not $NoServer) {
            Assert-ServerSources $Server $Ctl $DataDir
            $need = (Get-Item -LiteralPath $Dll).Length + (Get-Item -LiteralPath $Server).Length + (Get-Item -LiteralPath $Ctl).Length +
                (Get-ServerDataSize $DataDir (Join-Path $env:ProgramFiles 'KinaMoci\data'))
            foreach ($p in (Get-OptionalPrograms $Server)) { $need += (Get-Item -LiteralPath $p).Length }
            $errorCode = 'space'
            Assert-FreeSpace $env:ProgramFiles $need
            Send-Report 'LOG' 'check-space'
        }
        Send-Report 'LOG' 'check-files'
        $errorCode = 'unknown'
        # 前の解除で一時フォルダに残った、設定画面のコピー(kinamoci-settings.exe --uninstall)を消す
        Get-ChildItem -LiteralPath $env:TEMP -Directory -Filter 'KinaMoci-uninstall-*' -ErrorAction SilentlyContinue | ForEach-Object {
            Remove-Item -LiteralPath (Join-Path $_.FullName 'kinamoci-settings.exe') -Force -ErrorAction SilentlyContinue
            if (-not (Get-ChildItem -LiteralPath $_.FullName -Force)) { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
        }
        if (-not $AllowNoMicrosoftIme -and -not (Test-MicrosoftImeAvailable)) {
            Write-Host '止めました(何も変更していません): Microsoft IME が、日本語の言語リストにありません。' -ForegroundColor Red
            Write-Host '  KinaMoci を解除したあとの戻り先がなくなり、どの入力メソッドも使えなくなるおそれがあります。'
            Write-Host '  「設定 > 時刻と言語 > 言語と地域 > 日本語 > 言語のオプション > キーボードの追加」で、Microsoft IME を足してから、もう一度実行してください。'
            Write-Host '  承知のうえで進めるときは、-AllowNoMicrosoftIme を付けてください。'
            Send-Report 'ERROR' 'noime'
            exit 1
        }
        if (-not $AllowNoMicrosoftIme) { Send-Report 'LOG' 'check-ime' }
        if (-not $NoServer) {
            # 動いているサーバーは、辞書を開いたままなので、置き換える前に止める(止めるのは、本人のサーバーだけ。ほかのユーザーのサーバーは、そのユーザーが止める)
            $oldServer = (Get-InstalledServerPaths).Server
            if ((Test-ServerRunning $Ctl) -eq $true) {
                Write-Host '動いているサーバーを止めます...'
                Send-Report 'STEP' 'stopserver'
                if (-not (Stop-KinaMociServer $Ctl)) {
                    Write-Host '止めました(何も変更していません): 動いているサーバーを、止められませんでした。' -ForegroundColor Red
                    Write-Host '  固まっているおそれがあります。タスクマネージャーで kinamoci-server を終了してから、もう一度実行してください。'
                    Send-Report 'ERROR' 'serverstop'
                    exit 1
                }
                $serverWasRunning = $true
                Send-Report 'LOG' 'server-stopped'
            }
        }
    }
    if (-not (Test-Admin)) {
        Write-Host '管理者権限が必要です。昇格して、もう一度実行します...'
        # 引数は、空白を含むパス(ユーザー名に空白があるときの C:\Users\<ユーザー名> など)で分かれないよう、引用符で囲む
        $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Dll', "`"$((Resolve-Path $Dll).Path)`"", '-Elevated', '-UserSid', $UserSid,
            '-LogonStart', $LogonStart, '-StartMenu', $StartMenu, '-Language', $Language)
        if ($AllowNoMicrosoftIme) { $argList += '-AllowNoMicrosoftIme' }
        if ($NoServer) { $argList += '-NoServer' } else {
            $argList += @('-Server', "`"$((Resolve-Path $Server).Path)`"", '-Ctl', "`"$((Resolve-Path $Ctl).Path)`"", '-DataDir', "`"$((Resolve-Path $DataDir).Path)`"")
        }
        if ($Report) {
            $RunId = [guid]::NewGuid().ToString('N')
            $argList += @('-Report', '-RunId', $RunId)
        }
        Send-Report 'STEP' 'admin'
        $errorCode = 'uac'
        $child = Start-Elevated $argList -Hidden:$Report
        $errorCode = 'unknown'
        if ($Report) {
            # 昇格した側が書いた段階を、順に流す
            $progress = Join-Path (Get-InstallRoot) "install-progress-$RunId.txt"
            $shown = 0
            $childError = $false
            $clock = [Diagnostics.Stopwatch]::StartNew()
            $tick = 0
            do {
                $done = $child.HasExited
                $lines = @(Read-ReportLines $progress)
                for (; $shown -lt $lines.Count; $shown++) {
                    Write-Host $lines[$shown]
                    if ($lines[$shown] -like '##ERROR *') { $childError = $true }
                }
                # 1 秒ごとに、経過の秒数を知らせる(止まって見えないように。setup.exe が、段階の文の後ろに出す)
                if ([int]$clock.Elapsed.TotalSeconds -gt $tick) { $tick = [int]$clock.Elapsed.TotalSeconds; Send-Report 'TICK' "$tick" }
                if (-not $done) { Start-Sleep -Milliseconds 200 }
            } until ($done)
            # 記録を 1 つにまとめる
            Get-Content -LiteralPath $elevatedLog -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  [admin] $_" }
            if ($child.ExitCode -ne 0 -and -not $childError) { Send-Report 'ERROR' 'unknown' }
        } else {
            $child.WaitForExit()
        }
        Complete-Install $child.ExitCode
    }

    $Dll = (Resolve-Path $Dll).Path
    $optional = @()
    if ($NoServer) {
        $hash = (Get-FileHash $Dll -Algorithm SHA256).Hash.Substring(0, 12).ToLower()
    } else {
        $Server = (Resolve-Path $Server).Path
        $Ctl = (Resolve-Path $Ctl).Path
        $DataDir = (Resolve-Path $DataDir).Path
        $optional = @(Get-OptionalPrograms $Server)
        $hash = Get-ReleaseHash (@($Dll, $Server, $Ctl) + $optional)
    }
    $dataDest = Join-Path $env:ProgramFiles 'KinaMoci\data'
    $createdData = -not $NoServer -and -not (Test-Path $dataDest)
    $dest = Join-Path $env:ProgramFiles "KinaMoci\$hash"
    $createdDest = -not (Test-Path $dest)
    $target = Join-Path $dest 'kinamoci_tsf.dll'

    # 始める前の登録の状態(失敗したときに戻すため)
    $before = Get-KinaMociRegistration
    $hadRegistration = [bool]($before.Com -or $before.Tip)
    $oldDll = if ($before.DllExists) { $before.DllPath } else { $null }

    # ここまで来たのは、管理者の確認が通ったあと
    Send-Report 'LOG' 'admin-ok'
    Send-Report 'STEP' 'copy'
    $errorCode = 'copy'
    New-Item -ItemType Directory -Force $dest | Out-Null
    try {
        # 同じ版を入れ直すと、コピー先は同じフォルダになる。解除のあとでも、アプリが DLL を読み込んだままのことがあり、
        # 使用中のファイルは上書きできないので、同じ内容なら書かない
        Copy-Program $Dll $target
        if (-not $NoServer) {
            Copy-Program $Server (Join-Path $dest 'kinamoci-server.exe')
            Copy-Program $Ctl (Join-Path $dest 'kinamoci-ctl.exe')
            foreach ($p in $optional) { Copy-Program $p (Join-Path $dest (Split-Path -Leaf $p)) }
            $copiedData = Sync-ServerData $DataDir $dataDest
        }
    } catch {
        if ($createdDest) { Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue }
        if ($createdData) { Remove-Item $dataDest -Recurse -Force -ErrorAction SilentlyContinue }
        throw "ファイルをコピーできませんでした(使用中のおそれ。登録は、何も変更していません): $_"
    }
    Write-Host "DLL をコピーしました: $target"
    if (-not $NoServer) {
        Write-Host "サーバーと kinamoci-ctl をコピーしました: $dest"
        Write-Host "辞書: $(if ($copiedData.Count -gt 0) { "コピーしました($($copiedData -join '、'))" } else { '同じ内容なので、コピーしていません' }) $dataDest"
    }

    Send-Report 'STEP' 'register'
    $errorCode = 'register'
    # 古い DLL の登録は、先に消さない(同じクラス ID に、新しい DLL のパスを上書きする)
    $code = Invoke-Regsvr32 $target
    $problem = $null
    if ($code -ne 0) {
        $problem = "regsvr32 が失敗しました(終了コード $code)。ログ: %LOCALAPPDATA%\KinaMoci\log\tsf.log"
    } elseif (-not (Test-RegistrationComplete $target)) {
        $missing = @(Get-RegistrationProblems)
        $detail = if ($missing.Count -gt 0) { "見つからない登録: $($missing -join '、')" } else { '登録が、別の DLL を指しています' }
        $problem = "regsvr32 は成功と答えましたが、登録が全部そろっていません。$detail"
    }

    if ($problem) {
        Write-Host $problem -ForegroundColor Red
        Write-Host '登録に失敗したので、元の状態に戻します...' -ForegroundColor Yellow
        $unrecovered = $false
        if ($oldDll) {
            $c = Invoke-Regsvr32 $oldDll
            if ($c -eq 0 -and (Test-RegistrationComplete $oldDll)) {
                Write-Host "元の登録に戻しました: $oldDll" -ForegroundColor Green
            } else {
                Write-Host "元の登録に戻せませんでした(終了コード $c): $oldDll" -ForegroundColor Red
                $unrecovered = $true
            }
        } elseif (-not $hadRegistration) {
            # 初めての登録: 途中まで書かれたものを消す
            [void](Invoke-Regsvr32 $target -Unregister)
            foreach ($k in @("HKLM:\SOFTWARE\Microsoft\CTF\TIP\$ClsidKinaMoci", "HKLM:\SOFTWARE\Classes\CLSID\$ClsidKinaMoci")) {
                if (Test-Path $k) { Remove-Item $k -Recurse -Force -ErrorAction SilentlyContinue }
            }
            if ($createdDest) { Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue }
            if ($createdData) { Remove-Item $dataDest -Recurse -Force -ErrorAction SilentlyContinue }
            $left = Get-KinaMociRegistration
            if ($left.Com -or $left.Tip) {
                Write-Host '途中までの登録が、残っています。' -ForegroundColor Red
                $unrecovered = $true
            } else {
                Write-Host '途中までの登録を消しました(何も登録されていない状態です)。' -ForegroundColor Green
            }
        } else {
            Write-Host '古い登録がありましたが、その DLL のファイルが見つからないので、戻せません。' -ForegroundColor Red
            $unrecovered = $true
        }
        if ($unrecovered) { $errorCode = 'unrecovered'; Write-RecoveryHint }
        throw $problem
    }

    Write-Host "登録しました: $target" -ForegroundColor Green
    # ここに来るのは、Test-RegistrationComplete が 4 つともそろっていると確かめたあと
    foreach ($item in 'reg-com', 'reg-tip', 'reg-profile', 'reg-category') { Send-Report 'LOG' $item }
    $errorCode = 'unknown'
    Send-Report 'STEP' 'finish'
    if (-not $NoServer) {
        # 失敗しても、登録はそのまま(本人のプロセスが、Run に登録する)
        try {
            if ($LogonStart -eq 'on') {
                Register-ServerTask (Join-Path (Split-Path -Parent $target) 'kinamoci-server.exe') $UserSid
                Send-Report 'LOG' 'task-on'
            } else {
                Remove-ServerTask $UserSid
                Send-Report 'LOG' 'task-off'
            }
        }
        catch { Write-Host "ログオンのときの起動のタスクを、変えられませんでした: $_" -ForegroundColor Yellow }
    }
    # ここから先は、失敗しても、登録はそのまま
    $installRoot = Get-InstallRoot
    # 自動起動のタスクを新しい版に向けたあと、「アプリと機能」に出す大きさを数える前に行う。
    # タスクを読めなければ、どの版が要るか分からないので、何も消さない
    if (-not $NoServer) {
        try {
            $previous = if ($oldDll) { Split-Path -Parent $oldDll } else { '' }
            $swept = Remove-OldVersions $installRoot $dest $previous @(Get-ServerTaskTargets)
            if ($swept.Removed) { Send-Report 'LOG' "old-removed $($swept.Removed)" }
            if ($swept.Kept) { Send-Report 'LOG' "old-kept $($swept.Kept)" }
        } catch { Write-Host "古い版のフォルダは、消さずに残しました: $_" -ForegroundColor Yellow }
    }
    # 残した版の設定画面を置き換える(開いたままのアプリの古いメニューからも、この版の設定画面が開くように)
    try {
        $replaced = Update-OldSettings $installRoot $dest
        if ($replaced.Updated) { Send-Report 'LOG' "old-settings $($replaced.Updated)" }
        if ($replaced.Failed) { Send-Report 'LOG' "old-settings-failed $($replaced.Failed)" }
    } catch { Write-Host "古い版の設定画面は、そのまま残しました: $_" -ForegroundColor Yellow }
    $settingsInstalled = if (@($optional | Split-Path -Leaf) -contains 'kinamoci-settings.exe') { Join-Path $dest 'kinamoci-settings.exe' } else { '' }
    try {
        Copy-InstalledFiles $PSScriptRoot $installRoot
        Set-UninstallEntry $installRoot (Get-KinaMociVersion (Join-Path $PSScriptRoot '..\..')) -choices ([pscustomobject]@{ LogonStart = $LogonStart; StartMenu = $StartMenu; Language = $Language }) -settingsExe $settingsInstalled
        Write-Host '「設定 > アプリ > インストールされているアプリ」から、解除できます。'
        Send-Report 'LOG' 'entry'
    } catch {
        Write-Host "「アプリと機能」に出せませんでした: $_(解除は、uninstall.ps1 でできます)" -ForegroundColor Yellow
        Send-Report 'WARN' 'entry'
    }
    # 「KinaMoci の復旧」は、打てなくなったときの戻り道なので、常に出す
    $settingsExe = if ($StartMenu -eq 'on') { Join-Path $dest 'kinamoci-settings.exe' } else { $null }
    try {
        Set-StartMenuShortcuts $installRoot $settingsExe
        Send-Report 'LOG' 'shortcut-recovery'
        if ($settingsExe -and (Test-Path -LiteralPath $settingsExe)) { Send-Report 'LOG' 'shortcut-settings' }
    }
    catch {
        Write-Host "スタートメニューのショートカットを作れませんでした: $_" -ForegroundColor Yellow
        Send-Report 'WARN' 'startmenu'
    }
    # 登録は、選択が「確かめない」でも行う(設定画面でオンに戻したときに、管理者の確認が要らないように)。動いた側が、選択を見てすぐ終わる
    try { if (Register-UpdateCheck $installRoot $settingsInstalled) { Write-Host '更新の確かめを登録しました(確かめるかどうかは、設定画面で変えられます)。' } }
    catch {
        Write-Host "更新の確かめを登録できませんでした: $_" -ForegroundColor Yellow
        Send-Report 'WARN' 'update'
    }
    Write-Host '「設定 > 時刻と言語 > 言語と地域 > 日本語 > キーボードの追加」か、Win+Space で、「日本語 - KinaMoci」を選びます。'
    Write-Host '元に戻すには、Win+Space で元の入力メソッド(Microsoft IME など)を選ぶか、uninstall.ps1 を実行します。状態は status.ps1 で確かめられます。'
    Write-Host '入力できなくなったときは、スタートメニューの「KinaMoci の復旧」(手順は docs\recovery.md)。'
    Wait-Enter
    # 管理者のウィンドウから直接動かしたとき(昇格し直していないとき)は、ここで仕上げをする
    if (-not $Elevated) { Complete-Install 0 }
}
catch {
    Write-Host "失敗しました: $_" -ForegroundColor Red
    Write-Host $_.ScriptStackTrace
    Send-Report 'ERROR' $errorCode
    if (-not $Elevated) { Restore-OldServer }
    Wait-Enter
    exit 1
}
