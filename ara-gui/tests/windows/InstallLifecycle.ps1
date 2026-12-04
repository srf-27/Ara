param(
    [Parameter(Mandatory)][string]$Baseline,
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$Work
)

$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\srf-27.Ara_is1'
if (Test-Path $key) { throw 'Run in a clean Windows test account.' }
$Work = (New-Item -ItemType Directory -Path $Work).FullName
$original = Join-Path $Work 'original'
$other = Join-Path $Work 'other'
$installArguments = '/VERYSILENT /SUPPRESSMSGBOXES /SP- /NORESTART /NOICONS /DIR="{0}"'
$uninstallArguments = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'

function Run-Setup($Path, $Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode) { throw "$Path exited $($process.ExitCode)" }
}

try {
    Run-Setup $Baseline ($installArguments -f $original)
    $registered = (Get-ItemProperty $key).InstallLocation.TrimEnd('\')
    if ($registered -ne $original) { throw "Expected registered installation at $original" }
    $config = Join-Path $original 'ara.toml'
    'existing user configuration' | Set-Content -LiteralPath $config
    Run-Setup $Candidate ($installArguments -f $other)
    $registered = (Get-ItemProperty $key).InstallLocation.TrimEnd('\')
    if ($registered -ne $original -or (Test-Path $other)) {
        throw "Repeat installation used a second directory. Registry points at $registered."
    }
    if ((Get-Content -LiteralPath $config -Raw).Trim() -ne 'existing user configuration') {
        throw 'Upgrade overwrote the existing configuration.'
    }
    $wrongTarget = Start-Process -FilePath $Candidate -ArgumentList (
        (($installArguments -f $other) + ' /AraUpdate="{0}"') -f $other
    ) -WindowStyle Hidden -Wait -PassThru
    if ($wrongTarget.ExitCode -eq 0 -or (Test-Path $other)) {
        throw 'An in-app update must refuse a different installation directory.'
    }
    $repeat = Start-Process -FilePath $Candidate -ArgumentList ($installArguments -f $other) -WindowStyle Hidden -Wait -PassThru
    if ($repeat.ExitCode -eq 0 -or (Test-Path $other)) {
        throw 'Reopening the same installer must not install again.'
    }
    $uninstaller = Get-ChildItem -LiteralPath $original -File -Filter 'unins*.exe'
    if ($uninstaller.Count -ne 1) { throw 'Expected one uninstaller.' }
    Run-Setup $uninstaller.FullName $uninstallArguments
    if ((Test-Path $key) -or (Test-Path (Join-Path $original 'Ara.Desktop.exe')) -or !(Test-Path $config)) {
        throw 'Uninstall should remove the application and its registration and preserve the configuration.'
    }
    foreach ($view in 'Registry64','Registry32') {
        $registry = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', $view)
        $remaining = $registry.OpenSubKey($key.Substring('HKCU:\'.Length))
        $registry.Dispose()
        if ($remaining) {
            $remaining.Dispose()
            throw "Uninstall left an entry in $view."
        }
    }
    'PASS Repair reused the original directory, repeat setup stopped, and uninstall cleared the registration.'
} finally {
    foreach ($directory in $original, $other) {
        if (Test-Path -LiteralPath $directory) {
            Get-ChildItem -LiteralPath $directory -File -Filter 'unins*.exe' | ForEach-Object {
                Run-Setup $_.FullName $uninstallArguments
            }
        }
    }
}
