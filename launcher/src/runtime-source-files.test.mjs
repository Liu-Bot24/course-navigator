import { expect, it } from "vitest";
import { isExcluded, webBuildDir } from "../../scripts/runtime-source-files.mjs";

it("keeps build assets while excluding worktree pointers, local settings and editor files at every depth", () => {
  expect(webBuildDir).toBe("frontend/dist");
  for (const prefix of ["", "frontend/", "frontend/dist/", "frontend/dist/assets/"]) {
    for (const name of [".git", ".env", ".env.local", ".DS_Store", "._asset", "notes.swp"]) {
      for (const isDirectory of [false, true]) {
        expect(isExcluded(prefix + name, isDirectory), prefix + name).toBe(true);
      }
    }
    expect(isExcluded(prefix + ".env.example", false)).toBe(false);
  }
  for (const name of ["rust/target/bin/asr-worker.exe", "fixtures/0.1.9/openapi.json", "scripts/build-asr-worker.mjs", "DEVELOPMENT_LOG.md", ".internal-docs/notes.md", "output/audit/log", "scripts/runtime-source-files.mjs"]) {
    expect(isExcluded(name, false), name).toBe(true);
  }
  for (const name of ["frontend/dist/index.html", "frontend/dist/assets/lesson.js", "frontend/dist/assets/caption.css"]) {
    expect(isExcluded(name, false), name).toBe(false);
  }
});
