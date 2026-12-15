import { execFileSync } from "node:child_process";
import { promises as fs } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { root, components, component, digest } from "./components.mjs";

const windows = process.platform === "win32";
const packages = windows ? ["llvm", "make", "pkgconf", "libxml2", "libiconv", "lame", "zlib"] : ["lame-mac-source"];
const script = fileURLToPath(new URL("./build-ffmpeg.sh", import.meta.url));
const run = (cmd, args, options) => execFileSync(cmd, args, { encoding: "utf8", ...options }).trim();
const shell = windows
  ? path.resolve(run("git", ["--exec-path"]), "../../../bin/bash.exe")
  : "/bin/bash";

async function hashes(dir) {
  const pairs = {};
  for (const name of (await fs.readdir(dir, { recursive: true })).sort()) {
    const file = path.join(dir, name);
    if ((await fs.stat(file)).isFile()) pairs[name] = digest(await fs.readFile(file));
  }
  return JSON.stringify(pairs);
}

async function build() {
  const source = (await fs.readFile(script, "utf8")).replaceAll("\r", "");
  const inputs = ["ffmpeg", ...packages].map(name => components[name]);
  const toolchain = windows ? run("git", ["--version"]) :
    [run("clang", ["--version"]), run("pkg-config", ["--version"]), run("xcrun", ["--show-sdk-version"])];
  const key = digest(JSON.stringify([process.platform, process.arch, inputs, toolchain, source,
    digest(await fs.readFile(fileURLToPath(import.meta.url)))]));
  const cache = path.join(root, "output", "ffmpeg", key.slice(0, 16));
  const dist = path.join(cache, "dist");
  const marker = path.join(cache, "sha256.json");
  try {
    if ((await fs.readFile(marker, "utf8")) === await hashes(dist)) {
      console.log("Reusing verified FFmpeg", cache);
      return dist;
    }
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  await fs.mkdir(cache, { recursive: true });
  const cwd = await fs.mkdtemp(path.join(cache, "src-"));
  await fs.mkdir(path.join(cwd, "pack"));
  for (const name of ["ffmpeg", ...packages]) {
    const dest = windows && !["ffmpeg", "llvm"].includes(name) ? path.join(cwd, "pack") : cwd;
    run("tar", ["-xf", await component(name), "-C", dest]);
  }
  await fs.writeFile(path.join(cwd, "build.sh"), source);
  execFileSync(shell, ["build.sh"], { cwd, stdio: "inherit", env: { ...process.env, TMPDIR: cwd } });
  const built = path.join(cwd, "build", "dist");
  const exe = windows ? ".exe" : "";
  const ffmpeg = path.join(built, "ffmpeg" + exe);
  const version = run(ffmpeg, ["-version"]);
  run(path.join(built, "ffprobe" + exe), ["-version"]);
  if (!/^  https$/m.test(run(ffmpeg, ["-hide_banner", "-protocols"])) ||
      /^ V..... [a-z0-9_]+ /m.test(run(ffmpeg, ["-hide_banner", "-encoders"])) ||
      !run(ffmpeg, ["-L"]).includes("Lesser General Public License")) {
    throw new Error("Unexpected FFmpeg encoders or license");
  }
  const licenses = path.join(built, "licenses");
  await fs.mkdir(licenses);
  if (windows) await fs.cp(path.join(cwd, "pack/ucrt64/share/licenses"), licenses, { recursive: true });
  if (!windows) {
    const lame = path.join(cwd, "lame-" + components["lame-mac-source"].version);
    for (const name of ["COPYING", "LICENSE"]) {
      await fs.copyFile(path.join(lame, name), path.join(licenses, "LAME-" + name));
    }
  }
  await fs.copyFile(path.join(cwd, "ffmpeg-" + components.ffmpeg.version, "COPYING.LGPLv2.1"),
    path.join(licenses, "COPYING.LGPLv2.1"));
  await fs.writeFile(path.join(licenses, "build.txt"), [
    "FFmpeg (unmodified), LGPL v2.1 or later", components.ffmpeg.url, components.ffmpeg.sha256,
    "LAME (LGPL) https://lame.sourceforge.io/",
    ...(windows ? ["https://packages.msys2.org/"] : ["LAME built from unmodified source, static encoder only (--disable-decoder)"]),
    version,
    JSON.stringify(inputs, null, 2),
  ].join("\n"));
  await fs.rm(dist, { recursive: true, force: true });
  await fs.rename(built, dist);
  await fs.writeFile(marker, await hashes(dist));
  await fs.rm(cwd, { recursive: true, force: true });
  return dist;
}

export const ffmpegDir = await build();
