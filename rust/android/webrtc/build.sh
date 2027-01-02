#!/usr/bin/env bash
# Geyser'ın NetherNet (WebRTC) kitaplığını Android için derler: https://github.com/opencollab-incubator/libdatachannel-java
# Geyser'daki dosyalar bilgisayar Linux'u (glibc/musl) içindir, Termux'taki Java onları açamaz. Kaynak değiştirilmez.
# COMMIT, Geyser'ın gradle/libs.versions.toml dosyasındaki `libdatachannel` sürümünün tarihine denk gelen kayıttır;
# Geyser kitaplığı yenileyince burası da yenilenir (sonuçtaki surface.txt Geyser'dakiyle aynı olmalı).
# Kullanım: build.sh ÇIKTI_KLASÖRÜ     (Docker ve Java 17 gerekir)
set -euo pipefail
COMMIT=0167dc54ac4ae6437965cef679e1a3d5a6de76f8
here=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "$1")
t=$(mktemp -d)
git clone -q https://github.com/opencollab-incubator/libdatachannel-java "$t/src"
cd "$t/src"
git -c advice.detachedHead=false checkout -q "$COMMIT"
git submodule update -q --init --recursive
./gradlew --no-configuration-cache --console=plain packageNativeForAndroidArm64V8a packageNativeForAndroidX8664 \
  -Plibdatachannel.targets=android-arm64-v8a,android-x86_64 -Plibdatachannel.build-release-binaries=true
for abi in arm64-v8a x86_64; do
  so=$(find build -path "*android-$abi/native/libdatachannel-java.so" | head -n 1)
  mkdir -p "$out/$abi"
  "${STRIP:-strip}" --strip-unneeded -o "$out/$abi/libdatachannel-java.so" "$so"
  python3 "$here/surface.py" build/classes/java/main > "$out/$abi/surface.txt"
done
ls -l "$out"/*
