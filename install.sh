#!/bin/sh
# Installs MicFloat for the current user, on Linux or on a Mac. It needs no
# sudo.
#
#   From an unpacked release archive:   sh install.sh
#   From anywhere, with one line:
#     curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/install.sh | sh
#
# Options: sh install.sh --help

set -eu

# ---------------------------------------------------------------------------
# Names. The release workflow builds the same file names: see "env:" at the
# top of .github/workflows/release.yml, and of build-macos.yml for the Mac.
# Change both together.
# ---------------------------------------------------------------------------
REPO="zougari47/micfloat"
PROGRAM="micfloat"
APP_ID="com.alpha.micfloat"
# A release holds micfloat-<version>-x86_64-linux.tar.gz and SHA256SUMS. It
# also holds a .deb and a .rpm, which this script does not use. The archive
# for the Mac is micfloat-<version>-aarch64-macos.tar.gz.
TARGET="x86_64-linux"
MAC_TARGET="aarch64-macos"
CHECKSUMS="SHA256SUMS"
# The app for the Mac, and the program inside it.
MAC_APP="MicFloat.app"
MAC_PROGRAM="Contents/MacOS/micfloat"
# The oldest C library that a released program runs on. The release is built
# on Ubuntu 22.04, which has this one.
MIN_GLIBC="2.35"
# The oldest macOS that the app runs on, as its Info.plist says too.
MIN_MACOS="11"

say() { printf '%s\n' "$*"; }
warn() { printf 'Warning: %s\n' "$*" >&2; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<EOF
Installs MicFloat for you (no sudo): the program goes to ~/.local/bin and
MicFloat appears in the app menu. On a Mac, MicFloat.app goes to
~/Applications, and ~/.local/bin gets the command micfloat. Your settings and
speech models are never touched.

Usage: sh install.sh [options] [version]

  version         install this release, for example 1.0.0, instead of the
                  latest one (only when the script downloads the program)
  --prefix DIR    put the program in DIR/bin (default: ~/.local), on a Mac
                  also the app in DIR/Applications
  --force         install for root as well
  -h, --help      show this text

The same as variables: MICFLOAT_VERSION, MICFLOAT_PREFIX, MICFLOAT_FORCE=1.
EOF
}

# ---------------------------------------------------------------------------
# Which desktops work, and what each of them needs. This is the one place
# that knows.
#
# The pill is a layer-shell surface on a Wayland desktop that has layer-shell
# (KDE Plasma, Hyprland, Sway). Elsewhere it is an X11 window: in an X11
# session, and through XWayland on GNOME, whose Wayland has no layer-shell.
# The program finds this out itself when it starts (src/linux/desktop.rs).
# Here the user is only told early what is missing.
#
# Sets DESKTOP_KIND to "wayland", "gnome", "x11" or "unknown" (no desktop is
# seen from here).
# ---------------------------------------------------------------------------
check_desktop() {
    session=${XDG_SESSION_TYPE:-}
    desktop=$(printf '%s' "${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-}}" | tr '[:lower:]' '[:upper:]')

    if [ -z "${WAYLAND_DISPLAY:-}" ] && [ "$session" != wayland ]; then
        if [ -n "${DISPLAY:-}" ] || [ "$session" = x11 ]; then
            DESKTOP_KIND=x11
        else
            DESKTOP_KIND=unknown
        fi
        return 0
    fi
    case $desktop in
        *GNOME*) DESKTOP_KIND=gnome ;;
        *) DESKTOP_KIND=wayland ;;
    esac
    return 0
}

# Says what this desktop lacks. Nothing stops the install: the program works
# with less, and says itself what it cannot do.
tell_about_desktop() {
    check_desktop
    case $DESKTOP_KIND in
        wayland) ;;
        gnome)
            say "This desktop is GNOME: MicFloat shows its pill through XWayland here."
            if ! command -v Xwayland >/dev/null 2>&1; then
                warn "Could not find Xwayland, which the pill needs on GNOME (Debian/Ubuntu: xwayland, Fedora: xorg-x11-server-Xwayland, Arch: xorg-xwayland)."
            elif [ -z "${DISPLAY:-}" ]; then
                warn "XWayland does not seem to be on in this session (DISPLAY is not set). The pill needs it on GNOME."
            fi
            ;;
        x11)
            say "This is an X11 session: MicFloat uses X11 for its pill, the clipboard and the keys."
            ;;
        unknown)
            warn "Could not see a desktop from here. MicFloat needs a desktop session, Wayland or X11."
            ;;
    esac
}

# ---------------------------------------------------------------------------
# The machine
# ---------------------------------------------------------------------------
check_system() {
    SYSTEM=$(uname -s)
    machine=$(uname -m)
    case $SYSTEM in
        Linux)
            case $machine in
                x86_64 | amd64) ;;
                *) die "MicFloat is built for 64-bit Intel and AMD PCs (x86_64) only for now. This PC is $machine." ;;
            esac
            ;;
        Darwin) check_mac ;;
        *) die "This script installs MicFloat on Linux and on a Mac only. This system is $SYSTEM." ;;
    esac
    [ -n "${HOME:-}" ] || die "HOME is not set, so there is no place to install to."
    if [ "$(id -u)" = 0 ] && [ "$FORCE" != 1 ]; then
        die "Do not run this as root or with sudo: MicFloat installs into your own home folder. (--force installs it for root.)"
    fi
}

check_mac() {
    TARGET=$MAC_TARGET
    # A terminal that runs under Rosetta is told x86_64 on Apple Silicon too.
    if [ "$machine" != arm64 ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" != 1 ]; then
        die "MicFloat is built for Macs with Apple Silicon (M1 or newer) only. This Mac has an Intel processor."
    fi
    macos=$(sw_vers -productVersion)
    major=${macos%%.*}
    case $major in
        *[!0-9]* | "") die "Could not find out which macOS this is." ;;
    esac
    [ "$major" -ge "$MIN_MACOS" ] || die "MicFloat needs macOS $MIN_MACOS or newer. This is macOS $macos."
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
        libX11.so.6) say "Debian/Ubuntu: libx11-6, Fedora: libX11, Arch: libx11" ;;
        libX11-xcb.so.1) say "Debian/Ubuntu: libx11-xcb1, Fedora: libX11-xcb, Arch: libx11" ;;
        libxcb.so.1) say "Debian/Ubuntu: libxcb1, Fedora: libxcb, Arch: libxcb" ;;
        libXcursor.so.1) say "Debian/Ubuntu: libxcursor1, Fedora: libXcursor, Arch: libxcursor" ;;
        libXi.so.6) say "Debian/Ubuntu: libxi6, Fedora: libXi, Arch: libxi" ;;
        libxkbcommon-x11.so.0) say "Debian/Ubuntu: libxkbcommon-x11-0, Fedora: libxkbcommon-x11, Arch: libxkbcommon-x11" ;;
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

    # These are loaded while the program runs, so ldd does not list them.
    # Every desktop of the kind has them; this only warns. In an X11 session
    # only the windows of the program need them, not the pill.
    case $DESKTOP_KIND in
        x11)
            loaded="libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libXcursor.so.1 libXi.so.6 libxkbcommon.so.0 libxkbcommon-x11.so.0"
            needed_for="needs for its Settings window"
            ;;
        *)
            loaded="libwayland-client.so.0 libxkbcommon.so.0"
            needed_for="needs to start"
            ;;
    esac
    listed=$(ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null || true)
    if [ -n "$listed" ]; then
        for library in $loaded; do
            case $listed in
                *"$library"*) ;;
                *) warn "Could not find $library, which MicFloat $needed_for ($(package_hint "$library"))." ;;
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
        *) die "The folder given with --prefix has to be a full path, like $HOME/.local." ;;
    esac
    BIN_DIR="$PREFIX/bin"
    if [ "$SYSTEM" = Darwin ]; then
        COMMAND="$BIN_DIR/$PROGRAM"
        APPS_DIR="$PREFIX/Applications"
        [ "$PREFIX" != "$HOME/.local" ] || APPS_DIR="$HOME/Applications"
        APP="$APPS_DIR/$MAC_APP"
        BIN="$APP/$MAC_PROGRAM"
        return 0
    fi
    BIN="$BIN_DIR/$PROGRAM"
    DATA_HOME=$(xdg_dir "${XDG_DATA_HOME:-}" "$HOME/.local/share")
    APPS_DIR="$DATA_HOME/applications"
    DESKTOP_FILE="$APPS_DIR/$APP_ID.desktop"
    ICONS_DIR="$DATA_HOME/icons/hicolor/scalable/apps"
    ICON_FILE="$ICONS_DIR/$APP_ID.svg"
}

# ---------------------------------------------------------------------------
# Getting the files
# ---------------------------------------------------------------------------
WORK=""
NEW_BIN=""
NEW_DESKTOP=""
NEW_ICON=""
NEW_APP=""
OLD_APP=""
cleanup() {
    # An update of the app on a Mac that was stopped half way.
    if [ -n "$OLD_APP" ] && [ -e "$OLD_APP" ]; then
        if [ -e "$APP" ]; then rm -rf "$OLD_APP"; else mv "$OLD_APP" "$APP"; fi
    fi
    [ -z "$NEW_APP" ] || rm -rf "$NEW_APP"
    [ -z "$WORK" ] || rm -rf "$WORK"
    [ -z "$NEW_BIN" ] || rm -f "$NEW_BIN"
    [ -z "$NEW_DESKTOP" ] || rm -f "$NEW_DESKTOP"
    [ -z "$NEW_ICON" ] || rm -f "$NEW_ICON"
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
    # The checksum file names the archive, and so tells the version. It has
    # a line for each of the two packages as well.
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
    if [ "$SYSTEM" = Darwin ]; then
        set -- "$MAC_APP/$MAC_PROGRAM"
    else
        set -- "$PROGRAM" "$APP_ID.desktop" "$APP_ID.svg"
    fi
    for file in "$@"; do
        [ -f "$SRC_DIR/$file" ] || die "The download does not hold what it should. Nothing was installed."
    done
}

# The version in the name of an unpacked release archive.
version_of_folder() {
    case ${1##*/} in
        "$PROGRAM"-*-"$TARGET")
            found=${1##*/"$PROGRAM"-}
            say "${found%-"$TARGET"}"
            ;;
    esac
    return 0
}

version_of_source() {
    sed -n 's/^version = "\(.*\)"$/\1/p' "$1/Cargo.toml" | head -n 1
}

NOT_BUILT="This is the source folder and the program is not built yet. Build it with 'cargo build --release', or use the one-line install from the README."

# Sets SRC_PROGRAM, SRC_DESKTOP and SRC_ICON: the files next to this script, or a
# download.
find_files() {
    here=$(script_dir)
    if [ -n "$here" ] && [ -f "$here/$PROGRAM" ] && [ -f "$here/$APP_ID.desktop" ] && [ -f "$here/$APP_ID.svg" ]; then
        # An unpacked release archive.
        [ -z "$VERSION" ] || warn "Installing the files next to this script. The version you asked for ($VERSION) is not used."
        VERSION=$(version_of_folder "$here")
        check_glibc
        say "Installing the files next to this script."
        SRC_PROGRAM="$here/$PROGRAM"
        SRC_DESKTOP="$here/$APP_ID.desktop"
        SRC_ICON="$here/$APP_ID.svg"
    elif [ -n "$here" ] && [ -f "$here/Cargo.toml" ] && [ -f "$here/packaging/linux/$APP_ID.desktop" ]; then
        # The source folder: the program that was built here.
        [ -f "$here/target/release/$PROGRAM" ] || die "$NOT_BUILT"
        VERSION=$(version_of_source "$here")
        say "Installing the program built in this folder (target/release/$PROGRAM)."
        SRC_PROGRAM="$here/target/release/$PROGRAM"
        SRC_DESKTOP="$here/packaging/linux/$APP_ID.desktop"
        SRC_ICON="$here/assets/logo/micfloat.svg"
    else
        check_glibc
        download_release
        SRC_PROGRAM="$SRC_DIR/$PROGRAM"
        SRC_DESKTOP="$SRC_DIR/$APP_ID.desktop"
        SRC_ICON="$SRC_DIR/$APP_ID.svg"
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

    # A helper that was started from the old file is still the old version:
    # it is started again, from the new file.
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

# The logo. The desktop file asks for it by the name of the app.
install_icon() {
    mkdir -p "$ICONS_DIR"
    NEW_ICON="$ICONS_DIR/.$APP_ID.new.$$"
    cp "$SRC_ICON" "$NEW_ICON"
    chmod 644 "$NEW_ICON"
    mv -f "$NEW_ICON" "$ICON_FILE"
    NEW_ICON=""
    say "Installed: $ICON_FILE"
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

# A .deb or .rpm package puts MicFloat into /usr/bin, with an entry of its
# own in the app menu. The entry in the home folder wins over that one, so
# the user would go on with this copy while the package gets its updates.
tell_about_package() {
    packaged="/usr/bin/$PROGRAM"
    if [ "$BIN" != "$packaged" ] && [ -x "$packaged" ]; then
        say ""
        warn "MicFloat is on this PC twice now: $packaged is there too, most likely from a package (.deb or .rpm)."
        say "The app menu starts the one that was installed just now. Keep only one of the two:" >&2
        say "remove the package with your package manager, or remove this one with uninstall.sh." >&2
    fi
}

# ---------------------------------------------------------------------------
# The Mac. "open" starts the helper as the app, so that macOS counts its
# permissions as those of MicFloat and not of the terminal. What a browser
# downloads has a mark, and macOS starts such an app only when the user has
# allowed it. The mark stays, and this script then starts nothing.
# ---------------------------------------------------------------------------
# Sets SRC_APP: the app next to this script, a built one, or a download.
find_app() {
    here=$(script_dir)
    if [ -n "$here" ] && [ -d "$here/$MAC_APP" ]; then
        [ -z "$VERSION" ] || warn "Installing the app next to this script. The version you asked for ($VERSION) is not used."
        VERSION=$(version_of_folder "$here")
        say "Installing the app next to this script."
        SRC_APP="$here/$MAC_APP"
    elif [ -n "$here" ] && [ -f "$here/Cargo.toml" ] && [ -f "$here/packaging/macos/build-app.sh" ]; then
        [ -f "$here/target/release/$PROGRAM" ] || die "$NOT_BUILT"
        VERSION=$(version_of_source "$here")
        say "Installing the program built in this folder (target/release/$PROGRAM)."
        WORK=$(mktemp -d "${TMPDIR:-/tmp}/micfloat-install.XXXXXX")
        sh "$here/packaging/macos/build-app.sh" "$here/target/release/$PROGRAM" "$VERSION" "$WORK" >/dev/null ||
            die "Could not make the app."
        SRC_APP="$WORK/$MAC_APP"
    else
        download_release
        SRC_APP="$SRC_DIR/$MAC_APP"
    fi
}

is_marked() {
    xattr -p com.apple.quarantine "$1" >/dev/null 2>&1
}

# Asks the program only if there is such a process: macOS may not have allowed
# the app yet, and would show its warning.
mac_helper_runs() {
    ps -xww -o args= | grep -q '/MicFloat\.app/Contents/MacOS/micfloat helper$' && helper_runs "$BIN"
}

stop_mac_helper() {
    "$BIN" helper stop >/dev/null 2>&1 || true
    tries=0
    while mac_helper_runs; do
        [ "$tries" -lt 10 ] || return 1
        sleep 1
        tries=$((tries + 1))
    done
}

start_mac_helper() {
    open -g -n "$APP" --args helper >/dev/null 2>&1 || return 1
    tries=0
    until mac_helper_runs; do
        [ "$tries" -lt 15 ] || return 1
        sleep 1
        tries=$((tries + 1))
    done
}

# Puts the old app back after an update that failed, and says why it failed.
undo_update() {
    if [ -e "$OLD_APP" ]; then
        if [ -e "$APP" ]; then
            "$BIN" helper stop >/dev/null 2>&1 || true
            mv "$APP" "$NEW_APP" || die "The update failed: $1 The new app is in place."
        fi
        mv "$OLD_APP" "$APP" || die "The update failed: $1 The old app could not be put back. Run the installer again."
    fi
    if [ "$had_helper" = 1 ]; then
        start_mac_helper || warn "The shortcut helper does not start. Open MicFloat to start it."
    fi
    die "The update failed: $1 The old app is in its place again."
}

install_app() {
    if [ -e "$APP" ] && [ ! -d "$APP" ]; then
        die "$APP is not an app. Move it away and try again."
    fi
    mkdir -p "$APPS_DIR"
    if [ -d "$APP" ] && diff -r "$SRC_APP" "$APP" >/dev/null 2>&1; then
        say "Already up to date: $APP"
        return 0
    fi
    # A whole new app under another name comes first. Until it has been
    # tried, the old one stays as it is.
    NEW_APP="$APPS_DIR/.MicFloat.new.$$"
    cp -R "$SRC_APP" "$NEW_APP" || die "Could not copy the app to $APPS_DIR. Nothing was installed."
    codesign --verify --strict "$NEW_APP" >/dev/null 2>&1 ||
        die "The app is damaged: its signature does not fit. Nothing was installed."
    if is_marked "$NEW_APP"; then
        MARKED=1
    else
        # No helper answers with 1.
        answer=0
        "$NEW_APP/$MAC_PROGRAM" helper status >/dev/null 2>&1 || answer=$?
        [ "$answer" -le 1 ] || die "The program does not run on this Mac. Nothing was installed."
    fi

    if [ ! -d "$APP" ]; then
        mv "$NEW_APP" "$APP"
        say "Installed: $APP"
        return 0
    fi
    had_helper=0
    if mac_helper_runs; then
        had_helper=1
        stop_mac_helper || die "The shortcut helper does not stop. Nothing was changed."
    fi
    # Both names are in one folder, so each step is one rename.
    OLD_APP="$APPS_DIR/.MicFloat.old.$$"
    mv "$APP" "$OLD_APP" ||
        undo_update "macOS did not let this terminal change the app (System Settings, Privacy & Security, App Management)."
    mv "$NEW_APP" "$APP" || undo_update "The new app could not be put in its place."
    if [ "$had_helper" = 1 ] && [ "$MARKED" = 0 ]; then
        start_mac_helper || undo_update "The new shortcut helper does not start."
    fi
    rm -rf "$OLD_APP"
    # The program notes that macOS has asked about Accessibility. For macOS
    # the new app is another one, so it may ask again.
    rm -f "$HOME/Library/Application Support/micfloat/paste-question"
    say "Replaced: $APP"
    if [ "$had_helper" = 1 ]; then
        if [ "$MARKED" = 0 ]; then
            say "Started the shortcut helper again, with the new program."
        else
            say "Stopped the shortcut helper. Open MicFloat once to start it again."
        fi
    fi
}

# The command for the terminal. Not a link: started through one, the program
# would not know that it belongs to the app. uninstall.sh knows the file by its
# second line.
install_command() {
    if [ -e "$COMMAND" ] || [ -L "$COMMAND" ]; then
        if [ ! -f "$COMMAND" ] || ! grep -q '^# Starts MicFloat\.app\.' "$COMMAND"; then
            warn "$COMMAND is there already and is not from this installer. It stays as it is."
            return 0
        fi
    fi
    mkdir -p "$BIN_DIR"
    NEW_BIN="$BIN_DIR/.$PROGRAM.new.$$"
    quoted=$(printf '%s' "$BIN" | sed "s/'/'\\\\''/g")
    {
        say '#!/bin/sh'
        say '# Starts MicFloat.app. The installer of MicFloat wrote this file.'
        say "exec '$quoted' \"\$@\""
    } >"$NEW_BIN"
    chmod 755 "$NEW_BIN"
    mv -f "$NEW_BIN" "$COMMAND"
    NEW_BIN=""
    say "Installed: $COMMAND"
    case ":${PATH:-}:" in
        *":$BIN_DIR:"*) ;;
        *)
            say "For the command '$PROGRAM' in a terminal, add this line to ~/.zshrc and open a new terminal:"
            say "  export PATH=\"$BIN_DIR:\$PATH\""
            ;;
    esac
}

install_on_mac() {
    MARKED=0
    find_app
    install_app
    install_command

    say ""
    say "MicFloat${VERSION:+ $VERSION} is installed."
    if [ "$MARKED" = 1 ]; then
        say "It came through a browser, and Apple does not know who made it, so macOS blocks it at first. If you trust it: open it, then allow it in System Settings, Privacy & Security, with \"Open Anyway\"."
    fi
    say "Next: open MicFloat from $APPS_DIR, choose a model, then hold Control+Option+M and speak."
    say "macOS asks whether MicFloat may use the microphone, and Accessibility, which it needs to paste. It may ask again after an update."
}

# ---------------------------------------------------------------------------
main() {
    VERSION=${MICFLOAT_VERSION:-}
    PREFIX=${MICFLOAT_PREFIX:-}
    FORCE=${MICFLOAT_FORCE:-0}
    while [ $# -gt 0 ]; do
        case $1 in
            --force) FORCE=1 ;;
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
    [ "$SYSTEM" = Darwin ] || tell_about_desktop
    set_paths
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM

    if [ "$SYSTEM" = Darwin ]; then
        install_on_mac
        return 0
    fi

    find_files
    check_libraries "$SRC_PROGRAM"
    install_program
    install_icon
    install_desktop_file
    refresh_menu
    check_path
    tell_about_package

    say ""
    say "MicFloat${VERSION:+ $VERSION} is installed."
    case $DESKTOP_KIND in
        x11) say "Next: open MicFloat from the app menu, choose a model, then hold Super+M and speak. \"X11 sessions\" in the README says how to take another key." ;;
        gnome) say "Next: open MicFloat from the app menu and choose a model. Its General page shows the key to hold while you speak, or how to give it one." ;;
        *) say "Next: open MicFloat from the app menu, choose a model, then hold Meta+M and speak." ;;
    esac
}

# Nothing runs before the whole script has arrived.
main "$@"
