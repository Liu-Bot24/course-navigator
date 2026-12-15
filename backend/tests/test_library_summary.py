from fastapi.testclient import TestClient

from course_navigator.app import create_app
from course_navigator.config import Settings
from course_navigator.library import CourseLibrary
from course_navigator.models import CourseItem, StudyMaterial, TranscriptSegment


def test_summary_is_small_sorted_and_tracks_file_and_instance_changes(tmp_path):
    library = CourseLibrary(tmp_path)
    original = CourseItem(
        id="summary", title="Test", source_url="https://example.org/1", created_at="2026-06-10",
        transcript=[TranscriptSegment(start=0, end=21, text="large text")],
        study=StudyMaterial(one_line="lesson", translated_title="译名", time_map=[], outline=[],
                            high_fidelity_text="large text", detailed_notes="large notes"),
    )
    library.save(original)
    library.save(original.model_copy(update={"id": "first", "course_index": 2, "created_at": "2026-01-01"}))
    library.save(original.model_copy(update={"id": "new", "created_at": "2026-08-01"}))
    settings = Settings(data_dir=tmp_path, workspace_dir=tmp_path)
    with TestClient(create_app(settings=settings, env_path=None), base_url="http://127.0.0.1") as client:
        def rows():
            return client.get("/api/library-summary").json()

        summaries = rows()
        assert [row["id"] for row in summaries] == ["first", "new", "summary"]
        assert [row["id"] for row in client.get("/api/items").json()] == ["first", "new", "summary"]
        summary = summaries[-1]
        assert not ({"study", "transcript", "metadata", "source_identity"} & summary.keys())
        assert summary["translated_title"] == "译名"
        assert summary["has_transcript"] and not summary["has_metadata"]
        assert summary["duration"] == 21
        assert client.get("/api/items/summary").json()["study"]["high_fidelity_text"] == "large text"
        assert client.patch("/api/items/summary", json={"title": "edited"}).is_success
        assert rows()[-1]["title"] == "edited"
        library.delete("summary")
        assert len(rows()) == 2
        library.save(original.model_copy(update={"instance_id": "a" * 32}))
        assert rows()[-1]["instance_id"] == "a" * 32
        (tmp_path / "items/summary.json").write_text("bad", encoding="utf8")
        assert len(rows()) == 2
        assert "summary.json" in client.get("/api/library-errors").json()


def test_summary_does_not_cache_availability_of_downloads(tmp_path):
    item = CourseItem(id="test", title="Test", created_at="2026-06-10", source_url="https://example.org/1",
                      video_source_type="workspace", local_video_path="downloads/test.mp4")
    settings = Settings(data_dir=tmp_path, workspace_dir=tmp_path)
    with TestClient(create_app(settings=settings, env_path=None), base_url="http://127.0.0.1") as client:
        CourseLibrary(tmp_path).save(item)
        assert client.get("/api/library-summary").json()[0]["local_video_path"] is None
        (tmp_path / "downloads").mkdir(exist_ok=True)
        (tmp_path / "downloads/test.mp4").write_bytes(b"example")
        assert client.get("/api/library-summary").json()[0]["local_video_path"] == "downloads/test.mp4"
