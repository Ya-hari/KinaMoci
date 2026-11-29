# KinaMoci の入力メソッドの登録の状態を調べる(読むだけ。何も変更しない。管理者権限は要らない)。
#
# 使い方: scripts\windows\status.ps1
# install.ps1 の前後に実行して、結果を比べる。
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。
param(
    # 「選択中の入力メソッド」の記録だけを調べて、問題がなければ終了コード 0、注意なら 2 で終わる(uninstall.ps1 が使う)
    [switch]$OnlySelectedProfile
)
$ErrorActionPreference = 'Continue'
$clsid = '{2CAD496E-FA02-4ADF-997C-75CF3CB88486}'
$profile = '{DC28E878-3788-4A7D-83BA-D5D24CA36B83}'
$langid = '0x00000411'
$summary = @()

function Show-Key($path) {
    if (-not (Test-Path $path)) { Write-Host "  (なし) $path"; return $false }
    $keys = @(Get-Item $path) + @(Get-ChildItem $path -Recurse -ErrorAction SilentlyContinue)
    foreach ($k in $keys) {
        Write-Host "  $($k.Name)"
        foreach ($n in $k.GetValueNames()) {
            Write-Host ("      [{0}] = {1}" -f $(if ($n) { $n } else { '(既定)' }), $k.GetValue($n))
        }
    }
    return $true
}
function Check($ok, $label) {
    $script:summary += [pscustomobject]@{ 結果 = $(if ($ok) { 'OK' } else { 'NG' }); 項目 = $label }
}

# 日本語で「いま選択中」と記録されている入力メソッドが、このユーザーで使えるものを指しているか。
# 使えないもの(登録が消えた、または、このユーザーには有効になっていない)を指していると、解除のあとに
# どの入力メソッドも使えなくなった事例がある。ただし、指していても入力できる場合もあるので、NG ではなく「注意」にする。
function Test-SelectedProfile {
    $asmKey = 'HKCU:\Software\Microsoft\CTF\Assemblies\0x00000411\{34745C63-B2F0-4784-8B67-5E12C8701A31}'
    $a = Get-ItemProperty $asmKey -ErrorAction SilentlyContinue
    if (-not $a -or -not $a.Default) { Write-Host '  選択中の入力メソッドの記録: なし'; return $true }
    $cur = "$($a.Default)"; $curProfile = "$($a.Profile)"
    if ($cur -eq '{00000000-0000-0000-0000-000000000000}') { Write-Host '  選択中の入力メソッドの記録: キーボードレイアウト(入力メソッドではない)'; return $true }
    $listed = $false
    Get-ChildItem 'HKCU:\Control Panel\International\User Profile' -ErrorAction SilentlyContinue | ForEach-Object {
        if ($_.GetValueNames() -contains "0411:$cur$curProfile") { $listed = $true }
    }
    $profKey = "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$cur\LanguageProfile\0x00000411\$curProfile"
    $prof = Get-ItemProperty $profKey -ErrorAction SilentlyContinue
    $registered = Test-Path "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$cur"
    $name = if ($prof -and $prof.Description) { $prof.Description } else { '(名前不明)' }
    Write-Host "  選択中の入力メソッドの記録: $cur $curProfile ($name)"
    if ($listed) { Write-Host '    → このユーザーの言語リストにある'; return $true }
    if ($prof -and $prof.Enable -eq 1) { Write-Host '    → HKLM で既定で有効'; return $true }
    if (-not $registered) { Write-Host '    → 注意: この入力メソッドは、もう登録されていない'; return $false }
    Write-Host '    → 注意: 登録はあるが、このユーザーには有効になっていない(言語リストになく、HKLM でも既定で有効ではない)'
    return $false
}
function Warn($ok, $label) {
    $script:summary += [pscustomobject]@{ 結果 = $(if ($ok) { 'OK' } else { '注意' }); 項目 = $label }
}

if ($OnlySelectedProfile) {
    $ok = Test-SelectedProfile
    if (-not $ok) {
        Write-Host '  どの入力メソッドも使えなくなったときは、Win+Space で入力メソッドを選び直すか、Win+R で ctfmon を実行してください。'
    }
    exit $(if ($ok) { 0 } else { 2 })
}
Write-Host '== 1. COM のクラス (HKLM\SOFTWARE\Classes\CLSID)'
$comKey = "HKLM:\SOFTWARE\Classes\CLSID\$clsid"
$hasCom = Show-Key $comKey
$dll = (Get-ItemProperty "$comKey\InprocServer32" -ErrorAction SilentlyContinue).'(default)'
$threading = (Get-ItemProperty "$comKey\InprocServer32" -ErrorAction SilentlyContinue).ThreadingModel
Check $hasCom 'COM のクラスが登録されている'
Check ($dll -and (Test-Path $dll)) "登録された DLL のファイルがある ($dll)"
Check ($threading -eq 'Apartment') 'ThreadingModel が Apartment'

Write-Host '== 2. TSF の入力メソッド (HKLM\SOFTWARE\Microsoft\CTF\TIP)'
$tipKey = "HKLM:\SOFTWARE\Microsoft\CTF\TIP\$clsid"
$hasTip = Show-Key $tipKey
Check $hasTip 'TSF に入力メソッドとして登録されている'
Check (Test-Path "$tipKey\LanguageProfile\$langid\$profile") '日本語(0x0411)のプロファイルがある'
$cat = "$tipKey\Category\Category"
Check (Test-Path "$cat\{34745C63-B2F0-4784-8B67-5E12C8701A31}") 'カテゴリ: キーボードの入力メソッド'
Check (Test-Path "$cat\{046B8C80-1647-40F7-9B21-B93B81AABC1B}") 'カテゴリ: 表示属性(下線)の提供'

Write-Host '== 3. 有効になっているか(Win+Space に出るか)'
# 登録のとき、プロファイルを「既定で有効」にしている。そのため、このユーザーの言語リストに追加しなくても、Win+Space に出る
# (Microsoft IME は逆で、HKLM では無効にして、ユーザーが追加すると有効になる)
$tipEnable = (Get-ItemProperty $tipKey -ErrorAction SilentlyContinue).Enable
$profileKey = "$tipKey\LanguageProfile\$langid\$profile"
$profileEnable = (Get-ItemProperty $profileKey -ErrorAction SilentlyContinue).Enable
$userKey = "HKCU:\Software\Microsoft\CTF\TIP\$clsid\LanguageProfile\$langid\$profile"
$userEnable = (Get-ItemProperty $userKey -ErrorAction SilentlyContinue).Enable
Write-Host "  HKLM の入力メソッド Enable = $tipEnable / HKLM のプロファイル Enable = $profileEnable / HKCU の上書き Enable = $(if ($null -eq $userEnable) { '(なし)' } else { $userEnable })"
Check ($tipEnable -eq 1) '入力メソッドが有効(HKLM の Enable = 1)'
Check ($profileEnable -eq 1) '日本語のプロファイルが既定で有効(HKLM の Enable = 1)'
Check ($userEnable -ne 0) 'このユーザーが無効にしていない(HKCU の Enable が 0 でない)'
$inList = $false
Get-ChildItem 'HKCU:\Control Panel\International\User Profile' -ErrorAction SilentlyContinue | ForEach-Object {
    $k = $_
    $k.GetValueNames() | Where-Object { $_ -match '^[0-9A-Fa-f]{4}:' -and $_ -like "*$clsid*" } | ForEach-Object { $script:inList = $true }
}
# 参考: 設定の「言語リスト」(Microsoft IME などをユーザーが追加するところ)に、KinaMoci が入っているか。入っていなくてよい
Write-Host "  (参考)このユーザーの言語リストへの追加: $(if ($inList) { 'あり' } else { 'なし。既定で有効なので、なくても Win+Space に出る' })"
Write-Host '== 3b. 選択中の入力メソッドの記録(解除のあとに、どの IME も使えなくなる事例の確認)'
$selOk = Test-SelectedProfile
Warn $selOk '選択中の入力メソッドの記録が、このユーザーで使えるものを指している'

Write-Host '== 4. 実行中のプロセスが読み込んでいるか(DLL のパスつき)'
$loaded = @()
Get-Process -ErrorAction SilentlyContinue | ForEach-Object {
    $proc = $_
    try { $m = $proc.Modules | Where-Object { $_.ModuleName -eq 'kinamoci_tsf.dll' }; if ($m) { $loaded += ("{0} (pid {1}): {2}" -f $proc.ProcessName, $proc.Id, $m.FileName) } } catch { }
}
if ($loaded.Count -gt 0) {
    $loaded | ForEach-Object { Write-Host "  $_" }
    if ($dll) {
        $stale = @($loaded | Where-Object { $_ -notlike "*$dll" })
        if ($stale.Count -gt 0) { Write-Host '  ※ 登録中の DLL とは別の(古い)DLL を読み込んだままのアプリがある。そのアプリを開き直すと、新しい DLL になる' }
    }
} else { Write-Host '  (なし)' }
Write-Host '== 5. ファイルとログ'
$root = Join-Path $env:ProgramFiles 'KinaMoci'
if (Test-Path $root) {
    Get-ChildItem $root -Recurse -File | ForEach-Object { Write-Host ("  {0}  ({1:N0} KB)" -f $_.FullName, ($_.Length / 1KB)) }
} else { Write-Host "  (なし) $root" }
$log = Join-Path $env:LOCALAPPDATA 'KinaMoci\log\tsf.log'
if (Test-Path $log) { Write-Host "  ログ: $log(最後の 10 行)"; Get-Content $log -Tail 10 | ForEach-Object { Write-Host "      $_" } } else { Write-Host "  (ログなし) $log" }
if (-not (Test-Path $log)) { Write-Host '  ※ ログは、起動(activated)・終了(deactivated)・登録・エラーのときに書く。キーを打つたびには書かない。ファイルがないのは、このビルドを読み込んだアプリがまだない、という意味' }
$disable = Join-Path $env:LOCALAPPDATA 'KinaMoci\disable'
Write-Host "  緊急停止のファイル: $(if (Test-Path $disable) { 'あり(IME はキーを受け取らない)' } else { 'なし' })"

Write-Host ''
Write-Host '== まとめ'
$summary | Format-Table -AutoSize | Out-String | Write-Host