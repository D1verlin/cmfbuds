param(
    [string]$Version = "0.1.0"
)

$ErrorActionPreference = "Stop"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Build failed" }

$dist = Join-Path $PSScriptRoot "dist"
New-Item -ItemType Directory -Path $dist -Force | Out-Null

$exe = Join-Path $PSScriptRoot "target\release\cmfbuds.exe"
$zipPath = Join-Path $dist "cmfbuds-$Version-x64.zip"
Compress-Archive -LiteralPath $exe -DestinationPath $zipPath -Force

$zip = Get-Item -LiteralPath $zipPath
$sha = (Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash.ToLowerInvariant()

$entry = @{
    id           = "cmfbuds"
    name         = "CMF Buds"
    version      = $Version
    license      = "MIT"
    source       = ""
    by           = "community"
    author       = "Local"
    experimental = $true
    uninstall    = "--uninstall"
    files        = @{
        x64 = @{
            url    = $zip.FullName
            sha256 = $sha
            size   = $zip.Length
        }
    }
    summary      = "CMF Buds Pro 2 / Nothing Ear battery widget and ANC controller for RustyFiles Dock."
    description  = "Displays Left, Right and Case battery levels in the RustyFiles Dock (or Windows taskbar) with a Nothing OS minimalist ANC control flyout. Follows look.json live. Completely local Bluetooth RFCOMM communication, zero network requests."
    usage        = "Click the Dock pill (or press Open again) to toggle the ANC & battery flyout. Right-click the pill for Dock alignment, Case battery toggle, Hide when disconnected, Follow RustyFiles look, and Start with Windows."
}

$manifest = @{ addons = @($entry) } | ConvertTo-Json -Depth 6
$manifestPath = Join-Path $dist "local-addons.json"
[IO.File]::WriteAllText($manifestPath, $manifest, [Text.UTF8Encoding]::new($false))

Write-Host "Packaged: $zipPath ($($zip.Length) bytes, sha256=$sha)"
Write-Host "Local manifest: $manifestPath"
Write-Host "Test in RustyFiles with:"
Write-Host "  `$env:RUSTYFILES_MULTI_INSTANCE = '1'"
Write-Host "  `$env:RUSTYFILES_ADDONS_MANIFEST = '$manifestPath'"
Write-Host "  rustyfiles --settings=addons"
