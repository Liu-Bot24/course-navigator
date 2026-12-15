import { execFileSync } from "node:child_process";
import { closeSync, openSync, readSync, readdirSync, realpathSync, statSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const maximumMajor = 11;
const maximum = maximumMajor + ".0";

// Read magic bytes, not file extensions or executable permissions. Fat headers
// also say how many slices otool must report (it defaults to the host arch).
function sliceCount(file) {
  const fd = openSync(file, "r");
  const header = Buffer.alloc(8);
  try {
    const length = readSync(fd, header);
    if (length < 4) return 0;
    for (const read of [header.readUInt32BE.bind(header), header.readUInt32LE.bind(header)]) {
      switch (read(0)) {
        case 0xfeedface:
        case 0xfeedfacf:
          return 1;
        case 0xcafebabe:
        case 0xcafebabf:
          if (length !== 8 || !read(4)) throw new Error("Invalid universal Mach-O header: " + file);
          return read(4);
      }
    }
    return 0;
  } finally {
    closeSync(fd);
  }
}

function* filesUnder(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const name = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* filesUnder(name);
    else if (entry.isFile() || (entry.isSymbolicLink() && statSync(name).isFile())) yield name;
  }
}

function minimum(slice) {
  // Never interpret SDK, linker or dylib versions as deployment targets.
  const versions = slice.split(/^Load command \d+\s*$/m)
    .filter(command => /^\s*cmd\s+LC_(BUILD_VERSION|VERSION_MIN_MACOSX)\s*$/m.test(command));
  if (versions.length !== 1) return;
  const command = versions[0];
  const field = command.includes("LC_BUILD_VERSION") ? /^\s*minos\s+(\S+)\s*$/m : /^\s*version\s+(\S+)\s*$/m;
  return command.match(field)?.[1];
}

function supported(version) {
  const [major, minor = 0, patch = 0] = version.split(".").map(Number);
  return major < maximumMajor || (major === maximumMajor && minor === 0 && patch === 0);
}

export function checkMacMinos(app, run = execFileSync) {
  const results = [];
  const errors = [];
  for (const file of filesUnder(path.resolve(app))) {
    const expected = sliceCount(file);
    if (!expected) continue;
    const output = run("otool", ["-arch", "all", "-l", file], { encoding: "utf8" });
    const slices = output.split(/^Load command 0\s*$/m).slice(1);
    if (slices.length !== expected) {
      errors.push(file + " expected " + expected + " Mach-O slices, got " + slices.length);
      continue;
    }
    for (const [index, slice] of slices.entries()) {
      const label = file + (expected > 1 ? " (slice " + (index + 1) + ")" : "");
      const version = minimum(slice);
      if (!version || !/^\d+(?:\.\d+){0,2}$/.test(version)) {
        errors.push(label + " missing or invalid macOS minimum version");
      } else if (!supported(version)) {
        errors.push(label + " minos " + version + " exceeds " + maximum);
      } else {
        results.push(label + " minos " + version);
      }
    }
  }
  if (errors.length) throw new Error(errors.join("\n"));
  if (!results.length) throw new Error("No Mach-O files under " + app);
  return results;
}

if (process.argv[1] && pathToFileURL(realpathSync(process.argv[1])).href === import.meta.url) {
  try {
    if (!process.argv[2]) throw new Error("Missing app path");
    const results = checkMacMinos(process.argv[2]);
    console.log(results.join("\n"));
    console.log("Verified " + results.length + " Mach-O slices at or below macOS " + maximum);
  } catch (error) {
    console.error("macOS deployment target check failed\n" + error.message);
    process.exitCode = 1;
  }
}
