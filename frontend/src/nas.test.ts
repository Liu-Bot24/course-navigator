import { afterEach, expect, it, vi } from "vitest";
import { CourseDetails, summarize } from "./courseDetails";
import type { CourseItem } from "./types";

afterEach(() => {
  delete document.documentElement.dataset.library;
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("keeps a NAS revision when summarizing an item and invalidates stale details", () => {
  const lesson: CourseItem = {
    id: "demo", title: "Example", source_url: "local-video://demo",
    instance_id: "id", duration: 1, created_at: "2026", transcript: [], study: null, nas_revision: "one",
  };
  const cache = new CourseDetails(async () => lesson);
  cache.put(lesson);
  const row = summarize(lesson);
  expect(row.nas_revision).toBe("one");
  expect(cache.get(row)).toEqual(lesson);
  expect(cache.get({ ...row, nas_revision: "two" })).toBeNull();
});

it("never writes browser defaults when connecting to an empty center", async () => {
  document.documentElement.dataset.library = "nas";
  const api = await import("./api");
  const state = {
    manual_collections: [], manual_collection_groups: [], collection_order: [],
    collection_group_order: [], collection_group_assignments: {},
  };
  const fetchMock = vi.fn(async (_path: string, _opts: RequestInit) => ({ ok: true, json: async () => state }));
  vi.stubGlobal("fetch", fetchMock);
  const loaded = await api.getLibraryState();
  await api.saveLibraryState(loaded);
  expect(fetchMock).toHaveBeenCalledTimes(1);
  await api.saveLibraryState({ ...loaded, collection_order: ["New"] });
  expect(JSON.parse(String(fetchMock.mock.calls[1][1].body))).toEqual({
    ...loaded, collection_order: ["New"], _base: state,
  });
});

it("only submits the NAS revision of the lesson being edited", async () => {
  const api = await import("./api");
  const f = vi.fn().mockResolvedValue({ ok: true, json: async () => ({}) });
  vi.stubGlobal("fetch", f);
  await api.updateCourseItem("course", { title: "Revised" }, "revision");
  await api.deleteCourse("course", "revision");
  await api.deleteCourse("local");
  expect(f.mock.calls[0][1].headers).toEqual({ "Content-Type": "application/json", "If-Match": '"revision"' });
  expect(f.mock.calls[1][1].headers["If-Match"]).toBe('"revision"');
  expect(f.mock.calls[2][1].headers).not.toHaveProperty("If-Match");
});
