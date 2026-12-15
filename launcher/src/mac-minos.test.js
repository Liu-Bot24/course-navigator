// @vitest-environment node
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { checkMacMinos } from "../../scripts/check-mac-minos.mjs";

const root = fileURLToPath(new URL("../../", import.meta.url));
const modern = (version) => [
  "Load command 0", "      cmd LC_SEGMENT_64",
  "Load command 1", "      cmd LC_BUILD_VERSION", " platform 1",
  "    minos " + version, "      sdk 26.3", "    tool 3", "  version 1230.1",
].join("\n");
const legacy = "Load command 0\n      cmd LC_VERSION_MIN_MACOSX\n  version 10.13\n      sdk 26.3";

describe("macOS deployment target", () => {
  let app;
  beforeEach(() => {
    mkdirSync(path.join(root, "output"), { recursive: true });
    app = mkdtempSync(path.join(root, "output", "Test App-"));
  });
  afterEach(() => rmSync(app, { recursive: true, force: true }));

  function fixture(name, header = "cffaedfe0c000001") {
    const file = path.join(app, "Contents", name);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, Buffer.from(header, "hex"));
    return file;
  }

  it("checks extensionless programs and nested libraries, ignoring the SDK and tool versions", () => {
    const launcher = fixture("MacOS/Course Navigator");
    const lib = fixture("Resources/runtime-tools/ffmpeg/libavcodec.62.dylib", "feedface00000007");
    fixture("Resources/Info.plist", "3c3f786d6c");
    const run = vi.fn((program, args) => {
      expect(program).toBe("otool");
      expect(args.slice(0, 3)).toEqual(["-arch", "all", "-l"]);
      return args[3] === launcher ? legacy : modern("11.0.0");
    });
    const result = checkMacMinos(app, run);
    expect(result).toContain(launcher + " minos 10.13");
    expect(result).toContain(lib + " minos 11.0.0");
    expect(run).toHaveBeenCalledTimes(2);
  });

  it.each(["11.0.1", "11.1", "11.10", "26.0"])("rejects minos %s in the second slice", (version) => {
    fixture("Resources/yt-dlp", "cafebabe00000002");
    const run = () => legacy + "\napp (architecture arm64):\n" + modern(version);
    expect(() => checkMacMinos(app, run)).toThrow("yt-dlp (slice 2) minos " + version + " exceeds 11.0");
  });

  it("requires every slice of a universal binary, even if the host slice is compatible", () => {
    fixture("Resources/tool", "bfbafeca02000000");
    expect(() => checkMacMinos(app, () => modern("11.0"))).toThrow("expected 2 Mach-O slices");
    expect(checkMacMinos(app, () => legacy + "\n" + modern("11.0"))).toHaveLength(2);
  });

  it("fails closed on missing or malformed version metadata and otool errors", () => {
    fixture("Resources/worker");
    for (const output of [modern("unknown"), modern("11.0").replace("minos 11.0", ""), "Load command 0\n    cmd LC_SOURCE_VERSION\n  version 1.0"]) {
      expect(() => checkMacMinos(app, () => output)).toThrow("missing or invalid");
    }
    expect(() => checkMacMinos(app, () => { throw new Error("otool failed"); })).toThrow("otool failed");
  });

  it("rejects a high legacy minimum and ambiguous deployment commands", () => {
    fixture("MacOS/old-tool");
    expect(() => checkMacMinos(app, () => legacy.replace("10.13", "12.0"))).toThrow("12.0 exceeds 11.0");
    const conflicting = legacy + "\nLoad command 1\n   cmd LC_BUILD_VERSION\n minos 26.0";
    expect(() => checkMacMinos(app, () => conflicting)).toThrow("missing or invalid");
  });

  it("does not accept an empty app", () => {
    expect(() => checkMacMinos(app)).toThrow("No Mach-O files");
  });

  it("checks the signed app before deleting the previous DMG or invoking hdiutil", () => {
    const script = readFileSync(path.join(root, "scripts/build-mac-dmg.sh"), "utf8");
    const check = script.indexOf('node "$ROOT_DIR/scripts/check-mac-minos.mjs" "$APP_PATH"');
    expect(check).toBeGreaterThan(script.indexOf("codesign --force --deep"));
    expect(check).toBeLessThan(script.indexOf('rm -f "$DMG_PATH"'));
    expect(check).toBeLessThan(script.indexOf("hdiutil create"));
  });
});
