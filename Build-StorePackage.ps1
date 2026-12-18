# Supply the exact three Partner Center identity fields for a Store build.
[CmdletBinding(DefaultParameterSetName='Store')]
param(
    [Parameter(ParameterSetName='Test',Mandatory)][switch]$LayoutTest,
    [Parameter(ParameterSetName='Store',Mandatory)][ValidateNotNullOrEmpty()][string]$IdentityName,
    [Parameter(ParameterSetName='Store',Mandatory)][ValidateNotNullOrEmpty()][string]$Publisher,
    [Parameter(ParameterSetName='Store',Mandatory)][ValidateNotNullOrEmpty()][string]$PublisherDisplayName,
    [string]$DisplayName='Xtranslate',
    [string]$Version,
    [switch]$SkipCargoBuild
)
$ErrorActionPreference='Stop'
$kits=Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin'
$tool=Get-ChildItem -Path "$kits\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$tool) {throw 'Windows SDK MakeAppx.exe is required'}
Push-Location $PSScriptRoot
$stage=$null
try {
    if (!$Version) {
        $meta = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
        if ($LASTEXITCODE) {throw 'Cannot read package metadata'}
        $pkgVer = ($meta.packages | Where-Object { $_.name -eq 'xtranslate' }).version
        $Version = "$pkgVer.0"
    }
    if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') {throw 'MSIX needs a four-part version (e.g. 1.0.0.0)'}
    if (!$LayoutTest -and ([version]$Version).Major -eq 0) { throw 'Store versions must start at 1 or higher.' }
    if (!$LayoutTest -and ([version]$Version).Revision -ne 0) { throw 'The Store reserves the fourth version component. Use 0.' }
    if (!$SkipCargoBuild) {
        cargo build --locked --release
        if ($LASTEXITCODE) {throw 'Build failed'}
    }
    if (!(Test-Path -LiteralPath 'target\release\xtranslate.exe')) {throw 'target\release\xtranslate.exe not found'}
    $stage=Join-Path $PSScriptRoot ('target\msix-stage-'+[Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $stage | Out-Null
    Copy-Item -LiteralPath 'target\release\xtranslate.exe' -Destination $stage
    Copy-Item -LiteralPath 'Assets' -Destination $stage -Recurse
    [xml]$manifest=Get-Content -Raw -LiteralPath 'AppxManifest.xml'
    if($LayoutTest) {
        $IdentityName='Xtranslate.LayoutTest'
        $Publisher='CN=XtranslateLayoutTest'
        $PublisherDisplayName='Xtranslate layout test'
        $filename='Xtranslate-layout-test.msix'
    } else {
        if ($Publisher -match 'REPLACE_WITH' -or !$Publisher.StartsWith('CN=')) {throw 'Use your Partner Center publisher ID'}
        $filename="Xtranslate-$Version-x64.msix"
    }
    $manifest.Package.Identity.Name=$IdentityName
    $manifest.Package.Identity.Publisher=$Publisher
    $manifest.Package.Identity.Version=$Version
    $manifest.Package.Properties.PublisherDisplayName=$PublisherDisplayName
    $manifest.Package.Properties.DisplayName=$DisplayName
    $manifest.Package.Applications.Application.VisualElements.DisplayName=$DisplayName
    $manifest.Save((Join-Path $stage 'AppxManifest.xml'))
    $package=Join-Path $PSScriptRoot "target\$filename"
    & $tool.FullName pack /o /d $stage /p $package
    if ($LASTEXITCODE) {throw 'Package validation failed'}
    $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
    Write-Output "Unsigned app package created at $package"
    Write-Output "SHA256 $hash"
} finally {
    Pop-Location
    if ($stage -and (Test-Path -LiteralPath $stage)) {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    }
}