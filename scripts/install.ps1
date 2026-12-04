param(
  [string]$Source,
  [string]$InstallDir,
  [string]$Mirror = "https://ghfast.top/https://github.com/srf-27/Ara/releases/latest/download"
)

$ErrorActionPreference = "Stop"
$asset = "Ara-Setup-x64.exe"
$download = $null
try {
  if ($Source) {
    $installer = (Resolve-Path -LiteralPath $Source).Path
    if (-not (Test-Path -LiteralPath $installer -PathType Leaf) -or
        [IO.Path]::GetExtension($installer) -ine ".exe") {
      throw "Specify an Ara Inno Setup installer .exe. For portable use, extract the archive and run ara-gui.exe."
    }
  } else {
    $download = Join-Path $env:TEMP ("ara-setup-" + [guid]::NewGuid().ToString("N") + ".exe")
    Invoke-WebRequest -Uri "$Mirror/$asset" -OutFile $download
    $installer = $download
  }
  $arguments = @()
  if ($InstallDir) { $arguments += '/DIR="' + [IO.Path]::GetFullPath($InstallDir) + '"' }
  $process = if ($arguments) {
    Start-Process -FilePath $installer -ArgumentList $arguments -Wait -PassThru
  } else {
    Start-Process -FilePath $installer -Wait -PassThru
  }
  if ($process.ExitCode -ne 0) { throw "Ara Setup exited with code $($process.ExitCode)." }
} finally {
  if ($download) { Remove-Item -LiteralPath $download -ErrorAction SilentlyContinue }
}
