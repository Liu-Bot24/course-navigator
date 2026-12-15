import "./prepare-libclang.mjs";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const workspace = fileURLToPath(new URL("../rust", import.meta.url));
const windows = process.platform === "win32";
const ext = windows ? ".exe" : "";
const output = path.join(workspace, "target", "bin");
mkdirSync(output, { recursive: true });

// whisper-rs-sys caches its CMake configuration in OUT_DIR. Never reuse a
// native build directory for a different CPU baseline.
function build(variant) {
  const env = { ...process.env, GGML_NATIVE: "OFF" };
  for (const flag of ["SSE42", "AVX", "AVX2", "FMA", "F16C", "BMI2"]) {
    env["GGML_" + flag] = variant === "avx2" ? "ON" : "OFF";
  }
  // The cmake crate can replace MSVC Release defaults with unoptimized flags.
  if (windows) {
    env.CMAKE_C_FLAGS_RELEASE = "/O2 /DNDEBUG";
    env.CMAKE_CXX_FLAGS_RELEASE = "/O2 /DNDEBUG";
  }
  const target = path.join(process.env.CARGO_TARGET_DIR || path.join(workspace, "target"), "worker", variant);
  execFileSync("cargo", ["build", "--locked", "--release", "-p", "asr-worker", "--target-dir", target],
    { cwd: workspace, env, stdio: "inherit" });
  const name = variant === "portable" ? "asr-worker" : "asr-worker-avx2";
  copyFileSync(path.join(target, "release", "asr-worker" + ext), path.join(output, name + ext));
}

build("portable");
if (windows && process.arch === "x64") build("avx2");
