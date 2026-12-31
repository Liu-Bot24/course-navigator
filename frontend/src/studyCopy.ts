import type { OutlineNode, StudyMaterial, StudySection, TranscriptSegment } from "./types";
import { alignTranscriptTranslations, composeSegmentLines, formatTime, type TextDisplayMode } from "./utils";

type GuideLabels = {
  studyBlockCount: string;
  prerequisites: string;
  noPrerequisites: string;
  thoughtPrompts: string;
  noPrompts: string;
  reviewSuggestions: string;
  noReviews: string;
  beginnerFocus: string;
  noBeginnerFocus: string;
  experiencedGuidance: string;
  noExperiencedGuidance: string;
};

// The guide and its clipboard representation use the same order and localized labels.
export function guideSections(study: StudyMaterial, labels: GuideLabels) {
  return [
    { title: labels.prerequisites, items: study.prerequisites, fallback: labels.noPrerequisites },
    { title: labels.thoughtPrompts, items: study.thought_prompts, fallback: labels.noPrompts },
    { title: labels.reviewSuggestions, items: study.review_suggestions, fallback: labels.noReviews },
    { title: labels.beginnerFocus, items: study.beginner_focus ?? [], fallback: labels.noBeginnerFocus },
    { title: labels.experiencedGuidance, items: study.experienced_guidance ?? [], fallback: labels.noExperiencedGuidance },
  ];
}

export function studyBlockCount(study: StudyMaterial, labels: GuideLabels): string {
  return study.time_map.length ? labels.studyBlockCount.replace("{count}", String(study.time_map.length)) : "";
}

function outlineMarkdown(nodes: OutlineNode[], depth = 1): string {
  return nodes.map((node) => [
    "#".repeat(Math.min(depth, 6)) + " [" + formatTime(node.start) + "] " + node.title,
    node.summary,
    outlineMarkdown(node.children, depth + 1),
  ].filter(Boolean).join("\n\n")).join("\n\n");
}

export function studyMarkdown(tab: Exclude<StudySection, "all">, study: StudyMaterial, labels: GuideLabels): string {
  if (tab === "detailed") return study.detailed_notes;
  if (tab === "high") return study.high_fidelity_text;
  if (tab === "outline") return outlineMarkdown(study.outline);

  const sections = guideSections(study, labels)
    .filter(({ items }) => items.length)
    .map(({ title, items }) => "## " + title + "\n\n" + items.map((item) => "- " + item).join("\n"));
  if (!study.one_line.trim() && !sections.length) return "";
  return [study.one_line && "# " + study.one_line, studyBlockCount(study, labels), ...sections]
    .filter(Boolean).join("\n\n");
}

// Only strip formatting in prose. Timestamps, calculations, identifiers and code are content.
export function plainStudyText(markdown: string): string {
  let fence = "";
  const result: string[] = [];
  for (const line of markdown.split(/\r?\n/)) {
    if (fence) {
      if (line.trim() === fence) fence = "";
      else result.push(line);
      continue;
    }
    const start = line.match(/^\s*(`{3,}|~{3,})/);
    if (start) {
      fence = start[1];
      continue;
    }
    const prose = line
      .replace(/^ {0,3}#{1,6}\s+/, "")
      .replace(/^ {0,3}>\s+/, "")
      .replace(/^(\s*)[-*+]\s+/, "$1• ");
    result.push(prose.split(/(`+[^`]+`+)/).map((part, index) => index % 2
      ? part.replace(/^`+|`+$/g, "")
      : part
        .replace(/!?\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, "$1 ($2)")
        .replace(/\*\*([^*]+)\*\*(?!\d)/g, "$1")
        .replace(/(?<![\w*])\*([^\s*](?:[^*]*?[^\s*])?)\*(?![\w*])/g, "$1")
        .replace(/(?<!\w)__(.+?)__(?!\w)/g, "$1")
        .replace(/(?<!\w)_([^_\s](?:[^_]*?[^_\s])?)_(?!\w)/g, "$1")
    ).join(""));
  }
  return result.join("\n");
}

export function transcriptText(
  source: TranscriptSegment[],
  translated: TranscriptSegment[],
  mode: TextDisplayMode,
): string | null {
  const aligned = mode === "source" ? [] : alignTranscriptTranslations(source, translated);
  // On screen a missing translation falls back to the original. Never silently
  // put the original into a translation-only export or claim a partial copy is complete.
  if (mode === "target" && aligned.some((segment) => !segment?.text.trim())) return null;
  return source.map((segment, index) => {
    const lines = composeSegmentLines(segment, aligned[index], mode);
    return "[" + formatTime(segment.start) + "] " + lines.map((line) => line.text).join("\n");
  }).join("\n\n");
}
