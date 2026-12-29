<img src="assets/logo/micfloat.svg" width="96" height="96" alt="The MicFloat logo: a microphone between an M and an F">

# MicFloat

Speak, and the words are typed where you were working.

MicFloat is a dictation app for Linux, Windows and macOS. Hold a key, speak, let go: a small pill
on the screen shows that it listens, and the text is pasted into the app you
are using. Your voice is turned into text on your own computer.

## Install

On Linux there are three ways. Take one of them, and stay with it. There is one
for [Windows](#windows) and one for [macOS](#macos).

### Any Linux: one line

```sh
curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/install.sh | sh
```

This installs MicFloat for you only, without `sudo`. The program goes to
`~/.local/bin/micfloat` and MicFloat appears in the app menu. The script
downloads the latest release, checks its SHA-256, and tells you in plain words
if your PC or your desktop cannot run MicFloat yet.

- **A certain version:** put `-s -- 1.0.0` after `sh`.
- **By hand:** download `micfloat-<version>-x86_64-linux.tar.gz` from the
  [Releases page](https://github.com/zougari47/micfloat/releases), unpack it,
  and run `sh install.sh` in its folder.
- **Update:** run the install line again.

### Debian and Ubuntu: the .deb

Download `micfloat_<version>_amd64.deb` from the
[Releases page](https://github.com/zougari47/micfloat/releases). Then, in the
folder of the download:

```sh
sudo apt install ./micfloat_1.0.0_amd64.deb
```

### Fedora and openSUSE: the .rpm

Download `micfloat-<version>-1.x86_64.rpm` from the
[Releases page](https://github.com/zougari47/micfloat/releases). Then, in the
folder of the download:

```sh
# Fedora
sudo dnf install ./micfloat-1.0.0-1.x86_64.rpm
# openSUSE
sudo zypper install --allow-unsigned-rpm ./micfloat-1.0.0-1.x86_64.rpm
```

### What a package does

A package installs MicFloat for every user of the PC, as `/usr/bin/micfloat`,
and brings the libraries that it needs. The packages are not signed:
`SHA256SUMS` on the Releases page holds their checksums.

- **Update:** there is no package repository yet. Download the new package
  and install it the same way. Then log out and in again: until then the
  helper that waits for your key is still the old version.
- **Not two ways at once:** a MicFloat from the one line wins over a package
  in the app menu, and gets none of its updates. Remove it first, as
  [Uninstall](#uninstall) says.

### Windows

The Windows version is new, and nobody has used it on a real PC yet: see
[Windows](#windows-1). It comes with the first release that has a file for
Windows on the [Releases page](https://github.com/zougari47/micfloat/releases).

Open PowerShell from the Start menu, not as administrator, and run:

```powershell
irm https://raw.githubusercontent.com/zougari47/micfloat/main/install.ps1 | iex
```

This installs MicFloat for you only. The program goes to
`%LOCALAPPDATA%\Programs\MicFloat`, MicFloat appears in the Start menu, and new
terminals know the command `micfloat`. The script downloads the latest release
and checks its SHA-256 before it unpacks anything.

- **A certain version:** run `$env:MICFLOAT_VERSION = '1.0.0'` first, in the
  same terminal.
- **Update:** run the install line again.
- **By hand:** download `micfloat-<version>-x86_64-windows.zip` from the
  Releases page.
  1. Windows marks files from the internet. Right-click the zip, choose
     **Properties**, tick **Unblock** if it is there, and press OK. Do this only
     for a file that you trust: `SHA256SUMS` on the same page holds its
     checksum, and `Get-FileHash` shows the one of your file.
  2. Unpack the zip, and open PowerShell in the unpacked folder.
  3. A Windows PC does not run script files until it is told to. This allows it
     for this one terminal, until you close it:
     `Set-ExecutionPolicy -Scope Process RemoteSigned`
  4. Run `.\install.ps1`.

MicFloat is not signed, so Windows does not know who made it. If SmartScreen
says "Windows protected your PC", **More info** shows the name of the program
and **Run anyway** starts it. Smart App Control, which some Windows 11 PCs have
on, can block MicFloat without such a choice. A PC of a company or a school may
allow neither. The installer changes none of these protections.

### macOS

The macOS version is new, and nobody has dictated with it on a real Mac yet: see
[macOS](#macos-1). It comes with the first release that has a file for macOS on
the [Releases page](https://github.com/zougari47/micfloat/releases). It needs a
Mac with Apple Silicon (M1 or newer) and macOS 11 or newer.

Open Terminal and run the same line as on Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/install.sh | sh
```

This installs MicFloat for you only, without `sudo`. The app goes to
`~/Applications`, the folder Applications in your home folder, and the command
`micfloat` to `~/.local/bin`. If your terminal does not look there, the script
shows the line that changes it. The script downloads the latest release and
checks its SHA-256 before it unpacks anything.

- **A certain version:** put `-s -- 1.0.0` after `sh`.
- **Update:** run the install line again. If the new version does not start, the
  old one is put back. macOS takes the new version for another app and may ask
  for the permissions again: see [macOS](#macos-1).
- **By hand:** download `micfloat-<version>-aarch64-macos.tar.gz` from the
  Releases page, unpack it, and run `sh install.sh` in its folder.

MicFloat is not signed by a developer that Apple knows. So macOS blocks an app
that came through a browser, as in the way by hand. If you trust it, open it
once, then go to **System Settings > Privacy & Security** and press **Open
Anyway**: [Apple describes it](https://support.apple.com/guide/mac-help/mh40616/mac).
A Mac of a company or a school may not allow that. The installer changes none of
these protections.

## Uninstall

On Linux, take the line of the way that you installed it:

```sh
# The one line
curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.sh | sh
# The .deb
sudo apt remove micfloat
# The .rpm on Fedora
sudo dnf remove micfloat
# The .rpm on openSUSE
sudo zypper remove micfloat
```

Your settings, your Speechmatics key and the speech models stay. To remove
them too, put `-s -- --purge` after `sh` in the first line.

Removing a package takes the program away for every user and touches no home
folder. Each user keeps the settings and models, and also the small file that
starts the helper at login
(`~/.config/autostart/com.alpha.micfloat.helper.desktop`). That file does no
harm: the desktop finds no program to start. The first line above removes it
too, also after a package. A helper that still runs ends when you log out; to
end it at once, run `micfloat helper stop` before you remove the package.

On Windows, close MicFloat's window and run in PowerShell:

```powershell
irm https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.ps1 | iex
```

Settings, key and models stay here too. To remove them as well, run
`$env:MICFLOAT_PURGE = 1` first, in the same terminal.

On macOS, close MicFloat's window and run in Terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.sh | sh
```

Settings, key and models stay in `~/Library/Application Support/micfloat`. To
remove them too, put `-s -- --purge` after `sh`.

## Supported systems

| System | State |
|---|---|
| KDE Plasma 6 on Wayland | Tested |
| Hyprland and other wlroots desktops (Sway, ...) | Should work, not tested. Hold-to-speak needs the GlobalShortcuts portal |
| GNOME on Wayland | Should work, not tested. See [GNOME](#gnome) |
| X11 sessions, with any desktop | Should work, tried only in a test display. See [X11 sessions](#x11-sessions) |
| Windows 10 and 11 | Should work, tried only by automatic tests. See [Windows](#windows-1) |
| macOS 11 and newer, on Apple Silicon | Should work, tried only by automatic tests on macOS 15. See [macOS](#macos-1) |

On Linux and Windows MicFloat needs a 64-bit Intel or AMD PC (x86_64). On a Mac it
needs Apple Silicon: there is no version for Macs with an Intel processor. A Linux system has to be as new
as Ubuntu 22.04, Debian 12 or Fedora 36 (glibc 2.35).

On a Linux desktop without the GlobalShortcuts portal you can still dictate with a
key: in the desktop's shortcut settings, give MicFloat's "Start dictation" a
key, or add a shortcut that runs the command `micfloat` (with its full path,
`~/.local/bin/micfloat` or `/usr/bin/micfloat` from a package, if the desktop
asks for one). Press it to start, and again when you are done.

### KDE Plasma

KDE asks once whether MicFloat may control the keyboard. MicFloat needs that to
paste. Once you allow it, MicFloat presses the paste keys through KWin directly,
so KDE does not show "Remote Control Started" at every dictation. This also
means that taking the permission away in KDE's settings does not stop the
pasting: turn off **Paste automatically** on MicFloat's General page instead.

### GNOME

GNOME's Wayland lacks the part that the pill is made with elsewhere
(layer-shell), so on GNOME the pill and the clipboard go through XWayland,
which GNOME runs for older apps. Pasting asks the desktop once, as on KDE.

- **Hold-to-speak** needs the GlobalShortcuts portal, which came with GNOME 48.
  GNOME asks you to confirm the key, and may offer another one than Super+M,
  which it uses itself.
- **On an older GNOME** MicFloat's General page says that the desktop gives no
  such key. Add a custom shortcut in Settings > Keyboard that runs the command
  shown there: press it to start, and again when you are done.
- With the pill colour Auto the pill is always the light one.

Nobody has run MicFloat on GNOME yet. Please report what you see.

### X11 sessions

In an X11 session MicFloat does everything through X11 and asks for no
permission: the pill is an X11 window, the paste keys are pressed with XTEST,
and the helper takes the key from the display.

- The pill lets the desktop show through only where a compositor runs (KWin,
  Xfwm with compositing, picom, ...). Without one it is solid.
- The key is Super+M. For another one, write a line such as
  `key = "Ctrl+Alt+D"` or `key = "F9"` under `[shortcut]` in
  `~/.config/micfloat/settings.toml`, then switch the shortcut off and on in
  MicFloat's General page.
- MicFloat's window takes its size from the text size of the desktop
  (`Xft.dpi`). A desktop that sets none leaves it to a guess from the size of
  the screen. If the window is too big or too small, put a line such as
  `Xft.dpi: 96` into `~/.Xresources` and log in again.

This was tried only inside a test X server, never on a real X11 desktop.

### Windows

The key is **Ctrl+Alt+M**, and Windows asks for no permission.

- **Programs that run as administrator:** Windows does not let MicFloat press
  keys in their windows. The text is then only copied: paste it yourself.
- **AltGr+M** is the same as Ctrl+Alt+M for Windows. So while the helper runs,
  AltGr+M writes nothing. If your keyboard has a letter there, take another
  key: write a line such as `key = "Win+Alt+D"` under `[shortcut]` in
  `%APPDATA%\micfloat\settings.toml`, then switch the shortcut off and on in
  MicFloat's General page.
- **If something goes wrong,** look into
  `%LOCALAPPDATA%\micfloat\micfloat.log`. It holds messages of the program,
  never what you said nor your key. An answer of Speechmatics that reports an
  error, or a faulty line of your settings file, can be quoted there.
- **Windows 11 on ARM** can run programs for Intel and AMD. The installer lets
  you try it, but nobody has. Windows 10 on ARM cannot run MicFloat.

Every change is built and tested on a Windows machine of GitHub, with the
installer. No one has dictated with it on a real Windows PC yet. Please report
what you see.

### macOS

The key is **Control+Option+M**. macOS asks for two permissions:

- **Microphone,** at the first dictation. Without it MicFloat hears nothing.
- **Accessibility,** at the first paste. MicFloat needs it to press Command+V for
  you. Without it the text is only copied, and you paste it yourself. You find
  the switch in **System Settings > Privacy & Security > Accessibility**.

Good to know:

- **After an update** macOS may ask for both again, as it cannot tell that the new
  version is the same app. If pasting stays off although the switch is on, take
  MicFloat off that list, and allow it again.
- **From a terminal:** a dictation that you start with the command `micfloat`
  uses the permissions of the terminal, not those of MicFloat.
- **Another key:** write a line such as `key = "Control+Option+D"` under `[shortcut]`
  in `~/Library/Application Support/micfloat/settings.toml`, then switch the
  shortcut off and on in MicFloat's General page.
- **If something goes wrong,** look into `~/Library/Logs/micfloat/micfloat.log`.
  It holds messages of the program, never what you said nor your key. An answer
  of Speechmatics that reports an error, or a faulty line of your settings file,
  can be quoted there.

Every change is built and tested on a Mac of GitHub, with the installer. No one
has dictated with it on a real Mac yet. Please report what you see.

## First steps

1. Open **MicFloat** from the app menu, the Start menu, or on a Mac with a double
   click on it in `~/Applications`.
2. On the **Models** page, download a model. Moonshine base is the one to
   start with.
3. Click into any text field, hold **Meta+M** (the Super or Windows key with
   M), speak, and let go. The text appears there. On Windows the key is
   **Ctrl+Alt+M**, on a Mac **Control+Option+M**.

The first time, a Wayland desktop asks you to allow the key and the pasting, and
macOS asks for the microphone and Accessibility. The other pages of MicFloat let you change the key, turn pasting off (the text is
then only copied), fix words that it keeps writing wrong, and change the look
of the pill.

## Models

| Model | Languages | Size | Licence | Made by |
|---|---|---|---|---|
| [Moonshine base](https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27) | English | 141 MB | MIT | Moonshine AI (Useful Sensors) |
| [Moonshine tiny](https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27) | English | 44 MB | MIT | Moonshine AI (Useful Sensors) |
| [Parakeet TDT 0.6B v2](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8) | English | 661 MB | CC-BY-4.0 | NVIDIA |
| [Parakeet TDT 0.6B v3](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8) | 25 European languages | 672 MB | CC-BY-4.0 | NVIDIA |
| [Whisper base](https://huggingface.co/csukuangfj/sherpa-onnx-whisper-base) | 99 languages | 161 MB | MIT | OpenAI |
| [Whisper small](https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small) | 99 languages | 375 MB | MIT | OpenAI |
| [Whisper large v3 turbo](https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo) | 99 languages | 1037 MB | MIT | OpenAI |
| [Moonshine base Arabic](https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27) | Arabic | 141 MB | Moonshine Community Licence | Moonshine AI (Useful Sensors) |

Moonshine base is the one to start with: fast and light. Moonshine tiny is
smaller and faster, for a weak PC, and makes more mistakes. Parakeet v2 is
more accurate and needs more memory and time.

For other languages: Parakeet v3 writes French, German, Spanish and 22 more
European languages, and finds the language by itself. Whisper writes 99
languages, Arabic and French among them. It is slower, and the small sizes
make many mistakes outside the big languages; large v3 turbo is the most
accurate and wants a strong PC. Whisper finds the language by itself too. If
it gets yours wrong, choose it in the list on the card of the model.
Moonshine base Arabic is fast and light, and writes Arabic only.

The search box of the Models page finds a model by its name, its language
(`arabic`, `fr`), its author, or a word such as `small` or `fast`.

The list of models is built into MicFloat, so it is there without the
internet. A model is downloaded from Hugging Face only when you press
Download, in the form made for sherpa-onnx, and is kept in
`~/.local/share/micfloat/models`, on Windows in
`%LOCALAPPDATA%\micfloat\models`, on a Mac in
`~/Library/Application Support/micfloat/models`. Every file is checked against the size and
the SHA-256 that MicFloat knows for it.

What the licences ask of you: MIT and CC-BY-4.0 let you use a model for
anything; CC-BY-4.0 asks you to name NVIDIA when you pass the model on. The
Moonshine Community Licence of the Arabic model is free of charge for
personal use and for research. Who uses it for work has to register with
Moonshine AI, and may not earn more than one million US dollars a year. Its
text comes with the model, as the file `LICENSE`. Powered by Moonshine AI.

## Offline by default

MicFloat works without the internet. It goes online only when you ask:

- to download a model, when you press Download;
- to turn speech into text with [Speechmatics](https://www.speechmatics.com/),
  if you choose **Online** on the Online page and add your own API key. Only
  then is your voice sent to Speechmatics. It is sent in pieces while you
  speak, so if you cancel, a part of it may have been sent already.

## Build from source

You need a recent stable [Rust](https://www.rust-lang.org/tools/install) (the
releases are built with the newest one), a C compiler, `pkg-config`, and the
development files of ALSA, D-Bus and xkbcommon. On Debian and Ubuntu:

```sh
sudo apt install build-essential pkg-config libasound2-dev libdbus-1-dev libxkbcommon-dev
```

```sh
git clone https://github.com/zougari47/micfloat.git
cd micfloat
cargo test
cargo build --release
sh install.sh    # installs target/release/micfloat
```

The first build downloads the sherpa-onnx speech library from its GitHub
releases. It becomes part of the program.

On Windows you need Rust and the "Desktop development with C++" part of the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/).
The speech library has Microsoft's C library inside it, so MicFloat has to be
built that way too. In PowerShell:

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo test
cargo build --release
.\install.ps1    # installs target\release\micfloat.exe
```

On a Mac you need Rust and Apple's command line tools
(`xcode-select --install`). The commands are those of Linux, from `git clone` to
`sh install.sh`, which makes the app out of the program and installs it.

## What it needs to run

On Windows and macOS, nothing but the system itself.

On Linux, these shared libraries. Most desktops have all of them already, and
the .deb and the .rpm ask the package manager for them.

| Library | Debian and Ubuntu package |
|---|---|
| `libc.so.6`, `libm.so.6` (glibc 2.35 or newer) | `libc6` |
| `libstdc++.so.6` (the one of GCC 12 or newer) | `libstdc++6` |
| `libgcc_s.so.1` | `libgcc-s1` |
| `libasound.so.2` | `libasound2` (`libasound2t64` on newer systems) |
| `libdbus-1.so.3` | `libdbus-1-3` |
| `libwayland-client.so.0` | `libwayland-client0` |
| `libxkbcommon.so.0` | `libxkbcommon0` |

And from the desktop:

- On Wayland, the XDG desktop portal, with GlobalShortcuts for the key and
  RemoteDesktop for pasting. Without the second one the text is copied, and
  you paste it yourself.
- On GNOME also XWayland, which GNOME installs and starts by default.
- In an X11 session the pill, the clipboard and the keys need nothing more:
  MicFloat speaks X11 itself. Its Settings window loads the X11 libraries
  that every X11 desktop has: `libX11`, `libX11-xcb`, `libxcb`,
  `libXcursor`, `libXi` and `libxkbcommon-x11` (on Debian and Ubuntu the
  last one is the package `libxkbcommon-x11-0`). `libwayland-client` is not
  needed there.

The speech library and the voice detector are inside the program. No other
file is needed.

## Made with

- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) for speech recognition (Apache-2.0)
- [Silero VAD](https://github.com/snakers4/silero-vad) for telling speech from noise (MIT)
- [iced](https://iced.rs/) for the windows (MIT)

## Licence

MicFloat is under the [MIT](LICENSE) licence. The licences of the libraries
inside the program are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
