from __future__ import annotations

from pathlib import Path
from typing import Literal
from uuid import uuid4


OutputLanguage = Literal["zh-CN", "en", "ja"]
JobStatusValue = Literal["queued", "running", "cancelling", "cancelled", "succeeded", "failed"]
StudySection = Literal["all", "guide", "outline", "detailed", "high"]
ModelProviderType = Literal["openai", "anthropic"]
StudyDetailLevel = Literal["fast", "standard", "detailed", "faithful"]
TranscriptSource = Literal["subtitles", "asr", "online_asr", "imported"]
VideoSourceType = Literal["remote", "workspace", "external"]
LocalVideoPathImportMode = Literal["workspace", "external"]
VideoSourceBindingType = Literal["remote", "external"]
OnlineAsrProvider = Literal["none", "openai", "groq", "xai", "custom"]
TaskParameterKey = Literal[
    "title_translation",
    "subtitle_translation",
    "asr_correction",
    "semantic_segmentation",
    "guide",
    "outline",
    "interpretation",
    "high_fidelity",
]

from pydantic import BaseModel, Field, field_serializer, field_validator

from .source_urls import validate_source_url


class TranscriptSegment(BaseModel):
    start: float = Field(ge=0)
    end: float = Field(ge=0)
    text: str


class ExtractRequest(BaseModel):
    url: str
    mode: Literal["normal", "browser", "cookies"] = "normal"
    browser: str = "chrome"
    cookies_path: str | None = None
    language: str = "auto"
    subtitle_source: TranscriptSource = "subtitles"

    _validate_url = field_validator("url")(validate_source_url)


class DownloadRequest(BaseModel):
    url: str
    mode: Literal["normal", "browser", "cookies"] = "normal"
    browser: str = "chrome"
    cookies_path: str | None = None

    _validate_url = field_validator("url")(validate_source_url)


class CookieTextRequest(BaseModel):
    text: str = Field(min_length=1)


class CookieTextResponse(BaseModel):
    path: str


class LocalVideoPathImportRequest(BaseModel):
    paths: list[str] = Field(min_length=1)
    mode: LocalVideoPathImportMode = "external"


class LocalVideoFilePickerRequest(BaseModel):
    mode: LocalVideoPathImportMode = "external"


class VideoSourceBindingRequest(BaseModel):
    source_type: VideoSourceBindingType
    url: str | None = None
    path: str | None = None


class StudyRequest(BaseModel):
    output_language: OutputLanguage = "zh-CN"
    section: StudySection = "all"
    detail_level: StudyDetailLevel | None = None


class TranscriptUpdateRequest(BaseModel):
    transcript: list[TranscriptSegment]
    language: str | None = Field(default=None, pattern=r"^[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8})*$")


class CourseItemUpdate(BaseModel):
    title: str | None = Field(default=None, min_length=1, max_length=200)
    translated_title: str | None = Field(default=None, max_length=200)
    collection_group_title: str | None = Field(default=None, max_length=200)
    collection_title: str | None = Field(default=None, max_length=200)
    course_index: float | None = None
    sort_order: float | None = None


class LibraryState(BaseModel):
    manual_collections: list[str] = Field(default_factory=list)
    manual_collection_groups: list[str] = Field(default_factory=list)
    collection_order: list[str] = Field(default_factory=list)
    collection_group_order: list[str] = Field(default_factory=list)
    collection_group_assignments: dict[str, str] = Field(default_factory=dict)


class StudyJobStatus(BaseModel):
    job_id: str
    item_id: str
    status: JobStatusValue
    progress: int = Field(ge=0, le=100)
    phase: str
    message: str
    error: str | None = None
    started_at: str | None = None
    updated_at: str | None = None


class ModelProfileResponse(BaseModel):
    id: str
    name: str
    provider_type: ModelProviderType = "openai"
    base_url: str
    model: str
    context_window: int | None = Field(default=None, ge=1)
    max_tokens: int | None = Field(default=None, ge=1)
    has_api_key: bool
    api_key_preview: str | None = None


class ModelProfileUpdate(BaseModel):
    id: str
    name: str
    provider_type: ModelProviderType = "openai"
    base_url: str
    model: str
    context_window: int | None = Field(default=None, ge=1)
    max_tokens: int | None = Field(default=None, ge=1)
    api_key: str | None = None


class TaskParameterOverride(BaseModel):
    temperature: float | None = Field(default=None, ge=0, le=2)
    max_tokens: int | None = Field(default=None, ge=1)


class ModelSettingsResponse(BaseModel):
    profiles: list[ModelProfileResponse]
    translation_model_id: str
    learning_model_id: str
    global_model_id: str
    asr_model_id: str = "default"
    study_detail_level: StudyDetailLevel = "faithful"
    task_parameters: dict[TaskParameterKey, TaskParameterOverride] = Field(default_factory=dict)


class ModelSettingsUpdate(BaseModel):
    profiles: list[ModelProfileUpdate]
    translation_model_id: str
    learning_model_id: str
    global_model_id: str
    asr_model_id: str = "default"
    study_detail_level: StudyDetailLevel = "faithful"
    task_parameters: dict[TaskParameterKey, TaskParameterOverride] = Field(default_factory=dict)


AsrCorrectionSource = Literal["model", "search"]
AsrSearchProvider = Literal["tavily", "firecrawl"]


class AsrCorrectionSearchConfig(BaseModel):
    enabled: bool = False
    provider: AsrSearchProvider = "tavily"
    api_key: str | None = None
    base_url: str | None = None
    result_limit: int = Field(default=5, ge=1, le=10)


class AsrSearchServiceSettingsResponse(BaseModel):
    base_url: str | None = None
    has_api_key: bool = False
    api_key_preview: str | None = None


class AsrSearchSettingsResponse(BaseModel):
    enabled: bool = False
    provider: AsrSearchProvider = "tavily"
    result_limit: int = Field(default=5, ge=1, le=10)
    min_confidence: int = Field(default=80, ge=0, le=100)
    tavily: AsrSearchServiceSettingsResponse = Field(default_factory=AsrSearchServiceSettingsResponse)
    firecrawl: AsrSearchServiceSettingsResponse = Field(default_factory=AsrSearchServiceSettingsResponse)


class AsrSearchServiceSettingsUpdate(BaseModel):
    base_url: str | None = None
    api_key: str | None = None


class AsrSearchSettingsUpdate(BaseModel):
    enabled: bool | None = None
    provider: AsrSearchProvider | None = None
    result_limit: int | None = Field(default=None, ge=1, le=10)
    min_confidence: int | None = Field(default=None, ge=0, le=100)
    tavily: AsrSearchServiceSettingsUpdate | None = None
    firecrawl: AsrSearchServiceSettingsUpdate | None = None


class OnlineAsrServiceSettingsResponse(BaseModel):
    api_key_preview: str | None = None
    has_api_key: bool = False


class OnlineAsrCustomSettingsResponse(BaseModel):
    base_url: str | None = None
    model: str | None = None
    api_key_preview: str | None = None
    has_api_key: bool = False


class OnlineAsrSettingsResponse(BaseModel):
    provider: OnlineAsrProvider = "none"
    openai: OnlineAsrServiceSettingsResponse = Field(default_factory=OnlineAsrServiceSettingsResponse)
    groq: OnlineAsrServiceSettingsResponse = Field(default_factory=OnlineAsrServiceSettingsResponse)
    xai: OnlineAsrServiceSettingsResponse = Field(default_factory=OnlineAsrServiceSettingsResponse)
    custom: OnlineAsrCustomSettingsResponse = Field(default_factory=OnlineAsrCustomSettingsResponse)


class OnlineAsrServiceSettingsUpdate(BaseModel):
    model: str | None = None
    api_key: str | None = None


class OnlineAsrCustomSettingsUpdate(BaseModel):
    base_url: str | None = None
    model: str | None = None
    api_key: str | None = None


class OnlineAsrSettingsUpdate(BaseModel):
    provider: OnlineAsrProvider | None = None
    openai: OnlineAsrServiceSettingsUpdate | None = None
    groq: OnlineAsrServiceSettingsUpdate | None = None
    xai: OnlineAsrServiceSettingsUpdate | None = None
    custom: OnlineAsrCustomSettingsUpdate | None = None


class AsrCacheSettingsResponse(BaseModel):
    size_bytes: int = Field(ge=0)
    threshold_bytes: int = Field(ge=1)
    auto_cleanup_enabled: bool = True


class AsrCacheSettingsUpdate(BaseModel):
    auto_cleanup_enabled: bool


class AsrCacheCleanupResponse(AsrCacheSettingsResponse):
    cleaned_bytes: int = Field(ge=0)


class AsrCorrectionRequest(BaseModel):
    output_language: OutputLanguage = "zh-CN"
    transcript: list[TranscriptSegment] | None = None
    model_id: str | None = None
    user_context: str | None = Field(default=None, max_length=8000)
    search: AsrCorrectionSearchConfig = Field(default_factory=AsrCorrectionSearchConfig)
    min_confidence: int | None = Field(default=None, ge=0, le=100)


class AsrCorrectionSuggestion(BaseModel):
    id: str
    segment_index: int = Field(ge=0)
    start: float = Field(ge=0)
    end: float = Field(ge=0)
    original_text: str
    corrected_text: str
    confidence: float = Field(ge=0, le=1)
    reason: str
    evidence: str | None = None
    status: Literal["pending", "accepted", "rejected"] = "pending"
    source: AsrCorrectionSource = "model"


class AsrCorrectionResult(BaseModel):
    job_id: str
    item_id: str
    generated_at: str
    search_enabled: bool = False
    search_provider: AsrSearchProvider | None = None
    suggestions: list[AsrCorrectionSuggestion] = Field(default_factory=list)


class ModelListRequest(BaseModel):
    provider_type: ModelProviderType = "openai"
    base_url: str
    api_key: str | None = None
    profile_id: str | None = None


class ModelListResponse(BaseModel):
    models: list[str]


class DownloadResponse(BaseModel):
    path: str


class VideoMetadata(BaseModel):
    id: str
    title: str
    duration: float | None = None
    uploader: str | None = None
    channel: str | None = None
    creator: str | None = None
    description: str | None = None
    playlist_title: str | None = None
    playlist_index: int | None = None
    webpage_url: str
    extractor: str
    stream_url: str | None = None
    hls_manifest_url: str | None = None
    language: str | None = None
    subtitles: list[str] = Field(default_factory=list)
    automatic_captions: list[str] = Field(default_factory=list)


class CourseItem(BaseModel):
    id: str
    instance_id: str = Field(default_factory=lambda: uuid4().hex, pattern=r"^[0-9a-f]{32}$")
    source_identity: str | None = None
    media_revision: int = Field(default=0, ge=0)
    source_url: str
    title: str
    custom_title: bool = False
    video_source_type: VideoSourceType = "remote"
    collection_group_title: str | None = None
    collection_title: str | None = None
    course_index: float | None = None
    sort_order: float | None = None
    duration: float | None = None
    created_at: str
    transcript: list[TranscriptSegment] = Field(default_factory=list)
    transcript_source: TranscriptSource | None = None
    transcript_language: str | None = None
    metadata: VideoMetadata | None = None
    study: "StudyMaterial | None" = None
    local_video_path: Path | None = None

    @field_serializer("local_video_path")
    def serialize_local_video_path(self, value: Path | None) -> str | None:
        if value is None:
            return None
        if value.is_absolute():
            return str(value)
        return value.as_posix()


class CourseSummary(BaseModel, frozen=True):
    id: str
    instance_id: str
    media_revision: int
    source_url: str
    title: str
    translated_title: str | None
    collection_group_title: str | None
    collection_title: str | None
    course_index: float | None
    sort_order: float | None
    duration: float | None
    created_at: str
    video_source_type: VideoSourceType
    local_video_path: str | None
    has_transcript: bool
    has_metadata: bool


class TimeRange(BaseModel):
    start: float
    end: float
    title: str
    summary: str
    priority: Literal["focus", "skim", "skip", "review"] = "skim"


class OutlineNode(BaseModel):
    id: str
    start: float
    end: float
    title: str
    summary: str
    children: list["OutlineNode"] = Field(default_factory=list)


class StudyMaterial(BaseModel):
    output_language: OutputLanguage | None = None
    input_fingerprint: str | None = None
    generation_version: int | None = None
    learning_complete: bool = False
    outline_pending: bool = False
    translation_complete: bool = False
    one_line: str
    translated_title: str | None = None
    context_summary: str | None = None
    time_map: list[TimeRange]
    outline: list[OutlineNode]
    detailed_notes: str
    high_fidelity_text: str
    translated_transcript: list[TranscriptSegment] = Field(default_factory=list)
    prerequisites: list[str] = Field(default_factory=list)
    thought_prompts: list[str] = Field(default_factory=list)
    review_suggestions: list[str] = Field(default_factory=list)
    beginner_focus: list[str] = Field(default_factory=list)
    experienced_guidance: list[str] = Field(default_factory=list)


class CourseShareItem(BaseModel):
    id: str | None = Field(default=None, max_length=200)
    source_url: str
    title: str
    custom_title: bool = False
    collection_group_title: str | None = Field(default=None, max_length=200)
    collection_title: str | None = Field(default=None, max_length=200)
    course_index: float | None = None
    sort_order: float | None = None
    duration: float | None = None
    created_at: str | None = None
    transcript: list[TranscriptSegment] = Field(default_factory=list)
    transcript_source: TranscriptSource | None = None
    transcript_language: str | None = None
    metadata: VideoMetadata | None = None
    study: StudyMaterial | None = None

    # A package comes from someone else; its sources get the same check as typed ones.
    _validate_source_url = field_validator("source_url")(validate_source_url)


class CourseSharePackage(BaseModel):
    format: Literal["course-navigator-share"] = "course-navigator-share"
    version: int = 1
    exported_at: str | None = None
    message: str | None = Field(default=None, max_length=4000)
    items: list[CourseShareItem]


class CourseImportResponse(BaseModel):
    items: list[CourseItem]
    message: str | None = None


CourseItem.model_rebuild()
OutlineNode.model_rebuild()
