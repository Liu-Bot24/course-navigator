import { describe, expect, it } from "vitest";
import { plainStudyText, transcriptText } from "./studyCopy";

describe("material copy", () => {
  it("removes prose formatting but keeps timestamps, code, arithmetic and links", () => {
    const text = [
      "[00:02-01:12] 复习", "", "### 重点", "他说**认真读**，*想一想*。",
      "- [原文](https://example.com/a_b) 和 `**literal**`",
      "C# x*y*z = a**2 + b**2, snake_case_id", "```txt", "# final", "**literal**", "```",
    ];
    expect(plainStudyText(text.join("\r\n"))).toBe([
      "[00:02-01:12] 复习", "", "重点", "他说认真读，想一想。",
      "• 原文 (https://example.com/a_b) 和 **literal**",
      "C# x*y*z = a**2 + b**2, snake_case_id", "# final", "**literal**",
    ].join("\n"));
  });

  it("preserves literal subtitles and does not duplicate identical bilingual lines", () => {
    const cues = [{ start: 0, end: 2, text: "**one**" }, { start: 3, end: 6, text: "# two" }];
    expect(transcriptText(cues, [cues[0]], "bilingual")).toBe("[00:00] **one**\n\n[00:03] # two");
    expect(transcriptText(cues, [cues[0]], "target")).toBeNull();
    expect(transcriptText([], [], "source")).toBe("");
  });
});
