# 桌面端本机构建

在仓库根目录使用与目标系统架构一致的 Node 22.12+ 和 npm、Rust stable（含 Cargo）、CMake 3.25+。首次构建需要联网。先执行 `npm ci` 和 `npm --prefix launcher ci`。

- Windows x64 使用 VS 2022 的“使用 C++ 的桌面开发”、Windows SDK、MSVC Rust 工具链、系统 tar。VS 自带的 CMake 也可用。
- macOS arm64 使用 Xcode、命令行工具、macOS SDK 与 Metal 工具链。选择好开发目录，确保 `xcrun --find clang` 可用。

单独测试工作进程前先运行 `node scripts/prepare-libclang.mjs`，再执行 `cargo test --manifest-path rust/Cargo.toml`。在 Windows 上脚本按 `scripts/components.json` 的 SHA-256 校验 PyPI 的 libclang 18.1.1 wheel，只提取 DLL。在 Mac 上使用 Xcode 的 libclang。Cargo 从本项目的 `output/libclang` 加载，若已显式设置 `LIBCLANG_PATH` 则优先使用指定位置。无需安装 Python clang 包。

`node scripts/build-asr-worker.mjs` 与桌面打包都会自动准备 libclang。Windows 工作进程的通用版和 AVX2 版使用独立的构建目录，Mac 版启用 Metal。

## 共享库 FFmpeg

Windows x64 另需 Git for Windows（含 Git Bash，`git --exec-path` 可用）和支持 zstd 的 Windows tar。构建脚本从官方发布获取 LLVM-MinGW 和 MSYS2 的 make、pkgconf、LAME、libxml2、libiconv、zlib 包，校验后仅解压到工作树。不用安装 MSYS2。建议工作树使用短路径，避免空格和非 ASCII 字符。

在原生 Apple Silicon Mac 上需要 CMake、提供 `pkg-config` 命令的 pkgconf、Bash、make、tar、xcrun、otool、codesign、hdiutil 与 Python 3。可自行安装 CMake 和 pkgconf，使用 Homebrew 时只需 `brew install cmake pkgconf`。系统 TLS、zlib 和 libxml2 由 SDK 提供。

Mac 端 FFmpeg 和 LAME 均以 macOS 11.0 为部署目标。脚本校验官方 LAME 3.100 源码，关闭解码器与命令行前端，把静态编码库链接进共享的 libavcodec。无需另装音频编解码库。QuickJS-NG v0.18.0 的官方 Mac 可执行文件要求 macOS 26.0，因此 Mac 端用同一版本的官方源码和 CMake 编译 qjs，部署目标也设为 11.0。Windows 继续使用官方预编译文件。

两平台均可运行 `node scripts/build-ffmpeg.mjs`。源码与工具按 `scripts/components.json` 固定版本和 SHA-256，配置见 `scripts/build-ffmpeg.sh`。构建缓存位于 `output/ffmpeg`，按平台、架构、构建脚本、工具和输入文件版本区分，复用前重算产物散列。下载缓存在 `output/components`。可通过 `COURSE_NAVIGATOR_BUILD_JOBS` 调整并行数。

Windows 在 PowerShell 运行 `npm run launcher:build:windows`，Mac 在原生终端运行 `npm run launcher:dmg`。打包会自动完成上述构建。Mac 交付前检查 DMG 内应用的工具目录，在未安装 Homebrew 的环境运行 ffmpeg、ffprobe、yt-dlp、qjs 和本地转写，尤其核对 dylib 加载和 Metal。

### Mac 最低版本验收

`npm run launcher:dmg` 会在应用签名后、制作磁盘映像前执行以下检查。也可在仓库根目录单独运行。

```sh
node scripts/check-mac-minos.mjs "launcher/src-tauri/target/release/bundle/macos/Course Navigator.app"
```

检查器递归按文件头识别 Mach-O，用 `otool -arch all -l` 检查每个架构的 `LC_BUILD_VERSION minos` 或旧式 `LC_VERSION_MIN_MACOSX version`。每项应不高于 11.0，SDK 版本可以更高。缺少版本、读不到全部架构或版本超限时构建会中止，旧 DMG 保留。成功时输出每个架构的版本和总数。重点核对启动器、asr-worker、uv、uvx、yt-dlp、qjs、ffmpeg、ffprobe 和每个 dylib。
