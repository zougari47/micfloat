# Installs MicFloat on Windows for the current user. It needs no administrator.
#
#   From an unpacked release zip:   .\install.ps1
#   From anywhere, with one line in PowerShell:
#     irm https://raw.githubusercontent.com/zougari47/micfloat/main/install.ps1 | iex
#
# Options: .\install.ps1 -Help
#
# It works in Windows PowerShell 5.1 and in PowerShell 7. Keep the file to plain
# ASCII, as 5.1 reads it in the old alphabet of the PC. With the one line, this
# text runs inside the terminal of the user. So all of it is one block, which
# keeps its names and settings to itself and runs only once it has arrived
# whole, and "exit" is only for the script as a file: it would close the
# terminal.

& {
    param($Options)

    Set-StrictMode -Version 3
    $ErrorActionPreference = 'Stop'

    # The release workflow builds the same file names: see
    # .github/workflows/build-windows.yml. Change both together.
    $Repo = 'zougari47/micfloat'
    $Target = 'x86_64-windows'
    $Checksums = 'SHA256SUMS'
    # The same names as in uninstall.ps1.
    $Program = 'micfloat.exe'
    $Shortcut = 'MicFloat.lnk'

    # The file that this text is in. Nothing with the one line.
    $Self = $MyInvocation.MyCommand.ScriptBlock.File

    function Say($Text) { Write-Host $Text }

    function Show-Usage {
        Say @'
Installs MicFloat for you (no administrator): the program goes to
%LOCALAPPDATA%\Programs\MicFloat and MicFloat appears in the Start menu. Your
settings and speech models are never touched.

Usage: .\install.ps1 [options] [version]

  version     install this release, for example 1.0.0, instead of the latest
              one (only when the script downloads the program)
  -Force      install in a terminal of an administrator as well
  -Help       show this text

The same as variables: MICFLOAT_VERSION, MICFLOAT_FORCE=1.
'@
    }

    # -----------------------------------------------------------------------
    # The machine
    # -----------------------------------------------------------------------
    function Assert-System {
        if ($env:OS -ne 'Windows_NT') {
            throw 'This is the installer for Windows. On Linux, use install.sh.'
        }
        $windows = [Environment]::OSVersion.Version
        if ($windows.Major -lt 10) {
            throw "MicFloat needs Windows 10 or newer. This is Windows $windows."
        }
        # What the PC is, also when this PowerShell is one for another kind of
        # processor and is told something else.
        $key = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
        $machine = (Get-ItemProperty -LiteralPath $key).PROCESSOR_ARCHITECTURE
        if ($machine -eq 'ARM64' -and $windows.Build -ge 22000) {
            Write-Warning ('This PC has an ARM processor. MicFloat is built for Intel and AMD, and ' +
                'Windows 11 translates it. Nobody has tried this yet, and it may be slow.')
        } elseif ($machine -ne 'AMD64') {
            throw ('MicFloat is built for 64-bit Intel and AMD PCs (x86_64), and also runs on ' +
                "Windows 11 on ARM. This PC is $machine with Windows $windows.")
        }
        $me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
        if ($me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -and -not $Force) {
            throw ('Do not run this as administrator: MicFloat installs into your own user folder, and ' +
                'would then run as administrator too. Open a normal terminal. (-Force installs it anyway.)')
        }
    }

    # -----------------------------------------------------------------------
    # Getting the files
    # -----------------------------------------------------------------------
    # Downloads the address to the file. Only https, also after the site sent
    # us on, unless a test gave another address.
    function Save-Address($Address, $File) {
        $uri = [Uri]$Address
        if ($env:MICFLOAT_BASE_URL -and $uri.IsFile) {
            [IO.File]::Copy($uri.LocalPath, $File, $true)
            return
        }
        for ($hop = 0; $hop -lt 10; $hop++) {
            if ($uri.Scheme -ne 'https' -and -not $env:MICFLOAT_BASE_URL) {
                throw "$uri is not a safe address (https)."
            }
            $request = [Net.WebRequest]::CreateHttp($uri)
            $request.AllowAutoRedirect = $false
            $request.UserAgent = 'micfloat-installer'
            $request.Timeout = 30000
            $request.ReadWriteTimeout = 60000
            $response = $request.GetResponse()
            try {
                if ([int]$response.StatusCode -ge 300) {
                    $uri = [Uri]::new($uri, $response.Headers['Location'])
                    continue
                }
                $to = [IO.File]::Create($File)
                try { $response.GetResponseStream().CopyTo($to) } finally { $to.Dispose() }
                return
            } finally {
                $response.Dispose()
            }
        }
        throw "$Address was sent on too many times."
    }

    function Get-Sha256($File) {
        $sha = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($File)
        try {
            [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
        } finally {
            $stream.Dispose()
            $sha.Dispose()
        }
    }

    # Downloads a release, checks it and unpacks it into $Work. Gives the
    # version and the program.
    function Get-Release($Version) {
        # MICFLOAT_BASE_URL is for tests: a copy of the release pages elsewhere.
        $base = "https://github.com/$Repo/releases"
        if ($env:MICFLOAT_BASE_URL) {
            $base = $env:MICFLOAT_BASE_URL.TrimEnd('/')
            Say "Test address for downloads: $base"
        }
        if ($Version) {
            $from = "$base/download/v$Version"
            $wanted = "MicFloat $Version"
        } else {
            $from = "$base/latest/download"
            $wanted = 'the latest MicFloat'
        }

        Say "Looking for $wanted ..."
        $list = Join-Path $Work $Checksums
        try { Save-Address "$from/$Checksums" $list } catch {
            throw ("Could not download $from/$Checksums. Check your internet connection, and that this " +
                "release exists. ($($_.Exception.Message))")
        }
        # The checksum file names the zip, and so tells the version. It has a
        # line for each download for Linux as well.
        $line = '^([0-9a-fA-F]{64})\s+\*?(micfloat-([0-9A-Za-z.+_-]+)-' + $Target + '\.zip)\s*$'
        $entry = [IO.File]::ReadAllLines($list) | Where-Object { $_ -match $line } | Select-Object -First 1
        if (-not $entry) { throw "This release has no download for Windows ($Target)." }
        [void]($entry -match $line)
        $expected, $archive, $found = $Matches[1].ToLowerInvariant(), $Matches[2], $Matches[3]
        if ($Version -and $found -ne $Version) {
            throw "Asked for version $Version, but that release holds version $found."
        }

        Say "Downloading MicFloat $found ..."
        $zip = Join-Path $Work $archive
        try { Save-Address "$from/$archive" $zip } catch {
            throw "Could not download $from/$archive. ($($_.Exception.Message))"
        }
        $actual = Get-Sha256 $zip
        if ($actual -ne $expected) {
            throw ("The download is damaged: its SHA-256 checksum is wrong.`n" +
                "  expected: $expected`n  got:      $actual`n" +
                'Nothing was installed. Try again in a moment.')
        }
        Say 'The download is whole (SHA-256 checked).'

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $unpacked = Join-Path $Work 'unpacked'
        [IO.Compression.ZipFile]::ExtractToDirectory($zip, $unpacked)
        $file = Join-Path $unpacked "micfloat-$found-$Target\$Program"
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
            throw 'The download does not hold what it should. Nothing was installed.'
        }
        @{ Version = $found; Program = $file }
    }

    # The files next to this script, or a download.
    function Find-Program($Version) {
        $here = if ($Self) { Split-Path -Parent $Self }
        if ($here -and (Test-Path -LiteralPath "$here\$Program" -PathType Leaf)) {
            # An unpacked release zip.
            if ($Version) {
                Write-Warning ('Installing the files next to this script. The version you asked for ' +
                    "($Version) is not used.")
            }
            Say 'Installing the files next to this script.'
            $found = if ((Split-Path -Leaf $here) -match "^micfloat-(.+)-$Target$") { $Matches[1] }
            return @{ Version = $found; Program = "$here\$Program" }
        }
        if ($here -and (Test-Path -LiteralPath "$here\Cargo.toml") -and
            (Test-Path -LiteralPath "$here\packaging\windows")) {
            # The source folder: the program that was built here.
            $built = "$here\target\release\$Program"
            if (-not (Test-Path -LiteralPath $built -PathType Leaf)) {
                throw ('This is the source folder and the program is not built yet. Build it with ' +
                    "'cargo build --release' as the README says, or use the one-line install from there.")
            }
            Say "Installing the program built in this folder (target\release\$Program)."
            $toml = [IO.File]::ReadAllText("$here\Cargo.toml")
            $found = if ($toml -match '(?m)^version = "(.+)"') { $Matches[1] }
            return @{ Version = $found; Program = $built }
        }
        Get-Release $Version
    }

    # -----------------------------------------------------------------------
    # The program and its helper
    # -----------------------------------------------------------------------
    # Runs the program, which has no terminal of its own, and gives its exit
    # code.
    function Invoke-Program($File, $Words) {
        $start = [Diagnostics.ProcessStartInfo]::new($File, $Words)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $process = [Diagnostics.Process]::Start($start)
        try {
            if (-not $process.WaitForExit(20000)) {
                $process.Kill()
                throw "$File did not answer."
            }
            $process.ExitCode
        } finally {
            $process.Dispose()
        }
    }

    function Test-Helper { (Invoke-Program $Installed 'helper status') -eq 0 }

    # Waits until the helper runs, or until it is gone.
    function Wait-Helper($Runs) {
        for ($try = 0; $try -lt 50; $try++) {
            if ((Test-Helper) -eq $Runs) { return $true }
            Start-Sleep -Milliseconds 200
        }
        $false
    }

    function Stop-Helper {
        [void](Invoke-Program $Installed 'helper stop')
        if (-not (Wait-Helper $false)) { throw 'The shortcut helper does not stop.' }
    }

    # Starts the helper as a program of its own, which stays when this terminal
    # is closed: see src/windows/console.rs. It does not start in the folder of
    # the program, as Windows keeps such a folder from being removed.
    function Start-Helper {
        $variable = 'MICFLOAT_ON_ITS_OWN'
        [Environment]::SetEnvironmentVariable($variable, '1')
        try {
            $start = [Diagnostics.ProcessStartInfo]::new($Installed, 'helper')
            $start.UseShellExecute = $true
            $start.WorkingDirectory = [Environment]::GetFolderPath('UserProfile')
            $process = [Diagnostics.Process]::Start($start)
            if ($process) { $process.Dispose() }
        } finally {
            [Environment]::SetEnvironmentVariable($variable, [NullString]::Value)
        }
        if (-not (Wait-Helper $true)) { throw 'The shortcut helper does not start.' }
    }

    # A virus scanner can hold a new file for a moment.
    function Move-File($From, $To) {
        for ($try = 1; ; $try++) {
            try {
                [IO.File]::Move($From, $To)
                return
            } catch {
                if ($try -ge 10) { throw }
                Start-Sleep -Milliseconds 300
            }
        }
    }

    # Programs that an earlier update moved aside. One that still runs, such as
    # an open Settings window, stays for the next time.
    function Remove-OldPrograms {
        foreach ($file in [IO.Directory]::GetFiles($Folder, 'micfloat.old*.exe')) {
            try { [IO.File]::Delete($file) } catch { Write-Verbose "$file is still in use." }
        }
    }

    # Windows does not let anyone write over a program that runs, but lets them
    # rename it. So the old one is moved aside, and comes back if something goes
    # wrong.
    function Install-Program($From) {
        if (Test-Path -LiteralPath $Installed -PathType Container) {
            throw "$Installed is a folder. Move it away and try again."
        }
        [void][IO.Directory]::CreateDirectory($Folder)
        Remove-OldPrograms
        $replaces = Test-Path -LiteralPath $Installed
        if ($replaces -and (Get-Sha256 $From) -eq (Get-Sha256 $Installed)) {
            Say "Already up to date: $Installed"
            return
        }
        $new = Join-Path $Folder 'micfloat.new.exe'
        try {
            # Copied with the mark that Windows gives to a download, if it has
            # one: that is for Windows and the user to decide.
            [IO.File]::Copy($From, $new, $true)
            $answer = try { Invoke-Program $new 'helper status' } catch { $_.Exception.Message }
            if ($answer -notin 0, 1) {
                throw "The program does not run on this PC ($answer). Nothing was installed."
            }
            # An old one that does not run any more has no helper either.
            $hadHelper = $replaces -and $(try { Test-Helper } catch { $false })
            $aside = $null
            try {
                if ($hadHelper) { Stop-Helper }
                if ($replaces) {
                    $name = Join-Path $Folder 'micfloat.old.exe'
                    for ($n = 2; Test-Path -LiteralPath $name; $n++) {
                        $name = Join-Path $Folder "micfloat.old$n.exe"
                    }
                    Move-File $Installed $name
                    $aside = $name
                }
                Move-File $new $Installed
                if ($hadHelper) { Start-Helper }
            } catch {
                $reason = $_.Exception.Message
                if ($aside) {
                    try {
                        if (Test-Path -LiteralPath $Installed) { Move-File $Installed $new }
                        Move-File $aside $Installed
                    } catch {
                        throw "The update failed: $reason The old program is now $aside."
                    }
                }
                if ($hadHelper) {
                    try { Start-Helper } catch { Write-Warning $_.Exception.Message }
                }
                if ($replaces) { throw "The update failed: $reason The old program is in its place again." }
                throw
            }
        } finally {
            try { [IO.File]::Delete($new) } catch { Write-Verbose "$new is still in use." }
        }
        Say "$(if ($replaces) { 'Replaced' } else { 'Installed' }): $Installed"
        if ($hadHelper) { Say 'Started the shortcut helper again, with the new program.' }
        Remove-OldPrograms
    }

    # The entry in the Start menu. It is made by the shell of Windows, as the
    # other way (WScript.Shell) breaks names in other alphabets.
    function Install-Shortcut {
        $menu = [Environment]::GetFolderPath('Programs')
        [void][IO.Directory]::CreateDirectory($menu)
        $file = Join-Path $menu $Shortcut
        if (-not (Test-Path -LiteralPath $file)) { [IO.File]::WriteAllBytes($file, [byte[]]@()) }
        $shell = New-Object -ComObject Shell.Application
        $link = $shell.NameSpace($menu).ParseName($Shortcut).GetLink
        $link.Path = $Installed
        $link.Arguments = 'settings'
        $link.WorkingDirectory = [Environment]::GetFolderPath('UserProfile')
        $link.Description = 'Hold a key and speak: the text appears where you write'
        $link.SetIconLocation($Installed, 0)
        $link.Save($file)
        Say "Start menu: $file"
    }

    # Adds the folder to the PATH of the user. The value is read and written as
    # it is: parts such as %USERPROFILE% stay unexpanded.
    function Install-Path {
        $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
        try {
            $path = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
            $kind = 'ExpandString'
            if ($null -ne $path) { $kind = $key.GetValueKind('Path') }
            if ($kind -notin 'String', 'ExpandString') { throw "it is of the kind $kind." }
            foreach ($part in "$path".Split(';')) {
                $place = [Environment]::ExpandEnvironmentVariables($part.Trim().Trim('"')).TrimEnd('\')
                if ($place -eq $Folder) { return }
            }
            $between = if ($path -and -not $path.EndsWith(';')) { ';' }
            $key.SetValue('Path', "$path$between$Folder", $kind)
        } finally {
            $key.Dispose()
        }
        # Taking away a variable that is not there changes nothing, but tells all
        # programs to read the variables again.
        [Environment]::SetEnvironmentVariable('MICFLOAT_INSTALLED', [NullString]::Value, 'User')
        Say "Added to your PATH: $Folder"
        Say "New terminals know the command 'micfloat'."
    }

    function Install-MicFloat {
        $wanted = "$env:MICFLOAT_VERSION"
        $Force = $env:MICFLOAT_FORCE -eq '1'
        foreach ($option in $Options) {
            switch -Regex ($option) {
                '^--?(h|help)$' { Show-Usage; return }
                '^--?force$' { $Force = $true; break }
                '^-' { throw "Unknown option: $option (see -Help)" }
                default { $wanted = "$option" }
            }
        }
        $wanted = $wanted -replace '^v', ''
        if ($wanted -and $wanted -notmatch '^[0-9A-Za-z.+_-]+$') {
            throw "This is not a version: $wanted"
        }

        Say 'MicFloat installer'
        Assert-System
        $local = $env:LOCALAPPDATA
        if (-not $local) { throw 'LOCALAPPDATA is not set, so there is no place to install to.' }
        $Folder = Join-Path $local 'Programs\MicFloat'
        $Installed = Join-Path $Folder $Program
        $Work = Join-Path ([IO.Path]::GetTempPath()) "micfloat-install-$([Guid]::NewGuid())"
        [void][IO.Directory]::CreateDirectory($Work)
        $protocols = [Net.ServicePointManager]::SecurityProtocol
        try {
            # Nothing older. TLS 1.3 does not work on every Windows 10.
            [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
            $release = Find-Program $wanted
            Install-Program $release.Program
        } finally {
            [Net.ServicePointManager]::SecurityProtocol = $protocols
            try { [IO.Directory]::Delete($Work, $true) } catch { Write-Verbose "$Work is still in use." }
        }
        # MicFloat works without these two.
        try { Install-Shortcut } catch {
            Write-Warning "Could not make the entry in the Start menu: $($_.Exception.Message)"
        }
        try { Install-Path } catch {
            Write-Warning "Could not add MicFloat to your PATH: $($_.Exception.Message)"
        }

        Say ''
        Say "MicFloat $(if ($release.Version) { "$($release.Version) " })is installed."
        Say 'Next: open MicFloat from the Start menu, choose a model, then hold Ctrl+Alt+M and speak.'
    }

    try { Install-MicFloat } catch {
        # In the terminal of the user, only an error may end this.
        if (-not $Self) { throw }
        [Console]::Error.WriteLine("Error: $($_.Exception.Message)")
        exit 1
    }
} $args
