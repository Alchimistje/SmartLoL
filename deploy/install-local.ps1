# Install a built SmartLoL release on this PC and restart it. Run from a normal terminal,
# not from inside another app's sandbox (its AppData would be a private copy).
param([Parameter(Mandatory)][string]$Version)

$setup = Join-Path $PSScriptRoot "..\client\src-tauri\target\release\bundle\nsis\SmartLoL_${Version}_x64-setup.exe"
$exe = Join-Path $env:LOCALAPPDATA "SmartLoL\smartlol-client.exe"
$log = Join-Path $env:LOCALAPPDATA "nl.smartlol.client\logs\SmartLoL.log"

Get-Process smartlol-client -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Process $setup -ArgumentList '/S' -Wait
"installed: " + (Get-Item $exe).VersionInfo.ProductVersion
Start-Process $exe
Start-Sleep 8
Get-Content $log -Tail 4
