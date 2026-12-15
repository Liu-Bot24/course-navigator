"""Refresh the frozen wire contract from 0.1.9. Never run during cargo build."""
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "backend"))
from course_navigator import models
from course_navigator.config import ModelProfileConfig


def rule(schema):
    if "$ref" in schema:
        return {"model": schema["$ref"].split("/")[-1]}
    if "anyOf" in schema:
        inner, null = schema["anyOf"]
        assert null["type"] == "null"
        return dict(rule(inner), nullable=True)
    result = {key: value for key, value in schema.items() if key not in ("default", "title")}
    for key in ("items", "additionalProperties"):
        if key in schema:
            result[key] = rule(schema[key])
    return result


def export(model):
    schema = model.model_json_schema()
    if "$ref" in schema:
        schema = schema["$defs"][model.__name__]
    fields = {}
    for key, field in model.model_fields.items():
        spec = rule(schema["properties"][key])
        if model is models.CourseItem and key == "instance_id":
            spec["uuid"] = True
        elif not field.is_required():
            default = field.get_default(call_default_factory=True)
            spec["default"] = default.model_dump() if hasattr(default, "model_dump") else default
        if (model, key) in [(models.ExtractRequest, "url"), (models.DownloadRequest, "url"),
                             (models.CourseShareItem, "source_url")]:
            spec["source"] = True
        fields[key] = spec
    return fields


classes = [m for m in vars(models).values() if isinstance(m, type)
           and issubclass(m, models.BaseModel) and m is not models.BaseModel]
lines = []
for model in classes + [ModelProfileConfig]:
    fields = ",\n".join(f'    "{k}": {json.dumps(v, ensure_ascii=False)}' for k, v in export(model).items())
    lines.append(f'  "{model.__name__}": {{\n{fields}\n  }}')
Path(__file__).with_name("src").joinpath("contract.json").write_text(
    "{\n" + ",\n".join(lines) + "\n}\n", encoding="utf-8")
