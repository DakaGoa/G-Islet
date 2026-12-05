# Installs G-Islet for the current user only (no admin rights needed):
#   %LOCALAPPDATA%\Programs\G-Islet\g-islet.exe, a Start menu shortcut, and an entry in
#   Settings > Apps so it can be uninstalled there. Run it again to update.
param([string]$Exe)
$ErrorActionPreference = 'Stop'

if (-not $Exe) {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $env:LOCALAPPDATA 'g-islet-target' }
    $Exe = @((Join-Path $PSScriptRoot 'g-islet.exe'), (Join-Path $target 'release\g-islet.exe'),
             (Join-Path $PSScriptRoot 'target\release\g-islet.exe')) | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $Exe -or -not (Test-Path $Exe)) { throw 'g-islet.exe not found. Build it with "cargo build --release" or pass -Exe <path>.' }

& (Join-Path $PSScriptRoot 'uninstall.ps1') -StopOnly   # a running copy would lock the file

$dir = Join-Path $env:LOCALAPPDATA 'Programs\G-Islet'
New-Item -ItemType Directory -Force $dir | Out-Null
$app = Join-Path $dir 'g-islet.exe'
Copy-Item $Exe $app -Force
Copy-Item (Join-Path $PSScriptRoot 'uninstall.ps1') $dir -Force

$sh = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'G-Islet.lnk'))
$sh.TargetPath = $app
$sh.WorkingDirectory = $dir
$sh.Description = 'G-Islet - a free, open-source island, dock and widgets for Windows'
$sh.Save()

$ver = (Select-String -Path (Join-Path $PSScriptRoot 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' -ErrorAction SilentlyContinue |
        Select-Object -First 1).Matches.Groups[1].Value
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\G-Islet'
New-Item $key -Force | Out-Null
$props = @{
    DisplayName     = 'G-Islet'
    DisplayIcon     = $app
    DisplayVersion  = $(if ($ver) { $ver } else { '0.1.0' })
    Publisher       = 'G-Islet contributors'
    InstallLocation = $dir
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$dir\uninstall.ps1`""
    NoModify        = 1
    NoRepair        = 1
}
foreach ($p in $props.GetEnumerator()) {
    $type = if ($p.Value -is [int]) { 'DWord' } else { 'String' }
    New-ItemProperty $key -Name $p.Key -Value $p.Value -PropertyType $type -Force | Out-Null
}

# If "Start with Windows" was on for an older copy, point it at the installed one.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (Get-ItemProperty $run -Name G-Islet -ErrorAction SilentlyContinue) { Set-ItemProperty $run -Name G-Islet -Value "`"$app`"" }

Start-Process $app
Write-Host "G-Islet installed to $dir and started."
