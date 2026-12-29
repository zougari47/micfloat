# MicFloat

Dictation app for Linux, Windows and macOS: the user holds a key and speaks, and the text is pasted into the focused app. One Rust program: iced for the windows, sherpa-onnx for speech recognition on the computer, and for the key and for pasting D-Bus portals or X11 on Linux, Win32 on Windows, Carbon and AppKit on macOS. It runs on three kinds of Linux desktop (see Desktops), on Windows (see Windows) and on Macs with Apple Silicon (see macOS). Nobody has dictated with it on a real Windows PC or Mac yet. The release 1.0.0-rc3 was the first with a file for each.

## Commands

- `cargo test` and `cargo build` are the whole safety net, together with running the program.
- When `.cargo/limited.sh` exists, run every cargo command through it (`.cargo/limited.sh cargo test`), one build at a time, and a release build with `-j 1`. `.cargo/` holds per-machine build limits for a weak laptop and stays out of git.
- Keep `target/`: a cold build compiles about 430 crates, and the build script of `sherpa-onnx-sys` downloads the speech library into `target/sherpa-onnx-prebuilt/`.
- A PC with Linux cannot build the Windows version. GitHub does it for a pull request (see Windows), so read the code of `src/windows/` twice before a push.
- Format new code by hand, like the code around it. The tree was never run through rustfmt, so `cargo fmt` rewrites lines all over it.

## One program, several processes

`src/main.rs` picks the role from the arguments. The roles start each other through `platform::program()`, the path that `main` works out at the start. Use it for every new spawn: once an update has replaced the program file, `std::env::current_exe()` names a deleted file.

| Arguments | Role |
|---|---|
| none | One dictation: pill, microphone, text, paste. A second launch finishes the first |
| `settings [page]` | The Settings window |
| `helper`, `helper status`, `helper stop` | The helper that waits in the background for the key and starts and finishes dictations |
| `serve-clipboard` | Internal: owns the clipboard after the dictation has ended. Windows needs no such process |
| `paste`, `transcribe <wav> [threads]`, `pill [seconds]` | For testing without a microphone. `pill` shows the pill in all its states (`src/pill_demo.rs`) and names them and the clicks on stdout |

Each role stays single through a lock and a socket in `$XDG_RUNTIME_DIR` (`src/linux/instance.rs`), on Windows through a lock file and a named pipe (`src/windows/instance.rs`).

A helper that outlives an update starts the new program for each dictation, but is itself still the old version. `install.sh` and `install.ps1` therefore start a running helper again after they replace the program. A package cannot do that, as it has no scripts: the README tells the user to log out and in.

## Layout

Every file starts with a `//!` comment that says what it is for.

- `main.rs` calls the folder of the platform that it is built for `platform`: `src/linux/`, `src/windows/` or `src/macos/`. All offer the same names, and the rest of `src/` uses only those. A name that is new in one has to come into the others, also where it has nothing to do there (`src/windows/clipboard_server.rs`).
- `src/linux/` holds all platform code of Linux: the pill, the portals, the clipboard, autostart, the single-instance files, and the places of the user's files. `src/linux/x11/` is the X11 way of doing what the files next to it do the Wayland way. The rest of `src/` stays free of platform code.
- `src/windows/` holds that of Windows: see Windows below.
- The pill is four files without platform code and one with. `src/pill_motion.rs` works out how the pill looks at every moment: it is told what happened and how much time has passed, asks no clock and knows no window, and its tests run it frame by frame. `src/meter.rs` moves the bars and `src/pill_look.rs` draws. `src/pill_window.rs` is what the pills that are plain windows share: the picture, the place on the screen and what a click means. `src/linux/pill.rs` only makes the surface, tells the time and takes the clicks; `src/linux/x11/pill.rs`, `src/windows/pill.rs` and `src/macos/pill.rs` do the same with a window. With `smooth_animations = false` under `[pill]` the pill is what it was before it could move, pixel for pixel: keep that when the motion changes.
- `src/settings_window/`: one file per page in `pages/`. What a page knows and does lives next to it (`library.rs`, `model_list.rs`, `key_form.rs`, `pill_form.rs`, `word_list.rs`) and is tested without a window.
- `src/models/`: the speech models. `catalogue.rs` is the list, built into the program: there is no list from the internet. `languages.rs` names the languages, and `mod.rs` knows what is on the disk. See Models below.
- `src/helper/`: the helper. `presses.rs` decides what a press means, with no clock and no process in it.
- `src/online/`: Speechmatics. It runs only when the settings say online; the model on the computer and the online service never stand in for each other. Each piece of speech goes up while the user speaks, on a thread of its own (`Work::Online` in `src/engine.rs`), and no piece is longer than 15 seconds. A service says which file it takes (`Provider::format`): WAV, or Ogg Opus (`opus.rs`), which is about an eighth of the size. Speechmatics gets Opus.
- `vendor/softbuffer/` and `vendor/fontdb/`: patched copies of two crates, wired in by `[patch.crates-io]`. The `MICFLOAT.md` in each says why and when to delete it. The pill loads one font through `src/linux/fonts.rs`, not every font of the computer; the Settings window loads them all.
- `assets/logo/micfloat.svg`: the logo, and the icon of the app. `src/settings_window/logo.rs` draws the two paths of this file in the colours of the window, so they may only use the commands M, L, C and Z, with absolute places. It is installed as `com.alpha.micfloat.svg`, the name that the desktop files ask for.
- `assets/silero-vad/`: the voice detector, compiled into the program.
- `packaging/linux/`: the desktop file, and `build-packages.sh`, which builds the .deb and the .rpm from a built program. `install.sh` and that script write the full path of the program into the `Exec` lines of the desktop file.

## Models

- To add a model, add one entry to `ALL` in `src/models/catalogue.rs`, its size to the test `the_catalogue_is_sound`, and a row to the table in the README. Every file is pinned: a Hugging Face address with the full hash of a revision, the size and the SHA-256. `https://huggingface.co/api/models/<repo>/tree/<revision>` gives the size of each file and the SHA-256 of each large one (`lfs.oid`) without a download; a small text file has to be fetched and hashed. Say the licence as it is, and what it asks, in the README.
- A model has a kind (`Kind` in `src/models/mod.rs`): Moonshine, Parakeet or Whisper. `config` in `src/transcribe.rs` loads each kind, and is the one place with the names that the files have on the disk. A file can have a longer name where it comes from: its address only has to end with the name on the disk. A model of a new kind needs a new `Kind`, its lines in `config`, and its longest piece.
- Only sherpa-onnx runs models. Read the config types in the crate's source (`~/.cargo/registry/src/*/sherpa-onnx-*/src/offline_asr.rs`) before you write a loader.
- `Kind::longest_piece` is how many seconds a model takes at once, and `src/pieces.rs` cuts no piece longer. Whisper gets 28: the library drops what comes after 29.5 seconds, and `src/transcribe.rs` adds 0.6 seconds of silence to each piece.
- Whisper can be told the language: the key `language` of the settings, chosen on the card of the model in use. Only a code from `Kind::languages_to_tell` may reach the library, which ends the program on a code that it does not know. Parakeet v3 finds the language by itself and cannot be told.
- The search box looks through the name, author, licence, description and languages of a model (`matches` in `src/settings_window/model_list.rs`). So a word in a description is a word that finds the model: write descriptions with that in mind.
- Moonshine base and tiny ran here. Parakeet v3, the three Whisper models and Moonshine base Arabic were never run: their loaders are written from the crate's source. Treat a report about them as news.
- The model is chosen by the user only. Moonshine base is the default, nothing is downloaded without a press on Download, and the program never changes to the online service by itself.

## Desktops

`src/linux/desktop.rs` looks at the session once and picks one of three kinds. Every other file asks it, and none looks at the session itself.

| | Wayland with layer-shell (KDE, Hyprland, Sway) | Wayland without it (GNOME) | X11 session |
|---|---|---|---|
| Pill | layer-shell surface | X11 window through XWayland | X11 window |
| Clipboard | data-control | X11 selections, which the desktop passes on | X11 selections |
| Paste keys | RemoteDesktop portal; on KDE KWin itself once that is allowed | RemoteDesktop portal | XTEST |
| Key of the helper | GlobalShortcuts portal | GlobalShortcuts portal (GNOME 48), else none | key grab; `key` under `[shortcut]` in the settings |
| Normal windows | iced on Wayland | iced on Wayland | iced on X11 |

- Only KDE Plasma 6 on Wayland is tested on a real desktop. The X11 column ran in a nested X server only, and GNOME was never run: treat a report from either as news.
- KDE shows "Remote Control Started" at every session of the RemoteDesktop portal, and has no switch for one app. So on KDE `src/linux/kwin_keys.rs` presses the keys through the protocol `org_kde_kwin_fake_input`, which shows nothing. KWin does not ask the user, so the program goes there only when `paste-permission` holds a token, which means that the user has said yes in the portal's question: keep it so. KDE says that normal programs must not use this protocol and that it may change. Where it is missing, the portal does the work as before.
- `MICFLOAT_DESKTOP=layer-shell|xwayland|x11` takes the place of looking, for tests.
- The X11 code of `src/linux/x11/` speaks the protocol with `x11rb` and needs no X11 library. Its decisions are in types without a display (`Board` in `x11/clipboard_server.rs`, `next_news` and `Chord` in `x11/grab.rs`, the place maths in `x11/pill.rs`), which is where the tests are.
- The display also tells of a changed keyboard (MappingNotify) after every paste and when a second keyboard is typed on. `x11/grab.rs` keeps the key through that; keep it so.
- iced's windows go to X11 only where `WAYLAND_DISPLAY` is not set. There they load `libX11`, `libX11-xcb`, `libxcb`, `libXcursor`, `libXi` and `libxkbcommon-x11` while running, which `ldd` and the release workflow do not see: `check_libraries` in `install.sh` and "What it needs to run" in the README name them. `libX11` is also loaded at the start of every process, on Wayland too (`tiny-xlib` under `softbuffer` does it); the program goes on without it.
- iced sizes an X11 window by `Xft.dpi`, and without it by the size that the screen claims to have. The pill takes `Xft.dpi` or 1.

## Windows

- `src/windows/mod.rs` has the places and the ways to start the other roles; `console.rs` the terminal; `log.rs` the log file; `key.rs` the hot key of the helper; `keyboard.rs` and `delivery.rs` the paste; `clipboard.rs` lends the text and puts back what was there; `pill.rs` is a layered window; `window.rs` gives the Settings window its icon and title bar; `instance.rs` and `pipe.rs` keep each role single; `autostart.rs` and `registry.rs` the start at login.
- The program has no terminal of its own (`windows_subsystem`) and joins the one that it was started from. Without one, stderr goes to the log file: 256 KB, looked at when a program starts, with one old file kept. No message may hold dictated text or the online key, on either platform: errors of other crates can quote them, as `ureq` and `serde_json` do (`src/online/`). The panic hook writes the place and fixed words only. The speech library writes past the log.
- The key is `RegisterHotKey`, not a keyboard hook, which sees everything that the user types.
- A running .exe cannot be overwritten, but it can be renamed. `install.ps1` moves the old one aside and puts the new one at the same path, as `platform::program()` expects.
- `MICFLOAT_ON_ITS_OWN` is internal: it tells a program not to join a terminal.
- Every build needs `RUSTFLAGS=-C target-feature=+crt-static`, as the speech library is built that way. It stands in both workflows and in the README, not in a cargo config, because `.cargo/` is not in git.
- `build.rs` puts `packaging/windows/micfloat.ico` and `micfloat.manifest` into the program. `icon.py` makes the icon from the logo.
- `packaging/windows/pictures.ps1` takes pictures of the windows on GitHub's machine: the artifact `windows-pictures` of `test.yml`. Look at them after a change of a window. No test compares them.
- `packaging/windows/try-installer.ps1` tries `install.ps1` and `uninstall.ps1` in Windows PowerShell 5.1 and in PowerShell 7, with a web server in the place of the release page. It changes the PATH and the Start menu of the user and refuses to run outside GitHub.
- Both scripts have to work through `iex` in the user's terminal: everything in one block, no `exit` there, no setting left changed, plain ASCII. They never switch off or go around a protection of Windows. PowerShell makes an empty text out of `$null` for .NET, which .NET 9 takes as a value: use `[NullString]::Value` to remove a variable.
- Never run for real: a dictation on a Windows PC, with a microphone, a real desktop and other apps; SmartScreen and Smart App Control; Windows 10; Windows on ARM; a terminal without administrator rights. GitHub's machine is a Windows Server where the user is an administrator. Treat a report as news.

## macOS

- The app is not signed by a developer that Apple knows. Only Apple Silicon is built.
- `install.sh` and `uninstall.sh` do the Mac too (`install_on_mac`, `uninstall_on_mac`), so that the one line downloads one script only. They run with the `/bin/sh` (bash 3.2) and the tools of a plain macOS: no unbalanced `)` of a `case` inside `$( )`, and no GNU option.
- The app goes to `~/Applications`, with `--prefix DIR` to `DIR/Applications`. `~/.local/bin/micfloat` is a small script and not a link: `program()` keeps links, so through one the start at login would name the link, and macOS might not know the app.
- An update renames the old app aside, starts the new helper, and puts the old app back if that fails. It starts the helper with `open`, so that macOS counts its permissions as those of MicFloat and not of the terminal.
- The installer never takes away the mark of a downloaded file (`com.apple.quarantine`). It starts nothing from a marked app and tells the user of "Open Anyway". `curl` sets no such mark.
- `packaging/macos/try-installer.sh` tries both scripts on GitHub's machine: updates with a running helper, releases that have to be refused, and an update that has to go back. It uses the real home folder, as `open` takes no other, and refuses to run outside GitHub.
- `pill.rs` is a panel that never takes the keyboard. Its app is an accessory: no icon in the Dock and no menu bar. It waits in the event loop of AppKit, which also serves the clipboard, and is woken for news; nothing runs while nothing moves. Its places are in points with y going up: `Screen` turns them.
- `window.rs` makes the process of the Settings window a normal app with an icon in the Dock, and adds the menu Window (Command+W, Command+M). winit makes the app object, which has to be of its own kind: touch `NSApplication` only once the window is open. There is no menu Edit on purpose: iced's text fields take Command+C and Command+V themselves, and a menu would take them away.
- `microphone.rs` asks for the microphone before a dictation opens it. Without the permission macOS gives silence and no error, so nothing else would notice. macOS ends a program that asks and has no `NSMicrophoneUsageDescription`: a bare program has to be started from a terminal, whose permission then counts.
- `packaging/macos/build-app.sh <program> <version> <folder> [identity]` makes `MicFloat.app`, with an ad-hoc signature if no signing identity is given. The lowest macOS in `Info.plist` is read from the program, where the linker writes it. `icon.py` makes the icon from the logo.
- A permission belongs to the signature. An ad-hoc signature is another one after every build, so macOS forgets the microphone and Accessibility with each update. Never loosen the requirement of the signature to the bare app id: any program could then take over the permissions. The installer deletes `paste-question` at an update, so that MicFloat asks again.
- The lowest macOS is 11.0, as every part of the speech library says. Only the macOS of GitHub's machine has run it.
- A double click on the app opens the Settings; `micfloat` in a terminal and the helper start a dictation as everywhere. `opening.rs` tells them apart by the parent, launchd, and the name that it gives. While the helper runs, macOS starts nothing on a double click and sends the helper a message, which `opening.rs` hears as well, but only while the helper holds a key. For that the helper has to finish the launch of its app object (`finishLaunching`): without it macOS answers a double click with error -600.
- `packaging/macos/pictures.sh` takes pictures of the pill and the Settings on GitHub's machine: the artifact `macos-pictures` of `test.yml`. Look at them after a change of a window. No test compares them.
- The key is a Carbon hot key (`key.rs`), which needs no permission. Never use an event tap or a monitor: they see everything that the user types. Carbon works on the main thread only and needs its event loop, so `wait_for` runs that loop (`event_loop.rs`) while a key is taken.
- `layout.rs` finds the place of a letter with the user's keyboard layout, on the main thread only: macOS ends a program that asks elsewhere.
- The text for a paste is only promised to the clipboard. macOS asks for it when an app reads it, through a run loop: the main thread has to run its loop while a text is delivered, also under the pill.
- Pressing Command+V needs the permission Accessibility. macOS asks once (`paste-question` next to the settings notes it); without a yes the text is copied. The permission belongs to the program that macOS holds responsible: see the top of `keyboard.rs`.
- `tests/macos.rs` presses real keys on GitHub's machine, clicks on the pill, and checks that the keys still reach the app in front. It says "NOT TESTED" where macOS does not let it.
- `src/macos/mod.rs` takes three files of `src/linux/` with `#[path]` (`instance.rs`, `key_file.rs`, `leaving.rs`) and `src/windows/log.rs`. A shared file asks only the module around it (`super::`) for what differs, so keep it free of its own system.
- Settings, online key and models are in `~/Library/Application Support/micfloat/`, the log in `~/Library/Logs/micfloat/`, the start at login in `~/Library/LaunchAgents/com.alpha.micfloat.helper.plist`.
- Locks and sockets are in `run/` next to the settings, not in the temporary folder, where macOS deletes what nobody has touched for three days. The path of a socket may have 103 bytes: with a very long home they go to the temporary folder after all.
- A PC with Linux cannot build this version. The job `macos` of `test.yml` does, on Apple Silicon.
- Never run for real: a dictation on a Mac, with a microphone and a model; the questions of macOS for the microphone and Accessibility; a Retina screen, several screens, a notch, the pill over a full-screen app or on another Space; a downloaded app, which Gatekeeper looks at; an update of an app that had permissions, and App Management, with which macOS may stop a terminal from changing an app; an Intel Mac; a macOS older than the one of GitHub's machine. Treat a report as news.

## The app id

The desktop knows the app as `com.alpha.micfloat`. The portal accepts that name only when an installed desktop file is called `com.alpha.micfloat.desktop` and its `Exec` finds the program. The name is written in `src/linux/mod.rs` (`APP_ID`), `src/linux/autostart.rs`, the file name in `packaging/linux/`, `packaging/linux/build-packages.sh`, `install.sh`, `uninstall.sh` and `.github/workflows/release.yml`: change all of them together.

## The user's files

| What | Where |
|---|---|
| Settings | `~/.config/micfloat/settings.toml` (`src/settings.rs`) |
| Speechmatics key | `~/.config/micfloat/speechmatics-key`, readable by the user only |
| Speech models | `~/.local/share/micfloat/models/<id>/`; a download grows in `<id>.part` (`src/download.rs`) |
| Permission to paste | `~/.local/state/micfloat/paste-permission` |
| Autostart of the helper | `~/.config/autostart/com.alpha.micfloat.helper.desktop`, written by the Settings window |
| Locks, sockets, helper status | `$XDG_RUNTIME_DIR/micfloat*` |

On Windows, where `src/windows/mod.rs` names them:

| What | Where |
|---|---|
| Settings and Speechmatics key | `%APPDATA%\micfloat\` |
| Speech models | `%LOCALAPPDATA%\micfloat\models\<id>\` |
| Locks, helper status | `%LOCALAPPDATA%\micfloat\run\` |
| Log | `%LOCALAPPDATA%\micfloat\micfloat.log`, `micfloat.old.log` |
| Autostart of the helper | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `MicFloat` |
| Program | `%LOCALAPPDATA%\Programs\MicFloat\micfloat.exe` |

The XDG variables move those of Linux. `MICFLOAT_MODEL_DIR` names a model folder for tests (a folder named after a model of the catalogue is that model, any other is known by its files), `MICFLOAT_SPEECHMATICS_URL` another address for the online service, and `MICFLOAT_TIMING=1` prints startup timings.

## Trying it on screen

Run the program for a test inside a nested compositor (`kwin_wayland --virtual`) on a private D-Bus session, with a throwaway `HOME`, XDG directories and `XDG_RUNTIME_DIR`. Then nothing appears on the user's desktop, and their settings, models and running helper stay as they are.

For an X11 session, start `Xwayland :77 -fullscreen` inside that compositor and run the program with `DISPLAY=:77` and without `WAYLAND_DISPLAY`: it is an X server with no window manager and no compositor. `kwin_wayland --xwayland` with `MICFLOAT_DESKTOP=xwayland` gives the GNOME way. Xwayland does not count Shift or Control that XTEST presses (`xdotool key ctrl+v` arrives as `v`), so a paste does not land there: check the keys that reach the window and read the clipboard instead, and take a key without modifiers, such as `key = "F9"`, for the helper. Set `Xft.dpi` there with `xrdb -merge`, or the Settings window comes out almost twice its size, and give it the keyboard with `xdotool windowfocus`, as no window manager does.

Run `install.sh` and `uninstall.sh` for a test under `env -i` with a throwaway `HOME`. `MICFLOAT_BASE_URL` (a `file://` folder or `http://127.0.0.1`) stands in for the release page; it expects `latest/download/` and `download/v<version>/` below it.

## Releases

- The version is in `Cargo.toml`, and in the `micfloat` entry of `Cargo.lock`.
- Pushing the tag `v<version>` runs `.github/workflows/release.yml`: it checks the tag against `Cargo.toml`, tests, builds on Ubuntu 22.04, packs the archive, builds the two packages and tries all three. Next to that `build-windows.yml` does the same for the zip and `build-macos.yml` for the archive for the Mac. Only when all have passed, a last job publishes `micfloat-<version>-x86_64-linux.tar.gz`, `micfloat_<version>_amd64.deb`, `micfloat-<version>-1.x86_64.rpm`, `micfloat-<version>-x86_64-windows.zip`, `micfloat-<version>-aarch64-macos.tar.gz` and `SHA256SUMS`, which lists the five. It is the only job that may write.
- The names of the archive and of `SHA256SUMS` are in `env:` at the top of `release.yml` and at the top of `install.sh`. The names of the packages are in `packaging/linux/build-packages.sh`: the workflow asks it with `--names <version>`.
- The name of the zip is in `env:` at the top of `build-windows.yml` and at the top of `install.ps1`.
- The name of the archive for the Mac is in `env:` at the top of `build-macos.yml` and at the top of `install.sh`. That workflow lets the program need only libraries from `/usr/lib` and `/System/Library/Frameworks`.
- The release 1.0.0-rc3 was the first with the builds for Windows and macOS: all five files and `SHA256SUMS` are out.
- The glibc of the runner that builds the release is written as `MIN_GLIBC` in `install.sh` and in the dependencies of both packages.
- `.github/workflows/test.yml` runs `cargo test` on Linux, Windows and macOS on pull requests that change the code, and calls `build-windows.yml` and `build-macos.yml`: their artifacts `micfloat-<version>-x86_64-windows` and `micfloat-<version>-aarch64-macos` are there to try on a real computer, kept for 30 days.
- `build-windows.yml` holds the list of the DLLs that the program may need, all parts of Windows. A new one has to be a part of Windows 10 too.
- A new shared library that the program needs on Linux goes into five places: the README, `package_hint` in `install.sh`, the list of known libraries in `release.yml`, the apt packages of both workflows, and the dependencies of both packages at the top of `packaging/linux/build-packages.sh`.
- `THIRD-PARTY-LICENSES.txt` holds the licences of what is inside the program and goes into the archive and both packages. `python3 packaging/third-party-licences.py` writes it: run it after every change of `Cargo.lock`, or both workflows fail. The C++ libraries inside sherpa-onnx are listed by hand in that script: look at them again when sherpa-onnx gets a new version.

### The packages

`sh packaging/linux/build-packages.sh <version> <program> <folder>` builds the .deb with `dpkg-deb` and the .rpm with `rpmbuild`. Only the release workflow runs it; `install.sh` stays the way that works on every Linux.

- A package holds the program as `/usr/bin/micfloat`, the desktop file, the icon, the licence and `THIRD-PARTY-LICENSES.txt`. It has no scripts: nothing of a package runs on the user's PC, and nothing looks into a home folder. `uninstall.sh` removes what a package leaves in a home folder.
- The dependencies are written by hand at the top of the script. The .deb names packages. The .rpm names libraries, such as `libasound.so.2()(64bit)`, because Fedora and openSUSE call their packages differently. What only one kind of desktop loads is recommended, not needed.
- The file that starts the helper at login names the program that opened the Settings window last, as that window writes it again (`watch` in `src/helper/remote.rs`). So it follows a user who changes from `install.sh` to a package or back. A copy from `install.sh` wins over a package in the app menu: both scripts say so when they see `/usr/bin/micfloat`.
- Inside a package the version `1.1.0-rc1` is `1.1.0~rc1`, which dpkg and rpm put before `1.1.0`. The file names keep the hyphen: GitHub does not keep a tilde in the name of a release file.
- The workflow installs the .deb on the runner, reads the .rpm there, and installs each package in a container of Debian 12, Ubuntu 24.04, Fedora and openSUSE Tumbleweed, without what it only recommends: the program has to answer `helper status` there.
- The script and the package steps of the workflow were written on a PC without `dpkg-deb` and `rpmbuild`, and ran there only with stand-ins for these tools. The release 1.0.0-rc3 was the first where they ran with the real tools.

## Writing

Texts in the app, messages, comments and docs use short sentences in simple English, with British spelling (colour, licence). A message on stderr starts with `micfloat: `.
