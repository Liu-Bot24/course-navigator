# Course Navigator

![Stars](https://img.shields.io/github/stars/Liu-Bot24/course-navigator?style=flat&label=Stars&cache=20260704) ![Forks](https://img.shields.io/github/forks/Liu-Bot24/course-navigator?style=flat&label=Forks&cache=20260704) ![Views 14d](https://github-stats.liu-qi.cn/api/badge/Liu-Bot24/course-navigator/views14d.svg?v=4) ![Clones 14d](https://github-stats.liu-qi.cn/api/badge/Liu-Bot24/course-navigator/clones14d.svg?v=4) ![Downloads](https://img.shields.io/github/downloads/Liu-Bot24/course-navigator/total?style=flat&label=Downloads&cache=20260704) ![Release](https://img.shields.io/github/v/release/Liu-Bot24/course-navigator?style=flat&label=Release&cache=20260704)

[中文说明](README.md)

![Course Navigator banner](docs/images/course-navigator-banner-en.jpg)

Course Navigator is a video course workspace that turns subtitles into a navigable study experience. Paste a video URL or import a local video, extract subtitles, review the transcript beside the video, organize lessons into collections, and use AI to translate, analyze, and correct ASR text.

It is built for learners, researchers, and course-heavy teams who need to understand long videos quickly, keep course material organized, and jump back to the right moment during review.

## Downloads and installation

Desktop and NAS releases are at **0.2.6**. Android TV has its own version, **1.1.2**. For a single computer, install the desktop app and use the local library. Each file has a matching `.sha256` checksum on [GitHub Releases](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.6).

| Device | Download | Getting started |
| --- | --- | --- |
| Windows on Intel or AMD | [x64 installer](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-windows-x64-setup.exe) | [Install the desktop app](#windows-local-install). It starts with a local library. |
| Windows 11 on Arm | [ARM64 installer](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-windows-arm64-setup.exe) | Run the app and local speech recognition natively on Arm. |
| Mac with Apple silicon | [ARM64 disk image](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-macos-arm64.dmg) | [Homebrew installation](docs/mac-install.en.md) is also available. The app has an ad hoc signature and has not been notarized by Apple. |
| Android TV running Android 8 or later | [TV 1.1.2 APK](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-TV-1.1.2.apk) | [Connect to an SMB share](android-tv/README.md) for read-only playback and study. |
| NAS running x86-64 Linux | [Docker image](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/Course.Navigator-0.2.6-nas-linux-amd64.tar.gz) · [compose.yaml](https://github.com/Liu-Bot24/course-navigator/releases/download/v0.2.6/compose.yaml) | [Deploy the web app](docs/nas.md) to edit a shared library from multiple devices. |

The earlier iPhone and iPad client lives on a [separate branch](https://github.com/Liu-Bot24/course-navigator/tree/codex/ipad-ios-app). This release has no iOS installer.

## What's New in 0.2.6

- **Use your own AI agent to build study maps.** Choose a local or NAS library, open **连接 Agent** in the launcher and send the pairing prompt to your agent. Verify the name and code before approving it. A [paired agent using MCP or local commands](#pair-a-local-agent) can find courses with subtitles but no study map and finish them in standard or high-fidelity mode. The agent uses its own model and quota. You can still use the in-app API settings.
- **Copy a whole study tab.** Click the active Guide, Outline, Interpretation or Detailed tab again for Markdown. Double-click for plain text. Click the transcript heading to copy all original, translated or bilingual lines with timestamps, following the selected view.
- **Use the computer that opened the NAS library to get subtitles and video.** The desktop app can fetch subtitles and cache videos from YouTube and Bilibili, then save the results on the NAS. Browser cookies stay on the computer in local browser mode. If YouTube restricts extraction, follow the prompt to [open the matching video’s transcript](#subtitle-sources) in the selected browser. No extension is required.
- **NAS playback and extraction fixes.** This release addresses YouTube embedded player error 153 and allows the extractor to start when the NAS blocks execution in its temporary directory.

### Upgrading from 0.2.0

- **Share courses across computers.** Since 0.2.1, [two-way SMB sync](docs/center-and-tv.md) lets each computer keep its own library and remembers what to sync for each course. Since 0.2.2, the [NAS web app](docs/nas.md) can edit the shared library directly. SMB sync and TV playback both work without the web service.
- **Transcribe on a connected computer.** Since 0.2.3, the NAS uses Whisper on a connected desktop by default and saves the transcript in the shared library. An ASR API is also available from the subtitle source menu.
- **Choose how to study.** Versions 0.2.4 and 0.2.5 added advice for beginners and experienced learners, a time-linked outline, explanations of how and when ideas apply, and a chronological recap with the instructor’s examples, demonstrations and reasoning. Longer passages can include subheadings. Upgrading leaves existing materials intact.
- **Watch and read on TV.** [Android TV 1.1.2](android-tv/README.md) can widen the reading pane and follow playback through interpretations and recaps. Seeking from a subtitle keeps the remote focus on that line. Press OK to replay it or Down to select the next one. Choose original, translated or bilingual text independently of the video captions.

## Interface Preview

![Course Navigator video course workspace](docs/images/course-navigator-workspace.jpg)

## Highlights

New installations use a local workspace. To share courses, turn on **启用 NAS** in **启动器设置**. You can then [sync selected content](docs/center-and-tv.md) or connect to the [NAS web service](docs/nas.md) to edit one shared library directly. Android TV reads the SMB share without requiring a desktop or a web service.

- Course library and workspace: organize lessons into collections, edit titles and order, import local videos, cache online videos, and keep course records, AI study material, and local video files in one workspace.
- Course package sharing: import or export single lessons and full collections with corrected subtitles, translated subtitles, AI study material, notes, collection names, and lesson order.
- Subtitle acquisition: extract platform subtitles with `yt-dlp`, or use local upload, local ASR, online ASR, source-first fallback, and Simplified Chinese normalization.
- Video access: use direct access for public videos, or reuse browser login and cookies files for sites that require authentication.
- Playback and review: link video playback with transcripts, jump by timestamp, use bilingual subtitle views, navigate timestamps, and translate subtitles and titles.
- AI study maps: generate a guide, outline, interpretation, and detailed notes with standard or high-fidelity detail, plus beginner and advanced learning suggestions.
- ASR correction workbench: use reference terms, targeted AI suggestions, before/after comparison, hover reasons, confidence sorting, threshold acceptance, and auto-save.
- Search validation: optionally validate ASR correction candidates with Tavily, hosted Firecrawl, or self-hosted Firecrawl.
- Model profiles: share one model profile library across translation, study generation, and ASR correction, with OpenAI-compatible and Anthropic formats.

When speech recognition is needed, the NAS uses Whisper on a connected computer by default. Select **ASR API** under **Subtitle source** to use a configured service instead. Both options save captions directly to the NAS without a library sync.

## Versions and branches

Desktop and NAS development follows **`main`**, currently at **0.2.6** in source. See [GitHub Releases](https://github.com/Liu-Bot24/course-navigator/releases/latest) for installers. Installers and the Homebrew cask follow published releases and can lag behind the source tree.

| Branch | Purpose |
| --- | --- |
| [main](https://github.com/Liu-Bot24/course-navigator/tree/main) | Desktop app, web interface, NAS service, and the read-only [Android TV client](android-tv/README.md). Desktop and NAS share the Rust backend. The TV client has its own version number. |
| [legacy/python-0.1.9](https://github.com/Liu-Bot24/course-navigator/tree/legacy/python-0.1.9) | Archive of [v0.1.9](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.1.9), the last stable desktop release with a Python backend. |
| [codex/ipad-ios-app](https://github.com/Liu-Bot24/course-navigator/tree/codex/ipad-ios-app) | Earlier iPhone and iPad client with a separate version history. |

### 0.2.x source history

| Version | Changes |
| --- | --- |
| [0.2.6](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.6) | Pair an agent to build study maps, copy study tabs and timestamped transcripts, and fetch subtitles and videos from a desktop for the NAS. Includes Android TV 1.1.2 and a NAS image. |
| [0.2.5](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.5) | Study guides include exercises with self-checks and optional timestamps for questions. Outlines use short descriptions. Interpretations explain ideas and conditions, while recaps follow the class in order, including demonstrations and derivations. Existing materials stay intact. |
| [0.2.4](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.4) | New installations use a local library by default. NAS access is optional. Study material improvements cover advice for both experience levels, transcript-based outline navigation, interpretation, and chronological recaps with optional subheadings for longer passages. |
| [0.2.3](https://github.com/Liu-Bot24/course-navigator/commit/96e1251643a7a40c54fa06e8a62db50331816143) | The NAS uses a connected desktop for transcription by default. Users can select an ASR API instead. |
| [0.2.2](https://github.com/Liu-Bot24/course-navigator/commit/53537d1e4ee80fc8bb0ca4db565492e3bdf4bcf8) | The launcher can open the local app or the NAS web service for direct access to a shared library. |
| [0.2.1](https://github.com/Liu-Bot24/course-navigator/commit/522b795f99bdfcd25ae14cbb45822916233be89c) | Optional two-way sync remembers which courses and content to sync. |
| [0.2.0](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.0) | The desktop app embeds the Rust service and retains existing courses and settings. |

The Windows ARM64 preview [v0.2.1-arm64.1](https://github.com/Liu-Bot24/course-navigator/releases/tag/v0.2.1-arm64.1) was built on 0.2.0 and predates NAS sync.

## What's New in 0.2.0

These are the main improvements in 0.2.0 over 0.1.9. Courses, subtitles, study material and settings work as before, and an upgrade keeps your existing course library and settings.

- Built-in local service: the local service now runs inside the desktop app. First launch no longer downloads a Python environment, and the roughly 750 MB Python runtime is no longer needed.
- Smaller installers: the Windows installer shrinks from about 105 MB to about 33 MB and the macOS installer from about 110 MB to about 49 MB; the installed program folder shrinks from about 400 MB to about 58 MB.
- Faster start: the service is ready less than a second after you select Start.
- Lower memory use: closing the launcher panel frees the memory it used; the service keeps running and the launcher then uses about 50 MB in total, compared with about 500 MB in 0.1.9.
- Local ASR: now uses whisper.cpp, with GPU acceleration on Apple Silicon Macs; the model, about 148 MB, downloads the first time you use local ASR.
- Settings location: after the upgrade, settings are stored in `settings.env` in your app data directory. Previous settings and the old runtime folder are kept; rolling back to 0.1.9 restores your pre-upgrade settings.
## What's New in 0.1.9

These are the main improvements in 0.1.9 over 0.1.8.

- ASR correction: correction text containing `$` sequences such as `$&` or `$$` is written into the subtitles as typed, instead of being replaced with other text or silently ignored.
- Rolling captions: when the same caption repeats several times in a row, the following text is no longer repeated in full.
- Course list order: when numbered and unnumbered courses are mixed, numbered courses come first and the rest follow newest first, matching the service's order instead of depending on the order courses were loaded.
- Whole-course study material: when the transcript is longer than the model's context window and its lines differ a lot in length, the excerpt sent to the model no longer exceeds the context window; a single line that is too long on its own is cut and marked as cut.
- Video sources: other sites whose domain merely contains bilibili.com are no longer mistaken for Bilibili, so playback and export keep their video address.

## What's New in 0.1.8

These are the main improvements in 0.1.8 over 0.1.7.

- No more doubled YouTube subtitles: 0.1.7 showed every phrase of YouTube auto captions twice, which also doubled model usage for translation and study material. This is fixed. Courses whose YouTube auto captions were fetched with 0.1.7 need their subtitles fetched again; after that, regenerate the course's study material.
- Older study material keeps working: study material generated by 0.1.6 or earlier can regenerate single sections again, instead of wrongly reporting that the output language, course content or cache version changed.
- Edits are not lost: saving subtitles that would clear the course's translation asks first; uploading a local subtitle file over existing subtitles asks for confirmation; when a line in the ASR correction preview cannot be read, the original subtitles stay unchanged and the line is marked; leaving the ASR correction workbench with unsaved edits or a running correction asks first, and the correction stops once you leave; a background task finishing on another course no longer switches away from the course open in the workbench.
- More reliable study material: with no usable model or no subtitles you are told so, and existing study material is no longer replaced with placeholder content; model replies that contain code blocks are read correctly, so programming courses no longer fail on them; semantic chunking asks the model for times in seconds, so it falls back to fixed-length chunks less often.
- ASR correction: set the minimum confidence for suggestions in the workbench (80% by default); suggestions below it are not shown.
- Safer course packages: exporting YouTube and Bilibili courses no longer includes playback links that carry your network address; importing a package rejects source addresses that start with `-`.
- Steadier start: pressing Start while the service is already running uses the running service; only one launcher can be open at a time; the launcher writes each step to a timestamped `launcher.log`, so a stuck start shows where it stopped; a failed install of the bundled media tools says why.
- Also: clicking the same timestamp again jumps again; on first model setup, saving after adding a profile no longer fails, and those errors now read in both Chinese and English.

## What's New in 0.1.7

These are the main improvements in 0.1.7 over 0.1.6.

- Smoother start: the window no longer freezes while services start or stop, and a failed start tells you why and where to find the full log.
- Lighter install: the desktop app opens the course pages directly instead of running a separate web server, and an upgrade removes files left over from older versions, freeing several hundred MB.
- Safer course data: the Workspace cannot be placed inside the app's install folder, upgrades never delete it, and it cannot be moved while the service is running.
- More reliable cleanup and settings: audio the service is using is never cleaned up, and cleanup pauses with a message when the service does not respond; model settings changed while the service runs take effect right away, or you are told they apply after a restart.
- Safer local service: other web pages cannot control Course Navigator on your computer in the background. When you open it to your local network, use the IP address or computer name (for example `my-pc.local`).
- No more stuck tasks: fetching video details and subtitles stops after 3 minutes when a site stops responding and asks you to check the network, and cancelling a task fully stops its download or transcription.
- More accurate subtitles: lines repeated by YouTube's scrolling auto captions are merged while phrases actually said twice are kept; numeric-only lines and files without blank lines between entries are read correctly; saving subtitle edits keeps the subtitle language, so no unneeded translation is triggered.
- Edits are not lost: changes typed while a save is in progress are kept; a library that fails to load is retried instead of overwriting your content; your own edits in the ASR correction preview are kept as you typed them.
- Better link matching: links with an episode parameter (such as Bilibili's `?p=2`) count as different videos, while sharing and tracking parameters are ignored.
- Also: the library opens faster with many courses, and cookies files keep HttpOnly login entries.

## Requirements

The desktop app includes the local service and media tools. First launch requires no Python installation or service dependency downloads. The local ASR model downloads on first use. Upgrades copy settings into `settings.env` in your app data directory and keep the previous runtime. Rolling back to 0.1.9 restores pre-upgrade model settings.

To run from source, install the following tools.

- Node.js 20.19+ on the Node 20 line, or Node.js 22.12+ on Node 22 and newer, with npm.
- Stable Rust with Cargo.
- `ffmpeg`, optional at startup but required for local video cache, audio extraction, and media conversion.
- `curl`, used by the start script to check service readiness.

To run from source, install standalone `yt-dlp` and QuickJS-NG (`qjs`). Set `COURSE_NAVIGATOR_JS_RUNTIME` to `node` or `deno` to use an installed alternative.

The app can start without `ffmpeg`. Install it when you need media cache or local audio workflows:

```bash
# macOS
brew install ffmpeg

# Ubuntu or Debian
sudo apt install ffmpeg

# Windows
winget install Gyan.FFmpeg
```

## Quick Start

```bash
git clone https://github.com/Liu-Bot24/course-navigator.git
cd course-navigator
npm start
```

To use local ASR from source, install Rust, CMake, libclang and a C++ toolchain, then run `node scripts/build-asr-worker.mjs` once. Desktop installers include the worker.

The start command installs dependencies, creates local settings when needed, and starts both the API and web app. If `ffmpeg` is missing, startup shows a warning and continues.

Open:

```text
http://127.0.0.1:15173
```

Press `Ctrl+C` in the terminal to stop both services.

## macOS Local Install

The current macOS installer and Homebrew Cask support Apple Silicon Macs. Intel Mac builds are not provided yet.

If you have Homebrew installed, you can install the app from the [GitHub release](https://github.com/Liu-Bot24/course-navigator/releases/latest):

```bash
brew tap liu-bot24/course-navigator https://github.com/Liu-Bot24/course-navigator
brew install --cask liu-bot24/course-navigator/course-navigator
```

To upgrade later with Homebrew:

```bash
brew update
brew upgrade --cask liu-bot24/course-navigator/course-navigator
```

You can also download the macOS installer, open the DMG, drag `Course Navigator.app` to `Applications`, and launch it from there.

For an unnotarized build, macOS may require `System Settings` → `Privacy & Security` → `Open Anyway` on first launch. Once you confirm the installer source and approve it, the app opens normally.

See [macOS Local Install](docs/mac-install.en.md) for the full install steps.

## Windows Local Install

Choose the installer for your PC from the [latest stable release](https://github.com/Liu-Bot24/course-navigator/releases/latest). Check **Settings → System → About → System type** to identify your processor.

- On Intel or AMD x64 PCs, download the file ending in `windows-x64-setup.exe`.
- On Windows 11 on Arm, download the file ending in `windows-arm64-setup.exe`.

Download and run the installer, follow the setup wizard, then launch `Course Navigator` from the Start menu. The installer includes the tools the app needs, including `ffmpeg` for video cache and audio extraction, so there is nothing else to install.

The release page also includes `.sha256` checksum files so you can verify the download.

<details>
<summary>Build the Windows ARM64 installer from source</summary>

On x64 Windows, install x64 Node.js, Git for Windows, Rust, Visual Studio's ARM64 C++ build tools and the Windows SDK. Open an ARM64-targeting developer shell with `clang-cl`, CMake and Ninja on PATH. Run these commands at the repository root.

```powershell
rustup target add aarch64-pc-windows-msvc
npm ci
npm --prefix launcher ci
npm run launcher:build:windows:arm64
```

Find the installer in `launcher/src-tauri/target/aarch64-pc-windows-msvc/release/bundle/nsis/`. Build one architecture at a time because they share the packaging directory.

</details>

## AI Setup

Course Navigator can extract, browse, and edit subtitles without an AI model. To build a study map, use a paired agent on your computer or the model profiles configured in the app.

### Pair a local agent

1. Open the local or NAS library in the desktop launcher. For a NAS library, both the launcher and the server need to support agent pairing.
2. In the launcher, choose **连接 Agent → 复制配对提示词**. Paste the invitation into a trusted AI client running on the same computer under the same OS account. Each invitation accepts one application within ten minutes.
3. Check the self-reported name and six-character code against the agent’s reply. Choose **批准连接** only if they match. By default the agent can fill gaps. Replacing existing material requires a separate grant and an explicit replacement request. Revoke access from the same panel.
4. Once a course has subtitles, ask your agent “Find courses with subtitles but no study map. If there’s just one, build its English study map in high-fidelity mode. Otherwise let me choose.” Leave the web generation button untouched.

The agent supplies the model responses for the same workflow, including the introduction, guide, beginner and advanced advice, outline, interpretation, recap, and any necessary translation. Standard mode is the default. The app validates and saves the result to the selected library. The web view shows progress and refreshes on save. A conflicting edit prevents the agent from overwriting the new material.

Authorization follows the source selected in the launcher. It permits listing courses and reading the subtitles, course information, and material needed for generation. The agent may send these to its own provider. Its model and quota apply. These jobs do not call the app’s model API.

The invitation returns a local [MCP stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) configuration and a command-line alternative. The AI client needs permission to run local commands. A chat-only client cannot pair on its own. To resume an interrupted conversation, keep the course service running and have the same agent look up its active jobs. A step times out after 30 minutes. Stopping the service interrupts unfinished jobs.

### Use model profiles

AI translation, study generation, and ASR correction started from the web interface use the configured profiles.

In the app settings, create a model profile, choose a provider format, enter the API address, model name, and API key, then assign profiles to the tasks you want:

| Task | What it does |
| --- | --- |
| Subtitle model | Subtitle and title translation |
| Study model | Interpretation and detailed study text |
| Structure model | Context summaries, semantic blocks, guide, and outline |
| ASR correction model | Correction suggestions in the ASR workbench |

Model profiles support:

| Provider format | Typical API address |
| --- | --- |
| OpenAI compatible | `https://api.openai.com/v1` or another compatible endpoint |
| Anthropic | `https://api.anthropic.com/v1` or a compatible Anthropic endpoint |

The app also reads optional environment settings:

| Setting | Controls | Default |
| --- | --- | --- |
| `COURSE_NAVIGATOR_WORKSPACE_DIR` | Course workspace for records, AI study material, imported videos, and local video caches | `course-navigator-workspace` |
| `COURSE_NAVIGATOR_DATA_DIR` | Local runtime data for subtitle extraction and ASR work files | `.course-navigator` |
| `COURSE_NAVIGATOR_LLM_BASE_URL` | Optional single-profile API address | Empty |
| `COURSE_NAVIGATOR_LLM_API_KEY` | Optional single-profile API key | Empty |
| `COURSE_NAVIGATOR_LLM_MODEL` | Optional single-profile model name | Empty |
| `COURSE_NAVIGATOR_ASR_SEARCH_ENABLED` | Enables search-assisted ASR correction | `false` |
| `COURSE_NAVIGATOR_ASR_SEARCH_PROVIDER` | Search provider for ASR validation | `tavily` |
| `COURSE_NAVIGATOR_ASR_SEARCH_RESULT_LIMIT` | Search results per query | `5` |
| `COURSE_NAVIGATOR_ASR_MIN_CONFIDENCE` | Minimum confidence (0–100) for ASR correction suggestions; lower ones are not shown | `80` |
| `COURSE_NAVIGATOR_TAVILY_API_KEY` | Tavily API key | Empty |
| `COURSE_NAVIGATOR_FIRECRAWL_BASE_URL` | Firecrawl API address | Empty |
| `COURSE_NAVIGATOR_FIRECRAWL_API_KEY` | Firecrawl API key | Empty |
| `COURSE_NAVIGATOR_ONLINE_ASR_PROVIDER` | Online ASR provider: `none`, `xai`, `openai`, `groq`, or `custom` | `none`; a configured key can be selected automatically |
| `COURSE_NAVIGATOR_XAI_ASR_API_KEY` | xAI online ASR API key | Empty |
| `COURSE_NAVIGATOR_OPENAI_ASR_API_KEY` | OpenAI Whisper API key | Empty |
| `COURSE_NAVIGATOR_GROQ_ASR_API_KEY` | Groq Whisper API key | Empty |
| `COURSE_NAVIGATOR_CUSTOM_ASR_BASE_URL` | Custom online ASR endpoint | Empty |
| `COURSE_NAVIGATOR_CUSTOM_ASR_MODEL` | Custom online ASR model name | Empty |
| `COURSE_NAVIGATOR_CUSTOM_ASR_API_KEY` | Custom online ASR API key | Empty |
| `COURSE_NAVIGATOR_ASR_CACHE_AUTO_CLEANUP_ENABLED` | Automatically cleans ASR audio work cache when it grows past 500 MB | `true` |

Firecrawl can use the hosted service or a self-hosted service:

| Mode | Firecrawl address | API key |
| --- | --- | --- |
| Hosted Firecrawl | `https://api.firecrawl.dev` | Use the API key from the Firecrawl dashboard |
| Self-hosted Firecrawl | Your Firecrawl service address, for example `http://192.168.1.10:3002` | Fill it in if authentication is enabled; otherwise leave it empty |

You can enter the service root URL. Course Navigator uses `/v1/search` for search requests, so `https://api.firecrawl.dev` becomes `https://api.firecrawl.dev/v1/search`.

Online ASR can be configured in app settings. Preset providers only need an API key; custom endpoints need a base URL, model name, and API key. ASR tries to produce subtitles in the source video language; translation remains a separate subtitle translation step.

The startup script supports custom local ports:

| Setting | Controls | Default |
| --- | --- | --- |
| `COURSE_NAVIGATOR_API_HOST` | API host | `127.0.0.1` |
| `COURSE_NAVIGATOR_API_PORT` | API port | `18000` |
| `COURSE_NAVIGATOR_WEB_HOST` | Web app host | `127.0.0.1` |
| `COURSE_NAVIGATOR_WEB_PORT` | Web app port | `15173` |

## Video Access

Course Navigator supports three extraction modes:

| Mode | Use when |
| --- | --- |
| Normal | The video is public and can be accessed directly |
| Browser login | The video works in your browser and needs your logged-in session |
| Cookies file | You already have an exported cookies file for the site |

Supported sites, subtitle languages, and automatic captions depend on `yt-dlp` and the source platform.

If a site changes, select **更新视频提取器** (Update video extractor) in the desktop launcher’s **运行环境** section. New tasks use the verified update. Running tasks keep their original version. Select **回退上一版本** to roll back. Sites may still require sign-in.

`Browser login` uses `chrome` by default; an empty `Cookie source` is also treated as `chrome`. To choose a specific source, use:

| Cookie source | What it uses |
| --- | --- |
| `chrome` | The default Chrome profile, also the initial value |
| `chrome:Default`, `chrome:Profile 1` | A specific Chrome profile |
| `safari`, `firefox` | Safari or Firefox login state |
| `brave`, `chromium`, `edge`, `opera`, `vivaldi`, `whale` | Other currently supported browsers |

## Subtitle Sources

| Source | Use when |
| --- | --- |
| Source first | Prefer platform subtitles and fall back to local ASR when they are missing |
| Local ASR | Generate timestamped subtitles on your machine |
| Online ASR | Generate timestamped subtitles with a configured online speech-to-text service |
| Local upload | Upload an existing TXT, MD, SRT, VTT, or similar subtitle text file |

The first local ASR job, including automatic fallback, downloads a multilingual model (about 148 MB) from Hugging Face to your user data directory. Stop subtitle extraction to pause the download. The next job resumes it. Once downloaded, local videos can be transcribed offline and audio stays on your computer. To use a mirror, set `COURSE_NAVIGATOR_WHISPER_MODEL_URL` to a direct link to the same `ggml-base.bin`. To use an existing Whisper CLI, set `COURSE_NAVIGATOR_WHISPER_BINARY` to its executable.

Tip: platforms such as Bilibili may require a logged-in session before platform subtitles can be read. If source subtitles fail to load or keep waiting, sign in to the site in Chrome, Safari, Firefox, or another supported browser first, then return to Course Navigator and set video access to `Browser login`; use `Cookies file` if needed.

YouTube can rate-limit downloads (HTTP 429) even when you are signed in. Wait before retrying. Your browser may also protect its login data from other applications.

With the Windows or Mac launcher, select your local browser and prefer original subtitles. If prompted after requesting subtitles, open the same YouTube video in that browser, choose **Show transcript**, clear the transcript search, and keep that tab selected. Course Navigator waits up to 60 seconds for a complete transcript from the matching video. Some browsers do not expose the full transcript.

On macOS 27.3, if no permission prompt appears, go to **System Settings → Privacy & Security → System & App Protection Override**. Click **+** to add Course Navigator, then **Choose Apps** and select the browser you use. Full control of the Mac is unnecessary. When using a NAS library, the computer that opened the library still reads the transcript. No browser extension is required.

Tip: embedded players such as YouTube iframes may inherit subtitle or translation overlays injected by browser extensions, including Immersive Translate or automatic caption translators. If Course Navigator shows two caption layers or double translation, open the video on YouTube, disable that extension's automatic translation or caption enhancement for the site, then refresh the Course Navigator player.

## Course Management

The library can group videos into collections, edit course and collection names, adjust lesson order, copy source links, remove records, and manage downloaded caches for online courses. For imported local videos, the video file is part of the course material; deleting the course also deletes that imported video file. Collections are useful for playlists, lecture series, interviews, or any long-running learning project.

## AI Study Material

After subtitles are available, Course Navigator can generate study material in the selected output language:

- Guide: prerequisites, prompts, review suggestions, and a quick orientation.
- Beginner learning suggestions: what new learners should watch closely.
- Advanced learning suggestions: what experienced learners can skim and what is still worth revisiting.
- Outline: a navigable structure linked to video timestamps.
- Interpretation: explanatory notes for the main learning blocks.
- Detailed notes: a fuller text version for careful review.

Choose standard or high-fidelity detail. Standard mode is faster; high-fidelity mode keeps more semantic detail.

## ASR Correction

The ASR correction workbench is designed for subtitles created by automatic speech recognition. It uses the same model profile library as the main workspace.

![ASR correction workbench](docs/images/course-navigator-asr-correction.jpg)

You can:

- edit the subtitle text directly,
- add reference information for known terms, people, products, and common ASR mistakes,
- generate targeted AI correction suggestions,
- compare the original text and corrected preview side by side,
- hover highlighted changes to see the reason, evidence, and accept/reject controls,
- review all suggestions in the side panel,
- set a minimum confidence so low-certainty suggestions stay out of the list (80% by default),
- sort by confidence,
- accept all suggestions above a confidence threshold,
- auto-save accepted suggestions when enabled,
- run another AI correction pass after manual edits or accepted changes,
- enable Tavily, hosted Firecrawl, or self-hosted Firecrawl search validation when a correction needs external evidence.

Accepted changes can be saved back to the main video workspace so the corrected subtitles become the active transcript.

## Manual Commands

The one-command start is recommended. If you prefer separate terminals:

```bash
npm install
npm run dev:api
```

Then in another terminal:

```bash
npm run dev
```

## Privacy And Data

Course Navigator stores course records, generated study material, imported videos, and local video caches in your course workspace. Subtitle extraction files, ASR work files, and local settings are kept in the local runtime data directory. When upgrading to workspace storage, Course Navigator keeps existing course material and migrates it to the new material location.

When you use AI translation, study generation, or ASR correction, the relevant transcript text and context are sent to the model provider you configured. When search-assisted ASR correction is enabled, search queries are sent to the search provider you configured. Keep API keys on your own machine and use providers you trust.

See [PRIVACY.md](PRIVACY.md) for the full privacy notes.

## License And Security

Course Navigator is released under the [MIT License](LICENSE). See [SECURITY.md](SECURITY.md) for security reporting and responsible disclosure.
