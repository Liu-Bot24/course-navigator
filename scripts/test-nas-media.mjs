import { execFileSync } from "node:child_process";

// A normal Docker build has a writable, executable /tmp. Exercise the
// extractor with the NAS runtime restrictions and no access to a library.
const image = process.argv[2];
if (!image || image.startsWith("-")) {
  throw new Error("Usage: node scripts/test-nas-media.mjs <image>");
}
execFileSync("docker", [
  "run", "--rm", "--pull=never", "--network=none", "--read-only",
  "--cap-drop=ALL", "--security-opt=no-new-privileges", "--pids-limit=192",
  "--tmpfs", "/tmp:rw,nosuid,nodev,noexec,size=512m,mode=1777",
  "--entrypoint", "/bin/sh", image, "-ec", `
    grep -q ' /tmp .*noexec' /proc/mounts
    yt-dlp --ignore-config --version
    yt-dlp --ignore-config --list-extractors > /tmp/extractors
    grep -qi '^youtube$' /tmp/extractors
    qjs -e 'console.log("QuickJS ready")'
    ffmpeg -version >/dev/null
  `,
], { stdio: "inherit", timeout: 60_000 });
