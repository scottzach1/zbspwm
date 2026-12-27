#!/usr/bin/env bash
# Builds the package in a new Arch container, as root there. The result goes to the
# directory OUT. Usage: packaging/build.sh OUT
# PKGBUILD sets the variables.
# shellcheck disable=SC1091,SC2154
set -euo pipefail
out=$(realpath "$1")
cd "$(dirname "$0")"

# The image may be older than the keys of the packages.
pacman -Sy --noconfirm archlinux-keyring
pacman -Su --noconfirm --needed base-devel
source ./PKGBUILD
pacman -S --noconfirm --needed --asdeps "${depends[@]}" "${makedepends[@]}"
# makepkg refuses to run as root.
useradd --create-home builder
install -d -o builder /home/builder/package
install -o builder PKGBUILD /home/builder/package
cd /home/builder/package
runuser -u builder -- env PKGEXT=.pkg.tar.zst PACKAGER="Zac Scott <me@zaci.dev>" makepkg --noconfirm
cp "$pkgname-$pkgver-$pkgrel-x86_64.pkg.tar.zst" "$out/$pkgname-x86_64.pkg.tar.zst"
