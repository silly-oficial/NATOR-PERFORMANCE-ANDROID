#!/usr/bin/env bash
set -euo pipefail

sdk_root=${1:?Informe o diretório do SDK Android}
mkdir -p "$sdk_root"
sdk_root=$(cd "$sdk_root" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

install_component() {
    local archive=$1 checksum=$2 destination=$3
    if [[ -d "$sdk_root/$destination" ]]; then
        return
    fi
    curl --fail --silent --show-error --location --retry 3 \
        --output "$scratch/$archive" "https://dl.google.com/android/repository/$archive"
    printf '%s  %s\n' "$checksum" "$scratch/$archive" | sha1sum --check -
    mkdir "$scratch/unpacked"
    unzip -q "$scratch/$archive" -d "$scratch/unpacked"
    mkdir -p "$(dirname "$sdk_root/$destination")"
    mv "$scratch/unpacked"/* "$sdk_root/$destination"
    rmdir "$scratch/unpacked"
    rm "$scratch/$archive"
}

# Checksums from Google's Android SDK repository2-1.xml metadata.
install_component platform-34-ext12_r01.zip ba80ccbcc29b29f25ac926a08c0b2777f0bce842 platforms/android-34
install_component build-tools_r35_linux.zip 2cfaa0bbb2336e9ec18ed3ecea84fa2e2af607bc build-tools/35.0.0
install_component android-ndk-r27c-linux.zip 090e8083a715fdb1a3e402d0763c388abb03fb4e ndk/27.2.12479018
