"""Portable contracts captured from the 0.1.9 Python service (8b07ebc)."""
import hashlib
import json
from pathlib import Path

from fastapi.routing import APIRoute

from course_navigator.app import app
from course_navigator.course_inputs import study_input_fingerprint
from course_navigator.models import TranscriptSegment, VideoMetadata


def snapshot(name):
    path = Path(__file__).parents[2] / "fixtures" / "0.1.9" / f"{name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def test_study_input_vectors():
    for case in snapshot("study-input"):
        item = case["input"]
        digest = study_input_fingerprint(
            item["title"],
            [TranscriptSegment(**row) for row in item["transcript"]],
            item["source_language"],
            VideoMetadata(**item["metadata"]) if item["metadata"] else None,
        )
        assert digest == case["sha256"] == hashlib.sha256(case["serialized"].encode()).hexdigest()


def test_public_routes_and_schema():
    routes = [
        dict(path=route.path, methods=sorted(route.methods), name=route.name,
             include_in_schema=route.include_in_schema)
        for route in app.routes if isinstance(route, APIRoute)
    ]
    # Keep checking the complete frozen 0.1.9 surface, plus the P3 addition.
    added = dict(path="/api/library-summary", methods=["GET"], name="library_summary", include_in_schema=True)
    routes.remove(added)
    assert routes == snapshot("routes")
    schema = app.openapi().copy()
    schema["paths"] = schema["paths"].copy()
    assert set(schema["paths"].pop(added["path"])) == {"get"}
    schemas = schema["components"]["schemas"].copy()
    assert schemas.pop("CourseSummary")["properties"]["has_transcript"]["type"] == "boolean"
    schema["components"] = {**schema["components"], "schemas": schemas}
    assert schema == snapshot("openapi")
