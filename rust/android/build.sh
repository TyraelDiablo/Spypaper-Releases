#!/usr/bin/env bash
# APK'yı Android SDK'nın kendi araçlarıyla derler (Gradle ve kitaplık yok).
# Kullanım: build.sh ABI PROGRAM ÇIKTI.apk     ör. build.sh arm64-v8a target/.../spypaper-headless Spypaper.apk
# ANDROID_KEY (base64 anahtar deposu, parolası ANDROID_KEY_PASS) verilmezse geçici bir anahtarla imzalar: o zaman
# yeni sürüm eskisinin üstüne kurulmaz, eskisini kaldırmak gerekir.
set -euo pipefail
abi=$1 program=$(realpath "$2") out=$(realpath -m "$3")
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:?Android SDK klasörü}
tools=$(ls -d "$sdk"/build-tools/* | grep -v -- -rc | sort -V | tail -n 1)
jar=$(ls "$sdk"/platforms/android-*/android.jar | grep -E 'android-[0-9]+/' | sort -V | tail -n 1)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../Cargo.toml | head -n 1)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT

cp -r res "$t/res"
mkdir -p "$t/res/drawable-xxxhdpi" "$t/classes" "$t/apk/lib/$abi"
cp ../crates/desktop/icons/icon.png "$t/res/drawable-xxxhdpi/logo.png"
python3 strings.py "$t/res"
"$tools/aapt2" compile --dir "$t/res" -o "$t/res.zip"
"$tools/aapt2" link -I "$jar" --manifest AndroidManifest.xml --java "$t/gen" --min-sdk-version 26 --target-sdk-version 34 \
    --version-code "${VERSION_CODE:-1}" --version-name "$version" -o "$t/app.apk" "$t/res.zip"
find src "$t/gen" -name '*.java' -print0 | xargs -0 javac -Xlint:all,-deprecation,-options,-classfile -Werror --release 11 -encoding UTF-8 -cp "$jar" -d "$t/classes"
find "$t/classes" -name '*.class' -print0 | xargs -0 "$tools/d8" --release --min-api 26 --lib "$jar" --output "$t/apk"
cp "$program" "$t/apk/lib/$abi/libspypaper.so"
(cd "$t/apk" && zip -q -r "$t/app.apk" .)
"$tools/zipalign" -f -p 4 "$t/app.apk" "$t/aligned.apk"

key=$t/key.jks pass=${ANDROID_KEY_PASS:-spypaper}
if [ -n "${ANDROID_KEY:-}" ]; then
  base64 -d <<< "$ANDROID_KEY" > "$key"
else
  echo "ANDROID_KEY yok: geçici anahtarla imzalanıyor" >&2
  keytool -genkeypair -keystore "$key" -storepass "$pass" -alias spypaper -keyalg RSA -keysize 3072 -validity 10000 -dname CN=Spypaper 2> /dev/null
fi
"$tools/apksigner" sign --ks "$key" --ks-pass "pass:$pass" --out "$out" "$t/aligned.apk"
"$tools/apksigner" verify --min-sdk-version 26 "$out"
ls -l "$out"
