#!/bin/sh
# Builds the .deb and the .rpm of MicFloat from a program that is built
# already. The release workflow runs this (.github/workflows/release.yml).
# So can anybody who has dpkg-deb and rpmbuild: on Debian and Ubuntu they
# come with the packages dpkg and rpm.
#
#   sh packaging/linux/build-packages.sh <version> <program> <folder>
#       builds both packages into the folder
#   sh packaging/linux/build-packages.sh --names <version>
#       only prints the names of the two files, as deb=... and rpm=...
#
# The version is the one of Cargo.toml, such as 1.0.0 or 1.1.0-rc1.
#
# A package holds the program, the desktop file, the icon, the licence, and
# the licences of what is inside the program. It has no scripts that run on the user's PC, and it holds no speech model.

set -eu
# The folders in a package are made here: they must be open to every user.
umask 022

# ---------------------------------------------------------------------------
# Names. The same as in install.sh and at the top of release.yml.
# ---------------------------------------------------------------------------
PROGRAM="micfloat"
APP_ID="com.alpha.micfloat"
HOMEPAGE="https://github.com/zougari47/micfloat"
MAINTAINER="Ahmed Zougari <zougari47@users.noreply.github.com>"
# The licences of what is inside the program, at the top of the source.
THIRD_PARTY="THIRD-PARTY-LICENSES.txt"
# Where a package puts the program. The desktop file names this path.
PACKAGED_BIN="/usr/bin/$PROGRAM"
# Where every desktop looks for the icons of apps.
ICONS_DIR="/usr/share/icons/hicolor/scalable/apps"
# The packages are for 64-bit Intel and AMD PCs, like the release archive.
DEB_ARCH="amd64"
RPM_ARCH="x86_64"
# Counts up when the same version is packed again in another way.
RPM_RELEASE="1"

SUMMARY="Dictation: hold a key, speak, and the text is pasted"
DESCRIPTION="MicFloat is a dictation app for the Linux desktop. Hold a key, speak,
let go: the text is pasted into the app you are using. Your voice is turned
into text on your own computer. A speech model is downloaded only when you
ask for one."

# ---------------------------------------------------------------------------
# What the program needs on the user's PC. "What it needs to run" in the
# README and package_hint in install.sh name the same libraries: change them
# together.
#
# Needed: the program does not start, or opens no window, without these.
# The release is built on Ubuntu 22.04, so it wants glibc 2.35 and the
# libstdc++ of GCC 12 (GLIBCXX_3.4.30) or newer. libm is a part of glibc.
# Ubuntu 24.04 and Debian 13 call the ALSA library libasound2t64. That name
# has to come first: on Ubuntu 24.04 apt takes liboss4-salsa-asound2 for
# libasound2, and the program does not start with it.
#
# Recommended: loaded while the program runs, and only one kind of desktop
# needs each: Wayland the first one, an X11 session the others.
#
# The .rpm asks for the libraries themselves and not for packages, because
# Fedora and openSUSE give different names to their packages. rpmbuild is
# not left to find them: it runs on Ubuntu here.
# ---------------------------------------------------------------------------
DEB_DEPENDS="libc6 (>= 2.35), libstdc++6 (>= 12), libgcc-s1, libasound2t64 | libasound2, libdbus-1-3, libxkbcommon0"
DEB_RECOMMENDS="libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon-x11-0"

RPM_REQUIRES="glibc >= 2.35
libstdc++.so.6(GLIBCXX_3.4.30)(64bit)
libgcc_s.so.1()(64bit)
libasound.so.2()(64bit)
libdbus-1.so.3()(64bit)
libxkbcommon.so.0()(64bit)"
RPM_RECOMMENDS="libwayland-client.so.0()(64bit)
libX11.so.6()(64bit)
libX11-xcb.so.1()(64bit)
libxcb.so.1()(64bit)
libXcursor.so.1()(64bit)
libXi.so.6()(64bit)
libxkbcommon-x11.so.0()(64bit)"

say() { printf '%s\n' "$*"; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<EOF
Builds the .deb and the .rpm of MicFloat. It needs dpkg-deb and rpmbuild.

Usage: sh build-packages.sh <version> <program> <folder>
       sh build-packages.sh --names <version>

  version    the version in Cargo.toml, for example 1.0.0 or 1.1.0-rc1
  program    the built program, for example target/release/$PROGRAM
  folder     where the two packages go
  --names    only print the names of the two files
EOF
}

# ---------------------------------------------------------------------------
# Versions and file names
# ---------------------------------------------------------------------------
# Sets PACKAGE_VERSION, DEB_FILE and RPM_FILE from the version of Cargo.toml.
#
# Inside a package the hyphen of a version such as 1.1.0-rc1 is a tilde:
# both dpkg and rpm then put 1.1.0~rc1 before 1.1.0. The file names keep
# the hyphen, because GitHub does not keep a tilde in the name of a release
# file.
set_names() {
    case $1 in
        "" | *[!0-9A-Za-z.-]*) die "This does not look like a version: '$1' (an example: 1.0.0)" ;;
    esac
    printf '%s\n' "$1" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?' ||
        die "The packages cannot be named after version $1. Write it like 1.0.0, 1.1.0-rc1 or 1.1.0-rc.1."
    case $1 in
        *-*) PACKAGE_VERSION="${1%%-*}~${1#*-}" ;;
        *) PACKAGE_VERSION=$1 ;;
    esac
    DEB_FILE="${PROGRAM}_$1_$DEB_ARCH.deb"
    RPM_FILE="$PROGRAM-$1-$RPM_RELEASE.$RPM_ARCH.rpm"
}

# ---------------------------------------------------------------------------
# The files of a package
# ---------------------------------------------------------------------------
WORK=""
cleanup() {
    [ -z "$WORK" ] || rm -rf "$WORK"
}

# Puts what both packages hold into the folder $1, which stands for "/" of
# the user's PC.
stage_files() {
    install -d -m 755 "$1/usr/bin" "$1/usr/share/applications"
    install -m 755 "$SRC_PROGRAM" "$1$PACKAGED_BIN"
    install -d -m 755 "$1$ICONS_DIR"
    install -m 644 "$SRC_ICON" "$1$ICONS_DIR/$APP_ID.svg"

    # The desktop portal ignores the desktop file unless it finds the
    # program, so both Exec lines get its full path, as in install.sh.
    staged_desktop="$1/usr/share/applications/$APP_ID.desktop"
    sed -e "s|^Exec=$PROGRAM\$|Exec=$PACKAGED_BIN|" \
        -e "s|^Exec=$PROGRAM |Exec=$PACKAGED_BIN |" \
        "$SRC_DESKTOP" >"$staged_desktop"
    chmod 644 "$staged_desktop"
    grep -q "^Exec=" "$staged_desktop" || die "$SRC_DESKTOP has no Exec line."
    if grep "^Exec=" "$staged_desktop" | grep -Eqv "^Exec=$PACKAGED_BIN( |\$)"; then
        die "An Exec line of $SRC_DESKTOP does not start $PROGRAM."
    fi
}

# ---------------------------------------------------------------------------
# The .deb
# ---------------------------------------------------------------------------
build_deb() {
    root="$WORK/deb"
    mkdir "$root"
    stage_files "$root"
    # Debian keeps the licence of a package in this file.
    install -d -m 755 "$root/usr/share/doc/$PROGRAM"
    install -m 644 "$SRC_LICENCE" "$root/usr/share/doc/$PROGRAM/copyright"
    install -m 644 "$SRC_THIRD_PARTY" "$root/usr/share/doc/$PROGRAM/$THIRD_PARTY"

    # The size is in KiB. Each further line of the description starts with
    # a space.
    size=$(du -sk "$root/usr" | cut -f 1)
    install -d -m 755 "$root/DEBIAN"
    cat >"$root/DEBIAN/control" <<EOF
Package: $PROGRAM
Version: $PACKAGE_VERSION
Architecture: $DEB_ARCH
Maintainer: $MAINTAINER
Installed-Size: $size
Depends: $DEB_DEPENDS
Recommends: $DEB_RECOMMENDS
Section: utils
Priority: optional
Homepage: $HOMEPAGE
Description: $SUMMARY
$(printf '%s\n' "$DESCRIPTION" | sed 's/^/ /')
EOF

    # Every file belongs to root. Every dpkg reads xz; not every one reads
    # the zstd that Ubuntu takes when it is not told.
    dpkg-deb --root-owner-group -Zxz --build "$root" "$OUT/$DEB_FILE"
}

# ---------------------------------------------------------------------------
# The .rpm
# ---------------------------------------------------------------------------
build_rpm() {
    root="$WORK/rpm"
    mkdir "$root"
    stage_files "$root"
    # Fedora and openSUSE keep the licence of a package in this folder.
    install -d -m 755 "$root/usr/share/licenses/$PROGRAM"
    install -m 644 "$SRC_LICENCE" "$root/usr/share/licenses/$PROGRAM/LICENSE"
    install -m 644 "$SRC_THIRD_PARTY" "$root/usr/share/licenses/$PROGRAM/$THIRD_PARTY"

    top="$WORK/rpmbuild"
    mkdir -p "$top/BUILD" "$top/BUILDROOT" "$top/RPMS" "$top/SOURCES" "$top/SPECS" "$top/SRPMS"
    spec="$top/SPECS/$PROGRAM.spec"
    # The first lines keep rpmbuild from changing the program: nothing is
    # stripped or compressed, and no links to its build id are added. The
    # program is only copied, so there is nothing to prepare or to build.
    cat >"$spec" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w6.xzdio

Name: $PROGRAM
Version: $PACKAGE_VERSION
Release: $RPM_RELEASE
Summary: $SUMMARY
License: MIT
URL: $HOMEPAGE
AutoReqProv: no
$(printf '%s\n' "$RPM_REQUIRES" | sed 's/^/Requires: /')
$(printf '%s\n' "$RPM_RECOMMENDS" | sed 's/^/Recommends: /')

%description
$DESCRIPTION

%install
cp -a "%{staged}/." "%{buildroot}/"

%files
%defattr(-,root,root,-)
$PACKAGED_BIN
/usr/share/applications/$APP_ID.desktop
$ICONS_DIR/$APP_ID.svg
%dir /usr/share/licenses/$PROGRAM
%license /usr/share/licenses/$PROGRAM/LICENSE
%license /usr/share/licenses/$PROGRAM/$THIRD_PARTY
EOF

    rpmbuild -bb --target "$RPM_ARCH" \
        --define "_topdir $top" \
        --define "staged $root" \
        "$spec"
    # rpmbuild names the file after the version inside the package.
    built=$(find "$top/RPMS" -type f -name '*.rpm')
    if [ -z "$built" ] || [ ! -f "$built" ]; then
        die "rpmbuild did not leave exactly one .rpm in $top/RPMS."
    fi
    mv "$built" "$OUT/$RPM_FILE"
}

main() {
    case ${1:-} in
        -h | --help)
            usage
            exit 0
            ;;
        --names)
            [ $# -eq 2 ] || die "--names needs a version (see --help)."
            set_names "$2"
            say "deb=$DEB_FILE"
            say "rpm=$RPM_FILE"
            exit 0
            ;;
        -*) die "Unknown option: $1 (see --help)" ;;
    esac
    [ $# -eq 3 ] || die "Give the version, the program and a folder for the packages (see --help)."
    set_names "$1"
    SRC_PROGRAM=$2
    [ -f "$SRC_PROGRAM" ] || die "There is no program at $SRC_PROGRAM. Build it with 'cargo build --release'."

    # The other files lie next to this script and at the top of the source.
    here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
    SRC_DESKTOP="$here/$APP_ID.desktop"
    SRC_ICON="$here/../../assets/logo/micfloat.svg"
    SRC_LICENCE="$here/../../LICENSE"
    SRC_THIRD_PARTY="$here/../../$THIRD_PARTY"
    [ -f "$SRC_DESKTOP" ] || die "There is no desktop file at $SRC_DESKTOP."
    [ -f "$SRC_ICON" ] || die "There is no icon at $SRC_ICON."
    [ -f "$SRC_LICENCE" ] || die "There is no licence at $SRC_LICENCE."
    [ -f "$SRC_THIRD_PARTY" ] || die "There is no list of licences at $SRC_THIRD_PARTY."

    for tool in dpkg-deb rpmbuild; do
        command -v "$tool" >/dev/null 2>&1 ||
            die "This PC has no $tool. On Debian and Ubuntu it comes with the packages dpkg and rpm."
    done

    mkdir -p "$3"
    OUT=$(CDPATH='' cd -- "$3" && pwd)
    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM
    WORK=$(mktemp -d "${TMPDIR:-/tmp}/micfloat-packages.XXXXXX")

    say "Building the packages of MicFloat $1 (version $PACKAGE_VERSION inside them)."
    build_deb
    build_rpm
    say "Built: $OUT/$DEB_FILE"
    say "Built: $OUT/$RPM_FILE"
}

main "$@"
