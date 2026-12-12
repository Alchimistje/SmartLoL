# Build a signed SmartLoL installer and (with -Publish) put it on a GitHub release
# together with the updater manifest `latest.json`, so installed apps update themselves.
#
#   .\deploy\release.ps1 -Version 0.3.0                      # bump + build + sign only
#   .\deploy\release.ps1 -Version 0.3.0 -Notes notes.md -Publish
#
# Needs: the updater signing key at ~/.tauri/smartlol.key (never in git), and `gh` signed in.
# Push main before -Publish: the release tag is created on origin's main.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Notes = "",
    [switch]$Publish,
    [string]$Repo = "Alchimistje/SmartLoL",
    [string]$KeyPath = "$HOME\.tauri\smartlol.key"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$client = Join-Path $root "client"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 0.3.0" }
if (-not (Test-Path $KeyPath)) { throw "Signing key not found at $KeyPath" }

# 1. Version in the three places Tauri reads it.
$re = [regex]'("version":\s*")\d+\.\d+\.\d+(")'
foreach ($f in @("$client\package.json", "$client\src-tauri\tauri.conf.json")) {
    $t = [IO.File]::ReadAllText($f)
    [IO.File]::WriteAllText($f, $re.Replace($t, "`${1}$Version`${2}", 1))
}
$cargo = "$client\src-tauri\Cargo.toml"
$t = [IO.File]::ReadAllText($cargo)
[IO.File]::WriteAllText($cargo, ([regex]'(?m)^version = "\d+\.\d+\.\d+"').Replace($t, "version = `"$Version`"", 1))

# 2. Signed build (the .sig sits next to the installer).
$env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($KeyPath)
if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }
Push-Location $client
try { npx tauri build; if ($LASTEXITCODE) { throw "tauri build failed" } } finally { Pop-Location }
Remove-Item Env:\TAURI_SIGNING_PRIVATE_KEY

$name = "SmartLoL_${Version}_x64-setup.exe"
$exe = "$client\src-tauri\target\release\bundle\nsis\$name"
$sig = "$exe.sig"
if (-not (Test-Path $sig)) { throw "No signature at $sig (createUpdaterArtifacts off?)" }
Write-Host "Built $exe"
if (-not $Publish) { return }

# 3. Release with installer + signature, then the manifest pointing at the installer's API URL.
$tag = "v$Version"
$ghArgs = @("release", "create", $tag, $exe, $sig, "--repo", $Repo, "--target", "main", "--title", "SmartLoL $Version")
if ($Notes) { $ghArgs += @("--notes-file", $Notes) } else { $ghArgs += @("--notes", "SmartLoL $Version") }
gh @ghArgs
if ($LASTEXITCODE) { throw "gh release create failed" }

$url = gh api "repos/$Repo/releases/tags/$tag" --jq ".assets[] | select(.name == `"$name`") | .url"
if (-not $url) { throw "Installer asset not found on $tag" }
$body = if ($Notes) { [IO.File]::ReadAllText((Resolve-Path $Notes)) } else { "SmartLoL $Version" }
$manifest = [ordered]@{
    version   = $Version
    notes     = $body
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        "windows-x86_64" = [ordered]@{ signature = [IO.File]::ReadAllText($sig).Trim(); url = $url.Trim() }
    }
}
$latest = Join-Path ([IO.Path]::GetTempPath()) "latest.json"
[IO.File]::WriteAllText($latest, ($manifest | ConvertTo-Json -Depth 5))
gh release upload $tag $latest --repo $Repo --clobber
if ($LASTEXITCODE) { throw "uploading latest.json failed" }
Remove-Item $latest
Write-Host "Published $tag with latest.json"
