import type { AsrCorrectionSuggestion, TranscriptSegment } from "./types";

const EDITOR_LINE_RE = /^\[(?<start>[0-9:.]+)-(?<end>[0-9:.]+)\]\s*(?<text>.*)$/;

export function transcriptToEditorText(transcript: TranscriptSegment[]): string {
  return transcript
    .map((segment) => `[${formatEditorTime(segment.start)}-${formatEditorTime(segment.end)}] ${segment.text}`)
    .join("\n");
}

export function editorTextToTranscript(value: string): TranscriptSegment[] {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line, index) => {
      const match = EDITOR_LINE_RE.exec(line);
      if (!match?.groups) {
        throw new Error(`第 ${index + 1} 行缺少时间戳`);
      }
      const start = editorTimeToSeconds(match.groups.start);
      const end = editorTimeToSeconds(match.groups.end);
      const text = match.groups.text.trim();
      if (!text) {
        throw new Error(`第 ${index + 1} 行字幕不能为空`);
      }
      if (end < start) {
        throw new Error(`第 ${index + 1} 行结束时间不能早于开始时间`);
      }
      return { start, end, text };
    });
}

/** Equal as the editor shows them: times to the millisecond, text without outer spaces. */
export function sameTranscript(left: TranscriptSegment[], right: TranscriptSegment[]): boolean {
  const sameTime = (a: number, b: number) => Math.round(a * 1000) === Math.round(b * 1000);
  return left.length === right.length && left.every((segment, index) =>
    sameTime(segment.start, right[index].start) && sameTime(segment.end, right[index].end)
    && segment.text.trim() === right[index].text.trim());
}

export function applyAsrSuggestion(
  transcript: TranscriptSegment[],
  suggestion: AsrCorrectionSuggestion,
): TranscriptSegment[] {
  return applyAsrSuggestions(transcript, [suggestion]);
}

export function applyAsrSuggestions(
  transcript: TranscriptSegment[],
  suggestions: ReadonlyArray<Pick<AsrCorrectionSuggestion, "segment_index" | "original_text" | "corrected_text">>,
): TranscriptSegment[] {
  if (!suggestions.length) return transcript;
  const result = [...transcript];
  for (const suggestion of suggestions) {
    const index = suggestion.segment_index;
    const segment = result[index];
    if (!Number.isInteger(index) || !segment) continue;
    result[index] = {
      ...segment,
      text: segment.text.replace(suggestion.original_text, () => suggestion.corrected_text),
    };
  }
  return result;
}

export type AsrSuggestionContext = {
  originalLine: string;
  correctedLine: string;
  originalMatched: boolean;
  correctedMatched: boolean;
};

export type AsrEditorHighlightRange = {
  id: string;
  start: number;
  end: number;
  status: AsrCorrectionSuggestion["status"];
  variant: "original" | "corrected";
};

export function asrSuggestionContext(
  transcript: TranscriptSegment[],
  suggestion: AsrCorrectionSuggestion,
): AsrSuggestionContext {
  const segmentText = transcript[suggestion.segment_index]?.text || suggestion.original_text;
  const originalIndex = segmentText.indexOf(suggestion.original_text);
  const correctedLine =
    originalIndex >= 0
      ? `${segmentText.slice(0, originalIndex)}${suggestion.corrected_text}${segmentText.slice(
          originalIndex + suggestion.original_text.length,
        )}`
      : suggestion.corrected_text;
  return {
    originalLine: segmentText,
    correctedLine,
    originalMatched: originalIndex >= 0,
    correctedMatched: correctedLine.includes(suggestion.corrected_text),
  };
}

export function asrEditorHighlightRanges(
  editorText: string,
  suggestions: AsrCorrectionSuggestion[],
  variant: "original" | "corrected" = "original",
): AsrEditorHighlightRange[] {
  const bySegment = new Map<number, AsrCorrectionSuggestion[]>();
  for (const suggestion of suggestions) {
    if (suggestion.status !== "pending") continue;
    const current = bySegment.get(suggestion.segment_index) ?? [];
    current.push(suggestion);
    bySegment.set(suggestion.segment_index, current);
  }

  const ranges: AsrEditorHighlightRange[] = [];
  const parts = editorText.split(/(\r?\n)/);
  let offset = 0;
  let segmentIndex = 0;
  for (let index = 0; index < parts.length; index += 2) {
    const line = parts[index] ?? "";
    const separator = parts[index + 1] ?? "";
    if (line.trim()) {
      const lineTextStart = transcriptLineTextStart(line);
      if (lineTextStart >= 0) {
        for (const suggestion of bySegment.get(segmentIndex) ?? []) {
          const needle = variant === "original" ? suggestion.original_text : suggestion.corrected_text;
          const localStart = line.indexOf(needle, lineTextStart);
          if (localStart >= 0) {
            ranges.push({
              id: suggestion.id,
              start: offset + localStart,
              end: offset + localStart + needle.length,
              status: suggestion.status,
              variant,
            });
          }
        }
      }
      segmentIndex += 1;
    }
    offset += line.length + separator.length;
  }

  return ranges
    .sort((left, right) => left.start - right.start || left.end - right.end)
    .filter((range, index, sorted) => index === 0 || range.start >= sorted[index - 1].end);
}

/**
 * Undoes the pending suggestions shown in an edited preview. Each one is
 * reverted where it was applied; one whose text the user edited counts as
 * handled by hand and is left as typed.
 */
export function previewTextToEditorText(
  previewText: string,
  suggestions: AsrCorrectionSuggestion[],
  editorText: string,
): string {
  const transcript = editorTextToTranscript(previewText);
  const positions = suggestionPositionsAfterEdit(transcript, suggestions, editorText);
  const reverts = suggestions
    .filter((suggestion) => typeof positions.get(suggestion.id) === "number")
    .map((suggestion) => ({ suggestion, position: positions.get(suggestion.id) as number }))
    // From the end, so reverting one never moves the positions still to revert.
    .sort((left, right) => right.position - left.position);
  for (const { suggestion, position } of reverts) {
    const segment = transcript[suggestion.segment_index];
    segment.text = `${segment.text.slice(0, position)}${suggestion.original_text}${segment.text.slice(position + suggestion.corrected_text.length)}`;
  }
  return transcriptToEditorText(transcript);
}

export function reconcilePreviewEditedSuggestions(
  previewText: string,
  suggestions: AsrCorrectionSuggestion[],
  editorText: string,
): AsrCorrectionSuggestion[] {
  const transcript = editorTextToTranscript(previewText);
  const positions = suggestionPositionsAfterEdit(transcript, suggestions, editorText);
  return suggestions.map((suggestion) => {
    if (suggestion.status !== "pending") return suggestion;
    const position = positions.get(suggestion.id);
    if (typeof position === "number") return suggestion;
    // Never shown in the preview: keep it while its correction is still possible.
    if (position === undefined && (transcript[suggestion.segment_index]?.text ?? "").includes(suggestion.corrected_text)) {
      return suggestion;
    }
    return { ...suggestion, status: "rejected" };
  });
}

/**
 * Where each pending suggestion's corrected text sits in the edited preview:
 * a position while the user's edit left it intact, null once the edit touched
 * it, and no entry when the preview never applied it. Preview edits arrive one
 * change at a time, so the edit is the span between the unchanged start and end.
 */
function suggestionPositionsAfterEdit(
  preview: TranscriptSegment[],
  suggestions: AsrCorrectionSuggestion[],
  editorText: string,
): Map<string, number | null> {
  const positions = new Map<string, number | null>();
  let source: TranscriptSegment[];
  try {
    source = editorTextToTranscript(editorText);
  } catch {
    return positions;
  }
  const bySegment = new Map<number, AsrCorrectionSuggestion[]>();
  for (const suggestion of suggestions) {
    if (suggestion.status !== "pending" || !suggestion.corrected_text) continue;
    const current = bySegment.get(suggestion.segment_index) ?? [];
    current.push(suggestion);
    bySegment.set(suggestion.segment_index, current);
  }
  for (const [segmentIndex, segmentSuggestions] of bySegment) {
    const sourceText = source[segmentIndex]?.text;
    const editedText = preview[segmentIndex]?.text;
    if (sourceText === undefined || editedText === undefined) continue;
    const { text: shownText, applied } = applySuggestionsWithPositions(sourceText, segmentSuggestions);
    const prefix = commonPrefixLength(shownText, editedText);
    const suffix = commonSuffixLength(shownText, editedText, prefix);
    const shift = editedText.length - shownText.length;
    for (const { suggestion, position } of applied) {
      const end = position + suggestion.corrected_text.length;
      const moved = end <= prefix ? position : position >= shownText.length - suffix ? position + shift : null;
      positions.set(
        suggestion.id,
        moved !== null && editedText.startsWith(suggestion.corrected_text, moved) ? moved : null,
      );
    }
  }
  return positions;
}

/** Replays how the preview applies suggestions and records where each landed. */
function applySuggestionsWithPositions(
  sourceText: string,
  suggestions: AsrCorrectionSuggestion[],
): { text: string; applied: { suggestion: AsrCorrectionSuggestion; position: number }[] } {
  let text = sourceText;
  const applied: { suggestion: AsrCorrectionSuggestion; position: number }[] = [];
  for (const suggestion of suggestions) {
    const at = suggestion.original_text ? text.indexOf(suggestion.original_text) : -1;
    if (at < 0) continue;
    text = `${text.slice(0, at)}${suggestion.corrected_text}${text.slice(at + suggestion.original_text.length)}`;
    const shift = suggestion.corrected_text.length - suggestion.original_text.length;
    for (const entry of applied) {
      if (entry.position >= at + suggestion.original_text.length) entry.position += shift;
    }
    applied.push({ suggestion, position: at });
  }
  return { text, applied };
}

function commonPrefixLength(left: string, right: string): number {
  let length = 0;
  while (length < left.length && length < right.length && left[length] === right[length]) length += 1;
  return length;
}

function commonSuffixLength(left: string, right: string, prefix: number): number {
  let length = 0;
  while (
    length < left.length - prefix &&
    length < right.length - prefix &&
    left[left.length - 1 - length] === right[right.length - 1 - length]
  ) {
    length += 1;
  }
  return length;
}
export function sortAsrReviewSuggestions(
  suggestions: AsrCorrectionSuggestion[],
  sortByConfidence: boolean,
): AsrCorrectionSuggestion[] {
  const indexed = suggestions.map((suggestion, index) => ({ suggestion, index }));
  if (sortByConfidence) {
    indexed.sort(
      (left, right) =>
        right.suggestion.confidence - left.suggestion.confidence ||
        left.index - right.index,
    );
  }
  return indexed.map((entry) => entry.suggestion);
}

export function sortAsrNavigationSuggestions(
  suggestions: AsrCorrectionSuggestion[],
): AsrCorrectionSuggestion[] {
  return [...suggestions].sort(
    (left, right) =>
      left.segment_index - right.segment_index ||
      left.start - right.start ||
      left.end - right.end ||
      left.original_text.localeCompare(right.original_text),
  );
}

export function filterAsrSuggestionsByConfidence(
  suggestions: AsrCorrectionSuggestion[],
  thresholdPercent: number,
): AsrCorrectionSuggestion[] {
  const normalizedThreshold = Number.isFinite(thresholdPercent)
    ? Math.min(100, Math.max(0, thresholdPercent))
    : 95;
  const threshold = normalizedThreshold / 100;
  return suggestions.filter((suggestion) => suggestion.confidence >= threshold);
}

export function formatEditorTime(seconds: number): string {
  const totalMs = Math.max(0, Math.round(seconds * 1000));
  const totalSeconds = Math.floor(totalMs / 1000);
  const milliseconds = totalMs % 1000;
  const minutes = Math.floor(totalSeconds / 60);
  const second = totalSeconds % 60;
  const hours = Math.floor(minutes / 60);
  const minute = minutes % 60;
  if (hours) {
    return `${pad(hours)}:${pad(minute)}:${pad(second)}.${padMs(milliseconds)}`;
  }
  return `${pad(minute)}:${pad(second)}.${padMs(milliseconds)}`;
}

function transcriptLineTextStart(line: string): number {
  const bracketEnd = line.indexOf("]");
  if (bracketEnd < 0) return -1;
  let index = bracketEnd + 1;
  while (index < line.length && /\s/.test(line[index])) {
    index += 1;
  }
  return index;
}

function editorTimeToSeconds(value: string): number {
  const parts = value.split(":");
  const secondsPart = parts.pop() ?? "0";
  const seconds = Number(secondsPart);
  const minutes = Number(parts.pop() ?? "0");
  const hours = Number(parts.pop() ?? "0");
  if ([seconds, minutes, hours].some((part) => Number.isNaN(part))) {
    throw new Error(`无法解析时间戳 ${value}`);
  }
  return hours * 3600 + minutes * 60 + seconds;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

function padMs(value: number): string {
  return String(value).padStart(3, "0");
}
