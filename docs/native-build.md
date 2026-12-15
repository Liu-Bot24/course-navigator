# 桌面端本机构建

在仓库根目录使用与目标系统架构一致的 Node 22.12+ 和 npm、Rust stable（含 Cargo）、CMake 3.25+。首次构建需要联网。先执行 `npm ci` 和 `npm --prefix launcher ci`。

- Windows x64 使用 VS 2022 的“使用 C++ 的桌面开发”、Windows SDK、MSVC Rust 工具链、系统 tar。VS 自带的 CMake 也可用。
- macOS arm64 使用 Xcode、命令行工具、macOS SDK 与 Metal 工具链。选择好开发目录，确保 `xcrun --find clang` 可用。

单独测试工作进程前先运行 `node scripts/prepare-libclang.mjs`，再执行 `cargo test --manifest-path rust/Cargo.toml`。在 Windows 上脚本按 `scripts/components.json` 的 SHA-256 校验 PyPI 的 libclang 18.1.1 wheel，只提取 DLL。在 Mac 上使用 Xcode 的 libclang。Cargo 从本项目的 `output/libclang` 加载，若已显式设置 `LIBCLANG_PATH` 则优先使用指定位置。无需安装 Python clang 包。

`node scripts/build-asr-worker.mjs` 与桌面打包都会自动准备 libclang。Windows 工作进程的通用版和 AVX2 版使用独立的构建目录，Mac 版启用 Metal。
