<#
.SYNOPSIS
  worktree ごとに、大きさ・PR の状態・残っている作業を一覧にする。何も消さない。

.DESCRIPTION
  片づけの決まりは CLAUDE.md の「使い終わった worktree とブランチ」を参照。`git fetch` もしない(読むだけ)。
  PR の状態は `gh` で読む。`gh` がない、つながらないときは「不明」になる。

  見立て:
    片づけられる  PR がマージ済みで、手元がその PR の最後のコミットと同じ。コミットし忘れもない
    残す          本体、開いている PR、コミットし忘れ、PR にないコミットがある、ロックしてある、など
    要確認        PR がない、PR がマージされずに閉じた、1 日以内にビルドしている(ほかの作業が使っているかもしれない)、PR の状態が分からない
  「片づけられる」でも、使っているセッションや、動いているビルドがないかは、別に確かめること。
  「消えるファイル」は、.gitignore に入っているもの(target のほかに、モデルや秘密の設定があることがある)。

.EXAMPLE
  pwsh scripts/dev/worktrees.ps1
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

# リンクの先は数えない(ほかの場所のものなので)
function Get-FolderGB([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return 0 }
    $sum = [long]0
    $folders = New-Object System.Collections.Stack
    $folders.Push([System.IO.DirectoryInfo]$Path)
    while ($folders.Count -gt 0) {
        try {
            foreach ($item in $folders.Pop().EnumerateFileSystemInfos()) {
                if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { continue }
                if ($item -is [System.IO.DirectoryInfo]) { $folders.Push($item) } else { $sum += $item.Length }
            }
        } catch [System.UnauthorizedAccessException], [System.IO.IOException] { continue }
    }
    return [math]::Round($sum / 1GB, 1)
}

# target の中のフォルダの、いちばん新しい更新の時刻。ビルドしていなければ $null
function Get-LastBuild([string]$Target) {
    return Get-ChildItem -LiteralPath $Target -Directory -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty LastWriteTime
}

function Get-PullRequest([string]$Branch) {
    if (-not $Branch) { return $null }
    $json = gh pr list --state all --head $Branch --limit 20 --json number,state,headRefOid
    if ($LASTEXITCODE -ne 0) { throw 'gh で PR を読めませんでした' }
    # 同じ名前のブランチの PR がいくつもあるときは、いちばん新しいもの
    return $json | ConvertFrom-Json | ForEach-Object { $_ } | Sort-Object number -Descending | Select-Object -First 1
}

$worktrees = @()
foreach ($line in (git -C $PSScriptRoot worktree list --porcelain)) {
    if ($line -like 'worktree *') {
        $current = @{ Path = $line.Substring(9); Branch = ''; Head = ''; Locked = $false; Missing = $false }
        $worktrees += $current
    }
    elseif ($line -like 'HEAD *') { $current.Head = $line.Substring(5) }
    elseif ($line -like 'branch refs/heads/*') { $current.Branch = $line.Substring(18) }
    elseif ($line -like 'locked*') { $current.Locked = $true }
    elseif ($line -like 'prunable*') { $current.Missing = $true }
}
if ($worktrees.Count -eq 0) { throw 'worktree を読めませんでした' }

$main = $worktrees[0].Path
$rows = foreach ($w in $worktrees) {
    if ($w.Missing) {
        [pscustomobject]@{ worktree = Split-Path $w.Path -Leaf; 'target(GB)' = 0; ビルド = ''; PR = ''; 見立て = '要確認(フォルダがない)'; ブランチ = $w.Branch; 消えるファイル = '' }
        continue
    }
    $status = @(git -C $w.Path status --porcelain --ignored)
    if ($LASTEXITCODE -ne 0) { throw "状態を読めませんでした: $($w.Path)" }
    $dirty = @($status | Where-Object { $_ -notlike '!!*' }).Count
    $ignored = @($status | Where-Object { $_ -like '!! *' } | ForEach-Object { $_.Substring(3) } | Where-Object { $_ -ne 'target/' })
    $known = $true
    $pr = $null
    try { $pr = Get-PullRequest $w.Branch } catch { $known = $false }

    $built = Get-LastBuild (Join-Path $w.Path 'target')
    $verdict =
        if ($w.Path -eq $main) { '残す(本体)' }
        elseif ($w.Locked) { '残す(ロック)' }
        elseif ($dirty -gt 0) { "残す(コミットし忘れ $dirty)" }
        elseif (-not $known) { '要確認(PR が不明)' }
        elseif (-not $pr) { '要確認(PR なし)' }
        elseif ($pr.state -eq 'OPEN') { '残す(PR が開いている)' }
        elseif ($pr.headRefOid -ne $w.Head) { '残す(PR と違うコミット)' }
        elseif ($built -gt (Get-Date).AddDays(-1)) { '要確認(1 日以内にビルド)' }
        elseif ($pr.state -eq 'MERGED') { '片づけられる' }
        else { '要確認(PR が閉じた)' }

    [pscustomobject]@{
        worktree       = Split-Path $w.Path -Leaf
        'target(GB)'   = Get-FolderGB (Join-Path $w.Path 'target')
        ビルド         = if ($built) { $built.ToString('MM-dd HH:mm') } else { '' }
        PR             = if ($pr) { "#$($pr.number) $($pr.state)" } elseif ($known) { '' } else { '不明' }
        見立て         = $verdict
        ブランチ       = if ($w.Branch) { $w.Branch } else { '(なし)' }
        消えるファイル = $ignored -join ' '
    }
}

$rows | Sort-Object 'target(GB)' -Descending | Format-Table -AutoSize -Wrap | Out-String -Width 200 | Write-Output
'target の合計: {0:N1} GB' -f ($rows | Measure-Object 'target(GB)' -Sum).Sum
$drive = (Get-Item -LiteralPath $main).PSDrive
'{0} ドライブの空き: {1:N1} GB' -f $drive.Name, ($drive.Free / 1GB)
