#!/bin/sh
# Makes MicFloat.app out of a built program. It needs a Mac with the command
# line tools of Xcode.
#
#   build-app.sh <program> <version> <folder for the app> [signing identity]
set -eu

APP_ID=com.alpha.micfloat

fail() {
    echo "build-app.sh: $1" >&2
    exit 1
}

[ $# -eq 3 ] || [ $# -eq 4 ] || fail "usage: build-app.sh <program> <version> <folder> [identity]"
program=$1
version=$2
folder=$3
identity=${4:--}
[ -f "$program" ] || fail "there is no program $program"
# macOS wants numbers only, so 1.1.0-rc1 is 1.1.0 there.
number=${version%%-*}
case $number in
    "" | *[!0-9.]*) fail "$version is not a version" ;;
esac
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

# The linker has written into the program which macOS it needs.
oldest=$(vtool -show-build "$program" | awk '$1 == "minos" { print $2; exit }')
[ -n "$oldest" ] || fail "$program does not say which macOS it needs"

app=$folder/MicFloat.app
mkdir -p "$folder"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$program" "$app/Contents/MacOS/micfloat"
chmod 755 "$app/Contents/MacOS/micfloat"
cp "$here/micfloat.icns" "$root/LICENSE" "$root/THIRD-PARTY-LICENSES.txt" \
    "$app/Contents/Resources/"

# LSUIElement: no icon in the Dock and no menu bar, as the helper and the pill
# want none. The Settings window asks for both when it opens.
cat > "$app/Contents/Info.plist" << END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>MicFloat</string>
	<key>CFBundleExecutable</key>
	<string>micfloat</string>
	<key>CFBundleIconFile</key>
	<string>micfloat</string>
	<key>CFBundleIdentifier</key>
	<string>$APP_ID</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>MicFloat</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$number</string>
	<key>CFBundleVersion</key>
	<string>$number</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>LSMinimumSystemVersion</key>
	<string>$oldest</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSMicrophoneUsageDescription</key>
	<string>MicFloat listens while you dictate and turns your words into text.</string>
</dict>
</plist>
END

# Without an identity, an ad-hoc signature: it says that nothing has changed since, and not who made
# the app. Macs with Apple Silicon start nothing without one.
codesign --force --sign "$identity" --identifier "$APP_ID" "$app"
echo "$app"
