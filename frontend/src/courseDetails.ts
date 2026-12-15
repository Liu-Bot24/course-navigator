import type { CourseItem, CourseSummary } from "./types";

export function summarize(item: CourseItem): CourseSummary {
  // Explicit allowlist: never spread a full response into the library.
  const { id, instance_id, media_revision, source_url, title, collection_group_title, collection_title,
    course_index, sort_order, created_at, video_source_type, local_video_path } = item;
  return {
    id, instance_id, media_revision, source_url, title, collection_group_title, collection_title,
    course_index, sort_order, created_at, video_source_type, local_video_path,
    duration: item.duration ?? item.metadata?.duration ?? (
      item.transcript.length ? item.transcript.reduce((end, line) => Math.max(end, line.end), 0) : null
    ),
    translated_title: item.study?.translated_title,
    has_transcript: Boolean(item.transcript.length),
    has_metadata: Boolean(item.metadata),
  };
}

export function matchesCourse(item: CourseSummary, query: string) {
  return [item.title, item.translated_title, item.collection_title, item.collection_group_title,
    item.source_url, item.course_index?.toString()].some((value) => value?.toLowerCase().includes(query));
}

export class CourseDetails {
  private readonly entries = new Map<string, CourseItem>();
  private readonly pending = new Map<string, Promise<CourseItem | null>>();

  constructor(private readonly read: (id: string) => Promise<CourseItem>, private readonly limit = 5) {}

  invalidate(id?: string) {
    if (id === undefined) {
      this.entries.clear();
      this.pending.clear();
    } else {
      this.entries.delete(id);
      this.pending.delete(id);
    }
  }

  put(item: CourseItem) {
    this.invalidate(item.id);
    this.entries.set(item.id, item);
    if (this.entries.size > this.limit) this.entries.delete(this.entries.keys().next().value!);
  }

  get(row: CourseSummary) {
    const item = this.entries.get(row.id);
    if (!item || item.instance_id !== row.instance_id || item.media_revision !== row.media_revision) return null;
    this.put(item);
    return item;
  }

  load(row: CourseSummary): Promise<CourseItem | null> {
    const cached = this.get(row);
    if (cached) return Promise.resolve(cached);
    const existing = this.pending.get(row.id);
    if (existing) return existing;
    // A write, deletion or newer request detaches this promise. A late
    // response must update neither the LRU nor the current selection.
    const request = this.read(row.id).then((item) => {
      if (this.pending.get(row.id) !== request || !item) return null;
      this.put(item);
      return item;
    }).finally(() => {
      if (this.pending.get(row.id) === request) this.pending.delete(row.id);
    });
    this.pending.set(row.id, request);
    return request;
  }
}
