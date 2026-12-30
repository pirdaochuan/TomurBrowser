#!/bin/bash
# 从 Gitee 发行版附件取回渲染内核二进制（单个 76–86 MB，超过 Gitee 单文件 50 MB 上限，故不进 git）
# 用法：bash tools/fetch_assets.sh [tag]      默认 tag=v2.4.0
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAG="${1:-${TOMUR_TAG:-v2.4.0}}"

# 从 git remote 推断 Gitee 用户名；也可用 GITEE_OWNER 环境变量覆盖
OWNER="${GITEE_OWNER:-}"
if [ -z "$OWNER" ]; then
  URL="$(git -C "$ROOT" config --get remote.origin.url || true)"
  OWNER="$(printf '%s' "$URL" | sed -E 's#^.*gitee\.com[:/]##; s#/.*$##; s#\.git$##')"
fi
[ -n "$OWNER" ] || { echo "无法确定 Gitee 用户名，请设置 GITEE_OWNER=<你的用户名>"; exit 1; }
BASE="https://gitee.com/$OWNER/TomurBrowser/releases/download/$TAG"
echo "下载源: $BASE"

TMP="$ROOT/.assets-download"; mkdir -p "$TMP"
fetch() {  # fetch <文件名> <目标路径>
  local name="$1" dst="$2"
  if [ -f "$dst" ]; then echo "已存在，跳过: $dst"; return; fi
  echo "↓ $name"
  curl -fL --retry 3 --connect-timeout 20 -o "$TMP/$name" "$BASE/$name"
  mkdir -p "$(dirname "$dst")"
  mv "$TMP/$name" "$dst"
}

fetch engine-windows-x64.zip   "$ROOT/desktop/engine.zip"
fetch engine-linux-x64.zip     "$ROOT/desktop/engine-linux.zip"
fetch engine-android-arm64.zip "$TMP/engine-android-arm64.zip"
fetch engine-android-x86_64.zip "$TMP/engine-android-x86_64.zip"

# 校验（清单只含四个内核包）
verify() {  # verify <实际文件> <清单中的名字>
  local want got
  want="$(awk -v n="$2" '$2==n{print $1}' "$ROOT/tools/assets.sha256")"
  got="$(sha256sum "$1" | cut -d' ' -f1)"
  if [ "$want" = "$got" ]; then echo "校验通过: $2"; else echo "校验失败: $2（请删除后重新下载）"; exit 1; fi
}
if command -v sha256sum >/dev/null; then
  verify "$ROOT/desktop/engine.zip"            engine-windows-x64.zip
  verify "$ROOT/desktop/engine-linux.zip"      engine-linux-x64.zip
  verify "$TMP/engine-android-arm64.zip"       engine-android-arm64.zip
  verify "$TMP/engine-android-x86_64.zip"      engine-android-x86_64.zip
fi

unzip -o -q "$TMP/engine-android-arm64.zip"  -d "$ROOT/android/app/src/main/jniLibs/arm64-v8a"
unzip -o -q "$TMP/engine-android-x86_64.zip" -d "$ROOT/android/app/src/main/jniLibs/x86_64"
chmod 0755 "$ROOT"/android/app/src/main/jniLibs/*/libtomur_*.so
rm -rf "$TMP"
echo "内核资产就位，可以开始构建（见 README「从源码构建」）"
