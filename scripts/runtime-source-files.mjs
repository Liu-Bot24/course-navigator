import path from "node:path";

// The launcher serves this build from the Python service; Node.js is only
// needed here, at packaging time.
export const webBuildDir = "frontend/dist";

const excludedDirs = new Set([
  ".git",
  ".cargo",
  ".internal-docs",
  ".venv",
  "node_modules",
  "dist",
  "Casks",
  "backend/tests",
  "launcher",
  "rust",
  "fixtures",
  ".claude",
  ".worktrees",
  ".course-navigator",
  "course-navigator-workspace",
  "data",
  "downloads",
  "output",
  ".pytest_cache",
  ".ruff_cache",
  ".mypy_cache",
  "docs/superpowers",
]);

const excludedFiles = new Set([
  ".course-navigator-deps.json",
  ".gitignore",
  ".DS_Store",
  "DEVELOPMENT_LOG.md",
  "docs/native-build.md",
  "AGENTS.md",
  "scripts/build-asr-worker.mjs",
  "scripts/build-ffmpeg.mjs",
  "scripts/build-ffmpeg.sh",
  "scripts/components.mjs",
  "scripts/components.json",
  "scripts/prepare-libclang.mjs",
  "scripts/build-mac-dmg.sh",
  "scripts/check-mac-minos.mjs",
  "scripts/prepare-runtime-source.mjs",
  "scripts/runtime-source-files.mjs",
]);

export function normalize(relativePath) {
  return relativePath.split(path.sep).join("/");
}

export function isExcluded(relativePath, isDirectory) {
  const rel = normalize(relativePath);
  const name = path.posix.basename(rel);
  if (!rel) {
    return false;
  }
  if (isLocalPackagingJunk(name) || name === ".git") {
    return true;
  }
  if (name === ".env" || (name.startsWith(".env.") && name !== ".env.example")) {
    return true;
  }
  if (rel === webBuildDir || rel.startsWith(`${webBuildDir}/`)) {
    return false;
  }
  if (name === "__pycache__") {
    return true;
  }
  if (name.endsWith(".tsbuildinfo")) {
    return true;
  }
  if (rel.startsWith("frontend/src/") && name.includes(".test.")) {
    return true;
  }
  if (excludedFiles.has(rel)) {
    return true;
  }
  if (isDirectory && (excludedDirs.has(rel) || excludedDirs.has(name))) {
    return true;
  }
  for (const dir of excludedDirs) {
    if (rel.startsWith(`${dir}/`)) {
      return true;
    }
  }
  return false;
}

export function isLocalPackagingJunk(name) {
  return (
    name === ".DS_Store" ||
    name.startsWith("._") ||
    name.endsWith("~") ||
    name.endsWith(".swp") ||
    name.endsWith(".swo") ||
    name.endsWith(".swx")
  );
}
