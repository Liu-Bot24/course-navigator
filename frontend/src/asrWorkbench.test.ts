import { describe, expect, test } from "vitest";

import {
  applyAsrSuggestion,
  applyAsrSuggestions,
  asrEditorHighlightRanges,
  asrSuggestionContext,
  editorTextToTranscript,
  filterAsrSuggestionsByConfidence,
  previewTextToEditorText,
  reconcilePreviewEditedSuggestions,
  sortAsrNavigationSuggestions,
  sortAsrReviewSuggestions,
  transcriptToEditorText,
} from "./asrWorkbench";
import type { AsrCorrectionSuggestion, TranscriptSegment } from "./types";

const transcript: TranscriptSegment[] = [
  { start: 0, end: 4, text: "Opening idea." },
  { start: 4, end: 8, text: "Important detail." },
];

describe("ASR workbench transcript editor helpers", () => {
  test("accepted corrections insert literal text, including replacement tokens in code lessons", () => {
    for (const corrected_text of ["$&", "$$", "$'", "$`", "字$&"]) {
      for (const prefix of ["", "before "]) for (const suffix of ["", " term after"]) {
        const line = { start: 0, end: 1, text: prefix + "term" + suffix };
        const edit = { segment_index: 0, original_text: "term", corrected_text };
        expect(applyAsrSuggestions([line], [edit])[0].text).toBe(prefix + corrected_text + suffix);
      }
    }
  });

  test("a batch agrees with ordered single-line edits and never changes its input", () => {
    const source = Object.freeze([
      Object.freeze({ start: 0, end: 1, text: "a a" }),
      Object.freeze({ start: 1, end: 2, text: "b a" }),
    ]);
    const edits = [-1, 0, 1, 2].flatMap((segment_index) =>
      [["a", "b"], ["b", "a"], ["a", "字"]].map(([original_text, corrected_text]) => ({
        segment_index, original_text, corrected_text,
      })),
    );
    // A later edit can consume the output of an earlier edit on the same line.
    for (const first of edits) for (const second of edits) for (const third of edits) {
      const batch = [first, second, third];
      const expected = source.map((line, index) =>
        batch.reduce<string>((text, edit) => index === edit.segment_index
          ? text.replace(edit.original_text, edit.corrected_text) : text, line.text),
      );
      const result = applyAsrSuggestions([...source], batch);
      expect(result.map((line) => line.text)).toEqual(expected);
      expect(result.map(({ start, end }) => [start, end])).toEqual([[0, 1], [1, 2]]);
    }
  });

  test("serializes and parses editable timestamped transcript lines", () => {
    const text = transcriptToEditorText(transcript);

    expect(text).toContain("[00:00.000-00:04.000] Opening idea.");
    expect(editorTextToTranscript(text)).toEqual(transcript);
  });

  test("keeps timing while allowing edited source text to be parsed back", () => {
    const edited = "[00:00.000-00:04.000] Opening idea corrected.\n[00:04.000-00:08.000] Important detail.";

    expect(editorTextToTranscript(edited)).toEqual([
      { start: 0, end: 4, text: "Opening idea corrected." },
      { start: 4, end: 8, text: "Important detail." },
    ]);
  });

  test("applies an accepted suggestion to the matching segment only once", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-1",
      segment_index: 1,
      start: 4,
      end: 8,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "The surrounding lesson uses Crucial as the named term.",
      evidence: "Model context",
      status: "pending",
      source: "model",
    };

    const next = applyAsrSuggestion(transcript, suggestion);

    expect(next[0].text).toBe("Opening idea.");
    expect(next[1].text).toBe("Crucial detail.");
  });

  test("projects a short ASR patch back into the full subtitle line", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-2",
      segment_index: 1,
      start: 4,
      end: 8,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "术语应为 Crucial。",
      evidence: "相邻字幕使用同一术语。",
      status: "pending",
      source: "model",
    };

    expect(asrSuggestionContext(transcript, suggestion)).toEqual({
      originalLine: "Important detail.",
      correctedLine: "Crucial detail.",
      originalMatched: true,
      correctedMatched: true,
    });
  });

  test("builds highlight ranges inside the editable source transcript", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-3",
      segment_index: 1,
      start: 4,
      end: 8,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "术语应为 Crucial。",
      evidence: "相邻字幕使用同一术语。",
      status: "pending",
      source: "model",
    };
    const editorText = transcriptToEditorText(transcript);
    const [range] = asrEditorHighlightRanges(editorText, [suggestion]);

    expect(editorText.slice(range.start, range.end)).toBe("Important");
    expect(range.variant).toBe("original");
  });

  test("maps an unchanged editable preview back to the source transcript", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-4",
      segment_index: 1,
      start: 4,
      end: 8,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "术语应为 Crucial。",
      evidence: "相邻字幕使用同一术语。",
      status: "pending",
      source: "model",
    };

    const previewText = transcriptToEditorText([
      transcript[0],
      { ...transcript[1], text: "Crucial detail." },
    ]);

    expect(previewTextToEditorText(previewText, [suggestion], transcriptToEditorText(transcript))).toBe(transcriptToEditorText(transcript));
  });

  test("reverts a suggestion where it was applied when the line already had the corrected word", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-6",
      segment_index: 0,
      start: 0,
      end: 4,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "术语应为 Crucial。",
      evidence: "相邻字幕使用同一术语。",
      status: "pending",
      source: "model",
    };
    const source = [{ start: 0, end: 4, text: "Crucial step and Important detail." }];
    const editorText = transcriptToEditorText(source);
    const previewText = transcriptToEditorText([{ ...source[0], text: "Crucial step and Crucial detail!" }]);

    expect(editorTextToTranscript(previewTextToEditorText(previewText, [suggestion], editorText))[0].text).toBe(
      "Crucial step and Important detail!",
    );
  });

  test("leaves other words alone when the user retypes a corrected word", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-7",
      segment_index: 0,
      start: 0,
      end: 4,
      original_text: "TensorFloww",
      corrected_text: "TensorFlow",
      confidence: 0.92,
      reason: "拼写。",
      evidence: "术语。",
      status: "pending",
      source: "model",
    };
    const editorText = transcriptToEditorText([{ start: 0, end: 4, text: "TensorFlow replaces TensorFloww." }]);
    const previewText = transcriptToEditorText([{ start: 0, end: 4, text: "TensorFlow replaces PyTorch." }]);

    expect(editorTextToTranscript(previewTextToEditorText(previewText, [suggestion], editorText))[0].text).toBe(
      "TensorFlow replaces PyTorch.",
    );
    expect(reconcilePreviewEditedSuggestions(previewText, [suggestion], editorText)[0].status).toBe("rejected");

    // An edit elsewhere in the line keeps the suggestion and reverts it in place.
    const elsewhere = transcriptToEditorText([{ start: 0, end: 4, text: "TensorFlow now replaces TensorFlow." }]);
    expect(editorTextToTranscript(previewTextToEditorText(elsewhere, [suggestion], editorText))[0].text).toBe(
      "TensorFlow now replaces TensorFloww.",
    );
    expect(reconcilePreviewEditedSuggestions(elsewhere, [suggestion], editorText)[0].status).toBe("pending");
  });

  test("treats manual edits in the preview as resolving that suggestion", () => {
    const suggestion: AsrCorrectionSuggestion = {
      id: "patch-5",
      segment_index: 1,
      start: 4,
      end: 8,
      original_text: "Important",
      corrected_text: "Crucial",
      confidence: 0.92,
      reason: "术语应为 Crucial。",
      evidence: "相邻字幕使用同一术语。",
      status: "pending",
      source: "model",
    };
    const previewText = transcriptToEditorText([
      transcript[0],
      { ...transcript[1], text: "Useful detail." },
    ]);

    expect(editorTextToTranscript(previewTextToEditorText(previewText, [suggestion], transcriptToEditorText(transcript)))[1].text).toBe("Useful detail.");
    expect(reconcilePreviewEditedSuggestions(previewText, [suggestion], transcriptToEditorText(transcript))[0].status).toBe("rejected");
  });

  test("sorts review suggestions by confidence only when requested", () => {
    const suggestions: AsrCorrectionSuggestion[] = [
      asrSuggestion("low", 0.72),
      asrSuggestion("high", 0.98),
      asrSuggestion("middle", 0.95),
    ];

    expect(sortAsrReviewSuggestions(suggestions, false).map((suggestion) => suggestion.id)).toEqual([
      "low",
      "high",
      "middle",
    ]);
    expect(sortAsrReviewSuggestions(suggestions, true).map((suggestion) => suggestion.id)).toEqual([
      "high",
      "middle",
      "low",
    ]);
  });

  test("sorts navigation suggestions by transcript order", () => {
    const later = { ...asrSuggestion("later", 0.99), segment_index: 4, start: 40, end: 44 };
    const earlier = { ...asrSuggestion("earlier", 0.91), segment_index: 1, start: 10, end: 14 };
    const adjacent = { ...asrSuggestion("adjacent", 0.95), segment_index: 2, start: 20, end: 24 };

    expect(sortAsrReviewSuggestions([later, earlier, adjacent], true).map((suggestion) => suggestion.id)).toEqual([
      "later",
      "adjacent",
      "earlier",
    ]);
    expect(sortAsrNavigationSuggestions([later, earlier, adjacent]).map((suggestion) => suggestion.id)).toEqual([
      "earlier",
      "adjacent",
      "later",
    ]);
  });

  test("filters suggestions at or above a confidence percentage", () => {
    const suggestions: AsrCorrectionSuggestion[] = [
      asrSuggestion("below", 0.949),
      asrSuggestion("exact", 0.95),
      asrSuggestion("above", 0.981),
    ];

    expect(filterAsrSuggestionsByConfidence(suggestions, 95).map((suggestion) => suggestion.id)).toEqual([
      "exact",
      "above",
    ]);
  });
});

function asrSuggestion(id: string, confidence: number): AsrCorrectionSuggestion {
  return {
    id,
    segment_index: 0,
    start: 0,
    end: 4,
    original_text: "Opening",
    corrected_text: "Beginning",
    confidence,
    reason: "test",
    evidence: "test",
    status: "pending",
    source: "model",
  };
}
