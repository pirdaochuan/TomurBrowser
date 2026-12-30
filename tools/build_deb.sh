#!/bin/bash
# 构建 Linux amd64 DEB 安装包（路径基于本仓库，可在任意机器运行）
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
D="$ROOT/.debbuild/tomurbrowser_1.0.0_amd64"
BIN="$ROOT/desktop/target/x86_64-unknown-linux-gnu/release/tomurbrowser"
OUT="${1:-$ROOT/dist/托木尔浏览器_1.0.0_amd64.deb}"

[ -x "$BIN" ] || { echo "缺少 Linux 可执行文件，请先 cargo build --release"; exit 1; }
rm -rf "$ROOT/.debbuild"; mkdir -p "$D" "$ROOT/dist"
cp -a "$ROOT/packaging/deb/." "$D/"
mkdir -p "$D/usr/lib/tomurbrowser" "$D/usr/bin" "$D/usr/share/icons/hicolor/scalable/apps"
install -m 0755 "$BIN" "$D/usr/lib/tomurbrowser/tomurbrowser"
ln -sfn ../lib/tomurbrowser/tomurbrowser "$D/usr/bin/tomurbrowser"
install -m 0644 "$ROOT/desktop/icon.svg" "$D/usr/share/icons/hicolor/scalable/apps/tomurbrowser.svg"
sed "s/DATE_PLACEHOLDER/$(date -R)/" "$ROOT/packaging/deb/changelog.Debian" \
  > "$D/usr/share/doc/tomurbrowser/changelog.Debian"
gzip -9n -f "$D/usr/share/doc/tomurbrowser/changelog.Debian"
# 多尺寸图标（需 cairosvg：pip3 install cairosvg）
python3 - "$ROOT" "$D" <<'PY'
import sys, os
try:
    import cairosvg
except ImportError:
    print("未安装 cairosvg，跳过位图图标（SVG 图标仍可用）"); sys.exit(0)
root, d = sys.argv[1], sys.argv[2]
for s in (16,24,32,48,64,128,256,512):
    out = f"{d}/usr/share/icons/hicolor/{s}x{s}/apps"
    os.makedirs(out, exist_ok=True)
    cairosvg.svg2png(url=f"{root}/desktop/icon.svg", write_to=f"{out}/tomurbrowser.png",
                     output_width=s, output_height=s)
PY
find "$D" -type d -exec chmod 0755 {} +
find "$D/usr" -type f -exec chmod 0644 {} +
chmod 0755 "$D/usr/lib/tomurbrowser/tomurbrowser" "$D/DEBIAN/postinst" "$D/DEBIAN/postrm"
INSTALLED_KB=$(du -sk --exclude=DEBIAN "$D" | cut -f1)
sed -i "s/^Installed-Size:.*/Installed-Size: $INSTALLED_KB/" "$D/DEBIAN/control"
dpkg-deb --root-owner-group -Zxz -z6 --build "$D" "$OUT"
echo "成品: $OUT"; ls -la "$OUT"
