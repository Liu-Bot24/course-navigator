import { isExcluded, isLocalPackagingJunk, normalize, webBuildDir } from "./runtime-source-files.mjs";
import { createHash } from "node:crypto";
import { promises as fs } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const resourceDir = path.join(rootDir, "launcher", "src-tauri", "resources", "runtime-source");
const runtimeToolsDir = path.join(rootDir, "launcher", "src-tauri", "resources", "runtime-tools");
const manifestPath = path.join(resourceDir, ".course-navigator-runtime.json");
const execFileAsync = promisify(execFile);
const DEFAULT_NODE_VERSION = "v24.16.0";
const DEFAULT_UV_VERSION = "0.11.19";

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
  if (process.platform === "win32") {
    await prepareWindowsRuntimeTools();
  } else if (process.platform === "darwin") {
    await prepareMacRuntimeTools();
  }
  await fs.writeFile(path.join(runtimeToolsDir, ".gitkeep"), "");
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

async function prepareWindowsRuntimeTools() {
  const windowsDir = path.join(runtimeToolsDir, "windows");
  const tempDir = path.join(runtimeToolsDir, ".tmp");
  await prepareAsrWorker(windowsDir);
  await fs.mkdir(tempDir, { recursive: true });

  const nodeVersion = process.env.COURSE_NAVIGATOR_WINDOWS_NODE_VERSION || DEFAULT_NODE_VERSION;
  const nodeZip = path.join(tempDir, `node-${nodeVersion}-win-x64.zip`);
  await downloadFile(`https://nodejs.org/dist/${nodeVersion}/node-${nodeVersion}-win-x64.zip`, nodeZip);
  const nodeExtractDir = path.join(tempDir, "node");
  await verifyNodeArchive(nodeZip, nodeVersion);
  await expandArchive(nodeZip, nodeExtractDir);
  await copyNodeExecutable(nodeExtractDir, "node.exe", path.join(windowsDir, "node", "node.exe"));

  const uvVersion = process.env.COURSE_NAVIGATOR_UV_VERSION || DEFAULT_UV_VERSION;
  const uvZip = path.join(tempDir, "uv-x86_64-pc-windows-msvc.zip");
  await downloadFile(
    `https://github.com/astral-sh/uv/releases/download/${uvVersion}/uv-x86_64-pc-windows-msvc.zip`,
    uvZip,
  );
  await verifyUvArchive(uvZip, uvVersion);
  await expandArchive(uvZip, path.join(windowsDir, "uv"));
  await prepareWindowsMediaTools(windowsDir, tempDir);
  await fs.rm(tempDir, { recursive: true, force: true });
}

async function prepareMacRuntimeTools() {
  const arch = macRuntimeArch();
  const macDir = path.join(runtimeToolsDir, `darwin-${arch}`);
  const tempDir = path.join(runtimeToolsDir, ".tmp");
  if (arch !== process.arch) throw new Error("Build the ASR worker on the target Mac architecture");
  await prepareAsrWorker(macDir);
  await fs.mkdir(tempDir, { recursive: true });

  const nodeVersion = process.env.COURSE_NAVIGATOR_MAC_NODE_VERSION || DEFAULT_NODE_VERSION;
  const nodeArchive = path.join(tempDir, `node-${nodeVersion}-darwin-${arch}.tar.gz`);
  await downloadFile(`https://nodejs.org/dist/${nodeVersion}/node-${nodeVersion}-darwin-${arch}.tar.gz`, nodeArchive);
  const nodeExtractDir = path.join(tempDir, "node");
  await verifyNodeArchive(nodeArchive, nodeVersion);
  await expandArchive(nodeArchive, nodeExtractDir);
  await copyNodeExecutable(nodeExtractDir, path.join("bin", "node"), path.join(macDir, "node", "bin", "node"));

  const uvArchiveName = macUvArchiveName(arch);
  const uvVersion = process.env.COURSE_NAVIGATOR_UV_VERSION || DEFAULT_UV_VERSION;
  const uvArchive = path.join(tempDir, uvArchiveName);
  await downloadFile(
    `https://github.com/astral-sh/uv/releases/download/${uvVersion}/${uvArchiveName}`,
    uvArchive,
  );
  const uvExtractDir = path.join(tempDir, "uv");
  await verifyUvArchive(uvArchive, uvVersion);
  await expandArchive(uvArchive, uvExtractDir);
  await renameOnlyChildDirectory(uvExtractDir, path.join(macDir, "uv"), "Downloaded uv archive did not contain a directory");

  await prepareMacMediaTools(macDir, tempDir);
  await fs.rm(tempDir, { recursive: true, force: true });
}

function macRuntimeArch() {
  const requested = process.env.COURSE_NAVIGATOR_MAC_ARCH || process.arch;
  if (requested === "arm64" || requested === "x64") {
    return requested;
  }
  throw new Error(`Unsupported macOS runtime architecture: ${requested}`);
}

function macUvArchiveName(arch) {
  if (arch === "arm64") {
    return "uv-aarch64-apple-darwin.tar.gz";
  }
  if (arch === "x64") {
    return "uv-x86_64-apple-darwin.tar.gz";
  }
  throw new Error(`Unsupported macOS uv architecture: ${arch}`);
}

async function prepareMacMediaTools(macDir, tempDir) {
  const mediaDir = path.join(tempDir, "media");
  await fs.mkdir(mediaDir, { recursive: true });
  await execFileAsync("npm", [
    "install",
    "--prefix",
    mediaDir,
    "--no-save",
    "--omit=dev",
    "--no-audit",
    "--no-fund",
    "ffmpeg-ffprobe-static@6.1.2-rc.1",
  ]);

  const requireFromMedia = createRequire(path.join(mediaDir, "package.json"));
  const media = requireFromMedia("ffmpeg-ffprobe-static");
  const targetDir = path.join(macDir, "ffmpeg");
  await fs.mkdir(targetDir, { recursive: true });
  await copyExecutable(media.ffmpegPath, path.join(targetDir, "ffmpeg"));
  await copyExecutable(media.ffprobePath, path.join(targetDir, "ffprobe"));
}

// yt-dlp solves YouTube challenges with an external JavaScript runtime, so the
// app ships the Node.js executable alone; npm and the rest are not needed.
async function copyNodeExecutable(extractDir, executable, target) {
  const topDir = (await fs.readdir(extractDir, { withFileTypes: true })).find((entry) => entry.isDirectory());
  if (!topDir) {
    throw new Error("Downloaded Node archive did not contain a directory");
  }
  await fs.mkdir(path.dirname(target), { recursive: true });
  await copyExecutable(path.join(extractDir, topDir.name, executable), target);
}

async function copyExecutable(source, target) {
  await fs.copyFile(source, target);
  await fs.chmod(target, 0o755);
}

async function prepareWindowsMediaTools(windowsDir, tempDir) {
  const ffmpegZip = path.join(tempDir, "ffmpeg-release-essentials.zip");
  const ffmpegArchive = process.env.COURSE_NAVIGATOR_WINDOWS_FFMPEG_ARCHIVE;
  if (ffmpegArchive) {
    await fs.copyFile(ffmpegArchive, ffmpegZip);
  } else {
    const ffmpegUrl =
      process.env.COURSE_NAVIGATOR_WINDOWS_FFMPEG_URL ||
      "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
    await downloadFile(ffmpegUrl, ffmpegZip);
    if (!process.env.COURSE_NAVIGATOR_WINDOWS_FFMPEG_URL) {
      await verifyArchive(ffmpegZip, await checksumText(ffmpegUrl + ".sha256"));
    }
  }
  const ffmpegExtractDir = path.join(tempDir, "ffmpeg");
  await expandArchive(ffmpegZip, ffmpegExtractDir);
  const binDir = await findDirectoryContaining(ffmpegExtractDir, ["ffmpeg.exe", "ffprobe.exe"]);
  const targetDir = path.join(windowsDir, "ffmpeg");
  await fs.mkdir(targetDir, { recursive: true });
  await fs.copyFile(path.join(binDir, "ffmpeg.exe"), path.join(targetDir, "ffmpeg.exe"));
  await fs.copyFile(path.join(binDir, "ffprobe.exe"), path.join(targetDir, "ffprobe.exe"));
}

async function findDirectoryContaining(dir, filenames) {
  const entries = await fs.readdir(dir, { withFileTypes: true });
  const names = new Set(entries.map((entry) => entry.name.toLowerCase()));
  if (filenames.every((filename) => names.has(filename.toLowerCase()))) {
    return dir;
  }
  for (const entry of entries) {
    if (entry.isDirectory()) {
      try {
        return await findDirectoryContaining(path.join(dir, entry.name), filenames);
      } catch (error) {
        if (error?.code !== "ENOENT") {
          throw error;
        }
      }
    }
  }
  const error = new Error(`Unable to find ${filenames.join(" and ")} in downloaded ffmpeg archive`);
  error.code = "ENOENT";
  throw error;
}

async function renameOnlyChildDirectory(source, target, errorMessage) {
  const topDir = (await fs.readdir(source, { withFileTypes: true })).find((entry) => entry.isDirectory());
  if (!topDir) {
    throw new Error(errorMessage);
  }
  await fs.rm(target, { recursive: true, force: true });
  await fs.rename(path.join(source, topDir.name), target);
}

async function checksumText(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error("Checksum download failed: " + response.status);
  return (await response.text()).trim();
}

async function verifyArchive(file, expected) {
  const actual = createHash("sha256").update(await fs.readFile(file)).digest("hex");
  if (actual !== expected?.toLowerCase()) throw new Error("SHA-256 mismatch: " + path.basename(file));
  console.log("SHA-256", actual, path.basename(file));
}

async function verifyNodeArchive(file, version) {
  const sums = await checksumText("https://nodejs.org/dist/" + version + "/SHASUMS256.txt");
  const line = sums.split("\n").find((row) => row.trim().endsWith("  " + path.basename(file)));
  await verifyArchive(file, line?.split(" ")[0]);
}

async function verifyUvArchive(file, version) {
  const url = "https://github.com/astral-sh/uv/releases/download/" + version + "/";
  const sum = await checksumText(url + path.basename(file) + ".sha256");
  await verifyArchive(file, sum.split(" ")[0]);
}

async function downloadFile(url, target) {
  const maxAttempts = 3;
  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    try {
      console.log(`Downloading ${url} (${attempt}/${maxAttempts})`);
      const response = await fetch(url);
      if (!response.ok) {
        throw new Error(`status ${response.status}`);
      }
      await fs.writeFile(target, Buffer.from(await response.arrayBuffer()));
      return;
    } catch (error) {
      await fs.rm(target, { force: true });
      if (attempt === maxAttempts) {
        throw new Error(`Unable to download ${url}: ${error.message}`);
      }
      await new Promise((resolve) => setTimeout(resolve, attempt * 1000));
    }
  }
}

async function expandArchive(zipPath, destination) {
  await fs.rm(destination, { recursive: true, force: true });
  await fs.mkdir(destination, { recursive: true });
  await execFileAsync("tar", ["-xf", zipPath, "-C", destination]);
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
