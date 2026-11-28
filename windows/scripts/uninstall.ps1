# Removes Gallery Syncher from Program Files, its Start menu entry and its Installed apps entry. Leaves the app's
# data (%APPDATA%\Gallery Syncher: saved servers and what was sent) alone; it never deletes photos anywhere.
#   powershell -NoProfile -File "C:\Program Files\Gallery Syncher\uninstall.ps1" [-Quiet]
param([switch]$Quiet)
$ErrorActionPreference = 'Stop'
$name = 'Gallery Syncher'
$target = Join-Path $env:ProgramFiles $name
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    # Asked from Installed apps without rights: ask Windows for them.
    $quiet = if ($Quiet) { ' -Quiet' } else { '' }
    Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`"$quiet"
    exit 0
}
if (Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path -like "$target\*" }) {
    if (-not $Quiet) { Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show("$name is running. Close it, then uninstall again.", $name) | Out-Null }
    exit 1
}
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path ([Environment]::GetFolderPath('CommonPrograms')) "$name.lnk")
Remove-Item -Recurse -Force -ErrorAction SilentlyContinue 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\GallerySyncher'
# This script is in the folder it removes: the folder goes once the script has ended.
Get-ChildItem $target -Exclude 'uninstall.ps1' | Remove-Item -Recurse -Force
Start-Process cmd.exe -WindowStyle Hidden -ArgumentList "/c timeout /t 2 >nul & rmdir /s /q `"$target`""
if (-not $Quiet) { Write-Host "$name is uninstalled. Its data is still in $env:APPDATA\$name." }
