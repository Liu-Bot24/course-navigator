import { expect, it } from "vitest";
import { isWebAsset, webBuildDir } from "../../scripts/runtime-source-files.mjs";

it("accepts only production assets below the web build directory", () => {
  expect(webBuildDir).toBe("frontend/dist");
  for (const name of [".git", ".env", ".env.local", "assets/.hidden.js", "assets/notes.swp",
    "assets/index.js.map", "../index.html", "app.py", "uv.lock", "backend/app.py",
    "frontend/src/main.tsx", "AGENTS.md", "assets/../notes.js"]) {
    expect(isWebAsset(name), name).toBe(false);
  }
  for (const name of ["index.html", "assets/lesson.js", "assets/caption.css", "brand/icon.png"]) {
    expect(isWebAsset(name), name).toBe(true);
  }
});
