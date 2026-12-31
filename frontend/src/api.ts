import { getYouTubeVideoId } from "./utils";
import type {
  AsrCacheCleanupResult,
  AsrCacheSettings,
  AsrCorrectionResult,
  AsrCorrectionSearchConfig,
  AsrSearchSettings,
  AsrSearchSettingsInput,
  CourseImportResponse,
  CourseItem,
  CourseSummary,
  CourseSharePackage,
  ExtractMode,
  LibraryState,
  LocalVideoImportMode,
  ModelSettings,
  ModelSettingsInput,
  ModelProviderType,
  OnlineAsrSettings,
  OnlineAsrSettingsInput,
  OutputLanguage,
  StudySection,
  StudyDetailLevel,
  StudyJobStatus,
  StudyMaterial,
  TranscriptSource,
  TranscriptSegment,
  VideoSourceBindingInput,
} from "./types";

export const isNas = typeof document !== "undefined" && document.documentElement.dataset.library === "nas";
let lastNasState: LibraryState | undefined;

function ifCurrent(revision?:string):RequestInit {
  return revision ? {headers:{"If-Match":'"'+revision+'"'}} : {};
}
export function apiPath(path: string): string {
  if (path.startsWith("/api/")) {
    return path;
  }
  return `/api${path.startsWith("/") ? path : `/${path}`}`;
}

export async function listSummaries(): Promise<CourseSummary[]> {
  return requestJson<CourseSummary[]>("/library-summary");
}

export async function getLibraryErrors(): Promise<Record<string, string>> {
  return requestJson<Record<string, string>>("/library-errors");
}

export async function getItem(itemId: string): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}`);
}

export async function getLibraryState(): Promise<LibraryState> {
  const value = await requestJson<LibraryState>("/library-state");
  if (isNas) lastNasState = structuredClone(value);
  return value;
}

export async function saveLibraryState(input: LibraryState): Promise<LibraryState> {
  if (isNas && JSON.stringify(input) === JSON.stringify(lastNasState)) return input;
  const value = await requestJson<LibraryState>("/library-state", {
    method: "PUT",
    body: JSON.stringify(isNas ? {...input, _base:lastNasState} : input),
  });
  if (isNas) lastNasState = structuredClone(value);
  return value;
}

export async function importCoursePackage(input: CourseSharePackage): Promise<CourseImportResponse> {
  return requestJson<CourseImportResponse>("/import", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

export type MediaEntry = {name:string;folder:boolean};
export function nasFolder(path:string){
  return requestJson<MediaEntry[]>("/nas/media?path="+encodeURIComponent(path));
}
export function linkNasVideos(paths:string[]){
  return requestJson<CourseItem[]>("/local-video-paths",{method:"POST",body:JSON.stringify({paths,mode:"external"})});
}

export async function importLocalVideo(file: File, itemId?:string, revision?:string): Promise<CourseItem> {
  const formData = new FormData();
  formData.append("file", file);
  const response = await fetch(apiPath(itemId ? "/items/"+encodeURIComponent(itemId)+"/upload-video" : "/local-videos"), {
    method: "POST",
    ...ifCurrent(revision),
    body: formData,
  });
  if (!response.ok) {
    const payload = await response.json().catch(() => null);
    throw Object.assign(new Error(payload?.detail ?? `Request failed: ${response.status}`),{status:response.status});
  }
  return response.json() as Promise<CourseItem>;
}

export async function importLocalVideosFromPicker(mode: LocalVideoImportMode): Promise<CourseItem[]> {
  return requestJson<CourseItem[]>("/local-video-file-picker", {
    method: "POST",
    body: JSON.stringify({ mode }),
  });
}

export async function bindVideoSource(itemId: string, input: VideoSourceBindingInput,revision?:string): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}/video-source`, {
    ...ifCurrent(revision),
    method: "POST",
    body: JSON.stringify(input),
  });
}

export async function bindVideoSourceFromPicker(itemId: string): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}/video-source-picker`, {
    method: "POST",
  });
}

export async function importWorkspaceVideoFromPicker(itemId: string): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}/workspace-video-picker`, {
    method: "POST",
  });
}

function desktopVideo(raw: string): boolean {
  try {
    const url = new URL(raw);
    if (!["https:", "http:"].includes(url.protocol) || url.username || url.password || url.port) return false;
    if (["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"].includes(url.hostname)) {
      return /^[\w-]{11}$/.test(getYouTubeVideoId(raw) ?? "");
    }
    return ["www.bilibili.com", "m.bilibili.com", "bilibili.com"].includes(url.hostname) &&
      /^\/video\/(?:BV[\da-zA-Z]{10}|av\d{1,20})\/?$/.test(url.pathname);
  } catch { return false; }
}

function mediaRequest(input: {url: string; mode: ExtractMode; browser: string; cookies_path?: string}): RequestInit {
  if (!isNas || input.mode !== "browser") return { method: "POST", body: JSON.stringify(input) };
  if (!desktopVideo(input.url)) {
    return { method: "POST", body: JSON.stringify({ ...input, mode: "normal", browser: undefined, cookies_path: undefined }) };
  }
  return {
    method: "POST",
    headers: { "x-cn-local-media": "1" },
    body: JSON.stringify({ ...input, cookies_path: undefined }),
  };
}

export async function extractCourse(input: {
  url: string;
  mode: ExtractMode;
  browser: string;
  cookies_path?: string;
  language?: string;
  subtitle_source?: TranscriptSource;
}): Promise<CourseItem> {
  return requestJson<CourseItem>("/extract", mediaRequest(input));
}

export async function startExtractJob(input: {
  url: string;
  mode: ExtractMode;
  browser: string;
  cookies_path?: string;
  language?: string;
  subtitle_source?: TranscriptSource;
}): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>("/extract-jobs", mediaRequest(input));
}

export async function previewCourse(input: {
  url: string;
  mode: ExtractMode;
  browser: string;
  cookies_path?: string;
  language?: string;
  subtitle_source?: TranscriptSource;
}): Promise<CourseItem> {
  return requestJson<CourseItem>("/preview", mediaRequest(input));
}

export async function saveCookieText(text: string): Promise<{ path: string }> {
  return requestJson<{ path: string }>("/cookies/text", {
    method: "POST",
    body: JSON.stringify({ text }),
  });
}

export async function generateStudy(
  itemId: string,
  outputLanguage: OutputLanguage,
  detailLevel?: StudyDetailLevel,
): Promise<StudyMaterial> {
  return requestJson<StudyMaterial>(`/items/${itemId}/study`, {
    method: "POST",
    body: JSON.stringify({ output_language: outputLanguage, detail_level: detailLevel }),
  });
}

export async function startStudyJob(
  itemId: string,
  outputLanguage: OutputLanguage,
  section: StudySection = "all",
  detailLevel?: StudyDetailLevel,
): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/items/${itemId}/study-jobs`, {
    method: "POST",
    body: JSON.stringify({ output_language: outputLanguage, section, detail_level: detailLevel }),
  });
}

export async function startTranslationJob(itemId: string, outputLanguage: OutputLanguage): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/items/${itemId}/translation-jobs`, {
    method: "POST",
    body: JSON.stringify({ output_language: outputLanguage }),
  });
}

export function getAgentJobs() {
  return requestJson<{ active: StudyJobStatus[]; saved: Record<string, string> }>("/agent-jobs");
}

export async function getStudyJob(jobId: string): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/jobs/${jobId}`);
}

export async function cancelJob(jobId: string): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/jobs/${jobId}/cancel`, {
    method: "POST",
  });
}

export async function cancelStudyJob(jobId: string): Promise<StudyJobStatus> {
  return cancelJob(jobId);
}

// `language` undefined keeps the saved track language; null marks it unknown.
export async function saveTranscript(
  itemId: string,
  transcript: TranscriptSegment[],
  language?: string | null,
  revision?: string,
): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}/transcript`, {
    ...ifCurrent(revision),
    method: "PUT",
    body: JSON.stringify(language === undefined ? { transcript } : { transcript, language }),
  });
}

export async function startAsrCorrectionJob(
  itemId: string,
  input: {
    output_language?: OutputLanguage;
    transcript?: TranscriptSegment[];
    model_id?: string;
    user_context?: string;
    search: AsrCorrectionSearchConfig;
  },
): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/items/${itemId}/asr-correction-jobs`, {
    method: "POST",
    body: JSON.stringify(input),
  });
}

export async function getAsrCorrectionResult(jobId: string): Promise<AsrCorrectionResult> {
  return requestJson<AsrCorrectionResult>(`/asr-correction-jobs/${jobId}/result`);
}

export async function getAsrSearchSettings(): Promise<AsrSearchSettings> {
  return requestJson<AsrSearchSettings>("/settings/asr-search");
}

export async function saveAsrSearchSettings(input: AsrSearchSettingsInput): Promise<AsrSearchSettings> {
  return requestJson<AsrSearchSettings>("/settings/asr-search", {
    method: "PUT",
    body: JSON.stringify(input),
  });
}

export async function getOnlineAsrSettings(): Promise<OnlineAsrSettings> {
  return requestJson<OnlineAsrSettings>("/settings/online-asr");
}

export async function saveOnlineAsrSettings(input: OnlineAsrSettingsInput): Promise<OnlineAsrSettings> {
  return requestJson<OnlineAsrSettings>("/settings/online-asr", {
    method: "PUT",
    body: JSON.stringify(input),
  });
}

export async function getAsrCacheSettings(): Promise<AsrCacheSettings> {
  return requestJson<AsrCacheSettings>("/settings/asr-cache");
}

export async function saveAsrCacheSettings(input: { auto_cleanup_enabled: boolean }): Promise<AsrCacheSettings> {
  return requestJson<AsrCacheSettings>("/settings/asr-cache", {
    method: "PUT",
    body: JSON.stringify(input),
  });
}

export async function cleanupAsrCache(): Promise<AsrCacheCleanupResult> {
  return requestJson<AsrCacheCleanupResult>("/settings/asr-cache/cleanup", {
    method: "POST",
  });
}

export async function deleteCourse(itemId: string,revision?:string): Promise<{ deleted: boolean }> {
  return requestJson<{ deleted: boolean }>(`/items/${itemId}`, {
    ...ifCurrent(revision),
    method: "DELETE",
  });
}

export async function updateCourseItem(
  itemId: string,
  input: {
    title?: string;
    translated_title?: string | null;
    collection_group_title?: string | null;
    collection_title?: string | null;
    course_index?: number | null;
    sort_order?: number | null;
  },
  revision?:string,
): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}`, {
    ...ifCurrent(revision),
    method: "PATCH",
    body: JSON.stringify(input),
  });
}

export async function deleteLocalVideo(itemId: string,revision?:string): Promise<CourseItem> {
  return requestJson<CourseItem>(`/items/${itemId}/local-video`, {
    ...ifCurrent(revision),
    method: "DELETE",
  });
}

export async function getModelSettings(): Promise<ModelSettings> {
  return requestJson<ModelSettings>("/settings/model");
}

export async function saveModelSettings(input: ModelSettingsInput): Promise<ModelSettings> {
  return requestJson<ModelSettings>("/settings/model", {
    method: "PUT",
    body: JSON.stringify(input),
  });
}

export async function listAvailableModels(input: {
  provider_type: ModelProviderType;
  base_url: string;
  api_key?: string;
  profile_id?: string;
}): Promise<{ models: string[] }> {
  return requestJson<{ models: string[] }>("/settings/models", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

export async function downloadVideo(
  itemId: string,
  input: { url: string; mode: ExtractMode; browser: string; cookies_path?: string },
): Promise<{ path: string }> {
  return requestJson<{ path: string }>(`/items/${itemId}/download`, mediaRequest(input));
}

export async function startDownloadJob(
  itemId: string,
  input: { url: string; mode: ExtractMode; browser: string; cookies_path?: string },
): Promise<StudyJobStatus> {
  return requestJson<StudyJobStatus>(`/items/${itemId}/download-jobs`, mediaRequest(input));
}

export function itemVideoPath(itemId: string): string {
  return apiPath(`/items/${encodeURIComponent(itemId)}/video`);
}

async function requestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(apiPath(path), {
    ...init,
    headers: { "Content-Type": "application/json", ...init?.headers },
  });
  if (!response.ok) {
    const payload = await response.json().catch(() => null);
    throw Object.assign(new Error(readErrorDetail(payload) ?? `Request failed: ${response.status}`), { status: response.status });
  }
  return response.json() as Promise<T>;
}

function readErrorDetail(payload: unknown): string | null {
  if (!payload || typeof payload !== "object") return null;
  const record = payload as Record<string, unknown>;
  const detail = record.detail;
  if (typeof detail === "string") return detail;
  if (Array.isArray(detail)) {
    const message = detail
      .map((entry) => {
        if (!entry || typeof entry !== "object") return "";
        const item = entry as Record<string, unknown>;
        return typeof item.msg === "string" ? item.msg : "";
      })
      .filter(Boolean)
      .join(", ");
    if (message) return message;
  }
  if (typeof record.message === "string") return record.message;
  if (typeof record.error === "string") return record.error;
  return null;
}
