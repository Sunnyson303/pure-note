pure-note 重建文档
第 0 章 总览
本文档给"另一个 AI（或开发者）从零重新实现 pure-note"使用：照搬现有技术栈，按本文档做出功能、数据格式、接口和验收结果都等价的系统。需求以同目录的 PRD.md 为准，本文档补充"怎么实现"。
产品一句话
本地类 Notion 文档应用：单用户、数据全部存在本机，不含协同。Rust 写的服务进程负责存储、搜索、导入导出；同一个服务既被 Tauri 2 桌面窗口加载，也可以用本机 Chrome 打开。只支持 macOS（Intel 与 Apple Silicon 通用二进制）和 Chrome。
章节与阅读顺序
章节
内容
什么时候读
PRD.md（单独文件）
产品需求（功能表、验收标准、关键交互、非功能需求）
最先，通读
第 1 章 总体架构
技术栈与版本、目录结构、运行形态、数据目录、安全模型、请求链路
动手前
第 2 章 数据模型
SQLite 完整表结构与迁移、正文 JSON、附件、设置、备份包格式
写 core 前
第 3 章 HTTP 接口规范
HTTP 接口全集（/api/v1）、错误格式、SSE 事件、安全头
写 server 和前端 API 层时
第 4 章 核心业务逻辑
Store 方法、乐观锁、页面树与回收站、搜索与分词、导入导出、备份调度
写 core 时
第 5 章 前端应用
前端工程、路由、状态、自动保存、各组件、时间线、弹出层规则、样式变量、data-testid 全表
写 web 时
第 6 章 块编辑器
TipTap 扩展清单与文档 JSON 契约、斜杠菜单、页面链接、图片、代码块、看板块
写编辑器时
第 7 章 桌面端
Tauri 桌面端：启动、单实例、窗口状态、原生菜单、关闭前保存、打包
写桌面端时
第 8 章 测试策略与验收清单
质量门槛、各层测试清单、端到端验收清单、性能指标
全程；每个阶段结束时对照
第 9 章 分阶段实施计划
分阶段实施计划：每阶段的范围、完成标准、对应测试
排工作时
契约（重写时不能改的东西）
下面这些是"等价"的判定标准，改了就和现有数据、测试或用户习惯不兼容：
数据库结构与迁移（第 2 章）：SCHEMA_VERSION = 5，迁移只追加；现有用户的数据库必须能直接打开并升级。
正文 JSON（第 6 章、第 2 章）：TipTap 文档的节点类型名和属性名，Rust 端导出 Markdown、判断看板、提取纯文本都依赖它们。
HTTP 接口（第 3 章）：路径、字段名、状态码、错误体、SSE 事件名；openapi/openapi.json 由 Rust 生成，前端类型由它生成。
备份包与导出格式（第 2 章、第 4 章）：备份 zip 的 manifest 与布局、Markdown 导出规则。
data-testid（第 5 章）：16 个端到端套件靠它们定位元素，全部保留。
安全约束（第 1 章、第 3 章）：只监听回环地址、校验 Host 与 Origin、上传头、外链策略。
工作约定
零警告：cargo fmt --all --check、cargo clippy --workspace --all-targets -- -D warnings、pnpm --dir web lint（--max-warnings 0）、pnpm --dir web typecheck 全部通过才算完成；详见 第 8 章。
改了 Rust 的接口结构就执行 pnpm --dir web gen:api，重新生成 openapi/openapi.json 和 web/src/api/schema.d.ts 并一起提交。
前端改动要先构建：服务用 rust-embed 把 web/dist 打进二进制，跑服务或 e2e 前先 pnpm --dir web build，再 cargo build -p pure-note-server -p pure-note-desktop。
数据库迁移只追加：新增字段或表写成新的版本号，不改已有迁移。
界面文字用简体中文，代码注释也用中文，写清楚"为什么"。
只做 PRD 里标为已完成（P0 与 v1.0）的功能；PRD 第 11 节"待办功能"不在重建范围内。
每完成一个阶段，跑完该阶段对应的测试并对照 第 8 章 的验收清单逐条确认，再进入下一阶段。
环境
Rust stable（rust-toolchain.toml 指定 channel = "stable"，带 clippy、rustfmt），参考版本 rustc 1.100
Node.js 20+、pnpm 10
macOS + Xcode Command Line Tools；端到端测试用本机 Google Chrome（/Applications/Google Chrome.app），通过 playwright-core 驱动
第 1 章 总体架构
本章覆盖 pure-note 的技术栈与版本、目录与文件职责、运行形态、数据目录布局、请求链路、变更通知、OpenAPI 类型生成、安全模型和并发一致性；数据表见 第 2 章，接口逐条说明见 第 3 章，存储与导入导出等核心逻辑见 第 4 章，前端见 第 5 章，编辑器见 第 6 章，桌面外壳见 第 7 章，测试见 第 8 章。
1.1 一句话架构
一个 Rust 进程里跑 axum HTTP 服务，服务把 SQLite 存储（Core 库）包成 /api/v1 JSON 接口和 SSE 事件流，并把构建好的前端（web/dist）用 rust-embed 嵌进二进制当静态资源提供。浏览器和桌面窗口都只通过 HTTP 访问它，没有 Tauri invoke 命令。桌面端是 Tauri 2 外壳：在自己进程里启动同一个服务，WebView 加载 http://127.0.0.1:<随机端口>。
关键约束（全部来自 PRD 3.1，代码已落实）：
只有一条传输路径：HTTP /api/v1。UI、接口、测试只维护一份。
只监听回环地址，不提供 --host 之类的选项。
Core（crates/core）是纯 Rust 库，不依赖 axum、tauri；HTTP 层和 Tauri 层都是薄适配。
前端不调用任何 Tauri API，也不使用本地文件路径。桌面专属行为（菜单、关闭前保存）通过外壳往 window 上注入/调用约定好的全局函数实现（见 第 7 章）。
1.2 技术栈与版本
1.2.1 工具链
项
取值
出处
Rust
stable，组件 clippy、rustfmt
rust-toolchain.toml
Cargo workspace
resolver = "2"，成员 crates/core、crates/server、crates/desktop
根 Cargo.toml
统一包信息
edition = "2021"、version = "1.0.0"、license = "UNLICENSED"、publish = false，各 crate 用 *.workspace = true 继承
[workspace.package]
统一 lint
unsafe_code = "forbid"；clippy::all = warn（priority -1），CI 用 -D warnings
[workspace.lints]
release profile
strip = true、lto = true、codegen-units = 1；不要设 panic = "abort"
[profile.release]
Node / pnpm
Node 20+，pnpm（CI 用 pnpm 10），lockfile v9
README、.github/workflows/ci.yml
为什么这样配 release profile：DSK-09 要求安装包 ≤ 20MB，去符号表和 LTO 是体积的主要来源；panic 保持 unwind，spawn_blocking 里的 panic 才会变成 JoinError，被 blocking() 转成 500，只影响当前请求。crates/desktop/src/policy.rs 的 release_profile_keeps_installer_small_and_unwinds 测试会检查这几行。
版本号只写在根 Cargo.toml 的 [workspace.package]。tauri.conf.json 不写 version（有测试检查），安装包取 crate 版本；scripts/release-macos.sh 也从这里读版本。
1.2.2 crates/core（pure-note-core）直接依赖
依赖
版本与特性
用途
rusqlite
0.43.0，bundled、backup
SQLite（自带源码编译，启用 FTS5）；backup 用于在线快照、恢复、迁移前备份
serde
1.0.230，derive
序列化设置、事件、结果结构
serde_json
1.0.157
编辑器文档 JSON、设置文件、清单
sha2
0.11.3
附件内容哈希（sha256）
thiserror
2.0.21
Error 枚举
tempfile
3.27.0
恢复/备份/上传的暂存目录与文件（普通依赖，不只测试用）
tokio
1.54.1，default-features = false，sync、macros、rt
只用 broadcast 通道做变更通知
uuid
1.29.3，v4
页面 id、临时文件名
zip
9.9.0，default-features = false，deflate-flate2-zlib-rs
导出、导入、备份包
pulldown-cmark
0.13.6，default-features = false
Markdown 导入解析
1.2.3 crates/server（pure-note-server）直接依赖
依赖
版本与特性
用途
axum
0.8.9
路由、提取器、SSE、中间件
tokio
1.54.1，macros、rt-multi-thread、net、signal、sync、time、fs、io-util
运行时、监听、Ctrl+C、定时器、上传落盘
tokio-util
0.7.20，default-features = false，io
ReaderStream 流式下载备份
tower
0.5.3，util
ServiceExt::oneshot 调用 ServeFile
tower-http
0.7.1，compression-gzip、fs
gzip 压缩层；ServeFile 提供附件（Range、条件请求）
futures-util
0.3.34，default-features = false，alloc
SSE 流拼接、请求体分块读取
rust-embed
8.14.0
把 web/dist 嵌入二进制
mime / mime_guess
0.3.18 / 2.0.5
附件与静态资源的 Content-Type
utoipa
6.0.0
从处理函数注解生成 OpenAPI
clap
4.6.10，derive、env
命令行参数（--data 支持 PURE_NOTE_DATA 环境变量）
serde / serde_json
同上
DTO
thiserror
2.0.21
AccessError
tracing / tracing-subscriber
0.1.44 / 0.3.23，env-filter
日志（默认 info，可用 RUST_LOG 覆盖）
pure-note-core
path
Core
开发依赖：http-body-util 0.1.5、rusqlite（bundled，测试里改附件上传时间）、tempfile、zip。
1.2.4 crates/desktop（pure-note-desktop）直接依赖
依赖
版本
用途
tauri
"2"（锁定 2.13.0），无额外特性
窗口、菜单、导航/下载/新窗口拦截
tauri-plugin-dialog
2.9.0
启动失败和"修改还没有保存"的系统对话框
tauri-plugin-single-instance
2.5.5
单实例，重复启动时聚焦已有窗口
tokio
"1"，rt-multi-thread、net
外壳自建的服务运行时
serde / serde_json
同上
window.json、关闭结果解析
pure-note-core、pure-note-server
path
复用 Core 与整套 HTTP 服务
tauri-build（build）
"2"（锁定 2.8.0）
build.rs 里 tauri_build::build()
tempfile（dev）
3.27.0
window_state 测试
1.2.5 web（pure-note-web）直接依赖
运行时依赖（dependencies）：
依赖
版本
用途
react / react-dom
^19.3.1
UI
react-router-dom
^7.18.7
History 路由：/、/p/:id、/trash
zustand
^5.1.0
全局状态（页面树、收藏、回收站、侧边栏、远端变更标记）
@tiptap/core（固定 3.35.2）、@tiptap/pm、@tiptap/react、@tiptap/starter-kit
^3.35.2
编辑器内核（ProseMirror）
@tiptap/extension-code-block-lowlight、lowlight ^3.3.0

代码块与语法高亮
@tiptap/extension-color、-text-style、-highlight

文字颜色、背景色
@tiptap/extension-details

折叠块
@tiptap/extension-task-list、-task-item

待办
@tiptap/extension-image

图片块的基础
@tiptap/extension-drag-handle-react（源码直接引用）、@tiptap/extension-drag-handle、@tiptap/extension-node-range（它的对等依赖，源码不直接引用）

块拖拽手柄（HandleMenu.tsx）
@tiptap/suggestion

斜杠菜单、页面链接菜单
@tiptap/markdown

粘贴 Markdown 解析
@dnd-kit/core
^6.3.1
侧边栏页面树拖拽
@floating-ui/dom
^1.8.0
@tiptap/react、@tiptap/suggestion 的对等依赖，源码不直接引用；自绘浮层自己计算位置
开发依赖（devDependencies）：typescript ^5.9.3、vite ^8.4.1、@vitejs/plugin-react ^6.3.1、vitest ^5.1.2、happy-dom ^21.0.4（需要 DOM 的单测在文件头声明环境）、eslint ^10.16.0、@eslint/js ^10.0.1、typescript-eslint ^8.74.0、eslint-plugin-react-hooks ^7.1.1、globals ^17.15.0、openapi-typescript ^7.13.0（生成接口类型）、playwright-core ^1.65.2（e2e 驱动本机 Chrome）、@types/react ^19.3.3、@types/react-dom ^19.3.0。
package.json 脚本：dev（vite）、build（tsc --noEmit && vite build）、lint（eslint . --max-warnings 0）、typecheck、test（vitest run）、gen:api（node scripts/gen-api.mjs）、icons:update（node scripts/update-fontawesome.mjs）。
前端工程约束：tsconfig.json 开 strict、noUncheckedIndexedAccess、noUnusedLocals、noUnusedParameters；ESLint 零 warning；vite.config.ts 开发服务器端口 5173，/api 代理到 http://localhost:3210 且 changeOrigin: true（代理改写 Host，服务端的 Host/Origin 校验在开发时仍生效）；vitest 默认 environment: "node"。
1.2.6 选型理由（PRD 第 3 章）
选择
理由
Rust + axum + tokio
同一份 Core 同时服务桌面端和浏览器，内存和启动开销小（实测空闲约 16MB）
SQLite（bundled，WAL）+ 附件目录
事务、FTS5 全文检索、增量保存；不依赖系统 SQLite 版本；页面不以 .md 文件存储，靠导入导出与 Markdown 互通
每页整份 JSON 存 page.content
与 TipTap 文档模型一致，读写一次完成，冲突检测以页面为粒度（PRD 7.1 方案 A）
REST JSON + SSE，utoipa 生成 OpenAPI，openapi-typescript 生成 TS 类型
Rust 与 TS 类型以 OpenAPI 为唯一事实来源，CI 校验无漂移
Tauri 2（系统 WebView）
安装包小（dmg 约 10MB），Core 与外壳同进程
React + TS + Vite SPA，rust-embed 嵌入
桌面端与浏览器共用同一套 UI，发布单个二进制
TipTap
块结构、斜杠菜单、拖拽扩展成熟，不自研编辑器
Zustand
轻量
中文搜索用 bigram 预分词 + FTS5 unicode61
不引入 10MB 的 jieba 词典；1 万页实测 p95 约 9ms（见 第 4 章）
1.3 目录结构与文件职责
1.3.1 仓库根
路径
职责
Cargo.toml
workspace 定义、统一版本与 lint、release profile
Cargo.lock
锁定 Rust 依赖，需提交
rust-toolchain.toml
固定 stable 工具链与 clippy、rustfmt
README.md
命令、结构概览、发布说明
.gitignore
忽略 /target、node_modules、dist、*.db*、crates/desktop/gen、.swork/
.github/workflows/ci.yml
三个 job：web（lint、typecheck、test、build 并上传 web/dist）；rust（下载 dist 后 fmt、clippy、test）；api-types（跑 gen:api 后 git diff --exit-code openapi web/src/api/schema.d.ts）
openapi/openapi.json
生成的 OpenAPI 描述，需提交
scripts/release-macos.sh
macOS 发布脚本（见 第 7 章）
docs/
PRD 与各里程碑验证报告；docs/rebuild/ 为本套重建文档
注意：web/dist 必须先于任何 Rust 编译存在，因为 crates/server/src/assets.rs 的 #[derive(RustEmbed)] #[folder = "../../web/dist"] 在编译期读取这个目录。CI 的 Rust job 因此依赖 web job 的产物。
1.3.2 crates/core/src
文件
职责
lib.rs
模块声明与对外 re-export（Store、Settings、DataDirLock、ChangeFeed 等）
error.rs
Error 枚举（Db、Io、Locked、NotFound、SchemaTooNew、InvalidInput、Conflict { current }、Cycle、UnsupportedMedia、Config、Busy、Archive、NoAttachmentDir）与 Result
store.rs
Store：持有唯一 SQLite 连接（Mutex<Connection>）、变更通道、附件目录、维护互斥锁；页面 CRUD、树、收藏、回收站、搜索、主题与侧边栏偏好、图片保存、WAL 检查点
schema.rs
SCHEMA_VERSION = 5 与只增不改的迁移列表（MIGRATIONS），migrate() 按 PRAGMA user_version 逐版执行
lock.rs
DataDirLock：数据目录 .lock 文件的独占锁，并把目录权限收紧到 0700
settings.rs
settings.json 的读取、校验、原子写入与进程内互斥的 Settings::update
feed.rs
ChangeFeed：基于 tokio::sync::broadcast 的变更通知，序号、订阅上限
attachment.rs
图片类型嗅探、sha256、哈希校验、attachments/<前两位>/<哈希> 路径、原子写文件、文件名清洗
cleanup.rs
未使用附件的预览与清理（引用扫描、24 小时宽限期、孤儿文件）
backup.rs
整库备份 zip、恢复、迁移前备份、自动备份与保留份数、启动时清理临时文件
transfer.rs
单页导出 zip、导入 .md/.zip（目录映射为页面树、图片、链接修复），压缩包安全限制
markdown/mod.rs
TipTap JSON 与 Markdown 的对应关系、pure-note://page/ 与 attachment:// 前缀、页面 id 校验、纯文本提取、安全文件名
markdown/export.rs
编辑器文档 → Markdown
markdown/import.rs
Markdown → 编辑器文档（pulldown-cmark，显式栈，MAX_DEPTH = 24）
database.rs
时间线看板：has_board 判定、prepend_board、条目属性 props 的校验与规范化、STATUS_IDS
sortkey.rs
同级排序键（fractional indexing），key_between、spread，MAX_KEY_LEN = 48
tokenize.rs
中文 bigram 预分词：index_text（写索引）、match_query（查询）
snippet.rs
搜索结果标题高亮与正文摘要，输出 Piece { text, hit } 片段而非 HTML
examples/search_bench.rs
1 万页 × 1 万字的搜索性能基准
1.3.3 crates/server
文件
职责
src/main.rs
pure-note-server 命令行：--data（或 PURE_NOTE_DATA）、--port（默认 3210）、--max-upload-mb（默认 100，1..=4096）、--open、--print-openapi
src/lib.rs
AppState、build_router（中间件顺序）、serve、openapi_json、spawn_trash_cleanup、DEFAULT_MAX_UPLOAD_BYTES
src/guard.rs
Host 校验、写请求 Origin/Content-Type 校验、上传头、安全响应头与 PAGE_CSP、放行的鉴权占位
src/access.rs
bind_loopback、serve_many、BrowserAccess（桌面端的"本机浏览器访问"固定端口启停）
src/api.rs
页面、树、收藏、回收站、搜索、附件、偏好、访问设置、健康检查、SSE 事件流的处理函数与 DTO；ApiError 映射；ApiDoc（utoipa）
src/api_transfer.rs
导出、导入、备份下载、恢复、自动备份设置与立即备份、附件清理接口；请求体流式落盘 spool
src/assets.rs
内嵌 web/dist、SPA 回退、把已保存主题注入 <html data-pref>
src/scheduler.rs
自动备份调度：启动即检查，之后每 300 秒检查一次
tests/api.rs
接口集成测试（oneshot）
tests/access.rs
真实 TCP：回环监听、浏览器端口启停与只读
tests/events.rs
真实 TCP：SSE 事件流
tests/transfer.rs
导入导出、备份恢复接口
tests/auto_backup.rs
自动备份接口与调度
1.3.4 crates/desktop
文件
职责
src/main.rs
启动后端、建窗口、导航/下载/新窗口策略、菜单事件、关闭前保存流程、退出
src/menu.rs
原生菜单与菜单 id → 网页命令的白名单映射
src/close.rs
关闭前保存的两段脚本与返回值解析
src/policy.rs
导航分类、下载白名单、启动错误文案；配置一致性测试
src/window_state.rs
window.json 读写、合并、校验
build.rs
tauri_build::build()
tauri.conf.json
产品名、标识、CSP、打包配置
capabilities/default.json
主窗口只开 core:default
icons/
32x32.png、128x128.png、128x128@2x.png、icon.icns、icon.png
gen/
Tauri 构建时生成的 schema，不提交
1.3.5 web
路径
职责
index.html
入口；<script src="/theme-init.js"> 必须是外部文件（CSP 禁止内联脚本）
public/theme-init.js
首帧前按 data-pref > localStorage["pure-note:theme"] > 系统外观设置 data-theme，防闪烁
public/favicon.svg
图标
vite.config.ts、tsconfig.json、eslint.config.js
构建、类型与 lint 配置
scripts/gen-api.mjs
生成 openapi/openapi.json 与 src/api/schema.d.ts
scripts/update-fontawesome.mjs
下载固定版本的 Font Awesome Free，写入 src/assets/fontawesome/
e2e/*.mjs
浏览器与桌面端到端脚本（见 第 8 章）
perf/perf.mjs
PRD 第 8 节性能指标测量
web/src 各目录：
目录 / 文件
职责
main.tsx
安装关闭保护与命令桥，先 initTheme() 与 loadSidebarFromServer()，再渲染
App.tsx
路由、全局快捷键、SSE 订阅、命令注册、对话框挂载
styles.css
全部样式与设计 token（浅色/深色），字体 Inter 回退系统字体
api/client.ts
fetch 封装：统一带 Content-Type: application/json 与 X-Pure-Note-Client；ApiError、ConflictError、NetworkError；上传带 X-Pure-Note-Upload
api/schema.d.ts
openapi-typescript 生成，禁止手改
assets/fontawesome/
solid.svg、regular.svg、brands.svg（sprite）、icons.json（精简索引）、LICENSE.txt
web/src/lib（纯逻辑为主，均有同名 *.test.ts）：
文件
职责
store.ts
Zustand 全局状态与侧边栏宽度的延迟写回（400ms），登记到关闭保护
autosave.ts
Autosaver：500ms 防抖、700ms 最长等待、单请求在途、409/离线处理
drafts.ts
localStorage 草稿（键前缀 pure-note:draft:），含基准版本
closeGuard.ts
桌面关闭前保存的网页端：registerSaver、flushAll、installCloseGuard
commands.ts
应用命令白名单、菜单/按键去重 gate、快捷键判定、isDesktopShell
events.ts
SSE 订阅、事件解析、去掉自己触发的事件、退避重连
transfer.ts
导入导出与恢复的文件判断、文案、下载触发、恢复后的重置标记
theme.ts
主题读取、缓存、跟随系统
sidebarPrefs.ts
侧边栏宽度服务端值与本地值的取舍
tree.ts
页面树压平、祖先判断、拖拽落点计算
crumbs.ts
面包屑超过 4 级时中间折叠
searcher.ts
搜索请求的防抖、取消与选择移动
docDiff.ts
冲突界面用的文档转文字与行级差异
icons.ts
Font Awesome 图标值解析、索引加载、随机图标
timeline.ts
时间线刻度、可见范围、条目位置与分组计算
access.ts / backupSettings.ts / cleanup.ts
设置页三块的输入校验与文案
useDismiss.ts / useEscape.ts
点外面关闭、窗口级 Esc 关闭（组合态忽略）
remote.test.ts
store 里远端变更标记的测试
web/src/components：
文件
职责
Sidebar.tsx
页面树、收藏、拖拽、右键菜单、底部入口、宽度拖拽
PageView.tsx
页面容器：标题、图标、封面、面包屑、编辑器、自动保存、草稿恢复、远端变更提示、冲突
ConflictPanel.tsx
冲突四选项与行级差异
SearchPalette.tsx
Cmd+K 搜索面板，按片段高亮
TrashView.tsx
回收站
SettingsDialog.tsx
设置页，组合下面三个面板
AccessDialog.tsx
AccessPanel：本机浏览器访问开关与端口
AutoBackupPanel.tsx
自动备份设置与立即备份
AttachmentCleanupPanel.tsx
两步清理未使用附件
DataDialog.tsx
导入、整库备份下载、从备份恢复
ThemeSwitch.tsx
三选一主题切换
PageIcon.tsx / IconPicker.tsx
图标显示与 Font Awesome 选择面板
PageCover.tsx
已有封面的显示、更换、移除
Timeline.tsx / NewRowPanel.tsx / RowProps.tsx / DatePicker.tsx
时间线看板视图、新建条目面板、条目属性、日期选择
Select.tsx
自绘下拉
web/src/editor（见 第 6 章）：RichEditor.tsx（编辑器容器）、extensions.ts（扩展清单，UNDO_DEPTH = 200）、commands.ts（斜杠命令清单）、slashMenu.ts、pageMenu.ts、dismissSuggestion.ts、PageLink.tsx、pageLinks.ts、ImageBlock.tsx、imageUpload.ts、CodeBlockView.tsx、HandleMenu.tsx、blockOps.ts、Toolbar.tsx、paste.ts、repair.ts、TimelineBoard.tsx。
1.4 运行形态
1.4.1 组件图
1.4.2 纯服务：pure-note-server
crates/server/src/main.rs 的启动顺序，顺序本身是约束：
Args::parse()。带 --print-openapi 时打印 openapi_json() 后直接退出，不碰数据目录（gen-api.mjs 依赖这一点）。
初始化 tracing_subscriber（EnvFilter，默认 info）。
数据目录：--data → 环境变量 PURE_NOTE_DATA → $HOME/PureNote。
Settings::load(&data_dir)?：先校验 settings.json。host 不是回环地址、文件损坏或读不了都直接失败，不回退默认值。
DataDirLock::acquire(&data_dir)?：建目录、收紧为 0700、对 .lock 加独占锁。
Store::open(&data_dir.join("pure-note.db"))?：迁移前备份、迁移、清理临时文件。
bind_loopback(args.port)：绑定 127.0.0.1:<port>，再尽力绑定同端口的 [::1]。失败时报"端口可能被占用，可用 --port 指定其他端口"。
启动 spawn_trash_cleanup（立即一次，之后每 6 小时清理 30 天前的回收站）与 scheduler::spawn_auto_backup。
AppState::new(store, port).with_max_upload_bytes(max_upload_mb * 1024 * 1024)。独立服务没有 access，manage_allowed 为 true（可以恢复备份、改自动备份）。
打印 pure-note 已启动：http://localhost:<port>（数据目录 …）；--open 时用 open（macOS）打开浏览器。
serve_many(listeners, state, ctrl_c)，收到 Ctrl+C 优雅退出。
任何一步失败打印 启动失败: … 并 exit(1)。
1.4.3 桌面端：Tauri 进程内启动同一服务
crates/desktop/src/main.rs 的 start_backend() 做与上面相同的 4~6 步，然后：
自建多线程 tokio 运行时（线程名 pure-note-server），bind_loopback(0) 让系统分配端口，取 listeners[0] 的端口作为窗口端口。
BrowserAccess::new(dir, store, DEFAULT_MAX_UPLOAD_BYTES)，窗口端口的状态为 AppState::new(store, port).with_access(access)：可读写浏览器访问设置，可恢复备份。
在运行时里启动回收站清理、自动备份和 serve_many，停机信号来自一个 watch 通道。
access.start_from_settings()：设置里开着浏览器访问就在固定端口上再起一份服务。端口被占用不阻止启动，原因记在 last_error 里由设置页展示。
窗口 URL 是 http://127.0.0.1:{port}。窗口细节（单实例、窗口状态、菜单、关闭流程、导航策略）见 第 7 章。
1.4.4 浏览器访问与端口权限
每个监听端口有自己的一份 AppState，port 字段就是这个端口，所以 Host 校验总是对应实际收到请求的端口。
字段（crates/server/src/lib.rs）
独立服务
桌面窗口端口
桌面浏览器端口
access
None
Some
Some
access_writable（能否 PUT /api/v1/access）
false
true
false
manage_allowed（能否恢复备份、改自动备份、立即备份、执行附件清理）
true
true
false
BrowserAccess（crates/server/src/access.rs）的行为：
set(enabled, port)：开启时端口必须 ≥ 1024（否则 AccessError::BadPort → 400）。端口不变且已在运行就直接成功；端口变了先 take_down() 旧的，再 bring_up(port) 新的，先绑定成功再写设置，所以绑定失败（AccessError::Bind → 409）不会留下"已开启"的记录。写设置失败则把刚起的服务停掉（AccessError::Save → 500）。关闭时先停服务再写 browser_access = false。
take_down()：发停止信号，等任务结束，超过 STOP_GRACE = 2s 就 abort。端口随之释放。
shutdown()：应用退出时调用，只停服务，不改设置，下次启动按设置恢复。
浏览器端口只读的原因：防止经由浏览器端口进来的网页把自己的连接关掉、把整个库替换掉或关掉备份。GET /api/v1/health 返回 can_restore、GET /api/v1/access 返回 writable、自动备份与清理预览返回 writable，前端据此隐藏或禁用入口。
GET /api/v1/access 的 url 在开启时为 http://localhost:<port>。
1.4.5 数据目录布局
默认位置：桌面端和 pure-note-server 都是 $HOME/PureNote，都可以用 PURE_NOTE_DATA 覆盖；服务还可用 --data。同一目录同一时间只能被一个进程使用。
PureNote/                         0700（DataDirLock::acquire 设置）
  .lock                           进程锁（std File::try_lock 独占锁，进程退出自动释放）
  pure-note.db                    SQLite 主库（WAL，synchronous=NORMAL）
  pure-note.db-wal / -shm         运行期 WAL 文件；正常退出时 wal_checkpoint(TRUNCATE) 合并
  settings.json                   本机设置（见下）
  window.json                     桌面窗口状态（仅桌面端写，见 07-desktop.md）
  attachments/
    <hash 前两位>/<64 位小写十六进制 sha256>      附件文件，无扩展名
    <hash 前两位>/.<hash>.<uuid>.tmp             写入中的临时文件（成功后 rename）
  backups/
    auto-<YYYYMMDDTHHMMSSZ>.zip                  自动备份
    before-restore-<YYYYMMDDTHHMMSSZ>.zip        恢复前自动生成的备份
    before-migrate-v<旧版本>-<YYYYMMDDTHHMMSSZ>.db 迁移前的数据库副本
    *.part                                       写入中的备份（完成后 rename）
  .backup-*  .restore-*  .upload-*               备份暂存目录、恢复解包目录、上传暂存文件
  .backup-dl-<uuid>.zip                          下载用备份：打开后立即删除路径
  settings.json.tmp / window.json.tmp            原子写入的中间文件

要点：
时间戳是 UTC，格式 20261211T095722Z，由 backup::timestamp(ms) 生成。自动备份是否到点只看 backups/ 里最新一个合法 auto-*.zip 的文件名，不另存状态。
Store::open 在打开时调用 backup::remove_stale_temp，删除数据目录下以 .backup-、.restore-、.upload- 开头的残留（.backup-dl-*.zip 也以 .backup- 开头）。
附件目录固定为数据库同级的 attachments/，Store::data_dir() 就是附件目录的上一级。备份、恢复、上传暂存都放在数据目录里，保证与数据库在同一个文件系统上，rename 才是原子的。
settings.json 结构（crates/core/src/settings.rs，#[serde(default)]，未知字段忽略）：
{
  "browser_access": false,
  "browser_port": 3210,
  "auto_backup": { "enabled": true, "interval_hours": 24, "keep": 7 },
  "host": "127.0.0.1"
}

校验：host（可选，只序列化非空值）只能是 127.0.0.1、localhost、::1、[::1]；browser_port ≥ 1024；interval_hours 1..=720；keep 1..=100。文件不存在用默认值；读不了或解析失败返回 Error::Config，消息里带文件路径。写入先写 settings.json.tmp 再 rename。Settings::update(dir, |s| …) 在进程内静态锁 WRITE_LOCK 下"读、改、校验、写"，浏览器访问和自动备份各改各的字段不会互相覆盖。
主题和侧边栏宽度不在 settings.json，而在库里的 setting 表（键 theme、sidebar_width、sidebar_collapsed），因为它们需要随备份走、且桌面窗口每次端口不同，浏览器本地存储记不住。详见 第 2 章。
1.5 请求链路
1.5.1 分层
React 组件 / lib（PageView、Sidebar、Autosaver……）
  → web/src/api/client.ts：request()/uploadImage()/uploadFile()
  → HTTP /api/v1/...（JSON；上传为原始字节）
  → axum 中间件栈（lib.rs build_router）
  → 处理函数（api.rs / api_transfer.rs）：解析 DTO → blocking(store, |s| …)
  → Store 方法（store.rs 等）：持 Mutex<Connection>，在事务里读写 SQLite
  → 成功后 publish(ChangeKind) → ChangeFeed → 各 SSE 订阅者

1.5.2 中间件顺序
build_router 里 .layer() 越靠后越在外层，所以请求依次经过：
CompressionLayer：DefaultPredicate（不压缩小响应、图片、SSE 等）再加 NotForContentType::new("application/zip")。zip 已压缩，再压浪费 CPU，还会让下载失去 Content-Length。
guard::security_headers：在 Host 检查外面，被拒绝的 403 也带安全头。
guard::check_host（带 AppState）。
guard::check_write_origin。
路由：/api/v1 下挂 guard::authenticate（首版直接放行的占位，后续接认证只改它）；其余路径 fallback(assets::serve)。
只有 POST /api/v1/attachments 用 DefaultBodyLimit::max(max_upload_bytes)；/import 上限 MAX_IMPORT_BYTES = 4GiB，/backup/restore 上限 MAX_RESTORE_BYTES = 64GiB；其余接口保持 axum 默认 2MB。
1.5.3 处理函数约定
同步的数据库调用一律走 api::blocking(store, f)，内部 tokio::task::spawn_blocking。JoinError（含 panic）转 500 内部错误。
错误统一为 ApiError，响应体 {"error": "..."}；版本冲突为 409 {"error": "...", "current_version": N}。CoreError 映射：NotFound → 404；InvalidInput、Cycle、Archive、SchemaTooNew → 400；Busy → 409；UnsupportedMedia → 415；Conflict → 409（带版本）；其余 → 500 且只返回"内部错误"，详细原因只进日志。
写操作成功后调用 api::publish(&st, &headers, kind)，发起方标识取自请求头 x-pure-note-client（client_id()：1..=64 字节，只允许字母数字、-、_，否则当作没有）。
上传类接口（导入、恢复）用 api_transfer::spool 把请求体边收边写到 Store::scratch_file()（数据目录下 .upload-*），超上限返回 413，空体返回 400，不把整个文件读进内存。附件上传因为上限较小直接用 Bytes。
下载：单页导出在内存里生成 zip；整库备份 backup_for_download() 写到 .backup-dl-<uuid>.zip，打开文件后立刻删路径，再用 ReaderStream 流式返回。两者都带 Content-Disposition: attachment; filename="<ASCII 回退>"; filename*=UTF-8''<百分号编码>、Cache-Control: no-store、nosniff。
静态资源（assets::serve）：/api/ 前缀未匹配一律 404，不回退 index；带扩展名但不存在的路径 404；其他路径回退 index.html（SPA History 路由）。assets/ 下带哈希的文件 Cache-Control: public, max-age=31536000, immutable，其余 no-cache。返回 index 时用 inject_theme 把库里保存的主题写成 <html … data-pref="system|light|dark">，只接受 THEMES 里的固定值。
1.5.4 前端 client 约定（web/src/api/client.ts）
所有 JSON 请求都带 Content-Type: application/json 和 X-Pure-Note-Client: <CLIENT_ID>。CLIENT_ID 是每个标签页启动时用 crypto.getRandomValues 生成的 24 位十六进制（lib/events.ts）。
上传带 Content-Type: application/octet-stream、X-Pure-Note-Upload: 1、X-Filename: encodeURIComponent(name)。
fetch 抛错（连不上）→ NetworkError，可重试；409 且带 current_version → ConflictError；其他非 2xx → ApiError(status, error)。
从备份恢复后的重置期间（transfer.isResetting()），非 GET 请求直接抛 NetworkError，防止旧库的编辑写进新库。
类型全部来自 schema.d.ts 的 components["schemas"]，client 只做别名导出。
1.5.5 保存一次页面的时序
1.6 变更通知（SSE）
1.6.1 服务端
通道在 Store 上（Store::feed()），不在 HTTP 服务上：桌面端两个端口各有一份 AppState，但共用一个 Store，一个端口的写入才能推给另一个端口的订阅者。
ChangeFeed（crates/core/src/feed.rs）：broadcast::channel(CAPACITY = 256)；MAX_SUBSCRIBERS = 64；序号 seq 与发送在同一把锁里，保证通道内按序号排列；Subscription 被丢弃时释放名额。
事件结构 Change { seq, kind, origin }，kind 用 #[serde(tag = "kind", rename_all = "snake_case")] 展平：
{"seq":7,"kind":"page","id":"…","version":3,"tree":true,"origin":"t1"}：页面被保存。tree 为真表示侧边栏要刷新（请求里带了 title、icon 或 props，或正文里看板的有无变了）。
{"seq":8,"kind":"tree","id":"…","origin":null}：新建、移动、收藏、删除、恢复、永久删除、导入（导入与清空回收站不带 id）。
{"seq":1,"kind":"reset","origin":null}：从备份恢复，整库替换。
事件不带页面内容。
GET /api/v1/events（api::events）：订阅满了返回 503 已打开的窗口太多，请关闭一些后再试。连接后先发 event: hello，data 为当前序号；之后每个变更是 event: change，id 为序号，data 为 JSON；订阅者落后超过 256 条（RecvError::Lagged）发 event: resync。KeepAlive 每 15 秒一次，响应头加 Cache-Control: no-store 和 x-accel-buffering: no。
只在写入成功后发布，发布不会失败也不阻塞写入。
1.6.2 前端（web/src/lib/events.ts 的 subscribe）
new EventSource("/api/v1/events")。change 事件先用 parseChange 校验结构，不合法丢弃；origin === CLIENT_ID 的忽略。
page → onPage(id, version)（store.markRemote，乱序的旧版本不会把标记改回去）；tree 为真时合并刷新树。tree → 有 id 时 onTreeItem(id)，再合并刷新树。树刷新用 150ms 合并窗口。
reset → onReset：prepareReset() 清掉所有 pure-note:draft:* 草稿、置重置标记，然后 location.reload()。
浏览器会自动重连普通断线；服务端明确拒绝（readyState === 2，比如 503）时自己按 min(30000, 1000 × 2^failures) 毫秒退避重连。
第一次连接的 hello 不触发同步；断线重连后的第一个 hello 和 resync 都触发 onResync（重新拉树，回收站页面开着时也刷新回收站）。
正在编辑的页面收到别处的新版本时只提示"页面已更新"和「刷新」，不自动覆盖；处理逻辑见 第 5 章。
1.7 OpenAPI 与前端类型生成
处理函数用 #[utoipa::path(...)] 注解，DTO 用 #[derive(ToSchema)]；可空但必有的字段用 #[schema(required = true, nullable = true)]，生成的 TS 类型是 string | null 而不是可选。api::ApiDoc（#[derive(OpenApi)]）列出全部路径与组件，info(title = "pure-note API", version = "1.0.0")。
运行时也提供 GET /api/v1/openapi.json。
pnpm --dir web gen:api 执行 web/scripts/gen-api.mjs：在仓库根运行 cargo run -q -p pure-note-server -- --print-openapi 取得 JSON，写入 openapi/openapi.json，再用 openapi-typescript 的 openapiTS() + astToString() 生成 web/src/api/schema.d.ts，文件头加 // 此文件由 pnpm gen:api 生成，请勿手改。。
两个生成文件都提交。CI 的 api-types job 重新生成后 git diff --exit-code，有差异即失败。改接口的流程：改 Rust → gen:api → 前端按新类型修改 → 一起提交。
schema.d.ts 在 ESLint 的 ignores 里。
1.8 安全模型
首版没有认证。威胁模型是"本机的其他网页和其他用户"，不防本机同一用户下的恶意进程（PRD 5.5 已知局限）。防护分层如下，全部有测试（crates/server/tests/*、web/e2e/security.mjs）。
1.8.1 只监听回环
access::bind_loopback(port) 只绑 Ipv4Addr::LOCALHOST，并尽力绑同端口的 Ipv6Addr::LOCALHOST（失败忽略）。没有任何绑定其他地址的代码路径。
settings.json 的 host 是给后续局域网访问预留的字段，首版只接受回环写法，否则 Settings::load 报 首版不支持非本机访问… 并拒绝启动。设置文件损坏或读不了同样拒绝启动，不能用一份坏文件绕过校验。
1.8.2 Host 校验（防 DNS rebinding）
guard::check_host：Host 头必须是 localhost:<port>、127.0.0.1:<port> 或 [::1]:<port>，port 等于这个监听端口（AppState.port）。缺端口、端口不符、其他域名一律 403 Host 不被允许。对所有路径生效，包括首页和静态资源。
1.8.3 写请求的 Origin 与 Content-Type（防跨站写）
guard::check_write_origin 对 GET、HEAD、OPTIONS 以外的方法：
有 Origin 头时必须严格等于 http://{Host}，否则 403 Origin 不被允许（null、http://127.0.0.1:端口.evil 等都被拒）。没有 Origin 头时放行到下一条检查（非浏览器客户端）。
Content-Type 以 application/json 开头才接受；没有 Content-Type 时只接受没有请求体（Content-Length 缺失或为 0）的请求，比如 DELETE 和空 POST。判断不依赖 Content-Length 是否存在，分块传输的请求同样要带 JSON 类型。
例外：POST 到 UPLOAD_PATHS（/api/v1/attachments、/api/v1/import、/api/v1/backup/restore）且带 x-pure-note-upload 头的请求，请求体可以是任意类型。
不满足返回 415 写请求须使用 application/json。
为什么这样够用：跨站页面只能不经预检发送 application/x-www-form-urlencoded、multipart/form-data、text/plain；要发 JSON 或自定义头必须先 CORS 预检，而服务端不返回任何 Access-Control-* 头，预检失败。
1.8.4 CSRF 与令牌
没有 CSRF 令牌，也没有访问令牌或 Cookie。CSRF 防护完全依赖 8.2 与 8.3（同源 Origin、强制 JSON 或自定义头、不开 CORS）。X-Pure-Note-Client 只用于事件去重，不是凭据。guard::authenticate 是放行占位，所有 /api/v1 路由都经过它，后续接入口令与会话（PRD ACC-20）时只改这里。
1.8.5 响应头与 CSP
guard::security_headers 给每个响应补上（处理函数已设置的同名头不覆盖）：
头
值
Content-Security-Policy
PAGE_CSP = default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
X-Content-Type-Options
nosniff
X-Frame-Options
DENY
Referrer-Policy
no-referrer
Cross-Origin-Resource-Policy
same-origin
桌面窗口加载的也是这个服务的 http 页面，Tauri 配置里的 CSP 只作用于 tauri:// 协议页面，对它不生效。所以 CSP 必须由服务端下发。tauri.conf.json 里写同一条 CSP，policy.rs 的测试把两者规范化空白后比对，防止只改一处。
不允许内联脚本，所以 theme-init.js 是独立文件。样式允许内联，因为 React 的 style 属性和编辑器颜色标记要用。
附件响应自带更严格的 Content-Security-Policy: sandbox; default-src 'none'; img-src 'self'、nosniff、Cache-Control: public, max-age=31536000, immutable。
1.8.6 上传、附件与压缩包
上传必须带 X-Pure-Note-Upload（1.8.3 节），大小默认 100MB（--max-upload-mb），超限 413。
类型只按文件头识别（attachment::sniff_image：PNG、JPEG、GIF、WebP、AVIF），不采信 Content-Type 和文件名。SVG、HTML 一律 415，因为 SVG 能内嵌脚本。
附件读取 GET /api/v1/attachments/{hash}：hash 必须恰好 64 位小写十六进制（is_valid_hash），否则 404；文件路径只由哈希派生（blob_path），不存在路径穿越。记录在、文件缺失时也返回 404，前端显示占位。
文件名经 clean_filename 只保留最后一段、去控制字符、最长 120 字符。
导入与恢复的 zip 是不可信输入：只用 enclosed_name，跳过 ..、绝对路径、隐藏文件、__MACOSX；条目数、深度、单文件大小、累计解压量都按实际读取字节限制（具体数值见 第 4 章）。
1.8.7 数据目录权限
DataDirLock::acquire 在 Unix 上把数据目录设为 0700（已是 0700 则不动）。macOS 主目录默认 0755，不收紧的话同机其他账户能复制整个库。用户自己指定的目录同样处理。只在取锁时设置一次。
1.8.8 前端侧
搜索高亮、冲突差异都以"文本片段"渲染，不拼 HTML。
粘贴 HTML 走白名单清洗；外链只允许 http、https、mailto；导入的 Markdown 同样只保留这些协议；外部链接带 rel="noopener noreferrer"。见 第 6 章。
桌面窗口的导航、下载、新窗口都有白名单（第 7 章）。
日志里不写标题、正文和搜索词。
1.9 并发与一致性
1.9.1 单进程、单连接
同一数据目录只允许一个进程：.lock 用 std::fs::File::try_lock 加独占锁，失败为 Error::Locked（数据目录已被另一个 pure-note 进程占用: <路径>）。锁随进程退出自动释放，崩溃不会留下死锁。
进程内 Store 只有一个 Mutex<Connection>，所有读写串行。单用户场景足够，且让"上传写文件 + 写记录"与"清理判断 + 删除"在同一把锁下互斥，不会出现上传成功但文件被清理删掉的情况。
连接 journal_mode=WAL、synchronous=NORMAL。
备份、恢复、导入、附件清理另有一把 maintenance: Mutex<()>，用 try_lock，已有一个在进行时直接返回 Error::Busy（HTTP 409），不排队。
1.9.2 乐观锁：version 与 base_version
page.version 初始为 1。修改标题、图标、封面、正文、props 时加 1；移动、收藏、删除、恢复不改版本，因此不会让正在编辑的客户端产生冲突。
PUT /api/v1/pages/{id} 必须带 base_version。Store::update_page_tracked 在事务里先读当前 version，不等就返回 Error::Conflict { current }，不写任何内容；HTTP 409 体为 {"error":"页面已在别处被修改（当前版本 N）","current_version":N}。
只传了 base_version、没有任何字段的请求不改版本，原样返回页面。
前端 Autosaver（web/src/lib/autosave.ts）：
编辑合并进 pending，每次编辑都写本地草稿（persistDraft）。
500ms 防抖；从这批第一次编辑算起最多 700ms 必须发一次（maxWaitMs），持续输入也会保存。
任何时刻最多一个请求在途，在途期间的新编辑合并到下一次。成功后以服务端返回的 version 作为下次的基准。
409 → 状态 conflict，停止自动保存，pending 和草稿都保留，等用户选择。
NetworkError → 状态 offline，3000ms 后重试；其他错误 → error。
flush() 会等在途保存结束，再把期间新增的内容接着保存；返回后用 hasUnsaved 判断是否真的写完。
冲突的四种处理（PageView.tsx + ConflictPanel.tsx）："我的版本"一律指屏幕上当前的全部内容（含标题）：
查看对方版本：拉取服务端页面做行级差异，并记下看过的对方版本号。
另存我的修改为副本：在同一父页面下、当前页之后新建 <标题>（我的修改） 页面，再采用对方版本。
放弃我的修改（二次确认）：discardPending(fresh)。
用我的版本覆盖（二次确认）：把屏幕上的全部字段写进 pending，以用户看过的对方版本为 base_version 再保存；没看过的更新版本仍会再次 409，不会被静默覆盖。
重新打开页面时：本地草稿的 baseVersion 等于服务端版本 → 恢复并自动保存；不等且内容不同 → 直接进入冲突（restoreConflict，草稿的基准版本保持旧值）；不等但内容相同 → 丢弃草稿。
别处保存了正在编辑的页面（SSE page 事件，版本大于本页基准）时只显示"页面已更新"和「刷新」。点刷新时本页有未保存内容就转为冲突，没有才直接换内容。
1.9.3 崩溃恢复与持久性
服务端：每次写入都在 SQLite 事务里；附件先写同目录临时文件、sync_all、再 rename；设置、窗口状态、备份都是"写临时文件再 rename"。强杀进程后数据库通过完整性检查，已显示"已保存"的内容一字不差（web/e2e/crash.mjs）。
前端：最多丢最近约 1s 的输入（700ms 最长等待加本机请求时间）。服务不可用期间内容留在内存和 localStorage 草稿，界面显示"未保存"，恢复后自动重试；标签页关掉后重新打开从草稿恢复。
beforeunload 有未保存内容时触发浏览器离开确认；页面隐藏（visibilitychange 到 hidden）时立即 flush()。
桌面端关闭前先让网页把内容写完，再 wal_checkpoint(TRUNCATE) 合并日志（第 7 章）。checkpoint 拿不到锁就跳过，不阻塞退出；不做也不丢数据，下次打开 SQLite 会自己恢复。
已知限制：synchronous=NORMAL 下整机断电可能丢最后一次提交；断电、磁盘写满没有测。
单个请求里的 panic 被 spawn_blocking 捕获为 500，不影响其他请求；release profile 必须保持 unwind。
1.9.4 迁移
Store::open 先调用 backup::backup_before_migration：库版本在 1..SCHEMA_VERSION 之间时，用 SQLite 备份接口把旧库写到 backups/before-migrate-v<旧版本>-<时间>.db（先写 .part 再 rename）。备份失败就返回错误，不迁移、不改数据。新建的库（版本 0）、已是最新的库不备份；库版本高于程序时 migrate 返回 SchemaTooNew，拒绝启动。每个迁移在自己的事务里执行 SQL 和可选的 Rust 后处理，再写 user_version。表结构见 第 2 章。
第 2 章 数据模型
本章覆盖 crates/core 落盘的全部数据：SQLite 表结构与迁移、页面正文 JSON 与派生字段、附件存储、settings.json、备份包与导出包格式，以及 core 对外暴露的 Rust 结构体。业务流程（增删改查、搜索、导入导出、备份恢复的步骤）见 第 4 章 核心业务逻辑，HTTP 层的 DTO 与字段名见 第 3 章 HTTP 接口规范，编辑器节点的完整契约见 第 6 章 块编辑器。
2.1 数据目录
数据目录由 --data / 环境变量 PURE_NOTE_DATA 指定，桌面端和 pure-note-server 未指定时都用 $HOME/PureNote（见 第 1 章 总体架构、第 7 章 桌面端）。
PureNote/                          权限 0700（DataDirLock::acquire 时强制）
  .lock                            进程锁文件（内容为空，靠 OS 文件锁）
  pure-note.db                     SQLite 主库（WAL 模式，运行时旁边有 -wal、-shm）
  settings.json                    本机设置，见第 6 节
  window.json                      桌面窗口状态（desktop crate 维护，见 07-desktop.md）
  attachments/<hash[0..2]>/<hash>  附件文件，文件名就是 64 位小写 sha256，无扩展名
  backups/
    auto-<UTC>.zip                 自动备份
    before-restore-<UTC>.zip       恢复前自动生成的备份
    before-migrate-v<N>-<UTC>.db   升级数据库结构前的备份
  .backup-* / .restore-* / .upload-*  临时文件或目录，启动时清理

<UTC> 统一用 backup::timestamp(ms) 生成，格式 YYYYMMDDTHHMMSSZ（例 20261211T095722Z），用 Howard Hinnant 的 civil_from_days 算法从毫秒时间戳换算，不依赖时区库；parse_stamp 是逆运算。
所有时间字段都是 Unix 毫秒（i64），由 store::now_ms() 取 SystemTime::now()。
2.2 SQLite
2.2.1 连接参数
Store::from_connection 打开连接后依次执行：
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;

然后调用 schema::migrate。整个 Store 只有一个 rusqlite::Connection，放在 Mutex 里串行访问。rusqlite 用 bundled（自带 SQLite，含 FTS5）和 backup 特性。
2.2.2 最终结构（user_version = 5）
下面是按 V1..V5 顺序执行迁移后数据库里的实际对象（sqlite_master），列顺序与迁移结果一致：
CREATE TABLE "page" (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    id          TEXT NOT NULL UNIQUE,
    parent_id   TEXT,
    title       TEXT NOT NULL DEFAULT '',
    icon        TEXT,
    cover       TEXT,
    sort_key    TEXT NOT NULL DEFAULT '',
    version     INTEGER NOT NULL DEFAULT 1,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_deleted  INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER,
    trash_root  TEXT,
    content     TEXT NOT NULL DEFAULT '{}',
    plain_text  TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
, props TEXT, has_board INTEGER NOT NULL DEFAULT 0);
CREATE INDEX idx_page_parent ON page(parent_id, is_deleted, sort_key);
CREATE INDEX idx_page_trash ON page(trash_root);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE VIRTUAL TABLE fts_page USING fts5(
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE attachment (
    hash        TEXT PRIMARY KEY,
    filename    TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);

另有 SQLite 自动生成的对象：sqlite_sequence（AUTOINCREMENT 产生）、sqlite_autoindex_page_1（id UNIQUE）、sqlite_autoindex_setting_1、sqlite_autoindex_attachment_1，以及 FTS5 的影子表 fts_page_data、fts_page_idx、fts_page_content、fts_page_docsize、fts_page_config。没有触发器、没有外键、没有视图。全文索引由代码在同一事务里显式维护（见 第 4 章 的"全文索引"一节）。
2.2.3 page 表各列
列
含义与约束
seq
整数主键，AUTOINCREMENT。也是 fts_page 的 rowid。显式 INTEGER PRIMARY KEY 在 VACUUM 后不变，所以索引可以按 rowid 增量维护。排序时作同序键的兜底（ORDER BY sort_key, seq）
id
页面 id，小写 UUID v4 字符串（36 字符，uuid::Uuid::new_v4().to_string()）。对外只暴露它
parent_id
父页面 id，根级为 NULL。无外键：合法性由代码保证；回收站里允许父页面已不存在
title
标题，最多 500 个字符（按 chars().count()），可为空串
icon
图标，NULL 表示无。格式见 2.4.5 节
cover
封面，NULL 表示无。只能是 attachment://<64 位小写十六进制>，见 2.4.6 节
sort_key
同级排序键（fractional indexing），见 2.4.7 节。同级按字节序升序
version
乐观锁版本号，新建为 1。update_page 每次成功写入 +1；移动、收藏、删除、恢复不改
is_favorite
0/1。移入回收站时清 0，恢复时不会恢复
is_deleted
0/1。1 表示在回收站
deleted_at
移入回收站的时间，未删除为 NULL
trash_root
移入回收站时，整棵子树都记为被删除子树的根页面 id；恢复、永久删除、过期清理都按它成组处理。未删除为 NULL
content
编辑器文档 JSON 字符串（TipTap），空页面存 {}。最大 5 MB（按字节），必须是合法 JSON
plain_text
客户端从文档提取的纯文本，只用于搜索和摘要，最大 5 MB
created_at / updated_at
毫秒。updated_at 只在 update_page 成功写入时更新
props
时间线条目属性 JSON（见 2.4.4 节），NULL 表示没有
has_board
0/1，正文里是否含时间线看板块。由服务端从 content 推出，见 2.4.3 节
2.2.4 setting 表
键值表，当前用到的键：
key
value
读取规则
theme
system / light / dark
缺失或不在 THEMES 中时按 system（DEFAULT_THEME）
sidebar_width
十进制整数字符串
解析失败或不在 180..=480 时按 260
sidebar_collapsed
"1" 或 "0"
只有等于 "1" 才算收起
写入统一用 INSERT ... ON CONFLICT(key) DO UPDATE SET value = excluded.value。写入时严格校验（不合法返回 InvalidInput，不写入），读取时宽松（坏值回退默认值）。
2.2.5 fts_page
FTS5 表，存的是预分词文本（不是原文）：title = tokenize::index_text(page.title)、body = tokenize::index_text(page.plain_text)，rowid 等于 page.seq。只有未删除的页面在索引里：移入回收站时删除对应行，恢复时重新写入。分词规则见 第 4 章 的"中文分词"。bm25 排序时标题列权重 10、正文 1。
2.2.6 attachment 表
列
含义
hash
内容的 sha256，64 位小写十六进制，主键
filename
首次上传时的文件名，经 attachment::clean_filename 清理（只取最后一段路径、去控制字符、最多 120 字符、空或 ./.. 变 image）。重复上传不改
mime
按文件头识别出的类型，见 2.5.2 节
size
字节数
created_at
最近一次"用到"的时间：首次上传时写入；重复上传、导入时用到已有附件都刷新为当前时间（只增不减）。清理未使用附件的 24 小时宽限期据此计算
2.3 迁移
2.3.1 机制
版本号存在 PRAGMA user_version，SCHEMA_VERSION = 5，等于 MIGRATIONS 数组长度（debug_assert）。
MIGRATIONS: &[Migration]，每项是 { sql: &'static str, post: Option<fn(&Connection) -> Result<()>> }。post 在 SQL 之后、同一事务内运行，用来做需要 Rust 逻辑的数据整理。
migrate(conn)：读 user_version 为 found；found > SCHEMA_VERSION 返回 Error::SchemaTooNew { found, supported }；否则对每个 target = i + 1 > found 的迁移：开事务（unchecked_transaction）→ execute_batch(sql) → post(&tx) → user_version = target → 提交。每个版本单独一个事务，中途失败停在上一个版本。新库 user_version = 0，依次跑完 V1..V5。
只追加：已发布的迁移 SQL 不得修改，变更一律新增版本。重写时 V1..V5 的 SQL 必须逐字照搬，否则现有用户的库升级结果会不同。
升级前自动备份：Store::open 在迁移前调用 backup::backup_before_migration(conn, data_dir)。仅当 1 <= user_version < SCHEMA_VERSION 时，用 SQLite 在线备份接口（Backup::run_to_completion(256, 0, None)）把整库拷到 backups/before-migrate-v<旧版本>-<UTC>.db.part，成功后改名去掉 .part。新库（0）、已是最新、比程序新的库都不备份。备份失败返回 Error::Archive("数据库需要从第 N 版升级到第 5 版，但升级前的备份失败了（…），为保护数据没有继续。请检查 <dir> 的写入权限和磁盘空间")，不迁移、不改数据，进程启动失败。只备份数据库文件，不含附件。
从备份恢复时，备份里的旧版本快照在临时目录里用同一个 migrate 升级（见 第 4 章），不生成 before-migrate 备份。
2.3.2 各版本
V1：初始结构。
CREATE TABLE page (
    id          TEXT PRIMARY KEY,
    parent_id   TEXT REFERENCES page(id),
    title       TEXT NOT NULL DEFAULT '',
    icon        TEXT,
    cover       TEXT,
    sort_key    TEXT NOT NULL DEFAULT '',
    version     INTEGER NOT NULL DEFAULT 1,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_deleted  INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER,
    content     TEXT NOT NULL DEFAULT '{}',
    plain_text  TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_page_parent ON page(parent_id, sort_key);
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE VIRTUAL TABLE fts_page USING fts5(
    page_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

V2：重建 page 表，加 seq 整数主键与 trash_root，去掉 parent_id 外键；FTS 改为以 rowid = seq 关联；post = reindex_all。
CREATE TABLE page_v2 (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    id          TEXT NOT NULL UNIQUE,
    parent_id   TEXT,
    title       TEXT NOT NULL DEFAULT '',
    icon        TEXT,
    cover       TEXT,
    sort_key    TEXT NOT NULL DEFAULT '',
    version     INTEGER NOT NULL DEFAULT 1,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_deleted  INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER,
    trash_root  TEXT,
    content     TEXT NOT NULL DEFAULT '{}',
    plain_text  TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
INSERT INTO page_v2 (id, parent_id, title, icon, cover, sort_key, version, is_favorite,
                     is_deleted, deleted_at, content, plain_text, created_at, updated_at)
SELECT id, parent_id, title, icon, cover, sort_key, version, is_favorite,
       is_deleted, deleted_at, content, plain_text, created_at, updated_at
FROM page;
DROP TABLE page;
ALTER TABLE page_v2 RENAME TO page;
CREATE INDEX idx_page_parent ON page(parent_id, is_deleted, sort_key);
CREATE INDEX idx_page_trash ON page(trash_root);
DROP TABLE fts_page;
CREATE VIRTUAL TABLE fts_page USING fts5(
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

reindex_all：SELECT seq, title, plain_text FROM page WHERE is_deleted = 0，逐行 INSERT INTO fts_page (rowid, title, body) VALUES (seq, index_text(title), index_text(plain_text))。V1 时代已删除的页面迁移后 trash_root 为 NULL（它们不会出现在回收站列表里，但仍会被"清空回收站"删除）。
V3：附件表。
CREATE TABLE attachment (
    hash        TEXT PRIMARY KEY,
    filename    TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);

V4：时间线（当时是页面类型）。
ALTER TABLE page ADD COLUMN db TEXT;
ALTER TABLE page ADD COLUMN props TEXT;

db 是旧版"时间线页面"的设置 JSON（如 {"view":"timeline","options":[]}），props 是条目属性。
V5：时间线改为正文里的块；post = boards_from_db。
ALTER TABLE page ADD COLUMN has_board INTEGER NOT NULL DEFAULT 0;

boards_from_db 步骤：
SELECT seq, content FROM page WHERE db IS NOT NULL：正文里还没有看板（database::has_board 为假）的，用 database::prepend_board 在最前面插一个 {"type":"timelineBoard","attrs":{"key":"main"}}；然后无论是否改动正文都执行 UPDATE page SET content = ?, version = version + 1 WHERE seq = ?。版本加 1 是为了让基于旧版本的浏览器本地草稿按冲突处理，不会把看板覆盖掉。
SELECT seq, content FROM page WHERE content LIKE '%timelineBoard%'，对 has_board(content) 为真的执行 UPDATE page SET has_board = 1。
ALTER TABLE page DROP COLUMN db;（需要 SQLite ≥ 3.35，bundled 版本满足）。
props 列保留，普通页面的 version、has_board 不变。
2.4 页面正文与派生字段
2.4.1 content：TipTap 文档 JSON
首版整页存储：一页的全部块是一个 TipTap/ProseMirror 文档，序列化为 JSON 字符串存在 page.content。服务端对正文只做四件事：校验（合法 JSON、≤ 5 MB）、推出 has_board、导出 Markdown、扫描附件引用；不校验节点结构，不做块级存储。
服务端代码依赖的节点类型与属性（完整清单见 第 6 章 块编辑器）：
节点 type
关键 attrs
用途
doc
—
根节点，content 为块数组
paragraph、heading
heading.level（1..3）
文字块
bulletList / orderedList / taskList
orderedList.start
列表；子节点 listItem / taskItem（checked: bool）
blockquote、horizontalRule
—

codeBlock
language
子节点是一个 text
details
open: bool
折叠块，子节点固定为 detailsSummary + detailsContent
imageBlock
src（attachment://<hash>）、alt、caption、width
图片块
timelineBoard
key（字符串，标识这个看板在本机记住的界面状态）
时间线看板块，无子节点、无文字
text
text；marks 数组
行内文字
hardBreak
—
行内硬换行
pageLink
id（页面 id）、label（插入时的标题快照）
行内页面链接
marks：bold、italic、strike、underline、code、link（attrs.href）、textStyle（颜色）、highlight（背景色）。
常量：markdown::PAGE_LINK_PREFIX = "pure-note://page/"，markdown::ATTACHMENT_PREFIX = "attachment://"，database::BOARD_NODE = "timelineBoard"。页面 id 格式由 markdown::is_page_id 判定：36 字节，第 8、13、18、23 位是 -，其余是 0-9a-f。
2.4.2 plain_text
plain_text 由客户端随保存请求提交（前端 plainTextOf(editor)），服务端不从 content 重算，只限制 ≤ 5 MB。它是搜索索引和摘要的唯一来源，所以页面 id、看板（renderText 为空）不会进入搜索。
服务端自己生成纯文本只发生在 Markdown 导入：markdown::plain_text(doc)，规则与前端 editor.getText 约定一致：
paragraph、heading、codeBlock、detailsSummary 各成一行，其余节点只递归子节点；
行内：text 取文字，hardBreak 输出 \n，pageLink 输出 label；
各行用 \n 连接，去掉末尾空白。
2.4.3 has_board
database::has_board(content) -> bool：
文本里不含子串 timelineBoard 直接返回 false（绝大多数页面走这条快路径，不解析 JSON）；
解析 JSON，失败返回 false；
递归：节点 type == "timelineBoard" 即为真，否则查 content 数组的每个子节点。任意深度都算（例如放在折叠块的 detailsContent 里）。文字里出现这个词不算。
写入时机：insert_page 按新正文计算；update_page_tracked 只有 patch 带 content 时重算，否则保持旧值。
database::prepend_board(content) -> String：解析正文，type 不是 doc（空对象、坏数据）时换成 {"type":"doc","content":[{"type":"paragraph"}]}；在 content 数组最前面插入 {"type":"timelineBoard","attrs":{"key":"main"}}，没有 content 数组时设为 [看板, 空段落]。只用于 V5 迁移。
2.4.4 props：时间线条目属性
存在子页面的 page.props，JSON 对象，三个字段都可省略：
{"status":"doing","start":"2026-12-15","end":"2026-12-20"}

Rust 类型 database::RowProps { status, start, end: Option<String> }，#[serde(deny_unknown_fields)]，序列化时 None 字段省略，字段顺序固定为 status、start、end。
database::normalize_props(raw) -> Result<Option<String>> 是唯一入口（建页和改页都经过它）：
raw 为空字符串 → Ok(None)（落库 NULL，即清除）。
解析为 JSON，必须是对象（数组会被 serde 按位置解析成结构体，这里显式拒绝）；有未知字段、字段不是字符串都报错。
值为空字符串的字段当作未设置。
status：1..=32 字节，只含 ASCII 字母数字、-、_（check_id）。不要求属于 STATUS_IDS，不认识的状态在界面上归入"无状态"，数据不改。
start、end：is_date：恰好 10 字节 YYYY-MM-DD，各段全是 ASCII 数字，月 1..12，日在当月天数内（含闰年规则），年 1900..=9999。
两个日期都有时要求 end >= start（同格式字符串比较即日期比较）。
三个字段都为空 → Ok(None)；否则返回规范化后的 JSON 字符串（重新序列化，字段顺序固定）。
所有失败都是 Error::InvalidInput（HTTP 400）。database::STATUS_IDS = ["todo", "doing", "done", "cancel"]，顺序即看板分组顺序（界面名称：待开始、进行中、已完成、取消，由前端决定）。
props 不受父页面有没有看板影响：看板移除后属性保留，重新插入后照旧显示。
2.4.5 icon
check_icon（建页与改页都校验，空字符串表示清除，落库 NULL）：
长度 ≤ 128 字节（MAX_ICON_BYTES）；
以 fa: 开头时必须是 fa:<style>:<name>：style ∈ {solid, regular, brands}；name 非空、≤ 64 字节、按 - 切分后每段非空且只含小写 ASCII 字母和数字（所以 a--b、-a、大写、空格都拒绝）；
不以 fa: 开头的任意文字（旧版本的 emoji）只受 128 字节限制。
例：fa:solid:house、fa:regular:face-smile-beam、fa:brands:github、fa:solid:0 合法；fa:light:house、fa:house、fa:solid: 非法。
2.4.6 cover
check_cover：空字符串清除；否则必须是 attachment:// 加 attachment::is_valid_hash 通过的哈希（恰好 64 位 0-9a-f）。外部地址、data:、javascript:、大写哈希、路径穿越一律 InvalidInput。不检查附件是否真的存在。只在 update_page 里能设置，NewPage 没有 cover 字段。
2.4.7 sort_key（sortkey.rs）
同级页面按 sort_key 字节序升序排列（与 SQLite 默认 BINARY 排序一致）。fractional indexing：插入时生成一个介于两个邻居之间的新键，拖拽只改被移动的那一行。
字符集 DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"，BASE = 62，ASCII 升序。
合法键：非空、只含上述字符、不以 0 结尾（保证任意两键之间总能再插入）。
MAX_KEY_LEN = 48：生成的键超过它时调用方重排同级。
key_between(a: Option<&str>, b: Option<&str>) -> Result<String>：校验 a、b 合法且 a < b，否则 InvalidInput；然后：
(None, None) → DIGITS[31]，即 "V"；
(Some(a), None) → after(a)：首位能加 1 就只返回首位加 1 的单字符（V→W→X…，连续追加时长度按对数增长）；首位已是 z 时保留 z 并对剩余部分递归 after，剩余为空时追加 V；
(None, Some(b)) → before(b)：首位下标 > 1 时返回首位减 1 的单字符；首位是 0 或 1 时返回 midpoint("", b)；
(Some(a), Some(b)) → midpoint(a, b)。
midpoint(a, b)（a 可为空视为全 0，b 可为 None 表示无上界；David Greenspan 的实现）：
有 b 时先去掉公共前缀（a 不足的位按 0 补）：前缀长 n > 0 时返回 b[..n] + midpoint(a[n..], b[n..])。
da = a 首位下标（a 空为 0），db = b 首位下标（无 b 为 62）。
db > da + 1：返回单字符 DIGITS[ceil((da + db) / 2)]。
否则若 b 存在且长度 > 1：返回 b[0]（单字符）。
否则返回 DIGITS[da] + midpoint(a[1..], None)。
spread(n)：从 None 起连续 key_between(last, None) 生成 n 个升序键（V, W, X, …, z, zV, zW …），用于重排。
2.5 附件
2.5.1 内容寻址与目录布局
哈希：attachment::hash_hex(data) = sha256 的 64 位小写十六进制。
路径：blob_path(root, hash) = <root>/<hash[0..2]>/<hash>，没有扩展名，root 是数据目录下的 attachments/（Store::open 设为数据库同级的 attachments）。路径只由已校验的哈希派生，不存在路径穿越。
写入：write_blob(root, hash, data)：目标已存在且长度相同直接返回（视为同一内容）；否则建分片目录，写同目录临时文件 .<hash>.<uuid-simple>.tmp，sync_all 后 rename 到目标；失败删除临时文件。长度不一致（残缺文件）会被重写修复。
正文、封面、图标里引用附件一律写 attachment://<hash>，HTTP 读取地址是 /api/v1/attachments/<hash>（见 第 3 章）。
2.5.2 类型与大小
sniff_image(data) 只按文件头识别，不看文件名和客户端声明：
文件头
mime
扩展名
89 50 4E 47 0D 0A 1A 0A
image/png
png
FF D8 FF
image/jpeg
jpg
GIF87a / GIF89a
image/gif
gif
RIFF????WEBP（长度 ≥ 12）
image/webp
webp
????ftyp + avif/avis（长度 ≥ 12）
image/avif
avif
其他（含 SVG、HTML）返回 None → Error::UnsupportedMedia（415）；空文件 InvalidInput。大小上限不在 core：HTTP 上传默认 100 MB（DEFAULT_MAX_UPLOAD_BYTES，--max-upload-mb 1..=4096 可调，超限 413）；Markdown 导入里单张图片 100 MB（transfer::MAX_IMAGE_BYTES）；备份恢复里单个附件 2 GB（backup::MAX_ATTACHMENT_BYTES）。
2.5.3 引用扫描与清理
附件不随页面删除自动清理，只有用户主动触发 remove_unused_attachments。判定规则（cleanup.rs，流程见 第 4 章）：
引用：SELECT content, cover, icon FROM page（包括回收站里的页面），用 extract_refs 在文本里找 attachment: 之后跟至少两个 /（中间可夹 \，即 JSON 转义写法 attachment:\/\/，最多看 8 个字符）再跟恰好 64 位十六进制（大小写都认，按小写记）的位置。
宽限期 UNUSED_GRACE_MS = 24 * 3600 * 1000：未被引用的记录，now - created_at >= 宽限期 才可清理；创建时间在未来时视为仍在宽限期。
孤儿文件：attachments/<两位>/<64 位小写十六进制>、两位分片等于哈希前两位、symlink_metadata 是普通文件、库里没有记录、没被引用、文件 mtime 超过宽限期，才可清理。其他名字、符号链接、目录一律不动。
哈希不合法的库记录跳过（推不出路径）。
2.6 settings.json
数据目录下的本机设置（settings.rs），JSON 对象，由 serde 读写（to_string_pretty）。与库里的 setting 表是两回事：setting 表随备份走，settings.json 是本机进程配置，不进备份。
{
  "browser_access": false,
  "browser_port": 3210,
  "auto_backup": { "enabled": true, "interval_hours": 24, "keep": 7 }
}

字段
类型
默认
校验
browser_access
bool
false
桌面端是否在固定端口额外提供服务
browser_port
u16
3210（DEFAULT_BROWSER_PORT）
1024..=65535
auto_backup.enabled
bool
true

auto_backup.interval_hours
u32
24
1..=720（MIN/MAX_BACKUP_INTERVAL_HOURS）
auto_backup.keep
u32
7
1..=100（MIN/MAX_BACKUP_KEEP）
host
string，可省略
无（None 时不序列化）
只接受 127.0.0.1、localhost、::1、[::1]（is_loopback_host），为局域网访问预留
规则：
结构体和 AutoBackup 都是 #[serde(default)]：缺字段用默认值；未知字段忽略（不加 deny_unknown_fields，旧程序能读新文件）。
Settings::load(dir)：文件不存在返回默认值；读不出（权限等）、JSON 坏、校验不过都返回 Error::Config("<路径>：<原因>")，不回退默认值（否则写了非回环 host 的坏文件能绕过校验）。两个可执行文件启动时先 load 一次，失败即拒绝启动。
Settings::save(dir)：先校验（失败 InvalidInput），写 settings.json.tmp 再 rename，原子替换。
Settings::update(dir, |s| ...)：持进程内静态锁 WRITE_LOCK，load → 修改 → save，返回新值。浏览器访问和自动备份各改各的字段时不会互相覆盖；校验失败文件不变。
2.7 备份包（backup.rs）
整库备份、自动备份、恢复前备份都是同一种 zip：
manifest.json                       Deflated
pure-note.db                        Deflated，large_file
attachments/<hash[0..2]>/<hash>     Stored（图片本身已压缩），large_file

manifest.json（to_vec_pretty）：
{
  "format": "pure-note-backup",
  "version": 1,
  "created_at": 1765446000000,
  "schema_version": 5,
  "pages": 123,
  "attachments": [ { "hash": "<64 hex>", "size": 20480 } ]
}

字段
含义
format
固定 pure-note-backup（FORMAT），不等即"不是 pure-note 的备份文件"
version
包格式版本 FORMAT_VERSION = 1；恢复时 > 1 拒绝
created_at
打包时间（毫秒）
schema_version
快照的 user_version；恢复时 > SCHEMA_VERSION 返回 SchemaTooNew
pages
快照里 page 表总行数（含回收站）
attachments
快照里 attachment 表记录、哈希合法、且文件确实存在的附件，按哈希升序；记录在但文件丢失的不进包，只在 BackupInfo.missing 里计数
pure-note.db 是 SQLite 在线备份接口生成的快照（Backup::new(conn, dst).run_to_completion(256, Duration::ZERO, None)），包含页面、回收站、setting 表、全文索引、附件记录。附件清单取自快照本身，与页面数据同一时刻。
恢复时的上限：MAX_MANIFEST_BYTES = 64 MB、MAX_DB_BYTES = 16 GB、单附件 MAX_ATTACHMENT_BYTES = 2 GB（且不超过清单里声明的大小）、累计解压 MAX_RESTORE_BYTES = 64 GB、条目数 MAX_ENTRIES = 2_000_000；HTTP 层上传上限也是 64 GB。快照校验：PRAGMA integrity_check 必须只返回 ok；1 <= user_version <= 5；必需的表 page、setting、fts_page，版本 ≥ 3 时还要 attachment。完整流程见 第 4 章。
文件名：下载用 pure-note-backup-<UTC>.zip（Store::backup_filename）；自动备份 backups/auto-<UTC>.zip；恢复前 backups/before-restore-<UTC>.zip。自动备份文件名识别规则 auto_stamp：前缀 auto-、后缀 .zip、中间恰好 16 字符，第 9 位 T、第 16 位 Z，其余是数字；只认普通文件（符号链接、目录不算）。
2.8 导出包与导入格式
2.8.1 单页导出（transfer::export_page）
<stem>.md                         Deflated，unix 权限 0644
assets/<hash>.<ext>               Stored，0644，只含正文 imageBlock 引用且文件可读、文件头可识别的图片

<stem> = markdown::safe_file_stem(page.title)：/ \ : * ? " < > | 换成 _，控制字符换成空格；去掉首尾空白和 .；超过 80 个字符截断并去尾部空白；结果为空用 未命名；按 . 切出的第一段大写后是 CON、PRN、AUX、NUL 或 COM<数字>、LPT<数字>（4 字符）时前面加 _。
<ext> 优先取附件记录的 mime 对应扩展名（png/jpg/gif/webp/avif），否则取文件头识别结果。
下载文件名 <stem>.zip。
Markdown 内容规则见 第 4 章 的"Markdown 导出"。
2.8.2 导入输入
POST /api/v1/import 接收 .md、.markdown 或 zip（是否 zip 按文件头 PK\x03\x04 判断，不看扩展名）。HTTP 层上传上限 MAX_IMPORT_BYTES = 4 GB。core 侧限制（transfer.rs）：
常量
值
超限处理
MAX_ENTRIES
20 000 条目
整体拒绝（Archive）
MAX_DEPTH
64 层目录
该条目跳过并提示
MAX_MD_BYTES
5 MB / 个 .md（按实际读到的字节）
该文件跳过并提示；单文件导入时整体拒绝
MAX_IMAGE_BYTES
100 MB / 张
该图片不导入，计入失败数
MAX_TOTAL_BYTES
2 GB 累计解压
整体失败（Archive）
标题
500 字符
截断
Markdown 解析器 markdown::import::MAX_DEPTH = 24：引用、列表、折叠块嵌套超过 24 层的部分摊平到上一层。
2.9 core 对外的 Rust 类型
lib.rs 再导出：AutoBackupInfo, AutoBackupStatus, BackupInfo, RestoreReport, Scratch, CleanupResult, UnusedAttachments, UNUSED_GRACE_MS, Error, Result, Change, ChangeFeed, ChangeKind, Subscription, MAX_SUBSCRIBERS, DataDirLock, is_loopback_host, AutoBackup, Settings, DEFAULT_BROWSER_PORT, Piece, Attachment, NewPage, Page, PageNode, PagePatch, PageRef, Position, SearchHit, SidebarPrefs, Store, TimelineRow, TrashItem, DEFAULT_THEME, SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, THEMES, TRASH_TTL_MS, Export, ImportReport。模块本身也都是 pub mod（如 database::RowProps、backup::Download、settings::settings_path）。HTTP 层把它们转成 DTO（字段名基本一致，见 第 3 章）。
2.9.1 页面
pub struct Page {            // 完整页面，含正文；Serialize
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub cover: Option<String>,
    pub is_favorite: bool,
    pub version: i64,        // 改标题/图标/封面/正文/props 时 +1；移动、收藏不变
    pub content: String,     // TipTap JSON
    pub created_at: i64,
    pub updated_at: i64,
    pub has_board: bool,
    pub props: Option<String>,
}

pub struct PageNode {        // 侧边栏节点，不含正文
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub is_favorite: bool,
    pub has_board: bool,
}

pub struct TimelineRow {     // 看板条目 = 直接子页面
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub props: Option<String>,
    pub has_children: bool,  // 自己也有未删除的子页面
}

pub struct PageRef { pub id: String, pub title: String, pub icon: Option<String> }  // 面包屑项

pub struct TrashItem {       // 回收站里一棵被删除子树的根
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub deleted_at: i64,
    pub page_count: i64,     // 同组页面数，含自身
}

pub enum Position<'a> { #[default] Last, First, After(&'a str), Before(&'a str) }
// After/Before 的参照页面必须是目标父页面下未删除的直接子页面，且不能是被移动的页面自身

#[derive(Default)]
pub struct NewPage<'a> {
    pub parent_id: Option<&'a str>,
    pub title: &'a str,
    pub content: &'a str,      // 空串存为 "{}"
    pub plain_text: &'a str,
    pub position: Position<'a>,
    pub props: Option<&'a str>,  // 经 normalize_props
    pub icon: Option<&'a str>,   // None 或 "" 表示没有图标
}

#[derive(Default)]
pub struct PagePatch<'a> {   // None = 不改；icon/cover/props 传 "" = 清除
    pub title: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub cover: Option<&'a str>,
    pub content: Option<&'a str>,
    pub plain_text: Option<&'a str>,
    pub props: Option<&'a str>,
}

2.9.2 搜索
pub struct SearchHit {
    pub page_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub updated_at: i64,
    pub path: Vec<String>,         // 祖先标题，根在前，不含自身
    pub title_pieces: Vec<Piece>,  // 标题高亮片段（不截断）
    pub snippet: Vec<Piece>,       // 正文摘要片段；无正文时为空
}
pub struct Piece { pub text: String, pub hit: bool }  // 前端按片段渲染，不拼 HTML

2.9.3 设置与偏好
pub struct SidebarPrefs { pub width: u32, pub collapsed: bool }   // 默认 260 / false
pub const THEMES: [&str; 3] = ["system", "light", "dark"];
pub const DEFAULT_THEME: &str = "system";
pub const SIDEBAR_MIN_WIDTH: u32 = 180;
pub const SIDEBAR_MAX_WIDTH: u32 = 480;
pub const SIDEBAR_DEFAULT_WIDTH: u32 = 260;
pub const TRASH_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

pub struct Settings { pub browser_access: bool, pub browser_port: u16, pub auto_backup: AutoBackup, pub host: Option<String> }
pub struct AutoBackup { pub enabled: bool, pub interval_hours: u32, pub keep: u32 }

2.9.4 附件、清理、备份、导入导出
pub struct Attachment { pub hash: String, pub filename: String, pub mime: String, pub size: i64, pub created_at: i64 }

pub struct UnusedAttachments {   // 预览
    pub total: usize,            // 库里记录总数
    pub in_use: usize,           // 被引用的记录数（含回收站页面）
    pub unused: usize, pub unused_bytes: u64,        // 可清理的有记录附件
    pub orphan_files: usize, pub orphan_bytes: u64,  // 可清理的无记录文件
    pub protected: usize,        // 未被引用但在宽限期内（记录与孤儿文件都算）
}
pub struct CleanupResult { pub removed: usize, pub orphans_removed: usize, pub freed_bytes: u64, pub failed: usize }

pub struct BackupInfo { pub pages: i64, pub attachments: usize, pub missing: usize }
pub struct RestoreReport { pub pages: i64, pub attachments: usize, pub previous_backup: String } // 文件名，在 backups/ 下
pub struct AutoBackupInfo { pub filename: String, pub pages: i64, pub attachments: usize, pub removed: usize }
pub struct AutoBackupStatus { pub last_ok_ms: Option<i64>, pub last_file: Option<String>, pub last_error: Option<String> } // 仅内存
pub struct Download { pub file: File, pub len: u64, pub filename: String, pub info: BackupInfo } // 文件路径已删除
pub type Scratch = tempfile::NamedTempFile;   // 数据目录下 .upload-*，丢弃即删

pub struct Export { pub filename: String, pub bytes: Vec<u8> }   // 单页导出 zip
pub struct ImportReport {
    pub pages: usize,            // 新建页面总数
    pub images: usize,           // 导入图片数（去重后）
    pub root_ids: Vec<String>,   // 放在导入目标下的顶层页面，按顺序
    pub notes: Vec<String>,      // 提示文字，去重
}

2.9.5 变更通知与进程锁
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangeKind {
    Page { id: String, version: i64, tree: bool },
    Tree { #[serde(skip_serializing_if = "Option::is_none")] id: Option<String> },
    Reset,
}
pub struct Change { pub seq: u64, #[serde(flatten)] pub kind: ChangeKind, pub origin: Option<String> }
// 序列化例：{"seq":7,"kind":"page","id":"abc","version":3,"tree":true,"origin":"t1"}
//           {"seq":8,"kind":"tree","origin":null}    {"seq":1,"kind":"reset","origin":null}
pub const MAX_SUBSCRIBERS: usize = 64;

pub struct DataDirLock { /* 持有 .lock 文件句柄 */ }  // path() 返回锁文件路径

2.9.6 错误
pub enum Error {
    Db(rusqlite::Error),          // "数据库错误: …"
    Io(std::io::Error),           // "IO 错误: …"
    Locked(PathBuf),              // "数据目录已被另一个 pure-note 进程占用: …"
    NotFound(String),             // "页面不存在: …"（附件也用它，内容为 "附件 <hash>"）
    SchemaTooNew { found: i64, supported: i64 },
    InvalidInput(String),         // "参数不合法: …"
    Conflict { current: i64 },    // "页面已在别处被修改（当前版本 N）"
    Cycle,                        // "不能把页面移动到自己或它的子页面下"
    UnsupportedMedia,             // "不支持的文件类型，目前只接受 PNG、JPEG、GIF、WebP、AVIF 图片"
    Config(String),               // "设置文件有误: …"
    Busy,                         // "另一个备份、恢复、导入或附件清理正在进行，请稍后再试"
    Archive(String),              // "压缩包有误: …"
    NoAttachmentDir,              // "未配置附件目录"
}
pub type Result<T> = std::result::Result<T, Error>;

thiserror 派生，Display 文案即上面注释（中文，会原样返回给前端）。From<zip::ZipError>：ZipError::Io 转 Io，其余转 Archive(e.to_string())。错误到 HTTP 状态码的映射见 4.1.2 节。
第 3 章 HTTP 接口规范
本章覆盖 pure-note 服务对外的全部 HTTP 接口：/api/v1 下的 26 个路径（35 个方法）、GET /api/v1/openapi.json、SSE 事件流、静态资源与 SPA 回退，以及所有请求共用的校验、错误格式、安全头和缓存规则。存储与业务规则的实现细节见 第 4 章，表结构与正文 JSON 见 第 2 章，前端如何使用这些接口见 第 5 章。
权威来源：请求与响应结构以 openapi/openapi.json（utoipa 生成）为准；本文补充 OpenAPI 表达不了的东西（中间件、纯文本错误、副作用、事件、端口权限）。字段名、状态码、头名称都与 crates/server 的代码一致。
3.1 通用约定
3.1.1 服务形态与端口
形态
监听
AppState
说明
独立服务 pure-note-server
127.0.0.1:<--port>（默认 3210），尽力同端口监听 [::1]
AppState::new(store, port)：access = None，manage_allowed = true
无桌面外壳，可以恢复备份、改自动备份、清理附件；/access 报告 available: false
桌面端内部端口
127.0.0.1:<随机端口>（bind_loopback(0)）
.with_access(access)：access_writable = true，manage_allowed = true
窗口只用这个端口
桌面端浏览器端口
127.0.0.1:<browser_port>（默认 3210），开启"本机浏览器访问"后才存在
.with_readonly_access(access)：access_writable = false，manage_allowed = false
与内部端口共用同一个 Store（同一份数据、同一条事件通道）
每个监听端口各有一份 AppState，port 字段就是该端口，Host 校验按它比对。桌面端的浏览器端口由 BrowserAccess 管理（见 3.2.9 节 与 第 7 章）。
3.1.2 请求与响应格式
基础路径 /api/v1。除上传、下载、事件流外，请求体与响应体都是 JSON（Content-Type: application/json）。
时间字段（created_at、updated_at、deleted_at、last_ok_ms）是 Unix 毫秒时间戳（i64）。
页面 id 是 UUID v4 字符串（导入时由服务端预分配，格式同样是页面 id）。附件 hash 是 64 位小写十六进制 sha256。
响应里标为 nullable 的字段总是出现，没有值时为 null，不会省略（例如没有图标时 "icon": null）。
请求里的可选字段可以省略；UpdatePageRequest 里省略表示"不改"，传空字符串对 icon、cover、props 表示"清除"。
路径参数 {id} 在前端用 encodeURIComponent 编码。
3.1.3 中间件顺序
build_router（crates/server/src/lib.rs）从外到内：
顺序
层
作用范围
行为
1
CompressionLayer（gzip）
全部
DefaultPredicate 且 NotForContentType("application/zip")：zip 不压缩；DefaultPredicate 本身不压缩 text/event-stream、图片和 32 字节以下的响应
2
guard::security_headers
全部，含被拒绝的响应
补安全头（3.1.10 节）
3
guard::check_host
全部，含静态资源和事件流
1.4
4
guard::check_write_origin
全部
1.5
5
guard::authenticate
仅 /api/v1
鉴权占位，首版直接放行；以后接入认证只改这里，不改路由
—
路由 / fallback(assets::serve)

/api/v1 嵌套路由；其余路径走静态资源（3.1.12 节）
3.1.4 Host 校验（防 DNS rebinding）
Host 头必须是 <名称>:<端口>，名称只能是 localhost、127.0.0.1、[::1]，端口必须等于当前监听端口。缺少 Host、没有端口、端口不同、其他域名（含 localhost.evil.com）一律返回 403，响应体为纯文本 Host 不被允许。
3.1.5 写请求校验（防跨站写）
写请求指方法不是 GET、HEAD、OPTIONS 的请求：
Origin：带了 Origin 头时，必须严格等于 http://<Host 头原值>，否则 403，纯文本 Origin 不被允许。没有 Origin 头的请求（curl、测试客户端）不检查这一项。
Content-Type：
Content-Type 以 application/json 开头：通过；
没有 Content-Type：只有在 Content-Length 缺失或为 0 时通过（空 POST、DELETE）；
其他：如果是上传例外则通过，否则 415，纯文本 写请求须使用 application/json。
上传例外：方法为 POST、路径完全等于以下之一、且带 X-Pure-Note-Upload 头（值不限，前端发 1）：
/api/v1/attachments
/api/v1/import
/api/v1/backup/restore
这个头不能用来绕过其他写接口的 JSON 要求（例如 POST /api/v1/pages 带上它、用 text/plain 仍是 415）。跨站页面发自定义头需要 CORS 预检，而服务不开 CORS，所以第三方网页发不出这种请求。
Host 校验在 Origin 校验之前执行：Host 不合法时直接 403，不再看 Origin。
3.1.6 自定义请求头
头
方向
用途
X-Pure-Note-Upload
请求
原始字节上传的必需标记（3.1.5 节 第 3 条）
X-Filename
请求
上传文件名，encodeURIComponent 编码；服务端按 %XX 解码（非法序列原样保留，按 UTF-8 宽松转换）。用于 attachments（存为附件文件名）和 import（判断扩展名、作为无标题时的页面名）。backup/restore 不读它
X-Pure-Note-Client
请求
发起写入的标签页标识。服务端只接受 1 到 64 个 [A-Za-z0-9_-] 字符，否则当作没有；成功的写入把它原样放进事件的 origin，订阅者据此忽略自己触发的事件（3.3 节）
X-Accel-Buffering: no
响应
事件流，防止代理缓冲
3.1.7 请求体大小限制
接口
上限
超限时
POST /api/v1/attachments
max_upload_bytes：默认 100 MB（DEFAULT_MAX_UPLOAD_BYTES）；独立服务用 --max-upload-mb <1..4096> 调整，桌面端固定默认值。通过 DefaultBodyLimit::max 只放开这一个路由
413，axum 自带的纯文本响应
POST /api/v1/import
4 GB（MAX_IMPORT_BYTES）。请求体边收边写到数据目录下的暂存文件（.upload- 前缀），不进内存
413，JSON {"error":"文件超过 4 GB"}
POST /api/v1/backup/restore
64 GB（MAX_RESTORE_BYTES），同样流式落盘
413，JSON {"error":"文件超过 64 GB"}
其余所有 JSON 接口
axum 默认 2 MB
413，axum 纯文本
注意：Core 允许正文和纯文本各 5 MB（MAX_BLOB_BYTES），但经 HTTP 保存页面时整个 JSON 请求体受 2 MB 默认上限约束，实际可保存的页面大小以 2 MB 为准。
上传和导入、恢复的请求体为空时返回 400（附件：参数不合法: 文件为空；导入、恢复：文件为空）。
3.1.8 错误体与状态码
服务端主动返回的错误都是 JSON：
{ "error": "页面不存在: 3f2b…" }

即 ErrorBody { error: string }。保存页面版本冲突时是 ConflictBody，多一个字段：
{ "error": "页面已在别处被修改（当前版本 7）", "current_version": 7 }

Core 错误到 HTTP 的映射（impl From<CoreError> for ApiError）：
Core 错误
状态码
error 文本
NotFound(x)
404
页面不存在: <x>（附件也用这个变体，x 为 附件 <hash>）
InvalidInput(m)
400
参数不合法: <m>
Cycle
400
不能把页面移动到自己或它的子页面下
Archive(m)
400
压缩包有误: <m>
SchemaTooNew { found, supported }
400
数据库版本 <found> 高于当前程序支持的版本 <supported>，请升级程序
UnsupportedMedia
415
不支持的文件类型，目前只接受 PNG、JPEG、GIF、WebP、AVIF 图片
Busy
409
另一个备份、恢复、导入或附件清理正在进行，请稍后再试
Conflict { current }
409
ConflictBody，error 为 页面已在别处被修改（当前版本 <current>）
其他（Db、Io、Config、NoAttachmentDir、Locked、阻塞任务失败）
500
固定为 内部错误，详细原因只写日志，不返回给客户端
例外：PUT /api/v1/settings/auto-backup 的取值越界把 InvalidInput 的原始消息直接返回，不带 参数不合法:  前缀（见 3.2.11 节）。
不是 JSON 的错误响应（前端拿不到 error 字段时回退到 statusText）：
场景
状态码
响应体
Host 不合法
403
纯文本 Host 不被允许
跨站 Origin
403
纯文本 Origin 不被允许
写请求类型不对
415
纯文本 写请求须使用 application/json
/api/ 下未匹配的路径
404
纯文本 not found
带扩展名但不存在的静态资源
404
纯文本 not found
前端未构建时访问页面
404
纯文本 前端资源未构建，请先运行 pnpm build
axum Json 提取失败：JSON 语法错误
400
axum 纯文本
axum Json 提取失败：缺必填字段、类型不对（如缺 base_version、theme: 1、interval_hours: -1）
422
axum 纯文本
超过 axum 请求体上限（附件上传、普通 JSON 接口）
413
axum 纯文本
不支持的方法
405
axum 默认
OpenAPI 里把附件上传的 413 标为 ErrorBody，实际是 axum 的纯文本；重写时保持这个行为即可，前端两种都能处理。
3.1.9 端口权限
能力
独立服务
桌面内部端口
桌面浏览器端口
页面、回收站、搜索、附件、导入、单页导出、整库备份下载、偏好、事件流
可用
可用
可用
PUT /access
403（available: false）
可用
403
POST /backup/restore
可用
可用
403
PUT /settings/auto-backup、POST /backup/auto
可用
可用
403
POST /maintenance/attachments
可用
可用
403
前端靠这些字段决定是否显示入口：GET /health 的 can_restore、GET /access 的 writable、自动备份状态和附件清理预览里的 writable，三者在同一端口上的取值与 manage_allowed / access_writable 一致。
3.1.10 CORS 与安全响应头
不启用 CORS：不处理预检，任何响应都不带 Access-Control-* 头。
security_headers 给每个响应（包括 403、404、415）补下列头，处理函数已经设置的同名头不覆盖：
头
值
Content-Security-Policy
default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'（guard::PAGE_CSP）
X-Content-Type-Options
nosniff
X-Frame-Options
DENY
Referrer-Policy
no-referrer
Cross-Origin-Resource-Policy
same-origin
附件下载自带更严格的 CSP（sandbox; default-src 'none'; img-src 'self'），因为"不覆盖"规则，响应里只有这一条 CSP。页面 CSP 不允许内联脚本，所以首屏主题脚本必须是独立文件（见 第 5 章）。
3.1.11 缓存头
响应
Cache-Control
web/dist/assets/*（带哈希的构建产物）
public, max-age=31536000, immutable
index.html 及其他静态文件
no-cache
附件 GET /attachments/{hash}
public, max-age=31536000, immutable（内容由哈希决定）
单页导出、整库备份 zip
no-store
事件流
no-store
其余 JSON 接口
不设置
3.1.12 静态资源与 SPA 回退
前端构建产物 web/dist 用 rust-embed（#[folder = "../../web/dist"]）打进二进制。fallback(assets::serve) 处理所有没被 /api/v1 路由匹配的请求：
路径（去掉开头的 /）以 api/ 开头 → 404 not found，不回退到首页。
路径非空且不是 index.html：嵌入文件里有就返回，Content-Type 按扩展名推断（mime_guess），缓存头见 3.1.11 节。
找不到且最后一段带 . → 404 not found（避免把 html 当 js 返回）。
其他路径（/、/index.html、/p/<id>、/trash 等）→ 返回 index.html，Content-Type: text/html，Cache-Control: no-cache。返回前把已保存的主题写进根元素：<html lang="zh-CN"> 变成 <html lang="zh-CN" data-pref="dark">。只写入 system、light、dark 三个固定值之一；读主题失败时原样返回。
没有构建前端（嵌入目录里没有 index.html）→ 404，纯文本 前端资源未构建，请先运行 pnpm build。
3.2 端点
每个端点列出：请求、响应、状态码、副作用。"事件"一栏指成功后发布到 SSE 的变更（3.3 节）；失败的请求不发事件，也不占用序号。除特别说明，响应 Content-Type 为 application/json。
3.2.1 健康检查
GET /api/v1/health
响应 200 HealthResponse：
字段
类型
说明
status
string
固定 "ok"
version
string
程序版本（CARGO_PKG_VERSION，当前 1.0.0）
schema_version
int64
数据库 PRAGMA user_version，当前 5
can_restore
bool
当前端口能否恢复备份（manage_allowed）；浏览器端口为 false
{ "status": "ok", "version": "1.0.0", "schema_version": 5, "can_restore": true }

3.2.2 页面树与收藏
GET /api/v1/tree
返回全部未删除页面（不含回收站），一维数组 PageNodeDto[]，按 sort_key, seq 排序（同级顺序正确，前端按 parent_id 组树）。
PageNodeDto：
字段
类型
说明
id
string

parent_id
string | null
null 为根级
title
string
可能为空字符串，前端显示"无标题"
icon
string | null
fa:<solid|regular|brands>:<名称> 或旧版 emoji
is_favorite
bool

has_board
bool
正文里有时间线看板（由正文推出）
GET /api/v1/favorites
收藏的未删除页面，PageNodeDto[]，按 updated_at DESC, seq DESC。
3.2.3 页面
POST /api/v1/pages 新建页面
请求 CreatePageRequest（所有字段可选）：
字段
类型
默认
约束
parent_id
string | null
null
必须是未删除页面，否则 404
title
string
""
不超过 500 个字符（按 Unicode 字符计）
content
string
""
编辑器文档 JSON 字符串；空字符串存为 {}；必须是合法 JSON，不超过 5 MB
plain_text
string
""
用于搜索，不超过 5 MB
place
PlaceDto
末尾
见下
props
string | null
null
条目属性 JSON，见"props 格式"
icon
string | null
null
见"icon 格式"；null 或 "" 表示无图标
PlaceDto（同级位置）：
字段
类型
说明
first
bool，默认 false
放到最前
after
string | null
放到这个页面之后，必须是目标父页面下的未删除直接子页面
before
string | null
放到这个页面之前，要求同上
三者最多指定一个，否则 400：first、after、before 只能指定其中一个（这条消息不带 参数不合法: 前缀）。都不传表示放到末尾。参照页面不在目标父页面下时 400：参数不合法: 参照页面 <id> 不在目标父页面下。未知字段被忽略（例如 {"at":"last"} 等同于不传）。
icon 格式：不超过 128 字节；以 fa: 开头时必须是 fa:<solid|regular|brands>:<名称>，名称 1 到 64 字节，由 - 连接的非空段组成，每段只含小写字母和数字；不以 fa: 开头的短文字（旧版 emoji）照样接受。不合法时 400，如 fa:light:rocket。
props 格式：JSON 对象字符串，只允许 status、start、end 三个键（多余的键拒绝），值都可省略；空字符串值视为未设置。status 为 1 到 32 个 [A-Za-z0-9_-] 字符（界面上用 todo、doing、done、cancel，服务端不限定取值）；start、end 为真实存在的 YYYY-MM-DD 日期，年份 1900 到 9999；两者都有时 end 不得早于 start。服务端规范化后存储（键顺序固定为 status、start、end，去掉空值）；全部为空时存 null。请求里传空字符串 "" 表示清除。
响应 201 PageDto：
字段
类型
说明
id
string
新页面 UUID
parent_id
string | null

title
string

icon
string | null

cover
string | null
attachment://<hash> 或 null
is_favorite
bool

version
int64
新页面为 1
content
string
文档 JSON 字符串
created_at、updated_at
int64
毫秒时间戳
has_board
bool

props
string | null
规范化后的属性 JSON
状态码：201；400 参数不合法；404 父页面不存在。事件：tree，id 为新页面 id。
POST /api/v1/pages
Content-Type: application/json
X-Pure-Note-Client: 3f9c0a1b2c3d4e5f60718293

{"parent_id":"7b1e…","title":"","icon":"fa:solid:rocket","place":{"after":"c2d4…"}}

GET /api/v1/pages/{id} 读取页面
响应 200 PageDto。回收站里的页面也返回 404（页面不存在: <id>）。
PUT /api/v1/pages/{id} 保存页面
请求 UpdatePageRequest：
字段
类型
必填
说明
base_version
int64
是
客户端持有的版本号；缺少时 axum 返回 422
title
string
否
不超过 500 字符
icon
string
否
"" 清除；格式同新建
cover
string
否
"" 清除；否则必须是 attachment://<64 位小写十六进制>，其他取值（外部地址、格式不对的哈希）400：参数不合法: 封面只能是上传到本库的图片。不检查附件是否存在
content
string
否
合法 JSON，不超过 5 MB；保存时重新计算 has_board（任意层级出现 {"type":"timelineBoard"} 即为 true）
plain_text
string
否
不超过 5 MB；与 title 任一出现时更新全文索引
props
string
否
"" 清除；格式同新建
处理顺序：先校验各字段格式（不合法 400，不看版本）；再在事务里读当前版本：页面不存在或在回收站 404；version != base_version 时 409 ConflictBody，不写入任何内容；所有可选字段都没传时不写库，直接返回当前页面，版本不变（但仍会发一条 page 事件，tree 为 false）；否则写入，version + 1，updated_at 设为当前时间。
响应 200 PageDto（新版本）。状态码：200、400、404、409、422。
事件：page，带 id、新 version、tree。tree = true 的条件：请求里出现了 title、icon 或 props 中的任何一个（不论值是否变化），或者这次保存让 has_board 由 false 变 true、由 true 变 false。只改 content、plain_text、cover 且看板标记不变时 tree = false。
PUT /api/v1/pages/7b1e…
Content-Type: application/json

{"base_version":3,"title":"周计划","content":"{\"type\":\"doc\",\"content\":[]}","plain_text":""}

冲突响应：
HTTP/1.1 409 Conflict
Content-Type: application/json

{"error":"页面已在别处被修改（当前版本 4）","current_version":4}

DELETE /api/v1/pages/{id} 移入回收站
把页面及其全部未删除后代移入回收站（记录 deleted_at、trash_root = id，取消收藏，移出全文索引）。无请求体。
响应 200 CountDto：{"count": <移入回收站的页面数，含自身>}。状态码：200；404 页面不存在或已在回收站。事件：tree，id 为该页面。
POST /api/v1/pages/{id}/move 移动
请求 MovePageRequest：
字段
类型
说明
parent_id
string | null
新父页面；省略或 null 表示根级
place
PlaceDto
同新建；参照页面不能是被移动的页面自身（400）
移动不改变页面的 version，不会让正在编辑该页面的客户端产生冲突。
响应 200 PageNodeDto（移动后的节点）。状态码：200；400 位置参数互斥、参照页面不对、或目标父页面是自己或自己的后代（不能把页面移动到自己或它的子页面下）；404 页面或目标父页面不存在。事件：tree，id 为被移动的页面。
{"parent_id":"7b1e…","place":{"first":true}}

PUT /api/v1/pages/{id}/favorite 收藏
请求 FavoriteRequest：{"favorite": true}（favorite 必填 bool）。不改变 version。
响应 200 PageNodeDto。状态码：200；404。事件：tree，id 为该页面。
GET /api/v1/pages/{id}/breadcrumbs 面包屑
响应 200 PageRefDto[]，从根到该页面（含自身）。PageRefDto：id、title、icon（nullable）。状态码：200；404。
GET /api/v1/pages/{id}/rows 时间线条目
返回该页面的直接子页面（未删除），按页面树顺序（sort_key, seq）。不要求页面已保存了看板。
响应 200 TimelineRowDto[]：
字段
类型
说明
id
string

title
string

icon
string | null

props
string | null
{"status":..,"start":"YYYY-MM-DD","end":"YYYY-MM-DD"}，各项可缺
has_children
bool
该子页面自己是否还有未删除的子页面
状态码：200；404 页面不存在。
GET /api/v1/pages/{id}/export 导出单页为 Markdown
生成 zip：<文件名>.md 加 assets/<hash>.<扩展名>（只含正文引用、文件存在且能识别为图片的附件）。文件名由标题经 safe_file_stem 处理：/ \ : * ? " < > | 换成 _，控制字符换成空格，去掉首尾空白和点，最长 80 字符，为空时用 未命名，Windows 保留名（CON、PRN、AUX、NUL、COM0-9、LPT0-9，按点之前的部分判断）前加 _。zip 文件名为 <stem>.zip。转换规则见 第 4 章。
响应 200，响应头：
头
值
Content-Type
application/zip
Content-Length
zip 字节数
Content-Disposition
attachment; filename="<ASCII 回退>"; filename*=UTF-8''<百分号编码>。ASCII 回退把 [A-Za-z0-9._-] 以外的字符换成 _；百分号编码对同一集合以外的每个 UTF-8 字节写 %XX（大写十六进制）。例如标题"带图"得到 filename*=UTF-8''%E5%B8%A6%E5%9B%BE.zip
Cache-Control
no-store
X-Content-Type-Options
nosniff
不压缩（zip 排除在 gzip 之外，保证下载有总大小）。状态码：200；404。无事件。前端用隐藏的 <a download> 指向这个地址触发下载（exportUrl(id)）。
3.2.4 回收站
回收站以"被删除的子树"为单位：每次 DELETE /pages/{id} 形成一个以 id 为根（trash_root）的条目。
GET /api/v1/trash
响应 200 TrashItemDto[]，每个子树只列出根页面，按 deleted_at DESC, seq DESC：
字段
类型
说明
id
string
子树根页面 id
title
string

icon
string | null

deleted_at
int64

page_count
int64
随它一起删除的页面总数，含自身
POST /api/v1/trash/{id}/restore 恢复
id 必须是回收站里某个子树的根，否则 404。原父页面还在（未删除）时放回原父页面末尾，否则放到根级末尾；整个子树恢复并重建全文索引。收藏状态不恢复（删除时已清掉）。无请求体。
响应 200 CountDto（恢复的页面数）。事件：tree，id 为该页面。
DELETE /api/v1/trash/{id} 永久删除一个子树
id 必须是回收站里的子树根，否则 404。响应 200 CountDto（删除的行数）。事件：tree，id 为该页面。附件文件不随之删除（见 3.2.12 节）。
DELETE /api/v1/trash 清空回收站
永久删除所有 is_deleted = 1 的页面。响应 200 CountDto。事件：tree，不带 id。回收站为空时也返回 200 {"count":0} 并发事件。
后台任务另外每 6 小时（启动时立即执行一次）永久删除 deleted_at 早于 30 天的子树，不发事件。
3.2.5 搜索
GET /api/v1/search?q=<词>&limit=<n>
参数
类型
说明
q
string，可省略
搜索词；为空或分词后没有有效词时返回 []
limit
整数，可省略
默认 20，夹到 1 到 100（limit=0 按 1 处理）
搜索词里的 FTS5 语法字符（"、*、(、AND、NEAR、-、OR 等）不会报错，按普通文字处理。不含回收站里的页面。排序与分词见 第 4 章。
响应 200 SearchHitDto[]：
字段
类型
说明
page_id
string

title
string

icon
string | null

updated_at
int64

path
string[]
祖先标题，从根到父页面，不含自身
title_pieces
PieceDto[]
标题切成片段
snippet
PieceDto[]
正文摘要（约 80 字符），没有正文时为空数组
PieceDto：text（原文，不做 HTML 转义）、hit（是否命中关键词）。前端按片段渲染，不拼 HTML。
[{"page_id":"…","title":"搜索方案","icon":null,"updated_at":1765860000000,"path":["项目"],
  "title_pieces":[{"text":"搜索方案","hit":false}],
  "snippet":[{"text":"我们用 FTS5 做","hit":false},{"text":"全文搜索","hit":true},{"text":"，中文按二元组分词。","hit":false}]}]

3.2.6 附件
页面内容里引用附件写作 attachment://<hash>，前端渲染时换成 /api/v1/attachments/<hash>。
POST /api/v1/attachments 上传图片
请求体是文件原始字节。必需的头：X-Pure-Note-Upload: 1（缺少时 415 写请求须使用 application/json）；建议 Content-Type: application/octet-stream（服务端不采信）；X-Filename: <encodeURIComponent(文件名)>（可省略）。
服务端行为：
请求体为空 → 400。
按文件头识别类型，只接受 PNG（89 50 4E 47 0D 0A 1A 0A）、JPEG（FF D8 FF）、GIF（GIF87a/GIF89a）、WebP（RIFF....WEBP）、AVIF（第 4 到 8 字节 ftyp，第 8 到 12 字节 avif 或 avis）。SVG、HTML、文本等一律 415，即使客户端声明 image/png；被拒绝的内容不落盘。
计算 sha256，在持有数据库锁时写文件 attachments/<hash 前两位>/<hash>（先写同目录临时文件 .<hash>.<uuid>.tmp 并 fsync，再改名；目标已存在且长度相同时跳过）。
已有同 hash 记录：刷新其 created_at（清理保护期据此计算），返回原记录（原文件名、原 MIME）；否则插入新记录。文件名取最后一段路径、去控制字符、最长 120 字符、去首尾空白，为空或为 .、.. 时用 image。
响应 201 AttachmentDto（新建和重复上传都是 201）：
字段
类型
说明
hash
string
64 位小写十六进制
filename
string
清理后的文件名
mime
string
识别出的类型，如 image/png
size
int64
字节数
reference
string
attachment://<hash>
url
string
/api/v1/attachments/<hash>
状态码：201；400 空文件；403 跨站 Origin；413 超过上传上限（不落盘）；415 类型不支持或缺上传头；500 未配置附件目录（内部错误）。无事件（页面保存时才产生变更）。
POST /api/v1/attachments
Content-Type: application/octet-stream
X-Pure-Note-Upload: 1
X-Filename: %E6%88%AA%E5%9B%BE.png

<PNG 字节>

{"hash":"9f86d0…","filename":"截图.png","mime":"image/png","size":18,
 "reference":"attachment://9f86d0…","url":"/api/v1/attachments/9f86d0…"}

GET /api/v1/attachments/{hash} 读取附件
hash 不是恰好 64 位小写十六进制（大写、长度不对、..%2F 等）→ 404，路径只由合法哈希派生，不存在路径穿越。库里没有记录 → 404；有记录但文件不在 → 404（附件文件缺失），前端显示占位，重新上传同一内容可恢复。
成功时用 tower_http::services::ServeFile 返回文件，支持 Range（206 Partial Content + Content-Range）和条件请求。响应头：
头
值
Content-Type
记录里的 mime（解析失败时 application/octet-stream）
Cache-Control
public, max-age=31536000, immutable
X-Content-Type-Options
nosniff
Content-Security-Policy
sandbox; default-src 'none'; img-src 'self'
3.2.7 外观偏好
GET /api/v1/preferences
响应 200 PreferencesDto：{"theme": "system" | "light" | "dark"}。没保存过或库里的值不认识时返回 system。
PUT /api/v1/preferences
请求 PreferencesDto：{"theme":"dark"}。只接受 system、light、dark，其他字符串 400（参数不合法: 主题只能是 system、light 或 dark，收到 "<前 20 个字符>"），缺字段或类型不对 422；失败时保留旧值。响应 200 PreferencesDto（保存后的值）。两个端口都可写。无事件（其他窗口刷新页面后通过首页的 data-pref 拿到新主题）。
3.2.8 侧边栏偏好
保存在库里（setting 表的 sidebar_width、sidebar_collapsed），因为桌面窗口每次启动端口不同，浏览器本地存储记不住。
GET /api/v1/preferences/sidebar
响应 200 SidebarDto：{"width": 260, "collapsed": false}。没保存过或库里的值不合法时用默认值（宽 260，不收起）。
PUT /api/v1/preferences/sidebar
请求 SidebarDto，两个字段都必填：width（整数，180 到 480，超出 400，不截断）、collapsed（bool）。响应 200 SidebarDto。无事件。
3.2.9 本机浏览器访问
GET /api/v1/access
响应 200 AccessDto：
字段
类型
说明
available
bool
运行形态是否支持（桌面端 true，独立服务 false）
writable
bool
当前端口能否修改（只有桌面内部端口为 true）
enabled
bool
浏览器端口当前是否在运行
port
uint16
正在使用的端口；未运行时为已保存的端口（默认 3210）；独立服务为 0
url
string | null
enabled 时为 http://localhost:<port>，否则 null
error
string | null
最近一次启动失败的原因；成功启动或主动关闭后清空
独立服务返回 {"available":false,"writable":false,"enabled":false,"port":0,"url":null,"error":null}。
PUT /api/v1/access
请求 SetAccessRequest：enabled（bool，必填）、port（uint16，可省略，省略时用已保存的端口）。
当前端口不可写或独立服务 → 403：只能在桌面应用的窗口里修改浏览器访问设置。
开启：端口小于 1024 → 400：端口需要在 1024 到 65535 之间。已在同一端口运行时视为成功；端口变了先停旧的。先绑定再写 settings.json：绑定失败 → 409：端口 <n> 无法使用：<原因>。可换一个端口再试，不会留下"已开启"的记录（旧端口已经停掉，error 记下原因）。写设置失败 → 停掉刚启动的端口，500：设置保存失败。
关闭：停止浏览器端口（优雅关闭，2 秒后强制中止，空闲的 keep-alive 连接不会让它挂住），端口立即释放；写 browser_access: false。
修改立即生效，不需要重启；设置在重启后按 settings.json 恢复，恢复失败不阻止启动，原因放在 error。
响应 200 AccessDto（修改后的状态）。无事件。
3.2.10 导入
POST /api/v1/import?parent=<页面 id>
请求体为文件原始字节（.md、.markdown 或 .zip），头同附件上传：X-Pure-Note-Upload: 1、X-Filename: <编码后的文件名>，Content-Type: application/octet-stream。parent 可省略（导入到根级）。
是否为 zip 按文件头（PK\x03\x04）判断，不看扩展名；不是 zip 时文件名必须以 .md 或 .markdown 结尾（大小写不敏感）。与备份、恢复、附件清理互斥。整棵树在一个事务里写入，失败时不留任何页面。转换规则、zip 限制（条目 20000、深度 64、单个 .md 5 MB、单张图片 100 MB、解压后累计 2 GB）、wolai 链接与层级恢复见 第 4 章。
响应 201 ImportDto：
字段
类型
说明
pages
uint
新建的页面数
images
uint
导入的图片数
root_ids
string[]
顶层新页面的 id（单个 .md 时只有一个）
notes
string[]
给用户看的提示（跳过的文件、外部图片、转换的链接数、移动的页面数等）
状态码：201；400（空文件 文件为空、类型不支持 参数不合法: 只能导入 .md、.markdown 文件或 .zip 压缩包、单个 .md 超过 5 MB、损坏的 zip 或 zip 里没有 Markdown 压缩包有误: …、上传中断 上传中断）；403 跨站；404 parent 不存在；409 另一个备份、恢复、导入或清理正在进行；413 超过 4 GB；415 缺上传头。
事件：tree，不带 id（整树刷新）。
POST /api/v1/import?parent=7b1e…
Content-Type: application/octet-stream
X-Pure-Note-Upload: 1
X-Filename: %E6%96%87%E6%A1%A3.zip

{"pages":3,"images":1,"root_ids":["a1c2…"],"notes":["1 个文件不是 Markdown 或图片，已跳过"]}

3.2.11 整库备份与恢复
GET /api/v1/backup 下载整库备份
生成 zip（manifest.json、pure-note.db、attachments/，格式见 第 2 章）到数据目录下的临时文件，打开后删除路径，流式返回，读完自动释放空间。与恢复、导入、清理互斥。两个端口都可用。
响应 200，头同单页导出：Content-Type: application/zip、Content-Length、Content-Disposition: attachment; filename="pure-note-backup-<UTC 时间>.zip"; filename*=UTF-8''pure-note-backup-<UTC 时间>.zip（时间形如 20261211T095722Z）、Cache-Control: no-store、X-Content-Type-Options: nosniff。状态码：200；409 正在进行另一个维护操作。无事件。
POST /api/v1/backup/restore 从备份恢复
请求体为备份 zip 原始字节，带 X-Pure-Note-Upload: 1（前端同时带 X-Filename，服务端不用）。
manage_allowed 为 false（浏览器端口）→ 403：只能在桌面应用的窗口里恢复备份，在读取请求体之前就拒绝，什么都不做。
流式写入暂存文件（上限 64 GB，空文件 400）。
Core 解包到临时目录并校验、升级旧结构，全部通过才替换：先把当前数据备份到 backups/before-restore-<UTC 时间>.zip，再补写附件（只增不删），最后把数据库写回正在使用的连接。任一步失败现有数据不变，校验失败也不生成恢复前备份。细节见 第 4 章。
响应 200 RestoreDto：
字段
类型
说明
pages
int64
恢复后的页面数（含回收站）
attachments
uint
备份里的附件数
previous_backup
string
恢复前备份的文件名（backups/ 下），如 before-restore-20261211T095722Z.zip
状态码：200；400 不是 zip、清单不对、版本过新、附件哈希或大小不符、数据库检查失败、空文件；403；409 正在进行另一个维护操作；413；415 缺上传头。
事件：成功后发 reset（只发一条），失败不发。所有窗口（含发起者，见 3.3.4 节）清掉本地草稿并整页重新加载。
GET /api/v1/settings/auto-backup 与 GET /api/v1/backup/auto 自动备份状态
两个路径返回相同内容（后者给界面刷新状态用）。读 settings.json 与 backups/ 目录。
响应 200 AutoBackupStatusDto：
字段
类型
说明
settings
AutoBackupSettingsDto
{enabled, interval_hours, keep}，默认 {"enabled":true,"interval_hours":24,"keep":7}
last_ok_ms
int64 | null
本次运行期间最近一次成功的时间；还没成功过为 null
last_file
string | null
最近一次成功生成的文件名，如 auto-20261211T095722Z.zip
last_error
string | null
最近一次失败的原因（含设置文件读不出来）；之后成功就清空
count
uint
backups/ 里现有的自动备份份数
writable
bool
当前端口能否修改或立即备份（manage_allowed）
settings.json 损坏时 GET /settings/auto-backup 返回 500 内部错误（OpenAPI 标的 400 不会出现）。
PUT /api/v1/settings/auto-backup 修改自动备份设置
请求 AutoBackupSettingsDto，三个字段都必填：enabled（bool）、interval_hours（1 到 720）、keep（1 到 100）。
浏览器端口 → 403：只能在桌面应用的窗口里修改备份设置。
越界 → 400，消息直接是校验文本，不带前缀，如 自动备份间隔需要在 1 到 720 小时之间，当前为 0、自动备份保留份数需要在 1 到 100 之间，当前为 101；文件不变。
类型不对或缺字段 → 422（负数也属于类型不对）。
写入时只改 auto_backup 字段，browser_access、browser_port 保持不变（进程内有写锁，读改写原子）。
响应 200 AutoBackupStatusDto。下一轮检查（最多 5 分钟内）按新设置执行，不需要重启。无事件。
POST /api/v1/backup/auto 立即自动备份一次
不看间隔也不管开关，按 settings.json 里的 keep 生成 backups/auto-<UTC 时间>.zip 并删除超出份数的最旧自动备份（不动手动备份和恢复前备份）。无请求体。
状态码：200 AutoBackupStatusDto；403 浏览器端口；409 正在进行另一个维护操作，或同一秒内的文件名已存在。失败原因同时记入 last_error。无事件。
定时调度：服务启动时检查一次，之后每 5 分钟检查一次；按最新一份 auto-*.zip 的文件名时间判断是否到点，关机期间不补多份。见 第 4 章。
3.2.12 清理未使用的附件
GET /api/v1/maintenance/attachments 预览
不改动任何东西，两个端口都可用。
响应 200 UnusedAttachmentsDto：
字段
类型
说明
total
uint
库里登记的附件总数
in_use
uint
被引用的附件数（所有页面的正文、封面、图标，含回收站里未永久删除的页面）
unused
uint
可清理的、有记录的附件数
unused_bytes
uint64
它们的字节数
orphan_files
uint
可清理的、库里没有记录的文件数（恢复备份后会遗留）
orphan_bytes
uint64
它们的字节数
protected
uint
没被引用但最近 24 小时内上传（或被重复上传、导入用到）过，这次不清理
writable
bool
当前端口能否执行清理
状态码：200；500 读库或目录失败。
POST /api/v1/maintenance/attachments 执行清理
无请求体。执行时重新计算，不使用预览结果；与备份、恢复、导入互斥；与上传在同一把数据库锁下判断和删除。先删记录再删文件。只处理 attachments/<两位>/<64 位十六进制> 形式的普通文件。
响应 200 CleanupResultDto：
字段
类型
说明
removed
uint
删除的有记录附件数
orphans_removed
uint
删除的孤儿文件数
freed_bytes
uint64
释放的字节数
failed
uint
想删但删不掉的文件数
状态码：200；403 浏览器端口（只能在桌面应用的窗口里清理附件）；409 正在进行另一个维护操作。无事件。
3.2.13 OpenAPI 文档
GET /api/v1/openapi.json
返回 api::ApiDoc::openapi() 的 JSON（OpenAPI 3.1，info.title = "pure-note API"，info.version = "1.0.0"）。这个路由本身不在文档的 paths 里。同一份内容可以离线生成：pure-note-server --print-openapi 打印到标准输出后退出；pnpm --dir web gen:api 调用它写入 openapi/openapi.json，再用 openapi-typescript 生成 web/src/api/schema.d.ts（前端类型全部从这里来）。
3.2.14 事件流
GET /api/v1/events
响应 200 text/event-stream；订阅数已满时 503 ErrorBody。连接、事件类型与客户端处理见 3.3 节。
3.3 变更事件（SSE）
3.3.1 连接
GET /api/v1/events，标准 Server-Sent Events。同样经过 Host 校验（错误的 Host 直接 403，拿不到事件流）。
响应头：Content-Type: text/event-stream、Cache-Control: no-store、X-Accel-Buffering: no；不压缩。
订阅上限 64（MAX_SUBSCRIBERS，所有端口合计，因为通道挂在共用的 Store 上）。达到上限时返回 503 ErrorBody：已打开的窗口太多，请关闭一些后再试。连接断开、流被丢弃时释放名额。
每 15 秒发一次保活注释（axum KeepAlive）。
通道是容量 256 的 tokio::sync::broadcast。序号在发布时分配，分配与发送在同一把锁里，事件在通道里按序号排列。
3.3.2 事件类型
事件名（event:）
id:
data:
何时发送
hello
无
当前已发布的最大序号（十进制字符串）；进程启动后还没发布过变更时为 0
每次连接建立后的第一条
change
该变更的 seq
Change 的 JSON（见 3.3.3 节）
每次成功的写入之后
resync
无
空字符串
订阅者落后超过 256 条（RecvError::Lagged）时，或某条变更序列化失败时；之后仍继续推送较新的事件
服务端不处理 Last-Event-ID，断线期间的事件不补发。
线上格式示例：
event: hello
data: 0

event: change
id: 1
data: {"seq":1,"kind":"tree","id":"7b1e…","origin":"3f9c0a1b2c3d4e5f60718293"}

event: change
id: 2
data: {"seq":2,"kind":"page","id":"7b1e…","version":2,"tree":false,"origin":null}

event: change
id: 3
data: {"seq":3,"kind":"reset","origin":null}

3.3.3 Change 结构
Change 是扁平 JSON：seq（u64，单调递增，进程重启后从 1 开始）、kind、各 kind 的字段、origin（发起写入的 X-Pure-Note-Client 值，没有或不合法时为 null，字段总是出现）。事件只带 id、版本号和发起方标识，不带标题、正文等内容。
kind
额外字段
含义
page
id（string）、version（int64，保存后的版本）、tree（bool）
页面被保存；tree 为 true 表示侧边栏或时间线看板需要刷新（规则见 PUT /pages/{id}）
tree
id（string，可省略：为 None 时序列化里没有这个键）
页面树结构变化
reset
无
整库被替换（从备份恢复）
各接口发出的事件：
接口
事件
POST /pages
tree，id = 新页面
PUT /pages/{id}
page，id、新 version、tree
POST /pages/{id}/move
tree，id = 被移动的页面
PUT /pages/{id}/favorite
tree，id = 该页面
DELETE /pages/{id}
tree，id = 该页面
POST /trash/{id}/restore
tree，id = 该页面
DELETE /trash/{id}
tree，id = 该页面
DELETE /trash
tree，无 id
POST /import
tree，无 id
POST /backup/restore
reset
其他接口（上传、偏好、设置、访问开关、备份、清理、过期回收站清理）
不发
3.3.4 客户端处理（web/src/lib/events.ts、App.tsx）
每个标签页启动时生成 CLIENT_ID（12 个随机字节的十六进制，24 字符），所有 JSON 请求和导入、恢复上传都带 X-Pure-Note-Client: <CLIENT_ID>（图片上传 uploadImage 不带，它也不发事件）。
收到 change：先用 parseChange 校验结构，不合法丢弃；origin === CLIENT_ID 的忽略。
reset → onReset：调用 prepareReset()（停止一切写入、删除 localStorage 里 pure-note:draft: 前缀的草稿），然后 location.reload()。发起恢复的窗口自己的 reset 被忽略，它在恢复接口返回后自己调用 prepareReset()，2.5 秒后或点"重新加载"时刷新。
page → onPage(id, version)：记下远端版本；正在编辑这个页面时只显示"页面已更新"和「刷新」，不自动覆盖。tree 为 true 时再安排一次树刷新。
tree → 有 id 时 onTreeItem(id)（清掉该页面的远端标记，是否"已在别处被删除"以刷新后的树为准），然后安排树刷新。
树刷新合并：150 ms 窗口内的多个树变化只调用一次 onTree（重新拉 /tree，在 /trash 页面时同时刷新回收站）。
收到 resync → onResync：整体重新拉树（与回收站）。
断线：EventSource 自己会重连；如果连接被彻底关闭（readyState === 2，例如 503），客户端按 min(30 s, 1 s × 2^失败次数) 退避后自己重连，收到 hello 后失败计数清零。
第一次连接的 hello 不触发同步（界面刚加载完）；断线后重连成功的第一条 hello 触发 onResync，因为断线期间的事件已经丢了。
3.4 并发与版本冲突
每个页面有 version，新建为 1，每次成功的 PUT /pages/{id} 加 1。移动、收藏、删除、恢复不改版本。
保存必须带 base_version。服务端在同一个事务里比较：不相等时返回 409 ConflictBody { error, current_version }，不写入任何字段，不发事件。
前端 request() 遇到 409 且响应体里 current_version 是数字时抛 ConflictError(message, currentVersion)，其他 409（Busy、端口占用）是普通 ApiError。网络失败抛 NetworkError（可重试）。prepareReset() 之后的非 GET 请求直接抛 NetworkError("数据已被恢复为备份，页面即将重新加载")，不发出。
自动保存器（web/src/lib/autosave.ts）收到 ConflictError 后：把未保存的内容放回待保存区并写入本地草稿（基准版本仍是旧版本），状态变为 conflict，记下 currentVersion，停止自动保存，等用户在冲突面板里选择：
查看对方版本：GET /pages/{id} 取服务端内容做行级差异；
另存我的修改为副本：POST /pages，parent_id 同原页面，标题 <标题>（我的修改），place.after = 原页面，内容取屏幕上的全部内容；成功后采用对方版本；
放弃我的修改：GET /pages/{id}，把本地基准版本换成服务端版本并丢弃待保存内容；
用我的版本覆盖：把屏幕上的全部字段（标题、图标、封面、属性、正文、纯文本）放进待保存区，以 current_version 作为新的 base_version 重新 PUT。如果这期间对方又保存了一次，会再次得到 409。
重新打开页面时本地草稿基于旧版本且内容与服务端不同，前端直接进入同样的冲突状态，不自动保存。界面细节见 第 5 章。
备份、恢复、导入、附件清理共用一个不排队的互斥锁（Store::maintenance），已有一个在进行时其他请求立即得到 409 Busy。
3.5 端点一览表
openapi.json 的 paths 共 26 个路径、35 个方法，下表逐一列出；最后一行 openapi.json 本身不在 paths 里。"端口"列：全部 = 所有端口可用；管理 = 浏览器端口返回 403；窗口 = 只有桌面内部端口可用。
方法
路径
请求
成功响应
其他状态码
端口
事件
GET
/api/v1/health
—
200 HealthResponse

全部
—
GET
/api/v1/tree
—
200 PageNodeDto[]

全部
—
GET
/api/v1/favorites
—
200 PageNodeDto[]

全部
—
POST
/api/v1/pages
CreatePageRequest
201 PageDto
400、404、422
全部
tree(id)
GET
/api/v1/pages/{id}
—
200 PageDto
404
全部
—
PUT
/api/v1/pages/{id}
UpdatePageRequest
200 PageDto
400、404、409 ConflictBody、422
全部
page
DELETE
/api/v1/pages/{id}
—
200 CountDto
404
全部
tree(id)
POST
/api/v1/pages/{id}/move
MovePageRequest
200 PageNodeDto
400、404、422
全部
tree(id)
PUT
/api/v1/pages/{id}/favorite
FavoriteRequest
200 PageNodeDto
404、422
全部
tree(id)
GET
/api/v1/pages/{id}/breadcrumbs
—
200 PageRefDto[]
404
全部
—
GET
/api/v1/pages/{id}/rows
—
200 TimelineRowDto[]
404
全部
—
GET
/api/v1/pages/{id}/export
—
200 application/zip
404
全部
—
GET
/api/v1/trash
—
200 TrashItemDto[]

全部
—
DELETE
/api/v1/trash
—
200 CountDto

全部
tree
DELETE
/api/v1/trash/{id}
—
200 CountDto
404
全部
tree(id)
POST
/api/v1/trash/{id}/restore
—
200 CountDto
404
全部
tree(id)
GET
/api/v1/search
?q=&limit=
200 SearchHitDto[]

全部
—
POST
/api/v1/attachments
原始字节 + X-Pure-Note-Upload
201 AttachmentDto
400、403、413、415、500
全部
—
GET
/api/v1/attachments/{hash}
Range 可选
200 / 206 文件
404
全部
—
GET
/api/v1/events
—
200 text/event-stream
503
全部
—
GET
/api/v1/preferences
—
200 PreferencesDto

全部
—
PUT
/api/v1/preferences
PreferencesDto
200 PreferencesDto
400、422
全部
—
GET
/api/v1/preferences/sidebar
—
200 SidebarDto

全部
—
PUT
/api/v1/preferences/sidebar
SidebarDto
200 SidebarDto
400、422
全部
—
GET
/api/v1/access
—
200 AccessDto

全部
—
PUT
/api/v1/access
SetAccessRequest
200 AccessDto
400、403、409、500
窗口
—
POST
/api/v1/import
原始字节 + X-Pure-Note-Upload，?parent=
201 ImportDto
400、403、404、409、413、415
全部
tree
GET
/api/v1/backup
—
200 application/zip
409
全部
—
POST
/api/v1/backup/restore
原始字节 + X-Pure-Note-Upload
200 RestoreDto
400、403、409、413、415
管理
reset
GET
/api/v1/backup/auto
—
200 AutoBackupStatusDto
500
全部
—
POST
/api/v1/backup/auto
—
200 AutoBackupStatusDto
403、409
管理
—
GET
/api/v1/settings/auto-backup
—
200 AutoBackupStatusDto
500
全部
—
PUT
/api/v1/settings/auto-backup
AutoBackupSettingsDto
200 AutoBackupStatusDto
400、403、422
管理
—
GET
/api/v1/maintenance/attachments
—
200 UnusedAttachmentsDto
500
全部
—
POST
/api/v1/maintenance/attachments
—
200 CleanupResultDto
403、409
管理
—
GET
/api/v1/openapi.json
—
200 OpenAPI JSON

全部
—
所有接口另外可能返回：403（Host 不合法；写请求跨站 Origin）、415（写请求类型不对）、413（超过请求体上限）、500（内部错误）。"窗口"与"管理"的区别：PUT /access 在独立服务上也是 403（没有桌面外壳），"管理"类接口在独立服务上可用。
第 4 章 核心业务逻辑
本章覆盖 crates/core 的业务行为：Store 的每个公开方法、乐观锁、页面树与回收站、全文搜索与分词、变更通知、时间线看板、Markdown 导入导出、备份恢复与自动备份调度、附件清理、数据目录锁，以及 crates/server 里调用这些逻辑的后台任务。表结构、JSON 格式与结构体字段见 第 2 章 数据模型；HTTP 路由与 DTO 见 第 3 章 HTTP 接口规范；桌面端启动与退出见 第 7 章 桌面端。
4.1 总体约定
4.1.1 Store 的并发模型
pub struct Store {
    conn: Mutex<Connection>,                 // 唯一的 SQLite 连接
    feed: Arc<ChangeFeed>,                   // 变更通知，所有监听端口共用
    attachments: Option<PathBuf>,            // 附件根目录；内存库可为 None
    maintenance: Mutex<()>,                  // 备份/恢复/导入/附件清理互斥
    auto_status: Mutex<AutoBackupStatus>,    // 最近一次自动备份结果（仅内存）
}

所有数据库访问都先拿 conn 锁（db()；锁中毒直接 panic，持锁线程 panic 后数据库状态不确定，拒绝继续比带病运行安全）。单用户场景，串行足够。
一个进程只有一个 Store（Arc<Store>），桌面端的窗口端口和浏览器端口共用它，所以一个端口上的写入能通知到另一个端口的订阅者。
所有方法都是同步的；HTTP 层用 spawn_blocking 调用（api::blocking）。
维护互斥：maintenance() 用 try_lock，已被占用立刻返回 Error::Busy（HTTP 409），不排队；锁中毒时取回内部值继续用。backup_to、restore_from、import_file、remove_unused_attachments_at 都先拿它。
写操作在一个事务里完成（conn.transaction()），校验失败不写任何东西。
写成功后由调用方（HTTP 层）发布变更事件，core 的写方法本身不发布（见 4.6 节）。
4.1.2 错误与 HTTP 状态
crates/server/src/api.rs 的 From<CoreError> for ApiError：
Error
HTTP
响应体
NotFound
404
{"error": "<Display>"}
InvalidInput、Cycle、Archive
400
同上
SchemaTooNew
400
同上（恢复一个更新版本的备份时出现）
UnsupportedMedia
415
同上
Busy
409
同上
Conflict { current }
409
{"error": "<Display>", "current_version": current}
Db、Io、Locked、Config、NoAttachmentDir
500
{"error": "内部错误"}，原因只写日志
Locked、Config、SchemaTooNew 主要出现在进程启动阶段（DataDirLock::acquire、Settings::load、Store::open），由可执行文件直接报错退出，桌面端弹系统对话框（第 7 章）。
4.1.3 校验函数（store.rs 私有）
函数
规则
check_title
chars().count() <= 500（MAX_TITLE_CHARS）
check_blob(name, s)
s.len() <= 5 MB（MAX_BLOB_BYTES），用于正文和纯文本
check_content
check_blob + 能被 serde_json 解析（IgnoredAny，不建树）
check_icon
见 2.4.5 节
check_cover
见 2.4.6 节
database::normalize_props
见 2.4.4 节
4.2 Store 公开方法
4.2.1 打开与基础设施
方法
行为
open(path) -> Result<Store>
Connection::open(path)；数据目录 = path.parent()；先 backup_before_migration（失败则返回错误，不迁移）；再 from_connection（WAL、synchronous=NORMAL、migrate）；附件目录设为 <数据目录>/attachments；最后 remove_stale_temp(数据目录) 删掉名字以 .backup-、.restore-、.upload- 开头的文件或目录。比程序新的库返回 SchemaTooNew
open_in_memory()
内存库，无附件目录（测试用）
with_attachment_dir(dir)
指定附件目录（测试用）
feed() -> &Arc<ChangeFeed>
变更通道
checkpoint() -> Result<bool>
try_lock 连接，拿不到返回 Ok(false) 不阻塞；拿到执行 PRAGMA wal_checkpoint(TRUNCATE) 返回 Ok(true)。桌面端退出前调用，让数据目录只剩一个完整的 pure-note.db
data_dir() -> Result<&Path>
附件目录的上一级；无附件目录返回 NoAttachmentDir。备份、恢复、临时文件都放这里，保证与数据库同一文件系统（rename 原子）
schema_version()
读 user_version
bulk_insert_for_bench(&[(title, text)])
单事务批量插入（排序键用 spread），仅用于基准测试
4.2.2 页面读取
方法
输出与约束
get_page(id) -> Page
仅未删除页面；不存在或在回收站返回 NotFound
page_exists(id) -> bool
未删除才算存在；出错按 false
list_tree() -> Vec<PageNode>
全部未删除页面，ORDER BY sort_key, seq。是扁平列表，前端按 parent_id 组树；同级顺序就是列表里的相对顺序
list_favorites() -> Vec<PageNode>
is_deleted = 0 AND is_favorite = 1 ORDER BY updated_at DESC, seq DESC
breadcrumbs(id) -> Vec<PageRef>
页面不存在 NotFound；否则返回从根到自身的路径（path_to）
timeline_rows(id) -> Vec<TimelineRow>
页面不存在 NotFound；返回直接子页面（未删除），ORDER BY sort_key, seq，has_children 用 EXISTS(未删除子页面)。不要求页面已经 has_board：刚插入、还没保存的看板也要能列出条目
path_to(conn, id) 的 SQL（递归向上，深度上限 1000，遇到已删除的祖先就停，所以异常数据也能终止）：
WITH RECURSIVE up(id, parent_id, title, icon, depth) AS (
    SELECT id, parent_id, title, icon, 0 FROM page WHERE id = ?1 AND is_deleted = 0
    UNION ALL
    SELECT p.id, p.parent_id, p.title, p.icon, up.depth + 1
    FROM page p JOIN up ON p.id = up.parent_id
    WHERE p.is_deleted = 0 AND up.depth < 1000
)
SELECT id, title, icon FROM up ORDER BY depth DESC

4.2.3 新建页面：create_page(&NewPage) -> Page
在一个事务里调用 insert_page（id 为新的 UUID v4）。导入用的 PageWriter::create_with_id 走同一个 insert_page_as，只是 id 由调用方事先分配。步骤：
check_title；content 为空串时用 {}，然后 check_content；check_blob(plain_text)；icon 有值时 check_icon（空串落库 NULL）；props 有值时 normalize_props。
ensure_parent：parent_id 有值但不是未删除页面 → NotFound(parent)（HTTP 404）。
compute_key(parent, position, exclude=None) 算排序键（4.2.6 节）。
INSERT INTO page (id, parent_id, title, sort_key, content, plain_text, created_at, updated_at, has_board, props, icon)，created_at = updated_at = now，has_board = database::has_board(content)，version 取默认 1。
fts_put(seq = last_insert_rowid, title, plain_text)。
返回 get_live(id)。
参照页面错误（After/Before 的页面不在目标父页面下）返回 InvalidInput（400）。HTTP 层另外要求 first、after、before 最多给一个（400）。
4.2.4 修改页面：乐观锁
update_page(id, base_version, &PagePatch) -> Page 是 update_page_tracked 去掉第二个返回值。
update_page_tracked(id, base_version, patch) -> (Page, board_changed: bool)：
校验 patch 里出现的字段：title→check_title，content→check_content，plain_text→check_blob，
    icon→check_icon，cover→check_cover，props→normalize_props（外层 Option=改不改，内层=改成什么）
开事务
SELECT seq, version, title, plain_text, has_board FROM page WHERE id=? AND is_deleted=0
    不存在 → NotFound
if version != base_version → Conflict { current: version }     // 不写任何东西
if patch 全为 None → 返回当前页面，board_changed=false            // 版本不变
board = patch.content 有值 ? has_board(patch.content) : 旧 has_board
title = patch.title ?? 旧 title；text = patch.plain_text ?? 旧 plain_text
UPDATE page SET
    title = title,
    icon  = CASE WHEN 传了icon  THEN NULLIF(icon,'')  ELSE icon END,     // 代码里用 non_empty
    cover = CASE WHEN 传了cover THEN NULLIF(cover,'') ELSE cover END,
    content = COALESCE(patch.content, content),
    plain_text = text,
    has_board = board,
    props = CASE WHEN 传了props THEN 规范化结果(可为NULL) ELSE props END,
    version = version + 1,
    updated_at = now
WHERE id = ?
if 传了 title 或 plain_text → fts_put(seq, title, text)
读回页面，提交
返回 (page, board != 旧 has_board)

要点：
冲突检测粒度是整页。客户端每次保存带上它看到的版本；服务端版本更新说明别处保存过，返回 409 和 current_version，客户端据此进入冲突处理（PRD SYN-02，前端见 第 5 章）。
版本只在这里加 1。移动、收藏、删除、恢复都不改版本，避免正在编辑的窗口因为侧边栏操作而产生冲突。
只改 content 不带 plain_text 时索引不更新；客户端每次保存正文都同时提交纯文本。
board_changed 告诉 HTTP 层要不要通知其他窗口刷新页面树（子页面的显示方式变了）。
4.2.5 移动：move_page(id, new_parent, pos) -> PageNode
开事务
get_node(id)              // 不存在或已删除 → NotFound
ensure_parent(new_parent) // 目标父页面不存在 → NotFound
if new_parent 有值:
    in_subtree = WITH RECURSIVE sub(id) AS (SELECT :id UNION SELECT p.id FROM page p JOIN sub s ON p.parent_id = s.id)
                 SELECT EXISTS(SELECT 1 FROM sub WHERE id = :new_parent)
    if in_subtree → Cycle   // 不能移到自己或后代下面（HTTP 400）
key = compute_key(new_parent, pos, exclude = id)
UPDATE page SET parent_id = new_parent, sort_key = key WHERE id = ?
提交，返回节点

环检测的递归用 UNION（去重），数据异常成环时也会终止；它不过滤 is_deleted，把回收站里的后代也算进子树。版本号不变。
4.2.6 排序键计算：neighbors / compute_key / rebalance
neighbors(parent, pos, exclude) 返回目标位置两侧邻居的键 (a, b)，所有查询都限定 parent_id IS ?parent AND is_deleted = 0 AND id != exclude：
pos
a
b
Last
max(sort_key)
None
First
None
min(sort_key)
After(sib)
sib 的键
大于它的最小键
Before(sib)
小于它的最大键
sib 的键
After/Before 的参照页面等于 exclude → InvalidInput("参照页面不能是被移动的页面自身")；不在目标父页面下或已删除 → InvalidInput("参照页面 … 不在目标父页面下")。
compute_key：key_between(a, b) 成功且长度 ≤ 48 就用它；否则（键过长，或旧数据里有重复、非法的键导致 key_between 报错）调用 rebalance(parent, exclude)：按 ORDER BY sort_key, seq 取同级（不含 exclude），用 spread(n) 依次重写每个键；然后重新取邻居再算一次（这次失败就把错误返回）。重排在同一事务里，会改动多行。
4.2.7 收藏：set_favorite(id, favorite) -> PageNode
UPDATE page SET is_favorite = ? WHERE id = ? AND is_deleted = 0，影响 0 行返回 NotFound。版本、updated_at 都不变（所以收藏列表按最后编辑时间排序，不按收藏时间）。
4.2.8 偏好与附件
方法
行为
get_theme() -> String / set_theme(theme)
见 2.2.4 节；set_theme 只接受 THEMES，否则 InvalidInput（错误信息里最多带 20 个字符的原值）
get_sidebar() -> SidebarPrefs / set_sidebar(prefs)
宽度不在 180..=480 → InvalidInput；两个键在一个事务里写
save_image(filename, data) -> Attachment
见 4.9.1 节
attachment(hash) -> (Attachment, PathBuf)
哈希不合法或无记录 → NotFound("附件 <hash>")；返回记录和 blob_path（文件可能已丢失，由 HTTP 层处理 404）
其余方法（回收站、搜索、导入导出、备份、清理）在后面各节说明。
4.3 回收站
4.3.1 分组模型
删除不是逐行标记，而是按被删除的子树成组：trash_page(X) 把 X 及其所有未删除后代的 trash_root 都设为 X。恢复、永久删除、过期清理都按 trash_root 整组处理。先删子页面 B（B 组），再删父页面 A（A 组）时，A 组只含 A，B 组保持独立；回收站列出两项。
4.3.2 方法
trash_page(id) -> usize（返回移入的页面数）：
开事务
get_node(id)                     // 未删除才行，否则 NotFound
seqs = subtree_seqs(id)          // 未删除子树（含自身）的 seq
WITH RECURSIVE sub(id) AS (
    SELECT id FROM page WHERE id = :id
    UNION
    SELECT p.id FROM page p JOIN sub s ON p.parent_id = s.id WHERE p.is_deleted = 0
)
UPDATE page SET is_deleted = 1, deleted_at = :now, trash_root = :id, is_favorite = 0
WHERE id IN (SELECT id FROM sub) AND is_deleted = 0
对每个 seq：DELETE FROM fts_page WHERE rowid = seq
提交，返回 seqs.len()

递归在已删除的页面处停下，所以早先单独删除的子树不会被并进来。收藏标记被清掉，恢复后也不会回来。parent_id、sort_key 保持原样（恢复时要用）。
list_trash() -> Vec<TrashItem>：只列每组的根：
SELECT r.id, r.title, r.icon, r.deleted_at,
       (SELECT count(*) FROM page m WHERE m.trash_root = r.id AND m.is_deleted = 1)
FROM page r
WHERE r.is_deleted = 1 AND r.trash_root = r.id
ORDER BY r.deleted_at DESC, r.seq DESC

restore_page(id) -> usize：
SELECT parent_id FROM page WHERE id = ? AND is_deleted = 1 AND trash_root = ?（必须是组根，否则 NotFound）。
原父页面仍未删除就放回原处，否则放到根级（父页面已永久删除，或仍在回收站里）。
compute_key(new_parent, Last, exclude=id)：放到该父页面的末尾，避免和删除后新建的同级页面排序键冲突；更新根页面的 parent_id、sort_key。
取组内所有成员的 seq, title, plain_text，UPDATE page SET is_deleted = 0, deleted_at = NULL, trash_root = NULL WHERE trash_root = ? AND is_deleted = 1，再对每个成员 fts_put 重新写入索引。
返回成员数。组内其他页面的 parent_id 不变，所以子树结构原样回来。
purge_page(id) -> usize：必须是组根（is_deleted = 1 AND trash_root = id），否则 NotFound；DELETE FROM page WHERE trash_root = ? AND is_deleted = 1。索引行在移入回收站时已删除。附件文件不删（见 4.9 节）。别的组如果以被删页面为父，恢复时会落到根级。
empty_trash() -> usize：DELETE FROM page WHERE is_deleted = 1（包括没有 trash_root 的旧版本删除记录）。
purge_expired_trash(now) -> usize：
DELETE FROM page WHERE trash_root IN (
    SELECT id FROM page WHERE is_deleted = 1 AND trash_root = id AND deleted_at < :now - TRASH_TTL_MS
) AND is_deleted = 1

TRASH_TTL_MS = 30 天。按组根的删除时间整组清理。
4.3.3 定时清理（server lib.rs::spawn_trash_cleanup）
tokio::time::interval(6 小时)，第一次 tick 立即触发，所以启动时清一次、之后每 6 小时一次；在 spawn_blocking 里调用 purge_expired_trash(now_ms)，删了页面写 info 日志，出错写 warn，不发变更事件。两个可执行文件启动时都会 spawn 它。
4.4 全文搜索
4.4.1 索引维护
fts_put(seq, title, body)：先 DELETE FROM fts_page WHERE rowid = seq，再 INSERT INTO fts_page (rowid, title, body) VALUES (seq, index_text(title), index_text(body))。
fts_del(seq)：DELETE ... WHERE rowid = seq。
调用点：新建（总是）、修改（传了 title 或 plain_text 时）、移入回收站（删）、恢复（重写）。永久删除不用处理。V2 迁移的 reindex_all 全量重建。从备份恢复时索引随数据库快照一起替换。
不变式：fts_page 行数 = 未删除页面数，rowid 与 page.seq 一一对应。
4.4.2 中文分词（tokenize.rs）
FTS5 的 unicode61 把连续汉字当一个词，无法搜子串。做法是写入前预分词，再交给 unicode61：
runs(text) 把文本切成连续段：
is_cjk(c)：U+3040–30FF（假名）、3400–4DBF、4E00–9FFF、AC00–D7AF（韩文音节）、F900–FAFF、20000–2FA1F → 归入 CJK 段；
其余 char::is_alphanumeric → 归入词段，转小写（to_lowercase）；
其他字符（空白、标点、引号、星号、括号…）都是分隔符。
bigrams(chars)：长度 1 返回该字；否则相邻二元组（文档客户端 → 文档 档客 客户 户端）。
index_text(text)：CJK 段展开为 bigram，词段原样，空格连接。例：用 Rust 写笔记 → 用 rust 写笔 笔记；你好，世界 → 你好 世界。
match_query(input) -> Option<String>：对每段生成一个 FTS5 表达式，用 AND 连接；没有可检索内容返回 None：
多字 CJK 段 → 短语 "文档 档客 客户 户端"（bigram 必须连续出现，即原文里连续出现这几个字）；
单字 CJK → 前缀 "我"*；
词 → 前缀 "rust"*（边输入边搜）。
因为分隔符不进入表达式，用户输入无法注入 FTS 语法：a" OR b* → "a"* AND "or"* AND "b"*。
已知局限：单个汉字只能匹配以它开头的 bigram，漏掉以它结尾的词。
4.4.3 查询与排序：search(query, limit) -> Vec<SearchHit>
expr = match_query(query)；None → 返回空
candidates = clamp(limit * 5, 50, 200)
SELECT p.id, p.title, p.icon, p.updated_at, bm25(fts_page, 10.0, 1.0)
FROM fts_page f JOIN page p ON p.seq = f.rowid
WHERE fts_page MATCH :expr AND p.is_deleted = 0
ORDER BY bm25(fts_page, 10.0, 1.0)
LIMIT :candidates
无结果 → 空
best = 候选里最小的 bm25（bm25 为负，越小越相关），worst = 最大的
score(r) = 0.8 * relevance + 0.2 * recency
    relevance = |worst - best| < EPSILON ? 1 : (worst - r.bm25) / (worst - best)   // 候选集内相对位置，1 最好
    recency   = exp(-max(now - r.updated_at, 0) / RECENCY_TAU_MS)                  // TAU = 30 天
按 score 降序；相同则 updated_at 降序；再相同按 id 升序（结果稳定）
截断到 limit
对每条：读 plain_text；path = path_to(id) 的标题去掉最后一个（自身）
    title_pieces = highlight_title(title, query)
    snippet      = make_snippet(plain_text, query, SNIPPET_WIDTH = 80)

常量：W_RELEVANCE = 0.8、W_RECENCY = 0.2、RECENCY_TAU_MS = 30 天。先取多一倍以上候选再重排，让"稍旧但相关度高"和"稍新但相关度低"能换位。标题列权重 10 使标题命中的旧页面仍压过只在正文出现一次的新页面。HTTP 层 limit 默认 20，夹在 1..=100。path 只含未删除的祖先：path_to 遇到已删除的祖先就停，数据异常时也不会报错。
4.4.4 高亮与摘要（snippet.rs）
基于原文（索引里是预分词文本，不能展示），规则与分词一致。
terms(query)：与 runs 同样切段，得到 Term::Cjk(String)（整体连续匹配）和 Term::Word(String)（小写、前缀匹配）。
find_ranges(chars, terms)：原文逐字符小写（取 to_lowercase 的第一个字符，保证下标与原文一致）。Cjk：滑动比较，命中后跳过整个长度；Word：只在词首匹配（位置 0，或前一个字符不是字母数字、或前一个字符是 CJK）。所有区间按起点排序，重叠或相接（s <= last.end）的合并。
slice_pieces(chars, ranges, from, to)：把 [from, to) 切成交替的 Piece{hit:false} / Piece{hit:true}，跨窗口边界的区间被裁剪，空片段不输出。
highlight_title(title, query)：整个标题，不截断。
make_snippet(body, query, width)：
连续空白（含换行）折叠为一个空格，去掉开头和结尾的空格；为空返回空数组。
求命中区间；from = 第一个命中起点 − width / 3（不小于 0），无命中从 0 开始。
to = min(from + width, len)；如果 to 顶到末尾，from = to − width（不小于 0），向前补满。
切片；from > 0 时开头加 Piece{"…", false}，to < len 时末尾加 …。
前端按片段渲染，hit 的片段加高亮，不拼 HTML，原文里的 <、& 不会造成注入。
4.5 时间线看板
看板不是页面类型，是正文里的一个块；条目就是页面的直接子页面（database.rs 模块说明）。
has_board 推导：database::has_board(content) 在建页和改正文时算出，存进 page.has_board，随 Page、PageNode 返回。前端据此决定子页面是否显示状态和日期（父页面 has_board 为真才显示）。算法见 2.4.3 节。
变化通知：update_page_tracked 返回 board_changed，HTTP 层把它并入 Page 事件的 tree 标记（4.6 节），其他窗口据此刷新页面树。
条目查询：timeline_rows(id)（4.2.2 节），不看 has_board。
条目属性：子页面的 props，经 normalize_props 校验；建页 NewPage.props、改页 PagePatch.props（空串清除）。改 props 会让版本 +1。
状态：STATUS_IDS = ["todo", "doing", "done", "cancel"]，顺序即分组顺序。服务端只校验状态 id 的字符格式，不强制属于这四个；不在其中的条目前端归入"无状态"。
看板移除：正文去掉 timelineBoard 后 has_board 变为 false，子页面和 props 都不动，重新插入后照旧显示。
导出/搜索：Markdown 导出时看板输出空字符串；前端的纯文本里看板不产生文字，所以不进搜索。
旧数据升级：V5 迁移把第 4 版"转为时间线"的页面正文最前面补一个 {"type":"timelineBoard","attrs":{"key":"main"}} 并把版本加 1（2.3.2 节）。
4.6 变更通知（feed.rs）
4.6.1 ChangeFeed
tokio::sync::broadcast 通道，CAPACITY = 256。慢订阅者落后超过 256 条时下一次 recv 得到 Lagged，应整体重新同步。
publish(kind, origin) -> u64：在 seq 互斥锁内把序号加 1 并 send，保证通道里事件按序号排列；没有订阅者时 send 失败是正常的，忽略。序号进程内单调递增，重启后从 1 开始。
seq()：当前最大序号。
subscribe() -> Option<Subscription>：用原子计数 try_update 限制 MAX_SUBSCRIBERS = 64，满了返回 None（HTTP 503 "已打开的窗口太多，请关闭一些后再试"）。Subscription 被 drop 时计数减 1，所以连接断开即释放名额。
Subscription::recv().await -> Result<Change, RecvError>。
4.6.2 事件类型
kind
字段
语义
page
id、version、tree
页面被保存。version 是保存后的版本；tree = true 表示侧边栏或看板需要刷新
tree
id（可省略）
页面树结构变化；id 是涉及的页面，批量变化时省略
reset
—
整个库被替换（从备份恢复），客户端清掉本地草稿并整页重载
每个事件都带 seq 和 origin。origin 来自请求头 X-Pure-Note-Client（前端每个标签页生成的随机值），只接受 1..=64 个 ASCII 字母数字、-、_，否则记为 null；订阅者据此忽略自己触发的事件。事件不带页面内容。
4.6.3 发布点（server）
操作
事件
新建页面
tree { id: 新页面 }
修改页面
page { id, version, tree }，tree = 传了 title 或 icon 或 props || board_changed；只改正文、封面时为 false
移动、收藏
tree { id }
移入回收站、恢复、永久删除
tree { id }
清空回收站、导入
tree {}（无 id）
从备份恢复
reset
上传附件、改主题、改侧边栏、改设置、备份、清理附件、自动清理过期回收站都不发事件。
4.6.4 SSE 输出（GET /api/v1/events）
连接建立先发 event: hello，data 是当前 feed.seq()；之后每个变更发 event: change，id 为序号，data 为 Change 的 JSON（例 {"seq":7,"kind":"page","id":"abc","version":3,"tree":true,"origin":"t1"}）；Lagged 或序列化失败时发 event: resync（空 data）；通道关闭结束流。每 15 秒 keep-alive，响应头 Cache-Control: no-store、X-Accel-Buffering: no。客户端的重连与重新同步逻辑见 第 5 章。
4.7 Markdown 导出（markdown/export.rs、transfer::export_page）
4.7.1 打包流程：export_page(id) -> Export
get_page(id)（回收站里的页面 NotFound）；content 解析失败按 {} 处理。
markdown::image_hashes(doc)：按出现顺序、去重，收集所有 imageBlock 的 src 去掉 attachment:// 后合法的哈希。
对每个哈希：attachment(hash) 找不到记录、文件读不出、文件头识别不了的都跳过（Markdown 里写占位文字，不整体失败）；否则放进 assets/<hash>.<ext>（2.8.1 节）。
export::document(title, doc, Options { image_path }) 生成 Markdown，image_path(hash) 返回包内路径或 None。
打 zip：<stem>.md（Deflated）+ 图片（Stored），文件权限 0644；返回 Export { filename: "<stem>.zip", bytes }。
4.7.2 文档
document(title, doc, opts)：标题中的 CR/LF 换成空格并 trim；非空时输出 #  + heading_text(escape_inline(title)) + 空行；然后是 blocks(doc.content)；最后去掉末尾空白，补一个 \n（空文档就是 "\n"）。
blocks(nodes)：逐块生成，结果是空白的块（空段落、看板）跳过；块之间用一个空行（\n\n）连接。相邻两块都是同一类列表（无序类 = bulletList/taskList，有序类 = orderedList）时，中间插入一块 <!-- -->，否则 Markdown 会把它们合并成一个列表。
4.7.3 块映射
节点
输出
paragraph
inline(content) 按行切开，每行先去行首空白再 escape_line_start
heading
"#" * level（level 取 attrs，缺省 1，夹在 1..6）+ 空格 + heading_text(inline(content, in_heading=true).trim())，去尾部空白
bulletList
每项标记 - ，续行缩进 2
taskList
每个 taskItem 标记 - [x] （checked == true）或 - [ ] ，续行缩进 2
orderedList
起始号取 attrs.start（0..1e9，否则 1）；宽度 = 最后一个序号的位数 + 2；标记 "{n}." 左对齐补空格到该宽度（1–9 项为 1. ，10 项以上为 1.  …10. ）；续行缩进同宽度
blockquote
子块按 blocks 生成后每行加 > ，空行写 >
horizontalRule
---
codeBlock
见 4.7.5 节
details
见 4.7.6 节
imageBlock
见 4.7.7 节
timelineBoard
空字符串（看板只是子页面的显示方式，不占位置）
其他未知节点
子节点全是行内节点（text、hardBreak、pageLink）时按 inline 输出，否则按 blocks 展开。文字不丢
列表项 item(it, marker, indent)：子块逐个生成，空的跳过；第二块起，如果是嵌套列表就只换一行，否则空一行；没有内容时只输出去掉尾空格的标记（如 -、- [ ]）；第一行前加标记，其余非空行前加 indent 个空格，空行保持空。
4.7.4 行内
inline(nodes, in_heading) 维护一个已打开标记的栈，让跨越多个相邻文本节点的同一标记只写一对定界符：
标记集合与顺序（marks_of）：link（attrs.href 非空，最外层）→ bold ** → italic * → strike ~~ → underline <u>…</u>。code 单独处理。textStyle（颜色）、highlight（背景色）等其他标记丢弃，文字保留。链接关闭写作 ]( + encode_href(href) + )。
text：空文本跳过。先处理挂起的硬换行；把文本拆成"前导空白 / 核心 / 尾随空白"。
核心为空（纯空白）：只保留栈中与本节点标记前缀一致的部分，关掉其余，原样输出空白（CR/LF 换成空格）。
否则：关掉栈里与本节点标记不一致的后缀 → 输出前导空白 → 依次打开本节点多出来的标记 → 输出核心（code 时用 code_span，否则 escape_inline，CR/LF 换成空格）→ 输出尾随空白。
关闭标记时把输出末尾的空格、制表符挪到定界符外面（定界符内侧紧贴空白在 CommonMark 里不生效）。
pageLink：先关掉所有标记；label 为空用 无标题，CR/LF 换成空格后 escape_inline；id 通过 is_page_id 时输出 [label](pure-note://page/<id>)，否则只输出 label 文字。
hardBreak：只记为挂起；下一个有内容的节点到来且输出非空时才写出：段落里写 \ + 换行（CommonMark 硬换行，不会像行尾两个空格那样被编辑器吞掉），标题里写一个空格。末尾的硬换行不输出。
其他行内节点：关掉所有标记，递归输出其子节点。
结尾关掉所有标记。
code_span(s)：定界符是比 s 里最长连续反引号多一个的反引号串；s 以反引号开头或结尾、或首尾都是空格时，两侧各补一个空格。
4.7.5 代码块
内容 = 所有子 text 拼接；语言取 attrs.language，只有非空且全是 ASCII 字母数字或 +-_#. 时才写，否则留空（防止破坏围栏行）；围栏 = max(3, 内容里最长连续反引号 + 1) 个反引号；输出 {fence}{lang}\n{内容去掉末尾换行}\n{fence}。
4.7.6 折叠块
<details open>          ← attrs.open == true 时带 " open"
<summary>摘要</summary>

（detailsContent 按 blocks 输出；为空则省略这一段和它后面的空行）

</details>

摘要是 detailsSummary 的纯文本（text 取文字，pageLink 取 label，hardBreak 变空格，CR/LF 变空格），再转义 &、<、>。
4.7.7 图片
src 去掉 attachment:// 后交给 image_path；得到路径时输出 ![alt](encode_href(path) "caption")：alt 的 CR/LF 换空格，转义 \、[、]；caption 为空时不写标题部分，否则 CR/LF 换空格、转义 \ 和 "。width 不导出。
得不到路径（文件缺失、记录缺失、不是附件）时输出 *（图片文件缺失）* 或 *（图片文件缺失：<alt>）*，括号内文字经 escape_inline。
4.7.8 转义
escape_inline(s)：\ ` * [ ] < ~ 一律前加反斜杠；_ 只在不处于两个字母数字之间时转义；& 只在看起来像实体（& 后 1–11 个字母数字或 #，紧跟 ;）时转义。
escape_line_start(line)（段落每行）：1–6 个 # 后跟空格或行尾 → 行首加 \；以 > 开头，或 -/+ 后跟空格或行尾 → 行首加 \；1–9 位数字后跟 . 或 ) 再跟空格或行尾 → 在数字后插 \（1\. ）；整行只由 - = _ 和空格组成且至少有一个非空格字符 → 行首加 \。
heading_text(s)：以 # 结尾时把最后一个写成 \#（否则会被当作标题的关闭标记）。
encode_href(s)：空格、(、)、<、>、" 和控制字符按 %XX 编码，其余原样。
导出再导入能还原所有支持的块（标题、标记、列表、待办、引用、分割线、代码块、折叠块、图片、页面链接）；颜色丢失，<!-- --> 在导入时被丢弃。
4.8 Markdown 导入
4.8.1 单个 Markdown 的解析（markdown/import.rs::parse）
parse(md, &Options { image, page_exists, local_page }) -> Imported { title, doc, notes, child_pages }。用 pulldown-cmark（CommonMark），开启 ENABLE_STRIKETHROUGH、ENABLE_TASKLISTS、ENABLE_TABLES、ENABLE_YAML_STYLE_METADATA_BLOCKS，逐个事件喂给一个显式栈构建器（不递归，恶意深层嵌套不会撑爆调用栈）。
构建器状态：容器栈 stack: Vec<Frame{kind, children}>（栈底是 Doc）；当前文字块的行内节点 inline；当前文字块类型 block: Paragraph | Heading(level)；bold/italic/strike/underline 计数器；链接地址栈 links: Vec<Option<href>>（None = 不保留的链接）；正在收集的页面链接 page_link: Option<(id, label)>；本次导入内页面 id 集合 local_ids；child_pages；正在收集的图片、代码块；是否在 YAML 头里；表格当前行；notes（每类提示只记一次）。
容器种类 Kind：Doc、Quote、List{ordered, start}、Item{task: Option<bool>}、Details{open, summary}、Flat。open(kind) 时栈深已达 MAX_DEPTH = 24 就改开 Flat（关闭时把内容并回上一层）并提示"嵌套层级过深的部分已被摊平"。
事件处理：
事件
处理
YAML 头
进入后忽略所有事件直到结束
代码块中
只收集 Text，遇到结束生成 codeBlock
Start(Paragraph)
先 flush_text，block = Paragraph
Start(Heading)
flush_text；级别 min(level, 3)，大于 3 时提示"四到六级标题已并入三级标题"
Start(BlockQuote) / List / Item
flush_text 后 open(Quote / List{ordered: start.is_some(), start: 夹在 0..=999_999_999，默认 1} / Item{task: None})
TaskListMarker(checked)
栈顶 Item.task = Some(checked)
Start(CodeBlock)
围栏取 info 的第一个词作语言，缩进代码块无语言
Emphasis/Strong/Strikethrough
对应计数器加减
Start(Link) / End(Link)
见下文"链接"
Start(Image) / End(Image)
见下文"图片"
Text
在图片里→累加 alt；在页面链接里→累加 label；否则按当前标记追加文本（与上一个标记相同的文本节点合并）
Code
同上，否则生成只带 code 标记的文本（行内代码与其他标记互斥）
SoftBreak
当作一个空格
HardBreak
不在图片、页面链接里时追加 hardBreak
Rule
flush_text 后追加 horizontalRule
InlineHtml
只认 <u>、</u>（下划线计数）和 <br>、<br/>、<br />（硬换行），其余标签丢弃，标签之间的文字照常
Html（块级）
见下文"折叠块"
表格
Start(Table) 提示"表格已转为逐行的文字（编辑器暂不支持表格）"；每个单元格的行内内容单独收集；行（含表头行）结束时用 `"
End(Paragraph/Heading)
flush_text，block = None
End(BlockQuote/List/Item)
close_where(对应种类)
flush_text：取出 inline，去掉首尾的 hardBreak；为空则什么都不做；不是标题时先做子页面检测（4.8.3 节）；生成 heading{level} 或 paragraph（block 为 None 时也是段落，紧凑列表项里的文字就是这样）放进栈顶容器。
close_where(pred)：先 flush_text，然后从栈顶往下关闭：遇到满足条件的就关闭它并停止；途中遇到 Details（HTML 写的，可能没写结束标签）或 Flat 也一并关闭；遇到其他不满足的容器就停。
close_top 生成节点：
Quote → blockquote，内容为空时放一个空段落；
Details → {"type":"details","attrs":{"open":open},"content":[{"type":"detailsSummary","content":[摘要文本]或[]},{"type":"detailsContent","content":内容或[空段落]}]}；
Item → 内容不以段落开头时在最前面补一个空段落；task 为 Some 生成 taskItem{checked}，否则 listItem；
List → 子项里只要有一个 taskItem，整个列表变成 taskList（普通项转成 checked: false 的 taskItem）；否则有序为 {"type":"orderedList","attrs":{"start":start,"type":null}}，无序为 bulletList。
代码块：内容去掉末尾换行；语言非空且全是 ASCII 字母数字或 +-_#. 时才写 attrs.language；内容为空时不写 content。
链接（start_link(dest)）按顺序判断：
以 pure-note://page/ 开头：id 通过 is_page_id 且 page_exists(id)（库里已有的未删除页面）→ 开始收集页面链接；否则只保留文字（不提示）。
local_page(dest) 返回 id（指向同一次导入里的另一个 Markdown）→ 把 id 记入 local_ids，开始收集页面链接。
以 http://、https://、mailto: 开头（不区分大小写）→ 保留为 link 标记；其他（相对路径、javascript: 等）只留文字，提示"不支持的链接地址（相对路径、其他协议）已变成纯文字"。
页面链接收集期间文字、行内代码都进 label，标记不生效；End(Link) 时追加 {"type":"pageLink","attrs":{"id":id,"label":label}}。
图片（end_image）：image(src) 返回哈希时，先 flush_text（图片会把所在段落切成前后两段），再追加 {"type":"imageBlock","attrs":{"src":"attachment://<hash>","alt":alt,"caption":title}}（标题为空时不写 caption）。返回 None 时提示"有图片没有导入（外链图片或文件缺失）"：http(s) 地址变成以 alt（为空用"图片"）为文字、链接到原地址的文本；其他变成文本 （图片未导入：<alt>）。
折叠块（块级 HTML，block_html）：先 flush_text，然后扫描标签：<!-- … --> 整段跳过（导出时插入的 <!-- --> 因此消失）；<details …> 打开 Details，属性里有 open 或 open=… 时 open = true；</details> 只在栈里确有 Details 时关闭最近的一个，孤立的结束标签忽略；<summary> 取到下一个 </summary> 之间的内容，去标签、反转义、空白折叠为单个空格，写进栈顶 Details.summary；其他标签丢弃。标签之间的文字 trim 并反转义（&lt; &gt; &quot; &#39; &amp;）后各自成为一个段落。<script> 之类的内容最多以纯文字段落出现，不会成为任何可执行节点。
finish：flush_text，关闭所有容器；如果第一个块是一级标题，取它的纯文本（换行变空格、trim）作为 title 并从正文里删掉这个块（标题文字为空时也删，title 为 None）；返回 doc = {"type":"doc","content":[...]}。
4.8.2 文件与压缩包：import_file(file, filename, parent) -> ImportReport
拿 maintenance 互斥（图片文件先落盘，最后才在事务里登记，期间不能让清理插进来）
parent 有值且不存在 → NotFound
读前 4 字节判断是否 zip（PK\x03\x04），倒回开头
zip:
    条目数 > 20000 → Archive
    对每个非目录条目：
        原始名以 / 或 \ 开头，或第 2 个字节是 ':'（盘符） → 计入跳过
        enclosed_name() 拒绝 .. 与绝对路径；clean_segments：任一段以 '.' 开头、等于 __MACOSX、为空 → 跳过
        段数 > 64 → 计入"目录过深"跳过
        .md/.markdown（不区分大小写）→ read_limited(5 MB, 扫描预算)：超限提示"「名」超过 5 MB，未导入"；否则 decode_text 后 tree.add
        图片扩展名（png jpg jpeg gif webp avif）→ 只记下 名字 → 条目序号（这时不读）
        其他 → 计入跳过
    提示"N 个文件不是 Markdown 或图片，已跳过"、"N 个文件所在目录超过 64 层，已跳过"
非 zip:
    文件名不是 .md/.markdown → InvalidInput("只能导入 .md、.markdown 文件或 .zip 压缩包")
    读最多 5 MB，超限 InvalidInput("文件超过 5 MB")
    stem = strip_md_ext(safe_file_stem(filename))；tree.add([stem + ".md"], 文本)
tree 里没有任何 Markdown → Archive("压缩包里没有 Markdown 文件" / "文件是空的")

decode_text：去掉 UTF-8 BOM，按 UTF-8 宽松解码，\r\n 与 \r 统一为 \n。空的 .md 单文件导入会得到一个空页面（只有完全没有 Markdown 的压缩包才报错）。
read_limited(r, limit, budget)：最多读 limit + 1 字节，超过 limit 返回 Ok(None)；否则把实际读到的字节数加进预算，累计超过 2 GB 返回 Archive("压缩包解压后超过 2 GB，已停止")。按实际解压字节计数，不信任压缩包自报的大小。扫描 Markdown 与读取图片各用一个预算。
目录树 Tree：节点 { md: Option<MdFile{dir, path, text}>, children: BTreeMap<名字, Node> }。add(segments, text)：沿目录段建节点，文件名去掉扩展名作为键；同一目录下已有同名键且已有 md（如 a.md 与 a.markdown）时，后来者用完整文件名作键。into_entries() 前序遍历（子节点按名字的字节序），只输出子树里含 Markdown 的节点：只有图片的目录不产生页面；没有同名 .md 但下面有 Markdown 的目录产生 md = None 的条目，导入为空的上级页面（正文 {}）。前序保证每个条目的目录上级都在它前面。
解析每个条目：
先给每个条目分配 UUID（页面之间的链接要在解析时就能变成页面链接）。
by_path：md 在压缩包内的完整路径 → 条目下标；by_tail：id_tail(path) → 下标。id_tail("目录/标题_<id>.md") = "目录/<id>"，要求 _ 后的 id 至少 16 位且全是 ASCII 字母数字；同一个 tail 对应多个文件时不收录。用于 wolai 导出里文件名在下划线前多一个 -、链接里却没有的情况。
parse 的三个回调：
image(src) → ImageLoader::resolve(md 所在目录, src)：resolve_ref 得到包内路径 → 在图片表里找条目 → read_limited(100 MB, 图片预算) → sniff_image → sha256 → 本次没见过的哈希立即 write_blob 到附件目录，并记下 Attachment{filename: clean_filename(路径最后一段), mime, size, created_at: now}。任何一步失败计入 failed，返回 None。同一内容只存一份。
page_exists(id) → Store::page_exists。
local_page(dest) → resolve_ref(md 所在目录, dest) 后在 by_path 找，找不到再按 by_tail 找，返回对应的预分配 id。
标题：解析出的一级标题，否则条目名（文件名去扩展名，或目录名）；截断到 500 字符。
resolve_ref(md_dir, src)：含 :// 或以 data:、//、mailto: 开头 → None；去掉 ? # 之后的部分；百分号解码（%XX，非法序列原样保留，结果按 UTF-8 宽松解码）；为空、以 / 或 \ 结尾、最后一段是 . 或 .. → None（指向目录）；以 / 开头从压缩包根开始，否则从 md 所在目录开始；按 / 和 \ 切分：空段和 . 跳过，.. 弹出一级（已到根则 None，不能越出压缩包），含 \0 → None；结果非空时用 / 连接。<...> 写法和链接标题由 pulldown-cmark 处理。
link_pages：所有指向本次导入页面的 pageLink，label 统一改为目标页面的标题；数量大于 0 时提示"N 个指向压缩包内其他 Markdown 文件的链接已变成页面链接"。
汇总每页的 notes；failed > 0 时提示"N 张图片无法读取（格式不支持、文件缺失或过大），没有导入"；report.images = 导入的不同图片数。
create_pages 一个事务写入（write_tree）：先登记所有附件（INSERT OR IGNORE，再 UPDATE ... SET created_at = now WHERE created_at < now，已有的附件也刷新"最近使用"时间）；计算 layout（4.8.3 节），moved > 0 时提示"N 个页面按页面里的子页面链接放到了对应页面下面"；用显式栈按前序创建页面（父先于子，同级 Position::Last），正文 JSON 超过 5 MB 时创建空页面并提示"「标题」内容过大，只创建了空页面"，纯文本用 markdown::plain_text；父页面等于导入目标的记入 root_ids。任何一步失败整个事务回滚，不留下页面；已写入磁盘的图片文件成为孤儿文件，由附件清理处理。
返回 ImportReport，HTTP 层发 tree {} 事件。
4.8.3 按子页面链接恢复层级（wolai 等平铺导出）
wolai 把所有页面平铺在一个目录里，上下级只体现在"单独成段的子页面链接"上。
子页面链接的识别（note_child_page）：一个段落、紧凑列表项的文字或一个表格单元格（标题不算）的行内内容里，除了空白文本和硬换行之外恰好只有一个 pageLink，且该 id 属于本次导入（local_ids，库里已有的页面不算）→ 追加到 child_pages（按出现顺序，不去重）。正文句子中间的链接不算。
布局算法 layout(pages)（pages 为前序条目）：
dir_parent[i] = 目录上的上级条目（key 去掉最后一段在表里查到的下标），顶层为 None
movable[i]    = dir_parent[i] 为 None（顶层） 或 dir_parent 是补出来的空目录页（imported 为 None）
               // 真实页面目录（有同名 .md）里的页面永远保持原位
links[i]      = pages[i].child_pages 映射到下标（忽略不在本次导入的）
linked[c]     = c 出现在任何 links 里

// 广度优先分配
对所有 i：若 !movable[i] 或 !linked[i]，标记 placed，入队
loop:
    while 队列非空: p = 出队
        for c in links[p] (按顺序):
            if !placed[c] && movable[c]:
                placed[c]=true; parent[c]=p; by_link[c]=true; link_children[p].push(c); 入队
    取下一个未 placed 的下标作新起点（只剩互相链接成环的页面），没有则结束
未 by_link 的页面：parent = dir_parent
fix_layout(parent, by_link, dir_parent)

// 下级都被移走的补出目录页不再创建：倒序处理（先深后浅）
kids[p] = 以 p 为 parent 的页面数
for i 倒序: if imported 为 None 且 kids[i]==0 → dropped；其 parent 的 kids 减 1

输出：
    roots / children[p]：先放目录关系的下级（非 by_link、未 dropped，按条目顺序），
                         再放链接来的下级（link_children[p] 里仍 by_link 且 parent==p 的，按链接出现顺序）
    moved = by_link 为真的页面数

被多处链接的页面放在最先到达（层级最浅）的那一处，其他地方的链接仍是页面链接。
fix_layout：反复检查，直到一轮里没有需要退回的页面：
对每个起点沿 parent 往上走（状态 0 未算 / 1 本趟在走 / 2 已算出深度），回到本趟走过的节点即成环：环上所有 by_link 页面标记退回；深度从上往下算（环上的先记 0）。
深度恰好为 MAX_DEPTH + 1（65 层上级）的页面：退回离它最近的 by_link 祖先（或它自己）。
退回 = by_link = false，parent = dir_parent。只有目录关系时既不成环也不会超深，每轮至少退回一个，最终一定结束。
效果示例：ws/空间.md 里列表项 [个人中心](pages/个人中心_aaa.md)，ws/pages/个人中心_aaa.md 里单独成段的 [技术](技术_bbb.md)、表格单元格里的 [月报](<2024 - 月报_ddd.md>) → 个人中心挂到空间下，技术、月报挂到个人中心下；pages 这个补出来的目录页下级全被移走，不再创建。目录结构优先：手册/安装.md 即使被别处链接也留在"手册"下。
4.9 附件
4.9.1 上传：save_image(filename, data) -> Attachment
data 为空 → InvalidInput("文件为空")
kind = sniff_image(data) 否则 UnsupportedMedia
hash = sha256 hex
拿数据库锁（整个过程持有）
write_blob(attachments, hash, data)          // 先写文件：文件被手动删掉后重新上传可以自愈
已有记录 → UPDATE attachment SET created_at = now WHERE hash = ?，返回旧记录（文件名不变）
否则 INSERT (hash, clean_filename(filename), kind.mime, len, now)，返回新记录

写文件和写记录都在数据库锁内，清理也在同一把锁下判断和删除，所以不会出现"上传刚写好文件、清理按旧记录删掉、上传却返回成功"。HTTP 层要求 X-Pure-Note-Upload 头，超过上传上限返回 413（第 3 章）。无附件目录时返回 NoAttachmentDir。
4.9.2 清理未使用的附件（cleanup.rs）
plan(conn, att_dir, now)：
refs = 扫描所有页面（含回收站）的 content、cover、icon 得到的哈希集合（2.5.3 节）。
遍历 attachment 表：哈希不合法跳过；在 refs 里 → in_use += 1；否则 now - created_at >= 24h → 可清理候选（bytes = symlink_metadata 是普通文件时的长度，否则 0），否则 protected += 1。
遍历 attachments/ 下名字为 2 个字符的真实目录（不跟随符号链接），其中名字合法、前两位等于目录名、不在表里、不在 refs 里、是普通文件的条目：mtime 距今 ≥ 24h → 孤儿候选，否则（含读不到 mtime）protected += 1。attachments/ 不存在时只返回记录部分。
unused_attachments_at(now)（预览，不拿维护互斥，只拿数据库锁）：把候选按是否有记录汇总成 unused/unused_bytes 与 orphan_files/orphan_bytes。
remove_unused_attachments_at(now)：
拿 maintenance 互斥（与备份、恢复、导入互斥，占用时 Busy）
拿数据库锁（期间页面保存会短暂等待）
p = plan(...)                       // 重新计算，不信任之前的预览
事务：对有记录的候选 DELETE FROM attachment WHERE hash = ?；提交
对每个候选 remove_file(path)：
    成功 → freed_bytes += bytes
    NotFound → 不算失败（记录在、文件早已没了）
    其他错误 → failed += 1，不计入 removed
    计入 removed 或 orphans_removed

先删记录再删文件：中途失败最多留下没有记录的孤儿文件，下次清理会处理，不会留下"有记录、没文件"。unused_attachments()、remove_unused_attachments() 用当前时间调用 _at 版本。HTTP 层：预览所有端口都可用，执行只允许桌面窗口端口（manage_allowed），否则 403。没有自动清理。
4.10 备份与恢复（backup.rs）
4.10.1 生成备份：backup_to(dest) -> BackupInfo
拿 maintenance 互斥
stage = 数据目录下临时目录 .backup-*
snapshot = take_snapshot(拿数据库锁, stage)     // 只在这一步占用数据库
pack_backup(snapshot, attachments, dest)         // 打包附件时不持数据库锁，其他请求照常

take_snapshot：打开 stage/pure-note.db，Backup::new(conn, dst).run_to_completion(256, 0, None)。在线备份得到一致快照。
pack_backup：从快照读 user_version、COUNT(*) FROM page、SELECT hash FROM attachment ORDER BY hash；逐个检查文件（哈希非法跳过，metadata 是文件 → 进清单，否则 missing += 1）；写 <dest>.part：manifest.json → pure-note.db → 每个附件 attachments/<前两位>/<hash>；finish 后 sync_all，再 rename 到 dest。任一步失败删除 .part，不会留下看起来完整的文件。
backup_for_download() -> Download：备份到 <数据目录>/.backup-dl-<uuid>.zip，打开文件取长度，无论打开成功与否立即删掉路径（已打开的句柄仍可读），HTTP 层流式返回，读完即释放空间；filename = backup_filename()。
scratch_file()：数据目录下 .upload-* 临时文件（NamedTempFile，丢弃即删）。HTTP 层把上传的导入包、备份包边收边写到这里，不进内存。
4.10.2 恢复：restore_from(file) -> RestoreReport
拿 maintenance 互斥
stage = 数据目录下临时目录 .restore-*
1. staged = stage_backup(file, stage)        // 解包、校验、升级；此时没碰任何现有数据
2. conn = 拿数据库锁，一直持有到结束          // 期间没有别的写入能插进来
3. 当前数据备份：backups/before-restore-<UTC>.zip（take_snapshot + pack_backup，同 10.1）
4. 附件只增不删：对每个 staged 附件，目标已存在就跳过（内容寻址，必然相同），否则 rename stage/att/<hash> → blob_path
5. conn.restore(MAIN_DB, stage/pure-note.db)   // SQLite 备份接口写回正在使用的连接
   重新设置 journal_mode=WAL、synchronous=NORMAL，再 migrate 一次（快照已升级，这是保险）
返回 { pages, attachments: staged 数, previous_backup: 文件名 }

任一步失败，现有页面数据保持原样；第 3 步之前失败不会生成 before-restore 备份。磁盘上原有、备份里没有的附件保留（恢复后成为孤儿或继续被引用）。恢复后 HTTP 层发 reset 事件。恢复只允许桌面窗口端口（403）。
stage_backup(file, stage)：
不是 zip → Archive("不是有效的备份文件（无法按压缩包打开）")；条目数 > 200 万 → Archive。
读 manifest.json（缺失 → "不是 pure-note 的备份文件（缺少 manifest.json）"；超过 64 MB、无法解析 → Archive）；format 不等、version > 1 → Archive；schema_version > 5 → SchemaTooNew；附件清单里哈希不合法或重复 → Archive("manifest.json 里的附件清单不合法")。
遍历条目（跳过目录）：条目名重复 → Archive。pure-note.db → 写到 stage/pure-note.db（上限 16 GB）并 sync_all。其他条目只认 attachments/<两位>/<hash>：三段、首段是 attachments、哈希合法、分片等于前两位、且在清单里，否则忽略；写到 stage/att/<hash>（落盘位置只由哈希决定，不用条目名），上限 min(2 GB, max(声明大小, 1))；实际长度或 sha256 与清单不符 → Archive("附件 … 的内容与它的哈希不符，备份可能已损坏")。所有复制都累计解压字节，超过 64 GB → Archive。
没有数据库 → Archive；解出的附件数不等于清单数 → Archive("备份不完整：…")。
validate_db：integrity_check 只返回 ok；1 <= user_version <= 5（新版本 SchemaTooNew，0 → "版本号缺失"）；必需表存在（版本 ≥ 3 时含 attachment）；返回 COUNT(*) FROM page。
upgrade_snapshot：journal_mode = DELETE（避免旁边多出 -wal），migrate（失败 → Archive("备份里的数据库无法升级到当前版本：…")），再 integrity_check 必须为 ok。
4.10.3 自动备份
core（backup.rs）：
auto_backup_due(interval_hours, now)：取 backups/ 里文件名最新的一份合法 auto-*.zip（list_auto 按时间戳字符串排序），解析时间；没有 → true；否则 now - last >= interval_hours * 3_600_000。不另存状态，改间隔、删文件都自然生效；手动备份和 before-restore 备份不算。
run_auto_backup(keep)：调用 run_auto_backup_inner，结果写进内存里的 AutoBackupStatus：成功设 last_ok_ms = now、last_file、清空 last_error；失败只设 last_error（保留上次成功的信息）。
run_auto_backup_inner(keep)：建 backups/；目标 auto-<UTC>.zip 已存在（同一秒内第二次）→ Busy；backup_to(dest)（失败则不做任何清理：宁可多留几份，也不在没有新备份时删旧的）；再列出所有自动备份，超出 max(keep, 1) 的部分从最旧开始删，永远不删刚写的这份；返回 AutoBackupInfo{filename, pages, attachments, removed}。只处理名字合法的普通文件，符号链接、目录、其他文件不动。
auto_backup_count()、auto_backup_status()、record_auto_backup_error(msg)。
server（scheduler.rs）：
spawn_auto_backup(store, dir)：tokio::time::interval(300 秒)，MissedTickBehavior::Delay（睡眠唤醒后只补一次）；第一次 tick 立即触发，所以启动时检查一次、之后每 5 分钟一次。
tick(store, dir, now) -> bool：每次重新 Settings::load(dir)（所以改设置无需重启，最迟 5 分钟生效）；读失败 → record_auto_backup_error(原因)，不备份、不用猜测的默认值；enabled = false → 跳过；auto_backup_due（spawn_blocking，出错按未到点）；到点 → run_now(keep)。应用关闭期间不补多份，下次启动发现过期就补一份。
run_now(store, keep)：spawn_blocking 调用 run_auto_backup，写 info/warn 日志；阻塞任务本身异常按 Busy。设置页的"立即备份"也走它（只允许桌面窗口端口）。
结果在 Store 上，桌面端两个端口读到同一份；只在内存，重启后清空。
4.11 数据目录锁（lock.rs）
DataDirLock::acquire(data_dir)：
create_dir_all(data_dir)；
Unix 上权限不是 0700 就改成 0700（macOS 主目录默认对其他用户可读，不收紧的话别的账户能复制整个笔记库；用户自己指定的目录同样处理）；非 Unix 不处理；
打开（不存在则创建，不截断）<data_dir>/.lock；
File::try_lock()（标准库独占文件锁，Rust ≥ 1.89）：成功返回持有文件句柄的锁对象；WouldBlock → Error::Locked(data_dir)；其他 IO 错误 → Io。
锁随进程退出由操作系统释放，崩溃不会留下死锁；.lock 文件本身留在目录里。两个可执行文件的启动顺序都是：Settings::load（坏设置先报错）→ DataDirLock::acquire → Store::open(<data>/pure-note.db) → spawn 回收站清理与自动备份 → 启动 HTTP 服务。锁对象要活到进程结束。
第 5 章 前端应用
本章覆盖 web/ 下除编辑器内核（web/src/editor/，见 第 6 章）以外的全部前端：工程配置、启动与路由、接口客户端、状态管理、自动保存与冲突、变更订阅、各组件、时间线计算、弹出层规则、样式体系和 e2e 依赖的 data-testid。接口字段以 第 3 章 为准，页面与属性的数据含义见 第 2 章，桌面外壳一侧的对接见 第 7 章，测试见 第 8 章。
技术栈照搬：React 19 + TypeScript 5.9（严格模式）+ Vite 8 + zustand 5 + react-router-dom 7（BrowserRouter）+ @dnd-kit/core（侧边栏拖拽）。不用 UI 组件库，所有控件自绘，样式集中在一个 web/src/styles.css。
5.1 工程配置
5.1.1 目录
web/
  index.html               入口；同步加载 /theme-init.js，再加载 /src/main.tsx
  public/theme-init.js     首屏主题脚本（原样复制到 dist，不经打包）
  public/favicon.svg
  scripts/gen-api.mjs      OpenAPI → TS 类型
  scripts/update-fontawesome.mjs  下载 Font Awesome 到 src/assets/fontawesome
  src/main.tsx  App.tsx  styles.css
  src/api/client.ts  schema.d.ts（生成，勿手改）
  src/lib/*.ts             纯逻辑与 hooks；除 store（由 remote.test.ts 覆盖）、useDismiss、useEscape 外都有同名 *.test.ts
  src/components/*.tsx
  src/editor/*             编辑器（06-editor.md）
  src/assets/fontawesome/  solid.svg regular.svg brands.svg icons.json LICENSE.txt（提交进仓库）
  e2e/*.mjs  perf/*.mjs    Playwright 脚本（08-testing.md）

5.1.2 package.json 脚本
脚本
命令
说明
dev
vite
开发服务器，端口 5173
build
tsc --noEmit && vite build
先类型检查再打包到 web/dist
lint
eslint . --max-warnings 0
零 warning 零 error
typecheck
tsc --noEmit

test
vitest run
单测
gen:api
node scripts/gen-api.mjs
生成接口类型
icons:update
node scripts/update-fontawesome.mjs [版本]
更新图标
"type": "module"。依赖版本以现有 web/package.json 为准（TipTap 固定 3.35.2，其余 ^）。
5.1.3 Vite（web/vite.config.ts）
插件只有 @vitejs/plugin-react；从 vitest/config 导入 defineConfig，同一文件里配 test.environment: "node"。需要 DOM 的测试文件首行写 // @vitest-environment happy-dom（如 lib/theme.test.ts）。
server.port = 5173；server.proxy["/api"] = { target: "http://localhost:3210", changeOrigin: true }，开发时接口走本机的 pure-note-server（默认端口 3210）。
没有 manualChunks、没有 React.lazy/动态 import()：产物是单个 JS（约 1.29 MB，gzip 约 404 KB）和单个 CSS。
Font Awesome 的 sprite 和索引用 ?url 导入，产物里是带哈希的独立文件（assets/solid-*.svg、assets/icons-*.json 等），不内联进 JS。
开发代理的约束：changeOrigin 只改写 Host，不改 Origin。服务端 crates/server/src/guard.rs 的 check_write_origin 要求写请求的 Origin 等于 http://<Host>。按代码推断，经 5173 访问时浏览器写请求带 Origin: http://localhost:5173，会被拒绝（403）。e2e 和日常使用都直接访问服务端端口。
5.1.4 构建产物如何被 Rust 嵌入
crates/server/src/assets.rs 用 rust-embed：#[derive(RustEmbed)] #[folder = "../../web/dist"] struct Assets;。所以 Rust 编译前必须先 pnpm --dir web build（CI 里 web job 先跑，上传 web/dist 给 rust job；scripts/release-macos.sh 也先 build 前端）。
静态路由 serve：/api/ 下没匹配的返回 404；路径带扩展名且文件不存在返回 404；其余（含 /p/<id>、/trash）回退到 index.html，实现 SPA History 路由。
缓存：assets/ 下 public, max-age=31536000, immutable，其他（index.html、theme-init.js、favicon.svg）no-cache。
返回 index.html 前，inject_theme 把服务端保存的主题写进 <html ... data-pref="system|light|dark">（只接受 THEMES 里的三个固定值）。这是首屏无闪烁的关键，见 §9.2。
CSP 禁止内联脚本，所以首屏主题脚本必须是独立文件 public/theme-init.js。
5.1.5 TypeScript 与 ESLint
web/tsconfig.json：target/lib ES2022 + DOM + DOM.Iterable，module ESNext，moduleResolution bundler，jsx react-jsx，strict，noUncheckedIndexedAccess，noUnusedLocals，noUnusedParameters，noFallthroughCasesInSwitch，isolatedModules，skipLibCheck，noEmit，types: ["vite/client"]；include: ["src", "vite.config.ts", "eslint.config.js"]。
web/eslint.config.js（flat config，typescript-eslint 的 tseslint.config）：
忽略 dist、src/api/schema.d.ts。
js.configs.recommended + tseslint.configs.recommended。
src/**/*.{ts,tsx}：浏览器全局变量，启用 eslint-plugin-react-hooks 的 recommended 规则（含 exhaustive-deps；确需只在挂载时执行的 effect 用 // eslint-disable-next-line react-hooks/exhaustive-deps 并写明原因）。
public/**/*.js：浏览器全局、sourceType: "script"、ES2022。
scripts/**/*.mjs、*.config.{js,ts}：Node 全局。
e2e/**/*.mjs、perf/**/*.mjs：Node + 浏览器全局（page.evaluate 回调在浏览器里跑）。
验收：pnpm --dir web lint 与 typecheck 必须零输出。
5.1.6 OpenAPI 类型生成
scripts/gen-api.mjs：
在仓库根执行 cargo run -q -p pure-note-server -- --print-openapi，拿到 JSON。
写 openapi/openapi.json。
用 openapi-typescript 生成 AST，astToString 后加首行注释 // 此文件由 pnpm gen:api 生成，请勿手改。，写到 web/src/api/schema.d.ts。
两个文件都提交。CI 的 api-types job 重新生成后 git diff --exit-code openapi web/src/api/schema.d.ts，有差异即失败。前端只通过 components["schemas"] 取类型（见 §3）。
5.1.7 Font Awesome 本地分发
脚本 web/scripts/update-fontawesome.mjs：
DEFAULT_VERSION = "7.3.1"，可用命令行参数覆盖，必须匹配 ^\d+\.\d+\.\d+$。
npm pack @fortawesome/fontawesome-free@<版本> 到临时目录，解压后核对 package.json 的版本。
读 metadata/icon-families.json、metadata/categories.yml（自带极简解析器 parseCategories，只认 <id>: /   icons: /     - name /   label: 这一种写法）、sprites/{solid,regular,brands}.svg。
校验：每个图标在元数据里声明的样式，sprite 里必须有同名 <symbol id>；每种样式的索引条数必须等于 sprite 的 symbol 数。不一致就抛错退出。
输出（先删再建 src/assets/fontawesome/）：三个 sprite 原样复制（保留官方署名注释）、LICENSE.txt、icons.json。
icons.json 格式（lib/icons.ts 的 RawIndex）：
{ version: "7.3.1",
  categories: [ [id, label], ... ],                 // 68 个
  icons: [ [name, letters, label, terms, catIdx[]], ... ] }  // 按 name 排序，1992 个
// letters：样式首字母组合，如 "s"、"sr"、"b"（s=solid r=regular b=brands）
// terms：搜索词用空格连接；catIdx：categories 的下标

当前版本按样式展开共 2163 项：solid 1422、regular 169、brands 572。
lib/icons.ts：
存储格式 fa:<solid|regular|brands>:<name>，校验正则 FA_RE = /^fa:(solid|regular|brands):([a-z0-9]+(?:-[a-z0-9]+)*)$/，名称最长 64（与服务端一致）。parseIcon(value)：空值 → null；以 fa: 开头但不合法 → null（不显示）；其他字符串 → {kind:"text"}（旧 emoji 原样显示）。
spriteHref(style, name) = <sprite 的哈希 URL>#<name>，渲染为 <svg class="pi fa-icon"><use href=…/></svg>；iconElement(value) 是给编辑器里非 React 渲染处用的 DOM 版（文字图标用 textContent）。
常量：DEFAULT_PAGE_ICON = "fa:regular:file"（无图标时的占位）、DEAD_PAGE_ICON = "fa:solid:link-slash"（失效链接）、STYLE_LABEL（实心/线框/品牌）、COMMON_ICONS（约 70 个 样式:名称，无搜索词时按此顺序排最前）。
索引懒加载 loadIndex()：模块级 loading Promise 记忆化；fetch(indexUrl) → buildIndex（每个图标的每种样式展开成一个 FaEntry {name, style, label, haystack, categories}，haystack 是小写的 name label terms）。失败时把 loading 置回 null，下次可重试。
searchIcons(index, {query, style, category})：按样式、分类过滤；无词时按 COMMON_ICONS 排名，其余排后；有词时（空格分词，每个词都要出现在 haystack 里）phrase = words.join("-")，排名 0 名称全等 / 1 前缀 / 2 包含 / 3 只在英文名或搜索词里；同档保持原顺序（名称序，solid 在 regular 前）。
randomIcon(candidates, current, random)：候选多于 1 个时排除当前图标再随机；无候选返回 null。
随机图标 newPageIcon(random)：从索引里排除 brands 后随机；索引加载失败时从 COMMON_ICONS 随机，返回 fa:<样式:名称>。新建页面（store.createPage、NewRowPanel）和打开无图标页面（PageView）都调用它，所以第一次新建或打开无图标页面时也会加载索引。
5.2 启动、路由与整体布局
5.2.1 启动顺序（web/src/main.tsx）
找 #root，没有就抛错。
installCloseGuard()：挂 window.__pureNoteBeginClose / __pureNoteCloseResult（§5.5）。放在渲染之前，保证窗口刚打开就关闭也能找到。
installCommandBridge()：挂 window.__pureNoteCommand（§2.4）。
Promise.all([initTheme(), loadSidebarFromServer()]).finally(render)：先确定主题和侧边栏宽度再渲染 <StrictMode><App/></StrictMode>。两者失败都不阻塞渲染；initTheme 自带 1500 ms 超时。
导入 ./styles.css。
5.2.2 路由表（App.tsx）
App = <BrowserRouter><Shell/></BrowserRouter>。Shell 里：
路径
元素
行为
/
Home
未加载显示"加载中…"；有页面时 <Navigate replace> 到第一个 parent_id === null 的节点；没有页面显示空状态（empty-state）和"新建第一个页面"按钮（create-first），新建后跳 /p/<id>?focus=title
/p/:id
PageView
§6.3
/trash
TrashView
§6.8
*
<Navigate to="/" replace>

?focus=title：PageView 挂载时聚焦标题输入框并用 setParams(..., {replace:true}) 删掉该参数。所有"新建并打开"的入口都带它。
5.2.3 Shell 布局与全局状态
DOM 结构：.app（flex 横排）= <Sidebar> + <main class="main"> + 可选的 SearchPalette / SettingsDialog / DataDialog / .toast。
侧边栏收起时，main 里绝对定位一个 .topbar（zIndex: 5），放"展开侧边栏"按钮（.side-expand，图标 fa:solid:angles-right）。
store.error && loaded 时显示 .banner："无法连接服务：…" + "重试"（调 refresh）。
Shell 本地状态：toast: string|null、searching: boolean、settingsOpen: boolean、data: {parent: string|null} | null（导入与备份对话框，parent 是导入目标页面）。
toast：notify(m) 设置文字，4000 ms 后自动清除，带"关闭"按钮；同时只有一条，新的覆盖旧的。错误和普通提示（"已移入回收站（N 个页面）""已另存为副本"）都走它，各组件的 onError 参数就是 notify。
挂载时 refresh() 拉页面树。
5.2.4 全局快捷键与命令桥
快捷键（都挂在 window 的 keydown）：
组合
判断
行为
切换侧边栏
(metaKey || ctrlKey) && key === "\\"
preventDefault，setSidebar({collapsed: !collapsed})
全局搜索
isSearchShortcut(e)：metaKey 且无 Ctrl/Alt/Shift，code === "KeyK" 或 key 小写为 k，组合态不算
preventDefault；gate("search","key") 通过才 setSearching(v => !v)（开关式，再按一次关闭）。只认 Command，Ctrl+K 不触发
新建页面
isNewPageShortcut(e, isDesktopShell())
preventDefault，runCommand("new-page","key")
isNewPageShortcut(e, desktop)：组合态、无 Cmd/Ctrl、带 Shift 都返回 false；按键须是 code === "KeyN" 或 key 小写为 n（macOS 上 Option+N 的 key 是 ˜，所以要看 code）；桌面端要求不带 Alt（Cmd/Ctrl+N），浏览器要求带 Alt（Cmd/Ctrl+Alt+N），因为浏览器里 Cmd/Ctrl+N 是新窗口。isDesktopShell() 判断 window.__PURE_NOTE_DESKTOP__ === true（Tauri 用 initialization_script 注入）。
命令桥（lib/commands.ts）：
COMMANDS = ["new-page", "search", "settings"]，isCommand 校验；外部传入的其他字符串一律忽略，不当代码或路由用。
registerCommands(handlers) 合并进模块级 handlers，返回的注销函数把 handlers 清空。Shell 注册：new-page → newPage()（createPage(null) 后跳 ?focus=title，失败 toast）；search → setSearching(v => !v)（桌面菜单的 Cmd+K 加速键会拦截按键，网页收不到，所以菜单命令也要能关闭）；settings → 打开设置。
runCommand(name, source = "menu")：不是合法命令或没注册返回 false；gate 判为重复时返回 true 但不执行；否则执行并返回 true。
installCommandBridge()：window.__pureNoteCommand = (name) => runCommand(name, "menu")，桌面菜单项通过它触发。
去重 gate(name, source, now)：GATE_MS = 300。记录每个命令上次执行的时间和来源；只有来源不同且间隔在 [0, 300) ms 内才判为重复（同一次按键被菜单加速键和网页按键各收到一次）。同一来源的连续触发不挡，快速连按两次 Cmd+K 能"打开再关闭"。resetGate() 供测试。
5.2.5 SSE 订阅（Shell 里的 subscribe）
挂载时 subscribe({...})（lib/events.ts，§5.6），回调：
onTree：refresh()；当前在 /trash 时再 refreshTrash()。
onPage(id, version)：markRemote(id, version)。
onTreeItem(id)：clearRemote(id)（页面是否还在由刷新后的树判断，见 §6.3 的 deletedElsewhere）。
onReset：prepareReset()（清掉所有本地草稿并禁止写入）后 location.reload()。
onResync：同 onTree。
5.2.6 对话框挂载
SearchPalette（searching）、SettingsDialog（settingsOpen；它的"打开导入与备份…"会先关设置再 setData({parent:null})）、DataDialog（data）。三者都是条件渲染，关闭即卸载，未提交的输入不保留。
5.3 接口客户端（web/src/api/client.ts）
类型：全部从生成的 components["schemas"] 取别名：Health、Page（PageDto）、PageNode、PageRef、TimelineRow、TrashItem、SearchHit、Attachment、AccessInfo、Preferences、ImportResult、RestoreResult、UnusedAttachments、CleanupResult、SidebarPrefs、AutoBackupStatus、AutoBackupSettings、CreatePageRequest、UpdatePageRequest、MovePageRequest。前端不手写接口结构。
错误类：
ApiError(status, message)：服务端非 2xx。message 优先取响应 JSON 的 error 字段，否则 statusText。
ConflictError extends ApiError：409 且响应带数字 current_version 时抛出，带 currentVersion。
NetworkError：fetch 本身抛错（断网、服务停了），可重试。
request<T>(path, init)：
assertWritable(method)：isResetting() 为真且方法不是 GET 时直接抛 NetworkError("数据已被恢复为备份，页面即将重新加载")，旧库的内容不能写进新库。
fetch("/api/v1" + path)，头部固定 Content-Type: application/json 和 X-Pure-Note-Client: <CLIENT_ID>（来自 lib/events.ts，用于忽略自己触发的 SSE 事件），可被 init.headers 覆盖。
解析错误如上；成功返回 res.json()。
上传：uploadImage(file, filename) 和 uploadFile<T>(path, file, filename) 不走 request：请求体是原始字节，头部 Content-Type: application/octet-stream、X-Pure-Note-Upload: 1、X-Filename: encodeURIComponent(filename)；uploadFile 另带 X-Pure-Note-Client（uploadImage 不带）。两者都先 assertWritable("POST")。
下载地址：exportUrl(id) = /api/v1/pages/<id>/export，BACKUP_URL = "/api/v1/backup"，用 lib/transfer.ts 的 startDownload(url)（临时 <a download rel=noopener> 点击后移除，浏览器直接流式保存）。
api 对象（路径都相对 /api/v1，id 一律 encodeURIComponent）：
方法
请求
health()
GET /health（can_restore 决定是否显示恢复入口）
tree() / favorites()
GET /tree / /favorites
createPage(body)
POST /pages
getPage(id) / updatePage(id, body)
GET / PUT /pages/{id}
movePage(id, {parent_id, place})
POST /pages/{id}/move
setFavorite(id, favorite)
PUT /pages/{id}/favorite
breadcrumbs(id)
GET /pages/{id}/breadcrumbs
timelineRows(id)
GET /pages/{id}/rows
trashPage(id)
DELETE /pages/{id} → {count}
listTrash() / emptyTrash()
GET / DELETE /trash
restorePage(id) / purgePage(id)
POST /trash/{id}/restore / DELETE /trash/{id}
search(q, limit=20, signal)
GET /search?q=&limit=
getPreferences() / setPreferences(theme)
GET / PUT /preferences
getSidebar() / setSidebar(body)
GET / PUT /preferences/sidebar
getAccess() / setAccess(enabled, port?)
GET / PUT /access
getAutoBackup() / setAutoBackup(body)
GET / PUT /settings/auto-backup
autoBackupNow()
POST /backup/auto
restoreBackup(file, name)
上传 POST /backup/restore
importFile(file, name, parent)
上传 POST /import[?parent=<id>]
getUnusedAttachments() / cleanAttachments()
GET / POST /maintenance/attachments
uploadImage(file, name)
上传 POST /attachments
5.4 状态管理（web/src/lib/store.ts）
一个 zustand store useStore = create<State>(...)。组件读状态用 useStore(selector) 或 useStore()，调 action 多用 useStore.getState() 避免订阅。
5.4.1 state 字段
字段
类型
含义
nodes
PageNode[]
整棵页面树（不含回收站），服务端已按同级顺序排好
treeSeq
number
每次 refresh() 成功后 +1。时间线看板用它作为重新读取条目的依赖（服务端不推送行数据，树一变就重拉）
favorites
PageNode[]
收藏列表
trash
TrashItem[]
回收站列表（只有打开回收站时才拉）
expanded
Set<string>
侧边栏展开的节点 id，初值读 localStorage
sidebar
{width, collapsed}
初值读 localStorage，启动时与服务端合并
loaded
boolean
首次 refresh 完成（成功或失败）
error
string | null
最近一次 refresh 的错误
remote
Record<id, number | "gone">
别处对某页的最新改动：对方保存后的版本号，或 "gone"
5.4.2 actions
refresh()：并行 api.tree() + api.favorites()，成功后 {nodes, favorites, loaded:true, error:null, treeSeq+1}；失败只设 error 和 loaded:true，保留旧树。
refreshTrash()：trash = await api.listTrash()，错误抛给调用方。
toggleExpanded(id, force?)：force 为布尔时强制展开/收起，否则取反；写 localStorage 后 set。
setSidebar(patch)：合并后写 localStorage 并 set；只有 width 变了才把 sidebarDirty = true、设置 pending 标记，并在 400 ms 防抖后 flushSidebar()。
createPage(parent)：api.createPage({parent_id: parent, title: "", icon: await newPageIcon()})；有父页面就 toggleExpanded(parent, true)；refresh()；返回新 id。标题传空字符串，界面显示"无标题"占位。
movePage(id, move)：api.movePage(id, {parent_id: move.parentId, place: move.place})；新父页面展开；refresh()。
setFavorite(id, fav) → refresh()。
trashPage(id) → refresh()，返回移入回收站的页面数 count。
restorePage(id) → 同时 refresh() 和 refreshTrash()。
purgePage(id) / emptyTrash() → refreshTrash()。
markRemote(id, version)：已是 "gone" 或已记录的版本 ≥ version 时不变（防乱序的旧事件），否则记新版本。
markGone(id)：记 "gone"。目前没有调用方（App 收到 onTreeItem 调的是 clearRemote），重写时保留即可。
clearRemote(id)：删除该键；不存在时返回原 state（不触发渲染）。
patchNode(id, patch)：只改 title / icon / has_board，同时更新 nodes 与 favorites，不重拉树。编辑标题、换图标、保存后同步侧边栏都用它。
5.4.3 本地持久化
localStorage key
内容
读写位置
pure-note:expanded
展开的节点 id 数组
store.ts readSet/writeSet
pure-note:sidebar
{width, collapsed}
store.ts
pure-note:sidebar-pending
"1" 表示本地宽度还没写到服务端
store.ts
pure-note:theme
system/light/dark
lib/theme.ts、public/theme-init.js（两处同一个键）
pure-note:draft:<pageId>
StoredDraft JSON
lib/drafts.ts
pn.timeline.<pageId>.<boardKey>
{scale, collapsed[], listHidden}
components/Timeline.tsx
所有读写都包在 try/catch 里：存储被禁用或写满时静默降级，不影响功能。
5.4.4 侧边栏偏好的服务端同步
桌面窗口的内部端口每次启动都变，localStorage 按来源隔离，所以宽度存服务端；是否收起只存本地（每个窗口自己的显示状态）。
lib/sidebarPrefs.ts：SIDEBAR_MIN = 180、SIDEBAR_MAX = 480、SIDEBAR_DEFAULT = 260；clampWidth(w) 非有限数回默认，否则取整并夹到 [180, 480]。
pickSidebar(server, local, localPending)：本地有 pending → 用本地并要求补写；服务端读不到 → 用本地；否则 {width: clampWidth(server.width), collapsed: local.collapsed}。
loadSidebarFromServer()（main.tsx 启动时调用）：读服务端（失败当 null）→ pickSidebar → setState 并写回 localStorage → 需要补写则 flushSidebar()。
pushSidebar()：清定时器；不脏或 isResetting() 时返回；先把 sidebarDirty 置 false 再 api.setSidebar({width, collapsed: false})（collapsed 服务端不用，固定传 false）；成功且期间没有新改动则清 pending 标记；失败重新置脏。
模块加载时 registerSaver({hasUnsaved: sidebarDirty || 在途, flush})：关闭窗口前一并写完。
5.5 自动保存、草稿、关闭保护与冲突
5.5.1 Autosaver（web/src/lib/autosave.ts）
interface Draft { title?; content?; plain_text?; icon?; cover?; props? }   // 只含改过的字段；cover/props 空串 = 清除
type SaveStatus = "saved" | "dirty" | "saving" | "offline" | "conflict" | "error";
new Autosaver(initialVersion, {
  save(draft, baseVersion): Promise<Page>,   // PageView 里就是 api.updatePage(id, {base_version, ...draft})
  delayMs = 500, maxWaitMs = 700, retryMs = 3000,
  onStatus(status, detail?), onSaved(page), persistDraft?(draft|null, baseVersion),
  setTimer?, clearTimer?, now?            // 测试用假时钟
})

内部状态：version（基准版本）、pending: Draft|null、inflight、current（在途 Promise）、timer、dirtySince（这批编辑第一次的时间）、status、disposed。只读属性：currentStatus、baseVersion、hasUnsaved = pending !== null || inflight。
edit(change)：
disposed 则忽略。
pending = {...pending, ...change}（同字段后写覆盖先写），persistDraft(pending, version)。
处于 conflict 时只累积，不保存。
置 dirty；dirtySince ??= now；schedule(max(0, min(delayMs, dirtySince + maxWaitMs - now)))。
效果：停手 500 ms 保存；一直不停地打字时，从这批第一次编辑起最多 700 ms 也会保存一次，加上本机请求的几毫秒，服务进程崩溃最多丢 1 s 输入。
run()（定时器触发，经 start() 保证同时只有一个在途）：
在途、无 pending 或冲突时直接返回。
取出 draft = pending，pending = null，dirtySince = null，inflight = true，状态 saving。
成功：version = page.version，onSaved(page)；期间又有新编辑则 persistDraft(pending)、状态 dirty、schedule(0)；否则 persistDraft(null)、状态 saved。
失败：pending = {...draft, ...(pending ?? {})}（失败的内容放回，不覆盖在途期间更新的字段），persistDraft(pending)。ConflictError → conflict，detail 为服务端版本号字符串，停止自动保存；NetworkError → offline，retryMs 后重试；其他 → error（不自动重试，下次编辑再试）。
flush()：取消定时器后循环：等在途的那次结束；无 pending 或冲突就返回；否则 start() 并等待；结果是 offline/error/conflict 就返回（交给重试定时器，不在循环里反复重试）。保证"返回时要么全部写完，要么失败且 hasUnsaved 为真"。
冲突相关：
restoreConflict(draft, draftBase, serverVersion)：重开页面时发现草稿基于旧版本。pending = draft，version = draftBase（基准版本必须一直停在旧版本，否则下次打开会被当普通草稿保存，静默覆盖对方），persistDraft(pending, draftBase)，状态 conflict（detail = serverVersion）。
resolveOverwrite(serverVersion)：version = serverVersion，状态 dirty/saved，flush()。
discardPending(serverPage)：pending = null，version = serverPage.version，persistDraft(null)，onSaved(serverPage)，状态 saved。
takePending()：返回当前 pending（另存副本、刷新时转冲突用）。
dispose()：disposed 并取消定时器。
状态机简图：
saved --edit--> dirty --timer--> saving --ok--> saved / dirty(期间又有编辑, schedule 0)
                                       --409--> conflict  (只累积，等用户选择)
                                       --网络--> offline --retryMs--> saving
                                       --其他--> error   (下次 edit 再调度)
conflict --resolveOverwrite--> dirty→saving ;  --discardPending--> saved

5.5.2 草稿（web/src/lib/drafts.ts）
key pure-note:draft:<pageId>，值 StoredDraft {draft, baseVersion, savedAt}。
saveDraft(pageId, draft, baseVersion)：isResetting() 时什么都不做；draft 为 null 或空对象时删除键；写失败静默。
loadDraft(pageId)：结构不对（baseVersion 不是数字、draft 不是对象）返回 null。
clearDraft(pageId) = saveDraft(pageId, null, 0)。
draftDiffers(draft, page)：草稿里出现的字段（title、props、icon、cover、content）有任何一个与服务端不同就为真；props/icon/cover 的服务端 null 按空串比。
PageView 的 readRestored(page)：无草稿 → 无；baseVersion === page.version → 普通草稿，挂载后 saver.edit(draft) 自动保存并显示"已恢复上次未保存的内容。"横幅；基于旧版本但内容与服务端相同 → clearDraft 丢弃；基于旧版本且不同 → 冲突（conflictBase = 草稿版本），挂载后 saver.restoreConflict(...)，初始状态直接是 conflict。
5.5.3 离开页面
Loaded 里：
beforeunload：!isResetting() && saver.hasUnsaved 时 flush() 并 e.preventDefault()（浏览器离开确认）。恢复备份后的重载不弹确认。
visibilitychange 变为 hidden 时 flush()。
标题框和编辑区 onBlur 时 flush()。
卸载（切换页面）时 flush().finally(() => { saver.dispose(); refresh(); })：离开时刷新一次页面树，看板和侧边栏拿到最新属性。
registerSaver(saver)，卸载时注销。
5.5.4 冲突面板 ConflictPanel（components/ConflictPanel.tsx）
props：pageId、reopened（重开时发现的冲突，文案不同）、ready（编辑器就绪，"我的版本"取自屏幕，没就绪时按钮全禁用）、mine(): {title, content}、onSeen(version)、onDiscard、onOverwrite、onSaveCopy。
文案说明"现在屏幕上是你的版本，两边的内容都还在"。按钮：查看对方版本 / 另存我的修改为副本 / 放弃我的修改（danger）/ 用我的版本覆盖。
查看对方版本：api.getPage(pageId) 后 onSeen(theirs.version)（覆盖时以用户看过的版本为基准），foldDiff(diffLines(docLines(theirs.content), docLines(mine.content)))。标题不同时单独一行说明。没有差别显示"两边的内容没有差别。"。再点收起；有"刷新对比"；失败可"重试"。
放弃、覆盖都要二次确认（conflict-confirm 区块 + "确认放弃/确认覆盖"）；另存副本不需要确认。
run(fn)：busy 期间不再接受点击，结束后清 busy 和确认态，防止连点生成重复副本。
PageView 里三种处理：
另存副本 resolveSaveCopy：在同一父页面下、紧跟当前页（place: {after: id}）新建页面，标题 <原标题或"无标题">（我的修改），内容取编辑器当前 JSON 与 plainTextOf(editor)；然后 adoptServer() 采用对方版本、refresh()、toast"已另存为副本"并跳到副本。副本建好但采用对方版本失败时提示"副本已创建，但……仍停留在冲突状态"，避免用户再点一次。
放弃 resolveDiscard → adoptServer()：重新 getPage，saver.discardPending(fresh)，用服务端值重置 title/icon/cover/props，editor.commands.setContent(loadContent(fresh.content), {emitUpdate:false})，setHasBoard，patchNode，清 serverVersion 与 remote。读取失败时提示"你的修改还保留着"。
覆盖 resolveOverwrite：先 saver.edit({title, icon, cover, props, content, plain_text}) 把屏幕上的全部字段放进待保存（否则对方改过、我没动的字段会保留对方的值），再 saver.resolveOverwrite(serverVersion)。serverVersion 是最后一次 409 带回的版本或"查看对方版本"时看到的版本。
5.5.5 关闭保护（web/src/lib/closeGuard.ts）
模块级 live: Set<Flushable>，Flushable = {hasUnsaved, flush()}；registerSaver(s) 返回注销函数。登记者：每个打开的 Autosaver（整页和看板侧面板各一个）和侧边栏宽度同步器。
flushAll(timeoutMs = 8000)：只 flush hasUnsaved 的；Promise.allSettled 与超时赛跑。超时 → {ok:false, message:"保存超时，内容还没有写入"}；完成后再查一次 hasUnsaved（flush 返回不代表成功），剩 N 个 → {ok:false, message:"有 N 个页面的修改没能保存（…）"}；否则 {ok:true}。
installCloseGuard()：window.__pureNoteCloseResult = null；window.__pureNoteBeginClose = () => { result = null; flushAll().then(r => result = r) }。桌面外壳先调 __pureNoteBeginClose()，再轮询 __pureNoteCloseResult 直到非 null（外壳执行脚本拿不到异步返回值，所以不直接返回 Promise）。失败时外壳询问"仍然关闭/返回继续编辑"（第 7 章）。
5.5.6 变更订阅（web/src/lib/events.ts）
CLIENT_ID：12 个随机字节的十六进制，每个标签页一个；CLIENT_HEADER = "X-Pure-Note-Client"。
parseChange(data)：不可信输入，结构不对返回 null。三种：{seq, kind:"page", id, version, tree, origin}、{seq, kind:"tree", id?, origin}、{seq, kind:"reset", origin}。
subscribe(handlers, opts)，opts：debounceMs = 150、clientId、create(url)（默认 new EventSource）、假定时器。连接 /api/v1/events，监听三种事件：
hello：重置失败计数；之前收到过 hello 且中间断过线才触发 onResync（第一次连接不触发，界面刚加载完就是最新）。
resync（服务端说跟不上了）：onResync。
change：origin === 自己 的丢弃。reset → onReset；page → onPage(id, version)，tree 为真时再合并触发 onTree；tree → 有 id 时 onTreeItem(id)，再合并触发 onTree。树变化在 150 ms 窗口里合并成一次。
onerror：记"断过线"。浏览器会自己重连；但 readyState === 2（被彻底关闭，例如订阅数已满返回 503）时自己重连：wait = min(30000, 1000 * 2^failures)。
每个回调都先检查 src === source && !stopped，旧连接的迟到事件不处理。
返回取消函数：停定时器、关连接。
5.6 组件
所有组件都是函数组件。凡是需要提示用户的地方都接收 onError: (m: string) => void（就是 Shell 的 notify）。
5.6.1 Sidebar（components/Sidebar.tsx）
props：onError、onSearch()、onSettings()、onData(parent: string|null)。
结构（<aside class="sidebar">，style.width = sidebar.width，收起时加 .collapsed 即 display:none）：
.side-head：.side-logo（fa:solid:feather-pointed）+ "pure-note" + 收起按钮 .side-collapse（fa:solid:angles-left，仅悬停侧边栏时可见）。
.side-search 按钮（open-search）：放大镜 + "搜索" + <kbd>⌘K</kbd>，点击 onSearch。
.side-scroll（role="tree"）：有收藏时显示"收藏"分组（.row.fav，只是 NavLink，不可拖拽、无菜单），再是"页面"分组标题和新建按钮（new-root，悬停时出现），然后页面树行；没有页面时显示 .empty-hint。
.side-foot：回收站（NavLink 到 /trash，fa:regular:trash-can）、导入与备份（open-data，fa:solid:box-archive，调 onData(null)）、设置（open-settings，fa:solid:gear）、<ThemeSwitch>。
.sidebar-resize：右边缘 6px 的拖动条，pointerdown 后在 window 上监听 pointermove，宽度 = min(480, max(180, startW + dx))，pointerup 移除监听。
当前页：侧边栏不在 <Routes> 里，用 useMatch("/p/:id")?.params.id 取 activeId。
行 Row：由 flatten(nodes, expanded) 得到可见行（§7.1）。每行同时是 dnd-kit 的 draggable 和 droppable（同一个 id），paddingLeft = 4 + depth * 14，role="treeitem"、aria-level、aria-expanded（有子页面时）、aria-selected，data-testid="row-<id>"、data-title。内容：折叠箭头按钮（.caret，无子页面时 .empty 隐藏占位，箭头 SVG 展开时旋转 90°，onPointerDown 阻止冒泡以免触发拖拽）、NavLink（.label，draggable={false}，图标 PageIcon 无图标时显示 DEFAULT_PAGE_ICON，标题空时显示"无标题"并加 .untitled）、.actions（"⋯"按钮带 data-menu-btn=<id>、"＋"新建子页面），悬停或行内有焦点时显示。
拖拽：PointerSensor（activationConstraint: {distance: 6}，点击不会误触发拖拽）+ KeyboardSensor。onDragMove 用 activatorEvent.clientY + delta.y 算指针纵坐标，zoneFromOffset(y - over.rect.top, over.rect.height) 得到 before/inside/after，存在 over 状态里，行上加 drop-before/drop-inside/drop-after 类显示插入线或描边；被拖的行加 .dragging（半透明）。onDragEnd 用 computeMove(nodes, dragged, target, zone)，非 null 才 movePage。onDragCancel 清状态。
键盘移动：焦点在行本身（e.target === e.currentTarget，且非组合态）时：Alt+↑ 上移、Alt+↓ 下移、Alt+Tab 缩进、Alt+Shift+Tab 取消缩进，调 computeStep → movePage；其他按键交给 dnd-kit 的键盘监听。
菜单（右键行或点"⋯"）：menu = {id, x, y}，.ctx 固定定位在指针位置或按钮左下角。点"⋯"时若菜单已为这一行打开则收起（toggle）。菜单项：添加到收藏/取消收藏、新建子页面、导出为 Markdown（menu-export，startDownload(exportUrl(id))）、导入到此页面下…（menu-import，onData(id)）、上移/下移/缩进（变为上一个页面的子页面）/取消缩进（menu-up/down/indent/outdent，按 availableSteps 禁用并降低透明度）、删除（danger）。删除：trashPage 后若删的是当前页就 navigate("/")，toast"已移入回收站（N 个页面）"；不弹确认。关闭：useDismiss([ctxRef, '[data-menu-btn="<id>"]'], close, open) + window 级 Esc。每个菜单项点击都先 setMenu(null)。
新建：add(parent) → createPage(parent) → navigate("/p/<id>?focus=title")，错误 toast。
随当前页定位（NAV-01）：
展开：expandedFor ref 记住已经为哪个页面展开过。activeId 或 nodes 变化时，若 activeId 已在树里且还没展开过，沿 parent_id 往上（最多 1000 层）把没展开的祖先 toggleExpanded(id, true)。依赖只有 [activeId, nodes]，用户之后手动收起、树刷新都不会再展开。
滚动：scrolledFor ref。activeId 或 rows 变化时查 .sidebar [data-testid="row-<CSS.escape(id)>"]，找到就 scrollIntoView({block:"nearest"}) 并记下；找不到（祖先刚展开、行还没渲染）就等下次 rows 变化。每页只滚一次。
5.6.2 PageIcon（components/PageIcon.tsx）
props：icon、fallback?、gap?（后面加一个空格，与"图标 + 空格 + 标题"排版一致）、tight?。parseIcon(icon) ?? parseIcon(fallback)，都没有渲染 null。文字图标 <span class="pi pi-text">；FA 图标 <svg class="pi fa-icon" data-icon="<style>:<name>"><use href/></svg>（data-icon 被 e2e 使用）。
tight（页面头部大图标对齐）：FA 图标宽窄不一，.fa-icon 统一 width: 1.25em 居中，窄图标左边会空出一截，显得比标题缩进。TightSvg 在 useLayoutEffect 里用 use.getBBox() 量图形实际范围，设 marginLeft = -box.x、marginRight = -(svgWidth - box.x - box.width)；量不到（sprite 还没下载完）时每 100 ms 重试，最多 50 次。只改外边距不缩放。按钮自身的 4px 内边距由 .page-icon { margin-left: -4px } 抵掉。
5.6.3 PageView / Loaded / usePage / PagePeek（components/PageView.tsx）
usePage(id)：getPage(id)，结果带上对应的 id：{id, state:"ok", page} | {id, state:"notfound"} | {id, state:"failed", message}；返回前校验 result.id === id，id 变了旧结果自动视为加载中，不需要在 effect 里重置。404 → notfound。
PageView({onError})：useParams().id → usePage。加载中"加载中…"；notfound 显示"页面不存在"和回收站链接（not-found）；failed 显示"加载失败：…"；ok 渲染 <Loaded key={page.id} initial={page} onError/>。key 保证换页时整体重建，自动保存器和编辑器不会串页。
Loaded({initial, onError, peek?})。本地状态：title/icon/cover/props 初值取恢复的草稿，否则取 initial（null 当空串）；hasBoard（正文 JSON 字符串里包含 "timelineBoard"）；status；serverVersion；iconOpen；crumbs；showRestored；propsOpen；editor。从 store 读：patchNode、refresh、remote[id]、clearRemote、inTree（已加载时看 nodes 里有没有这个 id）、parentHasBoard（父节点的 has_board）。
自动保存器：useState(() => new Autosaver(initial.version, {...}))，生命周期内只建一次。save → api.updatePage(id, {base_version, title, icon, cover, content, plain_text, props})（没改的字段为 undefined，不序列化）。onStatus 更新 status，conflict 时把 detail 存入 serverVersion。onSaved(p) → patchNode(id, {title, icon, has_board})；在看板侧面板（peek）里时额外 refresh()，让旁边的看板立即更新（本窗口自己的保存不会收到 SSE）。persistDraft → saveDraft。
面包屑：api.breadcrumbs(id)，依赖 [id, title, icon]，改标题或图标后重拉。还没拿到时用 [{id, title, icon}] 占位。Breadcrumbs 用 foldCrumbs（§7.4）：超过 4 级时显示根、"…"、上一级、当前页；最后一项是 <span class="here"> 不可点，其余是 Link。"…"是 CrumbsMore：点击记下按钮位置 {left, top: bottom + 4}，CrumbsMenu 用 position: fixed 渲染（面包屑容器 overflow: hidden 会裁掉 absolute 菜单）；useDismiss + useEscape 关闭，窗口 resize 也关闭。
挂载时：非 peek 且有 ?focus=title 则聚焦标题并去掉参数；按 §5.2 恢复草稿。
打开时补随机图标：挂载时若 icon 为空且不是重开冲突，newPageIcon() 后用 setIcon(cur => cur || v) 的函数式更新（期间用户已选了图标就不覆盖），同时 patchNode、saver.edit({icon})、saver.flush() 立即保存。依赖为空数组，只在打开时补一次；之后在面板里"移除图标"不会马上又补上。
别处更新：staleRemote = remote 是数字 && remote > saver.baseVersion && status !== "conflict" → updated-banner："页面已更新……这里没有自动刷新。"+"刷新"（updated-refresh）。deletedElsewhere = remote === "gone" || !inTree 且非冲突 → deleted-banner + "打开回收站"。
刷新 reloadFromServer：getPage；本页有未保存内容 → saver.restoreConflict(takePending() ?? {}, baseVersion, fresh.version) 转入冲突面板，不直接覆盖；否则 discardPending(fresh)，重置各字段与编辑器内容，patchNode，clearRemote。
顶部：整页是 .topbar（面包屑 + 保存状态）；peek 是 .drawer-head.peek-head（"↗ 打开为整页"peek-open + 保存状态 + ✕ peek-close）。保存状态 <span class="status" data-testid="save-status" role="status" aria-live="polite">，文案 STATUS_TEXT：已保存 / 未保存 / 保存中… / 网络不通，内容已暂存在本机，恢复后自动保存 / 页面已在别处修改 / 保存失败；后三种加 .bad（红色）。
主体 .scroll > .page（有看板时 .page.wide）：冲突面板 → 各横幅 → PageCover → .page-head（图标按钮 page-icon 内含 <PageIcon tight>，或"＋ 添加图标"；上级有看板且属性未展开时"＋ 添加日期"props-add；IconPicker）→ 标题 <input class="title-input" data-testid="title-input" placeholder="无标题"> → RowProps（条件见下）→ .editor（data-testid="editor"）里的 RichEditor。
标题：onChange 同时 setTitle、patchNode（侧边栏即时更新）、saver.edit({title})。回车（非组合态，keyCode !== 229）→ editor.commands.focus("start")。
图标面板：onPick(v, keepOpen) → setIcon、patchNode、saver.edit({icon: v})，keepOpen（随机）时面板不关；onRemove → 置空、关面板、patchNode(id, {icon: null})、saver.edit({icon: ""})。
RowProps 显示规则：showProps = parentHasBoard && (propsOpen || props !== "")。上级没有看板就不显示（属性仍保留在数据里）；上级有看板但还没设置过属性时只显示"＋ 添加日期"，点开后显示。changeProps(next) → serializeProps 后 setProps、saver.edit({props})、立即 flush()。
封面：changeCover(c) → setCover、edit({cover})、立即 flush()。
编辑器：initialContent = loadContent(草稿 content ?? initial.content)（editor/repair.ts，先修结构，见 第 6 章）；onChange(json, plain) → setHasBoard(json.includes('"timelineBoard"')) + saver.edit({content, plain_text})；onReady = setEditor；onOpenPage = id => navigate("/p/<id>")；onNotify = onError；pageId = initial.id。
宽版式：.page { max-width: 820px; padding: 24px 48px 120px }；.page.wide { max-width: none }，其直接子元素（除 .editor）和 .ProseMirror 里非看板的块 max-width: 724px 居中（820 − 2×48），看板块 .node-timelineBoard 设 margin-left: max(0px, calc((100% - 724px) / 2))，左边和标题、正文对齐，右边延伸到页面边缘。插入或删除看板后由 onChange 立即切换，不等保存。
PagePeek({id, onClose, onError})：看板里点条目时从右侧弹出，createPortal 到 document.body（放在编辑区里会被当作正文的一部分）。.drawer-mask（peek-mask，onMouseDown 关闭）+ <aside class="drawer peek" role="dialog" data-testid="peek">，宽 min(760px, 100vw)。加载成功时内容就是 <Loaded peek={{onClose, onOpenFull}}>（编辑、自动保存、冲突处理与整页相同）；其他状态只显示带 ✕ 的头部和提示。"打开为整页" = 关闭后 navigate。Esc：window 级监听，组合态、defaultPrevented（里面的菜单、下拉、编辑器已处理过）或 document.querySelector(PEEK_INNER_POPUPS) 有命中时不关；PEEK_INNER_POPUPS = ".peek .calendar, .peek .icon-pop, .peek .handle-menu, .peek .tb-panel, .slash-menu, .dialog-back, .select-pop"。
5.6.4 RichEditor 的对外接口（实现见 06-editor.md）
// editor/RichEditor.tsx
interface RichEditorProps {
  initialContent: JSONContent | string;      // PageView 传 loadContent(...) 的结果（修过的 JSON 或 ""）
  onChange(json: string, plainText: string): void;   // 每次文档变化；json 是 JSON.stringify(editor.getJSON())
  onNotify(message: string): void;           // 上传失败等提示
  onReady?(editor: Editor): void;            // 交出 TipTap 实例：标题回车聚焦、冲突处理取内容、setContent
  onOpenPage(id: string): void;              // 页面链接站内跳转
  pageId: string;                            // 看板块列出它的子页面；"" 表示页面还没创建（新建面板）
}
export function plainTextOf(editor): string  // editor.getText({ blockSeparator: "\n" })，存为 plain_text 供搜索
export function stripTransient(doc): JSONContent  // 去掉上传中/无 src 的 imageBlock 占位
// editor/repair.ts
export function loadContent(content: string): JSONContent | ""
// editor/imageUpload.ts
export const IMAGE_TYPES; export function uploadImageFile(file): Promise<{src, alt}>; export function resolveSrc(src): string

RichEditor 不持有页面状态，也不自己保存；PageView 负责把 onChange 接进 Autosaver。初始内容只在挂载时生效，之后替换内容要通过 editor.commands.setContent(..., {emitUpdate: false})（不触发 onChange，避免把服务端版本又存一遍）。看板块的 React 视图 editor/TimelineBoard.tsx 渲染 <Timeline pageId boardKey onError onRemove={deleteNode}/>，boardKey 取节点的 attrs.key，缺省 "main"；pageId 为空时只显示"时间线看板：页面创建后显示它的子页面"占位。
5.6.5 时间线看板组件
Timeline({pageId, boardKey, onError, onRemove?})（components/Timeline.tsx）
常量 LEFT_WIDTH = 300、LEFT_COLLAPSED = 40（左侧列表收起后只留展开按钮）。
界面状态 Prefs {scale, collapsed: string[], listHidden} 存 pn.timeline.<pageId>.<boardKey>，loadPrefs 校验（刻度不认识回默认 month）；update(p) 同时 setPrefs 和写 localStorage。一页多个看板靠 boardKey 各记各的。
数据：api.timelineRows(pageId)，依赖 [pageId, treeSeq, onError]，每次页面树刷新（别处新建、删除、移动、改属性，或本窗口离开页面、侧面板保存后的 refresh）都重拉；props 经 parseProps 解析。
宽度：useLayoutEffect + ResizeObserver 量 .tl-grid 的 clientWidth（窄窗口里左列被压窄，必须量实际宽度），依赖 leftWidth。
可见范围：anchor: number|null，null 表示"今天居中"。start = anchor ?? startCentered(today, width, scale)，view = buildView(start, width, scale, today)。按钮："今天"（tl-today，setAnchor(null)）、‹（tl-prev，shiftStart(view, -1)）、›（tl-next，shiftStart(view, 1)）。刻度分段按钮 tl-scale-<id>，换刻度时保持当前中间那天：middle = anchor===null ? today : view.start + floor((end-start)/2)，再 startCentered(middle, width, 新刻度)（anchor 为 null 时保持 null）。
工具栏右侧"＋ 新建条目"（tl-add，用第一个状态 todo）和"移除看板"✕（tl-remove，调 onRemove 删除节点，子页面不受影响）。
布局：.tl-body 设 CSS 变量 --tl-left。.tl-grid 绝对定位在右侧，画每列（周末加 .weekend 底色）和今天竖线 .tl-today（tl-today-line，left = view.todayX）。表头 .tl-head：左侧是列表收起/展开按钮（tl-list-toggle，«/»），右侧上排 .tl-month（月份或年份标题），下排 .tl-day（日期 + 星期，今天的日期红底白字，周末星期标红）。
分组：groupRows(rows, STATUS_OPTIONS)，每组 tl-group-<key>（todo/doing/done/cancel/__none）。组头：▸/▾ 收起切换（存 collapsed）；列表未收起时显示状态色标签 chip c-<color>（无状态 c-none）、条目数 tl-count、组内新建 ＋（tl-add-<key>，无状态组传 null）。
条目行 tl-row（data-id）：左侧标题链接 Link to=/p/<id>（带图标，无标题显示"无标题"，title 提示为 标题：rangeText）；右侧按 place(props, view)：bar → .tl-bar c-<color>（tl-bar，left、width = max(width, 6)，被截断的一端去掉圆角 .clip-start/.clip-end），before/after → 左/右箭头按钮（tl-jump-before/tl-jump-after，jumpTo(day) 让该天居中），none → 橙色"!"提示（tl-nodate）。
点击条目：标题和横条的 onClick 走 openPeek：按住 Meta/Ctrl/Shift/Alt 或非左键时不拦截（照常按链接打开，新标签/新窗口），否则 preventDefault 并 setPeek(id) 打开 PagePeek。
新建：adding: string|null|undefined（undefined = 面板没开，null = 无状态）。NewRowPanel 的 onCreated(id)：关面板，justAdded = id（该行左侧播放 1.6 s 黄色闪烁 .just-added），新条目所在组若收起则从 collapsed 里移除，refresh()。
空：rows === null 显示"加载中…"；rows.length === 0 显示"还没有条目……"。
NewRowPanel({parentId, status, onClose, onCreated, onError})
createPortal 到 body：.drawer-mask（new-row-mask，mousedown 关闭）+ <aside class="drawer new-row" data-testid="new-row">，宽 min(560px, 100vw)。
状态：title、icon（挂载时 newPageIcon() 预选，setIcon(cur => cur || v)）、props 初值 {status: status ?? undefined, start: 今天, end: 今天}、busy、editor。挂载时聚焦标题。
图标按钮（new-row-icon，data-icon）+ IconPicker（只改本地状态，不保存）；标题 new-row-title，回车（无 Meta、非组合态）聚焦正文；<RowProps stacked>；正文 .editor.new-row-editor（new-row-editor）里放 RichEditor（initialContent 一个空段落、onChange 空函数、pageId=""，onOpenPage 先关面板再跳转），点框内空白处 focus("end")。
Cmd+Enter：aside 上的 onKeyDown，Enter && metaKey && !isComposing 就创建，焦点在哪都生效。
create()：busy 时忽略；正文非空才带 content: JSON.stringify(stripTransient(editor.getJSON())) 和 plain_text；api.createPage({parent_id, title: title.trim(), icon: icon || undefined, props: serializeProps(props), ...body})，成功 onCreated(id)，失败 toast 并恢复按钮。
底部"取消"（new-row-cancel）和"创建 ⌘↵"（new-row-create，busy 时"创建中…"并禁用）；头部 ✕（new-row-close）。
Esc：window 级；组合态、defaultPrevented、或 .new-row .calendar, .new-row .icon-pop, .select-pop, .slash-menu, .tb-panel 存在时不关面板。所有关闭方式都不保存。
RowProps({value, onChange, stacked?})（data-testid="row-props"）：三项"状态"（Select，testId="prop-status"，选项为"无状态"+ 四个状态，都渲染成颜色标签；value.status 不在四个之中时显示"无状态"）、"开始"（DatePicker testId="prop-start"）、"结束"（prop-end）。日期改动经 setDate(value, field, v) 保持结束不早于开始。stacked 时竖排（新建面板）。
DatePicker({value, onChange, testId, label})：按钮 .date-btn（data-testid=testId，data-value），显示 2026-12-15 周二 或"未设置"（.empty）。点击切换月历 Calendar（<testId>-calendar）：.calendar 绝对定位在按钮下方，宽 340px（max-width: calc(100vw - 24px)），7 列每格高 40px；头部 ‹（cal-prev）、标题"YYYY 年 M 月"（cal-title）、›（cal-next）；42 个日期按钮（data-day="YYYY-MM-DD"，非本月 .other，今天 .today 红字，选中 .on 蓝底）；底部"今天"（cal-today）、"清除"（cal-clear，未设置时禁用，选中后 onChange("")）。初始显示所选日期所在月，没有则今天所在月。选中即关闭。useEscape + useDismiss([root]) 关闭。
Select({value, options, onChange, label, testId?, className?, compact?})（自绘下拉，替代 <select>）：
按钮 .select-btn（aria-haspopup="listbox"、aria-expanded、data-testid=testId、data-value），显示当前项的 render ?? label 和箭头（打开时翻转、边框高亮）。compact 为无边框紧凑样式（代码块语言选择）。
列表 createPortal 到 body，.select-pop（data-popup-child、data-testid="<testId>-list"、position: fixed、z-index 90）。位置：below = innerHeight - btn.bottom - 8，above = btn.top - 8，up = below < 200 && above > below；left = min(btn.left, innerWidth - max(btn.width, 160) - 8)；top = up ? btn.top - 4 : btn.bottom + 4（向上时 .up 用 translateY(-100%)）；minWidth = btn.width；maxHeight = min(320, up ? above : below)。window 的 resize 和捕获阶段 scroll 时重算。
选项 role="option"、data-index、data-value，当前项打勾，悬停设为 active，点击选中（值没变不调 onChange）。列表 onMouseDown preventDefault，焦点留在按钮上。
键盘（焦点在按钮，组合态不处理）：↑/↓ 未打开时打开、打开时移动；Home/End 打开时到首尾；Enter/空格 打开或选中；Esc 打开时 preventDefault + stopPropagation 只收起列表（外层面板看到 defaultPrevented 不会跟着关）；Tab 收起。active 项 scrollIntoView({block:"nearest"})。
useDismiss([btnRef, listRef], close, open)。
5.6.6 SearchPalette({onClose})
结构：.dialog-back.search-back（点遮罩 mousedown 关闭）> .search-palette（role="dialog"，search-palette，宽 min(640px, 94vw)，距顶 12vh）> 输入框（search-input，role="combobox"，挂载即聚焦）+ 结果列表（search-results，role="listbox"，data-state=搜索状态，data-query）+ 底部提示（↑↓ 选择 / 回车 打开 / Esc 关闭）。
请求调度 Searcher（lib/searcher.ts）：delayMs = 120 防抖；每次输入先取消旧定时器并 abort 在途请求，序号 seq 防止迟到响应覆盖新结果；空输入立即回到 idle；loading 时带上一次结果 previous，界面继续显示旧结果不闪空白。状态 idle | loading{query, previous} | done{query, hits} | error{query, message}。卸载时 dispose。
选中：safeSelected = clampSelection(selected, hits.length)（有结果默认第一项）；↑/↓ 用 moveSelection（到头循环）；Enter 打开选中项（关面板、跳 /p/<page_id>）。组合态（isComposing 或 keyCode === 229）的按键一律不处理。鼠标移动到某项即选中。选中项变化时滚动到可见。
每项 search-item：标题行 search-title-text（图标 + 高亮标题，title_pieces 为空时用 title || "无标题"）+ 相对时间（刚刚 / N 分钟前 / N 小时前 / N 天前 / 30 天以上显示日期）；摘要 snippet（两行截断）；路径 path.join(" / ")。高亮只用 React 文本节点和 <mark>，不使用 HTML。
提示：错误"搜索失败：…"；done 且无结果"没有找到「…」"（search-empty）；空输入"输入关键词搜索所有页面的标题和正文。"。
useEscape(onClose)。Cmd+K 再按一次也会关闭（Shell 的开关）。
5.6.7 IconPicker({current, onPick(icon, keepOpen?), onRemove, onClose, anchor?})
.icon-pop（icon-picker，绝对定位，宽 380px，z-index 10）。页面头部里放在 .page-head 下方（top: 100%; left: 0），新建面板里在图标按钮下方。
打开时 loadIndex()；失败显示错误和"重试"（attempt + 1 重新触发加载）。
第一行：搜索框（icon-search，autoFocus，"搜索图标（英文，如 book、star）"）、"随机"（icon-random，randomIcon(results, current) 后 onPick(v, true)，面板保持打开，可连点；无结果时禁用）、有当前图标时"移除图标"（icon-remove）。
第二行：样式分段按钮（全部/实心/线框/品牌）和分类 Select（testId="icon-category"，"所有分类" + 索引里的 68 个分类）。
网格 .icon-grid（icon-grid，36px 格子、高 252px 可滚动）：searchIcons 的结果每次只渲染 PAGE = 240 个，滚到距底 80px 内再加 240。改任何筛选条件都 refilter：重置为 240 并滚回顶部。每个按钮 data-icon="fa:<style>:<name>"，当前图标 .on，点击 onPick(value)（调用方关闭面板）。
底部：N 个图标（icon-count）和"Font Awesome Free <版本> · CC BY 4.0"。
关闭：useEscape(onClose)；useDismiss([rootRef, anchor], onClose)，点打开它的按钮由按钮自己切换，所以再点图标本身会收起。
5.6.8 其余组件
PageCover({cover, onChange, onError})：cover 为空不渲染（不提供"添加封面"入口）。有封面时 .page-cover（高 200px，窄屏 140px，负外边距贴满正文区）显示 <img src={resolveSrc(cover)}>，加载失败显示"封面图片缺失或无法加载"；换了 cover 时重置失败状态（渲染期间比较 shownFor !== cover 再 setState，不用 effect）。悬停显示"更换封面"（cover-change，触发隐藏的 <input type=file accept=IMAGE_TYPES>（cover-input），uploadImageFile 后 onChange(src)，上传中显示"上传中…"并禁用）和"移除封面"（cover-remove，onChange("")）。触屏（hover: none）时按钮常显。有封面时 .page-head.has-cover .page-icon 上移 40px 压在封面下沿。
TrashView({onError})：挂载时 refreshTrash()。列表 trash-<id>：图标 + 标题、"删除于 <本地时间>"、page_count > 1 时"含 N 个页面"，按钮"恢复"（restorePage）和"永久删除"。有内容时顶部"清空回收站"。空时"回收站是空的。"（trash-empty）。说明"删除的页面保留 30 天，到期后自动永久删除。"。永久删除和清空都弹确认 .dialog（role="alertdialog"），"取消"默认聚焦，"永久删除"confirm-purge；清空的文案用各项 page_count 之和。
ThemeSwitch({onError})：useSyncExternalStore(subscribeTheme, getTheme)；三个 role="radio" 按钮（theme-system/light/dark，容器 theme-switch），点当前项忽略；chooseTheme(t) 先生效再保存，保存失败 toast"主题已切换，但没能保存到本机设置：…"。
SettingsDialog({onClose, onData})：.dialog-back > .dialog.data-dialog（settings-dialog），四节：本机浏览器访问（AccessPanel）、自动备份（AutoBackupPanel）、清理未使用的附件（AttachmentCleanupPanel）、导入与备份（说明 + "打开导入与备份…"settings-open-data）。"完成"（settings-close）挂载时聚焦。useEscape(onClose)，点遮罩关闭。主题不在这里（在侧边栏底部）。
AccessPanel（文件名 AccessDialog.tsx，access-panel）：挂载时 getAccess()；accessMode(info)：!available → unavailable（"当前不是桌面应用……独立服务进程请用 --port 指定端口"，access-unavailable）；writable → editable，否则 readonly（"只能在桌面应用的窗口里修改"）。statusText（access-status）：已开启时"已开启，本机浏览器打开 <url> 即可访问"，有错误时"上次启动失败：…"，否则"未开启……"。有 url 时只读输入框（access-url，聚焦全选）+"复制"（access-copy，navigator.clipboard.writeText，成功显示"已复制"1.5 s，失败提示手动复制）。可编辑时端口输入框（access-port，开启状态下禁用）和"开启/关闭"（access-toggle）：开启前 parsePort（只接受 1024–65535 的纯数字，拒绝 3e3、0x10、小数、负数、空白），失败显示错误（access-error）；请求失败后重新 getAccess() 以服务端状态为准。始终显示无认证警告（access-warning）。DEFAULT_PORT = 3210。
AutoBackupPanel（autobackup-panel）：getAutoBackup() 后 apply(status) 回填表单。摘要 summarize(status)（autobackup-summary）：关闭时"已关闭。现有 N 份自动备份。"；否则"describeInterval，保留最近 K 份；最近一次失败：…/上次备份 今天 HH:MM/本次运行期间还没有备份；现有 N 份。"（失败原因优先于成功时间）。describeInterval：24 →"每天一次"，24 的倍数 →"每 N 天一次"，1 →"每小时一次"，其他"每 N 小时一次"。表单：开关（autobackup-enabled）、间隔（autobackup-interval，1–720）、保留份数（autobackup-keep，1–100），校验用 parseIntInRange（只接受十进制整数）。writable 为假时全部禁用并说明原因，不显示按钮。"立即备份一次"（autobackup-now，不受开关限制，失败后重新拉状态）和"保存"（autobackup-save，表单与服务端一致时禁用）；保存成功显示"已保存，最多 5 分钟内按新设置生效。"（autobackup-saved），错误 autobackup-error。
AttachmentCleanupPanel（cleanup-panel）：阶段 idle → checking → preview → confirm → cleaning → done。"检查可清理的附件"（cleanup-check）→ getUnusedAttachments()，describeUnused 显示在 cleanup-summary（总数、在用数、可清理数与大小、多余文件数与大小、24 小时保护期内的数量；没东西可清时说明）。hasWork = unused > 0 || orphan_files > 0。有可清理项且 writable 时显示"清理…"（cleanup-start）进入确认：confirmText "将永久删除 N 个文件，共 X，删除后无法恢复。"（cleanup-confirm-text）+"取消"（cleanup-cancel，回到预览）+"永久删除"（cleanup-confirm）→ cleanAttachments()（服务端重新计算）→ describeCleanup（cleanup-done，删不掉的文件单独说明检查权限）。不可写时显示 cleanup-readonly。错误 cleanup-error。大小用 formatSize（1024 进制，一位小数，去掉 .0）。
DataDialog({onClose, importParent})（data-dialog）：
挂载时 health() 取 can_restore（失败当 false）；"关闭"（data-close）挂载时聚焦。
导入：说明里区分"导入到所选页面下"/"顶层"。<label class="btn file-btn"> 包着透明的 <input type=file>（import-input，accept .md,.markdown,.zip,...）。isImportable(name)（扩展名不区分大小写）不通过提示"只能导入 .md、.markdown 或 .zip 文件"。importFile(file, name, importParent) 后 refresh()；结果 import-result：importSummary（"已导入 N 个页面、M 张图片"）、提示列表（import-notes，最多 5 条，其余"另有 N 条提示"）、"打开导入的页面"（import-open，跳 root_ids[0] 并关闭）。错误 import-error。
整库备份："下载整库备份"（backup-download，startDownload(BACKUP_URL)），之后显示 backup-started 说明。
从备份恢复：can_restore === false 显示 restore-unavailable。否则选择文件（restore-input，can_restore 未知时禁用）→ isBackupFile（.zip）→ 确认区 restore-confirm（文件名、formatSize，"取消"restore-cancel，"替换当前内容"restore-go）→ restore-working"正在恢复，请不要关闭窗口…" → 成功后先 prepareReset()，显示 restore-done（页数、附件数、backups/<previous_backup>）和"重新加载"（restore-reload），2500 ms 后自动 location.reload()。错误 restore-error。
关闭：导入或恢复进行中（busy）时 Esc、遮罩、关闭按钮都无效；恢复完成后关闭等于 location.reload()（窗口里的页面、版本号都属于旧库）。
5.7 纯逻辑模块与算法
这些模块不依赖 DOM（icons.ts 的 iconElement、transfer.ts 的 startDownload/prepareReset 除外），都有同名单测。
5.7.1 页面树（lib/tree.ts）
childrenIndex(nodes)：Map<parent_id|null, PageNode[]>，保持服务端顺序。
flatten(nodes, expanded)：从根深度优先，只展开 expanded 里的节点，输出 {node, depth, hasChildren}；带 seen 集合，数据成环时不死循环。
isSelfOrAncestor(nodes, ancestor, id)：沿 parent_id 上溯（最多 1000 步）。
zoneFromOffset(offsetY, height)：r = offsetY/height（高度为 0 时按 0.5）；r < 0.25 before，r > 0.75 after，其余 inside。
computeMove(nodes, dragged, target, zone) → Move {parentId, place: {first?|after?|before?}} | null：拖到自己、目标不存在、目标在被拖页面的子树里 → null；inside → {parentId: target.id, place: {}}（放到最后）；before/after → 目标的同级 {before|after: target.id}；同父且落点后顺序不变 → null（不发请求）。
computeStep(nodes, id, kind)：up → 放到前一个同级之前；down → 放到后一个同级之后；indent → 成为前一个同级的最后一个子页面；outdent → 放到父页面之后（根级返回 null）。availableSteps 给菜单禁用用。
5.7.2 时间线（lib/timeline.ts）
日期表示：天序号 = 1970-01-01 起的日历日数（Date.UTC(y, m, d) / 86_400_000），全部用 UTC 运算，不受时区影响。parseDay("YYYY-MM-DD")：格式不符、年份 < 1900、不是真实日期（往返校验）都返回 null。formatDay(day) 反之。today(now) 取本机时区的年月日再转天序号。addMonths(day, n) 落到目标月 1 号。weekdayName(day) → "周一"…"周日"。
属性：RowProps {status?, start?, end?}。parseProps(raw) 只保留合法字段（非空字符串状态、合法日期），坏 JSON 返回 {}；serializeProps(p) 去掉空值，全空返回 ""（服务端据此清除）。setDate(p, field, value)：改开始后若结束早于开始，结束移到同一天；改结束后若早于开始，开始移到同一天。
状态：STATUS_OPTIONS（顺序即分组顺序，与服务端 database::STATUS_IDS 一致）：
id
名称
颜色
todo
待开始
orange
doing
进行中
blue
done
已完成
green
cancel
取消
yellow
NO_STATUS = "__none"；BOARD_NODE = "timelineBoard"。颜色类型 Color 共 9 种（gray brown orange yellow green blue purple pink red），CSS 里都有对应变量。
刻度 SCALES（dayWidth 是每天的像素宽，col 是一列代表的时长）：
id
标签
dayWidth
col
一列宽
列标签
上方标题
day
日
120
day
120
日期 + 星期
YYYY-MM
week
周
72
day
72
日期 + 星期
YYYY-MM
biweek
双周
48
day
48
日期 + 星期
YYYY-MM
month（默认）
月
36
day
36
日期 + 星期
YYYY-MM
quarter
季
10
week
70
M/D（周一）
YYYY-MM
year
年
3
month
3 × 当月天数
M月
YYYY
scaleOf(id) 不认识的 id 回到 month。alignStart(day, scale)：week 对齐到周一 day - ((wd + 6) % 7)，month 对齐到 1 号，day 不变。
buildView(start, width, scaleId, now)：
s = alignStart(start); x = 0; day = s
minWidth = max(width, dayWidth * 7)          // 宽度还没量出来（0）时至少铺 7 天
while x < minWidth:
  len = 1 | 7 | 当月天数                       // 按 col
  push Column{day, left: x, width: len*dayWidth, label, weekday(仅按天), weekend(仅按天且周六日), isToday: now ∈ [day, day+len)}
  x += len*dayWidth; day += len
end = day                                      // 不含
headers = 相邻列按标题（年或年-月）合并：{label, left, width}
todayX = now ∈ [s, end) ? (now - s + 0.5) * dayWidth : null   // 今天那一天的中线
return {scale, start: s, end, width: x, columns, headers, todayX}

最后一列可以超出容器，由 overflow: hidden 裁掉。
shiftStart(view, dir)：往后 = view.end；往前：按月的刻度 = addMonths(view.start, -columns.length)，其余 = view.start - (view.end - view.start)。
startCentered(day, width, scaleId)：visible = max(7, floor(width / dayWidth))，返回 alignStart(day - floor(visible / 2))。
place(props, view)：
s = start ?? end;  e = end ?? start            // 只有一个日期时按一天
无日期 → {kind: "none"}
lo = min(s, e);  hi = max(s, e) + 1            // 含结束那天
hi <= view.start → {kind: "before", day: lo}
lo >= view.end   → {kind: "after",  day: lo}
from = max(lo, view.start); to = min(hi, view.end)
→ {kind: "bar", left: (from - view.start) * dayWidth, width: (to - from) * dayWidth,
   clipStart: lo < view.start, clipEnd: hi > view.end}

groupRows(rows, options)：先按 options 顺序建组（空组也保留），最后一组 NO_STATUS；状态缺失或不在选项里的条目进"无状态"；组内保持传入顺序（即页面树顺序）。
rangeText(p)：两个日期相同显示一个，不同 start → end，只有一个显示那一个，都没有"没有设置日期"。
月历 monthGrid(day)：该月 1 号所在周的周一开始，固定 42 格（6 × 7），每格 {day, date, inMonth}；WEEK_HEADER = 一 … 日。
5.7.3 冲突对比（lib/docDiff.ts）
docLines(content)：把编辑器 JSON 转成文字行，只处理文字、不渲染 HTML。标题 #  前缀（按级数，1–6）；段落、detailsSummary 一行；代码块逐行加 ｜；图片 ［图片：alt］；分割线 ———；列表项加 •  / N.  / ☑  / ☐ ，子内容缩进两格；引用加 > ；pageLink 写作 「label」；hardBreak 变空格；label/alt 截到 200 字。不是合法 JSON 返回 []。
diffLines(theirs, mine)：先去掉首尾相同的行，中间部分做 LCS（Uint32Array 表）；中间部分 a.length * b.length > 4_000_000 时退化为"全部对方行 + 全部我的行"。输出 {kind: "same"|"theirs"|"mine", text}。
foldDiff(lines, context = 1)：连续相同行在改动前后各保留 1 行，其余折叠成 fold 块（开头和结尾的相同段不保留上下文）；折叠段只有 1 行时不折叠。界面上 fold 块是"展开 N 行没有变化的内容"按钮。
5.7.4 其他
lib/crumbs.ts：MAX_VISIBLE_CRUMBS = 4；foldCrumbs(crumbs) 不超过 4 级原样返回，否则 [第一级, {kind:"more", hidden: 中间}, 倒数第二级, 最后一级]。
lib/transfer.ts：isImportable、isBackupFile、formatSize、importSummary、limitNotes(notes, 5)、startDownload；重置标记 isResetting() / prepareReset()（置标记并删除所有 pure-note:draft: 开头的键）/ resetForTest()。重置后：request 拒绝写请求、saveDraft 不写、pushSidebar 不写、beforeunload 不拦截。
lib/access.ts、lib/backupSettings.ts、lib/cleanup.ts：设置页的输入校验与文案，已在 §6.8 说明。
lib/searcher.ts：§6.6。
5.8 弹出层统一规则
5.8.1 useDismiss(inside, onClose, enabled = true)（lib/useDismiss.ts）
inside 是一组目标：ref、元素，或 CSS 选择器字符串（点击时再 querySelector）。通常传浮层本身和打开它的按钮：点按钮由按钮自己切换开关，不能先被这里关掉再被按钮重新打开。
在 document 上捕获阶段监听 pointerdown：有的组件会阻止 mousedown 冒泡（例如编辑器的浮动工具栏），冒泡阶段会漏掉。右键、中键也算点在外面。
目标元素在任何 [data-popup-child] 内部时视为内部：渲染到 body 下、从浮层里打开的子浮层（目前只有 Select 的列表）不会把外层关掉。
inside/onClose 存在 ref 里，每次渲染更新；监听只随 enabled 增删。
使用者：侧边栏菜单、面包屑"…"菜单、IconPicker、DatePicker 的月历、Select，以及编辑器里的块菜单、工具栏面板等（第 6 章）。
5.8.2 useEscape(onClose)（lib/useEscape.ts）
在 window 上监听 keydown（不能只绑在浮层元素上：按钮禁用或点空白后焦点回到 body，元素收不到按键）。key !== "Escape"、isComposing、keyCode === 229（输入法取消候选）时忽略；否则 preventDefault 并关闭。使用者：搜索、设置、导入与备份、面包屑菜单、图标面板、月历。侧边栏菜单自己写了同样的 window 级 Esc 监听。
5.8.3 Esc 逐层关闭
规则：Esc 只关最里面一层。实现靠两点：
内层处理 Esc 后 preventDefault（useEscape、Select 还会 stopPropagation）。
外层面板（PagePeek、NewRowPanel）的 Esc 处理先检查 e.defaultPrevented，再用选择器检查是否还有内层浮层存在（.calendar、.icon-pop、.select-pop、.slash-menu、.tb-panel、.handle-menu、.dialog-back，见 §6.3、§6.5），有就不关。
点击同理：外层面板的遮罩只在点到遮罩本身时关闭；点在面板里、内层浮层外时，只有内层的 useDismiss 生效。
5.8.4 z-index 层级（汇总自 styles.css 与 App.tsx）
z-index
元素
说明
0 / 1 / 2
.tl-head .tl-right 0；.tl-today、.tl-bar、.tl-jump/.tl-nodate 1；.tl-left 2
看板内部层次，左列盖住时间轴
2
.sidebar-resize
拖动条
5
侧边栏收起时的悬浮 .topbar（行内样式）

10
.icon-pop
图标面板
20
窄屏 .sidebar（position: fixed 抽屉）

30
.ctx
侧边栏菜单
40
.crumbs-menu、.handle-menu
面包屑菜单、块菜单
50 / 51
.drawer-mask / .drawer
看板右侧面板（条目、新建）
60
.slash-menu、.calendar
斜杠菜单、月历（在面板之上）
70
.dialog-back
搜索、设置、导入与备份、永久删除确认（面板开着时也能 Cmd+K）
80
.toast

90
.select-pop
下拉列表最上层，任何容器里都不被遮住
5.9 样式体系
单文件 web/src/styles.css，全局类名，不用 CSS Modules、不用预处理器。颜色一律引用 CSS 变量，深色主题只改变量。
5.9.1 CSS 变量
基础色：
变量
浅色（:root）
深色（:root[data-theme="dark"]）
--bg
#fff
#191919
--bg-side
#f7f6f3
#202020
--bg-hover
rgba(55,53,47,0.08)
rgba(255,255,255,0.08)
--bg-active
rgba(55,53,47,0.14)
rgba(255,255,255,0.14)
--text
#37352f
#e6e6e6
--text-dim
#787774
#9b9b9b
--border
rgba(55,53,47,0.16)
rgba(255,255,255,0.16)
--accent
#2383e2
同浅色
--danger
#eb5757
同浅色
--warn-bg
#fbf3db
#3a3320
--font
Inter, -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", "Segoe UI", sans-serif
同浅色
color-scheme
light
dark
看板色（状态标签、横条背景，类 .c-<color>；.c-none 透明）：
变量
浅色
深色
--c-gray
rgba(120,119,116,0.18)
rgba(155,155,155,0.28)
--c-brown
rgba(159,107,83,0.2)
rgba(186,133,111,0.3)
--c-orange
rgba(217,115,13,0.2)
rgba(255,163,68,0.28)
--c-yellow
rgba(223,171,1,0.24)
rgba(255,220,73,0.26)
--c-green
rgba(15,123,108,0.18)
rgba(77,171,154,0.3)
--c-blue
rgba(11,110,153,0.18)
rgba(82,156,202,0.3)
--c-purple
rgba(105,64,165,0.18)
rgba(154,109,215,0.3)
--c-pink
rgba(173,26,114,0.16)
rgba(226,85,161,0.28)
--c-red
rgba(224,62,62,0.18)
rgba(255,115,105,0.3)
--tl-today
#d44c47
同浅色
--tl-weekend
rgba(55,53,47,0.04)
rgba(255,255,255,0.03)
--tl-line
rgba(55,53,47,0.08)
rgba(255,255,255,0.08)
代码高亮的 .hljs-* 颜色浅色/深色各一组，写死在样式里（第 6 章）。字体只是声明 Inter，仓库里没有 Inter 字体文件，也没有 @font-face，实际回退到系统字体。
5.9.2 主题切换（lib/theme.ts + public/theme-init.js）
用户选择 Theme = "system" | "light" | "dark"（THEME_LABEL：跟随系统/浅色/深色），实际外观 Appearance = "light" | "dark"，写在 <html data-theme>。所有颜色挂在这个属性上，不直接用 prefers-color-scheme 媒体查询写样式。
首屏（theme-init.js，同步执行，index.html 的 <head> 里）：优先级 <html data-pref>（服务端注入）> localStorage["pure-note:theme"] > system；system 时用 matchMedia("(prefers-color-scheme: dark)")；异常时当 system/浅色。逻辑与 theme.ts 一致，有测试逐项比对，改一处要同步另一处。
initTheme(timeoutMs = 1500)：watchSystem()（只注册一次 matchMedia 的 change，当前选择是 system 时立即重新应用）；先用 readInjectedTheme() ?? readCachedTheme() 生效；再 getPreferences() 与超时赛跑，拿到就以服务端为准；失败沿用。
setCurrent(theme)：更新模块级 current、applyAppearance(resolveTheme(theme, 系统是否深色))、写本地缓存、通知订阅者（subscribeTheme/getTheme 给 useSyncExternalStore）。
chooseTheme(theme)：先 setCurrent 立即生效，再 setPreferences(theme)；保存失败抛给调用方，界面保持新主题。
不认识的值一律 normalizeTheme 成 system。
5.9.3 主要尺寸
项
值
基础字号
body 14px；编辑器正文 16px、行高 1.6
侧边栏宽
默认 260，可拖动 180–480
侧边栏行
高 30px（窄屏 38px），圆角 6px，每层缩进 14px（paddingLeft = 4 + depth*14）；折叠箭头 20×20，图标格 20px 宽
顶栏 .topbar
min-height: 40px，padding: 8px 16px
页面 .page
max-width: 820px，padding: 24px 48px 120px；宽版式内容列 724px
标题 .title-input
40px、700（窄屏 30px；侧面板里 32px）
页面大图标 .page-icon
56px；新建面板里 30px
封面
高 200px（窄屏 140px）
图标面板
宽 380px，格子 36px，网格高 252px
搜索面板
宽 min(640px, 94vw)，最高 70vh，距顶 12vh
对话框 .dialog
min(440px, 92vw)；设置与导入备份 .data-dialog min(520px, 94vw)，最高 86vh
右侧面板 .drawer
默认 min(440px, 100vw)；条目面板 .peek 760px；新建面板 .new-row 560px
月历
宽 340px，日期格高 40px
下拉列表
最高 320px
看板
行高 --tl-row: 36px，表头 72px（月份 28 + 日期 44），左列 300px（收起 40px），max-width: 45%（窄屏 40%）
5.9.4 响应式
唯一断点 @media (max-width: 767px)（即 < 768px）：
.sidebar 变成 position: fixed 抽屉（z-index: 20，宽 min(86vw, 320px) !important 覆盖行内宽度，带阴影），隐藏拖动条。
.page 内边距 16px 16px 80px，标题 30px，封面 140px。
侧边栏行内操作按钮、收起按钮、分组标题按钮常显（触屏没有悬停）；行高 38px。
块手柄按钮放大（第 6 章）；看板左列 max-width: 40%；侧面板内边距缩小。
另有 @media (prefers-reduced-motion: reduce) 关掉箭头旋转、抽屉滑入、下拉动画等过渡；@media (hover: none) 让封面按钮常显。
5.9.5 侧边栏样式要点
背景 --bg-side，右边框，user-select: none。
.row:hover --bg-hover；.row.active --bg-active + font-weight: 500 + ::before 左边缘 3px 强调色竖线（top/bottom: 7px）。
折叠箭头是 8×10 的 SVG 折线，[aria-expanded="true"] 时 rotate(90deg)，.15s 过渡；无子页面时 visibility: hidden 保留宽度，图标和标题始终对齐。
图标颜色默认 --text-dim，悬停或当前行变 --text；所有图标都是 FA SVG，fill: currentColor，随主题变色。
.actions 默认 display: none，.row:hover/:focus-within 时显示；"页面"分组标题的 ＋ 和头部收起按钮用 opacity 在悬停时显示。
拖拽提示：.drop-inside 2px 强调色描边；.drop-before::before / .drop-after::after 2px 强调色插入线；.dragging 透明度 0.4。
搜索框 .side-search：高 32px、1px 边框、圆角 7px、背景 --bg，右侧 <kbd>⌘K</kbd>。
底部主题切换 .theme-switch：三段式，选中项 --bg 背景加阴影。
滚动条 scrollbar-width: thin，平时透明，悬停时显示。
5.9.6 通用类
.btn（1px 边框、圆角 6px）、.btn.primary（强调色底白字）、.btn.danger（红字）、.icon-btn（无边框透明）、.banner（--warn-bg 横幅，.grow 占满）、.center（居中提示）、.dim/.bad/.warn（对话框内的次要/错误/警告文字）、.seg（分段按钮组）、.chip（状态标签）、.file-btn（label 包透明 file input）、.field-row。焦点样式统一 outline: 2px solid var(--accent); outline-offset: -2px（:focus-visible）。
5.10 data-testid 清单
e2e（web/e2e/*.mjs）大量依赖这些值，重写时名称和所在元素都必须保留。除 data-testid 外，e2e 还用到 data-id（看板行）、data-icon（PageIcon 的 <style>:<name>、IconPicker 和新建面板的 fa:<style>:<name>）、data-value（Select/DatePicker 按钮、Select 选项）、data-day（月历日期）、data-state/data-query（搜索结果容器），同样要保留。
组件
data-testid
App（Home）
empty-state、create-first
Sidebar
row-<pageId>、open-search、new-root、open-data、open-settings、menu-export、menu-import、menu-up、menu-down、menu-indent、menu-outdent
ThemeSwitch
theme-switch、theme-system、theme-light、theme-dark
PageView / Loaded
save-status、crumbs-more、crumbs-menu、deleted-banner、updated-banner、updated-refresh、page-icon、props-add、title-input、editor、not-found
PagePeek
peek-mask、peek、peek-open、peek-close（加载中/失败头部与 Loaded 头部各有一个）、not-found
ConflictPanel
conflict-banner、conflict-view、conflict-copy、conflict-discard、conflict-overwrite、conflict-confirm、conflict-confirm-yes、conflict-compare、conflict-title-diff、conflict-diff
PageCover
page-cover、cover-change、cover-remove、cover-input
IconPicker
icon-picker、icon-search、icon-random、icon-remove、icon-category、icon-category-list、icon-grid、icon-count
RowProps
row-props、prop-status、prop-status-list、prop-start、prop-end
DatePicker
<testId>（即 prop-start/prop-end）、prop-start-calendar、prop-end-calendar、cal-prev、cal-title、cal-next、cal-today、cal-clear
Select
<testId>、<testId>-list（实例见 RowProps、IconPicker；编辑器的 code-lang 见 第 6 章）
Timeline
timeline、tl-today、tl-prev、tl-next、tl-scale-day、tl-scale-week、tl-scale-biweek、tl-scale-month、tl-scale-quarter、tl-scale-year、tl-add、tl-remove、tl-today-line、tl-list-toggle、tl-group-todo、tl-group-doing、tl-group-done、tl-group-cancel、tl-group-__none、tl-count、tl-add-todo、tl-add-doing、tl-add-done、tl-add-cancel、tl-add-__none、tl-row、tl-bar、tl-jump-before、tl-jump-after、tl-nodate
NewRowPanel
new-row-mask、new-row、new-row-close、new-row-icon、new-row-title、new-row-editor、new-row-cancel、new-row-create
SearchPalette
search-palette、search-input、search-results、search-empty、search-item、search-title-text
TrashView
trash-empty、trash-<pageId>、confirm-purge
SettingsDialog
settings-dialog、settings-open-data、settings-close
AccessPanel
access-panel、access-unavailable、access-status、access-url、access-copy、access-port、access-warning、access-error、access-toggle
AutoBackupPanel
autobackup-panel、autobackup-summary、autobackup-enabled、autobackup-interval、autobackup-keep、autobackup-error、autobackup-saved、autobackup-now、autobackup-save
AttachmentCleanupPanel
cleanup-panel、cleanup-summary、cleanup-readonly、cleanup-done、cleanup-confirm-text、cleanup-error、cleanup-cancel、cleanup-confirm、cleanup-check、cleanup-start
DataDialog
data-dialog、import-input、import-error、import-result、import-notes、import-open、backup-download、backup-started、restore-unavailable、restore-input、restore-confirm、restore-cancel、restore-go、restore-working、restore-done、restore-reload、restore-error、data-close
本表共 162 个具体值，另加 row-<pageId>、trash-<pageId> 两个按页面 id 生成的模式。编辑器内的 prosemirror、slash-menu、page-menu、page-link、code-block、code-lang、block-handle、handle-menu、convert-<类型>、delete-block、image-block、image-pending、image-file-input、color-panel、link-panel、timeline-board 由 第 6 章 列出。
注意同名的几组：tl-today 是"今天"按钮、tl-today-line 是竖线；conflict-confirm 和 conflict-confirm-yes 在放弃、覆盖两个确认区里各出现一次（同一时间只渲染一个）；cleanup-confirm 是"永久删除"按钮，cleanup-confirm-text 是确认文字。
第 6 章 块编辑器
本章覆盖 web/src/editor/ 下的块编辑器：扩展与自定义节点、文档 JSON 契约、RichEditor 组件、斜杠菜单、页面链接、图片块、代码块、块手柄菜单、文字工具栏、粘贴、文档修复和时间线看板块的编辑器部分。看板内部的界面（分组、时间轴、条目面板）见 第 5 章，后端如何使用文档 JSON（has_board、纯文本、Markdown 导入导出）见 第 4 章，接口见 第 3 章，测试清单见 第 8 章。
6.1 技术栈与文件
TipTap 3.35（@tiptap/core、@tiptap/react、@tiptap/starter-kit、@tiptap/pm、@tiptap/suggestion、@tiptap/markdown），React 19。
其他 TipTap 扩展：extension-code-block-lowlight、extension-task-list、extension-task-item、extension-details、extension-text-style、extension-color、extension-highlight、extension-drag-handle-react（及其依赖 extension-drag-handle、extension-node-range）。@tiptap/extension-image 在依赖里但编辑器没有用它，图片是自定义节点。
高亮：lowlight 3，用 createLowlight(common)。
文件
内容
extensions.ts
buildExtensions(hooks)、EditorHooks、UNDO_DEPTH
RichEditor.tsx
编辑器组件、plainTextOf、stripTransient、粘贴与拖放、图片上传编排、BubbleMenu
commands.ts
SLASH_ITEMS、filterSlashItems、SlashContext
slashMenu.ts
斜杠菜单扩展 SlashMenu（Suggestion + 纯 DOM 浮层）
pageMenu.ts
页面链接菜单扩展 PageMenu、findPageMatch、insertPageLink
pageLinks.ts
页面链接纯逻辑：id 校验、触发词、候选过滤、Markdown 往返
PageLink.tsx
行内节点 pageLink
ImageBlock.tsx
块节点 imageBlock
imageUpload.ts
图片校验、上传、attachment:// 地址解析
CodeBlockView.tsx
代码块 NodeView、LANGUAGES
HandleMenu.tsx / blockOps.ts
块左侧手柄与菜单、块操作
Toolbar.tsx
选中文字的浮动工具栏、normalizeLink
paste.ts
looksLikeMarkdown、sanitizeHtml
repair.ts
loadContent、repairDoc
dismissSuggestion.ts
dismissOnOutside：两个 Suggestion 菜单的"点外面关闭"
TimelineBoard.tsx
块节点 timelineBoard、newBoardKey
外部依赖的前端模块：components/Select.tsx（自绘下拉）、components/Timeline.tsx（看板主体）、components/PageIcon.tsx、lib/icons.ts（iconElement、DEFAULT_PAGE_ICON = "fa:regular:file"、DEAD_PAGE_ICON = "fa:solid:link-slash"）、lib/store.ts（zustand，nodes 页面树、loaded）、lib/useDismiss.ts、lib/timeline.ts（BOARD_NODE = "timelineBoard"）、api/client.ts（api.uploadImage、ApiError、PageNode）。
6.2 扩展清单（buildExtensions）
buildExtensions(hooks) 按下面的顺序返回扩展数组。顺序影响快捷键和 Suggestion 插件的优先级，照搬即可。
StarterKit.configure({
  codeBlock: false,                       // 换成带高亮的版本
  undoRedo: { depth: UNDO_DEPTH },        // UNDO_DEPTH = 200（EDT-15）
  heading: { levels: [1, 2, 3] },
  link: {
    openOnClick: false,
    autolink: true,
    isAllowedUri: (url) => /^(https?:|mailto:|\/|#)/i.test(url),
    HTMLAttributes: { rel: "noopener noreferrer", target: "_blank" },
  },
}),
CodeBlockLowlight.extend({ addNodeView: () => ReactNodeViewRenderer(CodeBlockView) })
  .configure({ lowlight, defaultLanguage: "plaintext" }),
TaskList,
TaskItem.configure({ nested: true }),
Details.configure({ persist: true }),
DetailsSummary,
DetailsContent,
TextStyle,
Color,
Highlight.configure({ multicolor: true }),
ImageBlock.configure({ onRetry: hooks.onRetry, onDiscard: hooks.onDiscard }),
SlashMenu.configure({ context: hooks.slash }),
PageLink.configure({ onOpen: hooks.openPage }),
TimelineBoard.configure(hooks.board),
PageMenu,
Markdown,

6.2.1 StarterKit 3.x 带来的部分
StarterKit 3 包含：Document、Paragraph、Text、Heading、Bold、Italic、Underline、Strike、Code、Link、Blockquote、BulletList、OrderedList、ListItem、ListKeymap、HorizontalRule、HardBreak、CodeBlock（已关掉）、UndoRedo、Dropcursor、Gapcursor、TrailingNode。与默认值的差异只有上面四项：
codeBlock: false：由 CodeBlockLowlight 替代，节点名仍是 codeBlock。
undoRedo.depth = 200：PRD 要求栈深度不少于 200。ProseMirror history 默认把 500ms 内连续的改动合成一组，跨块操作（拖动、转换、粘贴）都是一个事务，一次撤销即可还原。
heading.levels = [1, 2, 3]：只有三级标题。
link：点击不打开（编辑器里点链接只放光标），输入或粘贴网址自动成链接；isAllowedUri 白名单阻止 javascript:、data: 等协议；渲染时带 rel="noopener noreferrer" target="_blank"。
TrailingNode 保证文档末尾总有一个空段落，所以末尾是看板、图片这类整块时光标仍有地方可去。Dropcursor 用默认样式（currentColor、1px），项目没有自定义它的颜色。
6.2.2 Markdown 快捷输入（输入规则）
全部来自各扩展的默认输入规则，项目没有自己写。输入规则在 view.composing（输入法组合态）时不触发，满足 EDT-04 的"中文输入法组合态不触发"。
输入（行首）
结果
来源
#  ##  ### 
标题 1/2/3（^(#{1,n})\s$）
Heading
-  +  * 
无序列表
BulletList
1. 
有序列表，起始号取输入的数字
OrderedList
[]  [ ]  [x] 
待办（^\s*(\[([( |x])?\])\s$）
TaskItem
> 
引用
Blockquote
``` 或 ```js 后跟空格/回车，~~~ 同理
代码块，带语言
CodeBlock
---、___ 、*** 
分割线
HorizontalRule
**粗** __粗__ / *斜* _斜_ / ~~删~~ / `码` / ==高亮==
对应标记
各 Mark
6.2.3 键盘快捷键
项目没有注册自己的编辑器快捷键，以下都是扩展默认值（Mod 在 macOS 是 Cmd）：
快捷键
动作
Mod-b / Mod-i / Mod-u
粗体 / 斜体 / 下划线
Mod-Shift-s
删除线
Mod-e
行内代码
Mod-Shift-h
高亮（不带颜色）
Mod-Alt-0 / Mod-Alt-1..3
正文 / 标题 1..3
Mod-Shift-7 / Mod-Shift-8 / Mod-Shift-9
有序 / 无序 / 待办列表
Mod-Shift-b
引用
Mod-Alt-c
代码块
Shift-Enter、Mod-Enter
硬换行 hardBreak
Tab / Shift-Tab
列表项、待办项缩进 / 反缩进（EDT-06，TaskItem 的 nested: true 允许待办嵌套）
Mod-z / Mod-Shift-z、Mod-y
撤销 / 重做
Enter、Backspace、ArrowRight、ArrowDown
Details 扩展处理折叠块摘要里的换行、删除和跳入内容
代码块里 Tab 不缩进（enableTabIndentation 默认 false）。Mod-Enter 也是新建条目面板里的"直接创建"，那边由面板自己在窗口上监听（见 第 5 章）。
6.2.4 节点与标记总表
属性名、默认值必须与下表一致，后端 crates/core/src/markdown/（导出、导入、plain_text、image_hashes）和 crates/core/src/database.rs（has_board）按这些名字读取。
名称
类型
内容 / 分组
attrs（默认值）
HTML 序列化
doc
根
block+


paragraph
块
inline*

<p>
heading
块
inline*
level（1，只用 1..3）
<h1>..<h3>
bulletList
块
listItem+

<ul>
orderedList
块
listItem+
start（1）、type（null）
<ol start>
listItem

paragraph block*

<li>
taskList
块
taskItem+

<ul data-type="taskList">
taskItem

paragraph block*
checked（false）
<li data-type="taskItem" data-checked>，内含 <label><input type=checkbox>
blockquote
块
block+

<blockquote>
horizontalRule
块，叶子


<hr>
codeBlock
块
text*，无标记
language（"plaintext"）
<pre><code class="language-xxx">
details
块
detailsSummary detailsContent
open（false，persist: true 才有这个属性）
<details open>；编辑时是 NodeView div[data-type=details] + 折叠按钮，展开时加 is-open 类
detailsSummary

inline*

<summary>
detailsContent

block+

<div data-type="detailsContent">
imageBlock
块，atom，可拖

src（null）、alt（""）、caption（""）、width（null）、uploadId（null）、error（null）
<img src alt>，只输出 src 和 alt
timelineBoard
块，atom，可选中，可拖

key（null）
<div data-timeline-board>
pageLink
行内，atom，可选中，不可拖

id（null）、label（""）
<span data-page-link="<id>" data-label="<label>">label</span>
hardBreak
行内


<br>
text
行内



标记 bold italic underline strike code



<strong> <em> <u> <s> <code>
标记 link


href、target、rel、class、title
<a>
标记 textStyle


color（null，由 Color 扩展加入）
<span style="color">
标记 highlight


color（null）
<mark data-color style="background-color">
imageBlock 的 uploadId、error 设了 rendered: false，不出现在 HTML 里，但 editor.getJSON() 会带上它们（值为 null）。所以保存下来的图片节点形如 {"src":"attachment://…","alt":"","caption":"","width":null,"uploadId":null,"error":null}，后端只读 src、alt、caption，多出的键无害。
6.3 文档 JSON 契约（每种块的最小例子）
这是前后端的契约：前端保存 JSON.stringify(stripTransient(editor.getJSON())) 到 page.content，后端只读不改结构（数据模型见 第 2 章）。下面每个例子都是一个合法的顶层块，放进 {"type":"doc","content":[ … ]} 即可。
// 正文，含行内标记、链接、颜色、高亮、硬换行
{"type":"paragraph","content":[
  {"type":"text","text":"粗","marks":[{"type":"bold"}]},
  {"type":"text","text":"链接","marks":[{"type":"link","attrs":{"href":"https://example.com","target":"_blank","rel":"noopener noreferrer","class":null,"title":null}}]},
  {"type":"text","text":"红字","marks":[{"type":"textStyle","attrs":{"color":"#e03e3e"}},{"type":"highlight","attrs":{"color":"#fbf3db"}}]},
  {"type":"hardBreak"},
  {"type":"text","text":"下一行"}]}
// 空段落
{"type":"paragraph"}
// 标题
{"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"二级标题"}]}
// 无序列表（嵌套）
{"type":"bulletList","content":[{"type":"listItem","content":[
  {"type":"paragraph","content":[{"type":"text","text":"项"}]},
  {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"子项"}]}]}]}]}]}
// 有序列表
{"type":"orderedList","attrs":{"start":1,"type":null},"content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"第一"}]}]}]}
// 待办
{"type":"taskList","content":[{"type":"taskItem","attrs":{"checked":true},"content":[{"type":"paragraph","content":[{"type":"text","text":"完成"}]}]}]}
// 引用
{"type":"blockquote","content":[{"type":"paragraph","content":[{"type":"text","text":"引文"}]}]}
// 分割线
{"type":"horizontalRule"}
// 代码块（空代码块没有 content）
{"type":"codeBlock","attrs":{"language":"rust"},"content":[{"type":"text","text":"fn main() {}"}]}
// 折叠块
{"type":"details","attrs":{"open":false},"content":[
  {"type":"detailsSummary","content":[{"type":"text","text":"摘要"}]},
  {"type":"detailsContent","content":[{"type":"paragraph"}]}]}
// 图片（已上传完成）
{"type":"imageBlock","attrs":{"src":"attachment://<64 位小写十六进制>","alt":"a.png","caption":"说明","width":320,"uploadId":null,"error":null}}
// 时间线看板
{"type":"timelineBoard","attrs":{"key":"k3j9x0ab"}}
// 页面链接（行内，必须在段落等文本块里）
{"type":"paragraph","content":[{"type":"pageLink","attrs":{"id":"3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b","label":"目标页"}},{"type":"text","text":" "}]}

约束：
imageBlock.src 保存时只应是 attachment://<哈希>。后端 image_hashes 只认这个前缀，用来判断附件是否被引用（"清理未使用的附件"）和导出 Markdown 时打包 assets/。
pageLink.id 必须是小写 UUID（/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/），前端 isPageId 与后端 is_page_id 规则相同。label 是插入时的标题快照，去掉换行，最长 200 个字符（MAX_LABEL）。
timelineBoard.key 是 8 位以内的随机串（Math.random().toString(36).slice(2, 10)），区分同一页面里多个看板各自的界面状态。key 为 null 时按 "main" 处理；后端给旧数据补看板时写的就是 "main"。
未知节点类型、未知标记：前端 repairDoc 跳过未知节点，后端导出时按"有子块展开、只有行内内容当段落"处理，文字不丢。
纯文本（供搜索）：前端 plainTextOf(editor) = editor.getText({ blockSeparator: "\n" })，块之间用换行分隔，pageLink 输出 label（空时"无标题"），timelineBoard 输出空串。后端 markdown::plain_text 实现同一约定，Markdown 导入的页面用它生成纯文本。
6.4 RichEditor 组件
6.4.1 接口
interface RichEditorProps {
  initialContent: JSONContent | string; // 对象按 JSON 载入；字符串按 Markdown 载入（contentType 据此切换）
  onChange: (json: string, plainText: string) => void;
  onNotify: (message: string) => void;   // 轻提示（toast），如图片类型不支持
  onReady?: (editor: Editor) => void;    // 交出编辑器实例
  onOpenPage: (id: string) => void;      // 点页面链接时站内跳转
  pageId: string;                        // 当前页面；时间线看板列出它的子页面，"" 表示还没创建
}
export function plainTextOf(editor: Editor): string;           // getText({ blockSeparator: "\n" })
export function stripTransient(doc: JSONContent): JSONContent; // 去掉上传占位

两个调用方：
PageView（整页、条目面板）：initialContent = loadContent(草稿内容 ?? page.content)；onChange 里先用 content.includes('"timelineBoard"') 更新"页面有看板"（版面放宽），再交给保存器 saver.edit({ content, plain_text })。远端刷新、处理冲突时用 editor.commands.setContent(loadContent(fresh.content), { emitUpdate: false }) 换内容，不触发 onChange。
NewRowPanel（看板的新建条目面板）：initialContent = {type:"doc",content:[{type:"paragraph"}]}，onChange 为空，pageId=""。点"创建"时自己读 editor：editor.isEmpty 为真就不传正文，否则传 JSON.stringify(stripTransient(editor.getJSON())) 和 plainTextOf(editor)。
组件只创建一次编辑器实例（useEditor 无依赖项）。页面切换时由上层用不同的 key 重新挂载，不在同一个实例里换页面。
6.4.2 渲染结构
div.rich-editor
├─ input[type=file][hidden][multiple] accept="image/png,image/jpeg,image/gif,image/webp,image/avif"
│     data-testid="image-file-input"，选完后 value 置空（同一文件可再选）
├─ BubbleMenu(placement: "top", shouldShow 见第 10 节) > Toolbar
├─ HandleMenu
└─ EditorContent   // ProseMirror 根带 aria-label="页面正文" data-testid="prosemirror"

6.4.3 onChange 的时机
onUpdate（每个改变文档的事务之后）调用 onChange(JSON.stringify(stripTransient(e.getJSON())), plainTextOf(e))，随后 force(n+1) 让组件重渲染一次（BubbleMenu 里按钮的激活状态依赖它）。只改选区不触发。防抖、最长等待等保存策略在保存器里（PRD 第 6 节：500ms 防抖、700ms 最长等待），编辑器不做。
6.4.4 stripTransient
递归遍历 JSON，删掉满足 type === "imageBlock" && (attrs.uploadId || !attrs.src) 的节点：上传中、上传失败、没有地址的图片都不保存。已上传完成的图片保留。遍历会进入折叠块、列表等任意层级。结果为 null 时返回 {type:"doc",content:[]}。
原因：占位节点引用的是浏览器内存里的 File，存下来刷新后无法恢复，只会留下一个永远失败的块。
6.4.5 onReady 为什么通知两次
onCreate 回调里设 editorRef.current = e 并调用 onReady(e)；另有一个 useEffect([editor]) 在 useEditor 返回实例后再设一次 ref、再调用一次 onReady（经 readyRef 取最新回调）。TipTap 的 create 事件在创建后的下一个任务里才发出，组件很快卸载再挂载（连续打开、关闭面板）时可能收不到。重复收到同一个实例没有副作用，调用方只是 setEditor。
6.4.6 hooks 的构造
hooks 用 useState(() => ({ … })) 懒初始化，只构造一次，结构为 EditorHooks：
interface EditorHooks extends ImageBlockOptions {     // onRetry(uploadId), onDiscard(uploadId)
  slash: SlashContext;                                 // { pickImage(): void }
  openPage: (id: string) => void;
  board: TimelineBoardOptions;                         // { pageId: string; onNotify(m): void }
}

slash.pickImage：点隐藏的文件输入框。
openPage、board.onNotify：经 ref 取最新的 onOpenPage / onNotify。编辑器只创建一次，而路由跳转函数可能变化，直接捕获会用到旧闭包。
board.pageId：创建时的值。同一个实例不会换页面（见 6.4.1 节）。
onRetry / onDiscard：见 6.7 节。
repair.ts 也调用 buildExtensions，传入全部为空函数的 hooks（board.pageId = ""），只为拿到同一份 schema。
6.5 斜杠菜单
6.5.1 SLASH_ITEMS
interface SlashItem {
  id: string; title: string; hint: string;
  keywords: string[];   // 中英文和拼音关键字
  run: (editor: Editor, range: Range, ctx: SlashContext) => void;
}

每个命令先 editor.chain().focus().deleteRange(range) 删掉触发用的 /查询，再执行转换。顺序即菜单显示顺序：
id
标题
提示
关键词
执行
text
正文
普通段落
text, paragraph, p, zhengwen, 正文, 段落
setParagraph()
h1
标题 1
大标题
h1, heading1, title, biaoti, 标题
setHeading({level:1})
h2
标题 2
中标题
h2, heading2, biaoti, 标题
setHeading({level:2})
h3
标题 3
小标题
h3, heading3, biaoti, 标题
setHeading({level:3})
bullet
无序列表
项目符号列表
ul, bullet, list, liebiao, 列表, 无序
toggleBulletList()
ordered
有序列表
编号列表
ol, ordered, number, list, liebiao, 列表, 有序, 编号
toggleOrderedList()
todo
待办
可勾选的任务列表
todo, task, checkbox, daiban, 待办, 任务, 清单
toggleTaskList()
toggle
折叠块
点击展开或收起内容
toggle, details, fold, collapse, zhedie, 折叠, 展开
setDetails()
quote
引用
引用一段文字
quote, blockquote, yinyong, 引用
toggleBlockquote()
code
代码块
带语法高亮
code, codeblock, daima, 代码
toggleCodeBlock()
divider
分割线
水平分隔
hr, divider, line, separator, fengexian, 分割线, 分隔
setHorizontalRule()
timeline
时间线看板
按状态和日期查看子页面
timeline, gantt, board, kanban, schedule, shijianxian, 时间线, 看板, 甘特, 日程, 计划
insertContent([{type:"timelineBoard",attrs:{key:newBoardKey()}},{type:"paragraph"}])
image
图片
上传或粘贴图片
image, img, picture, photo, tupian, 图片, 图像
只删除触发文本，然后 ctx.pickImage() 打开文件选择
看板后面补一个空段落：看板是整块，放在文末时光标没有地方可去。图片在用户选好文件后由 insertImages 插在当前光标处。
6.5.2 过滤与打分（filterSlashItems(query, items = SLASH_ITEMS)）
q = query.trim().toLowerCase()
q 为空 → 原样返回全部
对每项：
  标题（小写）以 q 开头                       → 3
  否则任一关键词（小写）以 q 开头               → 2
  否则标题包含 q、任一关键词包含 q、hint 包含 q → 1
  否则不收录
按分数降序做稳定排序（同分保持 SLASH_ITEMS 原顺序）

hint 比较时不转小写（提示都是中文，无影响）。
6.5.3 触发配置（SlashMenu 扩展）
Extension.create({ name: "slashMenu" })，选项 { context: SlashContext }（默认 pickImage 为空函数）。addProseMirrorPlugins 返回一个 Suggestion：
pluginKey: new PluginKey("slashMenu")，char: "/"。
allowedPrefixes: [" "]，startOfLine: false：只在行首（块开头）或空格后触发，避免在 URL、路径里误弹出。
items: ({query}) => filterSlashItems(query)。
command: ({editor, range, props}) => props.run(editor, range, context)。
默认 allowSpaces: false：查询里出现空白就结束。
6.5.4 纯 DOM 浮层（MenuView）
菜单每次按键都要更新，直接用原生 DOM，不反复挂载 React 根。
构造：创建 div.slash-menu（role="listbox"、aria-label="插入块"、data-testid="slash-menu"）挂到 document.body；在它上面 mousedown 时 preventDefault()，点菜单不让编辑器失焦（失焦后插件会认为用户离开了）。
update(props)：保存 props 和 items；selected 越界时归零；重渲染并定位。
渲染：无结果时显示 div.slash-empty"没有匹配的块"。否则每项是 div.slash-item（选中项加 selected，role="option"、aria-selected、data-id），内含 span.slash-title 和 span.slash-hint，文字一律用 textContent。点击执行；mousemove 时把选中项移到这一项。渲染后把选中项 scrollIntoView({block:"nearest"})。
定位：position: fixed。取 props.clientRect()，左边 clamp(rect.left, 8, innerWidth - 菜单宽 - 8)；默认放在 rect.bottom + 6，下方剩余高度不足（< 菜单高 + 8）且上方放得下时翻到 rect.top - 菜单高 - 6。
样式：宽 280px，最大高 320px，可滚动，z-index: 60。PRD 第 6 节说菜单按"基础/媒体/高级"分组，实现里没有分组（见文末"与 PRD 不一致之处"）。
6.5.5 键盘处理（key(event) → boolean，返回 true 表示已处理）
if event.isComposing || event.keyCode === 229 → false   // 输入法组合中的方向键、回车属于选候选词
if items 为空 → false                                    // 没有候选时不抢回车，用户可以正常换行
ArrowDown → selected = (selected + 1) % n，重渲染，true
ArrowUp   → selected = (selected - 1 + n) % n，重渲染，true
Enter / Tab → 执行选中项，true
其他 → false

Escape 由 Suggestion 插件自己处理：它先把事件交给 onKeyDown，再退出建议状态并返回 true，onExit 里销毁浮层。keyCode 229 是 Safari 在组合结束后补发的按键。
6.5.6 生命周期与点外面关闭
render() 返回：
onStart(props)：new MenuView()，update(props)，stop = dismissOnOutside(props.editor, () => view?.element ?? null, slashMenuKey)。
onUpdate(props)：view.update(props)。
onKeyDown({event})：view.key(event)。
onExit()：stop()，view.destroy()（从 body 移除）。
dismissOnOutside(editor, menu, key)（dismissSuggestion.ts）：在 document 上以捕获阶段监听 pointerdown；目标在菜单里或在 editor.view.dom 里时不管（点在编辑区里光标离开触发文本，插件自己会关闭）；否则若编辑器未销毁就调用 @tiptap/suggestion 的 exitSuggestion(editor.view, key)。返回取消监听的函数。需要它的原因：点侧边栏、标题等编辑区以外的地方时编辑器只是失焦，Suggestion 插件不会退出，菜单会一直挂着。捕获阶段可以收到被其他组件阻止冒泡的点击，右键、中键同样算。
6.6 页面链接
由三部分组成：纯逻辑 pageLinks.ts、菜单扩展 PageMenu（pageMenu.ts）、行内节点 PageLink（PageLink.tsx）。
6.6.1 触发词匹配（findPageMatch(textBefore)）
TRIGGERS = ["@", "[[", "【【"]。【【 是中文输入法下敲 [[ 得到的字符。Suggestion 自带的匹配只支持单个字符，所以用自定义 findSuggestionMatch：
findMatch({$position}):
  textBefore = $position.parent.textBetween(0, $position.parentOffset, undefined, "\ufffc")
      // 行内 atom（如已有的页面链接）用占位字符代替，偏移量与文档一致
  m = findPageMatch(textBefore); 没有 → null
  from = $position.start() + m.start
  return { range: {from, to: $position.pos}, query: m.query, text: m.trigger + m.query }

findPageMatch(textBefore):
  best = null
  for trigger in TRIGGERS:
    start = textBefore.lastIndexOf(trigger); 没找到 → 跳过
    query = textBefore.slice(start + trigger.length)
    query 含空白，或含任一触发词 → 跳过      // 避免把 @@ 之类吞进查询
    trigger === "@" 且 !prefixAllowed(start 前一个字符) → 跳过
    取 start 最大（离光标最近）的那个
  return best   // { start, trigger, query }

prefixAllowed(before)：before === ""（行首）返回 true；否则只要 before 匹配 /[A-Za-z0-9._%+-]/ 就返回 false。效果：a@b.com、word@ 不触发；中文、空格、标点后的 @ 触发。[[ 和 【【 不看前缀，紧跟英文单词也触发，因为它们本身就是明确的意图。
Suggestion 配置：pluginKey: new PluginKey("pageMenu")、char: "@"（只是占位，匹配由自定义函数完成）、allowedPrefixes: null、findSuggestionMatch: findMatch、allow: ({state, range}) => state.doc.resolve(range.from).parent.type.name !== "codeBlock"（代码块里的 @、[[ 是普通字符）。
输入法：菜单按键处理与斜杠菜单相同（isComposing 或 keyCode === 229 一律放过），组合态的方向键、回车留给输入法选词。
6.6.2 候选过滤（filterPages(nodes, query, limit = 8)）
数据源是 useStore.getState().nodes（侧边栏页面树，已排除回收站，见 第 5 章），每次按键同步过滤，不请求接口。
q = query.trim().toLowerCase()
对页面树里的每个节点（index 为原顺序）：
  title = displayTitle(node.title).toLowerCase()     // 空标题按"无标题"
  q 为空        → score = node.is_favorite ? 1 : 0
  title 以 q 开头 → 3
  title 包含 q   → 2
  否则不收录
按 score 降序、index 升序排序，取前 limit 个
输出 PageCandidate { id, title: displayTitle(title), icon, path }

path 是祖先标题从根到父页面用 " / " 连接，用来区分同名页面；向上走最多 50 层，防止数据里出现环时死循环。用 includes/startsWith 比较，特殊字符按普通文本匹配。
6.6.3 菜单浮层
pageMenu.ts 里的 MenuView 与斜杠菜单的结构相同（导出仅供单元测试），差异：
根元素 div.slash-menu.page-menu，aria-label="链接到页面"，data-testid="page-menu"。
无结果显示"没有匹配的页面"。
每项：span.slash-title 里先放图标（iconElement(item.icon) ?? iconElement(DEFAULT_PAGE_ICON)，Font Awesome 用 sprite，旧的 emoji 按文本），再放标题文字；有 path 时加 span.slash-hint。标题用文本节点追加，<、& 等不会被当成标记。
生命周期、定位、键盘、dismissOnOutside(editor, …, pageMenuKey) 都一样。
选中后执行 insertPageLink(editor, range, page)：
editor.chain().focus().insertContentAt(range, [
  { type: "pageLink", attrs: { id: page.id, label: cleanLabel(page.title) } },
  { type: "text", text: " " },              // 补一个空格方便继续输入
]).run();

cleanLabel(label)：不是字符串返回 ""；把连续的 \r\n 换成一个空格；截断到 200 个字符。
6.6.4 pageLink 节点
Node.create({ name: "pageLink", group: "inline", inline: true, atom: true, selectable: true, draggable: false })，选项 { onOpen(id) }。
属性：id（null）、label（""）。文档里只存页面 id 和插入时的标题快照。
parseHTML：span[data-page-link]；getAttrs 里 id 不合法（!isPageId）返回 false（不生成节点，文字作为普通文本保留），否则 { id, label: cleanLabel(data-label) }，其余属性一律丢弃。
renderHTML：["span", {"data-page-link": id, "data-label": label}, label || "无标题"]。编辑器内复制再粘贴走这条 HTML 往返，所以复制粘贴保留链接。
renderText：label || "无标题"。搜索索引、复制为纯文本里只有标题快照，页面 id 不进搜索。
Markdown：markdownTokenName: "pageLink"，自定义行内 tokenizer：start = markdownStart(src)（src.search(/\[(?:\\.|[^\]\\\n])*\]\(pure-note:\/\/page\//)），tokenize = parseMarkdown(src)；parseMarkdown 只在开头匹配 /^\[((?:\\.|[^\]\\\n])*)\]\(pure-note:\/\/page\/([0-9a-f-]{36})\)/，id 再过 isPageId，label 去掉反斜杠转义后 cleanLabel。renderMarkdown = toMarkdown(label || "无标题", id)，即 [${label 中 \ [ ] 前加反斜杠}](pure-note://page/<id>)。后端导出、导入用同样的写法（PAGE_LINK_PREFIX = "pure-note://page/"），见 第 4 章。
NodeView（ReactNodeViewRenderer(PageLinkView, { as: "span" })）：
从 store 读 nodes 和 loaded，live = nodes.find(n => n.id === id)。
dead = loaded && !live：页面树还没加载完时不判失效，避免刷新瞬间闪一下。页面进回收站后不在 nodes 里，显示为失效；从回收站恢复后页面树刷新，自动恢复正常。
显示标题 resolveTitle(nodes, id, label)：页面存在时用实时标题（空标题显示"无标题"），否则回退到 label || "无标题"。所以页面改名后链接文字自动同步，文档里的 label 不改写。
外层 span.page-link（失效加 dead，选中加 selected），contentEditable=false，role="link"，tabIndex=-1，data-testid="page-link"，data-page-id，data-dead="true|false"；aria-label 为"页面链接：标题"，失效时加"（页面已删除）"，title 提示"这个页面已被删除或在回收站里"。
内容：span.page-link-icon 里放 <PageIcon icon={dead ? DEAD_PAGE_ICON : live?.icon} fallback={DEFAULT_PAGE_ICON} />，然后 span.page-link-title。
点击：按住 Cmd/Ctrl/Shift/Alt 或非左键时不处理（留给选择操作）；否则 preventDefault()，在 !dead && isPageId(id) 时调 onOpen(id) 站内跳转。失效链接不跳转。
样式：行内 flex，浅底色、下划线；dead 时文字变灰、删除线、cursor: default。
6.7 图片块
6.7.1 imageBlock 节点
Node.create({ name: "imageBlock", group: "block", atom: true, draggable: true })，选项 { onRetry(uploadId), onDiscard(uploadId) }。
属性见第 2.4 节。uploadId、error 只在上传过程中有值，rendered: false。
parseHTML：img[src]，src 必须匹配 /^(?:attachment:\/\/|\/api\/v1\/attachments\/)([0-9a-f]{64})$/，否则返回 false（外链图片不进文档）；统一改写成 attachment://<哈希>，alt 取原值。
renderHTML：["img", { src, alt }]。
无 Markdown 定义：编辑器内的 Markdown 粘贴遇到 ![]() 时 imageBlock 不会生成（@tiptap/markdown 没有对应的 token 处理器，只留下 alt 文字）。服务端导入 Markdown 则会生成 imageBlock（见 第 4 章）。
6.7.2 上传流程
imageUpload.ts：
IMAGE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp", "image/avif"];
MAX_IMAGE_BYTES = 100 * 1024 * 1024;
checkImageFile(file) → { ok: true } | { ok: false, reason }
  // 类型不在列表："只支持 PNG、JPEG、GIF、WebP、AVIF 图片"（SVG 不接受）
  // size === 0："文件是空的"
  // 超过上限："图片超过 100MB 上限"
uploadImageFile(file) → { src: att.reference, alt: att.filename }
  // 先 checkImageFile，不通过直接抛错
  // api.uploadImage(file, file.name || "image")：POST /api/v1/attachments，原始字节，
  //   头 Content-Type: application/octet-stream、X-Pure-Note-Upload: 1、X-Filename: encodeURIComponent(名字)
  // ApiError 413 → "图片太大，超过服务设置的上限"；415 → "文件内容不是支持的图片格式"；其他原样抛出
resolveSrc(src)  // attachment://<64 位十六进制> → /api/v1/attachments/<哈希>，其他原样返回

服务端按文件头再校验一次并按哈希去重，返回的 reference 就是 attachment://<哈希>（接口见 第 3 章）。前端校验只为提前给出友好提示。
RichEditor 里的编排：
pending: Map<uploadId, File>          // 上传中或失败的文件，用于重试
nextUploadId() = `up-${Date.now()}-${++seq}`

insertImages(files, at?):
  for file in files:
    check 不通过 → onNotify(`${file.name || "图片"}：${reason}`)，跳过
    uploadId = nextUploadId(); pending.set(uploadId, file)
    插入 {type:"imageBlock", attrs:{uploadId, src:null}}
      at 有值 → chain().focus().insertContentAt(at, node)；之后的图片接在光标后（at 置空）
      否则    → chain().focus().insertContent(node)
    upload(uploadId, file)    // 不等待，多张并行上传

upload(uploadId, file):
  setNodeAttrs(uploadId, {error: null})
  成功 → pending.delete(uploadId); setNodeAttrs(uploadId, {src, alt, uploadId: null, error: null})
  失败 → setNodeAttrs(uploadId, {error: e.message})

setNodeAttrs(uploadId, attrs):
  在文档里找 type === "imageBlock" && attrs.uploadId === uploadId 的节点
  找不到（用户已删掉占位）→ 什么也不做
  dispatch(tr.setNodeMarkup(pos, undefined, {...node.attrs, ...attrs}))

hooks.onRetry(id):   pending 里有文件 → upload(id, file)；否则 setNodeAttrs(id, {error: "原文件已不可用，请移除后重新选择"})
hooks.onDiscard(id): pending.delete(id)；删除对应的占位节点

按 uploadId 查找而不是记位置：上传期间用户可能在前面插入或删除内容，位置会变。上传完成回写的那个事务会触发 onUpdate，于是图片在完成后才进入保存内容（占位期间被 stripTransient 去掉）。上传失败不影响其他内容的编辑和保存。
6.7.3 图片来源
斜杠菜单"图片"→ 隐藏文件框（可多选）→ insertImages(files)。
粘贴：handlePaste 里 clipboardData.files 中 type 以 image/ 开头的文件非空时，preventDefault() 并 insertImages(files)，不再处理文本。
拖入：handleDrop 里 dataTransfer.files 过滤出图片；没有图片时返回 false，交给默认处理（块拖拽排序走这条路）；有图片时 preventDefault()，用 view.posAtCoords({left: clientX, top: clientY})?.pos 作为插入位置。
粘贴 HTML 里的 <img>：清洗时只保留指向本机附件的图片（见 6.11 节），外链图片不加载。
6.7.4 NodeView（ImageView）
uploadId 非空：NodeViewWrapper.image-block[data-testid=image-pending][contentEditable=false]，里面 div.image-pending。上传中显示"正在上传图片…"（role="status"）；失败时加 failed 类、role="alert"，显示"图片上传失败：{error}"和"重试""移除"两个按钮，分别调 onRetry(uploadId)、onDiscard(uploadId)。
否则：NodeViewWrapper.image-block[data-testid=image-block]，选中时加 selected。
div.image-wrap[contentEditable=false]：src 为空或 <img> 触发 onError 时显示 div.image-missing"图片缺失或无法加载"（role="img"、aria-label="图片缺失"）；否则 <img src={resolveSrc(src)} alt={alt || caption || ""} style={width ? {width} : undefined} draggable={false}>。
选中时在图片左右各显示一个拖拽把手 span.image-handle.left/right。
说明文字：input.image-caption，placeholder="添加图片标题"，aria-label="图片标题"，onChange 直接 updateAttributes({caption})；onKeyDown 里 stopPropagation()，标题框里的按键不被编辑器当作文档操作。CSS 让空的说明框平时透明，悬停或选中图片时才显示。
宽度拖拽：
startResize(e, dir)   // 左把手 dir = -1，右把手 dir = 1
  preventDefault + stopPropagation
  startX = e.clientX
  startW = img 当前渲染宽度 ?? width ?? 400
  max = 最近的 .ProseMirror 宽度 ?? 800
  pointermove: latest = round(clamp(startW + (x - startX) * dir, 80, max))；直接改 img.style.width
  pointerup:   移除监听；updateAttributes({ width: latest })

拖动过程中只改 DOM，松手时写一次属性，撤销栈里只有一步，也不会每移动一下就保存一次。最小宽度 MIN_WIDTH = 80。
6.8 代码块
节点来自 CodeBlockLowlight（名字 codeBlock），extend 换成 React NodeView，配置 { lowlight: createLowlight(common), defaultLanguage: "plaintext" }。高亮由 lowlight 插件生成 hljs-* 装饰；language 已注册时按该语言高亮，否则走 highlightAuto。代码块里粘贴原样插入（见 6.11 节）。
6.8.1 LANGUAGES
值是 lowlight common 集合里注册过的语言标识（全部已核实），标签是下拉里显示的名字，顺序即下拉顺序：
value
label
value
label
plaintext
纯文本
csharp
C#
javascript
JavaScript
swift
Swift
typescript
TypeScript
php
PHP
json
JSON
ruby
Ruby
html
HTML
perl
Perl
xml
XML
lua
Lua
css
CSS
r
R
scss
SCSS
bash
Bash
less
Less
shell
Shell
python
Python
sql
SQL
java
Java
yaml
YAML
kotlin
Kotlin
ini
INI / TOML
go
Go
markdown
Markdown
rust
Rust
diff
Diff
c
C
makefile
Makefile
cpp
C++
graphql
GraphQL
共 32 项（含纯文本），满足 EDT-07 的"至少 20 种"。
6.8.2 CodeBlockView
NodeViewWrapper.code-block[data-testid=code-block]
├─ div.code-bar[contentEditable=false]
│   ├─ <Select label="代码语言" testId="code-lang" compact
│   │          value={LANGUAGES 里有 language ? language : "plaintext"}
│   │          options={LANGUAGES} onChange={v => updateAttributes({ language: v })} />
│   └─ button.icon-btn[aria-label=复制代码]  文字"复制"，成功后 1.5s 内显示"已复制"
└─ pre > NodeViewContent as="code"

language 为 null 时按 plaintext。导入或粘贴来的语言不在列表里（如 js）时下拉显示"纯文本"，但属性保持原值，高亮仍按原值（lowlight 认识别名）。只有用户在下拉里选了别的语言才改写。
复制：navigator.clipboard.writeText(node.textContent)；失败（非安全上下文或被拒绝）时 window.alert("无法写入剪贴板，请手动选中复制")，不静默失败。
高亮配色写在 styles.css：浅色主题 .hljs-comment/.hljs-quote #6a737d、keyword/selector-tag/doctag #d73a49、string/regexp/addition #0a7f4f、number/literal/attr/variable #005cc5、title/section/name/built_in #6f42c1、deletion #b31d28；:root[data-theme="dark"] 下分别为 #8b949e、#ff7b72、#7ee787、#79c0ff、#d2a8ff。
.editor .ProseMirror .code-block pre/code 的选择器优先级要不低于行内代码的 .editor .ProseMirror pre/code，否则行内代码的背景和内边距会漏进代码块。
6.8.3 自绘下拉 Select（components/Select.tsx）
PRD 第 6 节要求代码语言、条目状态、图标分类都用自绘下拉。对外接口：
interface SelectOption { value: string; label: string; render?: ReactNode } // render 默认用 label
function Select(props: {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  label: string;        // 读屏名称（按钮和列表的 aria-label）
  testId?: string;
  className?: string;
  compact?: boolean;    // 无边框紧凑样式，代码块工具栏用
}): JSX.Element;

行为要点（实现细节见 第 5 章）：按钮 button.select-btn（aria-haspopup="listbox"、aria-expanded），列表 div.select-pop[role=listbox][data-popup-child] 用 createPortal 渲染到 body，按按钮位置定位，下方放不下时往上弹，所以不会被代码块的 overflow 裁掉；当前项打勾；焦点留在按钮上，↑↓ 打开和移动，回车或空格选中，Home/End 到首尾，Esc 只收起列表；点列表外面收起（useDismiss）。data-popup-child 让外层浮层的 useDismiss 把列表算作内部。
6.9 块手柄菜单（HandleMenu）与块操作（blockOps）
6.9.1 手柄
用 @tiptap/extension-drag-handle-react 的 <DragHandle editor nested onNodeChange>：
nested：嵌套块（列表项、折叠块里的块）也显示手柄，可跨层级拖拽（EDT-05）。拖拽本身由 DragHandle 扩展完成，落点显示 Dropcursor。
onNodeChange({node, pos})：记下当前悬停的块 BlockRef = { pos, size: node.nodeSize }，没有块时置 null。
子元素 div.block-handle[data-testid=block-handle] 内有 button.handle-btn（文字 ⋮⋮，aria-label="块菜单"、aria-haspopup="menu"、aria-expanded），点击切换菜单。窄屏（≤767px）下按钮字号和内边距加大，方便触屏。
菜单 div.handle-menu[role=menu][data-testid=handle-menu]，只在 open && block 时渲染，按顺序：上移、下移、复制、"转换为 ▸"（点击展开/收起子项）、CONVERT_LABELS 里每一项（button.sub[data-testid=convert-<kind>]）、删除（button.danger[data-testid=delete-block]）。点任一操作项后执行并关闭菜单、收起子项。关闭：useDismiss([menuRef], …) 点外面关闭；打开时在 window 上监听 keydown，Escape 关闭。
PRD EDT-05 提到手柄菜单里有"颜色"，实现里没有（见文末）。
6.9.2 blockOps.ts
interface BlockRef { pos: number; size: number }
type ConvertKind = "paragraph" | "h1" | "h2" | "h3" | "bullet" | "ordered" | "todo" | "quote" | "code";
const CONVERT_LABELS: Record<ConvertKind, string> = {
  paragraph: "正文", h1: "标题 1", h2: "标题 2", h3: "标题 3",
  bullet: "无序列表", ordered: "有序列表", todo: "待办", quote: "引用", code: "代码块",
};

deleteBlock(editor, b)：chain().focus().deleteRange({from: b.pos, to: b.pos + b.size})。
duplicateBlock(editor, b)：insertContentAt(b.pos + b.size, doc.nodeAt(b.pos).toJSON())，副本插在原块之后。复制看板时 key 原样复制，两个看板共用界面状态（复制粘贴走 HTML 时才换新 key，见 6.13 节）。
moveBlock(editor, b, "up" | "down") → boolean：与相邻同级块换位，到头返回 false 且文档不变。
$pos = doc.resolve(b.pos); parent = $pos.parent; index = $pos.index()
target = up ? index - 1 : index + 1；越界 → false
sibling = parent.child(target); node = doc.nodeAt(b.pos)
up:   tr.delete(b.pos, b.pos + b.size).insert(b.pos - sibling.nodeSize, node)
down: tr.delete(b.pos, b.pos + b.size).insert(b.pos + sibling.nodeSize, node)
      // 即 b.pos + b.size + sibling.nodeSize - b.size：删除后目标位置前移了 b.size
dispatch(tr.scrollIntoView())

一个事务完成，一次撤销即可还原。这是触屏设备上替代拖拽的方式。
convertBlock(editor, b, kind)：先 chain().focus().setTextSelection(b.pos + 1) 落到块内文字上，再执行 setParagraph / setHeading({level}) / toggleBulletList / toggleOrderedList / toggleTaskList / toggleBlockquote / toggleCodeBlock。直接对节点选区转换时各命令行为不一致，所以先换成文本选区。
selectBlock(editor, b)：chain().focus().setNodeSelection(b.pos)，导出但菜单没用。
PRD 第 6 节快捷键表里的"上移/下移块 Cmd/Ctrl+Shift+↑/↓"没有实现，只能通过手柄菜单（见文末）。
6.10 文字工具栏（Toolbar）
6.10.1 何时显示
RichEditor 里用 @tiptap/react/menus 的 BubbleMenu（options={{ placement: "top" }}），shouldShow 同时满足以下条件才显示：
e.isEditable
&& !state.selection.empty
&& !(state.selection instanceof NodeSelection && state.selection.node.isBlock)
&& !e.isActive("codeBlock")
&& !e.isActive("imageBlock")

整块选中（看板、图片、分割线等 NodeSelection，比如打开页面时正文第一个块是看板）不是选中文字，不显示格式工具栏（PRD 第 6 节第 6 条末尾）。选中行内的页面链接（行内 NodeSelection）仍显示。代码块里不显示，因为代码块不允许标记。
6.10.2 按钮
根元素 div.toolbar[role=toolbar][aria-label=文字格式]；面板打开时根元素的 mousedown 停止冒泡。每个按钮 button.tb-btn（激活时加 active，aria-pressed），onMouseDown 里 preventDefault()，点工具栏不让编辑器丢掉选区。
文字
提示
动作
B
粗体 (Cmd/Ctrl+B)
toggleBold()（data-testid=tb-bold）
I
斜体 (Cmd/Ctrl+I)
toggleItalic()
U
下划线 (Cmd/Ctrl+U)
toggleUnderline()
S
删除线
toggleStrike()
</>
行内代码
toggleCode()
A
颜色
切换颜色面板（tb-color）
链接
链接
用当前链接的 href 预填输入框，清掉错误，切换链接面板（tb-link）
颜色面板和链接面板互斥（panel: "color" | "link" | null），useDismiss([rootRef], …) 点工具栏外面收起。
6.10.3 颜色
颜色面板 div.tb-panel[data-testid=color-panel] 有"文字""背景"两行色块（button.swatch，显示字母 A，aria-label 为"文字红色"等）：
文字颜色
值
背景色
值
默认
"" → unsetColor()
无
"" → unsetHighlight()
灰色
#787774
黄色
#fbf3db
红色
#e03e3e
红色
#fdebec
橙色
#d9730d
绿色
#dbeddb
绿色
#0f7b6c
蓝色
#ddebf1
蓝色
#0b6e99
紫色
#eae4f2
紫色
#6940a5


文字色用 setColor(value)（textStyle 标记的 color），背景用 setHighlight({ color })（highlight 标记，multicolor: true 才带颜色）。点色块后面板不关，可以连续试。颜色写死成固定色值，深色主题下不随主题变化。导出 Markdown 时颜色丢弃，文字保留。
6.10.4 链接
链接面板 div.tb-panel[data-testid=link-panel]：自动聚焦的输入框（placeholder https://example.com，aria-label="链接地址"、aria-invalid）和"确定"按钮。输入框 onKeyDown 先 stopPropagation()；非组合态的 Enter 应用，Escape 关闭面板。
applyLink():
  输入为空 → extendMarkRange("link").unsetLink()，关闭面板
  href = normalizeLink(input)；null → 显示"只支持 http、https、mailto 链接"（role=alert），不关闭
  否则 → extendMarkRange("link").setLink({ href })，关闭面板

normalizeLink(input):
  v = input.trim()；空 → null
  /^(https?:|mailto:|\/(?!\/)|#)/i 匹配 → v        // http(s)、mailto、站内路径（排除 //host）、锚点
  /^[\w-]+(\.[\w-]+)+(\/\S*)?$/ 匹配 → "https://" + v   // 省略协议的域名
  否则 → null                                       // javascript:、data:、ftp: 等

PRD 快捷键表里的"插入链接 Cmd/Ctrl+Shift+K"没有实现，链接只能通过工具栏或粘贴/自动识别插入（见文末）。
6.11 粘贴处理（paste.ts 与 handlePaste）
6.11.1 handlePaste 的分支顺序
cb = event.clipboardData；没有 → false（交给默认）
1. cb.files 里有 image/* → preventDefault，insertImages(files)，true
2. 光标所在块是 codeBlock → false              // 代码块里保持原样，默认处理按纯文本插入
3. 有 text/html → preventDefault，
     insertContent(sanitizeHtml(html), { parseOptions: { preserveWhitespace: false } })，true
4. 有 text/plain 且 looksLikeMarkdown(text) → preventDefault，
     insertContent(text, { contentType: "markdown" })，true
5. 其他 → false（默认按纯文本粘贴）

所有 HTML 粘贴都经过清洗，包括编辑器自己复制出来的内容（ProseMirror 复制时写的也是 HTML）。
6.11.2 looksLikeMarkdown(text)
先把 \r\n、\r 换成 \n。单行且少于 4 个字符直接返回 false。命中任一规则即返回 true：
规则
正则
标题
/^#{1,6}\s+\S/m
无序列表（含待办）
/^\s*[-*+]\s+\S/m
有序列表
/^\s*\d+[.)]\s+\S/m
引用
/^>\s?\S/m
代码块
/^```/m
分割线
/^\s*([-*_])(\s*\1){2,}\s*$/m
链接（含页面链接）
/\[[^\]\n]+\]\((https?:\/\/|\/|pure-note:\/\/page\/)[^)\s]+\)/
图片
/!\[[^\]\n]*\]\([^)\s]+\)/
粗体
/\*\*[^*\n]+\*\*/
表格
`/^|.+|\s*\n|[\s:
单个星号、下划线、不跟空格的井号都不算，普通文字原样粘贴。其他自定义协议的链接（如 foo://）不算。
6.11.3 sanitizeHtml(html)
用 DOMParser 解析成文档，逐个清洗 body 的子节点，结果放进一个新 div 后返回 innerHTML。cleanNode(node) 规则：
文本节点：复制文字。注释等其他非元素节点：丢弃。
连同内容一起丢弃的标签：script style iframe object embed template noscript svg math form button select textarea link meta base title head。
input：只有 type="checkbox" 保留，重建为只带 type 和（若有）checked 的新元素；其他 input 丢弃。
白名单标签：p br h1 h2 h3 h4 h5 h6 ul ol li blockquote pre code strong b em i u s del strike a hr img span div table thead tbody tr th td details summary label input。不在白名单的标签去掉标签本身、保留清洗后的子内容。
img：src 必须严格匹配 attachment://<64 位十六进制> 或 /api/v1/attachments/<64 位十六进制>，否则整个丢弃（外链、data: 图片不加载，避免追踪）；重建时只带 src 和非空的 alt。
span[data-page-link] 且 id 合法：重建为只带 data-page-link、data-label（cleanLabel 后）的 span，文字由 label 重建，不信任原有子节点。id 不合法时按普通 span 处理（退化为文字）。
其余白名单元素用同名新元素重建，但 div、span、label 一律换成 span。只保留这些属性：
a：href 去空白后匹配 /^(https?:|mailto:|\/(?!\/)|#)/i 才保留，同时加 rel="noopener noreferrer" target="_blank"；不合格时保留一个没有 href 的 <a>（只剩文字）。
code、pre：class 里的 language-([A-Za-z0-9_+#-]{1,30}) 保留为 class="language-xxx"。
li：有 data-checked 时保留为 "true" 或 "false"。
其他属性（style、on*、data-*、id、class）全部丢弃。
清洗是为了防 XSS 和外链追踪，代价是一些结构在 HTML 粘贴后会丢失（已用当前代码实测）：
粘贴的内容
结果
待办列表（ul[data-type=taskList]）
data-type 被去掉，变成无序列表
时间线看板（div[data-timeline-board]）
div 变 span、属性被去掉，看板消失
折叠块的 open
属性被去掉，粘贴后是收起状态
文字颜色、背景色
style、mark 被去掉，只剩文字
h4..h6
编辑器只有 1..3 级，变成正文
表格
编辑器没有表格节点，单元格文字并成段落
所以 TimelineBoard.parseHTML（粘贴时换新 key）在粘贴路径上实际不会生效；块内拖拽排序走 ProseMirror 的切片，不经过 HTML，看板可以正常拖动。
6.12 文档修复（repair.ts）
6.12.1 何时修
只在把服务端内容交给编辑器之前修：PageView 首次渲染 RichEditor 的 initialContent，以及远端刷新、冲突时"采用对方版本"调用 setContent 之前，都经过 loadContent(content: string)。修复结果不主动保存，用户下一次编辑时随正常保存写回。新建条目面板用固定的空文档，不经过这里。
loadContent(content):
  JSON.parse 失败 → ""
  不是对象、是数组、空对象 → ""
  type !== "doc" → ""
  return repairDoc(editorSchema(), doc).doc

返回 "" 时编辑器按 Markdown 空串载入，得到空文档。editorSchema() 用 getSchema(buildExtensions(空 hooks)) 生成并缓存，和编辑器是同一组扩展。
6.12.2 规则
页面内容可能被别的程序、旧版本或手工改坏。ProseMirror 遇到不符合 schema 的文档会直接抛错，整个页面打不开，所以要先修。原则是尽量保留文字。
repairDoc(schema, doc) → { doc, repaired }
  isValid(doc)（schema.nodeFromJSON(json).check() 不抛错）→ 原样返回，repaired=false
  fixed = { type:"doc", content: fixChildren(schema.topNodeType, doc.content ?? []) }
  isValid(fixed) → 返回 fixed
  否则 → textOnly(doc)：所有文字用空格连成一个段落；没有文字时是一个空段落

fixChildren(parentType, children):
  for child:
    未知节点类型 → 跳过
    父节点是行内内容（inlineContent）:
      子节点是行内 → 保留
      子节点是块   → 换成它的文字（collectText，非空时）
    子节点是行内（出现在块的位置）→ 攒进 inlineRun
    子节点是块:
      先把攒下的 inlineRun 包成一个 paragraph
      递归修它的 content；修完 isValid → 保留
      否则（如列表里没有列表项）→ 退化为一个只含其文字的 paragraph（文字为空则丢弃）
  结尾再把剩下的 inlineRun 包成 paragraph

collectText(node) = node.text ?? 子节点 collectText 后去空、用空格连接

例子：顶层的文字或页面链接包进段落，相邻的多个行内节点合进同一个段落；段落里套段落只留文字；引用里缺段落的列表项会被修好；timelineBoard 是合法的顶层块，原样保留。未知标记由 nodeFromJSON 自行处理，这里不管。
6.13 时间线看板块（TimelineBoard）
看板主体 components/Timeline.tsx 和条目相关的交互见 第 5 章，这里只说编辑器节点。
interface TimelineBoardOptions { pageId: string; onNotify: (message: string) => void }
const newBoardKey = () => Math.random().toString(36).slice(2, 10);

Node.create<TimelineBoardOptions>({
  name: "timelineBoard",            // BOARD_NODE，与后端 database::BOARD_NODE 相同
  group: "block", atom: true, selectable: true, draggable: true,
  addOptions: () => ({ pageId: "", onNotify: () => undefined }),
  addAttributes: () => ({ key: { default: null } }),
  parseHTML: () => [{ tag: "div[data-timeline-board]", getAttrs: () => ({ key: newBoardKey() }) }],
  renderHTML: () => ["div", { "data-timeline-board": "" }],
  renderText: () => "",
  renderMarkdown: () => "",
  addNodeView: () => ReactNodeViewRenderer(BoardView, { stopEvent: () => true }),
});

atom：看板是一个整块，没有可编辑的内容；可以被选中（选中时 .ProseMirror-selectednode 显示描边）、拖动，像其他块一样用 Backspace/Delete 或手柄菜单删除。
attrs.key：区分同一页面里多个看板的界面状态。BoardView 里 key = node.attrs.key || "main"，传给 Timeline 的 boardKey，界面状态按 ${pageId}.${boardKey} 存在本机浏览器里。HTML 解析时换新 key，避免两个看板共用状态。
stopEvent: () => true：看板里的所有 DOM 事件（点击、键盘、输入、拖动）都不交给 ProseMirror。否则点看板里的按钮会选中整个块，在看板的输入框里打字会进正文。副作用是不能从看板内部发起块拖拽，要用左侧手柄拖。
renderText、renderMarkdown 返回空串：看板只是子页面的一种显示方式，不产生文字，不进搜索，复制为文本、导出 Markdown 时都不占位置。后端 plain_text 不收集它，Markdown 导出对 timelineBoard 也输出空串。
pageId 为空时的占位：新建条目面板里的正文还没有对应的页面，没有子页面可列，显示 div.tl-pending"时间线看板：页面创建后显示它的子页面"和一个 ✕ 按钮（aria-label="移除看板"，调用 deleteNode）。页面创建后打开它就能看到看板。
pageId 非空：NodeViewWrapper.timeline-board[data-testid=timeline-board][contentEditable=false] 里渲染 <Timeline pageId boardKey onError={onNotify} onRemove={deleteNode} />。看板工具栏的"移除看板"就是 deleteNode，只从正文删掉这个块，子页面和它们的属性不受影响。
插入：斜杠菜单 timeline，插入看板加一个空段落。
版面：PageView 根据 onChange 里的 JSON 是否包含 "timelineBoard" 给页面加 wide 类；CSS 让 .ProseMirror > :not(.node-timelineBoard) 保持 724px 阅读宽度并居中，.node-timelineBoard（TipTap 给 NodeView 外层加的类）左边距 max(0px, calc((100% - 724px) / 2))，与正文左边对齐、右边延伸到页面边缘。
后端：保存时 has_board(content) 在任意层级找 type === "timelineBoard"（先按子串粗筛再解析），写入 page.has_board；见 第 4 章。
6.14 其他约定与样式
空文档占位：styles.css 里有 .editor .ProseMirror p.is-editor-empty:first-child::before { content: "输入 / 插入块" }，但 is-editor-empty 类只由 @tiptap/extensions 的 Placeholder 扩展添加，StarterKit 不含它，buildExtensions 也没有注册，所以这条样式目前不生效，空页面不显示提示。照搬时保持现状；要显示提示就在扩展列表里加 Placeholder（默认 emptyEditorClass: "is-editor-empty"）。
待办：ul[data-type="taskList"] 去掉列表符号，li 用 flex 把勾选框和内容并排，li[data-checked="true"] > div 变灰加删除线。
折叠块：[data-type="details"] 是 flex，左边的折叠按钮用 ::before 显示 ▸，.is-open 时显示 ▾；[data-type="detailsContent"] 默认 display: none，.is-open 时显示。persist: true 让展开状态存进 attrs.open，刷新后保持，也会触发一次保存。
斜杠菜单和页面链接菜单共用 .slash-menu、.slash-item、.slash-title、.slash-hint、.slash-empty 样式。
所有浮层"点外面关闭"：React 浮层（工具栏面板、手柄菜单、下拉）用 useDismiss，两个 Suggestion 菜单用 dismissOnOutside，都在 document 捕获阶段监听 pointerdown。NewRowPanel 的 Esc 处理会先检查 .slash-menu、.tb-panel、.select-pop 是否存在，存在时不关面板，让 Esc 先关里面那层。
6.15 测试覆盖（单元测试）
web/src/editor/*.test.ts 用 vitest，需要 DOM 的文件顶部写 // @vitest-environment happy-dom，直接 new Editor({ extensions: [...] }) 测命令。覆盖：filterSlashItems（中英文、拼音、前缀优先、id 唯一）；findPageMatch、filterPages、resolveTitle、cleanLabel、prefixAllowed、页面链接 Markdown 与 HTML 往返；MenuView 按键（循环、组合态放过、无候选不抢回车）与渲染（文本不解析标记、图标）；moveBlock/duplicateBlock/deleteBlock/convertBlock；checkImageFile、resolveSrc；stripTransient、normalizeLink；looksLikeMarkdown、sanitizeHtml（XSS、外链图片、页面链接）；repairDoc、loadContent。完整清单和端到端用例见 第 8 章。
6.16 与 PRD 不一致之处
以下按当前代码描述；重建时照代码实现，是否补齐由产品决定。
EDT-05 手柄菜单的"颜色"：PRD 写手柄菜单有"删除、复制、转换类型、颜色"，实现只有上移、下移、复制、转换为、删除，没有块颜色。颜色只能在文字工具栏里对选中文字设置。
6.6 节快捷键"上移/下移块 Cmd/Ctrl+Shift+↑/↓"：没有实现，编辑器没有注册这组快捷键，只能用手柄菜单的上移、下移或拖拽。
6.6 节快捷键"插入链接 Cmd/Ctrl+Shift+K"：没有实现，只能通过文字工具栏的"链接"按钮、粘贴或自动识别网址。
6.6 节第 2 条"斜杠菜单按基础/媒体/高级分组"：菜单是单一平铺列表，没有分组标题。
EDT-01"每种块可通过斜杠菜单创建并互相转换"：手柄菜单的"转换为"只有正文、标题 1-3、无序、有序、待办、引用、代码块，不能转成折叠块或分割线。
EDT-16"粘贴保留来自网页的结构"：HTML 清洗会丢掉待办列表（变成无序列表）、看板块、折叠块的展开状态、文字颜色和背景色、4-6 级标题和表格结构（见 6.11.3 节）。编辑器内复制粘贴同样经过清洗，所以在正文里复制粘贴待办会变成无序列表，复制一个看板再粘贴得不到看板，TimelineBoard.parseHTML 的换 key 逻辑在这条路径上不生效。手柄菜单的"复制"不经过 HTML，能复制看板，但副本沿用原来的 key，两个看板共用界面状态，与 DB-04"各自记住界面状态"不符。
EDT-08 / EDT-16 粘贴 Markdown 里的图片：编辑器内粘贴 Markdown 时 ![alt](…) 不会生成图片块（imageBlock 没有 Markdown 解析定义），本机附件地址的图片也只留下文字。服务端导入 Markdown 文件时会生成图片块。
EDT-12"同名页面显示所在路径"：路径对所有有上级的候选都显示，不只在同名时显示（比 PRD 宽松，不影响验收）。
空页面占位提示：PRD 没有直接要求，但样式表写了"输入 / 插入块"的占位规则；因为没注册 Placeholder 扩展，这个提示不会出现（见 6.14 节）。
第 7 章 桌面端
本章覆盖 crates/desktop 的全部内容：启动流程、端口选择、单实例、窗口状态的保存与恢复、原生菜单与网页命令的桥接、关闭前保存（Rust 侧 close.rs/main.rs 与网页侧 web/src/lib/closeGuard.ts）、外链与下载策略、Tauri 配置与能力白名单、macOS 打包脚本；服务本身的结构见 第 1 章，接口见 第 3 章，桌面相关测试见 第 8 章。
7.1 定位与约束
只支持 macOS 12+，不做 Windows 和 Linux 安装包。代码里保留了少量 #[cfg(not(target_os = "macos"))] 分支（非 macOS 菜单布局、explorer/xdg-open），只是为了能编译，不是发布目标。
桌面端是一个薄外壳：进程内启动与 pure-note-server 完全相同的 axum 服务（复用 pure_note_server crate），WebView 加载 http://127.0.0.1:<端口>。不定义任何 Tauri 命令，网页不调用 Tauri API（withGlobalTauri: false，能力只有 core:default）。
外壳与网页之间只有三处约定，全部挂在 window 上：
外壳注入 window.__PURE_NOTE_DESKTOP__ = true，网页据此切换快捷键。
外壳调用网页的 window.__pureNoteCommand(name) 触发菜单命令。
外壳调用 window.__pureNoteBeginClose() 并轮询 window.__pureNoteCloseResult 完成关闭前保存。
crates/desktop/src 的模块划分：main.rs 负责与窗口系统交互的部分；menu.rs、close.rs、policy.rs、window_state.rs 只放纯逻辑，方便单元测试。
7.2 依赖与构建
crates/desktop/Cargo.toml：tauri = "2"（无额外特性）、tauri-plugin-dialog = "2.9.0"、tauri-plugin-single-instance = "2.5.5"、tokio = { version = "1", features = ["rt-multi-thread", "net"] }、serde、serde_json、pure-note-core、pure-note-server；构建依赖 tauri-build = "2"；开发依赖 tempfile。build.rs 只有 tauri_build::build();。
编译桌面端前必须先 pnpm --dir web build，因为 pure-note-server 在编译期用 rust-embed 嵌入 web/dist。开发时 cargo run -p pure-note-desktop。
7.3 启动流程
入口 main()（crates/desktop/src/main.rs）：
tauri::Builder::default()
    .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| focus_main(app)))
    .plugin(tauri_plugin_dialog::init())
    .setup(|app| { /* 见下 */ })
    .on_menu_event(|app, event| { /* 见第 6 节 */ })
    .manage(Closing::default())
    .build(tauri::generate_context!())
    .expect("构建 Tauri 应用失败")
    .run(|app, event| { /* ExitRequested，见第 7 节 */ });

7.3.1 单实例
tauri_plugin_single_instance 必须第一个注册。第二个进程启动时，插件在这里把请求转给已在运行的进程后直接退出，不会走到 setup 去抢数据目录锁，也就不会起第二个服务。已运行进程的回调 focus_main(app) 对 main 窗口依次 unminimize()、show()、set_focus()。
单实例只覆盖"同一个桌面应用"。同一数据目录被 pure-note-server 占用的情况由数据目录锁处理，走启动失败对话框（7.3.3 节）。
7.3.2 setup：启动后端并建窗口
start_backend() 返回 (Backend, port)；失败走 3.3，setup 返回 Ok(())，不建窗口。
app.manage(backend)，后端随应用存活。
url = format!("http://127.0.0.1:{port}")。
读取并校验窗口状态：window_state::sanitize(window_state::load(&dir), &monitor_areas(app))（7.5 节）。
用 WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url)) 建窗口：
.title("pure-note")
.initialization_script("window.__PURE_NOTE_DESKTOP__ = true;")
.inner_size(saved.width, saved.height)、.min_inner_size(480.0, 400.0)
有位置时 .position(x, y)
.on_navigation、.on_download、.on_new_window（7.8 节）
saved.maximized 为真时 window.maximize()。
install_close_handler(&window)：拦截 WindowEvent::CloseRequested（7.7 节）。
app.set_menu(menu::build(app.handle())?)。
start_backend() 的步骤（与 pure-note-server 的 run 对应，顺序是约束）：
dir = data_dir()                        // PURE_NOTE_DATA，否则 $HOME/PureNote
Settings::load(&dir)?                   // 先校验 settings.json：非回环 host、损坏都在这里失败
lock = DataDirLock::acquire(&dir)?      // 0700 + .lock 独占锁
store = Arc::new(Store::open(dir/"pure-note.db")?)   // 迁移前备份、迁移、清理临时文件
runtime = tokio 多线程运行时，enable_all，线程名 "pure-note-server"
access = BrowserAccess::new(dir, store, DEFAULT_MAX_UPLOAD_BYTES)?   // 100MB
(stop, stop_rx) = watch::channel(false)
listeners = runtime.block_on(bind_loopback(0))?      // 127.0.0.1:随机 + 尽力 [::1]:同端口
port = listeners[0].local_addr()?.port()
state = AppState::new(store, port).with_access(access)   // 可写浏览器访问、可恢复备份
runtime.spawn(async {
    spawn_trash_cleanup(store); spawn_auto_backup(store, dir);
    serve_many(listeners, state, stop_rx.wait_for(true))
})
runtime.block_on(access.start_from_settings())   // 按设置恢复浏览器端口，失败只记原因

Backend 结构持有 _lock: DataDirLock、_runtime: tokio::runtime::Runtime、dir: PathBuf、store: Arc<Store>、access: Arc<BrowserAccess>、stop: watch::Sender<bool>。锁和运行时随 Backend 一起活到进程结束。
7.3.3 端口选择
窗口始终用内部随机端口：bind_loopback(0) 由系统分配，IPv6 回环尽力绑同一端口。窗口 URL 用 127.0.0.1 写法，导航策略也只认这个写法（7.8 节）。
每次启动端口都不同，所以浏览器 localStorage（按来源隔离）在桌面窗口里记不住东西。需要跨启动保留的界面偏好因此放在服务端：主题写进首页 <html data-pref>，侧边栏宽度存在库里（/api/v1/preferences/sidebar），窗口状态存在 window.json。
"本机浏览器访问"开启时，另在设置里的固定端口（默认 3210）上起一份服务，由 BrowserAccess 管理，那份 AppState 是只读的（见 第 1 章 4.4）。固定端口被占用不阻止应用启动，原因在设置页显示。
7.3.4 启动失败
fail_startup(app, &err)：用 policy::friendly_error(&err.to_string()) 生成说明，弹 MessageDialogKind::Error 对话框，标题 pure-note 无法启动，用户确认后 std::process::exit(1)。所有启动错误走同一个对话框。
friendly_error 按错误文本匹配（Core 的错误消息是中文，匹配依赖这些固定措辞）：
错误里包含
追加的说明
已被另一个 pure-note 进程占用
同一份数据同一时间只能被一个 pure-note 使用；先退出另一个（桌面应用或 pure-note-server）再打开
设置文件有误
按提示修正该文件，或删除它后重新打开（会恢复默认设置）
not a database、malformed、corrupt
改写为"数据库文件无法读取，可能已损坏"，建议先备份数据目录再从备份恢复
高于当前程序支持的版本
这份数据是更新版本创建的，请先升级程序
Permission denied、权限
没有权限访问数据目录；检查权限或用 PURE_NOTE_DATA 指定其他目录
其他
启动时出错：<原文>
7.4 数据目录
桌面端的数据目录函数 data_dir()：环境变量 PURE_NOTE_DATA，否则 $HOME/PureNote（与 pure-note-server 默认相同，没有 HOME 时退回当前目录下的 PureNote）。数据目录与 .app 分开存放，覆盖安装、删除应用都不动数据。桌面端额外写的文件只有 window.json。完整布局见 第 1 章 4.5。
7.5 窗口状态：window.json
实现在 crates/desktop/src/window_state.rs（纯逻辑）和 main.rs 的 monitor_areas、current_state、save_window_state。
7.5.1 文件格式
数据目录下的 window.json，serde_json::to_string_pretty 输出，单位是逻辑像素（物理像素除以显示器 scale_factor），换了缩放比例的显示器也能恢复成差不多的大小：
{
  "width": 1200.0,
  "height": 800.0,
  "x": 100.0,
  "y": 80.0,
  "maximized": false
}

pub struct WindowState { pub width: f64, pub height: f64,
                         pub x: Option<f64>, pub y: Option<f64>, pub maximized: bool }
pub struct Area { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }  // 显示器可用区域

常量：DEFAULT_WIDTH = 1200.0、DEFAULT_HEIGHT = 800.0、MIN_WIDTH = 480.0、MIN_HEIGHT = 400.0、MIN_VISIBLE = 120（私有）、FILE_NAME = "window.json"。默认值为 1200×800、无位置、不最大化。
7.5.2 读写
load(dir) -> Option<WindowState>：文件不存在、读不了、不是合法 JSON、字段类型不对都返回 None，当作没保存过。
save(dir, &state)：写 window.json.tmp 再 rename，崩溃不会留下半个文件。
merge(prev, current)：当前不是最大化就直接用当前值；最大化时当前的大小和位置是"铺满屏幕"的数值，不能存，沿用 prev 的普通大小和位置只把 maximized 记为真；没有 prev 时用默认大小加 maximized: true。这样取消最大化后能回到原来的普通大小。
7.5.3 恢复前的校验：sanitize(saved, areas)
读到的内容一律不可信（可能被手改、损坏、来自显示器配置不同的机器）。规则：
没有保存 → 默认值。
width 或 height 不是有限数，或绝对值 ≥ 1.0e6 → 整体回到默认值。
大小下限：width.max(480)、height.max(400)。
大小上限：不超过所有显示器里最宽、最高的那块的可用区域（areas 为空时不限）。外接显示器拔掉后不会留下比笔记本屏幕还大的窗口。
位置：x、y 都有、都是有限数、且窗口与某一个显示器的重叠区域宽和高都 ≥ 120 逻辑像素（visible_enough）才保留；否则丢掉位置只保留大小，由系统决定位置。负坐标的显示器（在主屏左边）正常参与判断。
areas 为空（取不到显示器信息）时只恢复大小，不恢复位置。
maximized 原样保留。
monitor_areas(app) 取 app.available_monitors() 每个显示器的 work_area()，按各自 scale_factor 换成逻辑像素。
7.5.4 什么时候写
只在退出流程里写一次（finish_exit 的第一步 save_window_state），不在移动、缩放时写：
取不到 Backend（启动失败）时不写。
窗口最小化时系统报告的大小和位置没有意义，不写。
current_state(w)：inner_size() 与 outer_position() 除以 scale_factor()，加上 is_maximized()。
与已保存的状态 merge 后 save，失败只打日志。
侧边栏宽度不在 window.json，由网页存到库里（第 5 章）。
7.6 原生菜单与命令桥接
7.6.1 菜单结构（crates/desktop/src/menu.rs 的 build）
菜单项 id 常量：NEW_PAGE = "new-page"、SEARCH = "search"、SETTINGS = "settings"、QUIT = "quit"。
菜单
项
实现
加速键
pure-note（应用菜单）
关于 pure-note
PredefinedMenuItem::about


设置…
MenuItem::with_id(SETTINGS)
CmdOrCtrl+,

隐藏 pure-note / 隐藏其他 / 全部显示
hide / hide_others / show_all
系统默认

退出 pure-note
MenuItem::with_id(QUIT)
CmdOrCtrl+Q
文件
新建页面
MenuItem::with_id(NEW_PAGE)
CmdOrCtrl+N

搜索…
MenuItem::with_id(SEARCH)
Cmd+K（只用 Command 键）
编辑
撤销、重做、剪切、复制、粘贴、全选
PredefinedMenuItem::undo/redo/cut/copy/paste/select_all
系统默认
窗口
最小化、缩放、关闭窗口
minimize / maximize / close_window
系统默认
各分组之间用 PredefinedMenuItem::separator。"退出"是自定义项而不是系统预置的 quit，这样它能走"先保存再退出"。macOS 必须有"编辑"菜单，否则系统不会把 Cmd+C/V/X/Z 交给 WebView。
非 macOS 分支（不发布）把设置和退出放进"文件"菜单，没有应用菜单。
7.6.2 菜单事件 → 网页命令
.on_menu_event(|app, event| {
    let id = event.id().as_ref();
    if id == menu::QUIT {
        match app.get_webview_window("main") { Some(w) => request_close(&w), None => app.exit(0) }
    } else if let Some(cmd) = menu::command_for(id) {
        if let Some(w) = app.get_webview_window("main") { let _ = w.eval(menu::command_script(cmd)); }
    }
})

command_for(id) -> Option<&'static str>：白名单映射，只有 new-page、search、settings 三个 id 返回同名命令；quit、系统预置项 id、大小写或空白不同的写法都返回 None。
command_script(cmd) 生成 window.__pureNoteCommand && window.__pureNoteCommand('<cmd>')。命令名只来自 command_for 的固定字符串，不拼接外部输入（测试检查命令名不含引号和反斜杠）。
7.6.3 网页侧（web/src/lib/commands.ts）
COMMANDS = ["new-page", "search", "settings"]，isCommand(v) 校验。
installCommandBridge()（main.tsx 渲染前调用）：window.__pureNoteCommand = (name) => runCommand(name, "menu")。
registerCommands(handlers)：App.tsx 注册 new-page（新建根级页面并跳到 /p/<id>?focus=title）、search（开关式切换搜索面板，因为桌面菜单的 Cmd+K 会拦截按键，网页收不到，再按一次要能关闭）、settings（打开设置页）。
runCommand(name, source)：不在白名单或没有处理函数返回 false；被 gate 挡下时返回 true（当作已处理）但不执行。
快捷键：
isDesktopShell()：window.__PURE_NOTE_DESKTOP__ === true。
isNewPageShortcut(e, desktop)：组合态（isComposing）不算；需要 metaKey 或 ctrlKey，不能带 shiftKey；键位按 e.code === "KeyN" 或 e.key.toLowerCase() === "n"（macOS 上 Option+N 产生 ˜，要靠 code 识别）；桌面端要求不带 Alt（Cmd/Ctrl+N），浏览器要求带 Alt（Cmd/Ctrl+Alt+N，因为 Cmd/Ctrl+N 属于浏览器）。按下后 runCommand("new-page", "key")。
isSearchShortcut(e)：只认 metaKey，不带 Ctrl、Alt、Shift，键位 KeyK 或 k；App.tsx 里经 gate("search", "key") 后切换搜索面板。
7.6.4 去重 gate
菜单加速键与网页里的 keydown 可能同时收到同一次按键：不挡的话"新建页面"会建两个页面，"搜索"会刚打开又关掉。
const GATE_MS = 300;
const lastRun = new Map<string, { at: number; source: "key" | "menu" }>();
export function gate(name, source, now = Date.now()): boolean {
  const last = lastRun.get(name);
  const dup = last && last.source !== source && now - last.at >= 0 && now - last.at < GATE_MS;
  if (dup) return false;          // 300ms 内另一个来源刚执行过：同一次操作的重复触发
  lastRun.set(name, { at: now, source });
  return true;
}

只在不同来源之间去重。同一来源的连续触发是用户真的操作了两次（快速连按两次 Cmd+K 要能打开再关闭），不能挡。resetGate() 供测试清空记录。
7.7 关闭前保存
目标（DSK-07）：关闭窗口、菜单"退出"、Dock 或系统的退出请求都先让网页把没保存的内容写完（包括正在进行的保存），成功后才记录窗口状态、停服务、合并数据库日志并退出；保存失败时问用户，绝不静默丢内容。
7.7.1 三个入口汇到 request_close
入口
代码
窗口关闭按钮、菜单"窗口 > 关闭窗口"、Cmd+W
install_close_handler：WindowEvent::CloseRequested { api } → api.prevent_close() → request_close(&w)
菜单"退出 pure-note"（Cmd+Q）
on_menu_event 的 QUIT 分支 → request_close(&w)
Dock 图标"退出"、系统关机等应用级退出
.run 回调里 RunEvent::ExitRequested { code: None, api } → api.prevent_exit() → request_close(&w)；code 为 Some 说明是外壳自己调用的 app.exit(0)，直接放行
request_close(window)：用 app.state::<Closing>()（AtomicBool）swap(true) 做闸门，已有流程在跑就直接返回，连点关闭或"菜单退出 + 窗口关闭"只会有一个流程。然后开新线程执行 save_before_close（它会阻塞等待网页结果和对话框，不能占用主线程/事件循环）：结果 Proceed → finish_exit；Stay → 把 Closing 置回 false，窗口保持打开。
7.7.2 外壳侧：save_before_close（main.rs）与 close.rs
close.rs 只放脚本常量和解析函数：
pub const BEGIN_SCRIPT: &str =
  "(typeof window.__pureNoteBeginClose === 'function') ? (window.__pureNoteBeginClose(), true) : false";
pub const RESULT_SCRIPT: &str =
  "window.__pureNoteCloseResult === undefined ? null : window.__pureNoteCloseResult";
pub enum CloseState { Pending, Done, Failed(String) }
pub fn parse_begin(raw: &str) -> bool;       // 只有去空白后等于 "true" 才算已开始
pub fn parse_result(raw: &str) -> CloseState;

parse_result 解析 eval_with_callback 回传的 JSON 文本：null → Pending；对象且 ok 为布尔 true → Done；对象且 ok 为 false → Failed(message)，message 缺失或为空时用 修改没能保存，最多保留 200 个字符；其余一切（{"ok":"true"}、{}、true、非法 JSON、undefined）→ Failed("无法读取保存结果")。原则是看不懂就当失败：宁可让用户多确认一次，也不在不确定时关掉窗口。
save_before_close 的流程：
eval(script) = window.eval_with_callback(script, cb) 后用 mpsc 等回调，最多 3 秒
begun = eval(BEGIN_SCRIPT)
  无回应（网页还在加载或已崩溃）       → Proceed（没有可保存的内容）
  parse_begin(begun) == false（无入口） → Proceed（比如停在错误页）
deadline = now + 12 秒
loop:
  match eval(RESULT_SCRIPT).map(parse_result):
    Done        → Proceed
    Failed(m)   → 失败原因 m
    Pending     → 继续
    无回应      → 失败原因 "窗口没有响应"
  超过 deadline → 失败原因 "保存超时"
  sleep 100ms
失败时弹 Warning 对话框：标题 "修改还没有保存"，正文 "<原因>。\n\n现在关闭会丢失没保存的修改。"
  按钮 OkCancelCustom("仍然关闭", "返回继续编辑")，blocking_show()
  仍然关闭 → Proceed；返回继续编辑 → Stay

7.7.3 网页侧：web/src/lib/closeGuard.ts
外壳只能通过执行脚本拿到同步返回值，拿不到 Promise 的结果，所以网页把"开始"和"读结果"拆成一个函数加一个全局变量。
export interface Flushable { readonly hasUnsaved: boolean; flush(): Promise<void>; }
export function registerSaver(s: Flushable): () => void;     // 登记，返回取消登记
export type CloseResult = { ok: true } | { ok: false; message: string };
export async function flushAll(timeoutMs = 8000): Promise<CloseResult>;
export function installCloseGuard(target: Window = window): void;

installCloseGuard 在 main.tsx 里最先调用（渲染之前），渲染前关闭窗口也找得到入口。它把 __pureNoteCloseResult 置为 null，并定义 __pureNoteBeginClose：先把结果置回 null，再 flushAll()，完成后写入结果；flushAll 抛错时写 { ok: false, message }。
flushAll：只处理 hasUnsaved 为真的保存器，Promise.allSettled 全部 flush()，与 8000ms 计时器赛跑。超时 → { ok: false, message: "保存超时，内容还没有写入" }。完成后再查一次 hasUnsaved，因为 flush() 返回不代表写成功（失败时内容仍在待保存里）：还有剩余 → { ok: false, message: "有 N 个页面的修改没能保存（服务没有响应，或页面处于冲突状态）" }；否则 { ok: true }。
登记的保存器：
每个打开的页面的 Autosaver（PageView.tsx 里 useEffect(() => registerSaver(saver), [saver])）。Autosaver.flush() 会等在途的保存结束，再保存在途期间新增的内容；处于冲突状态时直接返回，hasUnsaved 仍为真，于是关闭被拒绝。
侧边栏宽度的延迟写回（web/src/lib/store.ts 顶层的 registerSaver({ hasUnsaved: sidebarDirty || sidebarInflight !== null, flush })）。
超时配合：网页 8 秒内必定给出结果，外壳轮询上限 12 秒，单次 eval 等 3 秒。
7.7.4 finish_exit：退出
每一步失败只记日志，不阻止退出：
save_window_state(window)（第 5.4 节）。
backend.stop.send(true)：窗口端口的 serve_many 开始优雅关闭。
backend._runtime.block_on(backend.access.shutdown())：停浏览器端口，等在途请求最多 2 秒（STOP_GRACE）后强制中止；不改设置，下次启动按设置恢复。
sleep(200ms)，给窗口端口的在途请求收尾。
backend.store.checkpoint()：PRAGMA wal_checkpoint(TRUNCATE)，把 WAL 合并回 pure-note.db 并截断，数据目录里只剩一个完整的库文件，用户直接拷贝时不会漏掉 -wal。数据库正被占用时 try_lock 失败，跳过（返回 Ok(false)）。
app.exit(0)：带退出码，.run 回调放行。
7.8 导航、外链与下载策略
crates/desktop/src/policy.rs（纯函数）加 main.rs 里的三个回调。port 是窗口端口。
7.8.1 classify(url, port) -> Nav
pub enum Nav { Internal, External, Block }

情况
结果
http，host 恰为 127.0.0.1，端口（含默认端口推断）等于 port，且没有用户名和密码
Internal
同上但带了用户名或密码（http://user:pw@127.0.0.1:port/）
Block
其他 http、https、mailto（含 localhost:port、[::1]:port、127.0.0.1 的其他端口、https://127.0.0.1:port、http://127.0.0.1:port@evil.example/ 这种实际主机是 evil 的写法）
External
其他协议：file、javascript、data、blob、ftp、tauri、about、chrome 等
Block
只认 127.0.0.1 的原因：窗口地址就是这个写法，其他写法即使指向本机，也不是窗口自己的页面（可能是浏览器端口或别的程序），不能在窗口里加载。
7.8.2 三个回调
.on_navigation(|u| …)：Internal → 允许；External → open_external(u) 后拒绝（窗口本身不跳转）；Block → 拒绝。
.on_new_window(|u, _| …)：target="_blank" 和 window.open。External 时 open_external；一律返回 NewWindowResponse::Deny，应用里不开新窗口。
.on_download(|_, event| …)：DownloadEvent::Requested { url } 时返回 allow_download(&url, port)，其他下载事件返回 true。放行的下载由 WebView 保存到系统"下载"文件夹（重名时自动加序号）。
open_external(url)：macOS 上 std::process::Command::new("open").arg(url.as_str()).spawn()，参数直接传给系统命令，不经过 shell；失败只打日志。
7.8.3 allow_download(url, port) -> bool
先要求 classify == Internal，再看路径：
/api/v1/backup（整库备份）→ 允许。
/api/v1/pages/<id>/export，<id> 非空且不含 /（单页导出）→ 允许。
其余全部拒绝，包括 /api/v1/backup/、/api/v1/backup/restore、附件地址、其他端口、localhost 写法。避免页面内容诱导下载任意文件到用户电脑。
网页侧的下载用临时 <a download> 指向这两个地址（web/src/lib/transfer.ts 的 startDownload），浏览器和桌面窗口都流式保存。
7.9 Tauri 配置与能力
7.9.1 crates/desktop/tauri.conf.json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "pure-note",
  "identifier": "cn.sheincorp.pure-note",
  "build": {},
  "app": {
    "withGlobalTauri": false,
    "windows": [],
    "security": { "csp": "<与 guard::PAGE_CSP 完全相同>" }
  },
  "bundle": {
    "active": true,
    "targets": ["app", "dmg"],
    "icon": ["icons/32x32.png", "icons/128x128.png", "icons/128x128@2x.png", "icons/icon.icns"],
    "category": "Productivity",
    "shortDescription": "本地文档",
    "copyright": "© SHEIN",
    "macOS": { "minimumSystemVersion": "12.0", "signingIdentity": "-" }
  }
}

要点与原因：
windows: []：窗口在代码里创建，才能挂导航、下载、新窗口限制和初始化脚本。
build: {}：没有 frontendDist/devUrl，前端由内嵌服务提供，不走 Tauri 的资源协议。
不写 version：取 crate 版本（根 Cargo.toml），避免两处不一致。
CSP 写在这里只是为了与服务端保持一致；对 http 页面真正生效的是服务端响应头（第 1 章 8.5）。
signingIdentity: "-"：没有 Developer ID 前用 ad-hoc 签名整个 .app，保证包签名完整。
不保留任何 Windows 打包配置（bundle.windows 不存在）。
7.9.2 crates/desktop/capabilities/default.json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "最小权限：主窗口只允许核心事件，不开放文件系统、shell 等能力",
  "windows": ["main"],
  "permissions": ["core:default"]
}

不加 remote 字段：窗口加载的是 http 页面，不给远程页面开放任何 IPC。gen/ 目录由 Tauri 构建生成，不提交。
7.9.3 守护这些配置的测试（policy.rs）
capabilities_grant_only_core_default：权限恰为 ["core:default"]，窗口恰为 ["main"]，没有 remote。
config_has_strict_csp_and_no_default_window：CSP 含 default-src 'self'、connect-src 'self'，不含 unsafe-eval、http:、https:；规范化空白后等于 pure_note_server::guard::PAGE_CSP；app.windows 为空数组。
bundle_config_matches_release_requirements：没有 version；targets 恰为 ["app", "dmg"]；没有 bundle.windows；minimumSystemVersion == "12.0"；signingIdentity == "-"；图标列表含 .icns 且每个文件都存在。
release_profile_keeps_installer_small_and_unwinds：根 Cargo.toml 的 [profile.release] 有 strip = true、lto = true，没有 panic = "abort"。
其余：classify、allow_download、friendly_error（policy）、command_for/command_script（menu）、parse_result/parse_begin（close）、merge/sanitize/读写（window_state）的单元测试。端到端见 第 8 章 的 web/e2e/desktop.mjs 与 web/e2e/access.mjs。
7.10 打包与发布：scripts/release-macos.sh
一条命令产出 macOS 发布物，set -euo pipefail，在仓库根执行，PATH 前置 $HOME/.cargo/bin。
版本：sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1，即 [workspace.package] 的 version。输出目录 OUT=target/release-artifacts，体积上限 LIMIT_MB=20。
工具：确保 rustup 已装 aarch64-apple-darwin 和 x86_64-apple-darwin 两个目标；没有 cargo-tauri 时 cargo install tauri-cli --version "^2" --locked。
前端：pnpm --dir web install --frozen-lockfile，pnpm --dir web build。
桌面端：在 crates/desktop 下 cargo tauri build --target universal-apple-darwin --bundles app,dmg。产物 target/universal-apple-darwin/release/bundle/dmg/pure-note_<版本>_universal.dmg（.app 在同级 bundle/macos/pure-note.app）。Tauri 按 signingIdentity: "-" 做 ad-hoc 签名。
纯服务：对两个目标各 cargo build --release -p pure-note-server --target <t>，在临时目录 pure-note-server_<版本>_macos-universal/ 里 lipo -create 合成通用二进制，codesign --force --sign - ad-hoc 签名，写一份 README.txt（用法、默认数据目录 ~/PureNote 与端口 3210、无认证提示、单进程限制、xattr -d com.apple.quarantine 说明），tar -czf 打包。临时目录由 trap … EXIT 清理。
汇总：清空并重建 target/release-artifacts/，放入 pure-note_<版本>_universal.dmg、pure-note-server_<版本>_macos-universal.tar.gz，在目录内 shasum -a 256 ./*.dmg ./*.tar.gz > SHA256SUMS。
体积检查：stat -f %z 取 dmg 字节数，超过 20 × 1024 × 1024 打印 安装包 … 超过 20MB 上限（PRD DSK-09） 并 exit 1。实测 dmg 约 10MB。
体积依赖根 Cargo.toml 的 [profile.release]（strip、lto、codegen-units = 1，见 第 1 章 2.1）。
签名现状：只有 ad-hoc 签名，没有 Developer ID 和公证，Gatekeeper 会拦截下载来的文件。首次打开需要右键"打开"，或执行 xattr -dr com.apple.quarantine /Applications/pure-note.app（服务二进制用 xattr -d com.apple.quarantine ./pure-note-server）。有证书后把 signingIdentity 换成证书名并加公证步骤即可。
本地自用安装：运行脚本后，把 target/universal-apple-darwin/release/bundle/macos/pure-note.app 复制到 /Applications/（替换前先退出正在运行的应用）。数据目录与应用分开，替换应用不影响数据。
7.11 实现检查清单
按这个顺序实现，每一步都有对应的单元测试可先写：
window_state.rs：结构、常量、load/save/merge/sanitize。
policy.rs：Nav、classify、allow_download、friendly_error，以及三条配置一致性测试。
menu.rs：id 常量、command_for、command_script、build。
close.rs：两段脚本与 parse_result、parse_begin。
main.rs：Backend、Closing、data_dir、start_backend、open_external、monitor_areas、current_state、save_window_state、install_close_handler、request_close、save_before_close、finish_exit、focus_main、fail_startup、main。
网页侧：commands.ts（含 gate）、closeGuard.ts，并在 main.tsx 里先 installCloseGuard()、installCommandBridge() 再渲染；App.tsx 注册三个命令和两个快捷键；PageView.tsx 与 store.ts 登记保存器。
tauri.conf.json、capabilities/default.json、icons/、build.rs。
scripts/release-macos.sh。
第 8 章 测试策略与验收清单
本章覆盖重建后必须通过的全部检查：质量门槛命令、各层测试的分工与写法、Rust 测试（391 项）、前端单测（373 项）、16 个端到端套件（324 项）、性能指标和 e2e 覆盖不到的手工验收点。接口细节见 第 3 章，前端结构与 data-testid 的出处见 第 5 章，编辑器见 第 6 章，桌面外壳见 第 7 章，实现顺序见 第 9 章。
验收的判定标准：第 3、4、5 节列出的每一项都存在且通过，8.6 节每项不超过上限，8.1 节的命令全部零 warning。测试名、检查项标题、端口号都照抄原项目，重建时不要改名，方便逐条对照。
8.1 质量门槛与命令
8.1.1 静态检查与单元测试
提交前全部通过，零 warning（warning 也算失败）：
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir web lint        # = eslint . --max-warnings 0
pnpm --dir web typecheck   # = tsc --noEmit（strict）
pnpm --dir web test        # = vitest run

rust-toolchain.toml：channel = "stable"，components = ["clippy", "rustfmt"]。
根 Cargo.toml 的 [workspace.lints]：rust.unsafe_code = "forbid"，clippy.all = { level = "warn", priority = -1 }，各 crate 用 [lints] workspace = true 继承。配合 -D warnings，clippy 的任何 warning 都会让检查失败。
cargo test --workspace 之前必须先有 web/dist（服务通过 rust-embed 内嵌前端，serves_spa_index_and_falls_back 等测试依赖它），所以顺序是先 pnpm --dir web install && pnpm --dir web build。
eslint 配置（web/eslint.config.js）：@eslint/js recommended + typescript-eslint recommended + eslint-plugin-react-hooks recommended；忽略 dist 和生成的 src/api/schema.d.ts；e2e/**/*.mjs、perf/**/*.mjs 同时启用 Node 和浏览器全局变量（page.evaluate 回调跑在浏览器里）；public/**/*.js 按浏览器 script 检查。
vitest 要拿机器可读的结果时输出 JSON：
pnpm --dir web exec vitest run --reporter=json --outputFile=/tmp/vitest.json
python3 -c "import json;d=json.load(open('/tmp/vitest.json'));print(d['numTotalTests'],d['numPassedTests'],d['numFailedTests'])"
# 期望：373 373 0（28 个测试文件）

Rust 测试数可用 cargo test --workspace 2>&1 | grep -E '^test result' 累加，期望合计 391 项通过（不含 doc-test）。
8.1.2 OpenAPI 与前端类型一致
pnpm --dir web gen:api     # cargo run -p pure-note-server -- --print-openapi → openapi/openapi.json → web/src/api/schema.d.ts
git diff --exit-code openapi web/src/api/schema.d.ts

生成结果必须已提交，diff 为空。CI（.github/workflows/ci.yml）分 web、rust、api-types 三个 job 跑 1.1 和 1.2 的命令；e2e、性能、发布脚本不在 CI 里，在 macOS 本机跑。
8.1.3 端到端（e2e）
前置条件：
构建：pnpm --dir web build，再 cargo build -p pure-note-server -p pure-note-desktop（debug 构建，二进制在 target/debug/）。前端改了必须重新 build 两步，服务内嵌的是 build 时的 web/dist。
本机 Chrome，默认路径 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome，由 playwright-core 以 headless 启动（不下载浏览器）。
命令行工具：sqlite3（crash、settings）、python3 与 zip（io、security 造测试文件）、lsof（access、desktop 找桌面进程的监听端口）、osascript 与 swift（desktop 点菜单、读窗口位置）。desktop 套件通过 System Events 点原生菜单，运行它的终端需要 macOS 辅助功能权限。
access 与 desktop 套件运行时不能有正在运行的 pure-note 桌面应用（包括 /Applications/pure-note.app）。桌面端注册了 tauri_plugin_single_instance，标识为 cn.sheincorp.pure-note，测试启动的第二个桌面进程会把请求转给已有实例后直接退出，测试就连不上自己的进程。这两个套件之间也要串行跑。
运行（在仓库根目录）：
node web/e2e/m1.mjs   # 其余套件同理，见第 5 节

每个套件自己启动被测进程，结束后清理：
浏览器套件：mkdtempSync(join(tmpdir(), "pn-e2e-…-")) 建临时数据目录，spawn(PN_BIN, ["--data", dir, "--port", PORT]) 启动服务（m2 另加 --max-upload-mb 1，security 加 --max-upload-mb 2），轮询 GET /api/v1/health 最多 50×100ms 等就绪，结束时杀进程并 rmSync 临时目录。
access、desktop：spawn(PN_DESKTOP, [], { env: { ...process.env, PURE_NOTE_DATA: dir } }) 启动真实桌面进程（会短暂弹出窗口），用 lsof -nP -a -p <pid> -iTCP -sTCP:LISTEN 找到窗口的随机内部端口。desktop 在非 macOS 上直接打印"跳过：只支持 macOS"并以 0 退出。
io、settings 启动前先探测端口，已被占用就报错退出（提示用 PN_PORT 换端口）。
环境变量：
变量
作用
默认
PN_BIN
服务二进制
target/debug/pure-note-server（perf 为 target/release/pure-note-server）
PN_DESKTOP
桌面二进制（access、desktop）
target/debug/pure-note-desktop
CHROME_PATH
Chrome 可执行文件
见上
PN_PORT
覆盖套件的默认端口（access、desktop 不用固定端口）
见 8.5 节
PN_VERBOSE
失败时打印 12 行错误信息而不是 1 行（timeline、popups 支持）
未设置
输出：每项打印 PASS  <标题> 或 FAIL  <标题> 加一行原因，最后打印 全部 N 项通过 或 x/N 项失败，退出码 0 / 1。除 crash、security 外，套件主体包在 try 里，中途异常会打印 e2e 中断： 并记一项失败。部分套件会把截图写到 /tmp/pure-note-*.png 供人工查看（m1、m2、search、links、theme、conflict），截图不参与判定。
各浏览器套件端口不同，理论上可以并行，但 crash 会 SIGKILL 服务、security 会建 600MB 的 zip，建议串行跑，避免机器负载影响时间相关的断言。
8.1.4 性能与搜索基准
cargo build --release -p pure-note-server && node web/perf/perf.mjs [--pages 1000] [--search-pages 10000]
cargo run --release -p pure-note-core --example search_bench

perf 固定用端口 3261，约 30 秒，指标见 8.6 节，任一项超限退出码为 1。search_bench（crates/core/examples/search_bench.rs）直接调用 Store，写入 1 万页、每页约 1 万字的随机汉字（每 500 页插入一句"这里有一段独特的文档客户端设计说明"），打印写入耗时、库大小和每个查询的命中数与耗时，不做阈值判定，约 1 分钟、生成约 1.5GB 临时库。
8.1.5 发布检查
./scripts/release-macos.sh

脚本按顺序：补装 aarch64-apple-darwin、x86_64-apple-darwin 目标和 tauri-cli ^2；pnpm --dir web install --frozen-lockfile && pnpm --dir web build；在 crates/desktop 下 cargo tauri build --target universal-apple-darwin --bundles app,dmg；分别构建两个架构的 pure-note-server 再 lipo -create 合并、codesign --force --sign -；产物放进 target/release-artifacts/ 并生成 SHA256SUMS。dmg 超过 20MB（LIMIT_MB=20，PRD DSK-09）时报错退出。 原项目实测 dmg 约 10MB，服务 tar.gz 约 7MB。
体积依赖根 Cargo.toml 的 [profile.release]：strip = true、lto = true、codegen-units = 1，panic 保持默认 unwind。这些配置和打包配置由 crates/desktop/src/policy.rs 的 bundle_config_matches_release_requirements、release_profile_keeps_installer_small_and_unwinds 两个测试守住。
8.2 各层职责与写法约定
8.2.1 分工
层
位置
负责
不负责
Rust 单元测试
crates/*/src/** 的 #[cfg(test)] mod tests
core 的存储、迁移、排序键、分词与摘要、Markdown 转换、导入导出、备份恢复、附件清理、设置文件；desktop 的纯逻辑（导航策略、窗口状态、关闭结果解析、菜单映射）与配置文件一致性；server 的 Host 校验、主题注入
真实 HTTP
Rust 集成测试
crates/server/tests/*.rs
全部 /api/v1 接口的状态码、错误体、Host/Origin/自定义头防护、安全响应头、SSE、导入导出与备份接口、自动备份调度、本机浏览器访问的监听器生命周期
界面
前端单测
web/src/**/*.test.ts（vitest）
不依赖真实浏览器的逻辑：自动保存状态机、搜索防抖、事件流解析与重连、主题解析、草稿、差异对比、树操作计算、时间线日期计算、粘贴清洗、页面链接、文档修复
布局、真实输入法、网络
e2e
web/e2e/*.mjs（Playwright + 真实 Chrome + 真实服务/桌面进程）
用户可见的主流程、跨窗口同步、冲突、断网与崩溃、导入导出、安全攻击请求、桌面菜单与窗口状态
逐个边界值（交给单测）
性能
web/perf/perf.mjs
PRD 第 8 节的量化指标
功能正确性
8.2.2 Rust 测试写法
测试名用英文蛇形句子描述行为（例如 stale_version_is_rejected_without_writing），一条测试一个行为。
core：Store::open_in_memory() 或 tempfile::tempdir() 下的真实文件库；涉及进程锁、附件目录、备份文件时用临时目录。
server 接口测试（api.rs、events.rs、transfer.rs、auto_backup.rs）不开端口：build_router(AppState::new(Arc::new(Store::open_in_memory().unwrap()), 3210))，用 tower::ServiceExt::oneshot 发请求，请求头带 Host: localhost:3210 和 Origin: http://localhost:3210，写请求带 Content-Type: application/json，响应体用 http_body_util::BodyExt 收集后按 JSON 解析。需要附件目录或设置文件时改用 tempdir 里的 Store::open。
access.rs 用真实 socket（bind_loopback、serve_many、BrowserAccess），自己拼原始 HTTP 请求，验证监听地址、端口占用、开关和 keep-alive 连接下的释放。
server 的 dev-dependencies：http-body-util、rusqlite（只用来把附件上传时间改到几天前）、tempfile、zip。
8.2.3 前端单测写法
默认环境 node（vite.config.ts 的 test.environment）。需要 DOM 的文件第一行写 // @vitest-environment happy-dom：editor/PageLink.test.ts、editor/blockOps.test.ts、editor/pageMenu.test.ts、editor/paste.test.ts、editor/repair.test.ts、lib/theme.test.ts。
定时器不用 vi.useFakeTimers：被测模块（如 Autosaver、Searcher、事件订阅）接受注入的 setTimer/clearTimer/now，测试里用手写的可推进假时钟。
node 环境没有 localStorage，drafts.test.ts 等用最小的内存实现挂到 globalThis。
网络用 vi.fn 模拟的 API 函数，按需返回 ConflictError、NetworkError。
标题用中文写清楚行为和原因，describe 按被测函数或场景分组。theme.test.ts 里有两组循环生成的用例（见 4 节），所以源码里 345 个 it(，实际运行 373 项。
8.2.4 e2e 写法
每个套件是独立的 Node ESM 脚本，结构相同：
const results = [];
async function check(name, fn) {
  try { await fn(); results.push(true); console.log(`PASS  ${name}`); }
  catch (e) { results.push(false); console.log(`FAIL  ${name}\n      ${String(e.message ?? e).split("\n")[0]}`); }
}
const assert = (cond, msg) => { if (!cond) throw new Error(msg); };
const api = async (path, init) => {
  const r = await fetch(`${BASE}/api/v1${path}`, { ...init, headers: { "Content-Type": "application/json", Origin: BASE, ...init?.headers } });
  return r.status === 204 ? null : r.json();
};

检查项按顺序执行、共享同一个浏览器页面和数据，前一项的结果是后一项的前提。check 只捕获异常，不中断后续项。
数据准备尽量走接口（api("/pages", { method: "POST", ... })），断言既看界面也看接口返回（例如保存后 GET /pages/{id} 检查 content）。
等待保存：page.waitForFunction(() => document.querySelector("[data-testid=save-status]")?.textContent === "已保存", null, { timeout: 8000 })。状态文字固定为：已保存、未保存、保存中…、网络不通，内容已暂存在本机，恢复后自动保存、页面已在别处修改、保存失败。不要用固定 sleep 代替。
错误收集：监听 pageerror、console（type 为 error）和 response（状态 ≥ 400），按套件放过预期内的状态（如冲突用例的 409、访问已删除页面的 404、上传超限的 413/415），最后一项"全程没有控制台错误"统一断言。m2 还用 page.route("**/*") 拦截并记录所有发往本机以外的请求。
自绘下拉（状态、图标分类、代码语言，都不是 <select>）：点按钮（[data-testid=prop-status]、[data-testid=icon-category]、[data-testid=code-lang]），等列表（…-list）出现，点 [data-testid=prop-status-list] [data-value="done"] 这样的选项，再等列表 detached。选项是 [role=option]，当前项 aria-selected="true"，按钮上的当前值在 data-value 属性里。键盘：聚焦按钮后 ↓ 打开并移动、回车选中、Esc 只收起列表。
日期选择：点日期按钮，等 [data-testid=<按钮>-calendar]，用 cal-prev/cal-next 翻到目标月（标题 cal-title 里取年月数字），点 .calendar-day[data-day="YYYY-MM-DD"]；清除点 cal-clear。
输入法组合态：ctx.newCDPSession(page) 后发 Input.imeSetComposition 模拟组合中，再发 Input.insertText 提交。
断网：ctx.setOffline(true/false)。粘贴：在 .ProseMirror 上 dispatchEvent(new ClipboardEvent("paste", { clipboardData }))；读写剪贴板的套件在 context 上授予 clipboard-read、clipboard-write。主题：newContext({ colorScheme }) 和 page.emulateMedia({ colorScheme })。
窄屏：新开 viewport: { width: 375, ... } 的 context，检查 document.documentElement.scrollWidth <= innerWidth 一类的不溢出条件。
XSS 断言：注入的脚本写 window.__xss / window.__pwned，断言它们仍是 undefined。
桌面网页侧：Chrome 打开桌面进程的内部端口，addInitScript(() => window.__PURE_NOTE_DESKTOP__ = true) 模拟桌面外壳，调用 window.__pureNoteCommand(name)（白名单 new-page、search、settings，未知命令返回 false）、window.__pureNoteBeginClose()，再读 window.__pureNoteCloseResult（{ ok: true } 或 { ok: false, message }）。
选择器优先用 data-testid，其次是稳定的类名（.ProseMirror、.sidebar、.sidebar-resize、.side-scroll、.crumbs、.slash-item、.calendar-day、.tl-group-head 等）和 [role=treeitem]（行上带 data-title）。
e2e 用到的 data-testid（重建时这些名字必须存在，含义见 第 5 章）：
empty-state create-first new-root title-input editor save-status row-<id> row-props page-menu menu-up menu-outdent menu-export menu-import page-icon icon-picker icon-search icon-grid icon-count icon-random icon-remove icon-category icon-category-list page-cover cover-add cover-change cover-remove crumbs-more crumbs-menu not-found deleted-banner updated-banner updated-refresh trash-<id> trash-empty confirm-purge open-search search-palette search-input search-results search-item search-empty search-title-text slash-menu page-link tb-bold tb-color tb-link color-panel link-panel block-handle handle-menu convert-h1 delete-block code-block code-lang code-lang-list image-block image-pending conflict-banner conflict-view conflict-copy conflict-discard conflict-overwrite conflict-confirm conflict-confirm-yes conflict-compare conflict-diff conflict-title-diff theme-switch theme-light theme-dark theme-system open-settings settings-dialog open-access access-panel access-toggle access-port access-status access-url access-copy access-error access-warning access-unavailable autobackup-enabled autobackup-interval autobackup-keep autobackup-save autobackup-saved autobackup-error autobackup-now autobackup-summary cleanup-check cleanup-summary cleanup-start cleanup-confirm-text cleanup-confirm cleanup-cancel cleanup-done open-data data-dialog data-close import-open import-input import-result import-notes import-error backup-download backup-started restore-input restore-go restore-confirm restore-cancel restore-done restore-error timeline-board tl-group-<status> tl-count tl-row tl-bar tl-nodate tl-jump-before tl-jump-after tl-today tl-today-line tl-prev tl-next tl-scale-week tl-scale-month tl-scale-quarter tl-scale-year tl-list-toggle tl-add tl-add-<status> tl-add-done tl-remove new-row new-row-title new-row-icon new-row-editor new-row-create new-row-cancel prop-status prop-status-list prop-start prop-end prop-start-calendar prop-end-calendar props-add cal-title cal-prev cal-next cal-clear peek peek-open
tl-group-<key>、tl-add-<key> 的 key 是状态值 todo、doing、done，无状态组为 __none。db-on（旧的"转为时间线"按钮）在 timeline 套件里被断言为不存在，重建时不要实现它。
8.3 Rust 测试清单
合计 391 项（#[test] 与 #[tokio::test]），按文件列出。标题括号里是测试数，下一行是覆盖点，再下一行是全部测试名。src 内的测试在文件末尾的 #[cfg(test)] mod tests 里。
crates/core/src/attachment.rs（7）
按文件头识别图片类型（拒绝 SVG/HTML）、sha256 哈希格式与防穿越、原子写入与修复残缺文件、文件名清洗。
sniffs_supported_images、rejects_svg_html_and_garbage、hash_is_sha256_hex、hash_validation_blocks_traversal、write_blob_is_atomic_and_idempotent、write_blob_repairs_truncated_file、filename_is_sanitized
crates/core/src/backup.rs（37）
整库备份与恢复（清单、数据库、附件）、坏包/篡改/新版本/恶意清单的拒绝、旧 schema 恢复后升级、备份与恢复互斥、临时文件清理、自动备份命名/保留份数/到期判断、迁移前备份。
timestamps_are_correct_utc、backup_then_restore_into_an_empty_library_gives_back_everything、restore_replaces_the_current_content_and_backs_it_up_first、the_connection_keeps_working_after_restore、restore_works_while_other_threads_keep_writing、backup_does_not_block_or_corrupt_a_busy_library、missing_attachment_files_are_counted_not_fatal、rejects_files_that_are_not_backups、rejects_truncated_and_corrupted_packages、rejects_a_tampered_attachment、rejects_a_package_with_a_missing_attachment_or_database、rejects_a_corrupt_or_foreign_database、rejects_backups_from_a_newer_version、rejects_a_hostile_manifest、entry_names_never_decide_where_files_land、attachment_entries_with_the_wrong_directory_or_shard_are_not_accepted、restoring_an_older_schema_upgrades_it、a_snapshot_that_cannot_be_upgraded_is_rejected_before_anything_is_touched、a_current_version_snapshot_must_have_every_current_table、only_one_backup_or_restore_runs_at_a_time、download_has_no_path_left_on_disk_and_is_a_valid_backup、a_failed_backup_leaves_no_partial_file、leftovers_from_a_crash_are_cleaned_on_open_and_nothing_else_is_touched、scratch_files_live_in_the_data_dir_and_vanish_when_dropped、stamps_round_trip_through_parse、only_well_formed_auto_names_are_recognised、auto_backup_writes_a_restorable_file_in_backups、auto_backup_keeps_only_the_newest_n_and_leaves_other_files_alone、auto_backup_never_deletes_the_file_it_just_wrote_even_with_keep_one、a_failed_auto_backup_does_not_delete_old_ones、symlinks_and_directories_named_like_auto_backups_are_not_touched、due_when_there_is_no_backup_or_the_interval_has_passed、manual_and_before_restore_backups_do_not_count_for_the_schedule、opening_an_older_database_backs_it_up_before_migrating、no_migration_backup_for_new_current_or_newer_databases、if_the_pre_migration_backup_fails_the_database_is_left_untouched、restore_keeps_extra_attachment_files_instead_of_deleting_them
crates/core/src/cleanup.rs（16）
未使用附件的识别与清理：引用提取、回收站与封面/图标算引用、24 小时宽限期、孤儿文件、与备份/恢复/导入互斥、上传与清理竞争。
extract_refs_finds_exact_64_hex_and_ignores_the_rest、referenced_attachments_are_kept_unreferenced_old_ones_are_removed、pages_in_the_trash_still_count_as_references、cover_and_icon_references_count_too、removing_the_reference_makes_the_attachment_unused、grace_period_protects_recent_uploads_boundaries_included、uploading_the_same_image_again_renews_its_grace_period、orphan_files_are_removed_only_when_old_and_well_formed、a_referenced_file_without_a_record_is_never_removed、a_record_whose_file_is_already_gone_is_cleaned_without_error、remove_recomputes_instead_of_trusting_an_earlier_preview、cleanup_is_exclusive_with_backup_and_restore、upload_and_cleanup_racing_never_leave_a_successful_upload_without_its_file、import_holds_the_same_exclusion_so_cleanup_cannot_delete_its_new_files、without_an_attachment_dir_cleanup_reports_it、imported_records_that_already_exist_get_a_fresh_timestamp
crates/core/src/database.rs（4）
时间线看板的属性（状态与日期）校验与规范化、在正文任意深度找到看板块、插入看板保留原内容。
dates_must_be_real_calendar_days、props_are_normalized_and_validated、board_is_found_at_any_depth、prepend_board_keeps_existing_content
crates/core/src/feed.rs（7）
变更广播：顺序与递增 seq、订阅者上限与释放、慢订阅者收到 lagged、事件序列化不带正文。
subscribers_receive_changes_in_order_with_increasing_seq、publishing_without_subscribers_is_harmless、every_subscriber_gets_every_change、subscriber_count_is_capped_and_released_on_drop、a_slow_subscriber_is_told_it_lagged_instead_of_blocking_writers、reset_serializes_as_its_own_kind、serializes_without_page_content_and_with_flat_fields
crates/core/src/lock.rs（2）
数据目录进程锁、目录权限 0700。
data_dir_is_made_private_to_the_owner、second_lock_on_same_dir_fails_until_released
crates/core/src/markdown/export.rs（20）
编辑器文档 → Markdown：标记合并、列表嵌套、任务、代码围栏防注入、折叠块与提示块、图片包内路径、页面链接内部协议、转义。
timeline_board_takes_no_space、title_becomes_a_first_level_heading、basic_marks、adjacent_marks_share_one_pair_of_delimiters_and_whitespace_moves_outside、link_wraps_other_marks、colours_are_dropped_but_text_stays、headings_clamp_and_lists_nest、two_lists_of_the_same_kind_in_a_row_stay_separate、task_items_use_checkboxes、quote_rule_and_code、hostile_code_language_cannot_break_the_fence、details_and_callout_content_survive、images_use_the_package_path_and_missing_ones_leave_a_note、page_links_use_the_internal_scheme_and_invalid_ids_become_text、hard_breaks_use_a_trailing_backslash_and_trailing_ones_are_dropped、text_that_looks_like_markdown_is_escaped、heading_with_trailing_hash_keeps_it、inline_code_with_backticks_and_empty_blocks、unknown_blocks_keep_their_text、empty_document_is_just_a_newline
crates/core/src/markdown/import.rs（27）
Markdown → 编辑器文档：标题取 H1、标记、列表、代码、安全链接协议、图片回调、details 转折叠块、HTML/脚本丢弃、表格、深层嵌套与超长输入、往返一致。
links_to_imported_markdown_become_page_links、standalone_links_are_child_pages_in_order、leading_h1_is_the_title_and_leaves_the_body、marks_become_editor_marks、nested_marks_and_adjacent_text_merge、headings_clamp_to_level_three_with_a_note、lists_nest_and_items_start_with_a_paragraph、task_lists、quote_rule_and_code_block、unsafe_code_language_is_dropped、only_safe_link_schemes_survive、page_links_need_an_existing_target、images_resolve_through_the_callback、image_inside_a_paragraph_splits_it_into_blocks、details_html_becomes_a_toggle、details_without_a_closing_tag_still_closes_at_the_end、stray_closing_tag_is_ignored、script_and_other_html_never_reach_the_document、tables_become_rows_of_text、front_matter_is_ignored、soft_breaks_join_and_hard_breaks_stay、empty_and_whitespace_input、deep_nesting_is_flattened_not_overflowed、long_input_does_not_blow_up、export_then_import_keeps_every_supported_block、special_characters_survive_a_round_trip、two_adjacent_lists_stay_two_lists
crates/core/src/markdown/mod.rs（4）
页面 id 格式、纯文本提取规则、图片哈希收集、安全文件名。
page_id_must_be_lowercase_uuid、plain_text_matches_the_editor_convention、image_hashes_are_unique_valid_and_ordered、file_stems_are_safe_everywhere
crates/core/src/schema.rs（3）
版本化迁移：v1 升级保留数据与搜索、v4 时间线页补看板块、迁移幂等。
upgrades_v1_database_keeping_data_and_search、v4_timeline_pages_get_a_board_block、migrate_is_idempotent
crates/core/src/settings.rs（16）
settings.json：默认值、原子保存、部分字段补默认、拒绝非回环地址与特权端口、损坏文件报错、自动备份取值范围、并发更新不丢字段。
missing_file_gives_defaults、save_then_load_round_trips、save_leaves_no_temp_file_and_replaces_old_content、partial_file_fills_in_defaults、unknown_fields_are_ignored、non_loopback_host_refuses_to_start、loopback_host_is_accepted、unreadable_file_is_an_error_not_silent_defaults、corrupt_file_is_an_error_not_silent_defaults、privileged_or_zero_port_is_rejected、auto_backup_defaults_to_daily_keeping_seven、auto_backup_values_are_range_checked_on_load_and_save、update_changes_one_field_and_keeps_the_others、update_with_invalid_values_leaves_the_file_unchanged、concurrent_updates_of_different_fields_do_not_lose_each_other、save_refuses_invalid_settings
crates/core/src/snippet.rs（15）
搜索摘要与高亮：分词一致、中文连续短语、ASCII 前缀、居中截取与省略号、多字节边界、高亮合并。
terms_follow_tokenizer_rules、highlights_cjk_phrase_only_when_contiguous、ascii_is_case_insensitive_prefix_at_word_start、mixed_cjk_and_ascii、snippet_is_centered_with_ellipsis、no_ellipsis_when_whole_text_fits、hit_near_end_still_fills_the_window、newlines_collapse_to_spaces、title_only_match_returns_leading_text、empty_body_gives_empty_snippet、multibyte_boundaries_are_safe、markup_in_text_stays_plain_text、title_highlight_covers_whole_title、adjacent_hits_merge_into_one_highlight、overlapping_terms_merge
crates/core/src/sortkey.rs（6）
fractional indexing 排序键：两键之间、批量生成、随机插入保持有序唯一。
first_key_has_room_on_both_sides、between_two_keys_is_strictly_between、rejects_bad_input、spread_is_ascending_and_valid、repeated_prepend_and_append_keep_order、random_insertions_stay_sorted_unique_and_valid
crates/core/src/store.rs（57）
页面 CRUD、版本号与冲突、移动与防环、收藏、面包屑、回收站与 TTL、FTS 搜索与排序、附件存取、WAL checkpoint、侧边栏与主题偏好。
board_is_derived_from_content_and_rows_keep_props、icon_accepts_font_awesome_names_and_short_text、cover_accepts_only_attachments_and_empty_clears_it、create_defaults、siblings_default_to_creation_order、create_at_positions、create_under_missing_or_deleted_parent_fails、rejects_invalid_content_and_long_title、reference_sibling_must_belong_to_target_parent、many_insertions_at_same_spot_keep_order、update_bumps_version_and_changes_fields、stale_version_is_rejected_without_writing、empty_patch_does_not_bump_version、update_missing_page_is_not_found、move_between_parents_and_positions、move_within_same_parent_ignores_self_as_neighbor、move_into_self_or_descendant_is_a_cycle、move_does_not_change_version、move_to_missing_parent_fails、favorites_toggle_and_list、breadcrumbs_run_from_root_to_page、trash_removes_whole_subtree_from_views_and_search、restore_returns_subtree_to_original_place_and_search、restore_goes_to_root_when_parent_is_gone、nested_trash_groups_are_independent、restore_or_purge_non_trash_page_fails、purge_deletes_only_that_group、expired_trash_is_purged_after_ttl、search_follows_edits、index_row_count_matches_live_pages、hostile_query_does_not_error、title_hit_ranks_before_body_hit、chinese_substring_and_contiguity、migrates_to_current_version_and_rejects_newer、data_survives_reopen、saves_image_and_dedupes_by_content、rejects_non_images_and_empty_files、missing_or_malformed_hash_is_not_found、reupload_restores_deleted_file、save_without_attachment_dir_errors、rank_score_prefers_relevance_then_recency、recency_breaks_ties_between_equally_relevant_pages、strong_relevance_beats_recency、result_order_is_stable_across_calls、limit_is_applied_after_reranking、hit_carries_path_icon_and_highlighted_snippet、root_page_has_empty_path、deleted_ancestor_does_not_break_search_of_live_page、checkpoint_folds_the_wal_into_the_main_file、checkpoint_skips_instead_of_blocking_when_the_database_is_busy、sidebar_defaults_then_round_trips、sidebar_rejects_out_of_range_widths_and_keeps_the_old_value、sidebar_ignores_corrupt_stored_values、theme_defaults_to_system、theme_round_trips_and_overwrites、theme_rejects_unknown_values_and_keeps_the_old_one、unknown_stored_theme_falls_back_to_system
crates/core/src/tokenize.rs（8）
中文 bigram 分词、ASCII 前缀查询、防 FTS 语法注入。
chinese_is_split_into_bigrams、single_cjk_char_is_kept、mixed_text、punctuation_breaks_runs、query_for_cjk_is_a_phrase、query_for_ascii_is_prefix、empty_query_returns_none、user_input_cannot_inject_fts_syntax
crates/core/src/transfer.rs（33）
Markdown/zip 导入（目录树、相对图片、链接重建层级）与防护（穿越、隐藏文件、条目数、真实大小、压缩炸弹、深目录）、失败回滚、单页导出 zip 与往返。
single_markdown_file_becomes_one_page_titled_by_h1_or_file_name、imported_pages_are_searchable、crlf_bom_and_invalid_utf8_are_tolerated、imports_under_a_parent_and_rejects_a_missing_one、only_markdown_files_and_zip_are_accepted、empty_file_is_rejected_and_nothing_is_written、directories_become_the_page_tree、pages_keep_sibling_order、relative_images_are_imported_deduplicated_and_resolved_from_the_md_directory、images_outside_the_archive_or_not_really_images_are_not_imported、unreferenced_images_are_not_stored、path_traversal_hidden_and_macos_entries_are_skipped、oversized_markdown_entries_are_skipped_by_real_size_not_declared_size、too_many_entries_are_rejected_up_front、very_deep_directories_are_skipped_not_followed、corrupt_and_truncated_archives_fail_cleanly、a_zip_is_recognised_by_content_not_by_name、entry_budget_stops_decompression_bombs、references_cannot_escape_the_archive_root、links_between_flat_pages_rebuild_the_hierarchy、links_to_archived_markdown_become_page_links_titled_by_the_target、link_cycles_do_not_lose_pages、directory_structure_wins_over_links、a_page_inside_a_real_page_directory_is_never_moved、deep_link_chains_stop_at_the_depth_limit、id_tail_needs_a_long_alphanumeric_id_and_skips_duplicates、single_file_links_to_other_markdown_stay_text、a_failure_halfway_leaves_nothing_behind、export_has_the_markdown_and_its_images、export_survives_a_missing_image_file、export_of_a_deleted_or_unknown_page_fails、export_then_import_gives_back_the_same_page、importing_the_same_export_twice_shares_one_image_file
crates/desktop/src/close.rs（5）
解析网页返回的关闭结果（null 表示仍在保存，只有 ok:true 算成功）。
null_means_still_saving、ok_true_is_the_only_success、failures_carry_the_reason_and_cap_its_length、garbage_is_a_failure_never_a_success、begin_is_true_only_for_literal_true
crates/desktop/src/menu.rs（2）
菜单 id 到网页命令的白名单映射、注入脚本是固定函数调用。
only_known_ids_map_to_page_commands、script_is_a_plain_call_with_a_fixed_name
crates/desktop/src/policy.rs（12）
WebView 导航策略（本窗口 origin 内部、外链交系统、危险协议拒绝、只允许导出与备份下载）、启动错误提示、capabilities 只有 core:default、tauri.conf.json 的 CSP 与服务端一致、打包配置与 release profile。
own_origin_stays_in_window、same_machine_but_not_the_window_origin_is_external、credentials_in_url_do_not_pass_as_internal、lookalike_hosts_are_external、web_and_mail_links_go_to_system、dangerous_schemes_are_blocked、only_export_and_backup_downloads_are_allowed、errors_get_actionable_hints、capabilities_grant_only_core_default、config_has_strict_csp_and_no_default_window、bundle_config_matches_release_requirements、release_profile_keeps_installer_small_and_unwinds
crates/desktop/src/window_state.rs（12）
window.json：最大化时保留常规尺寸、尺寸钳制、屏幕外位置丢弃、无显示器信息时只恢复大小、原子写入、损坏文件当作未保存。
merge_keeps_the_normal_size_while_maximized、merge_takes_the_current_values_when_not_maximized、nothing_saved_gives_defaults、a_sane_state_is_kept_as_is、maximized_is_kept、tiny_or_huge_sizes_are_clamped、garbage_numbers_fall_back_to_defaults、a_window_that_would_be_off_screen_loses_its_position_but_keeps_its_size、mostly_off_screen_is_rejected_but_edge_overlap_counts、without_monitor_info_the_size_is_restored_but_not_the_position、save_then_load_round_trips_and_leaves_no_temp_file、missing_or_corrupt_files_are_treated_as_never_saved
crates/server/src/assets.rs（4）
index.html 注入已保存主题 data-pref，未知值不写。
injects_a_known_theme_into_the_html_tag、leaves_everything_else_untouched、never_writes_unknown_values、html_without_an_html_tag_is_returned_as_is
crates/server/src/guard.rs（2）
Host 校验：回环名且端口匹配。
allows_loopback_names_with_matching_port、rejects_other_hosts_and_ports
crates/server/tests/access.rs（18）
真实 socket：只监听回环、IPv4/IPv6、DNS rebinding、端口占用、本机浏览器访问开关的启停/持久化/改端口/幂等、/api/v1/access 只能从窗口端口写、keep-alive 连接下关闭不挂起。
listens_only_on_loopback、serves_on_ipv4_and_ipv6_loopback_with_matching_host、dns_rebinding_hosts_are_rejected_on_real_socket、occupied_port_is_an_error、off_by_default_and_no_extra_listener、enable_serves_same_data_and_disable_releases_port、setting_is_persisted_and_restored_on_restart、occupied_port_fails_cleanly_without_saving_enabled、startup_with_occupied_saved_port_does_not_block_and_reports_error、changing_port_moves_the_listener、enabling_twice_is_idempotent、privileged_port_is_rejected、access_api_is_writable_from_window_port_only、access_api_reports_unavailable_without_desktop、access_api_reports_port_conflict_as_409、browser_port_still_enforces_origin_and_json_for_writes、off_then_on_again_reuses_the_same_port_immediately、disable_does_not_hang_on_idle_keepalive_connection
crates/server/tests/api.rs（35）
健康检查、页面树 CRUD、版本冲突、时间线、收藏、移动错误、回收站、搜索、404 JSON、Host/Origin/表单写拒绝、SPA 回退、OpenAPI 路径、附件上传下载/去重/Range/类型/大小/自定义头、主题偏好、安全响应头与 CSP。
health、page_tree_crud_flow、update_and_version_conflict、timeline_board_and_rows、favorites、move_errors、trash_restore_purge_flow、search_follows_updates、missing_page_is_404_json、rejects_foreign_host、rejects_cross_origin_writes_on_every_write_method、rejects_form_encoded_write、serves_spa_index_and_falls_back、unknown_api_and_missing_asset_are_404、openapi_lists_all_paths、upload_and_download_image、same_content_is_stored_once、range_requests_are_supported、rejects_svg_html_and_text_even_with_image_content_type、rejects_empty_upload、oversized_upload_is_413_and_not_stored、upload_requires_custom_header_and_same_origin、custom_header_does_not_open_other_write_endpoints、malformed_and_unknown_hashes_are_404、missing_blob_file_is_404_not_500、upload_without_attachment_dir_is_500_without_leaking_details、search_returns_path_snippet_and_highlight、search_does_not_interpret_markup_or_fts_syntax、search_limit_is_clamped_and_empty_query_is_empty、preferences_theme_defaults_and_updates、preferences_reject_bad_theme_and_keep_old_value、index_html_carries_the_saved_theme、every_response_carries_security_headers_including_rejections、page_csp_forbids_inline_scripts_eval_framing_and_foreign_sources、attachment_keeps_its_own_sandbox_csp
crates/server/tests/auto_backup.rs（17）
自动备份设置接口（默认值、持久化、校验、浏览器端口只读）、立即备份与并发 409、调度 tick、侧边栏偏好、附件清理接口与互斥。
defaults_are_daily_keeping_seven_and_enabled、settings_can_be_changed_and_are_persisted_to_the_file、out_of_range_values_are_rejected_without_touching_the_file、wrong_types_and_missing_fields_are_client_errors、the_browser_port_can_read_but_not_change_or_trigger、backup_now_works_even_when_disabled_and_reports_the_result、concurrent_backups_never_corrupt_each_other_and_the_loser_gets_409、changing_backup_settings_keeps_the_browser_access_settings、tick_backs_up_when_due_and_not_again_before_the_interval、tick_does_nothing_when_disabled、tick_picks_up_setting_changes_without_a_restart、tick_with_a_broken_settings_file_does_not_back_up_and_reports_why、openapi_lists_the_auto_backup_endpoints、sidebar_preferences_default_round_trip_and_validate、attachment_cleanup_preview_then_clean_end_to_end、the_browser_port_can_preview_but_not_clean、cleanup_while_a_backup_or_restore_is_running_is_409
crates/server/tests/events.rs（8）
SSE：响应头与 hello、写入事件带 id 与版本不带正文、树事件、失败写不发事件、origin 回显、多端口订阅者、订阅上限 503、Host 校验。
stream_has_event_stream_headers_and_starts_with_hello、writes_are_published_with_ids_versions_and_no_content、tree_changes_are_published_for_every_kind_of_write、failed_writes_publish_nothing、origin_header_is_echoed_and_unsafe_values_are_dropped、every_subscriber_sees_the_same_events_across_ports、subscriber_limit_returns_503_and_a_closed_connection_frees_its_slot、wrong_host_is_rejected_like_every_other_endpoint
crates/server/tests/transfer.rs（14）
导入导出与备份恢复接口：md/zip 导入、错误、上传头与同源、导出文件名、往返、恢复发 reset 事件、失败恢复不动当前库、浏览器端口不能恢复、临时文件清理、OpenAPI。
imports_a_markdown_file_as_a_page_titled_by_its_first_heading、imports_a_zip_tree_with_relative_images_under_a_parent、import_errors_are_reported_clearly、import_requires_the_upload_header_and_a_same_origin_request、exports_a_page_as_a_zip_download_with_a_utf8_filename、export_of_a_missing_page_is_404、exported_markdown_imports_back_to_the_same_text、backup_download_is_a_zip_that_restores_into_a_fresh_library、restore_publishes_a_reset_event_and_a_failed_restore_does_not、a_failed_restore_leaves_the_current_library_untouched、the_browser_port_cannot_restore_but_can_still_back_up、restore_requires_the_upload_header_and_same_origin、upload_scratch_files_are_removed_after_each_request、openapi_documents_the_new_endpoints
另有 crates/core/examples/search_bench.rs（搜索基准，不是测试，见 8.1.4 节）。
8.4 前端单测清单
合计 373 项，28 个文件（vitest 实际运行数，theme.test.ts 有循环生成的用例）。按文件列出 describe 分组和其中的 it 标题；文件名后是运行项数和运行环境。
web/src/api/client.test.ts（3，node）
库被整体替换后的写保护
平时写请求正常发出
重置之后所有写请求都不再发出：旧库里没保存的内容不能写进新库
重置之后读请求照常：重新加载之前界面不会因为读不到数据而报错
web/src/editor/PageLink.test.ts（22，happy-dom）
findPageMatch
识别三种触发词并取出查询
触发词后立即触发，查询为空
查询里出现空白就结束，不再触发
邮箱和单词中间的 @ 不触发
中文、标点后的 @ 触发
同时有多个触发词时取离光标最近的
查询里再出现触发字符时放弃，避免把 @@ 之类的内容吞进查询
[[ 紧跟在英文单词后也能触发，@ 则不行
没有触发词返回 null
节点与存储
文档只保存 id 和标题快照
纯文本用标题快照，页面 id 不进入搜索文本
空标题快照在纯文本里显示为无标题
插入
用链接替换触发文本，后面补一个空格
标题里的换行和超长内容被清理后才写入快照
Markdown 往返
导出为标准链接语法
导入后还原为页面链接节点
导出再导入内容不变，含需要转义的标题
id 不合法的页面链接不会变成节点
同一段里有多个页面链接
复制粘贴（HTML）
序列化为带 data-page-link 的 span，再解析回节点
粘贴 id 不合法的 span 不会生成链接节点，文字保留
标题快照里的标记按文本处理
web/src/editor/RichEditor.test.ts（6，node）
stripTransient
去掉上传中与失败的占位，保留已完成的图片与其他内容
嵌套在折叠块里的占位也会被去掉
没有 src 的图片也不保存
normalizeLink
接受常见协议与站内地址
补全省略协议的域名
拒绝危险协议和无法识别的输入
web/src/editor/blockOps.test.ts（8，happy-dom）
moveBlock
上移与下移互为逆操作，内容不丢失
首块不能上移，末块不能下移，文档不变
每个位置上下移动都保持块总数与内容集合
下移到末尾、上移到开头
duplicateBlock / deleteBlock
复制插在原块之后
删除只删目标块
convertBlock
正文转标题、列表、引用、代码块，文字保留
标题转回正文
web/src/editor/commands.test.ts（8，node）
filterSlashItems
时间线看板可以用中英文和拼音找到
空查询返回全部
中文关键字匹配
英文关键字匹配，不区分大小写
拼音首字母之外的常用别名可用
多个结果中标题前缀匹配的排在前面
没有匹配时返回空数组
每个命令的 id 唯一，且都有可用的关键字
web/src/editor/imageUpload.test.ts（5，node）
checkImageFile
接受支持的图片类型
拒绝 SVG 与非图片
拒绝空文件与超大文件
attachment 引用
引用换成接口地址
非法引用与外链原样返回，不被改写成接口地址
web/src/editor/pageLinks.test.ts（24，node）
isPageId
只接受小写 UUID
拒绝其他任何形式
displayTitle / cleanLabel
空标题显示为无标题
标签去换行并限制长度
prefixAllowed
行首、空格、中文、标点后允许
字母数字和邮箱符号后不触发
filterPages
标题前缀匹配排在包含匹配前面
不区分大小写，忽略首尾空白
路径用来区分同名页面
无标题页面显示为无标题，也能用这三个字找到
查询为空时收藏的在前，其余保持原顺序
没有匹配返回空数组
结果数有上限
父页面链出现环时不会死循环
特殊字符按普通文本匹配，不当正则
resolveTitle
页面存在时用实时标题，不用插入时的文字
页面存在但标题为空显示无标题
页面已删除时回退到插入时的文字
Markdown 往返
生成标准链接语法
标题里的方括号和反斜杠被转义，并能还原
只解析开头的链接，后面的内容留给调用方
id 不合法时不当作页面链接
超长文字被截断
markdownStart 找到最早可能的位置
web/src/editor/pageMenu.test.ts（9，happy-dom）
MenuView 按键
方向键移动选中项并循环，回车选择当前项
输入法组合态：isComposing 的按键一律放过，不移动也不选择
keyCode 229 的按键同样放过（Safari 在组合结束后会补发）
其他按键不处理，交还给编辑器
没有候选项时不抢回车，用户可以正常换行
MenuView 渲染
标题按文本显示，不解析标记
图标：Font Awesome 用 sprite，旧的 emoji 按文本，没有图标用默认的文件图标
没有候选项时显示提示；销毁后从页面移除
鼠标点击选择对应项
web/src/editor/paste.test.ts（18，happy-dom）
looksLikeMarkdown
识别常见块级语法
普通文字不当作 Markdown
looksLikeMarkdown：页面链接
含页面链接的文本按 Markdown 解析
其他自定义协议的链接不算
sanitizeHtml：XSS 防护
去掉 script 及其内容
去掉事件处理器与 style
javascript: 与 data: 链接被去掉，普通链接加 noopener
外链图片和 data: 图片不保留，本机附件图片保留
去掉 iframe、object、embed、svg、form 等
未知标签去掉标签保留文字
保留结构：标题、列表、代码块语言、表格
勾选框只保留 checkbox 与 checked
嵌套绕过：未闭合与大小写混合的标签
sanitizeHtml：页面链接
合法的页面链接原样保留，只带 id 与标题
多余的属性和子节点被丢弃，文字由标题重建
id 不合法时退化为普通文字，不保留属性
标题里的标记按文本处理
超长标题被截断
web/src/editor/repair.test.ts（13，happy-dom）
repairDoc
时间线看板块是合法的顶层块，原样保留
结构正确的文档原样返回，不标记为修复
顶层出现文字：包进段落，文字不丢
顶层出现页面链接（行内节点）：包进段落，链接保留
相邻的多个行内节点合进同一个段落
段落里套了段落：只保留里面的文字
列表里直接放了段落（缺少列表项）：退化为文字段落，内容不丢
深层的错误也能修：引用里的列表项缺少段落
未知节点被跳过，其余内容保留
空文档、没有 content 的文档：修成一个合法文档
loadContent
非 JSON、空对象、数组、不是 doc：按空文档打开
结构坏的文档：修好后返回，编辑器能打开
正常文档原样返回
web/src/lib/access.test.ts（10，node）
parsePort
接受合法端口，含边界
拒绝越界
拒绝非十进制整数写法
空输入给出明确提示
accessMode
按运行形态区分
不可用时即使 writable 为 true 也不可编辑
statusText
开启时显示地址
启动失败时显示原因
未开启时说明用途
开启状态优先于旧错误
web/src/lib/autosave.test.ts（21，node）
Autosaver
防抖：连续编辑只保存一次，使用最后的内容
持续输入不停顿：防抖一直被推后，但从第一次编辑起最多等 700ms 就保存（崩溃时最多丢最近 1s）
停顿后重新开始输入：最长等待从新一批编辑的第一次算起，不沿用上一批
成功后用服务端返回的版本作为下次基准，并清除草稿
在途期间的新编辑合并到下一次，且不会并发请求
409 冲突：停止自动保存，保留草稿，不再发请求
冲突后选择覆盖：以服务端版本为基准重新保存
冲突后选择放弃：丢弃草稿并采用服务端页面
网络错误：保留草稿并按间隔重试，恢复后保存成功
离线期间的新编辑不会被失败的旧草稿覆盖
服务端拒绝（如 400）：不重试，状态为 error，草稿保留
flush 立即保存，无内容时不发请求
保存在途时 flush：等到在途的和之后新增的内容都写完才返回（关闭窗口前靠它保证不丢）
保存在途、期间没有新编辑时 flush：也必须等在途的保存完成（此时待保存内容已被取走，容易误判为已保存）
保存在途时 flush，而在途的保存失败：flush 返回后内容仍标记为未保存
dispose 后不再保存
restoreConflict：直接进入冲突状态，草稿原样保留，不发请求
restoreConflict：本机草稿的基准版本一直是旧版本，直到用户处理（否则下次打开会静默覆盖对方）
restoreConflict 之后继续编辑只累积，不保存
restoreConflict 后选择覆盖：以对方当前版本为基准保存我的内容
restoreConflict 后选择放弃：清掉草稿并采用服务端版本
web/src/lib/backupSettings.test.ts（11，node）
parseInterval / parseKeep
接受范围内的整数，两端都包含
越界、空、小数、科学计数、十六进制、负数、全角数字都拒绝并说明原因
提示里带上取值范围
超大的数字不会变成科学计数法后混过去
describeInterval
常见值说人话
formatTime
今天、昨天、更早
按指定时区判断是不是同一天
summarize
关闭时只说关闭和现有份数
还没有备份
成功时显示上次时间
失败时显示原因，而不是旧的成功时间
web/src/lib/cleanup.test.ts（9，node）
hasWork
有未使用附件或孤儿文件才算有事可做；宽限期内的不算
describeUnused
没有可清理的：明说，并提到回收站也算在用
有未使用附件：带数量和大小
有孤儿文件：单独说明来源
宽限期内的：说明为什么这次不清理
describeCleanup
成功：数量和释放的空间
什么都没删：不假装做了事
有删不掉的：必须说出来，并给出下一步
confirmText
合计两类文件的数量与大小，并说明不可恢复
web/src/lib/closeGuard.test.ts（9，node）
flushAll
没有任何保存器，或都已保存：直接允许关闭，不触发保存
有未保存的：全部写完后才允许关闭
flush 返回了但内容还在待保存里（保存失败、冲突）：不允许关闭，并说明有几个
flush 抛错也不能当作成功
一个保存器挂住不返回：超时后拒绝关闭，不是一直等
取消登记后不再被处理
installCloseGuard（外壳调用的入口）
开始前结果是 null；保存完成后变成 ok
保存失败时结果带原因，不是 ok
再次开始会清掉上一次的结果，外壳不会读到旧结果
web/src/lib/commands.test.ts（16，node）
isNewPageShortcut
桌面端：Cmd/Ctrl+N 触发，带 Alt 或 Shift 不触发
浏览器：只有 Cmd/Ctrl+Alt+N 触发，Cmd/Ctrl+N 留给浏览器
没有修饰键、别的字母、输入法组合中都不触发
macOS 上 Option+N 的 key 是 ˜，仍按物理键位识别
大写 N（CapsLock）也识别
isSearchShortcut：只认 macOS 的 Cmd+K
Cmd+K 触发，大小写和其他键盘布局都认
Ctrl+K、加了其他修饰键、输入法组合态都不触发
commands
只认白名单里的命令名
执行已注册的命令，未知命令与未注册命令返回 false 且不执行任何东西
取消注册后命令不再执行
isDesktopShell
只有明确为 true 才算桌面端
gate：菜单和按键对同一次操作各触发一次时只执行一次
300 毫秒内，另一个来源的同名命令被挡掉；不同命令互不影响
同一来源的连续触发不被挡：快速连按两次 Cmd+K 要能打开再关闭
被挡掉的触发不会顺延窗口
时钟回拨时不会把之后的触发一直挡住
runCommand：菜单和按键几乎同时到达时只执行一次，各自连续触发则都执行
web/src/lib/crumbs.test.ts（4，node）
foldCrumbs
不超过上限时原样显示
超过上限：保留根页面和最后两级，中间折叠
折叠后每一级都还在：要么显示，要么在折叠菜单里，顺序不变
折叠后显示的项不超过上限
web/src/lib/docDiff.test.ts（20，node）
docLines
段落、标题按行输出，标题带 # 前缀
加粗等标记只取文字，页面链接显示为「标题」
无序、有序、任务列表各带自己的前缀，嵌套缩进
代码块逐行显示并保留缩进；图片与分割线有占位
引用块加 > 前缀
折叠块的摘要与内容都能读到
空文档、非法 JSON、非对象都返回空数组，不抛错
超长的页面链接标题被截断
文字里的标记原样保留为文字（界面按文本渲染，不会成为元素）
diffLines
完全相同：全部是 same
我新增的行标 mine，对方新增的行标 theirs
同一行被两边改成不同内容：两行都保留，对方的在前
两边都为空或其中一边为空
重复行也能正确对齐
任何输入下，去掉 mine 得到对方版本，去掉 theirs 得到我的版本（不丢行）
随机输入同样满足不丢行
规模很大时退化为整体对比，仍然不丢行、不卡死
foldDiff
改动前后各留一行上下文，中间折叠
全部相同时只有一个折叠块或原样保留
折叠不丢行
web/src/lib/drafts.test.ts（8，node）
drafts
保存、读取、清除
空草稿等同于清除
损坏的数据返回 null 而不是抛异常
localStorage 不可用时不抛异常
draftDiffers
每个字段都和服务端一样：没有差别
任何一个字段不同就算有差别
没有封面时，服务端 null 与草稿里的空字符串等价
没有图标时，服务端 null 与草稿里的空字符串等价
web/src/lib/events.test.ts（16，node）
parseChange
解析页面与树事件
不合法的内容一律丢弃，不抛错
subscribe
别处保存了页面：通知版本；标题或图标变化时才刷新页面树
整个库被替换：通知重置，不走树刷新，也不当作页面变化
自己触发的重置事件也被忽略（发起恢复的窗口自己负责重新加载）
自己触发的事件被忽略
没有来源标识的事件（别的客户端、脚本）不会被当作自己的
短时间内的多个树变化合并成一次刷新
树事件里带的页面 id 会通知给页面层
第一次连接的 hello 不触发重新同步；断线重连后的 hello 才触发，且只触发一次
服务端要求重新同步（订阅者落后太多）
被服务端彻底关闭后按退避间隔自己重连，成功后重新同步
退避间隔有上限
取消订阅后：关闭连接、清掉定时器、不再回调
取消订阅后不会再重连
旧连接迟到的事件被忽略，不会重复处理
web/src/lib/icons.test.ts（14，node）
parseIcon
认出 Font Awesome 图标，其余当作文字
格式不对的 fa: 值不显示，也不会拼进地址
图标数据
索引里的每个图标在对应的 sprite 里都有，数量一致
所有图标名都通过存储格式的校验
默认图标在 sprite 里存在
sprite 保留了官方的署名注释，许可文件一并分发
searchIcons
名称完全相同的排在最前，其次是名称开头相同的
按搜索词也能找到，多个词都要出现
没有搜索词时常用图标排在最前，且都在图标数据里
按样式和分类筛选
randomIcon
从候选里取，按随机数决定是哪一个
不会取到当前图标，只剩它一个时除外
多次随机能覆盖不同的图标
newPageIcon
从实心和线框图标里选，不选品牌图标；结果是合法的存储格式
web/src/lib/remote.test.ts（6，node）
别处变更的记录
记录别处保存后的版本
乱序到达的旧事件不会把新版本改回旧的
已标记为被删除后，迟到的保存事件不会让它复活
清除后可以再次记录
清除不存在的项不会改动状态对象
不同页面互不影响
web/src/lib/searcher.test.ts（12，node）
Searcher
防抖：连续输入只发一次请求，用最后的内容
旧响应迟到时不覆盖新结果
新输入会取消在途请求
清空输入立即回到空闲，且在途结果不再显示
请求进行中保留上一次结果，避免闪空白
请求失败进入 error 状态，下一次输入可恢复
被取消的请求即使抛错也不显示错误
dispose 后不再回调
选中项移动
上下循环
未选中时向下到第一项、向上到最后一项
没有结果时为 -1
结果变少时选中项不会越界
web/src/lib/sidebarPrefs.test.ts（6，node）
pickSidebar
本地没有未同步的改动：宽度用服务端的（桌面每次启动端口不同，本地缓存不可信），收起状态用本地的
本地有未同步的改动：用本地的，并要求补写到服务端
服务端读不到：保持本地，不补写（没有改动要同步）
服务端读不到但本地有未同步的改动：仍要求补写，等下次有机会再发
服务端给了越界的宽度：限制在允许范围内
clampWidth
范围内取整，越界取边界，非数字用默认值
web/src/lib/theme.test.ts（49，happy-dom）
resolveTheme
浅色和深色不受系统影响
跟随系统时取系统的外观
normalizeTheme
合法值原样返回，其余一律当作跟随系统
readCachedTheme
没有缓存、值不认识、存储不可用都回到跟随系统
读到合法值
readInjectedTheme
读取服务端写在 <html data-pref> 上的值，不合法时返回 null
applyAppearance
写到根元素的 data-theme
首屏脚本 theme-init.js 与 resolveTheme 一致
缓存=<theme>，系统<深色|浅色>：theme 取 system/light/dark × 系统深浅，共 6 项（循环生成）
没有缓存时按跟随系统
缓存里是不认识的值时按跟随系统，不会写出奇怪的属性
存储和媒体查询都不可用时回到浅色，不抛错
服务端注入的 data-pref
注入=<pref>，缓存=<cached>，系统<深色|浅色>：以注入为准：pref 取 3 种 × cached 取 3 种加 null × 系统深浅，共 24 项（循环生成）
注入的值不合法时退回本地缓存，再退回跟随系统
缓存键与模块里的常量一致
initTheme / chooseTheme
没有请求回来之前，先用服务端注入的值（不等网络）
以服务端保存的值为准，并更新本地缓存
服务取不到时沿用本地缓存
服务返回不认识的值时回到跟随系统
服务长时间不响应时在超时后继续
切换先立即生效再保存；保存失败时仍保持新主题并抛出错误
保存成功
web/src/lib/timeline.test.ts（17，node）
日期
YYYY-MM-DD 与天序号互转，只认真实存在的日期
今天按本机日历日计算
加减月份落到 1 号，跨年正确
设置与属性
读写属性：空值去掉，坏日期忽略，什么都没有时写成空字符串
改日期时保持结束不早于开始
日期范围的文字
刻度与可见范围
按天的刻度：一列一天，标出周末和今天，上方按月分组
容器很窄时至少显示一周
季刻度按周分列、从周一开始；年刻度按月分列、从 1 号开始，上方按年分组
翻页：前后各一屏；按月的刻度按整月翻
今天放在中间
条目位置
范围内的条目画成横条，宽度包含结束那一天
跨出边界的部分被截掉并标记
整个在范围之外：标出在前还是在后，以及跳过去的日期
分组
按设置里的顺序分组，空组也列出，最后是无状态；未知状态归到无状态
日期选择器的月历
6 行 7 列、从周一开始，标出不在本月的日子
星期的文字
web/src/lib/transfer.test.ts（11，node）
文件类型
导入接受 md、markdown、zip，不分大小写
其他类型一律不接受，包括只是名字里带 md 的
恢复只接受 zip
formatSize
按 1024 进制，整数不带 .0
异常值不显示 NaN
超过 TB 仍用 TB
importSummary / limitNotes
没有图片时不提图片
提示太多时折叠
库被替换时的重置
只清本程序的页面草稿，不动别的存储
重置之后不能再写草稿：旧库的编辑不应在新库里被恢复
没有重置时草稿照常保存
web/src/lib/tree.test.ts（18，node）
flatten
只展开 expanded 中的节点，并带深度
全部折叠时只有根级
数据成环时不死循环
isSelfOrAncestor
识别自身与祖先
computeMove
拖到别的页面中间 → 成为其最后一个子页面
拖到上沿/下沿 → 变为同级并紧邻目标
不能拖进自己或自己的后代
位置没有变化时返回 null
同级内真正换位时发请求
目标不存在时返回 null
zoneFromOffset
按纵向位置分三区
computeStep
上移 / 下移：与相邻同级换位
到头时不可用
缩进：成为前一个同级的最后一个子页面
反缩进：移到父页面之后
页面不存在时不可用
availableSteps 汇总可用性
每个可用步进都不会形成环（目标父页面不是自己或后代）
8.5 端到端验收清单
16 个套件共 324 项检查。这是重建后必须逐条通过的列表：每个套件运行结果应为 全部 N 项通过，N 与下表一致。端口是 PN_PORT 未设置时的默认值。
套件
默认端口
被测进程
项数
m1.mjs
3231
服务
33
m2.mjs
3232
服务，--max-upload-mb 1
36
search.mjs
3233
服务
24
links.mjs
3234
服务
27
theme.mjs
3235
服务
14
conflict.mjs
3236
服务
16
sync.mjs
3237
服务（中途重启一次）
16
io.mjs
3238
服务（启动前检查端口空闲）
19
access.mjs
随机（桌面进程的内部端口用 lsof 找；浏览器端口用空闲端口）
真实桌面进程 + 一个独立服务进程
14
settings.mjs
3240
服务（重启一次；启动前检查端口空闲）
17
crash.mjs
3242
服务（SIGKILL 后重启）
4
security.mjs
3243
服务，--max-upload-mb 2；另起 PORT+100 的第三方网页
23
header.mjs
3244
服务
18
timeline.mjs
3245
服务
32
popups.mjs
3246
服务
12
desktop.mjs
随机（lsof 找）
真实桌面进程（仅 macOS，多次重启）+ Chrome 连同一服务驱动网页侧
19
合计


324
web/e2e/m1.mjs（33 项）
覆盖：页面树、拖拽、图标、面包屑、自动保存、冲突、断网与草稿、回收站、侧边栏快捷键、深层页面定位、窄屏。
空状态引导新建第一个页面
新建的页面自动带一个随机图标（不是品牌图标），页面头部和侧边栏都显示；没有「添加封面」入口
输入标题与正文，自动保存，侧边栏同步
刷新后内容仍在
新建根页面与子页面，树结构正确
展开状态刷新后保持
拖拽：放到另一页面的上方，刷新后顺序保持
拖拽：放到页面中间，成为子页面
拖拽：不能把页面拖进自己的子页面
菜单：上移、下移、缩进、取消缩进
菜单：到头的操作被禁用
菜单：左键点行上的「⋯」打开，再点一次收起
键盘：Alt+↓ / Alt+↑ 在侧边栏行上换位
收藏出现在顶部分组
设置图标：搜索 Font Awesome 图标并选中，侧边栏与页面头部同步显示
随机图标：每次换一个并保存，面板保持打开；只在当前筛选结果里选
图标面板：点面板里面不收起，点空白处收起（随机选完之后也一样），点图标按钮开关
面包屑显示层级并可点击跳转
冲突：另一标签页先保存，本页保存时提示且不覆盖
冲突：放弃我的修改，采用对方版本
冲突：另存我的修改为副本
冲突：用我的版本覆盖
断网输入：显示离线并暂存，恢复后自动保存
断网后直接关闭再打开：恢复本地草稿并保存
草稿基于旧版本时不覆盖服务端，也不丢弃：进入冲突状态等用户处理
删除页面：移入回收站，子页面一并移入，侧边栏消失
访问已删除页面的 URL 显示不存在
回收站恢复，子页面一同回来
永久删除需要二次确认
键盘：Cmd+\ 切换侧边栏，状态刷新后保持
从别处打开深层页面：侧边栏展开到这个页面、高亮并滚动到看得见；手动收起后不会又被展开
窄屏（375px）可用：侧边栏为抽屉，可新建页面
全程无控制台错误与非预期的请求失败
web/e2e/m2.mjs（36 项）
覆盖：斜杠菜单、Markdown 快捷输入、浮动工具栏、颜色与链接、待办、折叠块、列表缩进、代码块（自绘语言下拉、≥20 种语言、复制）、图片上传/粘贴/拖入/去重/失败重试/类型拒绝/标题与缩放/缺失占位、粘贴 Markdown 与 HTML、XSS、块菜单、撤销重做、输入法；拦截所有外部请求。
输入 / 弹出菜单，可用方向键与回车选择
菜单支持中文与英文过滤，Esc 关闭且不删除已输入文字
没有匹配时显示空提示，回车不会误选
URL 中的斜杠不触发菜单
鼠标点击菜单项插入块
Markdown 快捷输入：# - 1. > ``` ---
选中文字弹出浮动工具栏，粗体与快捷键可用
文字颜色与背景色
链接：只接受安全协议，拒绝 javascript:
待办：可勾选，勾选状态保存并刷新后保持
折叠块：可展开收起，内容保存
列表：Tab 缩进、Shift+Tab 反缩进，支持多层
代码块：语法高亮、语言选择、复制
代码语言至少 20 种
代码块里粘贴 Markdown 文本保持原样
斜杠菜单选择图片文件：上传、显示、保存引用
图片刷新后仍显示
粘贴图片：上传并插入
拖入图片文件：插入
相同图片只存一份
上传失败：块里显示错误，可重试，其他内容不丢
拒绝 SVG 与伪装成图片的文件
图片可加标题，标题与缩放宽度保存
附件缺失时显示占位而不是崩溃
粘贴 Markdown 文本：解析为标题、列表、代码块、待办
粘贴普通文字不被当作 Markdown
粘贴网页 HTML：保留标题与列表结构
XSS：粘贴含脚本与事件处理器的 HTML 不执行也不保存
XSS：粘贴外链图片不加载也不保存
XSS：粘贴的链接带 noopener，危险协议被去掉
块菜单：上移、下移、复制、转换类型、删除
撤销栈深度配置为 200（只验证配置值，未做 200 步的行为测试）
撤销与重做可用
撤销可以跨块操作一并撤销
输入法组合态：斜杠菜单不抢走回车与方向键，提交后文字正确
全程没有控制台错误，也没有发往外部的请求
web/e2e/search.mjs（24 项）
覆盖：Cmd+K 面板、中文与英文搜索、摘要高亮、路径、回收站排除、键盘与鼠标选择、XSS、FTS 特殊字符、慢请求竞态、输入法、窄屏。
Cmd+K 打开搜索，输入框自动聚焦；再按一次关闭；侧边栏提示 ⌘K
Ctrl+K 不打开搜索（只支持 macOS 的 Command 键）
焦点在编辑器正文里时也能打开搜索，且没有被插入字符
侧边栏的搜索入口可以打开面板
Esc 与点击遮罩都能关闭
点到面板空白处后 Esc 仍能关闭（焦点已不在输入框）
输入法组合态的 Esc 不关闭面板
空输入显示提示，不发请求
中文搜索：搜“文档客户端”命中正文包含该词的页面（SRC-02）
摘要围绕命中处，关键词高亮，两端有省略号
标题命中时标题里的关键词也高亮
结果显示所在路径，用于区分同名页面
英文大小写不敏感、前缀匹配
没有结果时显示提示
回收站里的页面不出现在结果中
键盘：方向键移动选中项，回车打开所选页面
鼠标点击结果跳转
打开搜索时输入框内容不保留上次的查询
XSS：正文里的 HTML 标记按文本显示，不执行
特殊字符输入不会让搜索报错（引号、星号、括号、AND/OR/NEAR）
请求较慢时保留旧结果，快速连续输入只显示最后一次结果
中文输入法组合态：回车与方向键不触发选择或跳转
窄屏（375px）面板不溢出
全程没有控制台错误与请求失败
web/e2e/links.mjs（27 项）
覆盖：@ / [[ / 【【 页面链接菜单、插入与存储、改名同步、站内跳转、失效与恢复、复制粘贴、伪造 HTML、输入法、撤销、窄屏。
输入 @ 弹出菜单，列出页面，不含当前之外的已删除页面
输入 [[ 同样弹出；中文输入法下的【【 也弹出
邮箱里的 @ 和英文单词后的 @ 不弹出菜单
代码块里的 @ 与 [[ 不弹出菜单
输入查询过滤；标题前缀匹配在前；同名页面用路径区分
没有匹配时显示提示，回车不插入任何东西
方向键选择、回车插入：触发文字被替换为链接，后面留一个空格
鼠标点击候选项插入
文档里只保存 id 和标题快照，纯文本含标题而不含 id
页面改名后，链接文字同步，文档里的标题快照不变
在同一标签页里改名，已打开的链接立即同步（无需刷新）
点击链接站内跳转，不整页刷新
按住 Shift 点击不跳转（留给选择操作）
链接目标被删除：失效并带删除线，点击不跳转；文档仍保留链接
页面从回收站恢复后，失效链接自动变回有效
在 URL 里直接打开一个不存在的页面链接目标：显示页面不存在
复制含链接的内容再粘贴，仍是页面链接而不是文字
跨页面复制粘贴：链接带到另一个页面后保存下来，仍然有效
粘贴外部伪造的页面链接 HTML：非法 id 变成普通文字，没有脚本执行
页面标题含 HTML 标记：菜单与链接都按文本显示，脚本不执行
无标题页面显示为“无标题”
输入法组合态：回车与方向键不触发选择，提交后文字正确
Esc 关闭菜单，已输入的文字保留
撤销能去掉刚插入的链接（链接与空格一起撤销）
链接可以被光标选中后整体删除
窄屏（375px）菜单不溢出
全程没有控制台错误与服务端 5xx
web/e2e/theme.mjs（14 项）
覆盖：浅色/深色/跟随系统、服务端保存、首屏不闪烁（拦截主脚本验证 theme-init.js 与 data-pref 注入）、跨环境以服务端为准、深色配色、窄屏。
默认跟随系统：系统浅色时是浅色，选中的是「跟随系统」
切到深色：立即生效，背景变暗，服务端保存
刷新后保持深色
首屏不闪烁（有缓存）：主程序脚本还没到达时，页面就已经是深色
首屏不闪烁（全新来源，没有任何缓存）：以服务端保存的主题为准
缓存与服务端不一致时以服务端为准（比如在另一个窗口改过主题）
切到浅色：系统是深色也保持浅色
跟随系统：系统外观变化时界面立即跟着变，不用刷新
选了浅色/深色后，系统外观变化不影响界面
另一个浏览器环境（没有本地缓存）打开时，以服务端保存的主题为准
服务端保存的值被改坏时回到跟随系统，不报错
深色下各处配色正确：弹出层、斜杠菜单、代码块、冲突提示、链接
浅色下截图（人工核对用）与无控制台错误
窄屏（375px）下切换控件可见且不溢出
web/e2e/conflict.mjs（16 项）
覆盖：冲突面板：差异对比、放弃（二次确认）、另存副本（防连点）、覆盖（二次确认）、重新打开后的冲突、读取对方版本失败重试、深色与窄屏。
冲突：对方先保存，我继续写时出现面板，自动保存暂停，对方的内容没被覆盖
查看对方版本：并排展示差异，标题差异单独列出，屏幕上我的内容不受影响
放弃我的修改：必须二次确认，取消后什么都不发生
确认放弃：页面换成对方的版本，本地草稿清除
另存为副本：副本是屏幕上我的内容，原页面保持对方的版本，两份都在
另存为副本：连点只生成一个副本
用我的版本覆盖：必须二次确认；确认后保存我的内容，对方的版本不再存在
没处理就关掉页面：重新打开时仍是冲突状态，我的内容在屏幕上，对方的版本没被覆盖
重新打开后的冲突：连续打开多次，草稿一直保留，处理之前对方的版本始终不变
重新打开后的冲突：查看对方版本，再选择另存为副本，两份都在
草稿基于旧版本但内容与服务端相同：不提示冲突，草稿清除
读取对方版本失败：给出提示并能重试，我的内容不受影响
两边写了一样的内容：对比面板提示没有差别
深色主题下冲突面板配色可读
窄屏（375px）冲突面板不溢出，按钮都能点到
全程没有控制台错误（预期内的 409/404 除外）
web/e2e/sync.mjs（16 项）
覆盖：两个窗口之间经 SSE 同步：新建、改名、移动、删除与恢复、收藏、「页面已更新」提示与刷新、别处删除、回收站列表、断线重连补齐。
另一个窗口新建页面：2 秒内出现在侧边栏
别处改标题：侧边栏 2 秒内同步
别处移动页面：侧边栏结构同步
别处删除页面：侧边栏里消失；恢复后重新出现
别处收藏页面：收藏区同步
本窗口自己的操作立即反映在本窗口，且服务端回传的自己的事件不会再多刷新一遍
正在编辑的页面被别处保存：只出现「页面已更新」提示，我的内容不被覆盖
点「刷新」：没有未保存内容时直接换成别处的版本，提示消失
我有未保存的内容时点「刷新」：不丢，转为冲突处理
我自己保存页面：不会给我自己出「页面已更新」提示
另一个窗口保存、本窗口随后也保存：走冲突流程，不静默覆盖
正在看的页面被别处删除：提示已删除，内容还在
被别处删除的页面恢复后，提示自动消失
回收站页面开着时，别处删除页面会出现在回收站列表里
断线重连：服务重启后自动重连，并补上断线期间错过的变化
没有控制台错误（事件流断线重连的网络错误除外）
web/e2e/io.mjs（19 项）
覆盖：单页导出 zip、导入 md 与 zip 目录树、导入提示与错误、往返、整库备份、恢复（二次确认、坏包拒绝、恢复前自动备份、多窗口重置与旧草稿清理）、浏览器端口限制。
页面菜单导出：下载一个 zip，文件名是页面标题，内含同名 .md
导入单个 md：页面出现在侧边栏，标题取自第一个一级标题
导入 zip 目录树：目录映射为页面树，相对路径图片被导入并能显示
从页面菜单导入：新页面挂在所选页面之下
导入时界面提示的丢弃项会列出来（外部图片、不支持的文件）
导入错误：不支持的文件类型、损坏的 zip、空文件都有明确提示，且不留页面
往返：导出再导入，正文一致（折叠块、标题、粗体都在）
整库备份：下载 zip，含清单、数据库和附件
恢复要二次确认：选好文件只出现确认提示，数据不变
选了不是 zip 的文件：提示错误，不进入确认
坏的备份被拒绝：显示原因，当前数据与 backups 目录都不受影响
确认恢复：当前内容被替换成备份时刻的样子
恢复前自动备份了当前数据：backups 里有一个可再次恢复的 zip
发起恢复的窗口自己会重新加载，显示恢复后的内容
另一个窗口收到重置：重新加载，且不会把旧页面的内容写回新库
另一个窗口里没保存的编辑，不会在恢复后被当作草稿冒出来
只有发起恢复的窗口时：它自己清掉旧草稿（它收不到自己触发的重置事件）
浏览器端口的限制：能下载备份，但恢复被服务端拒绝
没有控制台错误
web/e2e/access.mjs（14 项）
覆盖：设置页「本机浏览器访问」：开关、端口校验、复制地址、同一份数据、浏览器端口只读、DNS rebinding、settings.json、端口占用、重启恢复、独立服务进程不可用。
默认未开启，说明用途并显示无认证警告
端口输入非法时给出提示，且不发请求
开启：显示可访问地址，真的在监听，只在回环地址上
一键复制地址
本机浏览器通过固定端口看到同一份数据
通过浏览器端口访问时设置只读，没有开关按钮
浏览器端口拒绝伪造的 Host（DNS rebinding）
设置写入 settings.json，格式正确
关闭：浏览器端口立即释放，窗口不受影响
端口被占用：显示原因，状态仍为未开启
Esc 与点击遮罩关闭对话框
重启后按设置恢复浏览器访问，数据仍在
独立服务进程：设置不可用并给出说明
全程没有页面脚本错误
web/e2e/settings.mjs（17 项）
覆盖：设置页结构、自动备份（默认值、校验、保存、立即备份、保留份数、关闭、重启后不多备份）、清理未使用附件（用 sqlite3 把上传时间改到 3 天前）。
侧边栏只有一个设置入口，旧的单独入口已并入
设置页同时包含浏览器访问、自动备份和导入与备份入口
默认：开启、每天一次、保留 7 份；启动后已经生成了第一份自动备份
保存按钮只有改动后才可用；非法输入给出提示且不发请求，设置文件不变
修改并保存：写进 settings.json，重新打开设置页仍是新值
立即备份一次：不看间隔，生成新文件，状态行显示刚刚备份
保留份数：超出的最旧自动备份被删除，别的文件不动
关闭开关后不再自动备份；立即备份仍可用
重启后设置保持，且距上次备份没到间隔时不会再多备份
独立服务进程没有浏览器端口之分，允许修改（浏览器端口的只读限制由服务端测试覆盖）
准备：一张在用、一张没人用、一张只被回收站里的页面用；三张的上传时间都调到 3 天前（过了宽限期）
设置页：检查后显示数量，预览不删任何文件；回收站里的页面算在用
点“清理…”先出现不可恢复的确认；取消后什么都没删
确认后只删没人用的那张；在用的和回收站里页面用的都还在，记录同步删除
再检查一次：没有可清理的，也不再出现清理按钮
刚上传的（宽限期内）不会被清理；孤儿文件超过宽限期才清理，且不动无关文件
没有控制台错误
web/e2e/crash.mjs（4 项）
覆盖：编辑中强杀服务进程：已保存内容完整、持续输入最多丢 1s、被杀期间的输入从本地草稿恢复、sqlite3 PRAGMA integrity_check 与全文索引一致。
已保存的内容：强杀后重启，一字不差
持续输入不停顿时强杀（8 轮）：库里是输入过的前缀，且被杀前 1s 已输入的内容都在库里
服务被杀期间继续输入、然后关掉浏览器标签：重启服务后重新打开，从本地草稿恢复并保存
强杀后数据库完整：完整性检查通过，全文索引与页面一致
web/e2e/security.mjs（23 项）
覆盖：监听地址、Host 与 Origin、表单写、CORS、真实第三方网页、zip 穿越与炸弹（600MB 单文件）与条目数、伪造恢复包、上传类型与大小、附件与静态资源穿越、错误不泄露、目录 0700、XSS 三条路径、坏结构文档、CSP 与安全响应头、外链 rel。
只监听回环地址：本机的非回环网卡地址连不上
伪造 Host 的读请求被拒（DNS rebinding）：攻击者域名、局域网 IP、端口不符、缺少端口、0.0.0.0
合法 Host 都能用：localhost、127.0.0.1、[::1]
跨站 Origin 的写请求在每种方法上都被拒，数据不变
表单能发出的请求（无 Origin 或同源、form/text 编码）不能写入
CORS 关闭：跨站读取的响应不带 Access-Control-Allow-Origin，预检不放行
真实的第三方网页：fetch 读不到数据，写不进去，上传带不了自定义头
导入含 ../、绝对路径、隐藏文件的 zip：这些条目被跳过，数据目录外没有任何文件写出
zip 炸弹（600MB 的单个 .md）：拒绝，不写入页面，内存没有暴涨
条目数超过 20000 的 zip：拒绝
伪造的恢复包（清单里的哈希是路径、条目带 ../）：拒绝，现有数据不变，数据目录外没写出文件
上传：超过大小限制返回 413 且不落盘；SVG、HTML、伪装成 PNG 的脚本都被拒
附件下载：路径穿越与非法哈希一律 404；响应带 nosniff，类型来自服务端识别
静态资源路径穿越：读不到仓库或数据目录里的文件
错误响应不泄露内部路径或堆栈
数据目录只允许当前用户访问（0700），同机其他账户进不去
粘贴含脚本的 HTML：不执行；保存的内容里没有 script、on* 属性、javascript:/data: 链接
导入含脚本的 Markdown：不执行；保存的内容里没有脚本与危险链接
通过接口直接写入恶意文档 JSON（绕过前端清洗）：打开页面时也不执行
结构被改坏的页面（顶层文字、顶层行内节点、列表缺列表项）：仍能打开编辑，内容不丢
CSP：页面响应带 CSP，禁止内联脚本和外部脚本；注入的内联脚本不执行
其他安全响应头：禁止被别的网站嵌入（frame-ancestors / X-Frame-Options），nosniff，不发 Referer
外部链接带 rel=noopener noreferrer
web/e2e/header.mjs（18 项）
覆盖：页面图标自动补全与对齐、封面（只显示已有的：没有添加入口，旧数据可显示、更换、移除、校验、缺失占位）、面包屑中间省略与「…」菜单、窄屏。
没有图标的页面打开时自动补一个随机图标并保存，侧边栏同步显示；移除后不会马上又补上
页面图标与标题左对齐：窄图标、宽图标、文字图标都对齐，带看板的宽版式也一样
没有封面时不显示封面区，也没有「添加封面」入口；图标面板的搜索框、样式按钮和图标都能点到
旧版本设置过的封面照常显示（通过接口设置，模拟旧数据）
有封面时：图标压在封面下沿，图标面板在图标下方、都能点到
刷新后封面仍在
更换封面：换成另一张图，服务端与页面都更新
不支持的文件（SVG）：提示原因，原封面不变
移除封面：封面区消失，服务端清空，也不再出现添加入口
服务端拒绝外部地址和伪造的封面值
封面附件缺失时显示占位，不崩溃，仍可移除
层级不多时（3 层）全部直接显示，没有「…」
路径过长（8 层）时中间省略：显示根页面、「…」、上一级和当前页
点「…」列出被省略的层级（按顺序），点其中一级跳过去
Esc 和点击别处都能关闭「…」菜单
面包屑里的第一级和上一级仍可点击跳转
窄屏（375px）：长路径不撑破顶栏
全程没有控制台错误
web/e2e/timeline.mjs（32 项）
覆盖：时间线看板：斜杠插入、分组与计数、刻度（周/月/季/年）、今天线、翻页与跳转、收起分组与列表、新建面板（自绘状态下拉、大月历、Cmd+Enter、正文）、条目面板、子页面属性、多看板、移除看板、深色与窄窗口、接口校验。
普通页面没有「转为时间线」按钮；斜杠菜单插入「时间线看板」后显示看板和四个状态，页面仍是普通页面
条目按状态分组，组内计数正确；未知状态归到无状态
默认月刻度：今天高亮并有今天线，近期条目画成横条，宽度等于 4 天
日期下面显示星期几，周末单独标出，今天的星期也高亮
范围外的条目显示箭头，没有日期的显示提示
点往后的箭头跳到条目所在位置，点「今天」回来
翻页：往后一屏日期变了，往前翻回来又能看到今天
切换刻度：季按周显示、年按月显示，刷新后记住上次的刻度
收起分组后它的条目不显示，刷新后仍收起
收起左侧列表后日期区变宽，再展开恢复
在「已完成」组点 ＋：右侧弹出新建面板，状态是已完成、日期是今天、已经带了随机图标；停留在时间线上
日期弹窗是大月历：每格至少 36px，显示星期标题，选中的那天高亮；点日历外面收起
面板里填标题、选状态和结束日期后点「创建」：面板关闭，条目出现在对应分组，横条长度正确
面板里按 Cmd+Enter 直接创建；按 Esc 或「取消」关闭且不创建
新建面板可以写正文：标题里回车跳到正文，Cmd+Enter 直接创建，正文保存到新页面
状态下拉是自绘的：选项显示颜色标签，键盘 ↓ 回车可选，Esc 只收起下拉不关面板
看板与标题、正文左对齐，右边延伸到页面边缘
上级有看板的子页面：没设置过日期时收起为「＋ 添加日期」，点开后显示状态和日期
上级没有看板的普通页面不显示状态和日期，也没有「添加日期」
在看板上点条目：右侧弹出页面面板可以直接编辑，不离开看板；点外面关闭
面板里的日历开着时 Esc 只关日历；再按 Esc 关闭面板；点横条也能打开面板
面板里点「打开为整页」：面板关闭，跳到条目页面
在条目页面改日期：开始改到结束之后，结束跟着移到同一天，保存到服务端
清空日期后在时间线上显示没有日期的提示
别处新建的条目自动出现在时间线上
看板上的新建面板：点面板外面直接关闭，不创建
看板后面仍可以继续写正文，看板里的按钮不会把字输进正文
同一页面可以放两个看板，各自记住刻度
移除看板：子页面和属性都保留；全部移除后子页面不再显示状态和日期
深色主题与窄窗口下可用，页面不横向溢出
接口拒绝不合法的属性
全程没有控制台错误
web/e2e/popups.mjs（12 项）
覆盖：所有弹出层点外面关闭、点触发按钮切换、嵌套弹出层只关内层（PRD 第 6 节第 5 条）。
侧边栏「⋯」菜单：点正文、点标题都会关闭；再点「⋯」切换开关
侧边栏右键菜单：在别的地方右键或左键都会关闭
面包屑「…」菜单：点侧边栏会关闭
图标选择面板：点侧边栏、点面包屑会关闭
图标面板里的分类下拉：选分类后下拉收起、图标面板仍开着；点图标面板外面两个一起关
块菜单：点标题会关闭
文字工具栏的颜色面板、链接面板：点侧边栏、点页面空白处会关闭
斜杠菜单与页面链接菜单：点标题、点侧边栏会关闭，正文里留下已输入的字
搜索、设置、导入导出对话框：点对话框外面会关闭
回收站的永久删除确认框：点外面会关闭，页面仍在回收站
时间线看板：新建面板和面板里的日历，点外面会关闭
全程没有控制台错误
web/e2e/desktop.mjs（19 项）
覆盖：原生菜单与快捷键、默认窗口大小、退出时写 window.json 与合并 WAL、窗口位置恢复与校验、侧边栏宽度存服务端、新建页面快捷键、菜单命令入口、关闭前保存、SIGTERM、单实例。
菜单：应用菜单、文件、编辑、窗口齐全，含新建页面/搜索/设置/退出
菜单：搜索的快捷键是 Cmd+K（只用 Command，不是 Control）
菜单：文件 > 新建页面 会新建一个页面（网页的新建命令被触发了一次）
窗口默认 1200x800；没有保存状态时不报错
退出（菜单）：进程退出，window.json 写入，WAL 被合并到主库文件
重启：按保存的大小和位置恢复窗口
数据重启后仍在
保存的位置在屏幕外：丢掉位置、保留大小，窗口仍可见
损坏的 window.json：用默认窗口启动，不影响使用
侧边栏宽度存在服务端：换了端口重启后仍是上次的宽度
拖动侧边栏：停手后写到服务端，下次打开是新宽度
桌面端：Cmd+N 新建页面，Cmd+Alt+N 不触发
浏览器端：Cmd+Alt+N 新建页面，Cmd+N 不触发（留给浏览器）
同一次按键只新建一个页面（菜单加速键和网页按键重复到达时）
菜单命令入口：未知命令被忽略，搜索与设置可打开
关闭前保存：刚输入的标题在关闭流程完成后已写入服务端
关闭前保存失败（服务不可用）：结果是失败并带原因，不会假装成功
退出（SIGTERM）也不丢数据：重启后页面都在
再次启动同一数据目录时只有一个实例（第二个进程直接退出）
8.6 性能指标
web/perf/perf.mjs 按 PRD 第 8 节测 release 构建（target/release/pure-note-server，headless Chrome，端口 3261，临时数据目录结束后删除）。数据全部通过接口造，走真实的分词和全文索引：默认 1000 页（每 10 页一组，组里第一页为根、其余是它的子页面，并发 16），外加一个约 1 万字、200 个块（标题、段落、列表、待办、rust 代码块穿插）的大页；测搜索前补到 1 万页。随机数种子固定为 42，结果可复现。每项打印 PASS / FAIL / INFO、实测值和上限，有一项超限时退出码为 1。
指标（输出名）
测法
上限
原项目实测参考
首屏 JS（gzip）
web/dist/index.html 引用的 /assets/*.js 逐个 gzip level 9 后求和
500 KB
约 383 KB
冷启动到可编辑（中位数，5 次）
启动服务进程起，到浏览器打开第一页、.ProseMirror[contenteditable=true] 和侧边栏行都出现
1500 ms
约 250 ms（服务就绪约 13 ms）
打开页面（p95，40 次站内跳转）
history.pushState + popstate，直到编辑器里出现该页正文的前 12 个字
500 ms
p95 约 16 ms
打开 1 万字 / 200 块的大页
同上，直到 .ProseMirror > * 达到 200 个
500 ms
约 36 ms
大页输入延迟（最慢一次，120 次按键）
大页中间和末尾各输入 60 个"测"（间隔 30ms），Event Timing（durationThreshold: 16）取 keydown/keypress/input/beforeinput 的最长 duration；没有记录时记 16
50 ms
约 24 ms
大页滚动帧间隔（最慢一帧）
.main .scroll 连续 120 次 scrollBy(0, 120)，记录 rAF 帧间隔（去掉前 2 帧）
50 ms
约 17 ms
服务进程空闲内存（1000 页，打开过大页）
等 3 秒后 ps -o rss=
80 MB
约 16 MB
搜索耗时（p95，10000 页，50 次）
10 个固定查询（文档客户端、笔记、数据 页面、搜索编辑器、备份导出、回收站收藏、代码、主题设置、不存在的词组合、同步图片链接）各 5 轮，GET /api/v1/search?q=…&limit=20，含本机 HTTP 往返
200 ms
p95 约 9 ms
服务进程内存（10000 页，搜索后）
ps -o rss=
无（INFO）
约 18 MB
其他与体积、性能相关的硬性要求：
macOS 通用 dmg ≤ 20 MB（发布脚本检查，见 8.1.5 节）。
自动保存：编辑后 500ms 防抖，持续输入时从这批编辑的第一次起最多 700ms 保存一次，保证服务崩溃最多丢最近 1s。由 autosave.test.ts 的两条用例和 crash 套件第 2 项共同检查。
跨窗口同步：A 保存后 B 的侧边栏 2 秒内更新（sync 套件前两项）。
8.7 手工验收要点
以下内容 e2e 驱动不了真实 WKWebView 或系统界面，需要在 macOS 上用 cargo run -p pure-note-desktop 或安装后的 pure-note.app 手工确认。自动化已覆盖的部分在括号里注明，避免重复。
桌面菜单与快捷键
在真实窗口里按 Cmd+N 新建页面、按 Cmd+K 打开和关闭搜索、按 Cmd+,（或菜单"设置…"）打开设置，每次只执行一次，不会因为菜单加速键和网页按键同时到达而执行两次。（desktop 套件只验证了菜单项存在、搜索… 的快捷键属性是 K|0，按键本身由 Chrome 驱动网页测。）
菜单"文件 > 搜索…"（Cmd+K）和"pure-note > 设置…"（Cmd+,）在窗口里打开对应面板；"编辑"菜单的撤销、重做、剪切、复制、粘贴、全选在编辑器里生效；"窗口"菜单的最小化、缩放、关闭窗口可用；"关于 pure-note"显示版本号；隐藏、隐藏其他、全部显示可用。
Ctrl+K 不打开搜索。
窗口与退出
调整窗口大小和位置后点红色关闭按钮退出，再启动，窗口回到原位置和大小；最大化后退出，再启动仍是最大化，取消最大化时回到之前的常规尺寸。（desktop 套件测了菜单退出和 SIGTERM、改写 window.json 后的恢复；最大化与关闭按钮只有单测。）
拔掉外接显示器后启动，窗口出现在当前屏幕内。
刚输入完立刻 Cmd+Q、点关闭按钮、从 Dock 退出，重开后内容都在。
断开服务导致保存失败时退出：弹出"修改还没有保存"对话框，按钮为"仍然关闭""返回继续编辑"；选"返回继续编辑"后窗口留着、内容还在。
重复双击 app：不会出现第二个窗口，已有窗口被聚焦（包括最小化后的窗口被还原）。
先用 pure-note-server --data ~/PureNote 占住数据目录再启动 app：弹出"pure-note 无法启动"系统对话框，说明目录被另一个 pure-note 进程占用及下一步，确认后退出。损坏的 settings.json 同样走这个对话框。
WebView 内的行为
用系统拼音输入法输入中文：组合过程中 #、-、/、@、[[ 都不触发转换或菜单，回车和方向键不被菜单抢走，不丢字。（Chrome 里用 CDP 模拟过组合态，WKWebView 需要真机。）
正文里的 http/https/mailto 链接用系统默认程序打开，窗口本身不跳走；javascript:、file: 链接点了没有反应。（导航策略有单测。）
导出单页、下载整库备份时出现保存位置，文件内容正确。
深色主题下窗口标题栏和内容配色一致，切换系统外观时"跟随系统"立即生效。
安装与发布
从 dmg 拖入"应用程序"后，右键"打开"能启动；xattr -dr com.apple.quarantine /Applications/pure-note.app 后可直接双击。
覆盖安装新版本、删除 app 后，~/PureNote 的数据保留，目录权限仍是 0700。
lipo -archs 显示 app 和服务二进制都是 x86_64 arm64；codesign --verify --deep --strict 通过；shasum -c SHA256SUMS 通过。
解压服务 tar 包，./pure-note-server --open 能在浏览器里使用；用这个二进制作为 PN_BIN 跑浏览器 e2e 套件全部通过。
浏览器访问
开启"本机浏览器访问"后，同一局域网的另一台设备访问本机 IP 和该端口连不上。（security 套件测了本机非回环网卡地址连不上。）
首屏截图（/tmp/pure-note-*.png，由 m1、m2、search、links、theme、conflict 生成）人工核对浅色与深色下的布局和配色。
第 9 章 分阶段实施计划
本章把重建工作拆成 10 个阶段。每个阶段写明范围（对应 PRD 的需求 ID）、要读的文档、交付物和完成标准。完成标准里的测试套件和检查项见 第 8 章 测试策略与验收清单。
总原则
按顺序做：后面的阶段依赖前面的数据结构和接口。每个阶段结束时，第 8 章 里质量门槛的命令要全部零警告通过，本阶段和之前阶段的测试也要全部通过，然后才进入下一阶段。
契约先行：建表（第 2 章）、接口（第 3 章）、正文 JSON（第 6 章）这三样一开始就按最终形态做，不要先做简化版再改。SCHEMA_VERSION 最终是 5；迁移可以按 V1 到 V5 依次写（这样能用 第 2 章 里的升级测试），也可以只建最终结构，但必须保留 user_version 机制和"只追加"的规则。
测试和功能一起写：Rust 单测、crates/server/tests 集成测试、vitest、e2e 套件跟着各自的功能落地，不要攒到最后。e2e 依赖 data-testid，组件一写好就按 第 5 章 的清单加上。
每次改前端都要重新构建：pnpm --dir web build，再 cargo build -p pure-note-server -p pure-note-desktop，否则服务里嵌的还是旧页面。
阶段一览
阶段
主题
PRD 需求
主要文档
完成时应通过的 e2e
0
工程骨架
PRD 第 3 章选型
第 1 章
（无，空服务能打开）
1
存储与页面树
NAV-01~第 7 章、第 9 章、11；SYN-01、第 4 章、第 5 章；DSK-02、第 3 章
第 2 章、第 3 章、第 4 章、第 5 章
m1
2
块编辑器
EDT-01~第 8 章、15、16
第 6 章
m2
3
本机访问与安全
ACC-01~第 6 章；DSK-01、第 6 章、第 8 章
第 1 章、第 3 章、第 7 章
access、security
4
页面链接、搜索、主题、同步、冲突
EDT-12；SRC-01、第 2 章；SET-01；SYN-02、第 3 章
第 3 章、第 4 章、第 5 章、第 6 章
links、search、theme、sync、conflict
5
导入导出、备份、设置、桌面端
IO-01、第 4 章、第 6 章；SET-03、第 4 章、第 7 章；DSK-04、第 7 章
第 2 章、第 4 章、第 5 章、第 7 章
io、settings、desktop
6
页面头部与图标
NAV-03、第 7 章
第 5 章
header
7
时间线看板
DB-04
第 2 章、第 4 章、第 5 章、第 6 章
timeline
8
统一交互打磨
PRD 第 6 章关键交互
第 5 章
popups
9
性能、崩溃、发布
PRD 第 8 章；DSK-09
第 7 章、第 8 章
crash、perf，全部 16 个套件
阶段 0：工程骨架
范围
Cargo workspace，含三个 crate：pure-note-core（库）、pure-note-server（库 + 二进制）、pure-note-desktop（Tauri 2）。
[workspace.lints] 设 unsafe_code = "forbid"，并开 clippy 全部警告。
release profile 设 strip、lto、codegen-units = 1，panic 保持 unwind。
web 工程：Vite + React 19 + TypeScript 严格模式 + eslint 零警告 + vitest。TypeScript 固定 5.9（openapi-typescript 不兼容更高版本）。
axum 空服务：用 rust-embed 嵌入 web/dist，带 /api/v1/health。
OpenAPI 链路：utoipa 生成 openapi/openapi.json，web/scripts/gen-api.mjs 用 openapi-typescript 生成 web/src/api/schema.d.ts。
Tauri 窗口在进程内启动服务，并加载本机地址。
完成标准：浏览器和桌面窗口都能打开空壳页面，并调通 health 接口；第 8 章 的质量门槛全部通过。
阶段 1：存储与页面树
范围
core：SQLite（WAL），迁移机制和 V1 结构（第 2 章）；Store 的页面增删改查（第 4 章）：
排序键 sortkey；移动页面时做环检测；
回收站：trash_root、恢复、永久删除、清空；
收藏、面包屑、页面树；
乐观锁：version 和 base_version，冲突时返回 409。
core：数据目录进程锁 lock.rs，同一数据目录只允许一个进程使用。
server：pages、tree、favorites、trash 相关接口（第 3 章）。
web：
api/client.ts；
zustand store：页面树、展开状态持久化、侧边栏宽度；
Sidebar：页面树、拖拽排序（@dnd-kit）、键盘移动（Alt+↑↓、Alt+Tab、Alt+Shift+Tab）、右键与"⋯"菜单（左键打开）、新建子页面；
PageView：标题、自动保存 Autosaver（防抖 500ms，最长 700ms，失败重试）、本地草稿、保存状态（save-status）；
TrashView、面包屑。
完成标准：Rust 单测（store、schema、sortkey、lock）、crates/server/tests/api.rs 通过，e2e m1 全部检查项通过。
阶段 2：块编辑器
范围（第 6 章）
TipTap 3 扩展集合 buildExtensions(hooks)：
基础块、富文本、Markdown 快捷输入（输入法组合态不转换）；
颜色和高亮、折叠块 details、待办；
代码块：lowlight 高亮、语言选择、复制；
图片块：上传占位、重试与丢弃、宽度拖拽、说明文字、粘贴和拖入；
块手柄菜单 HandleMenu：删除、复制、转换、上下移；
文字工具栏 Toolbar，链接只允许安全协议。
斜杠菜单 SLASH_ITEMS（中英文与拼音关键词），用纯 DOM 浮层实现。
粘贴清洗（paste.ts，防 XSS）、文档修复（repair.ts）、stripTransient、plainTextOf。
附件存储与上传接口（第 2 章、第 3 章）：内容寻址，校验类型与大小，要求上传头。
完成标准：vitest 里 editor 目录下的测试通过，e2e m2 通过（含 XSS 用例）。
阶段 3：本机访问与安全
范围
server：
只监听 127.0.0.1；
Host 与 Origin 校验（防 DNS rebinding 和跨站写），拒绝表单类写请求；
访问开关与固定端口（access.rs、guard.rs）；
pure-note-server 命令行参数 --data、--port、--open。
desktop：设置里的"允许本机浏览器访问"；WebView 只能加载本地服务；外链交给系统浏览器打开，其他协议拒绝（policy.rs，第 7 章）；能力白名单只开 core:default。
完成标准：crates/server/tests/access.rs 通过，e2e access、security 通过。
阶段 4：页面链接、搜索、主题、同步、冲突
范围
页面链接：触发 @、[[、【【，候选显示所在路径；pageLink 行内节点只存页面 id 和插入时的标题快照，显示时按前端的页面树取最新标题、判断是否失效，所以改名同步、删除后失效、恢复后自动恢复都不需要后端表（第 6 章）。
搜索：
FTS5 加中文 bigram 分词（tokenize.rs），摘要和高亮（snippet.rs）；
1 万页时 p95 ≤ 200ms，高频词也要满足（第 4 章 有做法）；
SearchPalette 用 Cmd+K 打开，只认 macOS 的 Command 键；方向键选择，输入法组合态不处理。
主题：跟随系统、浅色、深色三选一，设置写到服务端（lib/theme.ts、ThemeSwitch）。
变更同步：
core 的 feed.rs 加 SSE /api/v1/events，事件类型 tree、page、tree-item、reset、resync；
前端 lib/events.ts 断线重连；别处保存后，正在编辑这一页的人只看到"页面已更新"提示，不会被自动覆盖。
冲突面板 ConflictPanel：另存为副本、放弃我的修改、用我的版本覆盖；草稿基于旧版本时，重开页面仍处于冲突状态。
完成标准：crates/server/tests/events.rs 通过，e2e links、search、theme、sync、conflict 通过。
阶段 5：导入导出、备份、设置、桌面端
范围
Markdown 导出：单页导出成 zip（含 assets/），块的映射规则见 第 4 章。
Markdown 导入：.md 文件或 zip 目录树；拒绝含 ../ 的路径；wolai 这类平铺导出要按页面链接恢复层级（第 4 章）。
整库备份与恢复（第 2 章 的备份包格式，校验 schema_version），恢复前先自动备份；自动备份调度（scheduler.rs，默认每天一次、保留 7 份）。
升级数据库结构前自动备份为 before-migrate-v*.db。
清理未使用的附件：先检查再确认；回收站里页面用到的、24 小时内上传的不清理。
设置页 SettingsDialog、导入与备份 DataDialog、AutoBackupPanel、AttachmentCleanupPanel。
桌面端（第 7 章）：
原生菜单：新建页面 Cmd+N、搜索 Cmd+K、设置、退出；菜单命令通过 window.__pureNoteCommand 交给网页，菜单加速键和网页按键重复触发时去重；
窗口大小与位置的保存和恢复（窗口跑到屏幕外时纠正）；
侧边栏宽度存到服务端；
退出前先保存（closeGuard）；单实例。
完成标准：crates/server/tests/transfer.rs、auto_backup.rs 通过，e2e io、settings、desktop 通过。
阶段 6：页面头部与图标
范围
Font Awesome Free 本地分发：web/scripts/update-fontawesome.mjs 生成 sprite、许可文件和精简索引。
图标格式 fa:<solid|regular|brands>:<name>，服务端也按这个格式校验（第 2 章）。
图标面板 IconPicker：搜索、样式和分类筛选（分类用自绘 Select）、随机、移除；点面板外面或按 Esc 关闭。
新建页面自动带随机图标；打开没有图标的页面时也补一个并保存。页面头部的大图标和标题左对齐（PageIcon 的 tight）。
封面：不提供"添加封面"入口；已有封面照常显示，可以更换或移除；只接受 attachment:// 引用。
面包屑：超过 4 级时中间折叠成"…"菜单。
完成标准：e2e header 通过，m1 里与图标有关的检查项通过。
阶段 7：时间线看板
范围（PRD DB-04）
core：
V4 加 props，V5 加 has_board 并删去旧的 db 列；
保存时由正文推出 has_board，update_page_tracked 报告看板有没有变化；
timeline_rows 不要求页面已保存看板；
条目属性 props 的校验（第 2 章、第 4 章）。
server：GET /pages/{id}/rows；建页接口接受 props 和 icon；看板变化时通知其他窗口刷新页面树。
编辑器：timelineBoard 原子块（attrs.key），斜杠菜单"时间线看板"，一个页面可以有多个看板，可以删除；看板事件不交给编辑器处理（stopEvent）。
前端（第 5 章）：
Timeline：按状态分组，6 种刻度，今天线，翻页，跳到范围外的条目，收起分组和左侧列表；界面状态按"页面 + 看板 key"记在本机；
NewRowPanel：右侧抽屉，可写正文，标题里回车跳到正文，Cmd+Enter 创建；
PagePeek：点条目在右侧面板里编辑，"打开为整页"；
RowProps：上级有看板才显示，没设置过时收起为"添加日期"；
DatePicker 大月历；
宽版式：看板与正文左对齐，右边延伸到页面边缘。
完成标准：core 的 database、schema 迁移测试通过，api.rs 的看板测试通过，vitest 的 lib/timeline.test.ts 通过，e2e timeline 全部检查项通过。
阶段 8：统一交互打磨
范围（PRD 第 6 章）
弹出层统一用 useDismiss：在捕获阶段监听 pointerdown，点外面就关闭；data-popup-child 标出的子浮层算浮层内部；Esc 逐层关闭，被处理过的 Esc（defaultPrevented）不再往外关。
覆盖范围：侧边栏菜单、面包屑菜单、图标面板、块菜单、工具栏面板、斜杠菜单和页面链接菜单（dismissSuggestion）、各对话框、新建面板、条目面板、日历、下拉。
自绘下拉 Select 替换全部 <select>。
侧边栏：
不管从哪里打开页面，都展开上级、高亮当前页并滚动到可见；每个页面只定位一次；
样式统一用 Font Awesome 图标；当前页左侧有强调色竖线；
操作按钮悬停时出现，窄屏下一直显示。
整块选中（看板、图片、分割线）时不显示文字工具栏。
完成标准：e2e popups 通过，m1 里侧边栏定位的检查项通过，其他套件不回退。
阶段 9：性能、崩溃、发布
范围
性能：用 web/perf/perf.mjs 测首屏 JS 体积、打开 1 万字页面、输入延迟、1 万页搜索 p95、内存（指标见 第 8 章）。
崩溃恢复：编辑中强杀服务进程，重启后最多丢最近 1s 的内容（e2e crash）。
安全自查：对照 M6-security-report.md 的检查项。
打包：scripts/release-macos.sh 产出通用二进制 .app 和 .dmg（≤ 20MB）、pure-note-server 压缩包和 SHA256SUMS。
完成标准：第 8 章 的全部质量门槛通过，16 个 e2e 套件全部通过，perf 全部达标，并完成 第 8 章 的手工验收要点。
常见坑（现有实现踩过的）
侧边栏不在 <Routes> 里：在那里 useParams 拿不到页面 id，要用 useMatch("/p/:id")。
TipTap 的 create 事件晚一个任务才发出：组件很快卸载又挂载时会收不到。RichEditor 拿到编辑器实例后要再通知一次 onReady。
看板里的 NodeView：必须 stopEvent: () => true，否则点看板里的按钮会选中整块，打字会进正文。新建面板和条目面板要用 portal 渲染到 body 下，不然会被当成正文的一部分。
侧边栏"⋯"菜单的外部点击检测：要把打开菜单的按钮也算作内部，否则按钮先把菜单关掉、又被自己的 click 打开。
Font Awesome 图标宽窄不一：页面头部的大图标要按 getBBox 收掉两侧留白，才能和标题对齐。
openapi-typescript 7 不兼容 TypeScript 7：固定用 5.9。
e2e 前要退出安装版的桌面应用：正在运行的 pure-note 会占用数据目录和单实例锁，desktop、access 两个套件会失败。
Document content generated by AI.
