param(
    [string]$Dotnet = "dotnet",
    [string]$InnoCompiler,
    [string]$VCRuntime
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root "target/dist"
$stage = Join-Path $dist ("win-publish-" + [Guid]::NewGuid().ToString("N"))
$payload = Join-Path $stage "ara"
if ($InnoCompiler -and -not $VCRuntime) { throw "Supply -VCRuntime with -InnoCompiler." }
if ($VCRuntime) { $VCRuntime = (Resolve-Path -LiteralPath $VCRuntime).Path }
Push-Location $root
try {
    cargo build --release --workspace --locked
    if ($LASTEXITCODE) { throw "Rust build failed" }
    & $Dotnet publish ara-gui/windows/Ara.Desktop.csproj -c Release -p:Platform=x64 -p:RestoreLockedMode=true -o $payload
    if ($LASTEXITCODE) { throw "WinUI publish failed" }
    foreach ($file in @("Ara.Desktop.exe", "resources.pri", "MainPage.xbf", "Controls/ExpandableSettingControl.xbf", "Controls/ExpandableSettingHeaderControl.xbf", "Languages/en.json", "Languages/zh.json", "Sounds/incoming.wav")) {
        if (-not (Test-Path -LiteralPath (Join-Path $payload $file))) {
            throw "Published desktop resource missing: $file"
        }
    }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "target" }
    Copy-Item "$target/release/ara-gui.exe" (Join-Path $payload "ara-backend.exe")
    Copy-Item "$target/release/ara-gui.exe","$target/release/ara.exe","$target/release/ara-server.exe" $payload
    Copy-Item ara/vendor/wintun.dll,ara-gui/assets/ara.ico,ara.toml.example $payload
    Copy-Item docs/packaging.md (Join-Path $payload "README.md")
    New-Item -Path (Join-Path $payload "licenses") -ItemType Directory | Out-Null
    Copy-Item LICENSE (Join-Path $payload "licenses/Ara.txt")
    Copy-Item ara/vendor/WINTUN-LICENSE.txt (Join-Path $payload "licenses/Wintun.txt")
    if ($VCRuntime) { Copy-Item -LiteralPath $VCRuntime -Destination (Join-Path $payload "vcruntime140.dll") }
    tar -czf (Join-Path $dist "ara-x86_64-pc-windows-msvc.tar.gz") -C $stage ara
    if ($LASTEXITCODE) { throw "Archive failed" }
    if ($InnoCompiler) {
        $version = (Get-Item -LiteralPath (Join-Path $payload "Ara.Desktop.exe")).VersionInfo.ProductVersion.Split('+')[0]
        & $InnoCompiler /Qp "/dVCRuntime=$VCRuntime" "/dPayload=$payload" "/dAraVersion=$version" scripts/installer.iss
        if ($LASTEXITCODE) { throw "Inno Setup build failed" }
    }
    $devPublish = New-Item -Path (Join-Path $dist "ara") -ItemType Directory -Force
    Get-ChildItem -LiteralPath $payload | Copy-Item -Destination $devPublish.FullName -Recurse -Force
    Write-Output (Join-Path $root "target/dist/ara/ara-gui.exe")
} finally {
    if (Test-Path -LiteralPath $stage) {
        $resolvedStage = (Resolve-Path -LiteralPath $stage).Path
        $distRoot = (Resolve-Path -LiteralPath $dist).Path.TrimEnd('\') + '\'
        if ($resolvedStage.StartsWith($distRoot, [StringComparison]::OrdinalIgnoreCase) -and
            [IO.Path]::GetFileName($resolvedStage).StartsWith("win-publish-")) {
            Remove-Item -LiteralPath $resolvedStage -Recurse -Force
        }
    }
    Pop-Location
}
