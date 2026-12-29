#!/bin/bash
# Tries install.sh and uninstall.sh on the archive of a release for the Mac.
# A web server on this Mac stands in for the release page. Only
# build-macos.yml runs it: "open" takes no other home folder, so this installs
# into the real one, and it wants a Mac that is thrown away.
#
#   try-installer.sh <micfloat-<version>-aarch64-macos.tar.gz>
set -euo pipefail

if [ -z "${GITHUB_ACTIONS:-}" ]; then
    echo "try-installer.sh: this is for GitHub's machine only" >&2
    exit 1
fi

target=aarch64-macos
root=$(cd "$(dirname "$0")/../.." && pwd)
archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
version=$(basename "$archive" ".tar.gz")
version=${version#micfloat-}
version=${version%-"$target"}
newer=99.0.0
try=$(mktemp -d "$RUNNER_TEMP/try installer.XXXXXX")
pages=$try/pages
mkdir -p "$pages" "$try/stubs"
site=http://127.0.0.1:8765

app=$HOME/Applications/MicFloat.app
command=$HOME/.local/bin/micfloat
data="$HOME/Library/Application Support/micfloat"
agent=$HOME/Library/LaunchAgents/com.alpha.micfloat.helper.plist

ok() { echo "  ok: $1"; }
fail() {
    echo "::error::Not so: $1"
    exit 1
}
check() {
    local what=$1
    shift
    "$@" || fail "$what"
    ok "$what"
}
no() { ! "$@"; }

# Runs a command as a Mac does that has only what came with it.
stock() {
    env -i HOME="$HOME" USER="$USER" TMPDIR="$TMPDIR" ${base:+MICFLOAT_BASE_URL="$base"} \
        PATH="${stubs:+$stubs:}/usr/bin:/bin:/usr/sbin:/sbin" "$@"
}
# install.sh through a pipe, from the page of this name.
one_line() {
    local base=$site/$1
    shift
    stock /bin/sh -s -- "$@" < "$root/install.sh"
}
version_of() { plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist"; }
is_version() { [ "$(version_of "$app")" = "${1%%-*}" ]; }
helpers() { pgrep -f "/MicFloat.app/Contents/MacOS/micfloat helper$" || true; }
state() {
    (cd "$app" && find . -type f -print0 | sort -z | xargs -0 shasum -a 256)
    echo "helper $(helpers)"
}
leftovers() { find "$HOME/Applications" "$HOME/.local/bin" "$TMPDIR" -maxdepth 1 \
    \( -name '.MicFloat*' -o -name '.micfloat*' -o -name 'micfloat-install*' \) | grep .; }
start_helper() {
    open -g -n "$1" --args helper
    for _ in 1 2 3 4 5 6 7 8 9 10; do
        ! "$1/Contents/MacOS/micfloat" helper status || return 0
        sleep 1
    done
    fail "the helper of $1 starts"
}
answers() {
    local answer=0
    "$@" || answer=$?
    [ "$answer" -le 1 ]
}

# The archive of the app in a folder, on the page of this name.
pack() {
    local place=$pages/$1/latest/download name=micfloat-$2-$target
    mkdir -p "$place" "$try/made/$1/$name"
    cp -R "$3" "$try/made/$1/$name/MicFloat.app"
    COPYFILE_DISABLE=1 tar -C "$try/made/$1" -czf "$place/$name.tar.gz" "$name"
    sums "$place" "$name.tar.gz"
}
sums() {
    (
        cd "$1"
        echo "$(printf '0%.0s' {1..64})  micfloat-$version-x86_64-linux.tar.gz"
        shasum -a 256 "$2"
    ) > "$1/SHA256SUMS"
}
# A release that has to be refused, with these words, while the app and its
# helper stay as they are.
refused() {
    local page=$1 words=$2 before said
    shift 2
    before=$(state)
    if said=$(one_line "$page" "$@" 2>&1); then
        echo "$said"
        fail "$page is refused"
    fi
    echo "$said"
    grep -qF "$words" <<< "$said" || fail "the message says: $words"
    [ "$(state)" = "$before" ] || fail "the installed app and its helper stay as they are"
    ok "refused, and the installed app and its helper stay as they are"
}

part() {
    echo "::endgroup::"
    echo "::group::$1"
}

echo "::group::Make the releases"
[ ! -e "$app" ] || fail "no MicFloat is installed here yet"
unpacked="$try/my folder/micfloat-$version-$target"
mkdir -p "$try/my folder"
tar -C "$try/my folder" -xzf "$archive"
real=$unpacked/MicFloat.app
for file in install.sh uninstall.sh LICENSE THIRD-PARTY-LICENSES.txt README.md; do
    check "the archive holds $file" test -f "$unpacked/$file"
done
check "the signature is whole after unpacking" codesign --verify --strict "$real"
"$root/packaging/macos/build-app.sh" "$real/Contents/MacOS/micfloat" "$newer" "$try/newer" > /dev/null

mkdir -p "$pages/good/latest/download" "$pages/good/download/v$version"
cp "$archive" "$pages/good/latest/download/"
sums "$pages/good/latest/download" "$(basename "$archive")"
cp "$pages/good/latest/download/"* "$pages/good/download/v$version/"
pack newer "$newer" "$try/newer/MicFloat.app"

pack wrong-sum "$newer" "$try/newer/MicFloat.app"
printf x >> "$pages/wrong-sum/latest/download/micfloat-$newer-$target.tar.gz"
# Half an archive, with the sum of the half.
pack broken "$newer" "$try/newer/MicFloat.app"
file=$pages/broken/latest/download/micfloat-$newer-$target.tar.gz
head -c 100000 "$file" > "$try/half"
mv "$try/half" "$file"
sums "$(dirname "$file")" "$(basename "$file")"
pack no-line "$newer" "$try/newer/MicFloat.app"
sed -i '' '/macos/d' "$pages/no-line/latest/download/SHA256SUMS"
pack no-sums "$newer" "$try/newer/MicFloat.app"
rm "$pages/no-sums/latest/download/SHA256SUMS"
pack no-archive "$newer" "$try/newer/MicFloat.app"
rm "$pages/no-archive/latest/download/"*.tar.gz
# Changed after it was signed.
cp -R "$try/newer/MicFloat.app" "$try/changed.app"
echo changed >> "$try/changed.app/Contents/Resources/LICENSE"
pack changed "$newer" "$try/changed.app"
# A program that starts, and has no helper.
echo 'int main(void) { return 1; }' > "$try/none.c"
cc -o "$try/none" "$try/none.c"
"$root/packaging/macos/build-app.sh" "$try/none" "$newer" "$try/none.d" > /dev/null
pack no-helper "$newer" "$try/none.d/MicFloat.app"
# A program that does not start at all.
echo 'int main(void) { return 3; }' > "$try/ends.c"
cc -o "$try/ends" "$try/ends.c"
"$root/packaging/macos/build-app.sh" "$try/ends" "$newer" "$try/ends.d" > /dev/null
pack ends "$newer" "$try/ends.d/MicFloat.app"

python3 -m http.server 8765 --bind 127.0.0.1 --directory "$pages" 2> "$try/server.txt" &
server=$!
trap 'kill "$server" || true; "$app/Contents/MacOS/micfloat" helper stop || true' EXIT
curl -fs --retry 20 --retry-connrefused --retry-delay 1 -o /dev/null "$site/"

part "Macs that it is not for"
stub() {
    printf '#!/bin/sh\n%s\n' "$2" > "$try/stubs/$1"
    chmod +x "$try/stubs/$1"
}
stub uname '[ "$1" = -m ] && echo x86_64 || echo Darwin'
stub sysctl 'echo 0'
said=$(stubs=$try/stubs one_line good 2>&1) && fail "an Intel Mac is refused"
echo "$said"
check "an Intel Mac is refused" grep -q "This Mac has an Intel processor" <<< "$said"
rm "$try/stubs/uname" "$try/stubs/sysctl"
stub sw_vers 'echo 10.15.7'
said=$(stubs=$try/stubs one_line good 2>&1) && fail "macOS 10.15 is refused"
echo "$said"
check "macOS 10.15 is refused" grep -q "needs macOS 11 or newer" <<< "$said"
rm "$try/stubs/sw_vers"
check "nothing was installed" test ! -e "$app"

part "From the unpacked archive, in a folder with a space"
stock /bin/sh "$unpacked/install.sh"
check "the app is there" is_version "$version"
check "its signature is whole" codesign --verify --strict "$app"
check "the command works" answers "$command" helper status
check "there is nothing left over" no leftovers
said=$(stock /bin/sh "$unpacked/install.sh")
check "a second time it is up to date" grep -q "Already up to date" <<< "$said"

part "The Settings, started with the command"
"$command" settings 2> "$try/settings.txt" &
window=$!
for _ in $(seq 20); do [ ! -f "$agent" ] || break; sleep 1; done
check "the start at login names the program in the app" grep -qF "<string>$app/Contents/MacOS/micfloat</string>" "$agent"
said=$(stock /bin/sh "$unpacked/uninstall.sh" 2>&1) && fail "uninstall.sh waits for the window"
check "uninstall.sh wants the window closed first" grep -q "window is still open" <<< "$said"
kill "$window"
wait "$window" || true
"$command" helper stop || true
sleep 2

part "For information: the Settings, started through a link"
rm "$agent"
ln -s "$app/Contents/MacOS/micfloat" "$try/link"
"$try/link" settings 2> /dev/null &
window=$!
for _ in $(seq 20); do [ ! -f "$agent" ] || break; sleep 1; done
grep "/link\|MacOS" "$agent" || true
kill "$window"
wait "$window" || true
"$command" helper stop || true
sleep 2
rm -f "$agent"

part "The one-line way, the latest and one version"
stock /bin/sh "$unpacked/uninstall.sh"
check "the app is gone" test ! -e "$app"
one_line good
check "the latest is installed" is_version "$version"
stock /bin/sh "$unpacked/uninstall.sh"
one_line good "v$version"
check "the version asked for is installed" is_version "$version"

part "In a terminal that runs under Rosetta"
stub uname '[ "$1" = -m ] && echo x86_64 || echo Darwin'
said=$(stubs=$try/stubs one_line good)
check "Apple Silicon is seen through x86_64" grep -q "Already up to date" <<< "$said"
rm "$try/stubs/uname"
if arch -x86_64 /usr/bin/true 2> /dev/null; then
    said=$(base=$site/good stock arch -x86_64 /bin/sh < "$root/install.sh")
    check "the same under the real Rosetta" grep -q "Already up to date" <<< "$said"
else
    echo "  NOT TESTED: Rosetta is not on this Mac"
fi

part "Releases that have to be refused, with a helper that runs"
start_helper "$app"
old=$(helpers)
check "one helper runs" test "$(wc -w <<< "$old")" -eq 1
refused wrong-sum "its SHA-256 checksum is wrong"
refused broken "Could not unpack the download"
refused no-line "has no download for this kind of PC"
refused no-sums "Could not download"
refused no-archive "Could not download"
refused not-there "that this release exists"
refused good "that this release exists" 12.3.4
refused changed "its signature does not fit"
refused ends "does not run on this Mac"
check "there is nothing left over" no leftovers

part "An update whose helper does not start"
said=$(one_line no-helper 2>&1) && fail "the update fails"
echo "$said"
check "it says so" grep -q "The old app is in its place again" <<< "$said"
check "the old app is back" is_version "$version"
check "its signature is whole" codesign --verify --strict "$app"
check "its helper runs again" "$command" helper status
check "there is nothing left over" no leftovers

part "An update with a helper that runs"
old=$(helpers)
touch "$data/paste-question"
one_line newer
check "the new app is in place" is_version "$newer"
check "its helper runs" "$command" helper status
new=$(helpers)
check "one helper runs, and it is a new one" test -n "$new" -a "$new" != "$old" -a "$(wc -w <<< "$new")" -eq 1
check "macOS may be asked about Accessibility again" test ! -e "$data/paste-question"
check "there is nothing left over" no leftovers

part "An app with the mark of a browser"
mkdir "$try/browser"
cp -R "$unpacked" "$try/browser/"
marked=$try/browser/$(basename "$unpacked")
xattr -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$marked/MicFloat.app"
said=$(stock /bin/sh "$marked/install.sh")
echo "$said"
check "it names the way of Apple" grep -q "Open Anyway" <<< "$said"
check "the mark stays" xattr -p com.apple.quarantine "$app"
check "the app is in place" is_version "$version"
check "no helper was started" test -z "$(helpers)"

part "Uninstall"
mkdir -p "$data/models/test" "$HOME/Library/LaunchAgents"
touch "$data/models/test/file" "$agent"
stock /bin/sh "$unpacked/uninstall.sh"
check "the app is gone" test ! -e "$app"
check "the command is gone" test ! -e "$command"
check "the start at login is gone" test ! -e "$agent"
check "the log is gone" test ! -e "$HOME/Library/Logs/micfloat"
check "the models stay" test -f "$data/models/test/file"
one_line good
start_helper "$app"
echo '# mine' > "$command"
stock /bin/sh "$unpacked/uninstall.sh" --purge
check "the helper has ended" test -z "$(helpers)"
check "the app is gone" test ! -e "$app"
check "settings and models are gone" test ! -e "$data"
check "a file of somebody else stays" grep -q mine "$command"
rm "$command"

part "Another folder, with a space"
other="$try/other place"
stock /bin/sh "$unpacked/install.sh" --prefix "$other"
check "the command works" answers "$other/bin/micfloat" helper status
start_helper "$other/Applications/MicFloat.app"
one_line newer --prefix "$other"
check "it was updated" test "$(version_of "$other/Applications/MicFloat.app")" = "$newer"
check "its helper runs" "$other/bin/micfloat" helper status
check "~/Applications has no MicFloat" test ! -e "$app"
stock /bin/sh "$unpacked/uninstall.sh" --prefix "$other"
check "the app is gone" test ! -e "$other/Applications/MicFloat.app"
check "the helper has ended" test -z "$(helpers)"

part "The real release page"
# That release is older than the version for macOS.
said=$(stock /bin/sh -s -- 1.0.0-rc2 < "$root/install.sh" 2>&1) && fail "a release without a file for the Mac is refused"
echo "$said"
check "a release without a file for the Mac is refused" grep -q "has no download for this kind of PC" <<< "$said"
check "nothing was installed" test ! -e "$app"
echo "::endgroup::"
echo "Every case has passed."
