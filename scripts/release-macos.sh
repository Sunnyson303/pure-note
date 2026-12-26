#!/usr/bin/env bash
# 一条命令产出 macOS 发布物：通用 .app/.dmg、通用 pure-note-server、SHA256SUMS。
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
OUT="target/release-artifacts"
LIMIT_MB=20

rustup target add aarch64-apple-darwin x86_64-apple-darwin
if ! command -v cargo-tauri >/dev/null 2>&1; then
  cargo install tauri-cli --version "^2" --locked
fi

pnpm --dir web install --frozen-lockfile
pnpm --dir web build

(cd crates/desktop && cargo tauri build --target universal-apple-darwin --bundles app,dmg)

SERVER_DIR="$(mktemp -d)"
trap 'rm -rf "$SERVER_DIR"' EXIT
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release -p pure-note-server --target "$target"
done
mkdir -p "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal"
lipo -create \
  "target/aarch64-apple-darwin/release/pure-note-server" \
  "target/x86_64-apple-darwin/release/pure-note-server" \
  -output "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal/pure-note-server"
codesign --force --sign - "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal/pure-note-server"
cat > "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal/README.txt" <<'TXT'
pure-note-server：pure-note 的独立 HTTP 服务。

用法：./pure-note-server [--data <数据目录>] [--port <端口，默认 3210>] [--open]
默认数据目录 ~/PureNote，只监听 127.0.0.1；没有认证，同一数据目录只允许一个进程。

如果 macOS 提示"无法打开，因为无法验证开发者"，执行：
  xattr -d com.apple.quarantine ./pure-note-server
TXT
tar -czf "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal.tar.gz" \
  -C "$SERVER_DIR" "pure-note-server_${VERSION}_macos-universal"

rm -rf "$OUT"
mkdir -p "$OUT"
cp target/universal-apple-darwin/release/bundle/dmg/pure-note_"${VERSION}"_universal.dmg "$OUT/"
cp "$SERVER_DIR/pure-note-server_${VERSION}_macos-universal.tar.gz" "$OUT/"
(cd "$OUT" && shasum -a 256 ./*.dmg ./*.tar.gz > SHA256SUMS)

SIZE="$(stat -f %z "$OUT/pure-note_${VERSION}_universal.dmg")"
if [ "$SIZE" -gt $((LIMIT_MB * 1024 * 1024)) ]; then
  echo "安装包 $OUT/pure-note_${VERSION}_universal.dmg 超过 ${LIMIT_MB}MB 上限（PRD DSK-09）" >&2
  exit 1
fi
echo "发布产物已写入 $OUT"
