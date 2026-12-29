# install.ps1・uninstall.ps1 が、dot-source(`. "$PSScriptRoot\appentry.ps1"`)で使う関数。
# 「アプリと機能」の項目、解除と復旧のスクリプトなどのコピー、スタートメニューのショートカット。
# 読み込むだけでは、何も変更しない。common.ps1 を、先に読み込むこと。
#
# 置き場所(登録のとき):
#   %ProgramFiles%\KinaMoci\scripts\    uninstall.ps1 など(「アプリと機能」の「アンインストール」が使う)
#   %ProgramFiles%\KinaMoci\recovery\   recover.cmd・recover.ps1(スタートメニューの「KinaMoci の復旧」)
#   %ProgramFiles%\KinaMoci\docs\ ・ licenses\ ・ kinamoci.ico
# 元の場所は、このスクリプトの 2 つ上(zip を展開したフォルダ、またはリポジトリ)。
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。

$UninstallKeyPath = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\KinaMoci'
# 解除に要るもの。recover.ps1 は、単独で動くので、別のフォルダに置く
$InstalledScriptNames = @('uninstall.ps1', 'status.ps1', 'common.ps1', 'server.ps1', 'appentry.ps1')
$RecoveryScriptNames = @('recover.ps1', 'recover.cmd')

# 更新の確かめ(docs/dev/update.md の「インストーラーが登録するもの」)。登録は全員用(管理者で書く)、確かめるかどうかは本人用
$UpdateRunKeyPath = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run'
$UpdateRunValueName = 'KinaMociUpdateCheck'
$UpdateLinkKeyPath = 'HKLM:\SOFTWARE\Classes\kinamoci'
$UpdateAppIdKeyPath = 'HKLM:\SOFTWARE\Classes\AppUserModelId\Ya-hari.KinaMoci'
$UpdateSettingKeyPath = 'HKCU:\Software\KinaMoci'

function Get-InstallRoot { return Join-Path $env:ProgramFiles 'KinaMoci' }

# 全ユーザーのスタートメニューのフォルダ。
function Get-StartMenuFolder { return Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\KinaMoci' }

# 版。zip では VERSION のファイル、リポジトリでは Cargo.toml。分からなければ、空。
function Get-KinaMociVersion([string]$packageRoot) {
    $file = Join-Path $packageRoot 'VERSION'
    if (Test-Path -LiteralPath $file) { return "$(Get-Content -LiteralPath $file -TotalCount 1)".Trim() }
    $cargo = Join-Path $packageRoot 'Cargo.toml'
    if (Test-Path -LiteralPath $cargo) {
        $m = Select-String -LiteralPath $cargo -Pattern '^version = "(.+)"' | Select-Object -First 1
        if ($m) { return $m.Matches[0].Groups[1].Value }
    }
    return ''
}

# 解除・状態・復旧のスクリプトと、文書・ライセンス・アイコンを、インストール先にコピーする。
# $scriptDir は、いま動いているスクリプトのフォルダ。足りないスクリプトは例外、文書などは、あるものだけ。
function Copy-InstalledFiles([string]$scriptDir, [string]$installRoot) {
    $packageRoot = [IO.Path]::GetFullPath((Join-Path $scriptDir '..\..'))
    function Copy-Into([string]$from, [string]$dir) {
        New-Item -ItemType Directory -Force $dir | Out-Null
        Copy-Item -LiteralPath $from -Destination (Join-Path $dir (Split-Path -Leaf $from)) -Force
    }
    foreach ($n in $InstalledScriptNames) { Copy-Into (Join-Path $scriptDir $n) (Join-Path $installRoot 'scripts') }
    foreach ($n in $RecoveryScriptNames) { Copy-Into (Join-Path $scriptDir $n) (Join-Path $installRoot 'recovery') }
    # リポジトリから入れるときは、docs\guide と docs\dev にある(docs\recovery.md は、移動の案内だけ)。配布物では docs\ の直下
    foreach ($n in 'guide\recovery.md', 'dev\windows-safety.md') {
        $from = Join-Path $packageRoot "docs\$n"
        if (-not (Test-Path -LiteralPath $from)) { $from = Join-Path $packageRoot "docs\$(Split-Path -Leaf $n)" }
        if (Test-Path -LiteralPath $from) { Copy-Into $from (Join-Path $installRoot 'docs') }
    }
    $licenses = Join-Path $installRoot 'licenses'
    $packaged = Join-Path $packageRoot 'licenses'
    if (Test-Path -LiteralPath $packaged) {
        New-Item -ItemType Directory -Force $licenses | Out-Null
        Get-ChildItem -LiteralPath $packaged | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $licenses -Recurse -Force }
    }
    foreach ($n in 'SOURCE.txt', 'LICENSE-MIT', 'LICENSE-APACHE', 'THIRD-PARTY-NOTICES.md') {
        $from = Join-Path $packageRoot $n
        if (Test-Path -LiteralPath $from) { Copy-Into $from $licenses }
    }
    foreach ($n in 'kinamoci.ico', 'assets\brand\kinamoci.ico') {
        $from = Join-Path $packageRoot $n
        if (Test-Path -LiteralPath $from) { Copy-Into $from $installRoot; break }
    }
}

# 前に入れたときの選択(「アプリと機能」の項目に残す)。なければ、既定(どちらもオン、日本語)。
function Get-InstallChoices([string]$key = $UninstallKeyPath) {
    $p = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue
    return [pscustomobject]@{
        LogonStart = $(if ($p -and $p.KinaMociLogonStart -eq 0) { 'off' } else { 'on' })
        StartMenu  = $(if ($p -and $p.KinaMociStartMenu -eq 0) { 'off' } else { 'on' })
        Language   = $(if ($p -and $p.KinaMociLanguage -eq 'en') { 'en' } else { 'ja' })
    }
}

# 「アプリと機能」の項目を書く(管理者で呼ぶ)。
# $settingsExe があれば、「アンインストール」は、その解除のモードを使う(窓を出さず、結果をメッセージで出す)。
function Set-UninstallEntry([string]$installRoot, [string]$version, [string]$key = $UninstallKeyPath, $choices = $null, [string]$settingsExe = '') {
    $powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $uninstall = Join-Path $installRoot 'scripts\uninstall.ps1'
    $size = (Get-ChildItem -LiteralPath $installRoot -Recurse -File -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum
    if ($settingsExe -and (Test-Path -LiteralPath $settingsExe)) {
        $language = if ($choices) { $choices.Language } else { 'ja' }
        $command = "`"$settingsExe`" --uninstall --lang $language"
    } else {
        # -Pause: 終わったときに、結果が読めるよう、Enter を待つ
        $command = "`"$powershell`" -NoProfile -ExecutionPolicy Bypass -File `"$uninstall`" -Clean -Pause"
    }
    $strings = [ordered]@{
        DisplayName     = 'KinaMoci'
        DisplayVersion  = $version
        Publisher       = 'ya-hari'
        URLInfoAbout    = 'https://github.com/Ya-hari/KinaMoci-ime'
        InstallLocation = $installRoot
        InstallDate     = (Get-Date -Format 'yyyyMMdd')
        UninstallString = $command
    }
    $icon = Join-Path $installRoot 'kinamoci.ico'
    if (Test-Path -LiteralPath $icon) { $strings.DisplayIcon = $icon }
    if ($choices) { $strings.KinaMociLanguage = $choices.Language }
    if (-not (Test-Path $key)) { New-Item -Path $key -Force | Out-Null }
    foreach ($n in $strings.Keys) { New-ItemProperty -Path $key -Name $n -Value $strings[$n] -PropertyType String -Force | Out-Null }
    $numbers = @{ NoModify = 1; NoRepair = 1; EstimatedSize = [int]([math]::Ceiling([double]$size / 1KB)) }
    if ($choices) {
        $numbers.KinaMociLogonStart = [int]($choices.LogonStart -eq 'on')
        $numbers.KinaMociStartMenu = [int]($choices.StartMenu -eq 'on')
    }
    foreach ($n in $numbers.Keys) { New-ItemProperty -Path $key -Name $n -Value $numbers[$n] -PropertyType DWord -Force | Out-Null }
}

# 項目を消す。消したら $true、なければ $false。
function Remove-UninstallEntry([string]$key = $UninstallKeyPath) {
    if (-not (Test-Path $key)) { return $false }
    Remove-Item -Path $key -Recurse -Force -ErrorAction Stop
    return $true
}

# スタートメニューのショートカット(管理者で呼ぶ)。設定画面がなければ、復旧だけ。
function Set-StartMenuShortcuts([string]$installRoot, [string]$settingsExe, [string]$folder = (Get-StartMenuFolder)) {
    New-Item -ItemType Directory -Force $folder | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $icon = Join-Path $installRoot 'kinamoci.ico'
    # ファイル名は、WScript.Shell が日本語を扱えない環境があるので、英数字で作ってから、付け替える
    function New-Shortcut([string]$name, [string]$target) {
        $tmp = Join-Path $folder 'kinamoci-new.lnk'
        $link = $shell.CreateShortcut($tmp)
        $link.TargetPath = $target
        $link.WorkingDirectory = Split-Path -Parent $target
        if (Test-Path -LiteralPath $icon) { $link.IconLocation = "$icon,0" }
        $link.Save()
        Move-Item -LiteralPath $tmp -Destination (Join-Path $folder "$name.lnk") -Force
    }
    New-Shortcut 'KinaMoci の復旧' (Join-Path $installRoot 'recovery\recover.cmd')
    $settingsLink = Join-Path $folder 'KinaMoci の設定.lnk'
    if ($settingsExe -and (Test-Path -LiteralPath $settingsExe)) { New-Shortcut 'KinaMoci の設定' $settingsExe }
    elseif (Test-Path -LiteralPath $settingsLink) { Remove-Item -LiteralPath $settingsLink -Force }
}

function Remove-StartMenuShortcuts([string]$folder = (Get-StartMenuFolder)) {
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction Stop }
}

# サインインのときの確かめ・kinamoci: のリンク・通知に出すアプリの名前を登録する(管理者で呼ぶ)。
# 設定画面がなければ、前の登録を消すだけ(なくなった実行ファイルを指したままにしない)。登録したら $true。
function Register-UpdateCheck([string]$installRoot, [string]$settingsExe) {
    if (-not $settingsExe -or -not (Test-Path -LiteralPath $settingsExe)) { [void](Unregister-UpdateCheck); return $false }
    foreach ($k in $UpdateRunKeyPath, "$UpdateLinkKeyPath\shell\open\command", $UpdateAppIdKeyPath) {
        if (-not (Test-Path $k)) { New-Item -Path $k -Force | Out-Null }
    }
    Set-ItemProperty -Path $UpdateRunKeyPath -Name $UpdateRunValueName -Value "`"$settingsExe`" --check-update"
    Set-ItemProperty -Path $UpdateLinkKeyPath -Name '(default)' -Value 'URL:KinaMoci'
    Set-ItemProperty -Path $UpdateLinkKeyPath -Name 'URL Protocol' -Value ''
    # --link を必ず 1 つ目に置く。リンクに引用符を入れて、ほかの引数を足されても、設定画面は 1 つ目で決める
    Set-ItemProperty -Path "$UpdateLinkKeyPath\shell\open\command" -Name '(default)' -Value "`"$settingsExe`" --link `"%1`""
    Set-ItemProperty -Path $UpdateAppIdKeyPath -Name 'DisplayName' -Value 'KinaMoci'
    $icon = Join-Path $installRoot 'kinamoci.ico'
    if (Test-Path -LiteralPath $icon) { Set-ItemProperty -Path $UpdateAppIdKeyPath -Name 'IconUri' -Value $icon }
    return $true
}

# 上の 3 つを消す(管理者で呼ぶ)。消したものがあれば $true。
function Unregister-UpdateCheck {
    $removed = $false
    $run = Get-ItemProperty -Path $UpdateRunKeyPath -ErrorAction SilentlyContinue
    if ($run -and ($run.PSObject.Properties.Name -contains $UpdateRunValueName)) {
        Remove-ItemProperty -Path $UpdateRunKeyPath -Name $UpdateRunValueName -ErrorAction Stop
        $removed = $true
    }
    foreach ($k in $UpdateLinkKeyPath, $UpdateAppIdKeyPath) {
        if (Test-Path $k) { Remove-Item -Path $k -Recurse -Force -ErrorAction Stop; $removed = $true }
    }
    return $removed
}

# 「更新を確かめる」の選択を書く(本人のプロセスで呼ぶ)。設定画面も、同じ値を読み書きする。値がなければ「確かめる」。
function Set-UpdateSetting([string]$value) {
    if (-not (Test-Path $UpdateSettingKeyPath)) { New-Item -Path $UpdateSettingKeyPath -Force | Out-Null }
    New-ItemProperty -Path $UpdateSettingKeyPath -Name 'UpdateCheck' -Value ([int]($value -eq 'on')) -PropertyType DWord -Force | Out-Null
}

# フォルダの中のファイルが、どれも使われていないか。読み込み中の DLL と実行中の exe は、独り占めでは開けない。
# フォルダの名前を変えられるかでは、見分けられない(DLL が読み込まれていても、変えられる)
function Test-FolderUnused([string]$path) {
    try {
        foreach ($f in @(Get-ChildItem -LiteralPath $path -Recurse -File -Force -ErrorAction Stop)) {
            [IO.File]::Open($f.FullName, 'Open', 'ReadWrite', 'None').Dispose()
        }
        return $true
    } catch { return $false }
}

# 更新のあと、古い版のフォルダ(名前が 12 桁の 16 進数)を消す(管理者で、新しい版の登録がそろったあとに呼ぶ)。
# 残すもの: $current(いまの版)、1 つ前の版、$referenced(ほかのユーザーの自動起動など)が指す版、使用中の版。
# 1 つ前の版は $previous。同じ版の入れ直しなどで分からなければ、残りのうち、いちばん新しく作られたもの。
# 使用中の版は、丸ごと残す(次の更新で、また試す)。消した数と、使用中などで消せなかった数を返す。
function Remove-OldVersions([string]$installRoot, [string]$current, [string]$previous = '', [string[]]$referenced = @()) {
    $result = [pscustomobject]@{ Removed = 0; Kept = 0 }
    $old = @(Get-ChildItem -LiteralPath $installRoot -Directory -Force | Where-Object {
            $_.Name -cmatch '^[0-9a-f]{12}$' -and $_.FullName -ne $current -and -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint)
        } | Sort-Object CreationTimeUtc -Descending)
    if ($old.Count -eq 0) { return $result }
    if (-not $previous -or $old.FullName -notcontains $previous) { $previous = $old[0].FullName }
    $keep = @($previous) + @($referenced | Where-Object { $_ } | ForEach-Object { Split-Path -Parent $_ })
    foreach ($d in $old) {
        if ($keep -contains $d.FullName) { continue }
        if (-not (Test-FolderUnused $d.FullName)) { $result.Kept++; Write-Host "古い版は、使用中のため残しました: $($d.FullName)"; continue }
        try { Remove-Item -LiteralPath $d.FullName -Recurse -Force -ErrorAction Stop; $result.Removed++; Write-Host "古い版を消しました: $($d.FullName)" }
        catch { $result.Kept++; Write-Host "古い版を消せませんでした: $($d.FullName) $_" -ForegroundColor Yellow }
    }
    return $result
}

# 残した古い版のフォルダの設定画面を、新しい版($current)のものに置き換える。
# 開いたままのアプリのメニューは、読み込んだままの古い DLL の隣の設定画面を開く。新しい設定画面は、登録されている版でなければ、
# 登録されている版の設定画面を開く(crates/kinamoci-settings/src/installed.rs)。
# 使用中のプログラムは、上書きできないが、名前は変えられる。名前を変えたものは、フォルダごと、次からの更新で消える。
# 戻り値: Updated(置き換えた数)・Failed(できなかった数。元のまま残す)
function Update-OldSettings([string]$installRoot, [string]$current) {
    $result = [pscustomobject]@{ Updated = 0; Failed = 0 }
    $name = 'kinamoci-settings.exe'
    $new = Join-Path $current $name
    if (-not (Test-Path -LiteralPath $new)) { return $result }
    foreach ($d in @(Get-ChildItem -LiteralPath $installRoot -Directory -Force)) {
        if ($d.Name -cnotmatch '^[0-9a-f]{12}$' -or $d.FullName -eq $current -or ($d.Attributes -band [IO.FileAttributes]::ReparsePoint)) { continue }
        $exe = Join-Path $d.FullName $name
        if (-not (Test-Path -LiteralPath $exe)) { continue }
        # 前の置き換えの分が、まだ開いたままのこともあるので、毎回、別の名前にする
        $aside = "$exe.$([guid]::NewGuid().ToString('N').Substring(0, 8)).old"
        $moved = $false
        try {
            if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -eq (Get-FileHash -LiteralPath $new -Algorithm SHA256).Hash) { continue }
            # 先に写しを作る(途中で失敗しても、設定画面がなくならないように)
            Copy-Item -LiteralPath $new -Destination "$exe.tmp" -Force -ErrorAction Stop
            Move-Item -LiteralPath $exe -Destination $aside -ErrorAction Stop
            $moved = $true
            Move-Item -LiteralPath "$exe.tmp" -Destination $exe -ErrorAction Stop
            $result.Updated++
            Write-Host "古い版の設定画面を、新しいものに置き換えました: $exe"
            # 開いたままなら消せない。そのまま残す
            Remove-Item -LiteralPath $aside -Force -ErrorAction SilentlyContinue
        } catch {
            $result.Failed++
            Write-Host "古い版の設定画面を、置き換えられませんでした: $exe $_" -ForegroundColor Yellow
            if ($moved -and -not (Test-Path -LiteralPath $exe)) { Move-Item -LiteralPath $aside -Destination $exe -ErrorAction SilentlyContinue }
            Remove-Item -LiteralPath "$exe.tmp" -Force -ErrorAction SilentlyContinue
        }
    }
    return $result
}

# インストール先のフォルダを消す(管理者で呼ぶ)。使用中で消せなかったフォルダの一覧を返す。
# 全員用の緊急停止のファイル(disable)などが直下に残っていれば、インストール先そのものは残す。
function Remove-InstallFiles([string]$installRoot = (Get-InstallRoot)) {
    $left = @()
    if (-not (Test-Path -LiteralPath $installRoot)) { return , $left }
    Get-ChildItem -LiteralPath $installRoot -Directory | ForEach-Object {
        $path = $_.FullName
        try { Remove-Item -LiteralPath $path -Recurse -Force -ErrorAction Stop; Write-Host "削除: $path"; Send-Report 'LOG' "removed $($_.Name)" }
        catch { $left += $path; Send-Report 'LOG' "kept $(Split-Path -Leaf $path)" }
    }
    $icon = Join-Path $installRoot 'kinamoci.ico'
    if (Test-Path -LiteralPath $icon) { Remove-Item -LiteralPath $icon -Force -ErrorAction SilentlyContinue }
    # インストールと解除の記録(-Report)。いま書いている解除の記録は、消せないので、呼んだ側が消す
    Get-ChildItem -LiteralPath $installRoot -File | Where-Object { $_.Name -eq 'install.log' -or $_.Name -eq 'uninstall.log' -or $_.Name -like 'install-progress-*.txt' } |
        Remove-Item -Force -ErrorAction SilentlyContinue
    if (-not (Get-ChildItem -LiteralPath $installRoot -Force)) { Remove-Item -LiteralPath $installRoot -Force -ErrorAction SilentlyContinue }
    return , $left
}
