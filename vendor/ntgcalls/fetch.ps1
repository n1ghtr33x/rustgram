# Downloads the library for calls. It is too large for the repository.
# Run: powershell -ExecutionPolicy Bypass -File vendor\ntgcalls\fetch.ps1
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'
$url = 'https://github.com/pytgcalls/ntgcalls/releases/download/v4.0.0-rc02/ntgcalls.windows-x86_64-static_libs.zip'
$sum = '22f6c3df4bf8c6b046d4ad637b29c30f0ce6849915287c12f0179cae3d9b9cb7'
$lib = Join-Path $PSScriptRoot 'lib'
if (Test-Path (Join-Path $lib 'ntgcalls.lib')) { Write-Output 'ntgcalls.lib is already here'; return }
$work = Join-Path ([IO.Path]::GetTempPath()) ('ntgcalls-' + [guid]::NewGuid())
New-Item -ItemType Directory $work, $lib -Force | Out-Null
try {
    $zip = Join-Path $work 'ntgcalls.zip'
    Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
    if ((Get-FileHash $zip).Hash -ne $sum) { throw 'The checksum of the archive is wrong' }
    Expand-Archive $zip (Join-Path $work 'out')
    $found = Get-ChildItem (Join-Path $work 'out') -Recurse -Filter 'ntgcalls.lib' | Select-Object -First 1
    if (-not $found) { throw 'There is no ntgcalls.lib in the archive' }
    Copy-Item $found.FullName $lib
    Write-Output 'ntgcalls.lib is ready'
} finally {
    Remove-Item $work -Recurse -Force
}
