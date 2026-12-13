<#
.SYNOPSIS
    Installs the test-signed x-live-Translator Virtual Microphone (SysVAD) driver.
    Must be executed in an elevated (Run as Administrator) PowerShell session.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

# Verify Administrator elevation
$currentPrincipal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $currentPrincipal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Error "Please run this script in an Administrator PowerShell prompt."
    exit 1
}

$DriverDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$CertPath  = Join-Path $DriverDir "XLiveTranslatorTestCert.cer"
$InfFile   = Get-ChildItem -Path $DriverDir -Filter "*.inf" | Select-Object -First 1

if (-not (Test-Path $CertPath)) {
    Write-Error "Certificate not found: $CertPath"
    exit 1
}
if (-not $InfFile) {
    Write-Error "Driver .inf file not found in: $DriverDir"
    exit 1
}

Write-Host "1. Importing test-signing certificate into LocalMachine\Root and LocalMachine\TrustedPublisher..." -ForegroundColor Cyan
Import-Certificate -FilePath $CertPath -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null
Import-Certificate -FilePath $CertPath -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" | Out-Null

# Check test-signing boot status (informational only; never alters bcdedit silently)
$bcdOut = (bcdedit /enum "{current}" 2>$null) -join "`n"
if ($bcdOut -notmatch "testsigning\s+Yes") {
    Write-Warning "Windows Test Signing mode appears OFF. If driver loading is blocked, run: bcdedit /set testsigning on (then reboot)."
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
pnputil /add-driver "$($InfFile.FullName)" /install
if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne 3010) {
    Write-Error "pnputil failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

Write-Host "4. Scanning for hardware changes..." -ForegroundColor Cyan
pnputil /scan-devices | Out-Null

Write-Host "`nDone! 'x-live-Translator Virtual Microphone' should now appear in Windows Sound settings and Xtranslate." -ForegroundColor Green
