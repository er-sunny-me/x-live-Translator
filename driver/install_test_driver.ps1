<#
.SYNOPSIS
    Verify an Xtranslate driver returned by Microsoft, then install it on request.
    This legacy filename is kept for existing automation. Test certificates are never imported.
#>
[CmdletBinding()]
param(
    [string] $DriverDir = $PSScriptRoot,
    [switch] $VerifyOnly,
    [string] $SignTool = "$([Environment]::GetFolderPath('ProgramFilesX86'))\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe"
)
$ErrorActionPreference = "Stop"
$InfFile = Get-Item -LiteralPath (Join-Path $DriverDir "XLiveTranslatorVAD.inf")
$SysFile = Get-Item -LiteralPath (Join-Path $DriverDir "XLiveTranslatorVAD.sys")
$CatFile = Get-Item -LiteralPath (Join-Path $DriverDir "XLiveTranslatorVAD.cat")
if (!(Test-Path -LiteralPath $SignTool -PathType Leaf)) {throw 'Windows SDK SignTool is required. Set -SignTool to its path.'}
& $SignTool verify /kp /c $CatFile.FullName $SysFile.FullName $InfFile.FullName
if ($LASTEXITCODE -ne 0) {
    throw 'Kernel signature check failed. Use the Microsoft-signed package. No certificate, driver or Windows setting was changed.'
}
if ($VerifyOnly) {return}
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run the verified installer in an elevated PowerShell session."
}

$HardwareId = "ROOT\XLiveTranslatorVAD"
$ClassGuid  = [Guid]"{4d36e96c-e325-11ce-bfc1-08002be10318}" # MEDIA

Write-Host "2. Ensuring root-enumerated device node ($HardwareId) exists..." -ForegroundColor Cyan
$existing = Get-PnpDevice -ErrorAction SilentlyContinue | Where-Object { $_.HardwareID -contains $HardwareId }
if (-not $existing) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class RootDeviceCreator {
    private const int DIGCF_ALLCLASSES = 0x00000004;
    private const int DIF_REGISTERDEVICE = 0x00000019;
    private const int DICD_GENERATE_ID = 0x00000001;
    private const int SPDRP_HARDWAREID = 0x00000001;

    [StructLayout(LayoutKind.Sequential)]
    public struct SP_DEVINFO_DATA {
        public int cbSize;
        public Guid ClassGuid;
        public uint DevInst;
        public IntPtr Reserved;
    }

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr SetupDiCreateDeviceInfoList(ref Guid ClassGuid, IntPtr hwndParent);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool SetupDiCreateDeviceInfo(
        IntPtr DeviceInfoSet, string DeviceName, ref Guid ClassGuid,
        string DeviceDescription, IntPtr hwndParent, int CreationFlags,
        ref SP_DEVINFO_DATA DeviceInfoData);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool SetupDiSetDeviceRegistryProperty(
        IntPtr DeviceInfoSet, ref SP_DEVINFO_DATA DeviceInfoData,
        int Property, byte[] PropertyBuffer, int PropertyBufferSize);

    [DllImport("setupapi.dll", SetLastError = true)]
    private static extern bool SetupDiCallClassInstaller(
        int InstallFunction, IntPtr DeviceInfoSet, ref SP_DEVINFO_DATA DeviceInfoData);

    [DllImport("setupapi.dll", SetLastError = true)]
    private static extern bool SetupDiDestroyDeviceInfoList(IntPtr DeviceInfoSet);

    public static void CreateRootDevice(Guid classGuid, string hardwareId) {
        IntPtr devInfoSet = SetupDiCreateDeviceInfoList(ref classGuid, IntPtr.Zero);
        if (devInfoSet == new IntPtr(-1))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());

        try {
            var devInfoData = new SP_DEVINFO_DATA();
            devInfoData.cbSize = Marshal.SizeOf(typeof(SP_DEVINFO_DATA));

            if (!SetupDiCreateDeviceInfo(devInfoSet, "MEDIA", ref classGuid, null, IntPtr.Zero, DICD_GENERATE_ID, ref devInfoData))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());

            byte[] hwIdBytes = System.Text.Encoding.Unicode.GetBytes(hardwareId + "\0\0");
            if (!SetupDiSetDeviceRegistryProperty(devInfoSet, ref devInfoData, SPDRP_HARDWAREID, hwIdBytes, hwIdBytes.Length))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());

            if (!SetupDiCallClassInstaller(DIF_REGISTERDEVICE, devInfoSet, ref devInfoData))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        }
        finally {
            SetupDiDestroyDeviceInfoList(devInfoSet);
        }
    }
}
"@
    [RootDeviceCreator]::CreateRootDevice($ClassGuid, $HardwareId)
    Write-Host "   Created root device node: $HardwareId" -ForegroundColor Green
} else {
    Write-Host "   Root device node already exists: $HardwareId" -ForegroundColor Yellow
}

Write-Host "3. Installing driver package via pnputil: $($InfFile.FullName)" -ForegroundColor Cyan
& "$env:SystemRoot\System32\pnputil.exe" /add-driver "$($InfFile.FullName)" /install
if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne 3010) {
    Write-Error "pnputil failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

if ($LASTEXITCODE -eq 3010) {Write-Warning 'Windows requires a restart to finish installation.'; return}
& "$env:SystemRoot\System32\pnputil.exe" /scan-devices | Out-Null
$device = Get-PnpDevice -PresentOnly -Class MEDIA | Where-Object { $_.HardwareID -contains $HardwareId }
if (!$device -or $device.Status -ne "OK") {throw "Device is not running. Check Device Manager. Problem $($device.Problem)"}
Write-Host "Driver started. Use Refresh audio in Xtranslate to confirm both Windows endpoints."
