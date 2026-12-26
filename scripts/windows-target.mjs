import { promises as fs } from "node:fs";
import path from "node:path";

export const arm64 = process.argv.includes("--windows-arm64");
export const armTarget = "aarch64-pc-windows-msvc";
if (arm64 && (process.platform !== "win32" || process.arch !== "x64")) {
  throw new Error("Build Windows ARM64 with x64 Node on Windows and the ARM64 C++ tools");
}

// GGML's ARM backend requires Clang. Build both native projects with the
// ARM64 developer shell's headers and libraries, without a VC runtime install.
export const armCmake = {
  CMAKE_GENERATOR: "Ninja",
  CMAKE_C_COMPILER: "clang-cl",
  CMAKE_CXX_COMPILER: "clang-cl",
  CMAKE_C_COMPILER_TARGET: armTarget,
  CMAKE_CXX_COMPILER_TARGET: armTarget,
  CMAKE_SYSTEM_NAME: "Windows",
  CMAKE_SYSTEM_PROCESSOR: "ARM64",
  CMAKE_TRY_COMPILE_CONFIGURATION: "Release",
  CMAKE_POLICY_DEFAULT_CMP0091: "NEW",
  CMAKE_MSVC_RUNTIME_LIBRARY: "MultiThreaded",
};

export function assertMachine(bytes, architecture, name) {
  const offset = bytes.readUInt32LE(0x3c);
  if (!["x64", "arm64"].includes(architecture) || bytes.readUInt16LE(0) !== 0x5a4d ||
      bytes.readUInt32LE(offset) !== 0x4550 ||
      bytes.readUInt16LE(offset + 4) !== (architecture === "arm64" ? 0xaa64 : 0x8664)) {
    throw new Error("Expected Windows " + architecture + " binary: " + name);
  }
}

export async function checkWindowsBinaries(dir) {
  for (const file of await fs.readdir(dir, { recursive: true })) {
    if (/\.(exe|dll)$/i.test(file)) {
      assertMachine(await fs.readFile(path.join(dir, file)), arm64 ? "arm64" : "x64", file);
    }
  }
}
