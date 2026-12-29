# install.ps1・uninstall.ps1・status.ps1 が、dot-source(`. "$PSScriptRoot\server.ps1"`)で使う、サーバー(kinamoci-server)まわりの関数。
# 読み込むだけでは、何も変更しない。common.ps1 を、先に読み込むこと。
#
# 置き場所(docs\dev\ime.md):
#   %ProgramFiles%\KinaMoci\<ハッシュ>\kinamoci_tsf.dll・kinamoci-server.exe・kinamoci-ctl.exe   ← 作り直すたびに、別のフォルダ
#   (同じフォルダに、あれば、設定画面・音声入力(kinamoci-voice.exe・onnxruntime.dll)・zenz の補正(kinamoci-zenz.exe)。サーバーが、自分の隣から使う)
#   %ProgramFiles%\KinaMoci\data\base-mozc.kmdic・sudachi.kmdic・jmdict.kmdic・zipcode.kmdic・english.kmdic・english-wiki.kmdic・english-wiktionary.kmdic・names.kmdic・literature.kmdic・otaku.kmdic・law.kmdic・it.kmdic・medical.kmdic・mozc.kmcon・lm.kmlm・typed-lang.tsv・wikipedia-spellings.tsv・zenz.gguf・zenz.gguf.meta.json            ← 辞書とモデルは共通(約 290MB)
# サーバーは、自分の隣の ..\data を、辞書の場所として使う。
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。

$RunKeyPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# 値の中に、`kinamoci-server` が入る(recover.ps1 の段 1 が、この名前で見つけて外す)
$RunValueName = 'KinaMociServer'
$DataFileNames = @('base-mozc.kmdic', 'sudachi.kmdic', 'jmdict.kmdic', 'zipcode.kmdic', 'english.kmdic', 'english-wiki.kmdic', 'english-wiktionary.kmdic', 'names.kmdic', 'literature.kmdic', 'otaku.kmdic', 'law.kmdic', 'it.kmdic', 'medical.kmdic', 'mozc.kmcon', 'lm.kmlm', 'typed-lang.tsv', 'wikipedia-spellings.tsv', 'zenz.gguf', 'zenz.gguf.meta.json')

# サーバーの隣に置く、なくても動くもの。あるものだけを入れる
$OptionalProgramNames = @('kinamoci-settings.exe', 'kinamoci-voice.exe', 'onnxruntime.dll', 'kinamoci-zenz.exe')

# 元になるサーバーの隣にある、$OptionalProgramNames のファイルの場所。
function Get-OptionalPrograms([string]$serverExe) {
    $dir = Split-Path -Parent $serverExe
    return @($OptionalProgramNames | ForEach-Object { Join-Path $dir $_ } | Where-Object { Test-Path -LiteralPath $_ })
}

# 元になるファイルがそろっているか。足りなければ、説明つきの例外にする。
function Assert-ServerSources([string]$serverExe, [string]$ctlExe, [string]$dataDir) {
    $missing = @()
    if (-not (Test-Path -LiteralPath $serverExe)) { $missing += "サーバー: $serverExe(cargo build --release -p kinamoci-server)" }
    if (-not (Test-Path -LiteralPath $ctlExe)) { $missing += "kinamoci-ctl: $ctlExe(cargo build --release -p kinamoci-server)" }
    foreach ($n in $DataFileNames) {
        if (Test-Path -LiteralPath (Join-Path $dataDir $n)) { continue }
        if ($n -eq 'lm.kmlm') { $missing += "言語モデル: $(Join-Path $dataDir $n)(gh release download lm-v1 --repo Ya-hari/KinaMoci-ime --pattern lm.kmlm --dir build)" }
        elseif ($n -eq 'names.kmdic') { $missing += "固有名詞パック: $(Join-Path $dataDir $n)(gh release download names-v1 --repo Ya-hari/KinaMoci-ime --pattern names.kmdic --dir build)" }
        elseif ($n -like 'zenz.*') { $missing += "zenz の補正のモデル: $(Join-Path $dataDir $n)(gh release download zenz-v1 --repo Ya-hari/KinaMoci-ime --pattern $n --dir build)" }
        else { $missing += "辞書: $(Join-Path $dataDir $n)" }
    }
    if ($missing.Count -gt 0) { throw "サーバーに要るファイルが、見つかりません:`n  $($missing -join "`n  ")`n  サーバーを入れずに、DLL だけ登録するときは -NoServer を付けてください。" }
}

# プログラム(DLL・サーバー・ctl と、あれば $OptionalProgramNames)から決める、フォルダ名のもと(12 文字)。どれかが変われば、別のフォルダになる。
function Get-ReleaseHash([string[]]$files) {
    $text = ($files | ForEach-Object { Get-PackageFileHash $_ }) -join ''
    $bytes = [Text.Encoding]::ASCII.GetBytes($text)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-', '') } finally { $sha.Dispose() }
    return $hash.Substring(0, 12).ToLower()
}

# パッケージの bin\・data\ の SHA-256 の一覧(manifest.sha256。packaging\package.ps1 が作る)。なければ、使わない。
$script:HashManifest = $null
$script:HashManifestRoot = $null
function Import-HashManifest([string]$packageRoot) {
    $script:HashManifest = @{}
    $script:HashManifestRoot = [IO.Path]::GetFullPath($packageRoot).TrimEnd('\') + '\'
    $file = Join-Path $packageRoot 'manifest.sha256'
    if (-not (Test-Path -LiteralPath $file)) { return }
    foreach ($line in (Get-Content -LiteralPath $file)) {
        if ($line -match '^([0-9a-fA-F]{64})  (.+)$') { $script:HashManifest[$Matches[2].ToLowerInvariant()] = $Matches[1].ToUpperInvariant() }
    }
}

# 一覧にあれば、その値(ファイルを読まない)。なければ、読んで計算する(Get-FileHash と同じ、大文字)。
function Get-PackageFileHash([string]$path) {
    if ($script:HashManifest -and $script:HashManifestRoot) {
        $full = [IO.Path]::GetFullPath($path)
        if ($full.StartsWith($script:HashManifestRoot, [StringComparison]::OrdinalIgnoreCase)) {
            $key = $full.Substring($script:HashManifestRoot.Length).Replace('\', '/').ToLowerInvariant()
            if ($script:HashManifest.ContainsKey($key)) { return $script:HashManifest[$key] }
        }
    }
    return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
}

# ファイルを、一時の名前に書いてから、名前を付け替える(途中で失敗しても、元のファイルを壊さない)。
# 同じ内容なら、コピーしない($false を返す)。コピーしたら $true。
# -Sidecar: 入れ先の隣に「<名前>.sha256」を置き、入れたときの内容のハッシュを残す。次からは、入れ先を読み直さず、大きさとこのハッシュで決める
# (大きい辞書の入れ直しが、数十秒から数秒になる)。入れ先を書き換えられたときの検出は、大きさまで。残りのファイルがなければ、入れ先を読んで確かめる。
function Copy-FileAtomic([string]$src, [string]$dest, [switch]$Sidecar) {
    $sidecarFile = "$dest.sha256"
    $srcHash = $null
    if ((Test-Path -LiteralPath $dest) -and ((Get-Item -LiteralPath $src).Length -eq (Get-Item -LiteralPath $dest).Length)) {
        $srcHash = Get-PackageFileHash $src
        $stored = if ($Sidecar -and (Test-Path -LiteralPath $sidecarFile)) { "$(Get-Content -LiteralPath $sidecarFile -TotalCount 1)".Trim() } else { $null }
        if ($stored -and $stored -eq $srcHash) { return $false }
        if ($srcHash -eq (Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash) {
            if ($Sidecar) { Set-Content -LiteralPath $sidecarFile -Value $srcHash -Encoding ASCII }
            return $false
        }
    }
    $tmp = "$dest.tmp"
    try {
        Copy-Item -LiteralPath $src -Destination $tmp -Force
        Move-Item -LiteralPath $tmp -Destination $dest -Force
        if ($Sidecar) {
            if (-not $srcHash) { $srcHash = Get-PackageFileHash $src }
            Set-Content -LiteralPath $sidecarFile -Value $srcHash -Encoding ASCII
        }
    } catch {
        Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        throw "コピーできませんでした(使用中のおそれ): $dest ($_)"
    }
    return $true
}

# コピーに要る空き容量(バイト)を、先に確かめる。足りなければ、説明つきの例外。
function Assert-FreeSpace([string]$dir, [long]$needed) {
    $full = [IO.Path]::GetFullPath($dir)
    $drive = New-Object IO.DriveInfo ([IO.Path]::GetPathRoot($full))
    # 余裕を、10MB 見る
    if ($drive.AvailableFreeSpace -lt ($needed + 10MB)) {
        throw "空き容量が足りません($($drive.Name): に $([math]::Ceiling(($needed + 10MB) / 1MB)) MB 要ります。空き $([math]::Floor($drive.AvailableFreeSpace / 1MB)) MB)。"
    }
}

# 辞書を、共通の data フォルダにそろえる。内容が同じファイルは、コピーしない。コピーしたファイルの名前の配列を返す。
function Sync-ServerData([string]$srcDir, [string]$destDir) {
    $copied = @()
    New-Item -ItemType Directory -Force $destDir | Out-Null
    $i = 0
    foreach ($n in $DataFileNames) {
        $i++
        Send-Report 'DATA' "$i/$($DataFileNames.Count)"
        if (Copy-FileAtomic (Join-Path $srcDir $n) (Join-Path $destDir $n) -Sidecar) { $copied += $n; Send-Report 'LOG' "copied $n" }
        else { Send-Report 'LOG' "same $n" }
    }
    return , $copied
}

# 辞書のうち、コピーが要るものの合計の大きさ(空き容量の確認用)。
function Get-ServerDataSize([string]$srcDir, [string]$destDir) {
    $sum = 0L
    foreach ($n in $DataFileNames) {
        $s = Join-Path $srcDir $n
        $d = Join-Path $destDir $n
        if (-not ((Test-Path -LiteralPath $d) -and ((Get-Item -LiteralPath $s).Length -eq (Get-Item -LiteralPath $d).Length))) { $sum += (Get-Item -LiteralPath $s).Length }
    }
    return $sum
}

# kinamoci-ctl を動かして、終了コードと出力を返す。0 = 成功。見つからなければ、Code = -1。
# 注意: ctl は、使っている本人のパイプにつなぐ。昇格した別の管理者のプロセスからは、本人のサーバーに届かない(本人のプロセスで呼ぶこと)。
function Invoke-Ctl([string]$ctl, [string[]]$ctlArgs) {
    if (-not $ctl -or -not (Test-Path -LiteralPath $ctl)) { return [pscustomobject]@{ Code = -1; Output = '' } }
    # 呼ぶ側が $ErrorActionPreference = 'Stop' でも、ctl の標準エラー出力(「サーバーが答えない」など)で、例外にしない。
    # 起動したばかりのサーバーは、パイプはあるが、まだ答えない。それを「失敗」にすると、登録できているのにインストール全体が失敗になる
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = & $ctl @ctlArgs 2>&1 | Out-String
        $code = [int]$LASTEXITCODE
    } finally { $ErrorActionPreference = $previous }
    return [pscustomobject]@{ Code = $code; Output = $out.Trim() }
}

# サーバーが動いているか($true / $false)。ctl が見つからないときは $null(分からない)。
function Test-ServerRunning([string]$ctl) {
    $r = Invoke-Ctl $ctl @('status')
    if ($r.Code -eq 0) { return $true }
    if ($r.Code -eq 3) { return $false }
    return $null
}

# サーバーを止めて、終わるまで待つ。止まった(または、もともと動いていない)なら $true。止められなければ $false。
function Stop-KinaMociServer([string]$ctl, [int]$waitMs = 5000) {
    $r = Invoke-Ctl $ctl @('stop', '--wait-ms', "$waitMs")
    return ($r.Code -eq 0)
}

# 登録されている DLL の隣にある、サーバー・ctl の場所(なければ $null)。
# 学習の記録・打ち間違いの記録(typo-log)・ユーザー辞書・取り込んだ辞書・あとから入れた辞書パック・ダウンロードしたモデル(音声入力と zenz)を消す(解除で、利用者が選んだときだけ呼ぶ)。
# いまの利用者の分の、決まった名前のファイルとフォルダだけ。
# 設定とログは残す。消せなかったファイルを返す
function Remove-UserData {
    $files = @()
    foreach ($suffix in '', '.tmp', '.broken') {
        if ($env:LOCALAPPDATA) { $files += Join-Path $env:LOCALAPPDATA "KinaMoci\learning\learning.tsv$suffix" }
        if ($env:LOCALAPPDATA) { $files += Join-Path $env:LOCALAPPDATA "KinaMoci\typo-log\typo-log.tsv$suffix" }
        if ($env:APPDATA) { $files += Join-Path $env:APPDATA "KinaMoci\user-dictionary.tsv$suffix" }
    }
    if ($env:LOCALAPPDATA) {
        $files += Join-Path $env:LOCALAPPDATA 'KinaMoci\update-state.json'
        # ファイルから取り込んだ辞書(サーバーの imported_store.rs)
        $files += Join-Path $env:LOCALAPPDATA 'KinaMoci\dictionaries'
        # あとから入れた辞書パック(kinamoci-update の pack.rs)
        $files += Join-Path $env:LOCALAPPDATA 'KinaMoci\packs'
        # ダウンロードした setup.exe(版ごとのフォルダ)
        $files += Join-Path $env:LOCALAPPDATA 'KinaMoci\updates'
        # モデル。.part はダウンロードの途中、.old は入れ替えの途中(kinamoci-update の model.rs)
        foreach ($model in 'voice-model', 'zenz-model') {
            foreach ($suffix in '', '.part', '.old') { $files += Join-Path $env:LOCALAPPDATA "KinaMoci\$model$suffix" }
        }
    }
    $left = @()
    foreach ($f in $files) {
        if (-not (Test-Path -LiteralPath $f)) { continue }
        try { Remove-Item -LiteralPath $f -Recurse -Force -ErrorAction Stop } catch { $left += $f }
    }
    return $left
}

# 解除の途中で起動し直されたサーバーが残っていれば、終わらせる(動いたままだと、終わるときに、学習の記録を書き戻す)。
# サーバーが動かす音声入力と zenz も(モデルを開いたままだと、消せない)。本人のセッションの、インストール先のものだけ。残っていなければ $true
function Stop-LeftoverServer {
    $session = (Get-Process -Id $PID).SessionId
    $root = Get-InstallRoot
    $find = { @(Get-Process -Name 'kinamoci-server', 'kinamoci-voice', 'kinamoci-zenz' -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session -and $_.Path -like "$root\*" }) }
    foreach ($p in (& $find)) {
        try { Stop-Process -Id $p.Id -Force -ErrorAction Stop; [void]$p.WaitForExit(5000) } catch { }
    }
    return (& $find).Count -eq 0
}

function Get-InstalledServerPaths {
    $reg = Get-KinaMociRegistration
    if (-not $reg.DllPath) { return [pscustomobject]@{ Server = $null; Ctl = $null } }
    $dir = Split-Path -Parent $reg.DllPath
    $server = Join-Path $dir 'kinamoci-server.exe'
    $ctl = Join-Path $dir 'kinamoci-ctl.exe'
    return [pscustomobject]@{
        Server = $(if (Test-Path -LiteralPath $server) { $server } else { $null })
        Ctl    = $(if (Test-Path -LiteralPath $ctl) { $ctl } else { $null })
    }
}

# ログオンのときに、サーバーを起動する(HKCU の Run)。本人のプロセスで呼ぶこと(昇格した側の HKCU は、別の管理者のものになりうる)。
function Set-ServerRun([string]$serverExe, [string]$runKey = $RunKeyPath) {
    if (-not (Test-Path $runKey)) { New-Item -Path $runKey -Force | Out-Null }
    Set-ItemProperty -Path $runKey -Name $RunValueName -Value "`"$serverExe`""
}

# Run の登録を外す。外したら $true、なければ $false。
function Remove-ServerRun([string]$runKey = $RunKeyPath) {
    $p = Get-ItemProperty -Path $runKey -ErrorAction SilentlyContinue
    if ($p -and ($p.PSObject.Properties.Name -contains $RunValueName)) {
        Remove-ItemProperty -Path $runKey -Name $RunValueName -ErrorAction Stop
        return $true
    }
    return $false
}

# Run の登録の中身(なければ $null)。
function Get-ServerRun([string]$runKey = $RunKeyPath) {
    $p = Get-ItemProperty -Path $runKey -ErrorAction SilentlyContinue
    if ($p -and ($p.PSObject.Properties.Name -contains $RunValueName)) { return $p.$RunValueName }
    return $null
}

# ログオンのときの起動は、タスクスケジューラのタスク(フォルダ \KinaMoci\。ユーザーごとに 1 つ)。
# HKCU の Run は、Windows が数分後回しにすることがあるので、タスクを登録できなかったときの代わりにだけ使う。
$ServerTaskPath = '\KinaMoci\'

function Get-ServerTaskName([string]$userSid) { return "Server-$userSid" }

# タスクの中身を作る(登録はしない)。本人の権限で、ログオンのときに、時間の制限なしで動かす。
function New-ServerTaskDefinition([string]$serverExe, [string]$account) {
    $action = New-ScheduledTaskAction -Execute $serverExe
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $account
    $principal = New-ScheduledTaskPrincipal -UserId $account -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -Priority 6
    return New-ScheduledTask -Action $action -Trigger $trigger -Principal $principal -Settings $settings `
        -Description 'KinaMoci の変換サーバーを、ログオンのときに起動します。自動で起動したくないときは、このタスクを無効にします。'
}

# タスクを登録する(管理者で呼ぶ)。利用者が無効にしていたら、無効のままにする。
function Register-ServerTask([string]$serverExe, [string]$userSid) {
    $name = Get-ServerTaskName $userSid
    $old = Get-ScheduledTask -TaskPath $ServerTaskPath -TaskName $name -ErrorAction SilentlyContinue
    $account = ([Security.Principal.SecurityIdentifier]$userSid).Translate([Security.Principal.NTAccount]).Value
    $task = New-ServerTaskDefinition $serverExe $account
    Register-ScheduledTask -TaskPath $ServerTaskPath -TaskName $name -InputObject $task -Force | Out-Null
    if ($old -and $old.State -eq 'Disabled') {
        Disable-ScheduledTask -TaskPath $ServerTaskPath -TaskName $name | Out-Null
    }
}

# このユーザーのタスク(なければ $null)。ScheduledTasks モジュールは、読み込みに数秒かかるので、COM(Schedule.Service)で読む。
# 返す値は、Get-ScheduledTask と同じ使い方ができる最小限(TaskName・TaskPath・State・Actions[0].Execute)。
function Get-ServerTask([string]$userSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value) {
    $name = Get-ServerTaskName $userSid
    try {
        $service = New-Object -ComObject Schedule.Service
        $service.Connect()
        $t = $service.GetFolder($ServerTaskPath.TrimEnd('\')).GetTask($name)
    } catch { return $null }
    $execute = ''
    try { $execute = "$($t.Definition.Actions.Item(1).Path)" } catch { }
    return [pscustomobject]@{
        TaskName = $name
        TaskPath = $ServerTaskPath
        State    = $(if ($t.Enabled) { 'Ready' } else { 'Disabled' })
        Actions  = @([pscustomobject]@{ Execute = $execute })
    }
}

# 全ユーザーの KinaMoci のタスクが指している実行ファイル(管理者で呼ぶ)。1 つもなければ空。読めなければ例外。
function Get-ServerTaskTargets {
    $service = New-Object -ComObject Schedule.Service
    $service.Connect()
    # フォルダがないときの例外と、読めないときの例外を分けるため、親から探す
    $name = $ServerTaskPath.Trim('\')
    $folder = @($service.GetFolder('\').GetFolders(0) | Where-Object { $_.Name -eq $name })
    if ($folder.Count -eq 0) { return }
    foreach ($t in $folder[0].GetTasks(1)) { foreach ($a in $t.Definition.Actions) { "$($a.Path)".Trim('"') } }
}

# このユーザーのタスクを消す(管理者で呼ぶ。ログオンのときの起動を、選ばなかったとき)。
function Remove-ServerTask([string]$userSid) {
    $task = Get-ServerTask $userSid
    if ($task) { Unregister-ScheduledTask -TaskPath $task.TaskPath -TaskName $task.TaskName -Confirm:$false }
}

# 全ユーザーの KinaMoci のタスクを消す(管理者で呼ぶ。登録の解除は、全員に効くため)。消した数を返す。
function Remove-ServerTasks {
    $tasks = @(Get-ScheduledTask -TaskPath $ServerTaskPath -ErrorAction SilentlyContinue)
    foreach ($t in $tasks) { Unregister-ScheduledTask -TaskPath $t.TaskPath -TaskName $t.TaskName -Confirm:$false }
    return $tasks.Count
}

# サーバーを起動して、動き出す(パイプが開く)まで、待つ。動いたら $true。
function Start-KinaMociServer([string]$serverExe, [string]$ctl, [int]$waitMs = 5000) {
    Start-Process -FilePath $serverExe -WindowStyle Hidden | Out-Null
    $deadline = [DateTime]::UtcNow.AddMilliseconds($waitMs)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ((Test-ServerRunning $ctl) -eq $true) { return $true }
        Start-Sleep -Milliseconds 100
    }
    return $false
}

# kinamoci-ctl.exe の場所を探す。登録されている DLL の隣、なければ、%ProgramFiles%\KinaMoci の下で、いちばん新しいもの。なければ $null。
function Find-KinaMociCtl {
    $installed = (Get-InstalledServerPaths).Ctl
    if ($installed) { return $installed }
    $root = Join-Path $env:ProgramFiles 'KinaMoci'
    if (-not (Test-Path $root)) { return $null }
    $found = Get-ChildItem $root -Directory -ErrorAction SilentlyContinue | ForEach-Object { Join-Path $_.FullName 'kinamoci-ctl.exe' } |
        Where-Object { Test-Path -LiteralPath $_ } | Sort-Object { (Get-Item -LiteralPath $_).LastWriteTime } -Descending | Select-Object -First 1
    return $found
}
