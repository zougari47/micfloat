#!/bin/sh
# Removes MicFloat from the current user's home folder, on Linux or on a Mac.
# It needs no sudo.
# A MicFloat from a .deb or .rpm package is left to the package manager;
# what such a one left in the home folder is removed here as well.
#
#   sh uninstall.sh            keeps your settings and speech models
#   sh uninstall.sh --purge    removes them too
#
# Without the file:
#   curl -fsSL https://raw.githubusercontent.com/zougari47/micfloat/main/uninstall.sh | sh

set -eu

# The same names as in install.sh.
PROGRAM="micfloat"
APP_ID="com.alpha.micfloat"

say() { printf '%s\n' "$*"; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<EOF
Removes MicFloat: the program, its entry in the app menu and the file that
starts its shortcut helper when you log in. On a Mac: MicFloat.app, the
command micfloat, that file and the log.

Usage: sh uninstall.sh [options]

  --purge         also remove your settings, the Speechmatics key and the
                  downloaded speech models
  --prefix DIR    the program is in DIR/bin (default: ~/.local), on a Mac
                  the app is in DIR/Applications
  -h, --help      show this text

The same as a variable: MICFLOAT_PREFIX.
EOF
}

# An XDG directory: the variable if it holds a full path, else the default.
xdg_dir() {
    case $1 in
        /*) say "$1" ;;
        *) say "$2" ;;
    esac
}

REMOVED=0
remove_file() {
    if [ -f "$1" ] || [ -L "$1" ]; then
        rm -f "$1"
        say "Removed: $1"
        REMOVED=1
    fi
}

# Removes a folder of MicFloat's own. Refuses any other folder.
remove_dir() {
    case $1 in
        /*/micfloat) ;;
        *) die "Will not remove $1: it does not look like a folder of MicFloat." ;;
    esac
    if [ -d "$1" ]; then
        rm -rf "$1"
        say "Removed: $1  ($2)"
        REMOVED=1
    fi
}

keep_dir() {
    if [ -d "$1" ]; then
        say "Kept: $1  ($2)"
        KEPT=1
    fi
}

# Without this, KDE can go on showing the menu as it was.
refresh_menu() {
    for tool in kbuildsycoca6 kbuildsycoca5; do
        if command -v "$tool" >/dev/null 2>&1; then
            "$tool" --noincremental >/dev/null 2>&1 || true
        fi
    done
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
    fi
}

# Whether a program of the app runs that has a window: the Settings, or the
# pill of a dictation.
mac_window_is_open() {
    ps -xww -o args= | grep -Eq '/MicFloat\.app/Contents/MacOS/micfloat( settings.*)?$'
}

uninstall_on_mac() {
    APPS_DIR="$PREFIX/Applications"
    [ "$PREFIX" != "$HOME/.local" ] || APPS_DIR="$HOME/Applications"
    APP="$APPS_DIR/MicFloat.app"
    BIN="$APP/Contents/MacOS/$PROGRAM"
    COMMAND="$PREFIX/bin/$PROGRAM"
    DATA="$HOME/Library/Application Support/micfloat"

    say "MicFloat uninstaller"
    if mac_window_is_open; then
        die "MicFloat's window is still open. Please close it and try again. Nothing was removed."
    fi
    # Only if there is a helper: macOS may not have allowed the app yet, and
    # would show its warning.
    if ps -xww -o args= | grep -q '/MicFloat\.app/Contents/MacOS/micfloat helper$' && [ -x "$BIN" ]; then
        "$BIN" helper stop >/dev/null 2>&1 ||
            die "The shortcut helper does not stop. Nothing was removed."
        say "Stopped the shortcut helper."
    fi

    if [ -d "$APP" ]; then
        rm -rf "$APP"
        say "Removed: $APP"
        REMOVED=1
    fi
    if [ -f "$COMMAND" ] && grep -q '^# Starts MicFloat\.app\.' "$COMMAND"; then
        remove_file "$COMMAND"
    fi
    remove_file "$HOME/Library/LaunchAgents/$APP_ID.helper.plist"
    [ "$REMOVED" = 1 ] || say "MicFloat is not installed here: there is no $APP."
    remove_dir "$HOME/Library/Logs/micfloat" "log"

    KEPT=0
    if [ "$PURGE" = 1 ]; then
        remove_dir "$DATA" "settings, Speechmatics key and speech models"
    else
        # Locks and sockets, of no use without the program.
        rm -rf "$DATA/run"
        keep_dir "$DATA" "settings, Speechmatics key and speech models"
        [ "$KEPT" = 0 ] || say "To remove these too, run the uninstaller again with --purge."
    fi

    say ""
    if [ "$REMOVED" = 1 ]; then
        say "MicFloat is removed."
        say "If System Settings still lists it under Privacy & Security, you can take it off the lists there."
    else
        say "Nothing to remove."
    fi
}

main() {
    PREFIX=${MICFLOAT_PREFIX:-}
    PURGE=0
    while [ $# -gt 0 ]; do
        case $1 in
            --purge) PURGE=1 ;;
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
            *) die "Unknown option: $1 (see --help)" ;;
        esac
        shift
    done
    [ -n "${HOME:-}" ] || die "HOME is not set, so MicFloat cannot be found."
    PREFIX=${PREFIX:-$HOME/.local}
    case $PREFIX in
        /*) ;;
        *) die "The folder given with --prefix has to be a full path, like $HOME/.local." ;;
    esac
    if [ "$(uname -s)" = Darwin ]; then
        uninstall_on_mac
        return 0
    fi
    BIN="$PREFIX/bin/$PROGRAM"
    DATA_HOME=$(xdg_dir "${XDG_DATA_HOME:-}" "$HOME/.local/share")
    CONFIG_HOME=$(xdg_dir "${XDG_CONFIG_HOME:-}" "$HOME/.config")
    STATE_HOME=$(xdg_dir "${XDG_STATE_HOME:-}" "$HOME/.local/state")
    APPS_DIR="$DATA_HOME/applications"

    say "MicFloat uninstaller"

    # The helper waits in the background for the shortcut key.
    if [ -x "$BIN" ] && "$BIN" helper stop >/dev/null 2>&1; then
        say "Stopped the shortcut helper."
    fi

    remove_file "$BIN"
    remove_file "$APPS_DIR/$APP_ID.desktop"
    remove_file "$DATA_HOME/icons/hicolor/scalable/apps/$APP_ID.svg"
    remove_file "$CONFIG_HOME/autostart/$APP_ID.helper.desktop"
    if [ "$REMOVED" = 1 ]; then
        refresh_menu
        say "Refreshed the app menu."
    else
        say "MicFloat is not installed here: there is no $BIN."
    fi
    # The copy of a .deb or .rpm package is not in the home folder.
    packaged="/usr/bin/$PROGRAM"
    PACKAGE_STAYS=0
    if [ "$BIN" != "$packaged" ] && [ -x "$packaged" ]; then
        PACKAGE_STAYS=1
        say "Kept: $packaged  (from a package: your package manager removes it)"
        if [ "$REMOVED" = 1 ]; then
            say "Open MicFloat once, so that its shortcut helper starts again."
        fi
    fi

    KEPT=0
    if [ "$PURGE" = 1 ]; then
        remove_dir "$CONFIG_HOME/micfloat" "settings and Speechmatics key"
        remove_dir "$DATA_HOME/micfloat" "speech models"
        remove_dir "$STATE_HOME/micfloat" "what the desktop allowed"
    else
        keep_dir "$CONFIG_HOME/micfloat" "settings and Speechmatics key"
        keep_dir "$DATA_HOME/micfloat" "speech models"
        keep_dir "$STATE_HOME/micfloat" "what the desktop allowed"
        if [ "$KEPT" = 1 ]; then
            say "To remove these too, run the uninstaller again with --purge."
        fi
    fi

    say ""
    if [ "$REMOVED" = 1 ] && [ "$PACKAGE_STAYS" = 1 ]; then
        say "MicFloat is removed from your home folder. The package stays."
    elif [ "$REMOVED" = 1 ]; then
        say "MicFloat is removed."
    else
        say "Nothing to remove."
    fi
}

# Nothing runs before the whole script has arrived.
main "$@"
