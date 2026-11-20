param(
  [string]$Source,
  [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Ara"),
  [string]$Mirror = "https://ghfast.top/https://github.com/srf-27/Ara/releases/latest/download"
)
$ErrorActionPreference = "Stop"
$asset = "ara-x86_64-pc-windows-msvc.tar.gz"
$tmp = Join-Path $env:TEMP ("ara-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  if ($Source -and (Test-Path $Source -PathType Container)) {
    $dir = $Source
  } else {
    if ($Source) {
      $archive = $Source
    } else {
      $archive = Join-Path $tmp $asset
      Invoke-WebRequest -Uri "$Mirror/$asset" -OutFile $archive
    }
    tar -xzf $archive -C $tmp
    if ($LASTEXITCODE -ne 0) { throw "extract failed: $archive" }
    $dir = Join-Path $tmp "ara"
  }
  $files = @("ara.exe", "ara-gui.exe", "wintun.dll")
  foreach ($file in ($files + "ara.toml.example")) {
    if (-not (Test-Path -LiteralPath (Join-Path $dir $file) -PathType Leaf)) {
      throw "$file missing in $dir"
    }
  }
  New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
  foreach ($file in $files) {
    Copy-Item -LiteralPath (Join-Path $dir $file) -Destination $InstallDir -Force
  }
  $cfg = Join-Path $InstallDir "ara.toml"
  if (-not (Test-Path $cfg)) { Copy-Item (Join-Path $dir "ara.toml.example") $cfg }
  & (Join-Path $InstallDir "ara.exe") --help | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "installed ara.exe failed --help" }
  Write-Output "installed to $InstallDir; open ara-gui.exe or run ara.exe --help"
} finally {
  Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
