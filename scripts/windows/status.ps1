# KinaMoci の入力メソッドの登録の状態を調べる(読むだけ。何も変更しない。管理者権限は要らない)。
#
# 使い方: scripts\windows\status.ps1
# install.ps1 の前後に実行して、結果を比べる。
#
# 注意: このファイルは「BOM 付きの UTF-8」で保存すること(install.ps1 の説明を参照)。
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

Write-Host '== 3. このユーザーの言語リスト (HKCU\Control Panel\International\User Profile)'
$inList = $false
Get-ChildItem 'HKCU:\Control Panel\International\User Profile' -ErrorAction SilentlyContinue | ForEach-Object {
    $k = $_
    Write-Host "  [$($k.PSChildName)]"
    $k.GetValueNames() | Where-Object { $_ -match '^[0-9A-Fa-f]{4}:' } | ForEach-Object {
        Write-Host "      $_"
        if ($_ -like "*$clsid*") { $script:inList = $true }
    }
}
# 登録しただけでは、言語リストには入らない。「キーボードの追加」で、ユーザーが追加すると入る
Check $inList 'このユーザーの日本語のキーボードに追加されている(追加するまでは NG でよい)'

Write-Host '== 4. 実行中のプロセスが読み込んでいるか'
$loaded = @()
Get-Process -ErrorAction SilentlyContinue | ForEach-Object {
    try { if ($_.Modules | Where-Object { $_.ModuleName -eq 'kinamoci_tsf.dll' }) { $loaded += $_.ProcessName } } catch { }
}
if ($loaded.Count -gt 0) { Write-Host "  読み込んでいるプロセス: $(($loaded | Sort-Object -Unique) -join ', ')" } else { Write-Host '  (なし)' }

Write-Host '== 5. ファイルとログ'
$root = Join-Path $env:ProgramFiles 'KinaMoci'
if (Test-Path $root) {
    Get-ChildItem $root -Recurse -File | ForEach-Object { Write-Host ("  {0}  ({1:N0} KB)" -f $_.FullName, ($_.Length / 1KB)) }
} else { Write-Host "  (なし) $root" }
$log = Join-Path $env:LOCALAPPDATA 'KinaMoci\log\tsf.log'
if (Test-Path $log) { Write-Host "  ログ: $log(最後の 10 行)"; Get-Content $log -Tail 10 | ForEach-Object { Write-Host "      $_" } } else { Write-Host "  (ログなし) $log" }
$disable = Join-Path $env:LOCALAPPDATA 'KinaMoci\disable'
Write-Host "  緊急停止のファイル: $(if (Test-Path $disable) { 'あり(IME はキーを受け取らない)' } else { 'なし' })"

Write-Host ''
Write-Host '== まとめ'
$summary | Format-Table -AutoSize | Out-String | Write-Host