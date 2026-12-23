# MicFloat

Speak, and the words are typed where you were working.

MicFloat is a dictation app for Linux. Hold a key, speak, let go: a small pill
on the screen shows that it listens, and the text is pasted into the app you
are using. Your voice is turned into text on your own computer.

## Install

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

## Uninstall

```sh
curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.sh | sh
```

Your settings, your Speechmatics key and the speech models stay. To remove
them too, put `-s -- --purge` after `sh`.

## Supported desktops

| Desktop | State |
|---|---|
| KDE Plasma 6 on Wayland | Tested |
| Hyprland and other wlroots desktops (Sway, ...) | Should work, not tested. Hold-to-speak needs the GlobalShortcuts portal |
| GNOME | Not yet |
| X11, with any desktop | Not yet |

MicFloat needs a 64-bit Intel or AMD PC (x86_64) and a system as new as Ubuntu
22.04, Debian 12 or Fedora 36 (glibc 2.35).

On a desktop without the GlobalShortcuts portal you can still dictate: in the
desktop's shortcut settings, give MicFloat's "Start dictation" (the command
`micfloat`) a key. Press it to start, and again when you are done.

## First steps

1. Open **MicFloat** from the app menu.
2. On the **Models** page, download a model. Moonshine base is the one to
   start with.
3. Click into any text field, hold **Meta+M**, speak, and let go. The text
   appears there.

The first time, the desktop asks you to allow the key and the pasting. The
other pages of MicFloat let you change the key, turn pasting off (the text is
then only copied), fix words that it keeps writing wrong, and change the look
of the pill.

## Models

| Model | Size | Licence | Made by |
|---|---|---|---|
| [Moonshine base](https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27) | 141 MB | MIT | Moonshine AI (Useful Sensors) |
| [Parakeet TDT 0.6B v2](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8) | 661 MB | CC-BY-4.0 | NVIDIA |

Both are for English. Moonshine base is fast and light. Parakeet is more
accurate and needs more memory and time. A model is downloaded from Hugging
Face only when you press Download, in the form made for sherpa-onnx, and is
kept in `~/.local/share/micfloat/models`.

## Offline by default

MicFloat works without the internet. It goes online only when you ask:

- to download a model, when you press Download;
- to turn speech into text with [Speechmatics](https://www.speechmatics.com/),
  if you choose **Online** on the Online page and add your own API key. Only
  then is your voice sent to Speechmatics.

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

## What it needs to run

These shared libraries. Most desktops have all of them already.

| Library | Debian and Ubuntu package |
|---|---|
| `libc.so.6`, `libm.so.6` (glibc 2.35 or newer) | `libc6` |
| `libstdc++.so.6` (the one of GCC 12 or newer) | `libstdc++6` |
| `libgcc_s.so.1` | `libgcc-s1` |
| `libasound.so.2` | `libasound2` (`libasound2t64` on newer systems) |
| `libdbus-1.so.3` | `libdbus-1-3` |
| `libwayland-client.so.0` | `libwayland-client0` |
| `libxkbcommon.so.0` | `libxkbcommon0` |

And from the desktop: the XDG desktop portal, with GlobalShortcuts for the key
and RemoteDesktop for pasting. Without the second one the text is copied, and
you paste it yourself.

The speech library and the voice detector are inside the program. No other
file is needed.

## Made with

- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) for speech recognition (Apache-2.0)
- [Silero VAD](https://github.com/snakers4/silero-vad) for telling speech from noise (MIT)
- [iced](https://iced.rs/) for the windows (MIT)

## Licence

[MIT](LICENSE)
