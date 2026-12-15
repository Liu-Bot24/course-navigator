import { execFileSync } from "node:child_process";
import { promises as fs } from "node:fs";
import path from "node:path";
import { component, components, root } from "./components.mjs";

if (!process.env.LIBCLANG_PATH) {
  const dir = path.join(root, "output", "libclang");
  await fs.mkdir(dir, { recursive: true });
  if (process.platform === "win32") {
    const wheel = await component("libclang");
    const entry = "libclang-" + components.libclang.version + ".data/platlib/clang/native/libclang.dll";
    execFileSync("tar", ["-xf", wheel, "-C", dir, "--strip-components", "4", entry]);
  } else if (process.platform === "darwin") {
    const clang = execFileSync("xcrun", ["--find", "clang"], { encoding: "utf8" }).trim();
    const dylib = path.resolve(path.dirname(clang), "../lib/libclang.dylib");
    await fs.access(dylib);
    execFileSync("ln", ["-sf", dylib, path.join(dir, "libclang.dylib")]);
  }
}
