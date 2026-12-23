#!/bin/sh
# Installs MicFloat for the current user. It needs no sudo.
#
#   From an unpacked release archive:   sh install.sh
#   From anywhere, with one line:
#     curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/install.sh | sh
#
# Options: sh install.sh --help

set -eu

# ---------------------------------------------------------------------------
# Names. The release workflow builds the same file names: see "env:" at the
# top of .github/workflows/release.yml. Change both together.
# ---------------------------------------------------------------------------
REPO="zougari47/micfloat"
PROGRAM="micfloat"
APP_ID="com.alpha.micfloat"
# A release holds micfloat-<version>-x86_64-linux.tar.gz and SHA256SUMS.
TARGET="x86_64-linux"
CHECKSUMS="SHA256SUMS"
# The oldest C library that a released program runs on. The release is built
# on Ubuntu 22.04, which has this one.
MIN_GLIBC="2.35"
# What the app was called before version 1.0.0.
OLD_PROGRAM="micfloat-native"
OLD_APP_ID="com.alpha.micfloat.native"

say() { printf '%s\n' "$*"; }
warn() { printf 'Warning: %s\n' "$*" >&2; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<EOF
Installs MicFloat for you (no sudo): the program goes to ~/.local/bin and
MicFloat appears in the app menu. Your settings and speech models are never
touched.

Usage: sh install.sh [options] [version]

  version         install this release, for example 1.0.0, instead of the
                  latest one (only when the script downloads the program)
  --prefix DIR    put the program in DIR/bin (default: ~/.local)
  --force         install even if this desktop is not supported yet
  --remove-old    remove an older install named $OLD_PROGRAM without asking
  -h, --help      show this text

The same as variables: MICFLOAT_VERSION, MICFLOAT_PREFIX, MICFLOAT_FORCE=1.
EOF
}

# ---------------------------------------------------------------------------
# Which desktops work. This is the one place to change when GNOME and X11 are
# supported.
#
# The pill needs Wayland with the layer-shell protocol. X11 has no Wayland,
# and GNOME's Wayland has no layer-shell.
#
# Sets DESKTOP_STATE to "ok", to "unknown" (no desktop is seen from here), or
# to "unsupported" with the reason in DESKTOP_REASON.
# ---------------------------------------------------------------------------
check_desktop() {
    DESKTOP_STATE=ok
    DESKTOP_REASON=""
    session=${XDG_SESSION_TYPE:-}
    desktop=$(printf '%s' "${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-}}" | tr '[:lower:]' '[:upper:]')

    if [ -z "${WAYLAND_DISPLAY:-}" ] && [ "$session" != wayland ]; then
        if [ -n "${DISPLAY:-}" ] || [ "$session" = x11 ]; then
            DESKTOP_STATE=unsupported
            DESKTOP_REASON="This desktop session uses X11. MicFloat does not work on X11 yet: it needs a Wayland session."
        else
            DESKTOP_STATE=unknown
        fi
        return 0
    fi
    case $desktop in
        *GNOME*)
            DESKTOP_STATE=unsupported
            DESKTOP_REASON="This desktop is GNOME. MicFloat does not work on GNOME yet: its pill needs a part of Wayland (layer-shell) that GNOME does not have."
            ;;
    esac
    return 0
}

require_supported_desktop() {
    check_desktop
    case $DESKTOP_STATE in
        ok) ;;
        unknown)
            warn "Could not see a desktop from here. MicFloat needs a Wayland desktop such as KDE Plasma 6."
            ;;
        unsupported)
            if [ "$FORCE" = 1 ]; then
                warn "$DESKTOP_REASON"
                warn "Installing anyway, because you asked with --force."
            else
                printf 'Error: %s\n' "$DESKTOP_REASON" >&2
                say "Works now: KDE Plasma 6 on Wayland. Hyprland, Sway and other wlroots desktops should work." >&2
                say "To install anyway, run the installer again with --force." >&2
                exit 1
            fi
            ;;
    esac
}

# ---------------------------------------------------------------------------
# The machine
# ---------------------------------------------------------------------------
check_system() {
    system=$(uname -s)
    [ "$system" = Linux ] || die "MicFloat works on Linux only for now. This system is $system."
    machine=$(uname -m)
    case $machine in
        x86_64 | amd64) ;;
        *) die "MicFloat is built for 64-bit Intel and AMD PCs (x86_64) only for now. This PC is $machine." ;;
    esac
    [ -n "${HOME:-}" ] || die "HOME is not set, so there is no place to install to."
    if [ "$(id -u)" = 0 ] && [ "$FORCE" != 1 ]; then
        die "Do not run this as root or with sudo: MicFloat installs into your own home folder. (--force installs it for root.)"
    fi
}

# A released program needs a C library that is new enough.
check_glibc() {
    found=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
    case $found in
        "glibc "*) found=${found#glibc } ;;
        *) return 0 ;; # Not known here: the library check decides.
    esac
    major=${found%%.*}
    minor=${found#*.}
    minor=${minor%%.*}
    min_major=${MIN_GLIBC%%.*}
    min_minor=${MIN_GLIBC#*.}
    case $major$minor in
        *[!0-9]* | "") return 0 ;;
    esac
    if [ "$major" -lt "$min_major" ] || { [ "$major" -eq "$min_major" ] && [ "$minor" -lt "$min_minor" ]; }; then
        die "This system is too old for MicFloat: it has glibc $found and MicFloat needs $MIN_GLIBC or newer (Ubuntu 22.04, Debian 12, Fedora 36 or newer)."
    fi
}

# The name of the package that holds a library, on the common systems.
package_hint() {
    case $1 in
        libasound.so.2) say "Debian/Ubuntu: libasound2 (libasound2t64 on newer ones), Fedora: alsa-lib, Arch: alsa-lib" ;;
        libdbus-1.so.3) say "Debian/Ubuntu: libdbus-1-3, Fedora: dbus-libs, Arch: dbus" ;;
        libstdc++.so.6) say "Debian/Ubuntu: libstdc++6, Fedora: libstdc++, Arch: gcc-libs" ;;
        libgcc_s.so.1) say "Debian/Ubuntu: libgcc-s1, Fedora: libgcc, Arch: gcc-libs" ;;
        libwayland-client.so.0) say "Debian/Ubuntu: libwayland-client0, Fedora: libwayland-client, Arch: wayland" ;;
        libxkbcommon.so.0) say "Debian/Ubuntu: libxkbcommon0, Fedora: libxkbcommon, Arch: libxkbcommon" ;;
        *) say "look for it in your package manager" ;;
    esac
}

# Stops if a shared library that the program needs is not on this PC.
check_libraries() {
    if ! command -v ldd >/dev/null 2>&1; then
        warn "Could not check the libraries MicFloat needs (no ldd on this PC)."
        return 0
    fi
    report=$(ldd "$1" 2>&1 || true)
    case $report in
        *"not a dynamic executable"* | *"not a valid dynamic program"*)
            die "The program file is damaged or not made for this PC."
            ;;
    esac
    if printf '%s\n' "$report" | grep -q "version .GLIBC_.* not found"; then
        die "This system is too old for MicFloat: it needs glibc $MIN_GLIBC or newer (Ubuntu 22.04, Debian 12, Fedora 36 or newer)."
    fi
    if printf '%s\n' "$report" | grep -q "version .* not found"; then
        die "This system's C++ library is too old for MicFloat (it needs the one of Ubuntu 22.04, Debian 12, Fedora 36 or newer)."
    fi
    missing=$(printf '%s\n' "$report" | sed -n 's/^[[:space:]]*\([^[:space:]]*\) => not found.*$/\1/p' | sort -u)
    if [ -n "$missing" ]; then
        printf 'Error: This PC does not have a library that MicFloat needs:\n' >&2
        for library in $missing; do
            printf '  %s  (%s)\n' "$library" "$(package_hint "$library")" >&2
        done
        printf 'Install it, then run the installer again. Nothing was installed.\n' >&2
        exit 1
    fi

    # These two are loaded when the program starts, so ldd does not list them.
    # Every Wayland desktop has them; this only warns.
    listed=$(ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null || true)
    if [ -n "$listed" ]; then
        for library in libwayland-client.so.0 libxkbcommon.so.0; do
            case $listed in
                *"$library"*) ;;
                *) warn "Could not find $library, which MicFloat needs to start ($(package_hint "$library"))." ;;
            esac
        done
    fi
}

# ---------------------------------------------------------------------------
# Where things go
# ---------------------------------------------------------------------------
# An XDG directory: the variable if it holds a full path, else the default.
xdg_dir() {
    case $1 in
        /*) say "$1" ;;
        *) say "$2" ;;
    esac
}

set_paths() {
    PREFIX=${PREFIX:-$HOME/.local}
    case $PREFIX in
        /*) ;;
        *) die "The folder given with --prefix has to be a full path, like /home/you/.local." ;;
    esac
    BIN_DIR="$PREFIX/bin"
    BIN="$BIN_DIR/$PROGRAM"
    DATA_HOME=$(xdg_dir "${XDG_DATA_HOME:-}" "$HOME/.local/share")
    CONFIG_HOME=$(xdg_dir "${XDG_CONFIG_HOME:-}" "$HOME/.config")
    APPS_DIR="$DATA_HOME/applications"
    DESKTOP_FILE="$APPS_DIR/$APP_ID.desktop"
    AUTOSTART_DIR="$CONFIG_HOME/autostart"
}

# ---------------------------------------------------------------------------
# Getting the files
# ---------------------------------------------------------------------------
WORK=""
NEW_BIN=""
NEW_DESKTOP=""
cleanup() {
    [ -z "$WORK" ] || rm -rf "$WORK"
    [ -z "$NEW_BIN" ] || rm -f "$NEW_BIN"
    [ -z "$NEW_DESKTOP" ] || rm -f "$NEW_DESKTOP"
}

# The folder of this script, or nothing when the script is read from a pipe.
script_dir() {
    case $0 in
        *.sh)
            if [ -f "$0" ]; then
                (CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
            fi
            ;;
    esac
    return 0
}

# Downloads $1 to the file $2. Only https, unless a test gave another address.
fetch() {
    if command -v curl >/dev/null 2>&1; then
        if [ -n "${MICFLOAT_BASE_URL:-}" ]; then
            curl -fsSL -o "$2" "$1"
        else
            curl --proto '=https' --tlsv1.2 -fsSL --retry 2 -o "$2" "$1"
        fi
    elif command -v wget >/dev/null 2>&1; then
        if [ -n "${MICFLOAT_BASE_URL:-}" ]; then
            wget -q -O "$2" "$1"
        else
            wget -q --https-only -O "$2" "$1"
        fi
    else
        die "This PC has neither curl nor wget, so nothing can be downloaded. Install one of them and try again."
    fi
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        die "This PC has neither sha256sum nor shasum, so the download cannot be checked."
    fi
}

# Downloads a release, checks it, unpacks it and sets SRC_DIR and VERSION.
download_release() {
    # MICFLOAT_BASE_URL is for tests: a copy of the release pages elsewhere.
    base=${MICFLOAT_BASE_URL:-https://github.com/$REPO/releases}
    if [ -n "$VERSION" ]; then
        from="$base/download/v$VERSION"
        wanted="MicFloat $VERSION"
    else
        from="$base/latest/download"
        wanted="the latest MicFloat"
    fi
    [ -z "${MICFLOAT_BASE_URL:-}" ] || say "Test address for downloads: $base"
    WORK=$(mktemp -d "${TMPDIR:-/tmp}/micfloat-install.XXXXXX")

    say "Looking for $wanted ..."
    fetch "$from/$CHECKSUMS" "$WORK/$CHECKSUMS" ||
        die "Could not download $from/$CHECKSUMS. Check your internet connection, and that this release exists."
    # The checksum file names the archive, and so tells the version.
    archive=$(sed -n 's/^[0-9a-fA-F]\{64\}[[:space:]]\{1,\}\*\{0,1\}\('"$PROGRAM"'-[0-9A-Za-z.+_-]*-'"$TARGET"'\.tar\.gz\)$/\1/p' "$WORK/$CHECKSUMS" | head -n 1)
    [ -n "$archive" ] || die "This release has no download for this kind of PC ($TARGET)."
    expected=$(awk -v name="$archive" '{ file = $2; sub(/^\*/, "", file); if (file == name) { print $1; exit } }' "$WORK/$CHECKSUMS" | tr 'A-F' 'a-f')
    found=${archive#"$PROGRAM"-}
    found=${found%-"$TARGET".tar.gz}
    if [ -n "$VERSION" ] && [ "$found" != "$VERSION" ]; then
        die "Asked for version $VERSION, but that release holds version $found."
    fi
    VERSION=$found

    say "Downloading MicFloat $VERSION ..."
    fetch "$from/$archive" "$WORK/$archive" || die "Could not download $from/$archive."
    actual=$(sha256_of "$WORK/$archive")
    if [ "$actual" != "$expected" ]; then
        printf 'Error: The download is damaged: its SHA-256 checksum is wrong.\n' >&2
        printf '  expected: %s\n  got:      %s\n' "$expected" "$actual" >&2
        printf 'Nothing was installed. Try again in a moment.\n' >&2
        exit 1
    fi
    say "The download is whole (SHA-256 checked)."

    mkdir "$WORK/unpacked"
    tar -xzf "$WORK/$archive" -C "$WORK/unpacked" || die "Could not unpack the download."
    SRC_DIR="$WORK/unpacked/${archive%.tar.gz}"
    if [ ! -f "$SRC_DIR/$PROGRAM" ] || [ ! -f "$SRC_DIR/$APP_ID.desktop" ]; then
        die "The download does not hold what it should. Nothing was installed."
    fi
}

# Sets SRC_PROGRAM and SRC_DESKTOP: the files next to this script, or a
# download.
find_files() {
    here=$(script_dir)
    if [ -n "$here" ] && [ -f "$here/$PROGRAM" ] && [ -f "$here/$APP_ID.desktop" ]; then
        # An unpacked release archive.
        [ -z "$VERSION" ] || warn "Installing the files next to this script. The version you asked for ($VERSION) is not used."
        VERSION=""
        case ${here##*/} in
            "$PROGRAM"-*-"$TARGET")
                VERSION=${here##*/"$PROGRAM"-}
                VERSION=${VERSION%-"$TARGET"}
                ;;
        esac
        check_glibc
        say "Installing the files next to this script."
        SRC_PROGRAM="$here/$PROGRAM"
        SRC_DESKTOP="$here/$APP_ID.desktop"
    elif [ -n "$here" ] && [ -f "$here/Cargo.toml" ] && [ -f "$here/packaging/linux/$APP_ID.desktop" ]; then
        # The source folder: the program that was built here.
        [ -f "$here/target/release/$PROGRAM" ] ||
            die "This is the source folder and the program is not built yet. Build it with 'cargo build --release', or use the one-line install from the README."
        VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/Cargo.toml" | head -n 1)
        say "Installing the program built in this folder (target/release/$PROGRAM)."
        SRC_PROGRAM="$here/target/release/$PROGRAM"
        SRC_DESKTOP="$here/packaging/linux/$APP_ID.desktop"
    else
        check_glibc
        download_release
        SRC_PROGRAM="$SRC_DIR/$PROGRAM"
        SRC_DESKTOP="$SRC_DIR/$APP_ID.desktop"
    fi
}

# ---------------------------------------------------------------------------
# Installing
# ---------------------------------------------------------------------------
helper_runs() {
    [ -x "$1" ] && "$1" helper status >/dev/null 2>&1
}

install_program() {
    [ ! -d "$BIN" ] || die "$BIN is a folder. Move it away and try again."
    mkdir -p "$BIN_DIR"
    if [ -f "$BIN" ] && cmp -s "$SRC_PROGRAM" "$BIN"; then
        chmod 755 "$BIN"
        say "Already up to date: $BIN"
        return 0
    fi
    replaced=0
    [ ! -f "$BIN" ] || replaced=1
    restart_helper=0
    if helper_runs "$BIN"; then
        restart_helper=1
    fi
    # A whole new file under another name, then one rename: at every moment
    # the program is either the old one or the new one.
    NEW_BIN="$BIN_DIR/.$PROGRAM.new.$$"
    cp "$SRC_PROGRAM" "$NEW_BIN"
    chmod 755 "$NEW_BIN"
    mv -f "$NEW_BIN" "$BIN"
    NEW_BIN=""
    if [ "$replaced" = 1 ]; then
        say "Replaced: $BIN"
    else
        say "Installed: $BIN"
    fi

    # A helper that was started from the old file cannot start a dictation
    # any more: it has to be started again, from the new file.
    if [ "$restart_helper" = 1 ]; then
        "$BIN" helper stop >/dev/null 2>&1 || true
        tries=0
        while helper_runs "$BIN" && [ "$tries" -lt 5 ]; do
            sleep 1
            tries=$((tries + 1))
        done
        if command -v setsid >/dev/null 2>&1; then
            setsid "$BIN" helper </dev/null >/dev/null 2>&1 &
            say "Started the shortcut helper again, with the new program."
        else
            say "Stopped the shortcut helper. Open MicFloat once to start it again."
        fi
    fi
}

# The program's place as one word of an Exec line of a desktop file.
exec_word() {
    case $1 in
        *[!A-Za-z0-9_+=:,./@-]*)
            # In quotes, with the escapes that the rules for desktop files ask for.
            printf '"%s"' "$(printf '%s' "$1" | sed -e 's/\\/\\\\\\\\/g' -e 's/["$`]/\\\\&/g' -e 's/%/%%/g')"
            ;;
        *) printf '%s' "$1" ;;
    esac
}

# The desktop file with the full path of the program in both Exec lines. The
# desktop portal ignores the file unless it finds the program.
install_desktop_file() {
    case $BIN in
        *'
'*) die "The path of the program has a line break in it. Choose another folder with --prefix." ;;
    esac
    word=$(exec_word "$BIN")
    mkdir -p "$APPS_DIR"
    NEW_DESKTOP="$APPS_DIR/.$APP_ID.new.$$"
    while IFS= read -r line || [ -n "$line" ]; do
        case $line in
            "Exec=$PROGRAM") printf 'Exec=%s\n' "$word" ;;
            "Exec=$PROGRAM "*) printf 'Exec=%s %s\n' "$word" "${line#Exec="$PROGRAM" }" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done <"$SRC_DESKTOP" >"$NEW_DESKTOP"
    grep -q "^Exec=" "$NEW_DESKTOP" || die "The desktop file next to the program is broken."
    chmod 644 "$NEW_DESKTOP"
    mv -f "$NEW_DESKTOP" "$DESKTOP_FILE"
    NEW_DESKTOP=""
    say "Installed: $DESKTOP_FILE"
}

# Without this, KDE can go on showing the menu as it was.
refresh_menu() {
    refreshed=0
    for tool in kbuildsycoca6 kbuildsycoca5; do
        if command -v "$tool" >/dev/null 2>&1 && "$tool" --noincremental >/dev/null 2>&1; then
            refreshed=1
        fi
    done
    if command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" >/dev/null 2>&1; then
        refreshed=1
    fi
    if [ "$refreshed" = 1 ]; then
        say "Refreshed the app menu."
    else
        say "Could not refresh the app menu. If MicFloat is not in the menu, log out and in again."
    fi
}

# ---------------------------------------------------------------------------
# An older install, from before the app was renamed
# ---------------------------------------------------------------------------
# Asks on the terminal, also when the script itself comes from a pipe. No
# terminal means no.
confirm() {
    if ! (: </dev/tty) 2>/dev/null; then
        return 1
    fi
    printf '%s [y/N] ' "$1" >/dev/tty
    answer=""
    read -r answer </dev/tty || true
    case $answer in
        [yY] | [yY][eE][sS]) return 0 ;;
        *) return 1 ;;
    esac
}

# How to run this installer again with one more option.
again_with() {
    if [ -n "$(script_dir)" ]; then
        say "sh $0 $1"
    else
        say "curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | sh -s -- $1"
    fi
}

old_install() {
    # Only in the user's own folders: that is where it was put by hand.
    old_bin=""
    for dir in "$BIN_DIR" "$HOME/.local/bin"; do
        if [ -z "$old_bin" ] && [ -f "$dir/$OLD_PROGRAM" ]; then
            old_bin="$dir/$OLD_PROGRAM"
        fi
    done
    old_desktop="$APPS_DIR/$OLD_APP_ID.desktop"
    old_autostart="$AUTOSTART_DIR/$OLD_APP_ID.helper.desktop"
    [ -f "$old_desktop" ] || old_desktop=""
    [ -f "$old_autostart" ] || old_autostart=""
    old_helper=0
    if [ -n "$old_bin" ] && helper_runs "$old_bin"; then
        old_helper=1
    fi
    if [ -z "$old_bin$old_desktop$old_autostart" ]; then
        return 0
    fi

    say ""
    say "Found an older install of MicFloat, from when it was called $OLD_PROGRAM:"
    [ -z "$old_bin" ] || say "  $old_bin"
    [ -z "$old_desktop" ] || say "  $old_desktop"
    [ -z "$old_autostart" ] || say "  $old_autostart"
    [ "$old_helper" = 0 ] || say "  and its shortcut helper is running"
    say "It is not needed any more, and the old and the new one would wait for the same key."

    if [ "$REMOVE_OLD" != 1 ] && ! confirm "Remove the old install now? Your settings and models stay."; then
        say "Left the old install in place. To remove it, run:"
        say "  $(again_with --remove-old)"
        return 0
    fi
    if [ "$old_helper" = 1 ]; then
        "$old_bin" helper stop >/dev/null 2>&1 || true
        say "Stopped the old shortcut helper."
    fi
    for old in "$old_bin" "$old_desktop" "$old_autostart"; do
        if [ -n "$old" ]; then
            rm -f "$old"
            say "Removed: $old"
        fi
    done
    say "Your settings and models were not touched: the new MicFloat uses them."
    say "Open MicFloat once so that the shortcut key works again. The desktop sees the"
    say "renamed app as a new one, so it may ask again about the key and about pasting."
}

check_path() {
    case ":${PATH:-}:" in
        *":$BIN_DIR:"*) ;;
        *)
            say ""
            warn "$BIN_DIR is not on your PATH, so a terminal does not find the command '$PROGRAM'."
            say "MicFloat works from the app menu all the same. For the terminal, add this line" >&2
            say "to ~/.profile (or ~/.bashrc, ~/.zshrc), then open a new terminal:" >&2
            say "  export PATH=\"$BIN_DIR:\$PATH\"" >&2
            ;;
    esac
}

main() {
    VERSION=${MICFLOAT_VERSION:-}
    PREFIX=${MICFLOAT_PREFIX:-}
    FORCE=${MICFLOAT_FORCE:-0}
    REMOVE_OLD=0
    while [ $# -gt 0 ]; do
        case $1 in
            --force) FORCE=1 ;;
            --remove-old) REMOVE_OLD=1 ;;
            --prefix)
                [ $# -ge 2 ] || die "--prefix needs a folder."
                PREFIX=$2
                shift
                ;;
            --prefix=*) PREFIX=${1#--prefix=} ;;
            -h | --help)
                usage
                exit 0
                ;;
            -*) die "Unknown option: $1 (see --help)" ;;
            *) VERSION=$1 ;;
        esac
        shift
    done
    VERSION=${VERSION#v}
    case $VERSION in
        *[!0-9A-Za-z.+_-]*) die "This does not look like a version: $VERSION (an example: 1.0.0)" ;;
    esac

    say "MicFloat installer"
    check_system
    require_supported_desktop
    set_paths
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM

    find_files
    check_libraries "$SRC_PROGRAM"
    install_program
    install_desktop_file
    old_install
    refresh_menu
    check_path

    say ""
    say "MicFloat${VERSION:+ $VERSION} is installed."
    say "Next: open MicFloat from the app menu, choose a model, then hold Meta+M and speak."
}

# Nothing runs before the whole script has arrived.
main "$@"
