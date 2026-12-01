from course_navigator.subtitles import parse_subtitle_text


def _vtt_cues(cues):
    def timestamp(ms):
        return f"00:{ms // 1000:02}.{ms % 1000:03}"

    return "WEBVTT\n\n" + "\n\n".join(
        f"{timestamp(start)} --> {timestamp(end)}\n \n{text}" for start, end, text in cues
    )


def test_growing_rollups_keep_the_first_time_and_all_words_once():
    for step in [50, 125, 150]:
        for length in range(2, 9):
            words = [f"word{i}" for i in range(length)]
            cues = [(i * step, (i + 1) * step, " ".join(words[:i + 1])) for i in range(length)]
            parsed = parse_subtitle_text(_vtt_cues(cues), "vtt")
            assert [(s.start, s.end, s.text) for s in parsed] == [(0, length * step / 1000, " ".join(words))]


def test_fully_repeated_cues_bridge_overlap_but_a_real_gap_preserves_new_speech():
    for words in ["one two three", "课程 需要 复习 今天"]:
        for repeats in range(1, 6):
            for gap in [0, 5, 50]:
                cues = [(i * 1000, (i + 1) * 1000, words) for i in range(repeats + 1)]
                start = (repeats + 1) * 1000 + gap
                cues.append((start, start + 500, words + " next"))
                parsed = parse_subtitle_text(_vtt_cues(cues), "vtt")
                expected = [words, words + " next" if gap else "next"]
                assert [s.text for s in parsed] == expected, cues


def test_parse_webvtt_segments_with_cue_text():
    raw = """WEBVTT

00:00:01.000 --> 00:00:03.500
Hello there.

00:00:04.000 --> 00:00:06.250
This is a course.
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [segment.model_dump() for segment in segments] == [
        {"start": 1.0, "end": 3.5, "text": "Hello there."},
        {"start": 4.0, "end": 6.25, "text": "This is a course."},
    ]


def test_parse_webvtt_segments_without_hour_component():
    raw = """WEBVTT

00:00.860 --> 00:01.260
Hello

00:01.260 --> 00:01.700
大家好
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [segment.model_dump() for segment in segments] == [
        {"start": 0.86, "end": 1.26, "text": "Hello"},
        {"start": 1.26, "end": 1.7, "text": "大家好"},
    ]


def test_parse_srt_segments_with_sequence_numbers_and_multiline_text():
    raw = """1
00:00:10,000 --> 00:00:12,500
First line
second line

2
00:01:00,000 --> 00:01:05,000
Another cue
"""

    segments = parse_subtitle_text(raw, "srt")

    assert [segment.model_dump() for segment in segments] == [
        {"start": 10.0, "end": 12.5, "text": "First line second line"},
        {"start": 60.0, "end": 65.0, "text": "Another cue"},
    ]


def test_parse_subtitle_text_rejects_unknown_format():
    try:
        parse_subtitle_text("hello", "txt")
    except ValueError as exc:
        assert "Unsupported subtitle format" in str(exc)
    else:
        raise AssertionError("expected ValueError")


def test_parse_webvtt_rollup_captions_keep_incremental_text():
    raw = """WEBVTT

00:00:07.390 --> 00:00:07.400
Welcome to AI for everyone. AI is

00:00:07.390 --> 00:00:10.429
Welcome to AI for everyone. AI is changing the way we work and live, and

00:00:10.419 --> 00:00:10.429
changing the way we work and live, and

00:00:10.419 --> 00:00:12.780
changing the way we work and live, and this non-technical course will teach you
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [segment.text for segment in segments] == [
        "Welcome to AI for everyone. AI is changing the way we work and live, and",
        "this non-technical course will teach you",
    ]


def test_parse_webvtt_youtube_rollup_with_transition_cues_keeps_each_phrase_once():
    # YouTube's real layout: a long cue, a 10 ms transition cue that repeats it,
    # then the next long cue whose first line repeats it again. A block opens
    # with a line holding a single space (written \x20 so editors keep it).
    raw = """WEBVTT
Kind: captions
Language: en

00:00:02.000 --> 00:00:04.470 align:start position:0%
\x20
Hello,<00:00:02.480><c> this</c><00:00:02.720><c> is</c><00:00:03.360><c> the</c><00:00:03.600><c> first</c><00:00:03.840><c> line</c>

00:00:04.470 --> 00:00:04.480 align:start position:0%
Hello, this is the first line


00:00:04.480 --> 00:00:07.749 align:start position:0%
Hello, this is the first line
and<00:00:04.640><c> here</c><00:00:04.960><c> comes</c><00:00:05.440><c> the</c><00:00:05.920><c> second</c><00:00:06.560><c> one</c>

00:00:07.749 --> 00:00:07.759 align:start position:0%
and here comes the second one


00:00:07.759 --> 00:00:09.350 align:start position:0%
and here comes the second one
followed<00:00:08.320><c> by</c><00:00:08.559><c> a</c><00:00:08.800><c> third</c><00:00:09.120><c> line</c>
"""

    segments = parse_subtitle_text(raw, "vtt")
    words = " ".join(segment.text for segment in segments).split()

    assert words == (
        "Hello, this is the first line and here comes the second one followed by a third line".split()
    )
    # The block's opening line holds only a space; the first phrase keeps its own time.
    assert [(segment.start, segment.text) for segment in segments] == [
        (2.0, "Hello, this is the first line"),
        (4.47, "and here comes the second one"),
        (7.749, "followed by a third line"),
    ]


def test_parse_webvtt_collapses_a_chain_of_growing_cues_step_by_step():
    raw = """WEBVTT

00:00:00.000 --> 00:00:01.000
hello

00:00:00.150 --> 00:00:01.000
hello world

00:00:00.300 --> 00:00:01.000
hello world again
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [(segment.start, segment.text) for segment in segments] == [(0.0, "hello world again")]


def test_parse_subtitles_keeps_short_cues_that_repeat_a_word_after_gaps():
    raw = """WEBVTT

00:00:00.000 --> 00:00:00.100
go

00:00:00.150 --> 00:00:00.250
go

00:00:00.300 --> 00:00:00.400
go
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [segment.start for segment in segments] == [0.0, 0.15, 0.3]


def test_parse_srt_keeps_numeric_text_and_cues_without_blank_lines():
    raw = """1
00:00:01,000 --> 00:00:02,000
2024
2
00:00:02,000 --> 00:00:03,000
was a good year
00:00:03,000 --> 00:00:04,000
42
"""

    segments = parse_subtitle_text(raw, "srt")

    assert [segment.model_dump() for segment in segments] == [
        {"start": 1.0, "end": 2.0, "text": "2024"},
        {"start": 2.0, "end": 3.0, "text": "was a good year"},
        {"start": 3.0, "end": 4.0, "text": "42"},
    ]


def test_parse_subtitles_keeps_a_phrase_repeated_after_a_pause():
    raw = """WEBVTT

00:00:01.000 --> 00:00:02.000
thank you very much

00:00:30.000 --> 00:00:31.000
thank you very much
"""

    segments = parse_subtitle_text(raw, "vtt")

    assert [segment.text for segment in segments] == ["thank you very much", "thank you very much"]

def test_parse_srt_keeps_a_phrase_repeated_in_the_next_cue():
    raw = """1
00:00:00,000 --> 00:00:01,000
Thank you very much.

2
00:00:02,000 --> 00:00:03,000
Thank you very much.
"""

    segments = parse_subtitle_text(raw, "srt")

    assert [segment.text for segment in segments] == ["Thank you very much.", "Thank you very much."]


def test_parse_srt_dedupes_only_cues_that_overlap_the_previous_one():
    after_gap = """1
00:00:00,000 --> 00:00:01,000
Thank you very much.

2
00:00:01,040 --> 00:00:02,000
Thank you very much.
"""
    overlapping = after_gap.replace("00:00:01,040 -->", "00:00:00,990 -->")

    assert len(parse_subtitle_text(after_gap, "srt")) == 2
    assert [segment.text for segment in parse_subtitle_text(overlapping, "srt")] == ["Thank you very much."]
