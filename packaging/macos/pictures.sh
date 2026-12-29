#!/bin/bash
# Takes pictures of the pill in its states and of every page of the Settings
# window, so that a person can look at them, and opens the app as Finder does.
# For the Mac of GitHub only: it changes the look of macOS, writes settings and
# starts the helper.
#
#   pictures.sh <MicFloat.app> <folder for the pictures>
set -euo pipefail

if [ -z "${GITHUB_ACTIONS:-}" ]; then
    echo "pictures.sh: this is for GitHub's machine only" >&2
    exit 1
fi
app=$(cd "$1" && pwd)
mkdir -p "$2"
folder=$(cd "$2" && pwd)
program=$app/Contents/MacOS/micfloat

take() {
    screencapture -x "$folder/$1.png"
}

# The Settings windows of this app, by the numbers of their processes.
windows() {
    pgrep -f "$program settings" || true
}

close_settings() {
    pkill -f "$program settings" || true
    sleep 1
}

front() {
    lsappinfo info -only name "$(lsappinfo front)"
}

look() {
    if [ "$1" = dark ]; then
        defaults write -g AppleInterfaceStyle Dark
    else
        defaults delete -g AppleInterfaceStyle 2> /dev/null || true
    fi
    sleep 1
}

trap 'look light; close_settings; "$program" helper stop || true' EXIT

sw_vers
system_profiler SPDisplaysDataType | grep -i -e resolution -e "looks like" || true

for look in light dark; do
    look $look
    # In the second round a Settings window has just been ended, and macOS
    # leaves the window of TextEdit grey: this picture shows it without a pill.
    # A user clicks on the window. Here `open` does it.
    take "before-pill-$look"
    open -a TextEdit
    sleep 2
    # The program names each state as it begins.
    "$program" pill 4 | while read -r state; do
        case $state in
            silence | speaking | working | copied | error)
                sleep 1.5
                take "pill-$look-$state"
                ;;
        esac
    done
    "$program" settings General &
    sleep 6
    for page in General Pill Models "My words" Online About; do
        # The window that is open turns the page.
        "$program" settings "$page"
        sleep 2
        take "settings-$look-${page// /-}"
    done
    echo "$look: in front is $(front)"
    close_settings
done

# A double click on the app: once with no helper, then again and again with a
# helper that was started in every way there is. The Settings have to open.
missing=0
double_click() {
    lsappinfo list | grep -A 6 '"MicFloat"' || true
    open "$app" || echo "$1: open failed"
    sleep 6
    take "$1"
    echo "$1: in front is $(front)"
    pgrep -lf "$program" || true
    if [ -z "$(windows)$(pgrep -f "$program\$")" ]; then
        echo "$1: NO SETTINGS WINDOW"
        log show --last 12s --style compact --predicate \
            'eventMessage CONTAINS[c] "micfloat"' | cut -c 1-300 | tail -n 25 || true
        missing=1
    fi
    pkill -f "$program\$" || true
    close_settings
}

stop_helper() {
    "$program" helper stop || true
    sleep 1
}

stop_helper
double_click opened
# The Settings window has started a helper, which stays.
double_click opened-again
stop_helper
"$program" helper 2> "$folder/helper.txt" &
sleep 3
double_click opened-with-helper
stop_helper
# As at login. The Settings window has written the file.
agent=~/Library/LaunchAgents/com.alpha.micfloat.helper.plist
launchctl bootstrap "gui/$(id -u)" "$agent" || true
sleep 3
double_click opened-after-login
launchctl bootout "gui/$(id -u)" "$agent" || true
exit $missing
