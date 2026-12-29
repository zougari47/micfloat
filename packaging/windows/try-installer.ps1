# Tries install.ps1 and uninstall.ps1 on the zip of a release, in Windows
# PowerShell 5.1 and in PowerShell 7. A web server on this PC stands in for the
# release page. Only build-windows.yml runs it: it changes the PATH, the Start
# menu and the MicFloat of the user, so it wants a PC that is thrown away.
#
#   packaging\windows\try-installer.ps1 <zip>

param([Parameter(Mandatory)][string]$Zip)

Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This is only for a machine of GitHub.' }

$Target = 'x86_64-windows'
$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$Zip = (Resolve-Path $Zip).Path
if ((Split-Path -Leaf $Zip) -notmatch "^micfloat-(.+)-$Target\.zip$") { throw "What is $Zip?" }
$Version = $Matches[1]
$Try = Join-Path $env:RUNNER_TEMP 'try-installer'
$Pages = Join-Path $Try 'pages'
$Port = 8765
$Site = "http://127.0.0.1:$Port"

$Folder = "$env:LOCALAPPDATA\Programs\MicFloat"
$Exe = "$Folder\micfloat.exe"
$Data = "$env:LOCALAPPDATA\micfloat"
$Settings = "$env:APPDATA\micfloat"
$Link = Join-Path ([Environment]::GetFolderPath('Programs')) 'MicFloat.lnk'
$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# One part is not expanded, and has to stay so.
$OldPath = '%USERPROFILE%\my tools;C:\Some Place'

function Assert($What, $Is) {
    if (-not $Is) { throw "Not so: $What" }
    Write-Host "  ok: $What"
}
function Get-Hash($File) { (Get-FileHash -LiteralPath $File).Hash }
function Get-UserPath {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    "$($key.GetValueKind('Path')) $($key.GetValue('Path', '', 'DoNotExpandEnvironmentNames'))"
    $key.Dispose()
}
function Get-Status { (Start-Process $Exe 'helper status' -Wait -PassThru -WindowStyle Hidden).ExitCode }
# The numbers of the programs that run from the installed file.
function Get-Running { @(Get-Process micfloat -ErrorAction Ignore | Where-Object Path -EQ $Exe | ForEach-Object Id) }

# Makes a release with this program in it, on the page of this name.
function New-Release($Name, $Number, $Program) {
    $folder = "$Try\made\$Name\micfloat-$Number-$Target"
    New-Item -ItemType Directory $folder, "$Pages\$Name\latest\download" -Force | Out-Null
    Copy-Item $Program "$folder\micfloat.exe"
    $file = "$Pages\$Name\latest\download\micfloat-$Number-$Target.zip"
    Compress-Archive $folder $file
    $file
}
function Set-Checksums($File, $Hash) {
    @("$('0' * 64)  micfloat-$Version-x86_64-linux.tar.gz", "$Hash  $(Split-Path -Leaf $File)") |
        Set-Content "$(Split-Path -Parent $File)\SHA256SUMS"
}

# Runs a script file in the given PowerShell. Gives the output and the exit code.
function Invoke-File($Shell, $File, $Words) {
    $output = & $Shell -NoProfile -File $File @Words 2>&1 | Out-String
    $code = $LASTEXITCODE
    Write-Host $output
    @{ Output = $output; Code = $code }
}

# Runs the one line in the given PowerShell, and then looks at what it did to
# the terminal.
function Invoke-Line($Shell, $Script, $Page, $Variables = @{}) {
    $driver = "$Try\driver.ps1"
    @"
function Get-State { "`$ErrorActionPreference `$ProgressPreference `$([Net.ServicePointManager]::SecurityProtocol)" }
`$before = Get-State
try { irm $Site/$Script | iex } catch { "CAUGHT: `$(`$_.Exception.Message)" }
if ((Get-State) -ne `$before) { 'CHANGED SETTINGS' }
if (Get-Command Say -ErrorAction Ignore) { 'LEFT NAMES BEHIND' }
if (Test-Path env:MICFLOAT_ON_ITS_OWN) { 'LEFT A VARIABLE BEHIND' }
'THE TERMINAL STAYS'
"@ | Set-Content $driver
    if ($Page) { $Variables.MICFLOAT_BASE_URL = "$Site/$Page" }
    foreach ($name in $Variables.Keys) { [Environment]::SetEnvironmentVariable($name, $Variables[$name]) }
    try { $answer = Invoke-File $Shell $driver @() } finally {
        foreach ($name in $Variables.Keys) { Remove-Item "env:$name" -ErrorAction Ignore }
    }
    Assert 'the terminal stays as it was' ($answer.Output.TrimEnd().EndsWith('THE TERMINAL STAYS') -and
        $answer.Output -cnotmatch 'CHANGED SETTINGS|LEFT (NAMES|A VARIABLE) BEHIND')
    $answer.Output
}

# A program that was refused leaves everything as it was, also the helper.
function Assert-Untouched($Hash, $Running) {
    Assert 'the old program is in its place' ((Get-Hash $Exe) -eq $Hash)
    Assert 'nothing else is in the folder' (@(Get-ChildItem $Folder).Count -eq 1)
    Assert 'the helper runs' ((Get-Status) -eq 0)
    if ($Running) { Assert 'the helper was not disturbed' ("$(Get-Running)" -eq "$Running") }
}

function Test-Everything($Shell) {
    Write-Host "::group::$Shell, $(& $Shell -NoProfile -Command '$PSVersionTable.PSVersion.ToString()'): the unpacked zip"
    Assert 'MicFloat is not here yet' (-not (Test-Path $Folder) -and -not (Test-Path $Data))
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
    $key.SetValue('Path', $OldPath, 'ExpandString')
    $key.Dispose()
    $unpacked = "$Try\unpacked\micfloat-$Version-$Target"
    $env:MICFLOAT_FORCE = $null
    $answer = Invoke-File $Shell "$unpacked\install.ps1" @()
    Assert 'an administrator is refused' ($answer.Code -eq 1 -and $answer.Output -match 'as administrator' -and
        -not (Test-Path $Folder))
    # The user of this machine is always one.
    $env:MICFLOAT_FORCE = '1'
    $answer = Invoke-File $Shell "$unpacked\install.ps1" @()
    Assert 'it says that it is done' ($answer.Code -eq 0 -and $answer.Output -match "MicFloat $([regex]::Escape($Version)) is installed")
    Assert 'there was no warning' ($answer.Output -notmatch 'WARNING')
    Assert 'the program is there' ((Get-Hash $Exe) -eq (Get-Hash "$unpacked\micfloat.exe"))
    Assert 'the folder is in the PATH' ((Get-UserPath) -ceq "ExpandString $OldPath;$Folder")
    $entry = (New-Object -ComObject WScript.Shell).CreateShortcut($Link)
    Assert 'the Start menu opens the Settings' ($entry.TargetPath -eq $Exe -and $entry.Arguments -eq 'settings')
    Assert 'the entry has the icon' ($entry.IconLocation -eq "$Exe,0")
    $answer = Invoke-File $Shell "$unpacked\install.ps1" @()
    Assert 'a second time changes nothing' ($answer.Code -eq 0 -and $answer.Output -match 'Already up to date')
    Assert 'the folder is in the PATH once' ((Get-UserPath) -ceq "ExpandString $OldPath;$Folder")
    Write-Host '::endgroup::'

    Write-Host "::group::${Shell}: the Start menu, the helper and the log"
    # The Start menu has no terminal, but this script has one.
    $env:MICFLOAT_ON_ITS_OWN = '1'
    Invoke-Item $Link
    $env:MICFLOAT_ON_ITS_OWN = $null
    for ($n = 0; $n -lt 100 -and @(Get-Running).Count -lt 2; $n++) { Start-Sleep -Milliseconds 200 }
    Assert 'the Settings opened and started the helper' (@(Get-Running).Count -eq 2 -and (Get-Status) -eq 0)
    $log = Get-Content "$Data\micfloat.log" -Raw
    Write-Host $log
    Assert 'both write to the log' ($log -match ', settings' -and $log -match ', helper')
    Assert 'the helper starts at login' ((Get-ItemProperty $RunKey).MicFloat -eq "`"$Exe`" helper")
    New-Item -ItemType Directory $Settings, "$Data\models" -Force | Out-Null
    Set-Content "$Settings\kept.txt" 'a setting'
    Set-Content "$Data\models\kept.txt" 'a model'
    Write-Host '::endgroup::'

    Write-Host "::group::${Shell}: updates with the one line while the helper and a window run"
    $before = Get-Running
    $answer = Invoke-Line $Shell 'install.txt' 'next'
    Assert 'it says what it did' ($answer -match 'SHA-256 checked' -and $answer -match 'Started the shortcut helper again' -and
        $answer -match 'MicFloat 99\.0\.0 is installed')
    $hash = Get-Hash $Next
    Assert 'the new program is there' ((Get-Hash $Exe) -eq $hash)
    Assert 'the new helper runs' ((Get-Status) -eq 0 -and @(Get-Running | Where-Object { $_ -notin $before }).Count -ge 1)
    Assert 'the open window keeps its old program' (Test-Path "$Folder\micfloat.old.exe")
    $answer = Invoke-File $Shell "$Root\uninstall.ps1" @()
    Assert 'the uninstaller asks to close the window' ($answer.Code -eq 1 -and $answer.Output -match 'close it' -and (Test-Path $Exe))
    Get-Process micfloat | Stop-Process -Force
    Start-Sleep 1
    $env:MICFLOAT_ON_ITS_OWN = '1'
    Start-Process $Exe 'helper'
    $env:MICFLOAT_ON_ITS_OWN = $null
    for ($n = 0; $n -lt 50 -and (Get-Status) -ne 0; $n++) { Start-Sleep -Milliseconds 200 }
    $answer = Invoke-Line $Shell 'install.txt' '' @{
        MICFLOAT_BASE_URL = "file:///$($Pages.Replace('\', '/'))/next"; MICFLOAT_VERSION = 'v99.0.0' }
    Assert 'a version can be asked for' ($answer -match 'Already up to date' -and $answer -match 'MicFloat 99\.0\.0 is installed')
    $running = Get-Running
    Assert-Untouched $hash $running
    Write-Host '::endgroup::'

    Write-Host "::group::${Shell}: releases that have to be refused"
    $answer = Invoke-Line $Shell 'install.txt' 'damaged'
    Assert 'a wrong checksum is refused' ($answer -match 'CAUGHT: The download is damaged' -and $answer -match 'Nothing was installed')
    Assert-Untouched $hash $running
    $answer = Invoke-Line $Shell 'install.txt' 'unchecked'
    Assert 'a release without checksums is refused' ($answer -match 'CAUGHT: Could not download \S+/SHA256SUMS')
    $answer = Invoke-Line $Shell 'install.txt' 'linux'
    Assert 'a release without Windows is refused' ($answer -match 'CAUGHT: This release has no download for Windows')
    $answer = Invoke-Line $Shell 'install.txt' 'next' @{ MICFLOAT_VERSION = '98.0.0' }
    Assert 'a version that is not there is refused' ($answer -match 'CAUGHT: Could not download')
    $answer = Invoke-Line $Shell 'install.txt' 'noprogram'
    Assert 'a file that is no program is refused' ($answer -match 'CAUGHT: The program does not run on this PC')
    Assert-Untouched $hash $running
    # This one starts, but not as a helper.
    $answer = Invoke-Line $Shell 'install.txt' 'nohelper'
    Assert 'a failed update puts the old program back' ($answer -match 'CAUGHT: The update failed: .* The old program is in its place again')
    Assert-Untouched $hash
    Write-Host '::endgroup::'

    Write-Host "::group::${Shell}: the uninstaller"
    $answer = Invoke-Line $Shell 'uninstall.txt' ''
    Assert 'it says what it did' ($answer -match 'Stopped the shortcut helper' -and $answer -match 'MicFloat is removed')
    Assert 'the program is gone' (-not (Test-Path $Folder) -and -not (Get-Process micfloat -ErrorAction Ignore))
    Assert 'the Start menu entry is gone' (-not (Test-Path $Link))
    Assert 'the PATH is as before' ((Get-UserPath) -ceq "ExpandString $OldPath")
    Assert 'nothing starts at login' ($null -eq (Get-Item $RunKey).GetValue('MicFloat'))
    Assert 'settings and models stay' ((Test-Path "$Settings\kept.txt") -and (Test-Path "$Data\models\kept.txt"))
    Assert 'the log is gone' (-not (Test-Path "$Data\micfloat*.log") -and -not (Test-Path "$Data\run"))
    $answer = Invoke-File $Shell "$unpacked\uninstall.ps1" @('-Purge')
    Assert 'with -Purge they go' ($answer.Code -eq 0 -and -not (Test-Path $Settings) -and -not (Test-Path $Data))
    Write-Host '::endgroup::'
}

New-Item -ItemType Directory $Pages, "$Pages\unchecked" -Force | Out-Null
Expand-Archive $Zip "$Try\unpacked"
$program = "$Try\unpacked\micfloat-$Version-$Target\micfloat.exe"
Copy-Item "$Root\install.ps1" "$Pages\install.txt"
Copy-Item "$Root\uninstall.ps1" "$Pages\uninstall.txt"

# The next version: the same program with one byte more at its end.
$Next = "$Try\next.exe"
Copy-Item $program $Next
$stream = [IO.File]::Open($Next, 'Append')
$stream.WriteByte(0)
$stream.Dispose()
$file = New-Release 'next' '99.0.0' $Next
Set-Checksums $file (Get-Hash $file)
New-Item -ItemType Directory "$Pages\next\download\v99.0.0" -Force | Out-Null
Copy-Item "$Pages\next\latest\download\*" "$Pages\next\download\v99.0.0"

$file = New-Release 'damaged' '99.0.1' $program
Set-Checksums $file ('0' * 64)
$file = New-Release 'linux' '99.0.2' $program
"$('0' * 64)  micfloat-99.0.2-x86_64-linux.tar.gz" | Set-Content "$Pages\linux\latest\download\SHA256SUMS"
Set-Content "$Try\noprogram.exe" 'This is no program.'
$file = New-Release 'noprogram' '99.0.3' "$Try\noprogram.exe"
Set-Checksums $file (Get-Hash $file)
powershell -NoProfile -Command "Add-Type -TypeDefinition 'class P { static int Main() { return 1; } }' -OutputAssembly '$Try\nohelper.exe' -OutputType ConsoleApplication"
$file = New-Release 'nohelper' '99.0.4' "$Try\nohelper.exe"
Set-Checksums $file (Get-Hash $file)

$server = Start-Process python '-m', 'http.server', $Port, '--bind', '127.0.0.1', '--directory', "`"$Pages`"" -PassThru -WindowStyle Hidden
try {
    for ($n = 0; $n -lt 50; $n++) {
        try { Invoke-WebRequest "$Site/install.txt" -UseBasicParsing | Out-Null; break } catch { Start-Sleep -Milliseconds 200 }
    }
    foreach ($shell in 'powershell', 'pwsh') { Test-Everything $shell }

    # The real release page, which sends every download on to another address.
    # Its only release so far with a checksum file is from before Windows.
    Write-Host '::group::The real release page'
    foreach ($shell in 'powershell', 'pwsh') {
        $answer = Invoke-Line $shell 'install.txt' '' @{ MICFLOAT_VERSION = '1.0.0-rc2' }
        if ($answer -notmatch 'CAUGHT: This release has no download for Windows') {
            Write-Host "::warning::$shell did not get the checksums of a real release from GitHub. Is 1.0.0-rc2 gone?"
        }
    }
    Write-Host '::endgroup::'
} finally {
    Stop-Process $server -Force
    Get-Process micfloat -ErrorAction Ignore | Stop-Process -Force
}
Write-Host 'Everything is as it should be.'
