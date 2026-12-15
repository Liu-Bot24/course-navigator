import { createHash, randomUUID } from "node:crypto";
import { promises as fs } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const root = fileURLToPath(new URL("../", import.meta.url));
export const components = JSON.parse(await fs.readFile(new URL("./components.json", import.meta.url), "utf8"));
export const digest = data => createHash("sha256").update(data).digest("hex");

export async function component(name) {
  const { url, sha256 } = components[name];
  const dir = path.join(root, "output", "components");
  const file = path.join(dir, sha256);
  await fs.mkdir(dir, { recursive: true });
  try {
    if (digest(await fs.readFile(file)) === sha256) return file;
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  console.log("Downloading", url);
  const response = await fetch(url, { signal: AbortSignal.timeout(300_000) });
  if (!response.ok) throw new Error(url + " HTTP " + response.status);
  const data = Buffer.from(await response.arrayBuffer());
  if (digest(data) !== sha256) throw new Error("SHA-256 mismatch: " + url);
  const pending = file + "." + randomUUID();
  await fs.writeFile(pending, data);
  await fs.rename(pending, file);
  return file;
}
