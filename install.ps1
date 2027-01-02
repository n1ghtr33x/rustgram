# Builds the fast version and installs it: the program in "app", shortcuts on the
# desktop and in the Start menu. Run: powershell -ExecutionPolicy Bypass -File install.ps1
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Set-Location $root
Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'Не удалось собрать программу.' }
$from = Join-Path $root 'target\release'
$app = Join-Path $root 'app'
$exe = Join-Path $app 'Rustgram.exe'
New-Item -ItemType Directory -Force $app | Out-Null
# A running copy keeps its files locked.
$again = 'Закройте Rustgram и запустите установку ещё раз.'
$quit = Start-Process (Join-Path $from 'rustgram.exe') '--quit' -PassThru
if (-not $quit.WaitForExit(30000) -or $quit.ExitCode -ne 0) { throw $again }
# A copy with a folder of its own does not hear --quit, and keeps them too.
try {
    Copy-Item (Join-Path $from 'rustgram.exe') $exe -Force
    Copy-Item (Join-Path $from '*.dll') $app -Force
} catch {
    throw $again
}
$shell = New-Object -ComObject WScript.Shell
foreach ($place in 'Desktop', 'Programs') {
    $link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath($place)) 'Rustgram.lnk'))
    $link.TargetPath = $exe
    $link.WorkingDirectory = $app
    $link.IconLocation = "$exe,0"
    $link.Description = 'Rustgram'
    $link.Save()
}
Write-Output "Готово: $exe"
