# Makes the Microsoft Store package from an already built buzzexplorer.exe.
#
#   .\packaging\store\build.ps1 -Exe path\buzzexplorer.exe
#
# The identity is the one Partner Center gives, under Product management > Product identity. The
# package is not signed: the Store signs it when it publishes it.
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Name = 'ChristianBuzzetti.BuzzExplorer',
    [string]$Publisher = 'CN=C05D5263-64BD-4C16-8076-636025C1D4E3',
    [string]$PublisherDisplay = 'ChristianBuzzetti',
    [string]$Display = 'BuzzExplorer',
    [string]$Out
)
$ErrorActionPreference = 'Stop'
# Not as the parameter's default: there Windows PowerShell doesn't know the script's folder yet.
if (-not $Out) { $Out = "$PSScriptRoot\..\..\target\store" }

$kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
$sdk = Get-ChildItem $kits -Directory | Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } |
    Sort-Object { [version]$_.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'The Windows SDK (makeappx.exe) is not installed.' }
$bin = "$($sdk.FullName)\x64"

# The version is Arke's own; the Store wants four numbers with a zero at the end.
$cargo = Get-Content "$PSScriptRoot\..\..\Cargo.toml" -Raw
$version = [regex]::Match($cargo, '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value + '.0'

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$stage = Join-Path $Out 'stage'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item $Exe "$stage\buzzexplorer.exe"
Copy-Item "$PSScriptRoot\Assets" "$stage\Assets" -Recurse
foreach ($file in 'LICENSE', 'NOTICE') { Copy-Item "$PSScriptRoot\..\..\$file" $stage }

$xml = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml")
$values = @{ NAME = $Name; PUBLISHER = $Publisher; VERSION = $version
             DISPLAY = $Display; PUBLISHER_DISPLAY = $PublisherDisplay }
foreach ($key in $values.Keys) {
    $xml = $xml.Replace("@$key@", [Security.SecurityElement]::Escape($values[$key]))
}
[IO.File]::WriteAllText("$stage\AppxManifest.xml", $xml)

function Invoke-Tool($tool, $arguments) {
    & "$bin\$tool" @arguments | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "$tool failed ($LASTEXITCODE)" }
}
Invoke-Tool 'makepri.exe' @('createconfig', '/cf', "$Out\priconfig.xml", '/dq', 'es', '/pv', '10.0.0', '/o')
Invoke-Tool 'makepri.exe' @('new', '/pr', $stage, '/cf', "$Out\priconfig.xml", '/mn', "$stage\AppxManifest.xml", '/of', "$stage\resources.pri", '/o')
$package = "$Out\BuzzExplorer_${version}_x64.msix"
Invoke-Tool 'makeappx.exe' @('pack', '/d', $stage, '/p', $package, '/o')
Write-Host "Ready: $package"
