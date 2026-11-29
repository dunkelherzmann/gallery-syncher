# Makes the Windows release files from what build.ps1 put in dist\:
#   powershell -ExecutionPolicy Bypass -File windows\scripts\package.ps1
# Writes dist\Gallery-Syncher-<version>-Windows-Setup.exe (the installer, windows\installer\GallerySyncher.iss) and
# dist\Gallery-Syncher-<version>-Windows.zip (both programs, to use without installing).
# Needs Inno Setup 6 (winget install JRSoftware.InnoSetup).
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$dist = Join-Path $root 'dist'
$iscc = @(
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source,
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is missing: winget install JRSoftware.InnoSetup' }
foreach ($f in 'Gallery Syncher.exe', 'gallery-syncher.exe') {
    if (-not (Test-Path (Join-Path $dist $f))) { throw "dist\$f is missing: run windows\scripts\build.ps1 first" }
}
# The version the programs carry (app/build.rs), so the installer and the zip are named the same.
$version = (Get-Item (Join-Path $dist 'Gallery Syncher.exe')).VersionInfo.ProductVersion
& $iscc /Q "/DAppVersion=$version" (Join-Path $root 'windows\installer\GallerySyncher.iss')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$setup = Join-Path $dist "Gallery-Syncher-$version-Windows-Setup.exe"
$zip = Join-Path $dist "Gallery-Syncher-$version-Windows.zip"
Remove-Item $zip -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $dist 'Gallery Syncher.exe'), (Join-Path $dist 'gallery-syncher.exe') -DestinationPath $zip
Write-Host "Built $setup and $zip ($version)"
