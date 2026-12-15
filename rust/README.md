# Course Navigator Rust workspace

P4 是可选的开发后端。生产启动器和打包流程仍使用 Python 0.1.9。以下命令从仓库根目录运行。

## 组件

| crate | 职责 |
| --- | --- |
| `navigator-shared` | 无 Tauri 依赖。启动器与后端共用端口常量、.env 行处理、服务地址归一化、档案名称、密钥预览、音频缓存遍历和空目录清理。 |
| `navigator-core` | 数据契约、学习输入指纹、课程快照与原子写回、共享包导入、设置、Cookie 与活动文件租约。 |
| `navigator-server` | Axum 路由、Tokio 任务队列、静态前端和视频流。库与同名开发二进制共用一套服务。 |
| `asr-worker` | P1 本地转写工作进程。P4 服务尚未接入。 |

核心库用 `Models::validate` 将输入变成按字段顺序排列的 serde_json 值。请求的原始对象只用于判断某个字段是否出现，显式 null 与省略不同。`rust/core/src/contract.json` 保存 47 个模型和 ModelProfileConfig 的字段、默认值、嵌套引用和校验规则。修改 Python 契约后可显式运行 `.venv\Scripts\python.exe rust/core/export_contract.py` 并审阅差异。Cargo 构建和服务运行均不调用 Python。

`Library` 在工作区上加写锁，重新读取当前实例，按被编辑字段合并。耗时任务先取快照，提交时给 `update` 传入相应的输入比较函数。课程列表按修改时间和字节数缓存。缺失的实例 ID 与绝对路径及创建时间相关，迁移副本可能有不同 ID。不要让 Python 和 Rust 同时写同一个库，Python 不获取 Rust 的文件锁。

## 本地启动

```powershell
cargo build --manifest-path rust/Cargo.toml --locked -p navigator-server --profile service
rust\target\service\navigator-server.exe --workspace output\p4-dev\workspace --data output\p4-dev\data --env output\p4-dev\.env --dist frontend\dist --port 28000 --web-port 25173
```

仅绑定 127.0.0.1。省略 `--port` 时由系统分配，服务准备好后输出 URL。用 Ctrl+C 关闭。测试可用 `--stop-on-eof`，关闭标准输入或写入换行会触发退出。`service` 继承 release，启用 thin LTO、单代码生成单元和 strip，不改变 worker 的 release 配置。

- 必须显式指定测试工作区。启动会创建目录、迁移旧数据、规范化课程、按设置清理缓存。测试真实资料时先复制到 `output/`。省略 `--data` 将使用工作区。
- 仅从指定的 `--env` 文件读取应用设置。省略时不持久化设置。工作区、数据目录和端口由启动参数指定。`--web-host` 和 `--web-port` 配置允许的前端地址，不改变监听接口。
- 默认托管 `frontend/dist`。开发时另开 PowerShell，设置 `$env:COURSE_NAVIGATOR_API_PORT="28000"` 和 `$env:COURSE_NAVIGATOR_WEB_PORT="25173"` 后执行 `npm run dev`。静态页面和 API 也能通过同一端口访问。
- 旧本地视频缺时长时，开发二进制会尝试使用 PATH 上的 ffprobe。嵌入者可传入自己的 `Config.probe`。提取、媒体导入与绑定、下载、字幕生成、学习任务和 ASR 校正等路由暂时返回 501。共享包导入、现有视频的 Range 播放及模型清单查询已实现。模型清单查询会访问指定提供方。

## 嵌入

在宿主的 Tokio runtime 内创建 `Config` 并调用 `Service::open`。初始化包含同步磁盘扫描，可在 `spawn_blocking` 中执行。宿主传入 `tokio::net::TcpListener` 和停止信号，等待 `service.serve(listener, stop_future).await` 返回。每个实例独立拥有库、设置、任务和取消状态。另可直接使用 `service.router()`，此时宿主负责调用 `service.jobs.shutdown().await`。

用 `jobs.submit(kind, item_id, instance_id, work)` 提交异步闭包。通过 `Context::progress` 反馈进度并监听 `Context::token`。队列计入执行中任务，上限 64，同课串行，学习、下载、提取并发上限依次为 2、1、1。取消后留出 3 秒让异步工作退出。后续实现需要自行回收子进程和阻塞操作，不能仅依赖 future 被丢弃。模拟任务只通过 Rust 测试提交，未添加公开的测试路由。

## 验证

```powershell
cargo test --locked --manifest-path rust/Cargo.toml --workspace
$env:COURSE_NAVIGATOR_WORKSPACE_DIR="$PWD\output\pytest-workspace"
$env:COURSE_NAVIGATOR_DATA_DIR="$PWD\output\pytest-data"
$env:CN_TEST_SERVER="$PWD\rust\target\service\navigator-server.exe"
.venv\Scripts\python.exe -m pytest rust/tests -q
```

未指定 `CN_TEST_SERVER` 时夹具会构建 debug 二进制。以上 Python 环境变量用于隔离 FastAPI 模块导入时创建的默认应用。可选 `CN_COPIED_LIBRARY` 只接受仓库 `output/` 下的私人副本，测试另建临时副本。未设置时仅跳过该项。原 HTTP 断言从现有测试模块直接引用。`test_contract.py` 中 MIXED 分组仅将列明的 P5 前置或刷新请求交给 Python FakeRunner。P4 端点始终访问被测服务。差分组直接调用两端，模型清单使用回环模拟服务。
