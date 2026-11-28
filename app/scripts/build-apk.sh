#!/bin/sh
# Builds the release APK; with --install (or `npm run build:apk --install`) also installs it on
# every connected Android device (or only $ANDROID_SERIAL) and opens the app.
set -e
INSTALL=""
for a in "$@"; do [ "$a" = "--install" ] && INSTALL=1; done
[ "$npm_config_install" = "true" ] && INSTALL=1

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk-amd64}"

tauri android build --apk

if [ -n "$INSTALL" ]; then
  ADB=$(command -v adb || echo "$ANDROID_HOME/platform-tools/adb")
  APK=$(ls -t src-tauri/gen/android/app/build/outputs/apk/*/release/*.apk | head -1)
  DEVICES=${ANDROID_SERIAL:-$("$ADB" devices | awk 'NR>1 && $2=="device" {print $1}')}
  [ -z "$DEVICES" ] && { echo "Tidak ada device Android terhubung (cek: adb devices)"; exit 1; }
  for d in $DEVICES; do
    echo "Installing $APK -> $d"
    if "$ADB" -s "$d" install -r "$APK"; then
      "$ADB" -s "$d" shell monkey -p app.simrelay -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1 || true
    else
      FAILED=1
      echo "Gagal install ke $d. Xiaomi/Redmi/POCO: Opsi pengembang -> aktifkan 'Instal via USB'"
      echo "(perlu login Mi Account) dan 'Debugging USB (Setelan keamanan)', lalu ketuk Instal di HP saat diminta."
    fi
  done
  [ -z "$FAILED" ] || exit 1
fi
