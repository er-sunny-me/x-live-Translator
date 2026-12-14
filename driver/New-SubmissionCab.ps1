# Stage the project driver for signing. Does not change machine trust or install the driver.
[CmdletBinding()]
param(
    [string] $Pdb = "$PSScriptRoot\..\driver-src\audio\sysvad\TabletAudioSample\x64\Release\XLiveTranslatorVAD.pdb",
    [string] $Destination = "$PSScriptRoot\..\target\driver-submission",
    [string] $Kits = 'C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64'
)
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $Pdb -PathType Leaf)) { throw 'Matching release PDB required' }
New-Item -ItemType Directory -Force -Path $Destination | Out-Null
$Destination = (Resolve-Path -LiteralPath $Destination).Path
$stage = Join-Path $Destination ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item -LiteralPath "$PSScriptRoot\XLiveTranslatorVAD.sys","$PSScriptRoot\XLiveTranslatorVAD.inf","$PSScriptRoot\XLiveTranslatorVAD.cat" -Destination $stage
Copy-Item -LiteralPath $Pdb -Destination "$stage\XLiveTranslatorVAD.pdb"
Push-Location -LiteralPath $stage
try {
    & "$Kits\signtool.exe" verify /pa /c XLiveTranslatorVAD.cat XLiveTranslatorVAD.inf XLiveTranslatorVAD.sys
    if ($LASTEXITCODE) { throw 'Catalog verification failed' }
    @('.OPTION EXPLICIT','.Set CabinetNameTemplate=XLiveVAD-x64.cab','.Set DiskDirectory1=.',
      '.Set Cabinet=ON','.Set Compress=ON','.Set CompressionType=MSZIP','.Set MaxDiskSize=0',
      '.Set DestinationDir=XLiveVAD','XLiveTranslatorVAD.inf','XLiveTranslatorVAD.sys',
      'XLiveTranslatorVAD.pdb','XLiveTranslatorVAD.cat') | Set-Content -LiteralPath 'XLiveVAD.ddf' -Encoding Ascii
    & "$env:windir\System32\makecab.exe" /F XLiveVAD.ddf
    if ($LASTEXITCODE) { throw 'CAB creation failed' }
    New-Item -ItemType Directory -Path verified | Out-Null
    & "$env:windir\System32\expand.exe" XLiveVAD-x64.cab '-F:*' verified
    if ($LASTEXITCODE) { throw 'CAB extraction failed' }
    foreach ($ext in 'inf','sys','pdb','cat') {
        $file = "XLiveTranslatorVAD.$ext"
        if ((Get-FileHash -LiteralPath $file).Hash -ne (Get-FileHash -LiteralPath "verified\XLiveVAD\$file").Hash) {throw "CAB mismatch $file"}
    }
    Copy-Item -LiteralPath XLiveVAD-x64.cab -Destination $Destination
    Write-Output "Unsigned CAB prepared in $Destination. Hardware dashboard signing is still required."
} finally { Pop-Location }