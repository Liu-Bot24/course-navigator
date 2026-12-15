# Course Navigator Rust workspace

桌面启动器在进程内运行 Axum，公开全部 43 个冻结接口。独立二进制用于开发和对照测试。以下命令从仓库根目录运行。

## 组件

| crate | 职责 |
| --- | --- |
| `navigator-shared` | 无 Tauri 依赖。启动器与后端共用端口常量、.env 行处理、服务地址归一化、档案名称、密钥预览、音频缓存遍历和空目录清理。 |
| `navigator-core` | 数据契约、学习输入指纹、课程快照与原子写回、共享包导入、设置、Cookie、活动文件租约、字幕解析及繁转简。 |
| `navigator-server` | Axum 路由、Tokio 任务队列、媒体流程、学习材料、翻译、ASR 校正与搜索、原生选择器、静态前端和视频流。库与同名开发二进制共用一套服务。 |
| `asr-worker` | P1 本地转写工作进程，接收 FFmpeg 输出的单声道 PCM。 |

核心库用 `Models::validate` 将输入变成按字段顺序排列的 serde_json 值。请求的原始对象只用于判断某个字段是否出现，显式 null 与省略不同。`rust/core/src/contract.json` 保存 47 个模型和 ModelProfileConfig 的字段、默认值、嵌套引用和校验规则。修改 Python 契约后可显式运行 `.venv\Scripts\python.exe rust/core/export_contract.py` 并审阅差异。Cargo 构建和服务运行均不调用 Python。

`Library` 在工作区上加写锁，重新读取当前实例，按被编辑字段合并。耗时任务先取快照，提交时给 `update` 传入相应的输入比较函数。课程列表按修改时间和字节数缓存。缺失的实例 ID 与绝对路径及创建时间相关，迁移副本可能有不同 ID。不要让 Python 和 Rust 同时写同一个库，Python 不获取 Rust 的文件锁。

## 本地启动

```powershell
cargo build --manifest-path rust/Cargo.toml --locked -p navigator-server --profile service
rust\target\service\navigator-server.exe --workspace output\p5-dev\workspace --data output\p5-dev\data --env output\p5-dev\.env --dist frontend\dist --port 28000 --web-port 25173
```

默认绑定 127.0.0.1，`--host` 可显式指定地址。省略 `--port` 时由系统分配，服务准备好后输出 URL。用 Ctrl+C 关闭。测试可用 `--stop-on-eof`，关闭标准输入或写入换行会触发退出。`service` 继承 release，启用 thin LTO、单代码生成单元和 strip，不改变 worker 的 release 配置。

- 必须显式指定测试工作区。启动会创建目录、迁移旧数据、规范化课程、按设置清理缓存。测试真实资料时先复制到 `output/`。省略 `--data` 将使用工作区。
- 仅从指定的 `--env` 文件读取应用设置。省略时不持久化设置。工作区、数据目录和端口由启动参数指定。`--web-host` 和 `--web-port` 配置允许的前端地址，不改变监听接口。
- 默认托管 `frontend/dist`。开发时另开 PowerShell，设置 `$env:COURSE_NAVIGATOR_API_PORT="28000"` 和 `$env:COURSE_NAVIGATOR_WEB_PORT="25173"` 后执行 `npm run dev`。静态页面和 API 也能通过同一端口访问。
- 学习、翻译和 ASR 校正共用两个任务位置，同一课程串行。学习过程稿只在服务内存中保留，最终写入前核对课程实例、输入指纹与旧材料。模型清单查询、生成、搜索和在线 ASR 会访问已配置的提供方。

## 模型调用

服务用 reqwest 发送 OpenAI 兼容或 Anthropic 的非流式 JSON 请求。提示词位于 `server/src/ai/prompts/`，按 LF 保存并在编译时嵌入，花括号按 Rust 格式串转义。课程文本只作为参数插入。旧版没有来源指纹的有效学习材料仍能单独更新章节。整课复用要求输出语言、版本 3 与输入指纹都匹配。

`COURSE_NAVIGATOR_LLM_RETRY_ATTEMPTS` 控制每次模型请求的尝试次数，默认 3，范围 1 至 6。`COURSE_NAVIGATOR_LEARNING_BLOCK_WORKERS` 控制每个生成任务内同时处理的学习块，默认 3，范围 1 至 3。搜索 POST 沿用单次发送。前端整页刷新可重新读取过程稿，已知任务 ID 仍能查询进度。刷新后页面不会自动恢复任务轮询。

## 媒体工具

开发二进制在本工作树的 `rust/target` 内运行时会查找启动器已准备的 `launcher/src-tauri/resources/runtime-tools/<平台>`。可用 `COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS` 显式指定工具目录列表，Windows 用分号分隔。需要独立 yt-dlp、qjs、ffmpeg、ffprobe、asr-worker。没有随包工具时会查找 PATH。旧视频补时长可传入 `Config.probe`。

- `COURSE_NAVIGATOR_JS_RUNTIME` 默认 quickjs，可指定 quickjs、node、deno 及冒号后的绝对路径。
- `COURSE_NAVIGATOR_EXTRACTOR_DIR` 指向 P2 的版本目录。未指定时使用预置工具。任务开始执行时选择并锁定版本。库函数 `navigator_server::extractor::change_version` 由启动器调用，没有更新用的 HTTP 路由。
- 开发默认把 ggml-base.bin 存在数据目录的 models 下。`COURSE_NAVIGATOR_MODEL_DIR` 可单独指定持久目录。`COURSE_NAVIGATOR_WHISPER_MODEL_URL` 可指定镜像，文件大小与 SHA-256 固定。取消时保留可续传的 .part。显式设置 `COURSE_NAVIGATOR_WHISPER_BINARY` 会选择旧 Whisper CLI 兼容模式。
- 原字幕优先会在符合条件时尝试已配置的在线 ASR，随后尝试本地 ASR。只在指定的隔离 .env 里配置测试服务。浏览器模式会交给 yt-dlp 读取所选浏览器的登录状态。播放源刷新沿用 Python 的默认 Chrome 模式。
- 选择器由本机开发二进制用 `--video-picker single` 或 `--video-picker multiple` 运行 rfd，取消返回空选择，300 秒后终止。其他嵌入宿主须处理同一命令行约定，返回 JSON 路径数组。

## 嵌入

在宿主的 Tokio runtime 内创建 `Config` 并调用 `Service::open`。初始化包含同步磁盘扫描，可在 `spawn_blocking` 中执行。宿主传入 `tokio::net::TcpListener` 和停止信号，等待 `service.serve(listener, stop_future).await` 返回。每个实例独立拥有库、设置、任务和取消状态。另可直接使用 `service.router()`，此时宿主负责调用 `service.jobs.shutdown().await`。

用 `jobs.submit(kind, item_id, instance_id, work)` 提交异步闭包。通过 `Context::progress` 反馈进度并监听 `Context::token`。队列计入执行中任务，上限 64，同课串行，学习、下载、提取并发上限依次为 2、1、1。取消后留出 3 秒让异步工作退出。媒体工具由 Windows Job Object 或 Unix 进程组监管。每次操作独占目录，成功写回课程后才保留文件。

## 验证

`npm run test:backend` 默认测试 Rust workspace。`npm run test:python` 运行冻结基线，`npm run test:contracts` 运行双端 HTTP 和差分对照。这两项需要 uv 和 Python。`npm run test:all` 包括上述套件、两个网页和启动器 Rust 测试。下面是单独运行及指定隔离目录的方法。

```powershell
cargo test --locked --manifest-path rust/Cargo.toml --workspace
$env:COURSE_NAVIGATOR_WORKSPACE_DIR="$PWD\output\pytest-workspace"
$env:COURSE_NAVIGATOR_DATA_DIR="$PWD\output\pytest-data"
cargo build --locked --manifest-path rust/Cargo.toml -p navigator-server --features test-runner
$env:CN_TEST_SERVER="$PWD\rust\target\debug\navigator-server.exe"
.venv\Scripts\python.exe -m pytest rust/tests -q
```

未指定 `CN_TEST_SERVER` 时夹具会自行构建带 `test-runner` 的 debug 二进制。普通 service 构建不含替身。Python 环境变量用于隔离 FastAPI 导入时创建的默认应用。可选 `CN_COPIED_LIBRARY` 只接受仓库 `output/` 下的私人副本，测试另建临时副本。未设置时仅跳过该项。

`test_generation.py` 先对 Python 录制回环模拟请求，再由 Rust 消费同一份录制。逐项核对目标路径、除主机地址外的请求头、完整 UTF-8 请求体和课程文件字节。并发块允许按内容配对。设置 `CN_RECORD_DIR` 为已存在的隔离目录可保留各场景的 `.json.gz`。测试使用合成课程、模拟凭据和回环服务。只有测试构建支持缩短读超时、替换固定搜索地址和连接原测试的生成器替身。

`test_contract.py` 重收集原 HTTP 测试，并为线程池、写入故障和轨道语言提供跨进程版本。Rust 轮次所有请求均交给 Rust 服务。原测试中的暂停信号、回调观测值和选择结果由本地夹具传递。另有独立的进程与命令集成测试，用 rustc 构建测试工具，验证真实子进程、管道和回环 HTTP 行为。

繁转简词典来自 OpenCC-Python-Reimplemented 0.1.7 的 TSPhrases 和 TSCharacters，许可和来源声明在 `core/opencc/`。版本变化时同时核对 Python 的 t2s 黄金摘要和真实语料。
