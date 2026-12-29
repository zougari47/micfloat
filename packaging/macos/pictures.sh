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

# A double click on the app, first with no helper and then with one.
"$program" helper stop || true
sleep 1
open "$app"
sleep 6
take opened
echo "opened: in front is $(front)"
pgrep -lf "$program" || true
osascript -e 'tell application "Finder" to activate' || true
pkill -f "$program\$" || true
close_settings
"$program" helper 2> "$folder/helper.txt" &
sleep 3
open "$app"
sleep 6
take opened-with-helper
echo "opened with a helper: in front is $(front)"
pgrep -lf "$program" || true
