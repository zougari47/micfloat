# Takes pictures of the pill and of every page of the Settings window, so that a
# person can look at them. For the Windows machine of GitHub only: it changes
# the size of the screen and the colours of Windows, and starts the helper.
#
#   pictures.ps1 <program> <folder for the pictures>
param([string]$Program, [string]$Folder)
$ErrorActionPreference = "Stop"
$Program = (Resolve-Path $Program).Path
$Folder = (New-Item -ItemType Directory -Force $Folder).FullName

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Native {
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfo(int action, int number, IntPtr pointer, int how);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(
        IntPtr window, int message, IntPtr first, string second, int how, int milliseconds, out IntPtr answer);
}
"@

function Save-Screen([string]$Name) {
    # Else Windows gives this script a small picture of a screen at 150%.
    [void][Native]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
    $width = [Native]::GetSystemMetrics(0)
    $height = [Native]::GetSystemMetrics(1)
    $picture = [System.Drawing.Bitmap]::new($width, $height)
    $pen = [System.Drawing.Graphics]::FromImage($picture)
    $pen.CopyFromScreen(0, 0, 0, 0, $picture.Size)
    $picture.Save((Join-Path $Folder "$Name.png"))
    $pen.Dispose()
    $picture.Dispose()
}

function Set-Dark([bool]$Dark) {
    $key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
    if (-not (Test-Path $key)) { [void](New-Item -Force $key) }
    foreach ($name in "AppsUseLightTheme", "SystemUsesLightTheme") {
        [void](New-ItemProperty -Force $key $name -PropertyType DWord -Value ([int](-not $Dark)))
    }
    $answer = [IntPtr]::Zero
    [void][Native]::SendMessageTimeout([IntPtr]::new(0xffff), 0x1a, [IntPtr]::Zero,
        "ImmersiveColorSet", 2, 2000, [ref]$answer)
    Start-Sleep 2
}

function Start-Settings([string]$Page) {
    Start-Process $Program -ArgumentList "settings", "`"$Page`"" -PassThru
}

function Save-Pages([string]$Scale, [string[]]$Looks) {
    Set-Dark ($Looks[0] -eq "dark")
    $window = Start-Settings "General"
    Start-Sleep 6
    foreach ($look in $Looks) {
        # The window is open while the colours change.
        Set-Dark ($look -eq "dark")
        foreach ($page in "General", "Pill", "Models", "My words", "Online", "About") {
            $second = Start-Settings $page
            if (-not $second.WaitForExit(10000)) { throw "a second Settings window for $page" }
            Start-Sleep 2
            Save-Screen "settings-$Scale-$look-$($page -replace ' ', '-')"
        }
    }
    # Another window comes in front, and a new launch has to win again.
    $other = Start-Process notepad -PassThru
    Start-Sleep 3
    (Start-Settings "Pill").WaitForExit(10000) | Out-Null
    Start-Sleep 2
    $front = 0
    [void][Native]::GetWindowThreadProcessId([Native]::GetForegroundWindow(), [ref]$front)
    "At $Scale%: the window in front is of process $front, the Settings window of $($window.Id)"
    Save-Screen "front-$Scale"
    Stop-Process -Id $other.Id -ErrorAction SilentlyContinue
    if ($window.HasExited) { throw "the Settings window has ended" }
    Stop-Process -Id $window.Id
}

function Save-Pill([string]$Scale) {
    $env:MICFLOAT_PICTURES = (New-Item -ItemType Directory -Force (Join-Path $Folder "pill-$Scale")).FullName
    cargo test --locked pictures_of_the_pill -- --ignored
    if ($LASTEXITCODE) { throw "no pictures of the pill" }
}

try {
    Set-DisplayResolution -Width 1920 -Height 1080 -Force
    Start-Sleep 3
    Save-Pill 100
    Save-Pages 100 "light", "dark"
    # Two steps above what Windows recommends for this screen: 150%. No document
    # of Microsoft names this number, but the Settings of Windows use it.
    [void][Native]::SystemParametersInfo(0x9f, 2, [IntPtr]::Zero, 1)
    Start-Sleep 3
    Save-Pill 150
    Save-Pages 150 "dark", "light"
} finally {
    Start-Process $Program -ArgumentList "helper", "stop" -Wait
}
