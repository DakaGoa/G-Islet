# Removes G-Islet installed by install.ps1. Your settings and notes in %APPDATA%\G-Islet are kept
# unless you pass -RemoveData. -StopOnly just closes a running G-Islet (install.ps1 uses it).
param([switch]$RemoveData, [switch]$StopOnly)
$ErrorActionPreference = 'Stop'

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class GIsletWin {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
}
"@

# Ask G-Islet to close so it saves and gives the taskbar back; force it only if it doesn't.
if (Get-Process g-islet -ErrorAction SilentlyContinue) {
    $w = [GIsletWin]::FindWindow($null, 'G-Islet')
    if ($w -ne [IntPtr]::Zero) { [GIsletWin]::PostMessage($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null } # WM_CLOSE
    for ($i = 0; $i -lt 50 -and (Get-Process g-islet -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 100 }
    if (Get-Process g-islet -ErrorAction SilentlyContinue) {
        Get-Process g-islet | Stop-Process -Force
        Start-Sleep -Milliseconds 300
        # A forced stop skips G-Islet's clean-up, so make sure the taskbar is visible again.
        foreach ($c in 'Shell_TrayWnd', 'Shell_SecondaryTrayWnd') {
            $t = [GIsletWin]::FindWindow($c, $null)
            if ($t -ne [IntPtr]::Zero) { [GIsletWin]::ShowWindow($t, 5) | Out-Null } # SW_SHOW
        }
    }
}
if ($StopOnly) { return }

$dir = Join-Path $env:LOCALAPPDATA 'Programs\G-Islet'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'G-Islet.lnk'
Remove-Item $lnk -Force -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name G-Islet -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\G-Islet' -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveData) { Remove-Item (Join-Path $env:APPDATA 'G-Islet') -Recurse -Force -ErrorAction SilentlyContinue }
# This script may be running from the install folder, so delete that folder after it exits.
if (Test-Path $dir) {
    Start-Process cmd.exe -WindowStyle Hidden -ArgumentList "/c timeout /t 2 /nobreak >nul & rmdir /s /q `"$dir`""
}
Write-Host 'G-Islet removed.' $(if (-not $RemoveData) { "Settings kept in $env:APPDATA\G-Islet." })
