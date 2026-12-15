import { expect, it, vi } from "vitest";
import { CourseDetails, summarize } from "./courseDetails";
import type { CourseItem } from "./types";

function lesson(id: string): CourseItem {
  return { id, title: id, source_url: id, duration: null, created_at: "2026", instance_id: id,
    transcript: [{ start: 0, end: 1, text: "body" }], study: null };
}

it("keeps only recently used details, never puts the body in a summary", async () => {
  const read = vi.fn(async (id: string) => lesson(id));
  const cache = new CourseDetails(read, 2);
  const [a, b, c] = ["a", "b", "c"].map((id) => summarize(lesson(id)));
  expect(a).not.toHaveProperty("transcript");
  expect(a).not.toHaveProperty("study");
  await Promise.all([cache.load(a), cache.load(a)]);
  await cache.load(b);
  await cache.load(a);
  await cache.load(c);
  expect(read).toHaveBeenCalledTimes(3);
  expect(cache.get(b)).toBeNull();
  expect(cache.get(a)).toEqual(lesson("a"));
  expect(cache.get({ ...a, instance_id: "new" })).toBeNull();
  expect(cache.get({ ...a, media_revision: 2 })).toBeNull();
});

it.each(["delete", "save", "reload"])("discards stale detail promises after %s", async (action) => {
  const item = lesson("a");
  const row = summarize(item);
  const cache = new CourseDetails(async () => item);
  const pending = cache.load(row);
  if (action === "save") cache.put({ ...item, title: "new" });
  else cache.invalidate(action === "delete" ? item.id : undefined);
  expect(await pending).toBeNull();
  expect(cache.get(row)?.title).toBe(action === "save" ? "new" : undefined);
});
