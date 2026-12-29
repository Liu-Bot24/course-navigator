export type TranscriptSegment = {
  start: number;
  end: number;
  text: string;
};

export type TimeRange = {
  start: number;
  end: number;
  title: string;
  summary: string;
  priority: "focus" | "skim" | "skip" | "review";
};

export type OutlineNode = {
  id: string;
  start: number;
  end: number;
  title: string;
  summary: string;
  children: OutlineNode[];
};

export type StudyMaterial = {
  output_language?: OutputLanguage | null;
  input_fingerprint?: string | null;
  generation_version?: number | null;
  learning_complete?: boolean;
  outline_pending?: boolean;
  translation_complete?: boolean;
  one_line: string;
  translated_title?: string | null;
  context_summary?: string | null;
  time_map: TimeRange[];
  outline: OutlineNode[];
  detailed_notes: string;
  high_fidelity_text: string;
  translated_transcript: TranscriptSegment[];
  prerequisites: string[];
  thought_prompts: string[];
  review_suggestions: string[];
  beginner_focus?: string[];
  experienced_guidance?: string[];
};

export type UiLanguage = "zh-CN" | "en";

export type OutputLanguage = "zh-CN" | "en" | "ja";
export type TranscriptSource = "subtitles" | "asr" | "online_asr" | "imported";
export type VideoSourceType = "remote" | "workspace" | "external";
export type LocalVideoImportMode = "workspace" | "external";
export type VideoSourceBindingInput = { source_type: "remote"; url: string } | { source_type: "external"; path: string };
export type OnlineAsrProvider = "none" | "openai" | "groq" | "xai" | "custom";
export type StudySection = "all" | "guide" | "outline" | "detailed" | "high";
export type ModelProviderType = "openai" | "anthropic";
export type StudyDetailLevel = "fast" | "standard" | "detailed" | "faithful";

export type LibraryState = {
  manual_collections: string[];
  manual_collection_groups: string[];
  collection_order: string[];
  collection_group_order: string[];
  collection_group_assignments: Record<string, string>;
};

export type TaskParameterKey =
  | "title_translation"
  | "subtitle_translation"
  | "asr_correction"
  | "semantic_segmentation"
  | "guide"
  | "outline"
  | "interpretation"
  | "high_fidelity";

export type TaskParameterOverride = {
  temperature?: number | null;
  max_tokens?: number | null;
};

export type JobStatusValue = "queued" | "running" | "cancelling" | "cancelled" | "succeeded" | "failed";

export type StudyJobStatus = {
  job_id: string;
  item_id: string;
  status: JobStatusValue;
  progress: number;
  phase: string;
  message: string;
  error: string | null;
  started_at?: string | null;
  updated_at?: string | null;
};

export type ModelProfile = {
  id: string;
  name: string;
  provider_type: ModelProviderType;
  base_url: string;
  model: string;
  context_window?: number | null;
  max_tokens?: number | null;
  has_api_key: boolean;
  api_key_preview: string | null;
};

export type ModelProfileInput = {
  id: string;
  name: string;
  provider_type: ModelProviderType;
  base_url: string;
  model: string;
  context_window?: number | null;
  max_tokens?: number | null;
  api_key?: string;
};

export type ModelSettings = {
  profiles: ModelProfile[];
  translation_model_id: string;
  learning_model_id: string;
  global_model_id: string;
  asr_model_id: string;
  study_detail_level: StudyDetailLevel;
  task_parameters: Partial<Record<TaskParameterKey, TaskParameterOverride>>;
};

export type ModelSettingsInput = {
  profiles: ModelProfileInput[];
  translation_model_id: string;
  learning_model_id: string;
  global_model_id: string;
  asr_model_id: string;
  study_detail_level: StudyDetailLevel;
  task_parameters: Partial<Record<TaskParameterKey, TaskParameterOverride>>;
};

export type AsrSearchProvider = "tavily" | "firecrawl";

export type AsrCorrectionSearchConfig = {
  enabled: boolean;
  provider: AsrSearchProvider;
  api_key?: string;
  base_url?: string;
  result_limit: number;
};

export type AsrSearchServiceSettings = {
  base_url?: string | null;
  has_api_key: boolean;
  api_key_preview: string | null;
};

export type AsrSearchSettings = {
  enabled: boolean;
  provider: AsrSearchProvider;
  result_limit: number;
  min_confidence: number;
  tavily: AsrSearchServiceSettings;
  firecrawl: AsrSearchServiceSettings;
};

export type AsrSearchServiceSettingsInput = {
  base_url?: string | null;
  api_key?: string;
};

export type AsrSearchSettingsInput = {
  enabled?: boolean;
  provider?: AsrSearchProvider;
  result_limit?: number;
  min_confidence?: number;
  tavily?: AsrSearchServiceSettingsInput;
  firecrawl?: AsrSearchServiceSettingsInput;
};

export type OnlineAsrServiceSettings = {
  has_api_key: boolean;
  api_key_preview: string | null;
};

export type OnlineAsrCustomSettings = OnlineAsrServiceSettings & {
  base_url?: string | null;
  model?: string | null;
};

export type OnlineAsrSettings = {
  provider: OnlineAsrProvider;
  openai: OnlineAsrServiceSettings;
  groq: OnlineAsrServiceSettings;
  xai: OnlineAsrServiceSettings;
  custom: OnlineAsrCustomSettings;
};

export type OnlineAsrServiceSettingsInput = {
  api_key?: string;
};

export type OnlineAsrCustomSettingsInput = OnlineAsrServiceSettingsInput & {
  base_url?: string | null;
  model?: string | null;
};

export type OnlineAsrSettingsInput = {
  provider?: OnlineAsrProvider;
  openai?: OnlineAsrServiceSettingsInput;
  groq?: OnlineAsrServiceSettingsInput;
  xai?: OnlineAsrServiceSettingsInput;
  custom?: OnlineAsrCustomSettingsInput;
};

export type AsrCacheSettings = {
  size_bytes: number;
  threshold_bytes: number;
  auto_cleanup_enabled: boolean;
};

export type AsrCacheCleanupResult = AsrCacheSettings & {
  cleaned_bytes: number;
};

export type AsrCorrectionSource = "model" | "search";
export type AsrCorrectionStatus = "pending" | "accepted" | "rejected";

export type AsrCorrectionSuggestion = {
  id: string;
  segment_index: number;
  start: number;
  end: number;
  original_text: string;
  corrected_text: string;
  confidence: number;
  reason: string;
  evidence?: string | null;
  status: AsrCorrectionStatus;
  source: AsrCorrectionSource;
};

export type AsrCorrectionResult = {
  job_id: string;
  item_id: string;
  generated_at: string;
  search_enabled: boolean;
  search_provider: AsrSearchProvider | null;
  suggestions: AsrCorrectionSuggestion[];
};

export type VideoMetadata = {
  id: string;
  title: string;
  duration: number | null;
  uploader?: string | null;
  channel?: string | null;
  creator?: string | null;
  description?: string | null;
  playlist_title?: string | null;
  playlist_index?: number | null;
  webpage_url: string;
  extractor: string;
  stream_url: string | null;
  hls_manifest_url?: string | null;
  language: string | null;
  subtitles: string[];
  automatic_captions: string[];
};

export type CourseItem = {
  nas_revision?:string;
  instance_id?: string;
  source_identity?: string | null;
  media_revision?: number;
  id: string;
  source_url: string;
  title: string;
  custom_title?: boolean;
  collection_group_title?: string | null;
  collection_title?: string | null;
  course_index?: number | null;
  sort_order?: number | null;
  duration: number | null;
  created_at: string;
  transcript: TranscriptSegment[];
  transcript_source?: TranscriptSource | null;
  transcript_language?: string | null;
  metadata?: VideoMetadata | null;
  study: StudyMaterial | null;
  video_source_type?: VideoSourceType;
  local_video_path?: string | null;
};

export type CourseSummary = Pick<CourseItem,
  "id" | "instance_id" | "nas_revision" | "media_revision" | "source_url" | "title" | "collection_group_title" |
  "collection_title" | "course_index" | "sort_order" | "duration" | "created_at" |
  "video_source_type" | "local_video_path"
> & {
  has_transcript: boolean;
  has_metadata: boolean;
  translated_title?: string | null;
};

export type CourseShareItem = {
  id?: string | null;
  source_url: string;
  title: string;
  custom_title?: boolean;
  collection_group_title?: string | null;
  collection_title?: string | null;
  course_index?: number | null;
  sort_order?: number | null;
  duration?: number | null;
  created_at?: string | null;
  transcript: TranscriptSegment[];
  transcript_source?: TranscriptSource | null;
  transcript_language?: string | null;
  metadata?: VideoMetadata | null;
  study?: StudyMaterial | null;
};

export type CourseSharePackage = {
  format: "course-navigator-share";
  version: 1;
  exported_at: string;
  message?: string | null;
  items: CourseShareItem[];
};

export type CourseImportResponse = {
  items: CourseItem[];
  message?: string | null;
};

export type ExtractMode = "normal" | "browser" | "cookies";
