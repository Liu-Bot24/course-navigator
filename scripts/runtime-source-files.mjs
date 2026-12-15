import path from "node:path";

export const webBuildDir = "frontend/dist";

// Only ship the browser build. No project traversal, source maps or dotenv files.
export function isWebAsset(relativePath) {
  const name = relativePath.split(path.sep).join("/");
  return /^(?:index\.html|apple-touch-icon\.png|favicon\.png|(?:brand|assets)\/[\w.-]+\.(?:png|svg|js|css|woff2))$/.test(name)
    && !path.basename(name).startsWith(".");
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
