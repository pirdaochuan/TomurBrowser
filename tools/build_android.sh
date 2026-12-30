#!/bin/bash
# 构建并签名 Android 安装包（包名 com.tomurbrowser.browser）
# 发布用签名密钥不公开：缺失时自动生成本地密钥。自行构建的包与官方发行版签名不同，
# 覆盖安装官方包前需先卸载。
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
: "${ANDROID_HOME:?请设置 ANDROID_HOME 指向 Android SDK}"
BT="$ANDROID_HOME/build-tools/35.0.0"
GRADLE="${GRADLE_BIN:-gradle}"
KS="$ROOT/tools/local-release.jks"
KSPASS="${TOMUR_KS_PASS:-tomurbrowser}"

if [ ! -f "$KS" ]; then
  echo "生成本地签名密钥: $KS"
  keytool -genkeypair -v -keystore "$KS" -storepass "$KSPASS" -keypass "$KSPASS" \
    -alias tomurbrowser -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Tomur Browser, OU=Local Build, O=Tomur Browser Project, C=CN"
fi

cd "$ROOT/android"
"$GRADLE" :app:assembleRelease --no-daemon
APK=app/build/outputs/apk/release/app-release-unsigned.apk
mkdir -p "$ROOT/dist"
"$BT/zipalign" -f -p 4 "$APK" app/build/outputs/apk/release/app-release-aligned.apk
"$BT/apksigner" sign --ks "$KS" --ks-pass "pass:$KSPASS" --key-pass "pass:$KSPASS" \
  --ks-key-alias tomurbrowser \
  --out "$ROOT/dist/托木尔浏览器.apk" app/build/outputs/apk/release/app-release-aligned.apk
"$BT/apksigner" verify "$ROOT/dist/托木尔浏览器.apk"
echo "成品: $ROOT/dist/托木尔浏览器.apk"
