# Course Navigator

![Stars](https://img.shields.io/github/stars/Liu-Bot24/course-navigator?style=flat&label=Stars&cache=20260704) ![Forks](https://img.shields.io/github/forks/Liu-Bot24/course-navigator?style=flat&label=Forks&cache=20260704) ![Views 14d](https://github-stats.liu-qi.cn/api/badge/Liu-Bot24/course-navigator/views14d.svg?v=4) ![Clones 14d](https://github-stats.liu-qi.cn/api/badge/Liu-Bot24/course-navigator/clones14d.svg?v=4) ![Downloads](https://img.shields.io/github/downloads/Liu-Bot24/course-navigator/total?style=flat&label=Downloads&cache=20260704) ![Release](https://img.shields.io/github/v/release/Liu-Bot24/course-navigator?style=flat&label=Release&cache=20260704)

[English README](README.en.md)

![Course Navigator 项目横幅](docs/images/course-navigator-banner.jpg)

Course Navigator 是一个视频课程学习工作台。你可以粘贴视频链接或导入本地视频，提取字幕，在视频旁校阅逐字稿，把课程整理成专辑，并用 AI 完成字幕翻译、课程分析和 ASR 字幕校正。

它适合学习者、研究者和需要处理大量课程内容的团队：快速看懂长视频，统一管理课程资料，并在复习时准确跳回对应片段。

## 下载与安装

桌面端和 NAS 网页版当前为 **0.2.6**，Android TV 独立编号为 **1.1.2**。单机学习只需安装桌面版。所有安装文件和同名的 `.sha256` 校验文件都在 [GitHub Releases](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.6)。

| 设备 | 下载 | 怎么用 |
| --- | --- | --- |
| Windows · Intel 或 AMD | [x64 安装包](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-windows-x64-setup.exe) | [安装桌面版](#windows-本地安装)，默认使用本机库。 |
| Windows 11 · ARM | [ARM64 安装包](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-windows-arm64-setup.exe) | 在 ARM 电脑上原生运行，支持本地语音转写。 |
| Mac · Apple 芯片 | [ARM64 磁盘映像](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-macos-arm64.dmg) | 也可通过 [Homebrew 安装](docs/mac-install.md)。公开版采用临时签名，未经 Apple 公证。 |
| Android TV · Android 8 及以上 | [TV 1.1.2 安装包](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-TV-1.1.2.apk) | [在电视上设置 SMB 连接](android-tv/README.md)，只读播放和复习。 |
| NAS · Linux x86-64 | [Docker 镜像](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-nas-linux-amd64.tar.gz) · [compose.yaml](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/compose.yaml) | [部署网页版](docs/nas.md)，让多台设备直接使用同一个中心库。 |

iPhone 和 iPad 的早期客户端保存在[独立分支](https://github.com/Liu-Bot24/course-navigator/tree/codex/ipad-ios-app)，本次没有发布 iOS 安装包。

## 0.2.6 更新内容

- **让自己的 AI 助手生成学习地图。** 在启动器选择本机库或 NAS 库，点「连接 Agent」，把配对提示词交给助手，再核对名称和验证码并批准。通过 [MCP 或本机命令](#连接本机-agent) 接入后，可以让助手找出已有字幕、还没生成学习地图的课程，按标准或高保真模式完成。助手使用自己的模型和额度。你也可以继续使用应用内配置的 API。
- **整栏复制学习材料。** 再次单击当前的「导览」「大纲」「解读」或「回顾」标签，复制整栏 Markdown。双击复制纯文本。点击「字幕列表」，按当前选中的原文、译文或双语复制全部字幕，保留时间戳。
- **用打开课程库的电脑获取字幕和视频。** 从启动器打开 NAS 库后，可由电脑为 YouTube、哔哩哔哩获取字幕或缓存视频，结果存入 NAS。选择「本机浏览器」时，浏览器的 Cookie 留在电脑上。YouTube 提取受限时，可按提示在所选浏览器中展开[对应视频的文字稿](#字幕来源)，无需安装扩展。
- **修复 NAS 播放与提取问题。** 修复 YouTube 嵌入播放报错 153，以及 NAS 临时目录禁止执行文件时提取工具无法启动的问题。

### 从 0.2.0 升级，还可以这样用

- **在几台电脑间共享课程。** 0.2.1 起支持 [SMB 双向同步](docs/center-and-tv.md)。可以保留各自的本机库，逐课选择同步内容，程序会记住选择。0.2.2 起也可[直接打开 NAS 网页版](docs/nas.md)，修改直接存入中心库。只做同步或用电视阅读时，无需部署网页服务。
- **把转写交给电脑。** 0.2.3 起，NAS 默认使用已连接电脑上的 Whisper，识别结果写回中心库。也可在「字幕来源」选择「ASR 接口」。
- **按学习目的阅读。** 0.2.4 和 0.2.5 改进了学习地图。导览给出初学和进阶建议，大纲按时间跳转，解读讲原理和适用条件，回顾按课堂顺序保留讲师的例子、操作和推导。长段可用小标题分隔，已有材料不会因升级自动重写。
- **在电视上边看边读。** [Android TV 1.1.2](android-tv/README.md) 可以放大资料栏，让解读和回顾随播放进度翻页。用遥控器选中字幕跳转后，焦点留在原句，按确定复听，按下键选下一句。资料栏的原文、译文或双语可独立切换。

## 界面预览

![Course Navigator 视频课程工作台](docs/images/course-navigator-workspace.jpg)

## 主要功能

新安装默认使用本机。需要共享课程时，点「启动器设置」并打开「启用 NAS」，即可选择[双向同步](docs/center-and-tv.md)或直接使用 [NAS 网页服务](docs/nas.md)。Android TV 直接只读访问 SMB 共享，支持分屏播放和阅读。

- 课程库与 Workspace：按专辑管理课程，编辑标题和顺序，导入本地视频，缓存在线视频，并把课程记录、AI 学习材料和本地视频集中保存在 Workspace。
- 课程包分享：导入或导出单课和完整专辑，保留校正字幕、翻译字幕、AI 学习材料、留言、专辑名称和课程顺序。
- 字幕获取：通过 `yt-dlp` 提取平台字幕，也支持本地上传、本地 ASR、在线 ASR、原字幕优先回退和中文简体化。
- 视频访问：公开视频可直接访问；需要登录的网站可复用浏览器登录状态或使用 cookies 文件。
- 播放与校阅：支持视频与字幕联动、点击时间戳跳转、双语字幕视图、时间戳导航、字幕翻译和标题翻译。
- AI 学习地图：生成导览、大纲、解读和回顾，支持标准 / 高保真详细程度，并提供初学 / 进阶学习建议。
- ASR 校正工作台：支持术语参考、定点 AI 修改建议、前后对照、悬停理由、置信度排序、批量接受和接受后自动保存。
- 搜索校验：可选使用 Tavily、官方 Firecrawl 或自托管 Firecrawl 校验 ASR 修改候选项。
- 模型档案：翻译、课程分析和 ASR 校正共用模型档案库，支持 OpenAI 兼容格式和 Anthropic 格式。

NAS 需要识别语音时，默认使用已连接电脑的 Whisper。也可以在「字幕来源」里选择「ASR 接口」。两种方式都由 NAS 保存字幕，无需同步课程库。

## 版本与分支

桌面端和 NAS 服务都从 **`main`** 开发，当前源码版本为 **0.2.6**。下载安装包请看 [GitHub Releases](https://github.com/Liu-Bot24/course-navigator/releases/latest)。安装包与 Homebrew Cask 跟随正式发布，版本可能落后于源码。

| 分支 | 用途 |
| --- | --- |
| [main](https://github.com/Liu-Bot24/course-navigator/tree/main) | 桌面端、网页、NAS 服务和只读 [Android TV 客户端](android-tv/README.md)。桌面端与 NAS 共用 Rust 后端。电视客户端独立编号。 |
| [legacy/python-0.1.9](https://github.com/Liu-Bot24/course-navigator/tree/legacy/python-0.1.9) | 以 [v0.1.9](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.1.9) 为准，存档最后正式发布的 Python 桌面版。 |
| [codex/ipad-ios-app](https://github.com/Liu-Bot24/course-navigator/tree/codex/ipad-ios-app) | 早期 iPhone 和 iPad 客户端，有独立的版本记录。 |

### 0.2.x 源码演进

| 版本 | 主要变化 |
| --- | --- |
| [0.2.6](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.6) | 可配对本机 Agent 生成学习地图，整栏复制学习资料和带时间的字幕。NAS 可以使用发起任务的电脑获取字幕和视频。同步发布 Android TV 1.1.2 与 NAS 镜像。 |
| [0.2.5](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.5) | 导览增加可核对的练习和思考题时间，保留初学与进阶建议。大纲用短句定位，解读侧重原理与适用条件，回顾按讲课顺序保留示范、推导与细节。已有材料保持不变。 |
| [0.2.4](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.4) | 新安装默认使用本机，NAS 可按需开启。完善导览的初学与进阶建议、按字幕定位的大纲、解读和课堂回顾。较长的回顾可按讲解阶段显示小标题。 |
| [0.2.3](https://github.com/Liu-Bot24/course-navigator/commit/96e1251643a7a40c54fa06e8a62db50331816143) | NAS 默认使用已连接电脑的本地算力转写，用户可手动选择 ASR 接口。 |
| [0.2.2](https://github.com/Liu-Bot24/course-navigator/commit/53537d1e4ee80fc8bb0ca4db565492e3bdf4bcf8) | 启动器可切换本机和 NAS 网页服务，支持直接编辑共享课程库。 |
| [0.2.1](https://github.com/Liu-Bot24/course-navigator/commit/522b795f99bdfcd25ae14cbb45822916233be89c) | 增加可选的双向同步，按课程选择内容并记住决定。 |
| [0.2.0](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.0) | 桌面端开始内置 Rust 服务，沿用原有课程和设置。 |

[v0.2.1-arm64.1](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.1-arm64.1) 是基于 0.2.0 的 Windows ARM64 预发布安装包，不包含后来加入的 NAS 同步。

## 0.2.0 更新内容

以下是 0.2.0 相对 0.1.9 的主要改进。课程、字幕、学习材料和设置的用法不变，升级后原有课程库和设置可以直接继续使用。

- 本地服务内置：本地服务改为内置在桌面应用里，首次启动不再联网准备 Python 环境，也不再占用约 750 MB 的 Python 运行环境。
- 安装包更小：Windows 安装包从约 105 MB 减到约 33 MB，macOS 安装包从约 110 MB 减到约 49 MB；安装后的程序目录从约 400 MB 减到约 58 MB。
- 启动更快：点「启动」后不到 1 秒即可使用。
- 占用更少：关闭启动器面板后，面板占用的内存会释放；此时服务照常运行，启动器整体约 50 MB，0.1.9 约 500 MB。
- 本地 ASR：改用 whisper.cpp，Apple Silicon Mac 上使用 GPU 加速；模型约 148 MB，首次使用本地 ASR 时下载。
- 设置位置：升级后设置保存在用户数据目录的 `settings.env`。旧版设置和运行目录保留；回退到 0.1.9 时，设置恢复到升级前的值。
## 0.1.9 更新内容

以下是 0.1.9 相对 0.1.8 的主要改进。

- ASR 校正：校正文字里含有 `$&`、`$$` 这类带 `$` 的写法时，会原样写入字幕，不再被替换成别的内容或被悄悄忽略。
- 滚动字幕：同一句字幕连续重复出现时，后面的内容不再整段重复一遍。
- 课程列表顺序：有序号和没序号的课程混在一起时，有序号的排在前面，其余按添加时间从新到旧，列表顺序和后台保持一致，不再随加载顺序变化。
- 整课学习材料：字幕长度超过模型上下文、且各行长短差别很大时，送给模型的摘录不再超出上下文长度；单独一行就超长时会截断并注明。
- 视频来源：域名只是带有 bilibili.com 字样的其他网站，不再被误认为哔哩哔哩，播放和导出时会保留它的视频地址。

## 0.1.8 更新内容

以下是 0.1.8 相对 0.1.7 的主要改进。

- YouTube 字幕不再重复：修复了 0.1.7 中 YouTube 自动字幕每句话出现两次的问题，翻译和学习材料的模型用量也随之回到正常。用 0.1.7 获取过 YouTube 自动字幕的课程需要重新获取字幕才会恢复；重新获取后，该课的学习材料要重新生成。
- 旧学习材料继续可用：0.1.6 及更早版本生成的学习材料，现在可以单项重新生成，不再误报「输出语言、课程内容或缓存版本已变化」。
- 编辑不丢失：保存字幕会清空这门课的译文时，先问你是否继续；上传本地字幕覆盖已有字幕前会确认；ASR 校正预览里某一行无法读取时，原字幕保持不变，并标出出错的行；离开 ASR 校正工作台时，如果还有未保存的修改或正在进行的校正，会先询问，离开后校正会停止；其他课程的后台任务完成后，不会再切走工作台里打开的课程。
- 学习材料生成更可靠：没有可用模型或没有字幕时会直接提示，不会再用占位内容覆盖已有的学习材料；模型回复里带代码块时也能正确读取，编程类课程不再因此失败；语义分块会要求模型按秒给出时间，减少退回按固定时长分块。
- ASR 校正：可以在工作台里设置建议的最低置信度，默认 80%，低于它的建议不显示。
- 课程包更安全：导出 YouTube 和哔哩哔哩课程时，不再带出包含你网络地址的播放链接；导入课程包时，以 `-` 开头的来源地址会被拒绝。
- 启动更稳：服务已在运行时再点「启动」，会直接使用正在运行的服务；同一时间只能打开一个启动器；启动器会把每一步写进带时间的日志 `launcher.log`，启动卡住时能看出卡在哪一步；内置媒体工具安装失败时会说明原因。
- 其他：再次点击同一个时间戳也会跳转；首次配置模型时，新增档案后保存不再失败，相关报错改为中英文说明。

## 0.1.7 更新内容

以下是 0.1.7 相对 0.1.6 的主要改进。

- 启动更顺畅：启动或停止服务时窗口不再卡住；服务启动失败时会直接说明原因，并告诉你完整日志的位置。
- 安装更轻：桌面应用直接打开课程页面，不再额外运行一个网页服务；升级后会自动清理旧版本留下的多余文件，腾出数百 MB 空间。
- 课程资料更安全：课程资料 Workspace 不能放在应用安装目录里，升级应用也不会删除它；服务运行时不能切换资料位置，避免资料在使用中被移动。
- 清理和设置更可靠：服务正在使用的音频缓存不会被误删，服务没有响应时会暂停清理并提示；服务运行时修改模型设置会立即同步，同步失败会明确提示重启后生效。
- 本机服务更安全：其他网页无法在后台操控你电脑上的 Course Navigator。开放给局域网使用时，请用 IP 地址或电脑名（例如 `my-pc.local`）访问。
- 任务不再卡死：网站长时间没有响应时，获取视频信息和字幕会在 3 分钟后停止并提示检查网络；取消任务会彻底结束下载和转写。
- 字幕更准确：YouTube 自动字幕滚动显示时产生的重复内容会被合并，真正重复说出的话会保留；纯数字字幕行和没有空行分隔的字幕文件也能正确读取；保存字幕修改后会保留字幕语言，不再触发不必要的翻译。
- 编辑不丢失：保存过程中继续输入的字幕修改会保留；课程库加载失败时会自动重试，不会覆盖已有内容；在 ASR 校正预览里手动改过的地方会按你的修改保留。
- 链接识别更准：带分集参数的链接（例如哔哩哔哩的 `?p=2`）会被识别为不同视频，分享和追踪参数会被忽略。
- 其他：课程较多时课程库打开更快；导出的 cookies 文件中带 HttpOnly 标记的登录信息也能正确读取。

## 运行要求

桌面版内置本地服务和媒体工具，首次启动无需安装 Python 或下载服务依赖。本地 ASR 模型在首次使用时下载。升级后设置保存在用户数据目录的 `settings.env`，旧版设置和运行目录保留供回退。回退到 0.1.9 时，模型等设置会恢复到升级前的值。

从源码运行需要以下工具。

- Node.js 20 系列需 20.19 或更新版本；Node.js 22 及更新大版本需 22.12 或更新版本，并包含 npm。
- Rust stable 和 Cargo。
- `ffmpeg`，启动时可选，但本地视频缓存、音频提取和媒体转换需要它。
- `curl`，启动脚本用于检查服务是否就绪。

从源码运行时，需另行安装官方独立版 `yt-dlp` 和 QuickJS-NG（`qjs`）。也可设置 `COURSE_NAVIGATOR_JS_RUNTIME=node` 或 `deno` 使用已安装的运行时。

缺少 `ffmpeg` 时应用仍可启动。需要视频缓存或本地音频流程时，可用系统包管理器安装：

```bash
# macOS
brew install ffmpeg

# Ubuntu 或 Debian
sudo apt install ffmpeg

# Windows
winget install Gyan.FFmpeg
```

## 快速开始

```bash
git clone https://github.com/Liu-Bot24/course-navigator.git
cd course-navigator
npm start
```

启动命令会安装依赖、按需创建本地设置文件，并启动 API 与网页应用。缺少 `ffmpeg` 时会提示警告但继续运行。

从源码运行本地 ASR 时，先安装 Rust、CMake、libclang 和 C++ 编译工具，再运行一次 `node scripts/build-asr-worker.mjs`。桌面安装包已包含转写程序。

打开：

```text
http://127.0.0.1:15173
```

在终端按 `Ctrl+C` 可同时停止两个服务。

## macOS 本地安装

当前 macOS 安装包和 Homebrew Cask 支持 Apple Silicon Mac，暂不提供 Intel Mac 版本。

如果你已安装 Homebrew，可以从 [GitHub Release](https://github.com/Liu-Bot24/course-navigator/releases/latest) 安装 App：

```bash
brew tap liu-bot24/course-navigator https://github.com/Liu-Bot24/course-navigator
brew install --cask liu-bot24/course-navigator/course-navigator
```

以后通过 Homebrew 升级：

```bash
brew update
brew upgrade --cask liu-bot24/course-navigator/course-navigator
```

也可以下载 macOS 安装包，打开 DMG 后将 `Course Navigator.app` 拖到 `Applications`，再从应用程序中启动。

未公证版本首次打开时，macOS 可能需要你在 `系统设置` → `隐私与安全性` 中选择 `仍要打开`。确认安装包来源可信后，通过一次即可正常使用。

完整安装说明见 [macOS 本地安装](docs/mac-install.md)。

## Windows 本地安装

从[最新正式版](https://github.com/Liu-Bot24/course-navigator/releases/latest) 下载与电脑匹配的安装包。在「设置 → 系统 → 系统信息 → 系统类型」中查看处理器架构。

- Intel 或 AMD 的 x64 电脑请选择 `windows-x64-setup.exe` 结尾的文件。
- Windows 11 ARM64 电脑请选择 `windows-arm64-setup.exe` 结尾的文件。

下载安装器后运行，按向导完成安装，再从开始菜单启动 `Course Navigator`。安装包已内置运行所需的工具，包括视频缓存和音频提取用到的 `ffmpeg`，无需另外安装。

Release 页面同时提供 `.sha256` 校验文件，可用于核对下载完整性。

<details>
<summary>从源码构建 Windows ARM64 安装包</summary>

在 x64 Windows 上安装 x64 Node.js、Git for Windows、Rust、Visual Studio 的 ARM64 C++ 生成工具和 Windows SDK。使用面向 ARM64 的开发者终端，确保 `clang-cl`、CMake 和 Ninja 在 PATH 中。在项目根目录运行

```powershell
rustup target add aarch64-pc-windows-msvc
npm ci
npm --prefix launcher ci
npm run launcher:build:windows:arm64
```

安装包位于 `launcher/src-tauri/target/aarch64-pc-windows-msvc/release/bundle/nsis/`。不同架构共用打包资源目录，请依次构建。

</details>

## AI 配置

不配置模型时，仍可提取、浏览和编辑字幕。生成学习地图有两种方式。可以把任务交给已配对的本机 Agent，使用它的模型和额度，也可以通过课程页面的按钮使用已配置的 API。

### 连接本机 Agent

1. 在桌面启动器选择本机库或 NAS 中心库并打开课程库。使用 NAS 时，启动器和 NAS 服务都需要支持 Agent 连接。
2. 在启动器右上角点 **连接 Agent → 复制配对提示词**，把完整提示词发给同一台电脑、同一系统用户下的 AI 助手。每份邀请只能申请一次，10 分钟内有效。
3. 回到启动器，核对申请名称和 Agent 返回的六位码，确认一致再点 **批准连接**。名称由申请方自报。默认只补缺失的内容。已连接的 Agent 可以在这里撤销。
4. 正常打开一节课并获取字幕，随后可以直接对 Agent 说「找出已有字幕、还没有学习地图的课程。如果只有一节，就用高保真模式生成中文学习地图。若有多节，先让我选。」不需要点击网页上的生成按钮。

Agent 根据课程导航给出的步骤生成简介、导览、初学和进阶建议、大纲、解读及回顾，必要时翻译标题和字幕。默认使用标准模式。结果通过校验后保存在当前库，网页会显示进度并更新材料。任务过程中修改了字幕或已有材料，程序会停止写入，以免覆盖修改。只有在配对时允许重做，并且任务明确指定要替换的栏目时，才可以替换已有内容。

连接随启动器选中的课程来源切换。授权允许查看目录和读取任务所需的字幕、课程信息及材料。请只批准可信的 Agent，并确认其模型服务可以处理这些内容。课程导航不会为这些步骤调用应用内的模型 API。费用和数据处理取决于 Agent 自己使用的模型。

客户端需要支持本机命令，推荐使用 [MCP 标准输入输出连接](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)。申请成功后，Course Navigator 会返回本机可执行路径和 MCP 参数。无法动态加载 MCP 的客户端可以通过同一程序的命令行入口完成任务。仅能收发聊天消息、不能调用本机工具的客户端无法自行配对。短暂中断后，保持课程服务运行，让同一个 Agent 查找进行中的任务并继续。单个步骤等候 30 分钟后会取消，关闭课程服务也会中断任务。

### 使用应用内的 API

从网页发起的 AI 翻译、学习地图和 ASR 校正仍使用模型档案。

在应用设置中新建模型档案，选择服务格式，填写 API 地址、模型名称和 API Key，再分配给需要的任务：

| 任务 | 用途 |
| --- | --- |
| 字幕模型 | 字幕翻译和标题翻译 |
| 学习模型 | 解读和回顾文本 |
| 结构模型 | 上下文摘要、语义分块、导览和大纲 |
| ASR 校正模型 | ASR 校正工作台中的修改建议 |

模型档案支持：

| 服务格式 | 常见 API 地址 |
| --- | --- |
| OpenAI 兼容格式 | `https://api.openai.com/v1` 或其他兼容端点 |
| Anthropic 格式 | `https://api.anthropic.com/v1` 或兼容 Anthropic 的端点 |

应用也会读取可选环境配置：

| 配置项 | 作用 | 默认值 |
| --- | --- | --- |
| `COURSE_NAVIGATOR_WORKSPACE_DIR` | 课程资料 Workspace，保存课程记录、AI 学习材料、导入视频和本地视频缓存 | `course-navigator-workspace` |
| `COURSE_NAVIGATOR_DATA_DIR` | 本地运行数据目录，保存字幕提取和 ASR 过程文件 | `.course-navigator` |
| `COURSE_NAVIGATOR_LLM_BASE_URL` | 可选的单模型 API 地址 | 空 |
| `COURSE_NAVIGATOR_LLM_API_KEY` | 可选的单模型 API Key | 空 |
| `COURSE_NAVIGATOR_LLM_MODEL` | 可选的单模型名称 | 空 |
| `COURSE_NAVIGATOR_ASR_SEARCH_ENABLED` | 是否启用搜索辅助 ASR 校正 | `false` |
| `COURSE_NAVIGATOR_ASR_SEARCH_PROVIDER` | ASR 搜索校验服务 | `tavily` |
| `COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT` | 每次查询返回的搜索结果数 | `5` |
| `COURSE_NAVIGATOR_ASR_MIN_CONFIDENCE` | ASR 校正建议的最低置信度（0–100），低于它的建议不显示 | `80` |
| `COURSE_NAVIGATOR_TAVILY_API_KEY` | Tavily API Key | 空 |
| `COURSE_NAVIGATOR_FIRECRAWL_BASE_URL` | Firecrawl API 地址 | 空 |
| `COURSE_NAVIGATOR_FIRECRAWL_API_KEY` | Firecrawl API Key | 空 |
| `COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER` | 在线 ASR 服务，可选 `none`、`xai`、`openai`、`groq`、`custom` | `none`，有可用 Key 时会自动选择 |
| `COURSE_NAVIGATOR_XAI_ASR_API_KEY` | xAI 在线 ASR API Key | 空 |
| `COURSE_NAVIGATOR_OPENAI_ASR_API_KEY` | OpenAI Whisper API Key | 空 |
| `COURSE_NAVIGATOR_GROQ_ASR_API_KEY` | Groq Whisper API Key | 空 |
| `COURSE_NAVIGATOR_CUSTOM_ASR_BASE_URL` | 自定义在线 ASR 接口地址 | 空 |
| `COURSE_NAVIGATOR_CUSTOM_ASR_MODEL` | 自定义在线 ASR 模型名称 | 空 |
| `COURSE_NAVIGATOR_CUSTOM_ASR_API_KEY` | 自定义在线 ASR API Key | 空 |
| `COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED` | ASR 过程音频缓存超过 500M 时是否自动清理 | `true` |

Firecrawl 可使用官方服务或自托管服务：

| 使用方式 | Firecrawl 地址 | API Key |
| --- | --- | --- |
| 官方服务 | `https://api.firecrawl.dev` | 填写 Firecrawl 官方后台生成的 API Key |
| 自托管服务 | 你的 Firecrawl 服务地址，例如 `http://192.168.1.10:3002` | 开启鉴权时填写；未开启可留空 |

Firecrawl 地址可只填服务根地址。Course Navigator 请求搜索时会自动使用 `/v1/search`，例如 `https://api.firecrawl.dev` 会请求 `https://api.firecrawl.dev/v1/search`。

在线 ASR 可在应用设置里配置。预设服务只需填写 API Key；自定义接口需要接口地址、模型名称和 API Key。ASR 会尽量生成视频源语言字幕，翻译仍由后续字幕翻译功能完成。

一键启动脚本支持自定义本地端口：

| 配置项 | 作用 | 默认值 |
| --- | --- | --- |
| `COURSE_NAVIGATOR_API_HOST` | API 监听地址 | `127.0.0.1` |
| `COURSE_NAVIGATOR_API_PORT` | API 端口 | `18000` |
| `COURSE_NAVIGATOR_WEB_HOST` | 网页应用监听地址 | `127.0.0.1` |
| `COURSE_NAVIGATOR_WEB_PORT` | 网页应用端口 | `15173` |

## 视频访问模式

Course Navigator 支持三种提取模式：

| 模式 | 适用场景 |
| --- | --- |
| 普通模式 | 视频公开，可直接访问 |
| 浏览器登录状态 | 视频可在浏览器观看，需要复用登录状态 |
| Cookies 文件 | 已为目标网站导出 cookies 文件 |

支持的网站、字幕语言和自动字幕可用性取决于 `yt-dlp` 和视频平台本身。

如果平台改版后无法提取，在桌面启动器的「运行环境」中点「更新视频提取器」。更新通过校验后，新任务会使用新版，正在运行的任务继续使用原版本。遇到兼容问题，可点「回退上一版本」。更新不会改变视频平台的登录要求。

`浏览器登录状态` 默认使用 `chrome`；`Cookie 来源` 留空时也会按 `chrome` 处理。需要指定来源时，可填写：

| Cookie 来源 | 说明 |
| --- | --- |
| `chrome` | Chrome 默认配置，也是初始值 |
| `chrome:Default`、`chrome:Profile 1` | 指定 Chrome 用户配置 |
| `safari`、`firefox` | 使用 Safari 或 Firefox 的登录状态 |
| `brave`、`chromium`、`edge`、`opera`、`vivaldi`、`whale` | 其他当前支持的浏览器 |

## 字幕来源

| 字幕来源 | 适用场景 |
| --- | --- |
| 原字幕优先 | 优先下载平台已有字幕，缺失时回退到本地 ASR |
| 本地 ASR | 在本机用语音识别生成带时间戳字幕 |
| 在线 ASR | 使用已配置的在线语音识别服务生成带时间戳字幕 |
| 本地上传 | 上传已有 TXT、MD、SRT、VTT 等字幕文本文件 |

首次使用本地 ASR（包括自动回退）会从 Hugging Face 下载约 148 MB 的多语言模型，保存在用户数据目录。下载时可以停止字幕提取，下次使用时会续传。下载完成后可离线转写本地视频，音频留在本机。需要换下载地址时，把 `COURSE_NAVIGATOR_WHISPER_MODEL_URL` 设为同一份 `ggml-base.bin` 的直链。已有旧版 Whisper 的用户仍可用 `COURSE_NAVIGATOR_WHISPER_BINARY` 指定命令行程序。

提示：哔哩哔哩等平台读取平台原字幕时可能需要登录状态。如果原字幕获取失败或一直没有结果，请先在 Chrome、Safari、Firefox 等浏览器中登录对应网站，再回到 Course Navigator，把视频访问模式切到 `浏览器登录状态`；必要时也可以改用 `Cookies 文件`。

YouTube 在已登录时也可能限制提取频率（HTTP 429），遇到限流请稍后再试。浏览器也可能限制其他应用读取登录状态。

在 Windows 或 Mac 客户端中选「本机浏览器」和「原字幕优先」，点击「获取字幕」。如果提示等待文字稿，请在所选浏览器中打开同一视频，展开 YouTube 的「内容转文字」，清空文字稿搜索框并保持标签页选中。客户端最多等待 60 秒，只读取匹配视频的文字稿。部分浏览器无法提供完整正文。

在 macOS 27.3 上，如果没有出现授权提示，请打开「系统设置 → 隐私与安全性 → 系统与 App 保护覆盖」，点「＋」添加 Course Navigator，再点「选取 App」添加所用浏览器。无需授予整台 Mac 的控制权限。使用 NAS 库时，读取工作仍由打开课程库的电脑完成。无需安装浏览器扩展。

提示：YouTube 等平台的嵌入播放器（iframe）可能会继承浏览器扩展注入的字幕或翻译层，例如沉浸式翻译、自动字幕翻译插件。如果在 Course Navigator 中看到两层字幕或双重翻译，请回到 YouTube 官网页面，在对应扩展中关闭该站点的自动翻译或字幕增强后，再刷新 Course Navigator 播放器。

## 课程管理

课程库可按专辑管理视频，编辑课程和专辑名称，调整课程顺序，复制来源链接，删除课程记录，并管理在线课程的本地视频缓存。对导入的本地视频，视频文件属于课程资料；删除课程会同步删除这份视频文件。专辑适合课程列表、讲座系列、访谈合集或长期学习项目。

## AI 学习材料

字幕可用后，Course Navigator 可按选择的输出语言生成学习材料：

- 导览：前置知识、思考提示、复习建议和快速导读。
- 初学学习建议：提示刚接触该领域的学习者应该重点观看的内容。
- 进阶学习建议：帮助已有基础的学习者判断哪些内容可快速浏览，哪些内容值得复习。
- 大纲：带时间戳的可导航结构。
- 解读：按主要学习块展开的解释性笔记。
- 回顾：更完整、适合细读的文本版本。

你可以选择标准或高保真详细程度。标准模式更快，高保真模式会保留更多语义细节。

## ASR 校正

ASR 校正工作台用于处理自动语音识别生成的字幕，并使用与主工作台相同的模型档案库。

![ASR 校正工作台](docs/images/course-navigator-asr-correction.jpg)

你可以：

- 直接编辑字幕文本，
- 添加术语、人名、产品名和常见 ASR 错误作为参考信息，
- 生成定点 AI 校正建议，
- 并排查看原文和修改后预览，
- 在高亮修改上悬停查看理由、证据，并接受或拒绝，
- 在右侧建议区集中审阅所有建议，
- 设定最低置信度，把把握不足的建议挡在列表外（默认 80%），
- 按置信度排序，
- 一键接受高于指定置信度的建议，
- 开启接受后自动保存，
- 在手动编辑或接受一轮建议后再次执行 AI 校正，
- 需要外部证据时开启 Tavily、官方 Firecrawl 或自托管 Firecrawl 搜索校验。

接受后的修改可保存回视频工作台，作为主字幕列表中的校正字幕使用。

## 手动启动

推荐使用一键启动。如需分开启动服务：

```bash
npm install
npm run dev:api
```

再打开另一个终端运行：

```bash
npm run dev
```

## 隐私与数据

Course Navigator 会把课程记录、学习材料、导入视频和本地视频缓存保存在课程资料 Workspace 中。字幕提取、ASR 中间文件和本地设置保存在本地运行数据目录中。升级到 Workspace 存储后，应用会保留已有课程资料并迁移到新的资料位置。

使用 AI 翻译、课程分析或 ASR 校正时，相关字幕文本和上下文会发送给你配置的模型服务。开启搜索辅助 ASR 校正后，搜索查询会发送给你配置的搜索服务。请把 API Key 保存在自己的电脑上，并选择你信任的服务提供方。

完整说明见 [PRIVACY.md](PRIVACY.md)。

## 许可证与安全

Course Navigator 使用 [MIT License](LICENSE) 发布。安全问题和负责任披露方式见 [SECURITY.md](SECURITY.md)。
