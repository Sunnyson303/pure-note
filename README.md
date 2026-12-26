# pure-note

本地类 Notion 文档应用：单用户、数据全部存在本机、不含协同。Rust 写的服务进程负责存储、搜索、导入导出；同一个服务既被 Tauri 2 桌面窗口加载，也可以用本机 Chrome 打开。

## 结构

- `crates/core`（`pure-note-core`）：SQLite 存储、页面树、回收站、FTS5 中文搜索、时间线看板、Markdown 导入导出、附件、备份恢复、设置与本机进程锁。
- `crates/server`（`pure-note-server`）：axum 的 `/api/v1` 全部接口、OpenAPI、SSE 事件流、静态资源嵌入、Host/Origin 校验、本机浏览器访问端口与自动备份调度。
- `crates/desktop`（`pure-note-desktop`）：Tauri 2 薄外壳；进程内启动同一服务，窗口加载 `http://127.0.0.1:<随机端口>`。
- `web`：React 19 + TypeScript 5.9 + Vite 8 + zustand + TipTap 3.35 的前端。
- 重建规范见 `build.md`；生成的接口类型在 `openapi/openapi.json` 与 `web/src/api/schema.d.ts`。

## 开发

```bash
# 前端（构建产物会被服务端用 rust-embed 嵌入二进制）
pnpm --dir web install
pnpm --dir web build

# 纯服务（默认数据目录 ~/PureNote，默认端口 3210）
cargo run -p pure-note-server -- --data /tmp/pure-note-data --port 3210

# 桌面端（macOS）
cargo run -p pure-note-desktop
```

`--data`（或环境变量 `PURE_NOTE_DATA`）指定数据目录；`--max-upload-mb` 调整单个上传上限；
`--open` 启动后打开浏览器；`--print-openapi` 打印 OpenAPI JSON 后退出。

## 质量门槛

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir web lint
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web gen:api   # 改了 Rust 接口结构后重新生成接口类型
```

端到端冒烟（需要本机 Chrome，先 `pnpm --dir web build` 并 `cargo build -p pure-note-server`）：

```bash
node web/e2e/smoke.mjs
```

## 数据目录

`pure-note.db`（SQLite，WAL）、`attachments/<hash 前两位>/<hash>`（内容寻址的图片）、
`settings.json`（本机设置，不进备份）、`window.json`（桌面窗口状态）、`backups/`（自动备份、恢复前备份、迁移前备份）。
同一数据目录同一时间只允许一个进程使用（`.lock` 独占锁）。主题与侧边栏宽度存在库里，随备份走。

## 安全说明

首版没有认证。服务只监听回环地址，并校验 Host 与写请求的 Origin / Content-Type；
不开启 CORS。桌面端可以按需开启固定端口的"本机浏览器访问"，那个端口是只读的（不能恢复备份、改备份设置、清理附件）。
本机其他程序仍可访问该服务——这是 PRD 5.5 的已知局限。
