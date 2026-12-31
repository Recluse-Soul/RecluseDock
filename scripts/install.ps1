param(
    [string]$Source = (Join-Path $PSScriptRoot '..\src-tauri\target\release\reclusedock.exe'),
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\RecluseDock'),
    [switch]$DesktopShortcut,
    [switch]$StartWithWindows
)

$ErrorActionPreference = 'Stop'

$Source = [System.IO.Path]::GetFullPath($Source)
if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
    throw "Release executable not found: $Source`nBuild it first: cargo build --release --features tauri/custom-protocol (or npm run build)."
}

$running = Get-Process -Name reclusedock -ErrorAction SilentlyContinue
if ($running) {
    throw 'RecluseDock is running. Quit it from the tray menu before installing.'
}

$InstallDir = [System.IO.Path]::GetFullPath($InstallDir)
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$target = Join-Path $InstallDir 'reclusedock.exe'
Copy-Item -LiteralPath $Source -Destination $target -Force

$uninstallSrc = Join-Path $PSScriptRoot 'uninstall.ps1'
if (Test-Path -LiteralPath $uninstallSrc -PathType Leaf) {
    Copy-Item -LiteralPath $uninstallSrc -Destination (Join-Path $InstallDir 'uninstall.ps1') -Force
}

$shell = New-Object -ComObject WScript.Shell
function New-Shortcut([string]$LinkPath, [string]$TargetPath, [string]$WorkingDirectory, [string]$Description) {
    $shortcut = $shell.CreateShortcut($LinkPath)
    $shortcut.TargetPath = $TargetPath
    $shortcut.WorkingDirectory = $WorkingDirectory
    $shortcut.Description = $Description
    $shortcut.IconLocation = "$TargetPath,0"
    $shortcut.Save()
}

$startMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$startMenuLink = Join-Path $startMenuDir 'RecluseDock.lnk'
New-Shortcut $startMenuLink $target $InstallDir 'RecluseDock'

if ($DesktopShortcut) {
    $desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) 'RecluseDock.lnk'
    New-Shortcut $desktopLink $target $InstallDir 'RecluseDock'
}

if ($StartWithWindows) {
    $startupDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'
    $startupLink = Join-Path $startupDir 'RecluseDock.lnk'
    New-Shortcut $startupLink $target $InstallDir 'RecluseDock'
}

Write-Host 'RecluseDock installed:'
Write-Host "  Executable : $target"
Write-Host "  Start menu : $startMenuLink"
if ($DesktopShortcut) {
    Write-Host "  Desktop    : $desktopLink"
}
if ($StartWithWindows) {
    Write-Host "  Startup    : $startupLink"
}
Write-Host 'Start it from the Start menu, or run:'
Write-Host "  & '$target'"
