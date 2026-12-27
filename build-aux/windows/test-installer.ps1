# Run on a clean Windows runner: verify assets and the per-user install lifecycle.
param(
    [Parameter(Mandatory)]
    [string]$UpdateHelper
)
$ErrorActionPreference = 'Stop'
$Installer = @(Get-ChildItem dist/*-setup.exe)
if ($Installer.Count -ne 1) { throw 'Expected exactly one installer' }
$HelperHash = (Get-FileHash -LiteralPath $UpdateHelper -Algorithm SHA256).Hash
$Portable = [IO.Compression.ZipFile]::OpenRead((Resolve-Path dist/Speech2Text-windows-x86_64.zip).Path)
try {
    if ($Portable.Entries.Name -contains 'speech2text-updater.exe') {
        throw 'Portable ZIP contains the installer-only updater'
    }
} finally {
    $Portable.Dispose()
}

$UninstallSubkey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{4AC91456-10AD-4FCE-94A7-7726C5881DD5}_is1'
$Destination = Join-Path $env:TEMP ('Speech2Text install test ' + [guid]::NewGuid().ToString('N'))
$App = Join-Path $Destination 'bin/speech2text.exe'
$InstalledHelper = Join-Path $Destination 'bin/speech2text-updater.exe'
$Uninstaller = Join-Path $Destination 'unins000.exe'
New-Item -ItemType Directory -Force dist/windows-installer-smoke | Out-Null
$LogDirectory = (Resolve-Path dist/windows-installer-smoke).Path

function Get-UninstallEntry {
    $Hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey('CurrentUser', 'Registry64')
    try {
        $Key = $Hive.OpenSubKey($UninstallSubkey)
        if ($null -ne $Key) {
            try {
                [pscustomobject]@{ InstallLocation = $Key.GetValue('InstallLocation') }
            } finally {
                $Key.Dispose()
            }
        }
    } finally {
        $Hive.Dispose()
    }
}

function Assert-Installation([string]$Phase) {
    $Location = (Get-UninstallEntry).InstallLocation
    $ExpectedLocation = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($Destination))
    if ($Location -isnot [string] -or [string]::IsNullOrWhiteSpace($Location) -or
        [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($Location)) -ne $ExpectedLocation) {
        throw "Unexpected HKCU Registry64 InstallLocation after ${Phase}: '$Location' (expected '$Destination')"
    }
    if (-not (Test-Path -LiteralPath $App -PathType Leaf)) { throw "App missing after $Phase" }
    if (-not (Test-Path -LiteralPath $Uninstaller -PathType Leaf)) { throw "Uninstaller missing after $Phase" }
    if ((Get-FileHash -LiteralPath $InstalledHelper -Algorithm SHA256).Hash -ne $HelperHash) {
        throw "Installed updater does not match the Cargo binary after $Phase"
    }
}

function Invoke-Setup([string]$Phase, [switch]$Fresh) {
    $Log = Join-Path $LogDirectory "$Phase.log"
    $Arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/LOG=`"$Log`"")
    if ($Fresh) { $Arguments += "/DIR=`"$Destination`"" }
    $Process = Start-Process -FilePath $Installer[0].FullName -Wait -PassThru -ArgumentList $Arguments
    if ($Process.ExitCode -ne 0) { throw "Installer failed during ${Phase}: $($Process.ExitCode)" }
    Assert-Installation $Phase
}

function Invoke-Updater([string]$Obsolete) {
    $Stage = Join-Path $env:TEMP ('Speech2Text update test ' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $Stage | Out-Null
    $Caller = $Updater = $null
    try {
        $StagedHelper = Join-Path $Stage 'speech2text-updater.exe'
        $StagedSetup = Join-Path $Stage 'speech2text-setup.exe'
        Copy-Item -LiteralPath $UpdateHelper -Destination $StagedHelper
        Copy-Item -LiteralPath $Installer[0].FullName -Destination $StagedSetup
        $Caller = Start-Process -FilePath (Join-Path $PSHOME 'pwsh.exe') -ArgumentList '-NoProfile', '-Command', 'Start-Sleep -Seconds 120' -PassThru
        $Updater = Start-Process -FilePath $StagedHelper -ArgumentList ([string]$Caller.Id) -PassThru
        Start-Sleep -Seconds 2
        if ($Caller.HasExited -or $Updater.HasExited -or -not (Test-Path -LiteralPath $Obsolete)) {
            throw 'The updater did not wait for the caller to exit'
        }
        $Caller.Kill()
        $Caller.WaitForExit()
        if (-not $Updater.WaitForExit(120000)) { throw 'The staged updater did not finish in time' }
        if ($Updater.ExitCode -ne 0) { throw "The staged updater failed: $($Updater.ExitCode)" }
        if (Test-Path -LiteralPath $StagedSetup) { throw 'The updater did not clean up the staged setup' }
        Assert-Installation 'helper upgrade'
    } finally {
        foreach ($Process in @($Caller, $Updater)) {
            if ($null -ne $Process -and -not $Process.HasExited) { $Process.Kill(); $Process.WaitForExit() }
        }
        Remove-Item -LiteralPath $Stage -Recurse -Force
    }
}

if ($null -ne (Get-UninstallEntry)) { throw 'Run this test without an existing per-user Speech2Text installation' }
try {
    Invoke-Setup 'install' -Fresh
    & "$PSScriptRoot/smoke-test.ps1" -BundleDirectory $Destination -LogDirectory (Join-Path $LogDirectory 'fresh-startup')

    $Keep = Join-Path $Destination 'keep-test.txt'
    $Obsolete = Join-Path $Destination 'bin/obsolete-runtime-test.txt'
    Set-Content -LiteralPath $Keep -Value 'not part of the installed runtime'
    foreach ($Attempt in 1..2) {
        # Distinguish an actual replacement from the original helper simply surviving.
        Set-Content -LiteralPath $InstalledHelper -Value 'old updater fixture'
        Set-Content -LiteralPath $Obsolete -Value 'old runtime fixture'
        # No /DIR on upgrade: Inno must reuse the registered custom path.
        if ($Attempt -eq 1) { Invoke-Setup 'upgrade-direct' }
        else { Invoke-Updater $Obsolete }
        if (Test-Path -LiteralPath $Obsolete) { throw 'Upgrade left an obsolete runtime file behind' }
        if (-not (Test-Path -LiteralPath $Keep)) { throw 'Upgrade deleted a file outside the runtime directories' }
    }
    & "$PSScriptRoot/smoke-test.ps1" -BundleDirectory $Destination -LogDirectory (Join-Path $LogDirectory 'upgraded-startup')
} finally {
    if (Test-Path -LiteralPath $Uninstaller) {
        $Log = Join-Path $LogDirectory 'uninstall.log'
        $Process = Start-Process -FilePath $Uninstaller -Wait -PassThru -ArgumentList @(
            '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$Log`""
        )
        if ($Process.ExitCode -ne 0) { throw "Uninstaller failed: $($Process.ExitCode)" }
        if ((Test-Path -LiteralPath $App) -or (Test-Path -LiteralPath $InstalledHelper)) {
            throw 'Uninstall left the app executable or updater behind'
        }
        if ($null -ne (Get-UninstallEntry)) { throw 'Uninstall left the HKCU uninstall entry behind' }
    }
    if (Test-Path -LiteralPath $Destination) { Remove-Item -LiteralPath $Destination -Recurse -Force }
}
