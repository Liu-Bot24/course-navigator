import { describe, expect, it } from "vitest";

import { alignTranscriptTranslations, buildWebVttTrack, canonicalSourceKey, formatTime, getBilibiliVideoId, getYouTubeVideoId } from "./utils";

it("partial and unordered tracks preserve index priority, first match, and the strict 0.4s boundary", () => {
  const starts = [0, 0.39999999999999997, 0.4, 0.4000000000000001, 1];
  const tracks: number[][] = [[]];
  for (const a of starts) {
    tracks.push([a]);
    for (const b of starts) tracks.push([a, b]);
  }
  const lines = (times: number[]) => times.map((start, i) => ({ start, end: start + 1, text: String(i) }));
  for (const a of starts) for (const b of starts) for (const c of starts) {
    const source = lines([a, b, c]);
    for (const times of [...tracks, [c, b, a], [a, b, c, a]]) {
      const translated = lines(times);
      const expected = source.map((s, i) => translated[i] ?? translated.find((t) => Math.abs(t.start - s.start) < 0.4));
      expect(alignTranscriptTranslations(source, translated)).toEqual(expected);
    }
  }
});

describe("canonicalSourceKey", () => {
  it("keeps query parameters that select a different video", () => {
    expect(canonicalSourceKey("https://www.bilibili.com/video/BV1xx?p=2")).not.toBe(
      canonicalSourceKey("https://www.bilibili.com/video/BV1xx?p=3"),
    );
    expect(canonicalSourceKey("https://example.com/watch?id=1")).not.toBe(
      canonicalSourceKey("https://example.com/watch?id=2"),
    );
  });

  it("ignores sharing parameters, fragments, order and a trailing slash", () => {
    expect(
      canonicalSourceKey("https://www.bilibili.com/video/BV1xx/?spm_id_from=333&p=2&vd_source=abc&utm_source=x#t"),
    ).toBe(canonicalSourceKey("https://www.bilibili.com/video/BV1xx?p=2"));
    expect(canonicalSourceKey("https://example.com/v?b=2&a=1")).toBe(canonicalSourceKey("https://example.com/v?a=1&b=2"));
    expect(canonicalSourceKey("https://www.youtube.com/watch?v=JPcx9qHzzgk&t=13s")).toBe("youtube:JPcx9qHzzgk");
  });
});

describe("formatTime", () => {
  it("formats seconds as mm:ss", () => {
    expect(formatTime(75)).toBe("01:15");
  });

  it("formats long durations as hh:mm:ss", () => {
    expect(formatTime(3670)).toBe("01:01:10");
  });
});

describe("getYouTubeVideoId", () => {
  it("extracts id from watch url", () => {
    expect(getYouTubeVideoId("https://www.youtube.com/watch?v=JPcx9qHzzgk&t=13s")).toBe(
      "JPcx9qHzzgk",
    );
  });

  it("extracts id from short url", () => {
    expect(getYouTubeVideoId("https://youtu.be/JPcx9qHzzgk")).toBe("JPcx9qHzzgk");
  });

  it("extracts id from shorts, live and embed urls like the backend", () => {
    for (const kind of ["shorts", "live", "embed"]) {
      expect(getYouTubeVideoId(`https://www.youtube.com/${kind}/JPcx9qHzzgk`)).toBe("JPcx9qHzzgk");
    }
    expect(getYouTubeVideoId("https://www.youtube.com/channel/UC123")).toBeNull();
    expect(getYouTubeVideoId("https://www.youtube.com/shorts/JPcx9qHzzgk/extra")).toBeNull();
    expect(getYouTubeVideoId("https://www.youtube.com/shorts/JPcx9qHzzgk?v=other")).toBe("JPcx9qHzzgk");
    expect(getYouTubeVideoId("https://notyoutube.com/shorts/JPcx9qHzzgk")).toBeNull();
    expect(getYouTubeVideoId("https://notyoutube.com/watch?v=JPcx9qHzzgk")).toBeNull();
  });
});

describe("getBilibiliVideoId", () => {
  it("recognizes the provider DNS label in every supported link shape", () => {
    for (const prefix of ["", "www.", "media.cdn."]) {
      for (const suffix of ["", "/", "?share_source=copy", "#section"]) {
        for (const [domain, parse, path, id] of [
          ["bilibili.com", getBilibiliVideoId, "/video/BV1example", "BV1example"],
          ["youtube.com", getYouTubeVideoId, "/shorts/example", "example"],
          ["youtube.com", getYouTubeVideoId, "/embed/example", "example"],
          ["youtube.com", getYouTubeVideoId, "/live/example", "example"],
        ] as const) {
          expect(parse(`https://${prefix}${domain}${path}${suffix}`)).toBe(id);
          for (const host of [`${domain}.example`, `mirror-${domain}`]) {
            expect(parse(`https://${prefix}${host}${path}${suffix}`)).toBeNull();
          }
        }
      }
    }
  });

  it("extracts bvid from a Bilibili video url", () => {
    expect(
      getBilibiliVideoId(
        "https://www.bilibili.com/video/BV1iVoVBgERD/?spm_id_from=333.337.search-card.all.click",
      ),
    ).toBe("BV1iVoVBgERD");
  });
});

describe("buildWebVttTrack", () => {
  it("builds a native subtitle track from transcript segments", () => {
    expect(
      buildWebVttTrack([
        { start: 1.2, end: 3.4, text: "Hello\nworld" },
        { start: 3661, end: 3664.5, text: "Long line" },
      ]),
    ).toContain("00:00:01.200 --> 00:00:03.400\nHello world");
    expect(
      buildWebVttTrack([
        { start: 1.2, end: 3.4, text: "Hello\nworld" },
        { start: 3661, end: 3664.5, text: "Long line" },
      ]),
    ).toContain("01:01:01.000 --> 01:01:04.500\nLong line");
  });

  it("keeps cue end after the cue start even when source end is missing", () => {
    expect(buildWebVttTrack([{ start: 5, end: 5, text: "Short" }])).toContain(
      "00:00:05.000 --> 00:00:05.800",
    );
  });
});
