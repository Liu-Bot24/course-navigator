import { isWebAsset, isLocalPackagingJunk, webBuildDir } from "./runtime-source-files.mjs";
import { promises as fs } from "node:fs";
import { component, components } from "./components.mjs";
import { arm64, armCmake, checkWindowsBinaries } from "./windows-target.mjs";
import path from "node:path";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const resourceDir = path.join(rootDir, "launcher", "src-tauri", "resources", "web");
const runtimeToolsDir = path.join(rootDir, "launcher", "src-tauri", "resources", "runtime-tools");
const execFileAsync = promisify(execFile);
async function purgeLocalPackagingJunk(dir) {
  let entries;
  try {
    entries = await fs.readdir(dir, { withFileTypes: true });
  } catch (error) {
    if (error?.code === "ENOENT") {
      return;
    }
    throw error;
  }
  for (const entry of entries) {
    const entryPath = path.join(dir, entry.name);
    if (isLocalPackagingJunk(entry.name)) {
      await fs.rm(entryPath, { recursive: true, force: true });
    } else if (entry.isDirectory()) {
      await purgeLocalPackagingJunk(entryPath);
    }
  }
}

async function prepareWebAssets() {
  const dist = path.join(rootDir, webBuildDir);
  await fs.rm(resourceDir, { recursive: true, force: true });
  await fs.mkdir(resourceDir, { recursive: true });
  await fs.writeFile(path.join(resourceDir, ".gitkeep"), "");
  for (const file of await fs.readdir(dist, { recursive: true })) {
    const source = path.join(dist, file);
    const stat = await fs.lstat(source);
    if (stat.isDirectory() || isLocalPackagingJunk(path.basename(file))) continue;
    if (!stat.isFile() || !isWebAsset(file)) throw new Error("Unexpected web asset: " + file);
    const target = path.join(resourceDir, file);
    await fs.mkdir(path.dirname(target), { recursive: true });
    await fs.copyFile(source, target);
  }
}

async function prepareRuntimeTools() {
  await fs.rm(runtimeToolsDir, { recursive: true, force: true });
  await fs.mkdir(runtimeToolsDir, { recursive: true });
  const windows = process.platform === "win32";
  if (!windows && process.platform !== "darwin") return;
  const platform = arm64 ? "windows-arm64" : windows ? "windows" : "darwin-" + process.arch;
  if (windows && process.arch !== "x64") throw new Error("Windows builds require x64 Node");
  if (!windows && process.env.COURSE_NAVIGATOR_MAC_ARCH && process.env.COURSE_NAVIGATOR_MAC_ARCH !== process.arch)
    throw new Error("Build on the target Mac architecture");
  const target = path.join(runtimeToolsDir, platform);
  await prepareAsrWorker(target);
  const licenses = path.join(target, "licenses");
  await fs.mkdir(licenses);
  await fs.copyFile(path.join(rootDir, "LICENSE"), path.join(licenses, "Course-Navigator.txt"));
  for (const file of ["NOTICE.txt", "LICENSE.txt"]) {
    await fs.copyFile(path.join(rootDir, "rust/core/opencc", file), path.join(licenses, "OpenCC-" + file));
  }
  const { ffmpegDir } = await import("./build-ffmpeg.mjs");
  await fs.cp(ffmpegDir, path.join(target, "ffmpeg"), { recursive: true });
  await prepareExtractor(target, windows);
  if (windows) await checkWindowsBinaries(target);
  await fs.writeFile(path.join(runtimeToolsDir, ".gitkeep"), "");
}

// v0.18.0 has no Windows ARM64 binary, and Darwin binaries require macOS 26.
async function buildQuickJS(target) {
  const archive = await component("qjs-source");
  const dir = await fs.mkdtemp(path.join(rootDir, "output", "quickjs-"));
  const build = path.join(dir, "build");
  const env = arm64 ? process.env : { ...process.env, MACOSX_DEPLOYMENT_TARGET: "11.0", BUILD_SHARED_LIBS: "OFF" };
  const flags = arm64
    ? ["-G", "Ninja", ...Object.entries(armCmake)
        .filter(([key]) => key !== "CMAKE_GENERATOR" && !key.startsWith("CMAKE_CXX_"))
        .map(([key, value]) => "-D" + key + "=" + value), '-DCMAKE_C_FLAGS_RELEASE=/O2 /DNDEBUG "/clang:-ffile-prefix-map=' + dir + '=quickjs"']
    : ["-G", "Unix Makefiles", "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0"];
  await execFileAsync("tar", ["-xf", archive, "-C", dir, "--strip-components", "1"]);
  await execFileAsync("cmake", [
    "-S", dir, "-B", build, ...flags, "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF",
  ], { env });
  await execFileAsync("cmake", ["--build", build, "--target", "qjs_exe", "--parallel", "4"], { env, maxBuffer: 16 * 1024 * 1024 });
  await copyExecutable(path.join(build, arm64 ? "qjs.exe" : "qjs"), target);
  await fs.rm(dir, { recursive: true, force: true });
}

async function prepareExtractor(target, windows) {
  const dir = path.join(target, "extractor");
  const js = path.join(target, "quickjs");
  await fs.mkdir(dir);
  await fs.mkdir(js);
  const ytKey = arm64 ? "yt-windows-arm64" : windows ? "yt-windows" : "yt-mac";
  const yt = path.join(dir, windows ? "yt-dlp.exe" : "yt-dlp");
  const qjs = path.join(js, windows ? "qjs.exe" : "qjs");
  await copyExecutable(await component(ytKey), yt);
  if (windows && !arm64) {
    await copyExecutable(await component("qjs-windows"), qjs);
  } else {
    await buildQuickJS(qjs);
  }
  if (!windows) {
    const { stdout } = await execFileAsync(qjs, ["--version"]);
    if ("v" + stdout.trim() !== components["qjs-source"].version) throw new Error("Unexpected QuickJS version");
  }
  await fs.copyFile(await component("qjs-license"), path.join(js, "LICENSE"));
  await fs.copyFile(await component("yt-license"), path.join(dir, "LICENSE"));
  await fs.copyFile(await component("yt-third-party"), path.join(dir, "THIRD_PARTY_LICENSES.txt"));
  if (!arm64) {
    const { stdout } = await execFileAsync(yt, ["--ignore-config", "--version"]);
    if (stdout.trim() !== components[ytKey].version) throw new Error("Unexpected yt-dlp version");
    await execFileAsync(qjs, ["-e", "1+1"]);
  }
  await fs.writeFile(path.join(target, "components.json"), JSON.stringify(components, null, 2));
}

async function prepareAsrWorker(platformDir) {
  const { output } = await import("./build-asr-worker.mjs");
  const target = path.join(platformDir, "asr");
  await fs.mkdir(target, { recursive: true });
  const names = arm64 ? ["asr-worker.exe"] : process.platform === "win32" ? ["asr-worker.exe", "asr-worker-avx2.exe"] : ["asr-worker"];
  for (const name of names) {
    await copyExecutable(path.join(output, name), path.join(target, name));
  }
  const license = "whisper.cpp-LICENSE";
  await fs.copyFile(path.join(rootDir, "rust", "asr-worker", license), path.join(target, license));
}

async function copyExecutable(source, target) {
  await fs.copyFile(source, target);
  await fs.chmod(target, 0o755);
}

async function buildWebPages() {
  console.log("Building web pages");
  // npm is a .cmd shim on Windows, which execFile can only start through a shell.
  await execFileAsync(process.platform === "win32" ? "npm.cmd" : "npm", ["run", "build"], {
    cwd: rootDir,
    shell: process.platform === "win32",
  });
  await fs.access(path.join(rootDir, webBuildDir, "index.html"));
}

await buildWebPages();
await prepareWebAssets();
await prepareRuntimeTools();
await purgeLocalPackagingJunk(runtimeToolsDir);

console.log(`Prepared web assets at ${resourceDir}`);
console.log(`Prepared runtime tools at ${runtimeToolsDir}`);
