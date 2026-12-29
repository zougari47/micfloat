# Removes MicFloat from Windows for the current user. It needs no administrator.
#
#   .\uninstall.ps1            keeps your settings and speech models
#   .\uninstall.ps1 -Purge     removes them too
#
# Without the file, with one line in PowerShell:
#   irm https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.ps1 | iex
#
# The same rules as in install.ps1: plain ASCII, one block, and "exit" only for
# the script as a file.

& {
    param($Options)

    Set-StrictMode -Version 3
    $ErrorActionPreference = 'Stop'

    # The same names as in install.ps1.
    $Program = 'micfloat.exe'
    $Shortcut = 'MicFloat.lnk'
    # The entry that starts the helper at login: see src/windows/autostart.rs.
    $RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run'
    $RunValue = 'MicFloat'

    $Self = $MyInvocation.MyCommand.ScriptBlock.File

    function Say($Text) { Write-Host $Text }

    function Show-Usage {
        Say @'
Removes MicFloat: the program, its entry in the Start menu, its folder in your
PATH and the entry that starts its shortcut helper when you log in.

Usage: .\uninstall.ps1 [options]

  -Purge      also remove your settings, the Speechmatics key and the
              downloaded speech models
  -Help       show this text

The same as a variable: MICFLOAT_PURGE=1.
'@
    }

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

    # Waits a little for a file that a program still holds.
    function Remove-File($File) {
        if (-not (Test-Path -LiteralPath $File)) { return $false }
        for ($try = 1; ; $try++) {
            try {
                [IO.File]::Delete($File)
                return $true
            } catch {
                if ($try -ge 25) { throw }
                Start-Sleep -Milliseconds 200
            }
        }
    }

    # Takes the folder out of the PATH of the user. The other parts stay as they
    # are, and so does the kind of the value. Gives whether it was there.
    function Remove-FromPath($Folder) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
        if (-not $key) { return $false }
        try {
            $path = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
            if ($path -isnot [string]) { return $false }
            $parts = $path.Split(';')
            $kept = @($parts | Where-Object {
                    $place = [Environment]::ExpandEnvironmentVariables($_.Trim().Trim('"')).TrimEnd('\')
                    $place -ne $Folder
                })
            if ($kept.Count -eq $parts.Count) { return $false }
            if ($kept.Count -eq 0) {
                $key.DeleteValue('Path')
            } else {
                $key.SetValue('Path', ($kept -join ';'), $key.GetValueKind('Path'))
            }
        } finally {
            $key.Dispose()
        }
        # Tells all programs to read the variables again: see install.ps1.
        [Environment]::SetEnvironmentVariable('MICFLOAT_INSTALLED', [NullString]::Value, 'User')
        $true
    }

    function Remove-Autostart {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($RunKey, $true)
        if (-not $key) { return $false }
        try {
            if ($null -eq $key.GetValue($RunValue)) { return $false }
            $key.DeleteValue($RunValue)
            $true
        } finally {
            $key.Dispose()
        }
    }

    # Removes a folder of MicFloat's own. Refuses any other folder.
    function Remove-Folder($Folder, $What) {
        if ($Folder -notmatch '^[A-Za-z]:\\.+\\micfloat(\\run)?$' -and $Folder -notmatch '^\\\\.+\\micfloat(\\run)?$') {
            throw "Will not remove $Folder`: it does not look like a folder of MicFloat."
        }
        if (Test-Path -LiteralPath $Folder -PathType Container) {
            [IO.Directory]::Delete($Folder, $true)
            Say "Removed: $Folder  ($What)"
        }
    }

    function Uninstall-MicFloat {
        $purge = $env:MICFLOAT_PURGE -eq '1'
        foreach ($option in $Options) {
            switch -Regex ($option) {
                '^--?(h|help)$' { Show-Usage; return }
                '^--?purge$' { $purge = $true; break }
                default { throw "Unknown option: $option (see -Help)" }
            }
        }
        if ($env:OS -ne 'Windows_NT') {
            throw 'This is the uninstaller for Windows. On Linux, use uninstall.sh.'
        }
        if (-not $env:LOCALAPPDATA -or -not $env:APPDATA) {
            throw 'LOCALAPPDATA or APPDATA is not set, so MicFloat cannot be found.'
        }
        $folder = Join-Path $env:LOCALAPPDATA 'Programs\MicFloat'
        $installed = Join-Path $folder $Program
        $data = Join-Path $env:LOCALAPPDATA 'micfloat'
        $settings = Join-Path $env:APPDATA 'micfloat'

        Say 'MicFloat uninstaller'
        $removed = $false

        if (Test-Path -LiteralPath $installed) {
            # The helper waits in the background for the shortcut key. A program
            # that does not run any more has none.
            $stopped = try { Invoke-Program $installed 'helper stop' } catch { 1 }
            if ($stopped -eq 0) { Say 'Stopped the shortcut helper.' }
            # What an update left behind goes first: if a window is still open,
            # nothing is removed.
            try {
                foreach ($file in [IO.Directory]::GetFiles($folder, 'micfloat.*.exe')) {
                    [void](Remove-File $file)
                }
                [void](Remove-File $installed)
            } catch {
                throw ("Could not remove MicFloat: $($_.Exception.Message) If a window of MicFloat " +
                    'is open, close it and run the uninstaller again.')
            }
            Say "Removed: $installed"
            $removed = $true
        }
        if (Test-Path -LiteralPath $folder -PathType Container) {
            # Files of somebody else stay, and the folder with them.
            if (-not [IO.Directory]::GetFileSystemEntries($folder)) { [IO.Directory]::Delete($folder) }
        }
        $entry = Join-Path ([Environment]::GetFolderPath('Programs')) $Shortcut
        if (Remove-File $entry) {
            Say "Removed: $entry"
            $removed = $true
        }
        if (Remove-FromPath $folder) {
            Say "Removed from your PATH: $folder"
            $removed = $true
        }
        if (Remove-Autostart) {
            Say "Removed: the start at login (HKCU\$RunKey, $RunValue)"
            $removed = $true
        }
        if (-not $removed) { Say "MicFloat is not installed here: there is no $installed." }

        # Neither settings nor models: notes of the running program, and its log.
        try {
            Remove-Folder (Join-Path $data 'run') 'notes of the running program'
            foreach ($log in 'micfloat.log', 'micfloat.old.log') {
                $file = Join-Path $data $log
                if (Remove-File $file) { Say "Removed: $file" }
            }
            if ((Test-Path -LiteralPath $data) -and -not [IO.Directory]::GetFileSystemEntries($data)) {
                [IO.Directory]::Delete($data)
            }
        } catch {
            Write-Warning "Some files are still in use: $($_.Exception.Message)"
        }

        $kept = $false
        foreach ($place in @($settings, 'settings and Speechmatics key'), @($data, 'speech models')) {
            if ($purge) {
                Remove-Folder $place[0] $place[1]
            } elseif (Test-Path -LiteralPath $place[0] -PathType Container) {
                Say "Kept: $($place[0])  ($($place[1]))"
                $kept = $true
            }
        }
        if ($kept) {
            if ($Self) {
                Say 'To remove these too, run the uninstaller again with -Purge.'
            } else {
                Say 'To remove these too, set $env:MICFLOAT_PURGE = 1 and run the same line again.'
            }
        }

        Say ''
        Say $(if ($removed) { 'MicFloat is removed.' } else { 'Nothing to remove.' })
    }

    try { Uninstall-MicFloat } catch {
        # In the terminal of the user, only an error may end this.
        if (-not $Self) { throw }
        [Console]::Error.WriteLine("Error: $($_.Exception.Message)")
        exit 1
    }
} $args
