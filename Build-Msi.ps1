[CmdletBinding()]
param(
    [string]$WixBin = (Join-Path $PSScriptRoot 'target\wix-3.14.1'),
    [string]$BinDir,
    [switch]$SkipCargoBuild,
    [switch]$SkipValidation
)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    if (!(Test-Path -LiteralPath (Join-Path $WixBin 'candle.exe'))) {
        if ($env:WIX -and (Test-Path -LiteralPath (Join-Path $env:WIX 'bin\candle.exe'))) {
            $WixBin = Join-Path $env:WIX 'bin'
        } else {
            $cmd = Get-Command candle.exe -ErrorAction SilentlyContinue
            if ($cmd) { $WixBin = Split-Path -Parent $cmd.Source }
        }
    }
    $candle = Join-Path $WixBin 'candle.exe'
    $light = Join-Path $WixBin 'light.exe'
    $smoke = Join-Path $WixBin 'smoke.exe'
    if (!(Test-Path -LiteralPath $candle) -or !(Test-Path -LiteralPath $light)) {
        throw 'Use -WixBin to supply the directory containing the WiX 3 build tools.'
    }
    $meta = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE) {throw 'Cannot read package metadata.'}
    $version = ($meta.packages | Where-Object { $_.name -eq 'xtranslate' }).version
    if ($version -notmatch '^\d+\.\d+\.\d+$') {throw 'MSI needs a numeric three-part package version.'}
    if (!$SkipCargoBuild) {
        if (!(rustc -vV | Select-String -SimpleMatch 'host: x86_64-pc-windows-msvc')) {throw 'Use an x64 Windows MSVC Rust toolchain.'}
        cargo build --locked --release --bin xtranslate
        if ($LASTEXITCODE) {throw 'Release build failed.'}
    }
    $bin = if ($BinDir) { (Resolve-Path -LiteralPath $BinDir).Path } else { Join-Path $meta.target_directory 'release' }
    if (!(Test-Path -LiteralPath (Join-Path $bin 'xtranslate.exe'))) {
        throw "xtranslate.exe not found in $bin"
    }
    $stage = New-Item -ItemType Directory -Force -Path 'target\msi'
    $obj = Join-Path $stage.FullName 'main.wixobj'
    $msi = Join-Path $stage.FullName "Xtranslate-$version-x64.msi"
    & $candle -nologo -arch x64 "-dVersion=$version" "-dCargoTargetBinDir=$bin" -out $obj 'wix\main.wxs'
    if ($LASTEXITCODE) {throw 'WiX compile failed.'}
    & $light -nologo -ext (Join-Path $WixBin 'WixUIExtension.dll') -out $msi $obj
    if ($LASTEXITCODE) {throw 'WiX link or validation failed.'}
    if (!$SkipValidation -and (Test-Path -LiteralPath $smoke)) {
        & $smoke -nologo $msi
        if ($LASTEXITCODE) {throw 'WiX ICE smoke validation failed.'}
    }
    $hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash
    Set-Content -LiteralPath "$msi.sha256" -Value "$hash  $(Split-Path -Leaf $msi)" -Encoding ASCII
    Write-Output "Unsigned MSI created at $msi"
    Write-Output "SHA256 $hash"
} finally { Pop-Location }
