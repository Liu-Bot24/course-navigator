import { isExcluded, isLocalPackagingJunk, normalize, webBuildDir } from "./runtime-source-files.mjs";
import { createHash } from "node:crypto";
import { promises as fs } from "node:fs";
import { component, components } from "./components.mjs";
import path from "node:path";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const resourceDir = path.join(rootDir, "launcher", "src-tauri", "resources", "runtime-source");
const runtimeToolsDir = path.join(rootDir, "launcher", "src-tauri", "resources", "runtime-tools");
const manifestPath = path.join(resourceDir, ".course-navigator-runtime.json");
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

async function copyDir(source, target) {
  await fs.mkdir(target, { recursive: true });
  for (const entry of await fs.readdir(source, { withFileTypes: true })) {
    const sourcePath = path.join(source, entry.name);
    const relativePath = path.relative(rootDir, sourcePath);
    if (isExcluded(relativePath, entry.isDirectory())) {
      continue;
    }
    const targetPath = path.join(target, entry.name);
    if (entry.isDirectory()) {
      await copyDir(sourcePath, targetPath);
    } else if (entry.isSymbolicLink()) {
      const linkTarget = await fs.readlink(sourcePath);
      await fs.symlink(linkTarget, targetPath);
    } else if (entry.isFile()) {
      await fs.copyFile(sourcePath, targetPath);
    }
  }
}

async function collectFiles(dir) {
  const files = [];
  for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
    const filePath = path.join(dir, entry.name);
    if (filePath === manifestPath) {
      continue;
    }
    if (entry.isDirectory()) {
      files.push(...(await collectFiles(filePath)));
    } else if (entry.isFile()) {
      files.push(filePath);
    }
  }
  return files;
}

async function sourceHash() {
  const files = await collectFiles(resourceDir);
  files.sort((left, right) => normalize(path.relative(resourceDir, left)).localeCompare(normalize(path.relative(resourceDir, right))));
  const hash = createHash("sha256");
  for (const file of files) {
    const relativePath = normalize(path.relative(resourceDir, file));
    hash.update(relativePath);
    hash.update("\0");
    hash.update(await fs.readFile(file));
    hash.update("\0");
  }
  return hash.digest("hex");
}

async function prepareRuntimeTools() {
  await fs.rm(runtimeToolsDir, { recursive: true, force: true });
  await fs.mkdir(runtimeToolsDir, { recursive: true });
  const windows = process.platform === "win32";
  if (!windows && process.platform !== "darwin") return;
  const platform = windows ? "windows" : "darwin-" + process.arch;
  if (windows && process.arch !== "x64") throw new Error("Windows builds require x64");
  if (!windows && process.env.COURSE_NAVIGATOR_MAC_ARCH && process.env.COURSE_NAVIGATOR_MAC_ARCH !== process.arch)
    throw new Error("Build on the target Mac architecture");
  const target = path.join(runtimeToolsDir, platform);
  await prepareAsrWorker(target);
  const { ffmpegDir } = await import("./build-ffmpeg.mjs");
  await fs.cp(ffmpegDir, path.join(target, "ffmpeg"), { recursive: true });
  const uv = path.join(target, "uv");
  await fs.mkdir(uv);
  await execFileAsync("tar", ["-xf", await component("uv-" + platform), "-C", uv,
    ...(windows ? [] : ["--strip-components", "1"])]);
  await prepareExtractor(target, windows);
  await fs.writeFile(path.join(runtimeToolsDir, ".gitkeep"), "");
}

// The upstream v0.18.0 Darwin executables require macOS 26 on both architectures.
async function buildMacQuickJS(target) {
  const archive = await component("qjs-mac-source");
  const dir = await fs.mkdtemp(path.join(rootDir, "output", "quickjs-"));
  const build = path.join(dir, "build");
  const env = { ...process.env, MACOSX_DEPLOYMENT_TARGET: "11.0", BUILD_SHARED_LIBS: "OFF" };
  await execFileAsync("tar", ["-xf", archive, "-C", dir, "--strip-components", "1"]);
  await execFileAsync("cmake", [
    "-S", dir, "-B", build, "-G", "Unix Makefiles",
    "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0", "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF",
  ], { env });
  await execFileAsync("cmake", ["--build", build, "--target", "qjs_exe", "--parallel", "4"], { env });
  await copyExecutable(path.join(build, "qjs"), target);
  await fs.rm(dir, { recursive: true, force: true });
}

async function prepareExtractor(target, windows) {
  const dir = path.join(target, "extractor");
  const js = path.join(target, "quickjs");
  await fs.mkdir(dir);
  await fs.mkdir(js);
  const ytKey = windows ? "yt-windows" : "yt-mac";
  const yt = path.join(dir, windows ? "yt-dlp.exe" : "yt-dlp");
  const qjs = path.join(js, windows ? "qjs.exe" : "qjs");
  if (windows) {
    await execFileAsync("tar", ["-xf", await component(ytKey), "-C", dir]);
  } else {
    await copyExecutable(await component(ytKey), yt);
  }
  if (windows) {
    await copyExecutable(await component("qjs-windows"), qjs);
  } else {
    await buildMacQuickJS(qjs);
    const { stdout } = await execFileAsync(qjs, ["--version"]);
    if ("v" + stdout.trim() !== components["qjs-mac-source"].version) throw new Error("Unexpected QuickJS version");
  }
  await fs.copyFile(await component("qjs-license"), path.join(js, "LICENSE"));
  await fs.copyFile(await component("yt-license"), path.join(dir, "LICENSE"));
  await fs.copyFile(await component("yt-third-party"), path.join(dir, "THIRD_PARTY_LICENSES.txt"));
  const { stdout } = await execFileAsync(yt, ["--ignore-config", "--version"]);
  if (stdout.trim() !== components[ytKey].version) throw new Error("Unexpected yt-dlp version");
  await execFileAsync(qjs, ["-e", "1+1"]);
  await fs.writeFile(path.join(target, "components.json"), JSON.stringify(components, null, 2));
}

async function prepareAsrWorker(platformDir) {
  await import("./build-asr-worker.mjs");
  const target = path.join(platformDir, "asr");
  await fs.mkdir(target, { recursive: true });
  const names = process.platform === "win32" ? ["asr-worker.exe", "asr-worker-avx2.exe"] : ["asr-worker"];
  for (const name of names) {
    await copyExecutable(path.join(rootDir, "rust", "target", "bin", name), path.join(target, name));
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
await fs.rm(resourceDir, { recursive: true, force: true });
await copyDir(rootDir, resourceDir);
await purgeLocalPackagingJunk(resourceDir);
await fs.writeFile(path.join(resourceDir, ".gitkeep"), "");
await fs.writeFile(
  manifestPath,
  `${JSON.stringify(
    {
      name: "course-navigator-runtime-source",
      sourceHash: await sourceHash(),
    },
    null,
    2,
  )}\n`,
);
await prepareRuntimeTools();
await purgeLocalPackagingJunk(runtimeToolsDir);

console.log(`Prepared runtime source at ${resourceDir}`);
console.log(`Prepared runtime tools at ${runtimeToolsDir}`);
