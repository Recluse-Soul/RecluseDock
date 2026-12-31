param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\RecluseDock'),
    [switch]$RemoveConfig,
    [switch]$Yes
)

$ErrorActionPreference = 'Stop'

$InstallDir = [System.IO.Path]::GetFullPath($InstallDir)
if (-not $Yes) {
    $answer = Read-Host 'Uninstall RecluseDock and remove its shortcuts? [y/N]'
    if ($answer -notmatch '^(y|yes)$') {
        Write-Host 'Cancelled.'
        return
    }
}

$target = Join-Path $InstallDir 'reclusedock.exe'
$processes = Get-Process -Name reclusedock -ErrorAction SilentlyContinue
if ($processes) {
    Write-Host 'Stopping RecluseDock...'
    foreach ($p in $processes) {
        try { $p.CloseMainWindow() | Out-Null } catch {}
    }
    Start-Sleep -Milliseconds 800
    Get-Process -Name reclusedock -ErrorAction SilentlyContinue | ForEach-Object {
        try { Stop-Process -Id $_.Id -Force -ErrorAction Stop } catch {}
    }
}

# Restore the native taskbar in case the app exited while taskbar takeover was active.
if (Test-Path -LiteralPath $target -PathType Leaf) {
    try { & $target --restore-shell | Out-Null } catch {}
}

$links = @(
    (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\RecluseDock.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'RecluseDock.lnk'),
    (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup\RecluseDock.lnk')
)
foreach ($link in $links) {
    if (Test-Path -LiteralPath $link -PathType Leaf) {
        Remove-Item -LiteralPath $link -Force
        Write-Host "Removed shortcut: $link"
    }
}

if (Test-Path -LiteralPath $InstallDir) {
    Remove-Item -LiteralPath $InstallDir -Recurse -Force
    Write-Host "Removed install directory: $InstallDir"
}

if ($RemoveConfig) {
    $configDir = Join-Path $env:LOCALAPPDATA 'RecluseDock\Harmony'
    if (Test-Path -LiteralPath $configDir) {
        Remove-Item -LiteralPath $configDir -Recurse -Force
        Write-Host "Removed configuration: $configDir"
    }
} else {
    $configDir = Join-Path $env:LOCALAPPDATA 'RecluseDock\Harmony'
    Write-Host "Kept configuration in $configDir (use -RemoveConfig to delete it)."
}

Write-Host 'Uninstall complete.'
