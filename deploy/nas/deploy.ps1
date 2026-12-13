# Deploy the SmartLoL data plant to the QNAP NAS.
#   .\deploy\nas\deploy.ps1            copy code, rebuild and (re)start the container
#   .\deploy\nas\deploy.ps1 -Logs      follow the container logs afterwards
param(
    [string]$NasHost = "10.11.4.1",
    [string]$User = "xpl0it",
    [string]$Key = "$env:USERPROFILE\.ssh\smartlol_nas",
    [string]$AppShare = "S:\smartlol",
    [switch]$Logs
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."

Write-Host "Copying code to $AppShare\app ..."
robocopy "$root\plant" "$AppShare\app\plant" /MIR /NFL /NDL /NJH /NJS /NP /XD .venv __pycache__ .pytest_cache .ruff_cache | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy plant failed ($LASTEXITCODE)" }
robocopy "$root\deploy\nas" "$AppShare\app\deploy\nas" /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy deploy failed ($LASTEXITCODE)" }
$global:LASTEXITCODE = 0

$remote = @'
set -e
export DOCKER_CONFIG=/share/Container/smartlol/.docker
mkdir -p "$DOCKER_CONFIG"
# BuildKit's cache on this NAS points at ZFS datasets that no longer exist; the classic builder works.
export DOCKER_BUILDKIT=0 COMPOSE_DOCKER_CLI_BUILD=0
D=/share/ZFS530_DATA/.qpkg/container-station/bin/docker
chmod 700 /share/Container/smartlol/secrets
chmod 600 /share/Container/smartlol/secrets/riot_api_key
cd /share/Container/smartlol/app/deploy/nas
$D compose up -d --build
$D compose ps
'@
$remote = $remote -replace "`r", ""
ssh -i $Key -o BatchMode=yes "$User@$NasHost" $remote
if ($LASTEXITCODE -ne 0) { throw "remote deploy failed ($LASTEXITCODE)" }

if ($Logs) {
    ssh -i $Key -o BatchMode=yes "$User@$NasHost" "DOCKER_CONFIG=/share/Container/smartlol/.docker /share/ZFS530_DATA/.qpkg/container-station/bin/docker logs -f --tail 50 smartlol-plant"
}
