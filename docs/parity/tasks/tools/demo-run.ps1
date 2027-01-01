# Starts the demo hidden and prints the process id of rustgram.exe.
# Usage: & demo-run.ps1 -Exe <worktree>\target\debug\rustgram.exe -Dir <own folder for layout, pid and shots> [-Demo 3] [-Slow 8] [-Extra "theme = tinted;language = en"] [-More "--room"]
# The layout file is written anew at every start. Give a theme in -Extra: without it the look follows Windows.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Dir, [string]$Demo = '', [int]$Slow = 0, [string]$Extra = 'theme = tinted', [string]$More = '')
$dir = $Dir
New-Item -ItemType Directory -Force (Join-Path $dir 'shots') | Out-Null
$layout = Join-Path $dir 'layout.txt'
Remove-Item $layout -ErrorAction SilentlyContinue
if ($Extra -ne '') { [IO.File]::WriteAllLines($layout, ($Extra -split ';')) }
$env:RUSTGRAM_HIDDEN = '1'
$env:RUSTGRAM_MUTE = '1'
$env:RUSTGRAM_LAYOUT = $layout
$env:RUST_BACKTRACE = '1'
if ($Slow -gt 0) { $env:RUSTGRAM_SLOW = "$Slow" } else { Remove-Item Env:RUSTGRAM_SLOW -ErrorAction SilentlyContinue }
$flag = if ($Demo -ne '') { "--demo=$Demo" } else { '--demo' }
$exe = $Exe
$err = Join-Path $dir 'stderr.txt'
# cmd makes the file for errors itself, so nothing of this shell is inherited.
$shell = Start-Process cmd.exe -ArgumentList '/c', "`"`"$exe`" $flag $More 2> `"$err`"`"" -PassThru -WindowStyle Hidden
$id = $null
foreach ($try in 1..40) {
  Start-Sleep -Milliseconds 100
  $child = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($shell.Id) AND Name='rustgram.exe'"
  if ($child) { $id = $child.ProcessId; break }
}
Set-Content -Path (Join-Path $dir 'pid.txt') -Value $id
$id
