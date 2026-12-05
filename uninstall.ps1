# Removes Islet installed by install.ps1. Your settings and notes in %APPDATA%\Islet are kept
# unless you pass -RemoveData. -StopOnly just closes a running Islet (install.ps1 uses it).
param([switch]$RemoveData, [switch]$StopOnly)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class IsletWin {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
}
"@

# Ask Islet to close so it saves and gives the taskbar back; force it only if it doesn't.
if (Get-Process islet -ErrorAction SilentlyContinue) {
    $w = [IsletWin]::FindWindow($null, 'Islet')
    if ($w -ne [IntPtr]::Zero) { [IsletWin]::PostMessage($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null } # WM_CLOSE
    for ($i = 0; $i -lt 50 -and (Get-Process islet -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 100 }
    if (Get-Process islet -ErrorAction SilentlyContinue) {
        Get-Process islet | Stop-Process -Force
        Start-Sleep -Milliseconds 300
        # A forced stop skips Islet's clean-up, so make sure the taskbar is visible again.
        foreach ($c in 'Shell_TrayWnd', 'Shell_SecondaryTrayWnd') {
            $t = [IsletWin]::FindWindow($c, $null)
            if ($t -ne [IntPtr]::Zero) { [IsletWin]::ShowWindow($t, 5) | Out-Null } # SW_SHOW
        }
    }
}
if ($StopOnly) { return }

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Islet'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Islet.lnk'
Remove-Item $lnk -Force -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Islet -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Islet' -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveData) { Remove-Item (Join-Path $env:APPDATA 'Islet') -Recurse -Force -ErrorAction SilentlyContinue }
# This script may be running from the install folder, so delete that folder after it exits.
if (Test-Path $dir) {
    Start-Process cmd.exe -WindowStyle Hidden -ArgumentList "/c timeout /t 2 /nobreak >nul & rmdir /s /q `"$dir`""
}
Write-Host 'Islet removed.' $(if (-not $RemoveData) { "Settings kept in $env:APPDATA\Islet." })
