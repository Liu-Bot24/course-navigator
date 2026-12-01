from itertools import product

import pytest

from course_navigator import ai
from course_navigator.models import StudyMaterial, TranscriptSegment


def test_legacy_learning_evidence_is_independent_of_title_translation_and_never_a_generation_cache():
    line = TranscriptSegment(start=0, end=2, text="A lesson")
    guide_fields = ["prerequisites", "thought_prompts", "review_suggestions", "beginner_focus", "experienced_guidance"]
    for title, translated, output in product(["Lesson", "旧名\nLesson"], [None, "课程"], ["en", "zh-CN"]):
        placeholders = [f"{title} {suffix}" for suffix in
                        ["已更新标题译文。", "正在翻译字幕...", "已生成字幕译文。", "暂时没有可用字幕。"]]
        placeholders.append(f"No transcript is available for {title} yet.")
        for summary in ["", *placeholders, "为什么需要复习？", title + "已更新标题译文。"]:
            for guide in [None, *guide_fields]:
                study = StudyMaterial(one_line=summary, translated_title=translated, time_map=[], outline=[],
                                      detailed_notes="", high_fidelity_text="", translated_transcript=[line])
                if guide:
                    setattr(study, guide, ["An actual guide entry"])
                expected = bool(guide or (summary and summary not in placeholders))
                assert ai.study_learning_usable(study, "Renamed", [line], output) == expected
                assert not ai.study_cache_matches(study, "Renamed", [line], output)


def test_generation_refusal_preserves_existing_work_across_sections_and_languages():
    saved = StudyMaterial(one_line="Saved guide", time_map=[], outline=[], detailed_notes="Notes", high_fidelity_text="")
    baseline = saved.model_dump()
    line = TranscriptSegment(start=0, end=3, text="Course introduction")
    for transcript, output, section in product([[], [line]], ["en", "zh-CN"], ["all", "guide", "outline", "detailed", "high"]):
        reason = ai.NO_LEARNING_MODEL_MESSAGE if transcript else ai.NO_TRANSCRIPT_MESSAGE
        with pytest.raises(ValueError, match=reason):
            ai.regenerate_study_section("Lesson", transcript, saved, None, output, section)
        assert saved.model_dump() == baseline


def test_whole_course_context_preserves_the_order_and_spacing_of_selected_source_lines():
    for count, width, window in product([1, 9, 61], [3, 120], [2048, 64000]):
        lines = [TranscriptSegment(start=i, end=i + 1, text=f"Line {i} " + "课" * width) for i in range(count)]
        provider = ai.LlmProvider(base_url="https://model.invalid", api_key="", model="fake", context_window=window)
        header, *body = ai._whole_course_transcript_for_prompt(lines, provider, "").splitlines()
        selected = [int(s.partition(".")[0]) - 1 for s in body]
        assert selected[0] == 0
        assert all(rendered.endswith(lines[i].text) for i, rendered in zip(selected, body, strict=True))
        if header == "Full transcript:":
            assert selected == list(range(count))
        else:
            step = int(header.split("1 line in every ")[1].split(";")[0])
            assert step > 1 and selected == list(range(0, count, step))
