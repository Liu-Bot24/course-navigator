/// <reference types="vite/client" />

import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import rawConfig from "../src-tauri/tauri.conf.json";

type TauriWindowConfig = {
  label: string;
  width: number;
  height: number;
  minWidth: number;
  minHeight: number;
};

type TauriConfig = {
  productName: string;
  app: {
    windows: TauriWindowConfig[];
  };
  bundle: {
    targets?: string | string[];
    category?: string;
    icon: string[];
    resources?: Record<string, string>;
    windows?: {
      nsis?: {
        installerIcon?: string;
        uninstallerIcon?: string;
        installerHooks?: string;
        languages?: string[];
        displayLanguageSelector?: boolean;
      };
    };
  };
};

const config = rawConfig as TauriConfig;
const testDir = dirname(fileURLToPath(import.meta.url));

describe("Tauri app shell", () => {
  it("uses the native menu bar tray instead of a custom tray WebView window", () => {
    expect(config.app.windows.map((windowConfig) => windowConfig.label)).toEqual(["main"]);
  });

  it("ships as Course Navigator with the product icon assets", () => {
    expect(config.productName).toBe("Course Navigator");
    expect(config.bundle.category).toBe("Education");
    expect(config.bundle.icon).toEqual(["icons/icon.icns", "icons/icon.png", "icons/icon.ico"]);
    expect(config.bundle.windows?.nsis?.installerIcon).toBe("icons/icon.ico");
    expect(config.bundle.windows?.nsis?.uninstallerIcon).toBe("icons/icon.ico");
    expect(config.bundle.windows?.nsis?.installerHooks).toBe("windows/installer-hooks.nsh");
  });

  it("always shows the Windows installer language selector for Chinese or English", async () => {
    const hooks = await readFile(resolve(testDir, "../src-tauri/windows/installer-hooks.nsh"), "utf-8");

    expect(config.bundle.windows?.nsis?.languages).toEqual(["English", "SimpChinese", "TradChinese"]);
    expect(config.bundle.windows?.nsis?.displayLanguageSelector).toBe(true);
    expect(hooks).toContain("MUI_LANGDLL_ALWAYSSHOW");
  });

  it("uses the macOS template tray icon only on macOS and the product icon elsewhere", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);

    expect(libSource).toContain("platform_tray_icon()");
    expect(libSource).toContain('icon_as_template(cfg!(target_os = "macos"))');
    expect(libSource).toContain('#[cfg(target_os = "macos")]');
    expect(libSource).toContain('include_bytes!("../icons/tray-book.png")');
    expect(libSource).toContain("#[cfg(not(target_os = \"macos\"))]");
    expect(libSource).toContain('include_bytes!("../icons/icon.png")');
  });

  it("stops only Course Navigator-owned Windows processes before overwriting bundled tools", async () => {
    const hooks = await readFile(resolve(testDir, "../src-tauri/windows/installer-hooks.nsh"), "utf-8");

    expect(hooks).toContain("NSIS_HOOK_PREINSTALL");
    expect(hooks).toContain("$INSTDIR");
    expect(hooks).toContain("$$_.Path -eq $$exe");
    expect(hooks).not.toMatch(/RMDir \/r|APPDATA|\\models\\|\\Workspace\\|\\runtime\\project/);
    expect(hooks).toContain('Delete "$INSTDIR\\runtime-tools\\windows\\uv\\uv.exe"');
    expect(hooks).toContain('RMDir "$INSTDIR\\runtime-source"');
    for (const line of hooks.matchAll(/^\s*(?:Delete|RMDir) (.+)$/gm)) {
      expect(line[1]).toMatch(/^"\$INSTDIR\\runtime-(?:source|tools\\windows\\(?:uv|node))(?:\\[^*?"]+)?"$/);
      expect(line[1]).not.toContain("..");
    }
  });

  it("bundles the compiled web app and Windows portable tools needed by direct distribution", () => {
    expect(config.bundle.resources).toEqual({
      "resources/web": "web",
      "resources/runtime-tools": "runtime-tools",
    });
  });

  it("ships native ASR workers without installing the Python Whisper stack", async () => {
    const read = (name: string) => readFile(resolve(testDir, "../..", name), "utf-8");
    const prepare = await read("scripts/prepare-runtime-source.mjs");
    expect(prepare).toContain("await prepareAsrWorker(target)");
    expect(prepare).toContain('windows ? "windows" : "darwin-" + process.arch');
    expect(prepare).toContain('"asr-worker-avx2.exe"');
    expect(await read("rust/asr-worker/Cargo.toml")).toContain("whisper-rs");
    expect(prepare).not.toMatch(/pyproject\.toml|uv\.lock|\.venv\b|openai-whisper|\bpip\b|\btorch\b/i);
    const launcher = await read("launcher/src-tauri/Cargo.toml");
    expect(launcher).toContain('navigator-server = { path = "../../rust/server" }');
    const runtime = await read("launcher/src-tauri/src/runtime.rs");
    expect(runtime).toContain("Service::open(");
    expect(runtime).not.toMatch(/uvicorn|course_navigator\.app|python\.exe/i);
  });

  it("uses a cross-platform asset preparation script for app bundles", async () => {
    const packageJson = JSON.parse(await readFile(resolve(testDir, "../package.json"), "utf-8"));

    expect(packageJson.scripts["prepare:runtime"]).toBe("node ../scripts/prepare-runtime-source.mjs");
    expect(packageJson.scripts["tauri:build:windows"]).toContain("tauri build --bundles nsis");
    const arm = packageJson.scripts["tauri:build:windows:arm64"];
    expect(arm).toContain("--windows-arm64");
    expect(arm).toContain("--target aarch64-pc-windows-msvc");
    expect(arm).toContain("--config src-tauri/windows/arm64.json");
    const hooks = await readFile(resolve(testDir, "../src-tauri/windows/arm64-hooks.nsh"), "utf8");
    expect(hooks).toContain("IsNativeARM64");
    expect(hooks).toContain("installer-hooks.nsh");
    expect(hooks).toContain("MUI_CUSTOMFUNCTION_GUIINIT");
    expect(hooks).toContain("Section -CheckArm64Host");
  });

  it("ships prebuilt web pages instead of a Node.js runtime", async () => {
    const prepareScript = await readFile(resolve(testDir, "../../scripts/prepare-runtime-source.mjs"), "utf-8");

    expect(prepareScript).toContain('["run", "build"]');
    expect(prepareScript.indexOf("await buildWebPages();")).toBeLessThan(prepareScript.indexOf("await prepareWebAssets();"));
    expect(prepareScript).not.toContain("node.exe");
    expect(prepareScript).not.toContain("npm-cli.js");
  });

  it("does not keep the deprecated mac-only runtime preparation entry point", async () => {
    await expect(readFile(resolve(testDir, "../../scripts/prepare-mac-runtime-source.sh"), "utf-8")).rejects.toMatchObject({
      code: "ENOENT",
    });
  });

  it("keeps Windows releases and spawned runtime commands from opening console windows", async () => {
    const mainSource = await import("../src-tauri/src/main.rs?raw").then((module) => module.default as string);
    const runtimeSource = await import("../src-tauri/src/runtime.rs?raw").then((module) => module.default as string);

    expect(mainSource).toContain('windows_subsystem = "windows"');
    expect(runtimeSource).toContain("CREATE_NO_WINDOW");
    expect(runtimeSource).toContain("creation_flags(CREATE_NO_WINDOW)");
    expect(mainSource.indexOf("navigator_server::video_picker")).toBeLessThan(mainSource.indexOf("launcher_lib::run"));
    expect(runtimeSource).not.toContain('Command::new("uv")');
    expect(runtimeSource).toContain("Service::open(");
  });

  it("bundles Windows runtime tools with standalone yt-dlp, QuickJS and shared FFmpeg", async () => {
    const prepareScript = await readFile(resolve(testDir, "../../scripts/prepare-runtime-source.mjs"), "utf-8");
    const runtimeSource = await import("../src-tauri/src/runtime.rs?raw").then((module) => module.default as string);

    expect(prepareScript).toContain("runtime-tools");
    expect(prepareScript).not.toContain("nodejs.org/dist");
    expect(prepareScript).toContain("yt-dlp.exe");
    expect(prepareScript).toContain("qjs.exe");
    expect(prepareScript).toContain("build-ffmpeg.mjs");
    expect(prepareScript).not.toContain("ffmpeg-release-essentials");
    expect(runtimeSource).not.toContain('"yt_dlp"');
    expect(runtimeSource).toContain('"extractor", "quickjs", "ffmpeg", "asr"');
    expect(prepareScript).not.toContain("Expand-Archive");
    expect(runtimeSource).toContain("runtime-tools");
    expect(runtimeSource).toContain("navigator_server::extractor::change_version");
  });

  it("initializes tool paths before Tauri and never launches a second HTTP service", async () => {
    const runtime = await readFile(resolve(testDir, "../src-tauri/src/runtime.rs"), "utf8");
    const lib = await readFile(resolve(testDir, "../src-tauri/src/lib.rs"), "utf8");
    expect(runtime).toContain("COURSE_NAVIGATOR_RUNTIME_TOOL_PATHS");
    expect(runtime).not.toMatch(/uvicorn|taskkill|netstat|uv sync/);
    expect(lib.indexOf("runtime::prepare_environment()")).toBeLessThan(lib.indexOf("tauri::Builder::default()"));
  });

  it("bundles macOS runtime tools for direct DMG installs", async () => {
    const prepareScript = await readFile(resolve(testDir, "../../scripts/prepare-runtime-source.mjs"), "utf-8");
    const runtimeSource = await import("../src-tauri/src/runtime.rs?raw").then((module) => module.default as string);

    expect(prepareScript).toContain("yt-mac");
    expect(prepareScript).toContain("darwin-");
    expect(prepareScript).not.toContain("writeMacNodeCliWrappers");
    expect(prepareScript).not.toContain('component("uv-"');
    expect(prepareScript).not.toContain("ffmpeg-ffprobe-static");
    expect(runtimeSource).toContain("platform_tool_dir");
    const platforms = await readFile(resolve(testDir, "../../rust/server/src/processes.rs"), "utf8");
    expect(platforms).toContain("darwin-arm64");
    expect(runtimeSource).toContain("Contents");
    expect(runtimeSource).toContain("Resources");
  });

  it("pins portable runtime tool versions instead of resolving moving latest releases", async () => {
    const prepareScript = await readFile(resolve(testDir, "../../scripts/prepare-runtime-source.mjs"), "utf-8");

    const components = JSON.parse(await readFile(resolve(testDir, "../../scripts/components.json"), "utf-8"));
    expect(Object.keys(components).some(name => name.startsWith("uv-"))).toBe(false);
    expect(components["qjs-source"].version).toBe("v0.18.0");
    expect(components["qjs-windows"].url).toMatch(/qjs-windows-x86_64.exe$/);
    expect(prepareScript).toContain('component("qjs-windows")');
    expect(prepareScript).toContain('component("qjs-source")');
    expect(prepareScript).toContain("-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0");
    expect(components["yt-windows"].url).toMatch(/yt-dlp\.exe$/);
    expect(components["yt-mac"].url).toMatch(/yt-dlp_macos$/);
    for (const item of Object.values(components) as { url: string; sha256: string }[]) {
      expect(item.url).toMatch(/^https:/);
      expect(item.sha256).toMatch(/^[0-9a-f]{64}$/);
    }
    expect(prepareScript).not.toContain("releases/latest/download");
    expect(prepareScript).not.toContain("latestNodeLtsVersion");
  });

  it("sizes the macOS DMG from the built app instead of a fixed capacity", async () => {
    const dmgScript = await readFile(resolve(testDir, "../../scripts/build-mac-dmg.sh"), "utf-8");

    expect(dmgScript).toContain('du -sk "$APP_PATH"');
    expect(dmgScript).toContain("DMG_SIZE_MB");
    expect(dmgScript).toContain('-size "${DMG_SIZE_MB}m"');
    expect(dmgScript).not.toContain("-size 160m");
  });

  it("removes local packaging metadata before signing the macOS app", async () => {
    const dmgScript = await readFile(resolve(testDir, "../../scripts/build-mac-dmg.sh"), "utf-8");
    const cleanupIndex = dmgScript.indexOf('remove_packaging_junk "$APP_PATH/Contents/Resources"');
    const codesignIndex = dmgScript.indexOf("codesign --force --deep --sign");

    expect(dmgScript).toContain("remove_packaging_junk()");
    expect(dmgScript).toContain('-name ".DS_Store"');
    expect(dmgScript).toContain('-name "._*"');
    expect(dmgScript).toContain('-name "*.swp"');
    expect(cleanupIndex).toBeGreaterThanOrEqual(0);
    expect(codesignIndex).toBeGreaterThan(cleanupIndex);
  });

  it("does not force Homebrew formula dependencies for the self-contained macOS app", async () => {
    const cask = await readFile(resolve(testDir, "../../Casks/course-navigator.rb"), "utf-8");

    expect(cask).toContain("depends_on arch: :arm64");
    expect(cask).not.toContain('depends_on formula: "node"');
    expect(cask).not.toContain('depends_on formula: "python@3.11"');
    expect(cask).not.toContain('depends_on formula: "uv"');
    expect(cask).not.toContain('depends_on formula: "ffmpeg"');
  });

  it("rejects unexpected files when copying the web build", async () => {
    const prepareScript = await readFile(resolve(testDir, "../../scripts/prepare-runtime-source.mjs"), "utf-8");

    expect(prepareScript).toContain("!isWebAsset(file)");
  });

  it("uses a compact default main window that can fit the full launcher", () => {
    expect(config.app.windows[0]).toMatchObject({
      label: "main",
      width: 1000,
      height: 800,
      minWidth: 900,
      minHeight: 740,
    });
  });

  it("forces the initial main window size so stale restored dimensions do not keep scrollbars", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);

    expect(libSource).toContain("configure_main_window(app.handle())");
    expect(libSource).toContain("MAIN_WINDOW_HEIGHT: f64 = 800.0");
    expect(libSource).toContain("window.set_size");
  });

  it("keeps the menu bar entry concise", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);

    expect(libSource).toContain('"打开网页"');
    expect(libSource).not.toContain('"打开工作台"');
    expect(libSource).not.toContain('MenuItem::with_id(app, "workspace"');
  });

  it("does not open the browser from the tray when service startup fails", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);

    const startHelperStart = libSource.indexOf("fn start_services_from_app");
    const startHelperEnd = libSource.indexOf("#[tauri::command]", startHelperStart);
    const startHelper = libSource.slice(startHelperStart, startHelperEnd);
    expect(startHelper).toContain("match runtime::start_project_services");
    expect(startHelper).toContain("Ok(()) =>");
    expect(startHelper).toContain("if config.open_browser_on_start");
    expect(libSource).not.toContain("let _ = runtime::start_project_services(state.inner(), &config);");
  });

  it("does not swallow tray stop results", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);
    const stopHandlerStart = libSource.indexOf('"stop" => {');
    const stopHandlerEnd = libSource.indexOf('"quit" => {', stopHandlerStart);
    const stopHandler = libSource.slice(stopHandlerStart, stopHandlerEnd);

    // The tray runs the stop off the main thread; the stop itself emits its result.
    expect(stopHandler).toContain("spawn_blocking");
    expect(stopHandler).toContain("stop_services_from_app(&app)");
    expect(stopHandler).not.toContain("let _ = runtime::stop_configured_services");
    const stopFnStart = libSource.indexOf("fn stop_services_from_app(");
    const stopFn = libSource.slice(stopFnStart, libSource.indexOf("\nfn ", stopFnStart + 1));
    expect(stopFn).toContain("status.with_emit(app)");
  });

  it("runs slow launcher commands off the main thread", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);
    for (const command of ["get_status", "check_dependencies", "start_services", "stop_services", "set_workspace_directory"]) {
      expect(libSource).toMatch(new RegExp(`#\\[tauri::command\\]\\s*async fn ${command}\\(`));
    }
    const startHandler = libSource.slice(libSource.indexOf('"start" => {'), libSource.indexOf('"stop" => {'));
    expect(startHandler).toContain("spawn_blocking");
  });

  it("keeps ASR correction under LLM models and online ASR as a direct ASR menu", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);
    const llmMenuIndex = libSource.indexOf('let llm = Submenu::with_id(app, "models_llm"');
    const asrCorrectionIndex = libSource.indexOf('"ASR 校正模型"');
    const asrMenuIndex = libSource.indexOf('let asr = Submenu::with_id(app, "models_asr"');

    expect(llmMenuIndex).toBeGreaterThanOrEqual(0);
    expect(asrCorrectionIndex).toBeGreaterThan(llmMenuIndex);
    expect(asrCorrectionIndex).toBeLessThan(asrMenuIndex);
    expect(libSource).not.toContain("models_online_asr");
    expect(libSource).not.toContain('"在线 ASR 模型"');
  });

  it("keeps the launcher as a regular Dock app while recreating closed windows from the Dock", async () => {
    const libSource = await import("../src-tauri/src/lib.rs?raw").then((module) => module.default as string);

    expect(libSource).toContain("ActivationPolicy::Regular");
    expect(libSource).not.toContain("ActivationPolicy::Accessory");
    expect(libSource).toContain("RunEvent::Reopen");
    expect(libSource).toContain("show_main_window(app)");
    expect(libSource).toContain('"open_panel" => show_main_window(app)');
    expect(libSource).toContain("WebviewWindowBuilder::from_config(app, config)");
    expect(libSource).not.toContain("window.hide()");
    expect(libSource).not.toContain("api.prevent_close()");
  });
});
