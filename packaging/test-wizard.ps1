# ウィザード(kinamoci.iss)を、偽の中身でコンパイルして動かし、install.ps1 の呼び方と終了コードの扱いを確かめる。
# 本物の install.ps1 は使わないので、何も登録しない。ウィザード自身も、何も入れない(アンインストーラーも作らない)。
#
# 使い方: packaging\test-wizard.ps1 -Iscc <ISCC.exe の場所>
param(
    [Parameter(Mandatory)][string]$Iscc,
    [string]$WorkDir = (Join-Path ([IO.Path]::GetTempPath()) "kinamoci wizard test $PID")
)
$ErrorActionPreference = 'Stop'
if (Test-Path $WorkDir) { throw "すでにあります: $WorkDir" }
$pkg = Join-Path $WorkDir 'pkg'
foreach ($f in 'bin\kinamoci_tsf.dll', 'bin\kinamoci-server.exe', 'bin\kinamoci-ctl.exe', 'data\base-mozc.kmdic') {
    New-Item -ItemType File -Force (Join-Path $pkg $f) | Out-Null
}
New-Item -ItemType Directory -Force (Join-Path $pkg 'scripts\windows') | Out-Null
# 偽の install.ps1: 受け取った引数が指すものがあるかを記録して、指定の終了コードで終わる
$stub = @'
param([string]$Dll, [string]$Server, [string]$Ctl, [string]$DataDir, [string]$LogonStart, [string]$StartMenu, [string]$UpdateCheck, [string]$Language, [switch]$Report)
$ok = (Test-Path -LiteralPath $Dll) -and (Test-Path -LiteralPath $Server) -and (Test-Path -LiteralPath $Ctl) -and (Test-Path -LiteralPath (Join-Path $DataDir 'base-mozc.kmdic'))
# 知らない行があっても、ウィザードは止まらないこと
Write-Output '##STEP check'
Write-Output '##STEP something-new'
Write-Output '##LOG copied kinamoci_tsf.dll'
Write-Output '##LOG no-such-code x'
Write-Output '##DATA 2/8'
Write-Output '##LOG'
Write-Output '##WARN logonrun'
if ($env:KINAMOCI_WIZARD_CODE -eq '1') { Write-Output '##ERROR noime' }
Set-Content -LiteralPath $env:KINAMOCI_WIZARD_RESULT -Value "paths=$ok bits=$([IntPtr]::Size * 8) report=$Report lang=$Language logon=$LogonStart menu=$StartMenu update=$UpdateCheck"
exit [int]$env:KINAMOCI_WIZARD_CODE
'@
Set-Content -LiteralPath (Join-Path $pkg 'scripts\windows\install.ps1') -Value $stub -Encoding UTF8

$failed = 0
try {
    # 同意の画面の文に、本体のライセンスの全文がそのまま入っていること(BOM がないと、画面で文字化けする)
    foreach ($page in 'wizard-license.txt', 'wizard-license-en.txt') {
        $licensePage = Join-Path $PSScriptRoot $page
        $head = [IO.File]::ReadAllBytes($licensePage)[0..2] -join ','
        if ($head -ne '239,187,191') { throw "$page を、BOM 付きの UTF-8 で保存してください" }
        $shown = [IO.File]::ReadAllText($licensePage).Replace("`r`n", "`n")
        foreach ($name in 'LICENSE-MIT', 'LICENSE-APACHE') {
            $full = [IO.File]::ReadAllText((Join-Path $PSScriptRoot "..\$name")).Replace("`r`n", "`n").Trim("`n")
            if (-not $shown.Contains($full)) { throw "$page の中身が、$name と違います" }
        }
    }
    # 正式な版と、先行版(数字の欄に「-alpha.1」を入れられない)の、どちらの名前でも作れること
    foreach ($version in '0.0.1-alpha.1', '1.1.0-rc.1', '0.0.0') {
        & $Iscc /Q "/DAppVersion=$version" "/DPackageDir=$pkg" "/O$WorkDir" (Join-Path $PSScriptRoot 'kinamoci.iss')
        if ($LASTEXITCODE -ne 0) { throw "$version のコンパイルに失敗しました(終了コード $LASTEXITCODE)" }
        $setup = Join-Path $WorkDir "KinaMoci-$version-setup.exe"
        # setup.exe の版の情報
        & (Join-Path $PSScriptRoot 'check-version-info.ps1') -Version $version -Files $setup
    }
    $env:KINAMOCI_WIZARD_RESULT = Join-Path $WorkDir 'result.txt'
    # install.ps1 の終了コードごとに、ウィザードが成功とするか。7 は、Inno Setup の「準備の段階で、続けられないと分かった」。
    # あわせて、言語と追加のタスクが install.ps1 に渡ること(/TASKS がなければ渡さず、前の選択を引き継がせる)
    foreach ($case in @(
            @{ Code = 0; Expected = 0; Args = @('/LANG=japanese'); Passed = 'lang=ja logon= menu= update=' },
            @{ Code = 2; Expected = 0; Args = @('/LANG=english', '/TASKS=logonstart'); Passed = 'lang=en logon=on menu=off update=off' },
            @{ Code = 1; Expected = 7; Args = @('/LANG=english', '/TASKS=startmenu,updatecheck'); Passed = 'lang=en logon=off menu=on update=on' })) {
        Remove-Item -LiteralPath $env:KINAMOCI_WIZARD_RESULT -ErrorAction SilentlyContinue
        $env:KINAMOCI_WIZARD_CODE = "$($case.Code)"
        $p = Start-Process $setup -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $case.Args) -Wait -PassThru
        $result = Get-Content -LiteralPath $env:KINAMOCI_WIZARD_RESULT -ErrorAction SilentlyContinue
        $ok = ($p.ExitCode -eq $case.Expected) -and ($result -eq "paths=True bits=64 report=True $($case.Passed)")
        if (-not $ok) { $failed++ }
        Write-Host "install.ps1=$($case.Code) setup=$($p.ExitCode)(期待 $($case.Expected)) $result -> $(if ($ok) { 'OK' } else { 'NG' })"
    }
} finally {
    Remove-Item Env:KINAMOCI_WIZARD_RESULT, Env:KINAMOCI_WIZARD_CODE -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $WorkDir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($failed -gt 0) { exit 1 }
