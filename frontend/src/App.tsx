import { NAS_COPY, chooseUpload, useNasMedia, LauncherNotice, launcherBrowser } from "./NasMedia";
import { isNas, linkNasVideos } from "./api";
import { CourseDetails, summarize } from "./courseDetails";
import {
  ArrowLeft,
  ArrowDown,
  ArrowUp,
  BookOpen,
  Captions,
  Check,
  CheckCheck,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Copy,
  Download,
  FileInput,
  FileText,
  FolderPlus,
  GitCompare,
  Languages,
  Link2,
  Loader2,
  Maximize2,
  Minimize2,
  Pencil,
  Play,
  RefreshCcw,
  Save,
  Settings as SettingsIcon,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import type {
  ChangeEvent as ReactChangeEvent,
  CSSProperties,
  FormEvent as ReactFormEvent,
  MouseEvent as ReactMouseEvent,
  MutableRefObject,
  PointerEvent as ReactPointerEvent,
  ReactNode,
} from "react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";

import {
  bindVideoSource,
  bindVideoSourceFromPicker,
  cancelJob,
  cleanupAsrCache,
  deleteCourse,
  deleteLocalVideo,
  extractCourse,
  getAsrCacheSettings,
  getAsrCorrectionResult,
  getItem,
  getLibraryState,
  getLibraryErrors,
  getAsrSearchSettings,
  getModelSettings,
  getOnlineAsrSettings,
  getAgentJobs,
  getStudyJob,
  importCoursePackage,
  importLocalVideo,
  importLocalVideosFromPicker,
  importWorkspaceVideoFromPicker,
  itemVideoPath,
  listSummaries,
  listAvailableModels,
  previewCourse,
  saveCookieText,
  saveLibraryState,
  saveModelSettings,
  saveAsrSearchSettings,
  saveAsrCacheSettings,
  saveOnlineAsrSettings,
  saveTranscript,
  startExtractJob,
  startAsrCorrectionJob,
  startDownloadJob,
  startStudyJob,
  startTranslationJob,
  updateCourseItem as patchCourse,
} from "./api";
import {
  applyAsrSuggestion,
  applyAsrSuggestions,
  asrEditorHighlightRanges,
  asrSuggestionContext,
  type AsrEditorHighlightRange,
  editorTextToTranscript,
  filterAsrSuggestionsByConfidence,
  previewTextToEditorText,
  reconcilePreviewEditedSuggestions,
  sameTranscript,
  sortAsrNavigationSuggestions,
  sortAsrReviewSuggestions,
  transcriptToEditorText,
} from "./asrWorkbench";
import { parseUploadedSubtitleText } from "./subtitleUpload";
import type {
  AsrCorrectionSearchConfig,
  AsrCorrectionSuggestion,
  AsrCacheSettings,
  AsrSearchProvider,
  AsrSearchSettings,
  AsrSearchSettingsInput,
  CourseSharePackage,
  CourseItem,
  CourseSummary,
  ExtractMode,
  LibraryState,
  LocalVideoImportMode,
  ModelProfile,
  ModelProfileInput,
  ModelProviderType,
  ModelSettings,
  ModelSettingsInput,
  OnlineAsrProvider,
  OnlineAsrSettings,
  OnlineAsrSettingsInput,
  OutputLanguage,
  OutlineNode,
  StudyMaterial,
  StudySection,
  StudyJobStatus,
  StudyDetailLevel,
  TaskParameterKey,
  TaskParameterOverride,
  TranscriptSource,
  TranscriptSegment,
  UiLanguage,
  VideoMetadata,
  VideoSourceBindingInput,
} from "./types";
import {
  alignTranscriptTranslations,
  buildWebVttTrack,
  canonicalSourceKey,
  composeSegmentLines,
  formatTime,
  getBilibiliVideoId,
  getYouTubeVideoId,
  type CaptionDisplayMode,
  type TextDisplayMode,
} from "./utils";
import { guideSections, studyBlockCount, studyMarkdown, transcriptText } from "./studyCopy";
import { useMaterialCopy } from "./useMaterialCopy";

type AiTab = "guide" | "outline" | "detailed" | "high";
type SourceMode = "embed" | "local";
type VideoSourceStatus = "missing" | "remote" | "external" | "workspace";
type CaptionPlacement = "overlay" | "panel";
type LayoutDragKind = "left" | "right" | "player";
type AsrSuggestionDirection = -1 | 1;
type SubtitleSourceChoice = TranscriptSource | "local_upload";
type StudyMapDetailMode = Extract<StudyDetailLevel, "standard" | "faithful">;
type ActiveJobKind = "study" | "translation" | "download" | "extract";
type StudyQueueTaskStatus = "queued" | "running" | "failed";
type StudyQueueTask = {
  id: string;
  itemId: string;
  itemTitle: string;
  section: StudySection;
  isInitialGeneration: boolean;
  outputLanguage: OutputLanguage;
  detailLevel: StudyMapDetailMode;
  status: StudyQueueTaskStatus;
  message: string | null;
  error: string | null;
  jobId: string | null;
};

function requestTranscriptSource(source: SubtitleSourceChoice): TranscriptSource {
  return source === "local_upload" ? "subtitles" : source;
}

function usesBackgroundSubtitleExtraction(source: SubtitleSourceChoice): boolean {
  return source !== "local_upload";
}
type ModelProfileDraft = Omit<ModelProfile, "context_window" | "max_tokens"> & {
  api_key: string;
  context_window: string;
  max_tokens: string;
};
type TaskParameterDraft = {
  temperature: string;
  max_tokens: string;
};
type CourseEditDraft = {
  title: string;
  translated_title: string;
  collection_group_title: string;
  collection_title: string;
  course_index: string;
};
type LibraryCollectionGroup = {
  key: string;
  title: string;
  value: string;
  groupTitle: string;
  items: CourseSummary[];
};
type LibraryCollectionEntry =
  | { type: "collection"; group: LibraryCollectionGroup }
  | { type: "group"; key: string; title: string; value: string; collections: LibraryCollectionGroup[]; collectionCount: number };
type SettingsDraft = {
  profiles: ModelProfileDraft[];
  active_profile_id: string;
  translation_model_id: string;
  learning_model_id: string;
  global_model_id: string;
  asr_model_id: string;
  study_detail_level: StudyDetailLevel;
  task_parameters: Record<TaskParameterKey, TaskParameterDraft>;
};
type AsrSearchDraft = {
  enabled: boolean;
  provider: AsrSearchProvider;
  api_key: string;
  api_key_preview: string | null;
  base_url: string;
  result_limit: string;
  min_confidence: string;
};
type OnlineAsrDraft = {
  provider: OnlineAsrProvider;
  openai_api_key: string;
  openai_api_key_preview: string | null;
  groq_api_key: string;
  groq_api_key_preview: string | null;
  xai_api_key: string;
  xai_api_key_preview: string | null;
  custom_base_url: string;
  custom_model: string;
  custom_api_key: string;
  custom_api_key_preview: string | null;
};
type AsrSuggestionHover = {
  suggestionId: string;
  left: number;
  top: number;
};
type ModelRoleKey = "translation_model_id" | "learning_model_id" | "global_model_id";
type YouTubePlayer = {
  destroy?: () => void;
  getCurrentTime?: () => number;
  getPlayerState?: () => number;
  playVideo?: () => void;
  setOption?: (module: string, option: string, value: unknown) => void;
  seekTo?: (seconds: number, allowSeekAhead: boolean) => void;
  unloadModule?: (module: string) => void;
};

declare global {
  interface Window {
    YT?: {
      Player: new (
        element: HTMLIFrameElement | string,
        options?: {
          events?: {
            onReady?: () => void;
            onStateChange?: () => void;
          };
        },
      ) => YouTubePlayer;
    };
    onYouTubeIframeAPIReady?: () => void;
  }
}

let youtubeApiPromise: Promise<void> | null = null;

const COPY = {
  "zh-CN": {
    subtitle: "视频学习工作台",
    urlPlaceholder: "粘贴课程或视频 URL",
    modeNormal: "公开访问",
    modeBrowser: "浏览器 Cookie",
    modeCookies: "Cookies 文件",
    openUrl: "打开视频并提取字幕",
    openUrlTitle: "打开视频，并自动提取原始字幕",
    getSubtitles: "获取字幕",
    getSubtitlesTitle: "为当前视频获取字幕",
    getSubtitlesConfirm: "当前课程已经有字幕。继续获取会覆盖现有字幕和对应学习结果，确定继续吗？",
    translateSubtitles: "翻译字幕",
    subtitleSource: "字幕来源",
    subtitleSourceOriginal: "原字幕优先",
    subtitleSourceAsr: "本地 ASR",
    subtitleSourceOnlineAsr: "在线 ASR",
    subtitleSourceLocalUpload: "本地上传",
    uploadSubtitleFile: "上传字幕文件",
    importingLocalSubtitle: "正在导入本地字幕",
    importLocalVideo: "导入本地视频",
    importLocalVideoFile: "选择本地视频文件",
    importingLocalVideo: "正在导入本地视频",
    linkingLocalVideo: "正在链接原位置视频",
    importVideoTitle: "导入视频",
    importVideoHelp: "选择复制到 Workspace，或只保留原文件位置的链接。",
    importVideoCopyToWorkspace: "复制到 Workspace",
    importVideoCopyHelp: "适合需要离线副本的视频，会占用 Workspace 空间。",
    importVideoLinkOriginal: "链接原位置",
    importVideoLinkHelp: "适合 NAS、外置盘或本机大文件，不会复制视频。",
    localVideoAlreadyCached: "本地视频已经在 Workspace 中",
    linkedVideoAlreadyMounted: "视频已链接原位置",
    localSubtitleNoTarget: "请先打开或选择一个课程，再上传本地字幕。",
    localSubtitleEmpty: "没有解析到可用字幕。",
    subtitlesReady: "已有字幕",
    translationReady: "已有译文",
    extractAuth: "提取登录",
    cookieSource: "Cookie 来源",
    cookieFile: "Cookie 文件",
    browserCookieHint: "chrome、safari、firefox 或 chrome:Default",
    fillCookieText: "填写 Cookie",
    cookieText: "Cookie 内容",
    cookieTextHelp: "可粘贴 cookies.txt、浏览器插件导出的 JSON，或请求头里的 Cookie 内容。",
    cookieTextPlaceholder: "Cookie: SID=...; YSC=...",
    saveCookie: "保存 Cookie",
    cookieSaved: "Cookie 已保存",
    interfaceLanguage: "界面",
    outputLanguage: "输出",
    displayMode: "显示模式",
    modelSettings: "模型设置",
    modelSettingsTitle: "模型配置",
    asrModelSettingsTitle: "ASR 模型档案",
    modelProfileLibrary: "模型档案",
    asrModelProfileLibrary: "ASR 模型档案",
    addModelProfile: "新增档案",
    addLibraryEntry: "新建",
    addCollection: "新建专辑",
    activeModelProfile: "正在编辑",
    unnamedModelProfile: "未命名档案",
    providerType: "接口格式",
    providerOpenAI: "OpenAI 格式",
    providerAnthropic: "Anthropic 格式",
    profileName: "档案名称",
    translationModel: "字幕模型",
    learningModel: "回顾模型",
    globalModel: "结构模型",
    translationModelHelp: "字幕逐句翻译和标题翻译，优先使用便宜、快速、稳定的小模型。",
    learningModelHelp: "为每个学习块生成解读和回顾。",
    globalModelHelp: "生成上下文摘要、语义分块、导览、大纲和跨块整合，需要更强的长上下文能力。",
    onlineAsrSettingsTitle: "ASR",
    onlineAsrSettingsHelp: "用于没有站方字幕时，通过语音识别生成带时间戳字幕。",
    onlineAsrProvider: "在线 ASR 服务",
    onlineAsrProviderHelp: "预设服务只需填写 API Key；自定义接口需兼容 OpenAI audio transcriptions。",
    onlineAsrProviderNone: "不使用在线 ASR",
    onlineAsrProviderOpenAI: "OpenAI Whisper",
    onlineAsrProviderGroq: "Groq Whisper",
    onlineAsrProviderXai: "xAI",
    onlineAsrProviderCustom: "自定义",
    onlineAsrApiKey: "在线 ASR API Key",
    onlineAsrCustomBaseUrl: "自定义接口地址",
    onlineAsrCustomModel: "自定义模型名称",
    onlineAsrPresetHelp: "选择在线 ASR 作为字幕来源时，会自动抽取音频、压缩并分块转写。",
    onlineAsrCustomHelp: "可填完整 /audio/transcriptions 地址，或兼容服务的 /v1 Base URL；响应需包含分段/词级时间戳、SRT 或 VTT，纯文本不能生成可对齐字幕。",
    onlineAsrProviderSaved: "在线 ASR 服务已保存",
    onlineAsrNotConfigured: "尚未配置在线 ASR 模型。请先在模型设置中选择并保存在线 ASR 服务，或将字幕来源改为本地 ASR。",
    asrCacheCleanupTitle: "ASR 缓存清理",
    asrCacheAutoCleanup: "超过 500M 自动清理ASR缓存",
    asrCacheCleanupNow: "立即清理",
    asrCacheCleaned: "ASR 缓存已清理",
    advancedModelSettings: "高级调用参数",
    advancedModelSettingsHelp: "未设置时使用推荐默认参数。这里覆盖具体任务调用；不熟悉模型参数时建议保持默认。",
    modelCapabilitySettings: "模型能力覆盖",
    taskStrategySettings: "任务策略覆盖",
    taskStrategyHelp: "按任务分别覆盖 Temperature 和最大输出。错误设置可能导致输出变短、JSON 解析失败、成本上升或结果不稳定。",
    titleTranslationTask: "标题翻译",
    subtitleTranslationTask: "字幕翻译",
    asrCorrectionTask: "ASR 校正",
    semanticSegmentationTask: "语义分块",
    guideTask: "导览",
    outlineTask: "大纲",
    interpretationTask: "解读",
    highFidelityTask: "回顾",
    modelBaseUrl: "接口地址",
    modelName: "模型",
    contextWindow: "上下文窗口上限（选填）",
    temperature: "Temperature（选填）",
    maxTokens: "最大输出上限（选填）",
    taskMaxTokens: "最大输出",
    fetchModels: "获取模型",
    fetchingModels: "正在获取",
    modelFetchFailed: "模型列表获取失败",
    noModelCandidates: "没有可用模型",
    modelApiKey: "API Key",
    modelConfigured: "已配置",
    modelNotConfigured: "未配置",
    cancel: "取消",
    closeDialog: "关闭",
    closeSettings: "关闭设置",
    saveSettings: "保存档案",
    settingsSaved: "档案已保存",
    saveAsrSettings: "保存 ASR 档案",
    modelRolesSaving: "正在保存模型选择",
    modelRolesSaved: "模型选择已保存",
    modelRolesSaveFailed: "模型选择保存失败",
    analyze: "提取字幕",
    previewing: "正在打开视频预览",
    extracting: "正在提取字幕",
    generating: "正在生成学习地图",
    caching: "正在缓存本地视频",
    library: "课程库",
    importCourses: "导入课程",
    exportCourses: "导出课程",
    addCollectionGroup: "新建分类",
    importCoursePackage: "导入课程包",
    exportCoursePackage: "导出课程包",
    exportCoursePackageTitle: "选择要导出的课程",
    exportCoursePackageHelp: "完整选择某个专辑时会保留专辑名称和排序；单独选择课程会导入到未归档。",
    exportSelected: "导出所选",
    selectCoursesToExport: "选择课程",
    shareMessage: "留言",
    shareMessagePlaceholder: "可以写一句想留给导入者的话，也可以留空。",
    expandExportCollection: "展开导出专辑",
    collapseExportCollection: "收起导出专辑",
    noExportSelection: "请先选择至少一个课程。",
    importPackageFailed: "课程包导入失败",
    importMessageTitle: "来自分享者的留言",
    closeImportMessage: "知道了",
    timeMap: "时间地图",
    collapseTimeMap: "收起时间地图",
    expandTimeMap: "展开时间地图",
    noDuration: "无时长",
    emptyLibrary: "打开一个视频开始学习。",
    noTimeMap: "生成学习地图后会显示 AI 分块时间地图。",
    noCourse: "尚未选择课程",
    pasteAndAnalyze: "粘贴 URL 后点击播放按钮，系统会自动提取字幕。",
    stream: "在线播放",
    local: "本地",
    cache: "缓存",
    importToWorkspace: "导入",
    importToWorkspaceTitle: "导入到 Workspace",
    importingWorkspaceVideo: "正在导入到 Workspace",
    bulkVideoSourceBinding: "管理视频源绑定",
    bulkVideoSourceHelp: "",
    expandVideoSourceGroup: "展开",
    collapseVideoSourceGroup: "收起",
    unboundVideoSource: "暂未绑定",
    onlineVideoSource: "在线视频",
    fileVideoSource: "文件链接",
    workspaceVideoSource: "本地视频",
    videoSourceField: "视频源",
    videoSourceRequired: "请填写视频源地址或路径。",
    saveVideoSource: "保存视频源",
    cancelVideoSourceEdit: "取消编辑视频源",
    bindFileVideoSource: "绑定",
    changeVideoSourceBinding: "更换",
    deleteWorkspaceVideo: "删除",
    deleteWorkspaceVideoTitle: "删除本地视频",
    deleteWorkspaceVideoConfirm: "确定要删除这个课程的本地视频吗？字幕和学习地图会保留。",
    bindVideoSource: "绑定视频源",
    changeVideoSource: "更换视频源",
    videoSourceDialogHelp: "为当前课程绑定线上视频链接，或从 Finder 选择本机、外置盘、NAS 上的视频文件。",
    onlineVideoLink: "线上视频链接",
    onlineVideoLinkPlaceholder: "https://...",
    useOnlineVideoLink: "使用线上链接",
    chooseLocalOrNasVideo: "选择本地或 NAS 文件",
    bindingVideoSource: "正在绑定视频源",
    workspaceVideoChangeDisabled: "Workspace 视频源不可直接更换",
    transcript: "字幕列表",
    copyTranscriptHint: "按当前语言显示方式复制全部字幕，含时间戳",
    copyStudyHint: "单击复制整栏 Markdown，双击复制纯文本",
    copiedMarkdown: "已复制 Markdown",
    copiedPlain: "已复制纯文本",
    copiedTranscript: "已复制全部字幕和时间戳",
    copyEmpty: "暂无可复制的内容",
    copyMissingTranslation: "译文尚未齐全，未复制",
    copyFailed: "复制失败，请检查浏览器的剪贴板权限",
    asrCorrection: "ASR 校正",
    openAsrCorrection: "打开 ASR 校正工作台",
    asrWorkbenchTitle: "ASR 校正工作台",
    asrWorkbenchSubtitle: "校正原字幕，保存后会刷新视频工作台的字幕。",
    backToWorkspace: "返回主工作台",
    sourceTranscriptEditor: "原字幕编辑区",
    saveTranscript: "保存字幕",
    transcriptSaved: "字幕已保存",
    transcriptSaveClearsTranslationConfirm: "这门课已有字幕译文。保存改动后的字幕会清空整份译文和翻译用的上下文摘要，需要时再重新翻译。确定保存吗？",
    localSubtitleReplaceConfirm: "当前课程已经有字幕。上传的字幕会替换现有字幕，已有的字幕译文也会被清空。确定继续吗？",
    asrPreviewInvalid: "修改后预览里有一行无法识别，原字幕没有改动",
    asrDiscardPreviewDraft: "放弃预览里的改动",
    asrLeaveConfirm: "工作台里有未保存的字幕修改或还没处理的校正建议，离开后会丢失；正在进行的校正也会停止。确定返回主工作台吗？",
    runAsrCorrection: "生成校正建议",
    asrModel: "ASR 校正模型",
    asrModelHelp: "选择用于校正字幕的模型档案。",
    asrUserContext: "附加参考信息",
    asrUserContextHelp: "写入你已经确认的术语、人名、产品名和常见误识别，模型会把它作为高优先级参考。",
    asrUserContextPlaceholder: "",
    asrMinConfidence: "最低置信度（%）",
    asrMinConfidenceHelp: "低于这个值的建议不会出现在列表里。",
    noModelProfiles: "还没有模型档案",
    configureModelProfiles: "管理 ASR 模型档案",
    asrCorrectionApiUnavailable: "ASR 校正接口暂不可用。请重启后端服务后再生成建议。",
    asrProgressTitle: "ASR 校正进行中",
    asrProgressElapsed: "已用时",
    asrProgressUpdated: "最近更新",
    asrProgressStale: "后端状态已经超过 30 秒没有更新，可能是模型接口长时间无响应。",
    asrPhaseQueued: "排队中",
    asrPhasePreparing: "准备请求",
    asrPhaseCandidate: "提取可疑术语",
    asrPhaseSearch: "搜索证据",
    asrPhaseBackground: "归纳搜索背景",
    asrPhaseReview: "生成建议",
    asrPhaseModelRequest: "发送模型请求",
    asrPhaseModelWait: "等待模型响应",
    asrPhaseModelParse: "解析模型返回",
    asrPhaseFinalizing: "整理结果",
    asrPhaseComplete: "完成",
    asrPhaseFailed: "失败",
    searchCalibration: "搜索校验",
    searchCalibrationOn: "开启搜索",
    searchCalibrationOff: "关闭搜索",
    searchProvider: "搜索服务",
    searchApiKey: "搜索 API Key",
    firecrawlBaseUrl: "Firecrawl 地址",
    searchResultLimit: "结果数",
    correctionSuggestions: "修改建议",
    noCorrectionSuggestions: "还没有修改建议。",
    rerunAsrCorrection: "再次生成校正建议",
    asrBeforeTranscript: "修改前",
    asrAfterTranscript: "修改后预览",
    expandSuggestions: "展开",
    collapseSuggestions: "收起",
    previousSuggestion: "上一个",
    nextSuggestion: "下一个",
    acceptCurrentSuggestionShortcut: "接受当前建议",
    saveAcceptedChanges: "接受后自动保存字幕",
    sortSuggestionsByConfidence: "按置信度从高到低排序",
    acceptConfidencePrefix: "一键接受置信度",
    acceptConfidenceSuffix: "% 以上的修改建议",
    acceptConfidenceAction: "接受高置信度建议",
    modelCalibration: "模型校验",
    suggestionDetail: "理由 / 证据",
    originalSpanNotFound: "原文未精确命中",
    candidateSpan: "候选片段",
    acceptChange: "接受",
    rejectChange: "拒绝",
    acceptAllChanges: "全部接受",
    originalText: "原文",
    correctedText: "建议",
    confidence: "置信度",
    evidence: "证据",
    reason: "理由",
    pendingChanges: "待处理",
    acceptedChanges: "已接受",
    rejectedChanges: "已拒绝",
    noAsrTranscript: "请先提取字幕后再进入 ASR 校正。",
    noVideo: "还没有加载视频",
    notEmbeddable: "这个来源暂时不能嵌入播放，但字幕导航仍可使用。",
    bilibiliEmbedUnavailable: "bilibili站外播放不提供字幕时间轴功能，建议缓存后观看。",
    forceStream: "强制在线播放",
    noTranscript: "还没有加载字幕。",
    noTranscriptForStudy: "请先打开视频并完成字幕提取，再翻译或生成学习地图。",
    guide: "导览",
    outline: "大纲",
    detailed: "解读",
    high: "回顾",
    selectFirst: "请先选择或提取一个课程。",
    noStudy: "这个课程已有字幕，但还没有学习地图。",
    generateStudy: "生成学习地图",
    regenerateGuide: "重新生成导览",
    regenerateOutline: "重新生成大纲",
    outlinePending: "大纲未生成，暂按学习块显示。可在「大纲」中单独重试。",
    regenerateDetailed: "重新生成解读",
    regenerateHigh: "重新生成回顾",
    regenerateFullStudy: "全部重新生成",
    studyQueueStatus: "学习地图生成队列",
    studyQueueRunning: "正在重建",
    studyQueueCurrent: "当前",
    studyQueueQueued: "排队中",
    studyQueueFailed: "学习地图任务失败",
    expandStudyQueue: "展开学习地图生成队列",
    collapseStudyQueue: "收起学习地图生成队列",
    cancelQueuedStudyTask: "取消排队任务",
    cancelStudyJob: "停止生成学习地图",
    cancelStudyJobButton: "停止",
    cancellingStudyJob: "正在停止学习地图生成",
    cancelExtractJob: "停止字幕提取",
    cancelTranslationJob: "停止翻译字幕",
    cancelDownloadJob: "停止缓存视频",
    cancelAsrCorrectionJob: "停止 ASR 校正",
    cancellingCurrentJob: "正在停止当前任务",
    retryStudyTask: "重试失败任务",
    dismissStudyTask: "清除失败任务",
    studyMapDetailLevel: "详细程度",
    studyMapDetailStandard: "标准",
    studyMapDetailFaithful: "高保真",
    expandStudySettings: "展开学习地图设置",
    collapseStudySettings: "收起学习地图设置",
    studyActionHint: "学习内容按当前输出语言生成；更改输出语言后需要重新生成。",
    deleteCourse: "删除课程",
    deleteCourseConfirm: "确定要从课程库删除这个课程吗？本地缓存和字幕文件也会一起移除。",
    editTitle: "编辑标题",
    saveTitle: "保存标题",
    cancelTitleEdit: "取消编辑标题",
    courseTitle: "课程标题",
    courseTranslatedTitle: "译文标题",
    courseCollection: "所属专辑",
    courseCollectionFallback: "未归档",
    emptyCollection: "暂无课程",
    emptyCollectionGroup: "还没有专辑",
    newCollectionPrompt: "输入新专辑名称",
    newCollectionGroupPrompt: "输入分类名称",
    collapseCollection: "收起专辑",
    expandCollection: "展开专辑",
    collapseCollectionGroup: "收起分类",
    expandCollectionGroup: "展开分类",
    deleteCollectionGroup: "删除分类",
    deleteCollectionGroupConfirm: "删除这个分类？分类里的专辑不会被删除，会移动到未分类。",
    editCollection: "编辑专辑",
    deleteCollection: "删除专辑",
    deleteCollectionConfirm: "删除这个专辑？课程不会被删除，会移动到未归档。",
    saveCollection: "保存专辑",
    cancelCollectionEdit: "取消编辑专辑",
    collectionTitle: "专辑名称",
    collectionGroupTitle: "分类",
    noCollectionGroup: "无分类",
    createCollectionOption: "新建专辑",
    createCollectionGroupOption: "新建分类",
    collectionTitleRequired: "专辑名称不能为空。",
    courseIndex: "课程序号",
    courseTitleRequired: "课程标题不能为空。",
    moveCourseUp: "上移课程",
    moveCourseDown: "下移课程",
    moveCollectionUp: "上移专辑",
    moveCollectionDown: "下移专辑",
    moveCollectionGroupUp: "上移分类",
    moveCollectionGroupDown: "下移分类",
    removeLocalCache: "移除缓存",
    removeLocalCacheConfirm: "确定要删除这个课程的本地视频缓存吗？字幕和学习地图会保留。",
    prerequisites: "预备知识",
    thoughtPrompts: "思考提示",
    reviewSuggestions: "复习建议",
    beginnerFocus: "初学学习建议",
    experiencedGuidance: "进阶学习建议",
    studyBlockCount: "已整理为 {count} 个学习块",
    noPrerequisites: "暂未标记预备知识。",
    noPrompts: "暂未生成思考提示。",
    noReviews: "暂未生成复习建议。",
    noBeginnerFocus: "暂未生成初学学习建议。",
    noExperiencedGuidance: "暂未生成进阶学习建议。",
    unknownError: "未知错误",
    outputZh: "中文",
    outputEn: "English",
    outputJa: "日本語",
    sourceOnly: "只看原文",
    targetOnly: "只看译文",
    bilingual: "双语",
    hideCaption: "隐藏字幕",
    sourceLabel: "原文",
    targetLabel: "译文",
    videoCaption: "视频字幕",
    captionOverlay: "浮层",
    captionPanel: "字幕栏",
    fullscreenVideo: "全屏",
    exitFullscreen: "退出全屏",
    fullscreenEscHint: "全屏模式请按 Esc 键退出",
    copyUrl: "复制 URL",
    outlineLevel1: "L1",
    outlineLevel2: "L2",
    outlineExpandAll: "全部",
  },
  en: {
    subtitle: "Video learning workspace",
    urlPlaceholder: "Paste a course or video URL",
    modeNormal: "Normal",
    modeBrowser: "Browser cookies",
    modeCookies: "Cookies file",
    openUrl: "Open and extract subtitles",
    openUrlTitle: "Open the video and extract source subtitles",
    getSubtitles: "Get subtitles",
    getSubtitlesTitle: "Get subtitles for the current video",
    getSubtitlesConfirm: "This course already has subtitles. Getting subtitles again will overwrite the current transcript and related study results. Continue?",
    translateSubtitles: "Translate subtitles",
    subtitleSource: "Subtitle source",
    subtitleSourceOriginal: "Source first",
    subtitleSourceAsr: "Local ASR",
    subtitleSourceOnlineAsr: "Online ASR",
    subtitleSourceLocalUpload: "Local upload",
    uploadSubtitleFile: "Upload subtitle file",
    importingLocalSubtitle: "Importing local subtitles",
    importLocalVideo: "Import local video",
    importLocalVideoFile: "Choose local video file",
    importingLocalVideo: "Importing local video",
    linkingLocalVideo: "Linking video",
    importVideoTitle: "Import video",
    importVideoHelp: "Choose whether to copy videos into the Workspace or keep links to their original files.",
    importVideoCopyToWorkspace: "Copy to Workspace",
    importVideoCopyHelp: "Best for offline copies. Uses Workspace storage.",
    importVideoLinkOriginal: "Link original file",
    importVideoLinkHelp: "Best for NAS, external drives, or large local files. Does not copy video data.",
    localVideoAlreadyCached: "This local video is already in the Workspace",
    linkedVideoAlreadyMounted: "This video is linked to its original file",
    localSubtitleNoTarget: "Open or select a course before uploading local subtitles.",
    localSubtitleEmpty: "No usable subtitles were found in this file.",
    subtitlesReady: "Transcript ready",
    translationReady: "Translation ready",
    extractAuth: "Auth",
    cookieSource: "Cookie source",
    cookieFile: "Cookie file",
    browserCookieHint: "chrome, safari, firefox, or chrome:Default",
    fillCookieText: "Enter Cookie",
    cookieText: "Cookie content",
    cookieTextHelp: "Paste cookies.txt, browser-extension JSON, or a Cookie header.",
    cookieTextPlaceholder: "Cookie: SID=...; YSC=...",
    saveCookie: "Save Cookie",
    cookieSaved: "Cookie saved",
    interfaceLanguage: "Interface",
    outputLanguage: "Output",
    displayMode: "Display mode",
    modelSettings: "Model settings",
    modelSettingsTitle: "Model settings",
    asrModelSettingsTitle: "ASR model profiles",
    modelProfileLibrary: "Model profiles",
    asrModelProfileLibrary: "ASR model profiles",
    addModelProfile: "Add profile",
    addLibraryEntry: "New",
    addCollection: "New collection",
    activeModelProfile: "Editing",
    unnamedModelProfile: "Unnamed profile",
    providerType: "API format",
    providerOpenAI: "OpenAI format",
    providerAnthropic: "Anthropic format",
    profileName: "Profile name",
    translationModel: "Subtitle model",
    learningModel: "Detailed model",
    globalModel: "Structure model",
    translationModelHelp: "Sentence-by-sentence subtitle and title translation; best with a fast, cheaper model.",
    learningModelHelp: "Generates the interpretation and recap for each learning block.",
    globalModelHelp: "Context summary, semantic segmentation, guide, outline, and cross-block synthesis.",
    onlineAsrSettingsTitle: "ASR",
    onlineAsrSettingsHelp: "Use speech recognition to generate timestamped subtitles when source subtitles are unavailable.",
    onlineAsrProvider: "Online ASR service",
    onlineAsrProviderHelp: "Preset services only need an API key; custom endpoints must be compatible with OpenAI audio transcriptions.",
    onlineAsrProviderNone: "Do not use online ASR",
    onlineAsrProviderOpenAI: "OpenAI Whisper",
    onlineAsrProviderGroq: "Groq Whisper",
    onlineAsrProviderXai: "xAI",
    onlineAsrProviderCustom: "Custom",
    onlineAsrApiKey: "Online ASR API Key",
    onlineAsrCustomBaseUrl: "Custom base URL",
    onlineAsrCustomModel: "Custom model name",
    onlineAsrPresetHelp: "When Online ASR is selected as the subtitle source, audio is extracted, compressed, split, and transcribed automatically.",
    onlineAsrCustomHelp: "Enter a full /audio/transcriptions URL or a compatible /v1 base URL. Responses need segment/word timestamps, SRT, or VTT; plain text cannot produce aligned subtitles.",
    onlineAsrProviderSaved: "Online ASR service saved",
    onlineAsrNotConfigured: "Online ASR is not configured. Choose and save an Online ASR service in Model Settings, or switch subtitle source to Local ASR.",
    asrCacheCleanupTitle: "ASR cache cleanup",
    asrCacheAutoCleanup: "Automatically clean ASR cache over 500 MB",
    asrCacheCleanupNow: "Clean now",
    asrCacheCleaned: "ASR cache cleaned",
    advancedModelSettings: "Advanced call parameters",
    advancedModelSettingsHelp: "Unset fields use recommended defaults. These values override individual task calls.",
    modelCapabilitySettings: "Model capability overrides",
    taskStrategySettings: "Task strategy overrides",
    taskStrategyHelp: "Override temperature and max output per task. Bad values can shorten output, break JSON, raise cost, or reduce stability.",
    titleTranslationTask: "Title translation",
    subtitleTranslationTask: "Subtitle translation",
    asrCorrectionTask: "ASR correction",
    semanticSegmentationTask: "Semantic segmentation",
    guideTask: "Guide",
    outlineTask: "Outline",
    interpretationTask: "Interpretation",
    highFidelityTask: "Detailed",
    modelBaseUrl: "Base URL",
    modelName: "Model",
    contextWindow: "Context window limit (optional)",
    temperature: "Temperature (optional)",
    maxTokens: "Max output limit (optional)",
    taskMaxTokens: "Max output",
    fetchModels: "Fetch models",
    fetchingModels: "Fetching",
    modelFetchFailed: "Failed to fetch models",
    noModelCandidates: "No models found",
    modelApiKey: "API Key",
    modelConfigured: "Configured",
    modelNotConfigured: "Not configured",
    cancel: "Cancel",
    closeDialog: "Close",
    closeSettings: "Close settings",
    saveSettings: "Save profile",
    settingsSaved: "Profile saved",
    saveAsrSettings: "Save ASR profile",
    modelRolesSaving: "Saving model selection",
    modelRolesSaved: "Model selection saved",
    modelRolesSaveFailed: "Failed to save model selection",
    analyze: "Extract subtitles",
    previewing: "Opening video preview",
    extracting: "Extracting subtitles",
    generating: "Generating study map",
    caching: "Caching video locally",
    library: "Library",
    importCourses: "Import courses",
    exportCourses: "Export courses",
    addCollectionGroup: "New category",
    importCoursePackage: "Import course package",
    exportCoursePackage: "Export course package",
    exportCoursePackageTitle: "Choose courses to export",
    exportCoursePackageHelp: "Selecting a full collection preserves its name and order. Individually selected courses import as unfiled.",
    exportSelected: "Export selected",
    selectCoursesToExport: "Select courses",
    shareMessage: "Message",
    shareMessagePlaceholder: "Add an optional note for the person importing this package.",
    expandExportCollection: "Expand export collection",
    collapseExportCollection: "Collapse export collection",
    noExportSelection: "Select at least one course first.",
    importPackageFailed: "Failed to import course package",
    importMessageTitle: "Message from the sharer",
    closeImportMessage: "Got it",
    timeMap: "Time Map",
    collapseTimeMap: "Collapse time map",
    expandTimeMap: "Expand time map",
    noDuration: "No duration",
    emptyLibrary: "Open a video to start.",
    noTimeMap: "The AI block time map appears after study generation.",
    noCourse: "No course selected",
    pasteAndAnalyze: "Paste a URL and press play; subtitles are extracted automatically.",
    stream: "Stream",
    local: "Local",
    cache: "Cache",
    importToWorkspace: "Import",
    importToWorkspaceTitle: "Import to Workspace",
    importingWorkspaceVideo: "Importing to Workspace",
    bulkVideoSourceBinding: "Manage video source bindings",
    bulkVideoSourceHelp: "",
    expandVideoSourceGroup: "Expand",
    collapseVideoSourceGroup: "Collapse",
    unboundVideoSource: "Unbound",
    onlineVideoSource: "Online video",
    fileVideoSource: "File link",
    workspaceVideoSource: "Local video",
    videoSourceField: "Video source",
    videoSourceRequired: "Enter a video source URL or path.",
    saveVideoSource: "Save video source",
    cancelVideoSourceEdit: "Cancel video source edit",
    bindFileVideoSource: "Bind",
    changeVideoSourceBinding: "Change",
    deleteWorkspaceVideo: "Delete",
    deleteWorkspaceVideoTitle: "Delete local video",
    deleteWorkspaceVideoConfirm: "Delete this course's local video? Subtitles and study map will be kept.",
    bindVideoSource: "Bind video source",
    changeVideoSource: "Change video source",
    videoSourceDialogHelp: "Bind an online video link, or choose a local, external drive, or NAS video file in Finder.",
    onlineVideoLink: "Online video link",
    onlineVideoLinkPlaceholder: "https://...",
    useOnlineVideoLink: "Use online link",
    chooseLocalOrNasVideo: "Choose local or NAS file",
    bindingVideoSource: "Binding video source",
    workspaceVideoChangeDisabled: "Workspace video sources cannot be changed directly",
    transcript: "Subtitle list",
    copyTranscriptHint: "Copy all subtitles in the selected display mode with timestamps",
    copyStudyHint: "Click to copy the whole section as Markdown. Double-click for plain text.",
    copiedMarkdown: "Copied as Markdown",
    copiedPlain: "Copied as plain text",
    copiedTranscript: "Copied all subtitles with timestamps",
    copyEmpty: "Nothing to copy yet",
    copyMissingTranslation: "Translation incomplete. Nothing copied.",
    copyFailed: "Copy failed. Check your browser’s clipboard permissions.",
    asrCorrection: "ASR correction",
    openAsrCorrection: "Open ASR correction workbench",
    asrWorkbenchTitle: "ASR correction workbench",
    asrWorkbenchSubtitle: "Correct source subtitles; saving refreshes captions in the video workspace.",
    backToWorkspace: "Back to main workspace",
    sourceTranscriptEditor: "Source transcript editor",
    saveTranscript: "Save transcript",
    transcriptSaved: "Transcript saved",
    transcriptSaveClearsTranslationConfirm: "This course has a subtitle translation. Saving the changed transcript clears the whole translation and its context summary; translate again when needed. Save anyway?",
    localSubtitleReplaceConfirm: "This course already has subtitles. The uploaded file replaces them and clears the existing subtitle translation. Continue?",
    asrPreviewInvalid: "A line in the after preview can't be read; the source transcript is unchanged",
    asrDiscardPreviewDraft: "Discard preview edits",
    asrLeaveConfirm: "The workbench has unsaved transcript edits or unreviewed suggestions that will be lost, and a running correction will be stopped. Go back to the main workspace?",
    runAsrCorrection: "Generate suggestions",
    asrModel: "ASR correction model",
    asrModelHelp: "Choose the model profile used for subtitle correction.",
    asrUserContext: "Additional reference info",
    asrUserContextHelp: "Add confirmed terms, names, products, and recurring ASR mistakes. The model treats this as high-priority context.",
    asrUserContextPlaceholder: "",
    asrMinConfidence: "Minimum confidence (%)",
    asrMinConfidenceHelp: "Suggestions below this value are not listed.",
    noModelProfiles: "No model profiles yet",
    configureModelProfiles: "Manage ASR model profiles",
    asrCorrectionApiUnavailable: "The ASR correction API is not available. Restart the backend service and try again.",
    asrProgressTitle: "ASR correction running",
    asrProgressElapsed: "Elapsed",
    asrProgressUpdated: "Last update",
    asrProgressStale: "The backend status has not updated for over 30 seconds. The model API may be taking too long to respond.",
    asrPhaseQueued: "Queued",
    asrPhasePreparing: "Preparing request",
    asrPhaseCandidate: "Finding suspicious terms",
    asrPhaseSearch: "Searching evidence",
    asrPhaseBackground: "Synthesizing search background",
    asrPhaseReview: "Generating suggestions",
    asrPhaseModelRequest: "Sending model request",
    asrPhaseModelWait: "Waiting for model",
    asrPhaseModelParse: "Parsing model response",
    asrPhaseFinalizing: "Finalizing results",
    asrPhaseComplete: "Complete",
    asrPhaseFailed: "Failed",
    searchCalibration: "Search validation",
    searchCalibrationOn: "Search on",
    searchCalibrationOff: "Search off",
    searchProvider: "Search service",
    searchApiKey: "Search API key",
    firecrawlBaseUrl: "Firecrawl URL",
    searchResultLimit: "Results",
    correctionSuggestions: "Change suggestions",
    noCorrectionSuggestions: "No suggestions yet.",
    rerunAsrCorrection: "Regenerate suggestions",
    asrBeforeTranscript: "Before",
    asrAfterTranscript: "After preview",
    expandSuggestions: "Expand",
    collapseSuggestions: "Collapse",
    previousSuggestion: "Previous",
    nextSuggestion: "Next",
    acceptCurrentSuggestionShortcut: "Accept current suggestion",
    saveAcceptedChanges: "Auto-save subtitles after accept",
    sortSuggestionsByConfidence: "Sort by confidence, high to low",
    acceptConfidencePrefix: "Accept suggestions at",
    acceptConfidenceSuffix: "% confidence or higher",
    acceptConfidenceAction: "Accept high-confidence suggestions",
    modelCalibration: "Model validation",
    suggestionDetail: "Reason / evidence",
    originalSpanNotFound: "Original span not found",
    candidateSpan: "Candidate span",
    acceptChange: "Accept",
    rejectChange: "Reject",
    acceptAllChanges: "Accept all",
    originalText: "Original",
    correctedText: "Suggested",
    confidence: "Confidence",
    evidence: "Evidence",
    reason: "Reason",
    pendingChanges: "Pending",
    acceptedChanges: "Accepted",
    rejectedChanges: "Rejected",
    noAsrTranscript: "Extract subtitles before opening ASR correction.",
    noVideo: "No video loaded",
    notEmbeddable: "This source is not embeddable yet. Transcript navigation still works.",
    bilibiliEmbedUnavailable: "Bilibili off-site playback does not provide subtitle timeline control. Cache the video for the best experience.",
    forceStream: "Force stream",
    noTranscript: "No transcript loaded.",
    noTranscriptForStudy: "Open the video and finish subtitle extraction before translating or generating a study map.",
    guide: "Guide",
    outline: "Outline",
    detailed: "Interpretation",
    high: "Detailed",
    selectFirst: "Select or extract a course first.",
    noStudy: "This course has a transcript but no AI study map yet.",
    generateStudy: "Generate study map",
    regenerateGuide: "Regenerate guide",
    regenerateOutline: "Regenerate outline",
    outlinePending: "The outline is unavailable. Learning blocks are shown for now. Retry in Outline.",
    regenerateDetailed: "Regenerate interpretation",
    regenerateHigh: "Regenerate detailed",
    regenerateFullStudy: "Regenerate all",
    studyQueueStatus: "Study map generation queue",
    studyQueueRunning: "Rebuilding",
    studyQueueCurrent: "Current",
    studyQueueQueued: "Queued",
    studyQueueFailed: "Study map task failed",
    expandStudyQueue: "Expand study map generation queue",
    collapseStudyQueue: "Collapse study map generation queue",
    cancelQueuedStudyTask: "Cancel queued task",
    cancelStudyJob: "Stop study map generation",
    cancelStudyJobButton: "Stop",
    cancellingStudyJob: "Stopping study map generation",
    cancelExtractJob: "Stop subtitle extraction",
    cancelTranslationJob: "Stop subtitle translation",
    cancelDownloadJob: "Stop video cache",
    cancelAsrCorrectionJob: "Stop ASR correction",
    cancellingCurrentJob: "Stopping current task",
    retryStudyTask: "Retry failed task",
    dismissStudyTask: "Dismiss failed task",
    studyMapDetailLevel: "Detail level",
    studyMapDetailStandard: "Standard",
    studyMapDetailFaithful: "High fidelity",
    expandStudySettings: "Expand study map settings",
    collapseStudySettings: "Collapse study map settings",
    studyActionHint: "Study content uses the current output language. Regenerate after changing it.",
    deleteCourse: "Delete course",
    deleteCourseConfirm: "Delete this course from the library? Local cache and subtitle files will be removed too.",
    editTitle: "Edit title",
    saveTitle: "Save title",
    cancelTitleEdit: "Cancel title edit",
    courseTitle: "Course title",
    courseTranslatedTitle: "Translated title",
    courseCollection: "Collection",
    courseCollectionFallback: "Unfiled",
    emptyCollection: "No courses yet",
    emptyCollectionGroup: "No collections yet",
    newCollectionPrompt: "Enter a new collection name",
    newCollectionGroupPrompt: "Enter a category name",
    collapseCollection: "Collapse collection",
    expandCollection: "Expand collection",
    collapseCollectionGroup: "Collapse category",
    expandCollectionGroup: "Expand category",
    deleteCollectionGroup: "Delete category",
    deleteCollectionGroupConfirm: "Delete this category? Collections stay in the library and move out of the category.",
    editCollection: "Edit collection",
    deleteCollection: "Delete collection",
    deleteCollectionConfirm: "Delete this collection? Courses stay in the library and move to Unfiled.",
    saveCollection: "Save collection",
    cancelCollectionEdit: "Cancel collection edit",
    collectionTitle: "Collection name",
    collectionGroupTitle: "Category",
    noCollectionGroup: "No category",
    createCollectionOption: "New collection",
    createCollectionGroupOption: "New category",
    collectionTitleRequired: "Collection name is required.",
    courseIndex: "Course no.",
    courseTitleRequired: "Course title is required.",
    moveCourseUp: "Move course up",
    moveCourseDown: "Move course down",
    moveCollectionUp: "Move collection up",
    moveCollectionDown: "Move collection down",
    moveCollectionGroupUp: "Move category up",
    moveCollectionGroupDown: "Move category down",
    removeLocalCache: "Remove cache",
    removeLocalCacheConfirm: "Remove this course's local video cache? Transcript and study map will stay.",
    prerequisites: "Prerequisites",
    thoughtPrompts: "Thought prompts",
    reviewSuggestions: "Review suggestions",
    beginnerFocus: "Beginner Learning Guidance",
    experiencedGuidance: "Advanced Learner Guidance",
    studyBlockCount: "{count} learning blocks",
    noPrerequisites: "No prerequisites flagged.",
    noPrompts: "No prompts generated.",
    noReviews: "No review suggestions.",
    noBeginnerFocus: "No beginner focus suggestions yet.",
    noExperiencedGuidance: "No experienced learner guidance yet.",
    unknownError: "Unknown error",
    outputZh: "中文",
    outputEn: "English",
    outputJa: "日本語",
    sourceOnly: "Source only",
    targetOnly: "Translation only",
    bilingual: "Bilingual",
    hideCaption: "Hide captions",
    sourceLabel: "Source",
    targetLabel: "Target",
    videoCaption: "Video captions",
    captionOverlay: "Overlay",
    captionPanel: "Caption bar",
    fullscreenVideo: "Fullscreen",
    exitFullscreen: "Exit fullscreen",
    fullscreenEscHint: "Press Esc to exit fullscreen",
    copyUrl: "Copy URL",
    outlineLevel1: "L1",
    outlineLevel2: "L2",
    outlineExpandAll: "All",
  },
} satisfies Record<UiLanguage, Record<string, string>>;

const DEFAULT_LAYOUT = {
  leftWidth: 270,
  rightWidth: 500,
  playerHeight: 440,
};
const MIN_LEFT_WIDTH = 210;
const MAX_LEFT_WIDTH = 420;
const MIN_RIGHT_WIDTH = 360;
const MAX_RIGHT_WIDTH = 880;
const MIN_MAIN_WIDTH = 420;
const MIN_ASR_REVIEW_WIDTH = 340;
const MAX_ASR_REVIEW_WIDTH = 760;
const MIN_ASR_EDITOR_WIDTH = 520;
const MIN_PLAYER_HEIGHT_OVERLAY = 390;
const MIN_PLAYER_HEIGHT_PANEL = 500;
const MANUAL_COLLECTIONS_STORAGE_KEY = "course-navigator-manual-collections";
const MANUAL_COLLECTION_GROUPS_STORAGE_KEY = "course-navigator-manual-collection-groups";
const COLLAPSED_COLLECTIONS_STORAGE_KEY = "course-navigator-collapsed-collections";
const COLLAPSED_COLLECTION_GROUPS_STORAGE_KEY = "course-navigator-collapsed-collection-groups";
const COLLECTION_ORDER_STORAGE_KEY = "course-navigator-collection-order";
const COLLECTION_GROUP_ORDER_STORAGE_KEY = "course-navigator-collection-group-order";
const COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY = "course-navigator-collection-group-assignments";
const CREATE_COLLECTION_OPTION_VALUE = "__course_navigator_create_collection__";
const CREATE_COLLECTION_GROUP_OPTION_VALUE = "__course_navigator_create_collection_group__";
const TIME_MAP_AUTO_OPEN_STORAGE_KEY = "course-navigator-time-map-auto-open";
const SELECTED_COURSE_STORAGE_KEY = "course-navigator-last-selected-course";
const ASR_SAVE_ACCEPTED_CHANGES_STORAGE_KEY = "course-navigator-asr-save-accepted-changes";
const ASR_SORT_BY_CONFIDENCE_STORAGE_KEY = "course-navigator-asr-sort-by-confidence";
const DEFAULT_ASR_MIN_CONFIDENCE = 80;
const STUDY_DETAIL_LEVEL_STORAGE_KEY = "course-navigator-study-detail-level";
const TASK_PARAMETER_KEYS: TaskParameterKey[] = [
  "title_translation",
  "subtitle_translation",
  "asr_correction",
  "semantic_segmentation",
  "guide",
  "outline",
  "interpretation",
  "high_fidelity",
];

const EMPTY_SETTINGS_DRAFT: SettingsDraft = {
  profiles: [],
  active_profile_id: "",
  translation_model_id: "",
  learning_model_id: "",
  global_model_id: "",
  asr_model_id: "",
  study_detail_level: "faithful",
  task_parameters: emptyTaskParameterDrafts(),
};
const EMPTY_ONLINE_ASR_DRAFT: OnlineAsrDraft = {
  provider: "none",
  openai_api_key: "",
  openai_api_key_preview: null,
  groq_api_key: "",
  groq_api_key_preview: null,
  xai_api_key: "",
  xai_api_key_preview: null,
  custom_base_url: "",
  custom_model: "",
  custom_api_key: "",
  custom_api_key_preview: null,
};

function isPendingJob(status: StudyJobStatus | null): boolean {
  return Boolean(status && (status.status === "queued" || status.status === "running" || status.status === "cancelling"));
}

function isCancellableActiveJob(kind: ActiveJobKind | null, status: StudyJobStatus | null): boolean {
  if (!kind || !isPendingJob(status)) return false;
  if (kind === "study" || kind === "translation" || kind === "download") return true;
  return status?.status === "cancelling" || status?.phase === "asr" || status?.phase === "online_asr";
}

function activeJobCancelTitle(kind: ActiveJobKind | null, copy: (typeof COPY)[UiLanguage]): string {
  if (kind === "translation") return copy.cancelTranslationJob;
  if (kind === "download") return copy.cancelDownloadJob;
  if (kind === "extract") return copy.cancelExtractJob;
  return copy.cancelStudyJob;
}

export function App() {
  const [url, setUrl] = useState("");
  const [desktopMedia, setDesktopMedia] = useState(false);
  const [chosenMode, setMode] = useState<ExtractMode | null>(null);
  const mode = isNas && !desktopMedia && chosenMode === "browser"
    ? "normal" : chosenMode ?? (desktopMedia ? "browser" : "normal");
  const [browser, setBrowser] = useState(() => isNas ? launcherBrowser(navigator.userAgent) : "chrome");
  const [cookiesPath, setCookiesPath] = useState("");
  const [cookieTextModalOpen, setCookieTextModalOpen] = useState(false);
  const [cookieText, setCookieText] = useState("");
  const [cookieSaveBusy, setCookieSaveBusy] = useState(false);
  const [cookieSaveMessage, setCookieSaveMessage] = useState<string | null>(null);
  const [subtitleSource, setSubtitleSource] = useState<SubtitleSourceChoice>("subtitles");
  const [desktopFailure, setDesktopFailure] = useState<string | null>(null);
  const [uiLanguage, setUiLanguage] = useState<UiLanguage>("zh-CN");
  const [outputLanguage, setOutputLanguage] = useState<OutputLanguage>("zh-CN");
  const [videoCaptionDisplayMode, setVideoCaptionDisplayMode] = useState<CaptionDisplayMode>("bilingual");
  const [videoCaptionPlacement, setVideoCaptionPlacement] = useState<CaptionPlacement>("overlay");
  const [transcriptDisplayMode, setTranscriptDisplayMode] = useState<TextDisplayMode>("bilingual");
  const [fullscreenRequestId, setFullscreenRequestId] = useState(0);
  const [items, setItems] = useState<CourseSummary[]>([]);
  const [details] = useState(() => new CourseDetails(getItem));
  const [activeId, setActiveId] = useState<string | null>(null);
  const activeIdRef = useRef<string | null>(null);
  const [selected, setSelected] = useState<CourseItem | null>(null);
  const [view, setView] = useState<"workspace" | "asr">("workspace");
  const [deletingCourseIds, setDeletingCourseIds] = useState<ReadonlySet<string>>(new Set());
  // Read by deletions that finish later, after the selection may have moved.
  const deletingCourseIdsRef = useRef(new Set<string>());
  const itemsRef = useRef(items);
  const listRequestCountRef = useRef(0);
  const appliedListRef = useRef(0);
  // Writes and deletions supersede list snapshots requested before them.
  const changeMarks = useRef(new Map<string, number>());
  const viewRef = useRef(view);
  viewRef.current = view;
  const [forcedBilibiliEmbedIds, setForcedBilibiliEmbedIds] = useState<string[]>([]);
  const [activeTab, setActiveTab] = useState<AiTab>("guide");
  const [sourceMode, setSourceMode] = useState<SourceMode>("embed");
  const [seekTime, setSeekTime] = useState(0);
  // Counts seek requests, so asking for the same time again still moves the player.
  const [seekRequestId, setSeekRequestId] = useState(0);
  const [playheadTime, setPlayheadTime] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [libraryErrors, setLibraryErrors] = useState<Record<string, string>>({});
  const [agentJobs, setAgentJobs] = useState<StudyJobStatus[]>([]);
  const [jobStatus, setJobStatus] = useState<StudyJobStatus | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [asrSettingsOpen, setAsrSettingsOpen] = useState(false);
  const [modelSettings, setModelSettings] = useState<ModelSettings | null>(null);
  const [settingsDraft, setSettingsDraft] = useState<SettingsDraft>(EMPTY_SETTINGS_DRAFT);
  const [onlineAsrSettings, setOnlineAsrSettings] = useState<OnlineAsrSettings | null>(null);
  const [onlineAsrDraft, setOnlineAsrDraft] = useState<OnlineAsrDraft>(EMPTY_ONLINE_ASR_DRAFT);
  const [asrCacheSettings, setAsrCacheSettings] = useState<AsrCacheSettings | null>(null);
  const [asrCacheBusy, setAsrCacheBusy] = useState(false);
  const [settingsBusy, setSettingsBusy] = useState(false);
  const [settingsMessage, setSettingsMessage] = useState<string | null>(null);
  const [roleSettingsBusy, setRoleSettingsBusy] = useState(false);
  const [roleSettingsMessage, setRoleSettingsMessage] = useState<string | null>(null);
  const [layout, setLayout] = useState(DEFAULT_LAYOUT);
  const [timeMapOpen, setTimeMapOpen] = useState(false);
  const [editingTitleId, setEditingTitleId] = useState<string | null>(null);
  const [editingCourseDraft, setEditingCourseDraft] = useState<CourseEditDraft>({
    title: "",
    translated_title: "",
    collection_group_title: "",
    collection_title: "",
    course_index: "",
  });
  const [manualCollections, setManualCollections] = useState<string[]>(() => loadManualCollections());
  const [manualCollectionGroups, setManualCollectionGroups] = useState<string[]>(() =>
    loadStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY),
  );
  const [collapsedCollections, setCollapsedCollections] = useState<string[]>(() =>
    loadStoredStrings(COLLAPSED_COLLECTIONS_STORAGE_KEY),
  );
  const [collapsedCollectionGroups, setCollapsedCollectionGroups] = useState<string[]>(() =>
    loadStoredStrings(COLLAPSED_COLLECTION_GROUPS_STORAGE_KEY),
  );
  const [collectionOrder, setCollectionOrder] = useState<string[]>(() => loadStoredStrings(COLLECTION_ORDER_STORAGE_KEY));
  const [collectionGroupOrder, setCollectionGroupOrder] = useState<string[]>(() =>
    loadStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY),
  );
  const [collectionGroupAssignments, setCollectionGroupAssignments] = useState<Record<string, string>>(() =>
    loadStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY),
  );
  const [libraryStateReady, setLibraryStateReady] = useState(false);
  const [exportModalOpen, setExportModalOpen] = useState(false);
  const [videoImportModalOpen, setVideoImportModalOpen] = useState(false);
  const [bulkVideoSourceModalOpen, setBulkVideoSourceModalOpen] = useState(false);
  const [exportSelectedIds, setExportSelectedIds] = useState<string[]>([]);
  const [exportMessage, setExportMessage] = useState("");
  const [importBusy, setImportBusy] = useState(false);
  const [localVideoBusy, setLocalVideoBusy] = useState(false);
  const [videoSourceModalOpen, setVideoSourceModalOpen] = useState(false);
  const [videoSourceUrlDraft, setVideoSourceUrlDraft] = useState("");
  const [videoSourceBusy, setVideoSourceBusy] = useState(false);
  const [importMessage, setImportMessage] = useState<string | null>(null);
  const [timeMapAutoOpen, setTimeMapAutoOpen] = useState(() =>
    loadBooleanPreference(TIME_MAP_AUTO_OPEN_STORAGE_KEY, true),
  );
  const [studyMapDetailMode, setStudyMapDetailMode] = useState<StudyMapDetailMode>(() => loadStudyDetailModePreference());
  const [studySettingsOpen, setStudySettingsOpen] = useState(false);
  const [studyQueueTasks, setStudyQueueTasks] = useState<StudyQueueTask[]>([]);
  const [studyQueueDrawerOpen, setStudyQueueDrawerOpen] = useState(false);
  const [editingCollectionKey, setEditingCollectionKey] = useState<string | null>(null);
  const [editingCollectionDraft, setEditingCollectionDraft] = useState("");
  const [editingCollectionGroupDraft, setEditingCollectionGroupDraft] = useState("");
  const [savingCollectionKey, setSavingCollectionKey] = useState<string | null>(null);
  const [savingCollectionGroupKey, setSavingCollectionGroupKey] = useState<string | null>(null);
  const [libraryCreateMenuOpen, setLibraryCreateMenuOpen] = useState(false);
  const [savingTitleId, setSavingTitleId] = useState<string | null>(null);
  const [activeJobKind, setActiveJobKind] = useState<ActiveJobKind | null>(null);
  const appMountedRef = useRef(true);
  const studyQueueTasksRef = useRef<StudyQueueTask[]>([]);
  const studyQueueProcessingRef = useRef(false);
  const studyQueueTaskIdRef = useRef(0);
  const libraryStatePendingSaveRef = useRef<LibraryState | null>(null);
  const libraryStateSaveInFlightRef = useRef(false);
  const workspaceRef = useRef<HTMLElement | null>(null);
  const mainColumnRef = useRef<HTMLElement | null>(null);
  const dragCleanupRef = useRef<(() => void) | null>(null);
  const importFileInputRef = useRef<HTMLInputElement | null>(null);
  const localVideoInputRef = useRef<HTMLInputElement | null>(null);
  const subtitleUploadInputRef = useRef<HTMLInputElement | null>(null);
  const copy = useMemo(() => isNas ? {...COPY[uiLanguage],...NAS_COPY[uiLanguage]} : COPY[uiLanguage], [uiLanguage]);
  const mediaPicker = useNasMedia(uiLanguage);

  useEffect(
    () => {
      appMountedRef.current = true;
      return () => {
        appMountedRef.current = false;
        studyQueueTasksRef.current = [];
        studyQueueProcessingRef.current = false;
        libraryStatePendingSaveRef.current = null;
        libraryStateSaveInFlightRef.current = false;
      };
    },
    [],
  );

  function queueLibraryStateSave(state: LibraryState) {
    libraryStatePendingSaveRef.current = state;
    if (libraryStateSaveInFlightRef.current) return;
    void flushLibraryStateSave();
  }

  async function flushLibraryStateSave() {
    libraryStateSaveInFlightRef.current = true;
    while (libraryStatePendingSaveRef.current) {
      const state = libraryStatePendingSaveRef.current;
      libraryStatePendingSaveRef.current = null;
      try {
        await saveLibraryState(state);
      } catch (err: unknown) {
        if (appMountedRef.current) {
          setError(errorMessage(err, copy.unknownError));
        }
      }
    }
    libraryStateSaveInFlightRef.current = false;
  }

  function replaceRows(rows: CourseSummary[]) {
    itemsRef.current = rows;
    setItems(rows);
  }

  async function loadItems(): Promise<CourseSummary[] | null> {
    const request = ++listRequestCountRef.current;
    const loaded = await listSummaries();
    if (request < appliedListRef.current) return null;
    appliedListRef.current = request;
    const changed = (row: CourseSummary) => (changeMarks.current.get(row.id) ?? 0) >= request;
    const retained = itemsRef.current.filter(changed);
    const rows = loaded.filter((row) => !changed(row));
    const next = retained.length ? sortCourseItems([...rows, ...retained]) : rows;
    // Even a matching title and instance can hide edited subtitles.
    details.invalidate();
    replaceRows(next);
    return next;
  }

  useEffect(() => {
    let cancelled = false;
    loadItems()
      .then((loaded) => {
        if (!loaded || cancelled) return;
        selectCourse(initialSelectedCourse(loaded));
        return getLibraryErrors().then(setLibraryErrors);
      })
      .catch((err: unknown) => setError(errorMessage(err, copy.unknownError)));
    return () => { cancelled = true; };
  }, []);

  useEffect(() => {
    let cancelled = false;
    let retryTimer: number | undefined;
    let failures = 0;
    const load = () => {
      getLibraryState()
        .then((remoteState) => {
          if (cancelled) return;
          const localState = loadLocalLibraryState();
          const nextState = !isNas && isLibraryStateEmpty(remoteState) && !isLibraryStateEmpty(localState)
            ? localState
            : remoteState;
          applyLibraryStateToLocalStorage(nextState);
          setManualCollections(nextState.manual_collections);
          setManualCollectionGroups(nextState.manual_collection_groups);
          setCollectionOrder(nextState.collection_order);
          setCollectionGroupOrder(nextState.collection_group_order);
          setCollectionGroupAssignments(nextState.collection_group_assignments);
          setLibraryStateReady(true);
        })
        .catch((err: unknown) => {
          if (cancelled) return;
          setError(errorMessage(err, copy.unknownError));
          // Autosave stays off until the saved state is known, or this page's
          // defaults would replace the user's collections on the server.
          failures += 1;
          retryTimer = window.setTimeout(load, Math.min(30_000, 1_000 * 2 ** failures));
        });
    };
    load();
    return () => {
      cancelled = true;
      window.clearTimeout(retryTimer);
    };
  }, []);

  useEffect(() => {
    if (!libraryStateReady) return;
    const state = currentLibraryState(
      manualCollections,
      manualCollectionGroups,
      collectionOrder,
      collectionGroupOrder,
      collectionGroupAssignments,
    );
    queueLibraryStateSave(state);
  }, [
    libraryStateReady,
    manualCollections,
    manualCollectionGroups,
    collectionOrder,
    collectionGroupOrder,
    collectionGroupAssignments,
    copy.unknownError,
  ]);

  useEffect(() => {
    getModelSettings()
      .then((settings) => {
        setModelSettings(settings);
        setSettingsDraft(draftFromModelSettings(settings));
      })
      .catch(() => undefined);
    getOnlineAsrSettings()
      .then((settings) => {
        setOnlineAsrSettings(settings);
        setOnlineAsrDraft(draftFromOnlineAsrSettings(settings));
      })
      .catch(() => undefined);
    getAsrCacheSettings()
      .then(setAsrCacheSettings)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    setSourceMode(preferredSourceModeForItem(selected));
    setSeekTime(0);
    setPlayheadTime(0);
  }, [selected?.id, selected?.local_video_path]);

  useEffect(() => {
    const minPlayerHeight = playerHeightMinimum(videoCaptionPlacement);
    setLayout((current) => {
      if (current.playerHeight >= minPlayerHeight) return current;
      return {
        ...current,
        playerHeight: minPlayerHeight,
      };
    });
  }, [videoCaptionPlacement]);

  useEffect(() => () => dragCleanupRef.current?.(), []);

  useEffect(() => {
    saveStudyDetailModePreference(studyMapDetailMode);
  }, [studyMapDetailMode]);

  const hasVisibleStudyQueueTasks = studyQueueTasks.some((task) => task.status === "queued" || task.status === "failed");

  useEffect(() => {
    if (!hasVisibleStudyQueueTasks) {
      setStudyQueueDrawerOpen(false);
    }
  }, [hasVisibleStudyQueueTasks]);

  const selectedStudy = selected?.study ?? null;
  const translatedTranscript = selectedStudy?.translated_transcript ?? [];
  const selectedHasStudy = hasStudyMaterial(selectedStudy);
  const { feedback, copyMaterial } = useMaterialCopy(`${view}:${activeTab}:${selected?.id}`);
  function copyActiveTab(plain: boolean, waitForDoubleClick = false) {
    const text = selected?.transcript.length && selectedHasStudy && selectedStudy
      ? studyMarkdown(activeTab, selectedStudy, copy)
      : "";
    void copyMaterial(text, plain ? "plain" : "markdown", waitForDoubleClick);
  }
  const selectedIsBilibili = selected ? isBilibiliItem(selected) : false;
  const selectedIsLocalVideo = selected ? isWorkspaceLocalVideoItem(selected) : false;
  const selectedIsExternalVideo = selected ? isAvailableExternalVideoItem(selected) : false;
  const selectedIsFileVideo = selectedIsLocalVideo || selectedIsExternalVideo;
  const selectedHasPlayableVideoSource = selected ? hasPlayableVideoSource(selected) : false;
  const selectedHasMissingVideoSource = selected ? isMissingVideoSourceItem(selected) : false;
  const selectedHasWorkspaceVideoSource = selected ? hasWorkspaceManagedVideoSource(selected) : false;
  const selectedCanShowVideoSourceAction = Boolean(selected && !isPreviewItem(selected));
  const videoSourceActionLabel = selectedHasPlayableVideoSource ? copy.changeVideoSource : copy.bindVideoSource;
  const forcedBilibiliEmbed = selected ? forcedBilibiliEmbedIds.includes(selected.id) : false;
  const showVideoCaptionDock = Boolean(selected);
  const videoCaptionControlsAvailable = !(selectedIsBilibili && sourceMode === "embed");
  const studyQueueWaitingTasks = studyQueueTasks.filter((task) => task.status === "queued");
  const studyQueueFailedTasks = studyQueueTasks.filter((task) => task.status === "failed");
  const visibleStudyQueueTasks = studyQueueTasks.filter((task) => task.status === "queued" || task.status === "failed");
  const studyQueueTaskCount = studyQueueWaitingTasks.length;
  const studyQueueAriaLabel = studyQueueTaskCount ? `${copy.studyQueueStatus} ${studyQueueTaskCount}` : copy.studyQueueStatus;
  const agentJob = agentJobs.find(job => job.item_id === selected?.id);
  const studyActionBusy = Boolean(agentJob || (busy && activeJobKind !== "study"));
  const canCancelActiveJob = isCancellableActiveJob(activeJobKind, jobStatus);
  const activeJobCancelling = jobStatus?.status === "cancelling";
  const activeJobCancelLabel = activeJobCancelTitle(activeJobKind, copy);
  const rightRailClassName = [
    "right-rail",
    selectedHasStudy ? "" : "no-study-actions",
    studySettingsOpen ? "study-settings-open" : "",
  ]
    .filter(Boolean)
    .join(" ");
  const timeMapVisible = selectedHasStudy && timeMapOpen;
  const leftRailClassName = timeMapVisible
    ? "left-rail"
    : selectedHasStudy
      ? "left-rail time-map-mini"
      : "left-rail time-map-collapsed";
  const collectionOptions = useMemo(
    () => collectionNames(items, manualCollections, copy.courseCollectionFallback),
    [items, manualCollections, copy.courseCollectionFallback],
  );
  const collectionGroupOptions = useMemo(
    () => collectionGroupNames(items, manualCollectionGroups),
    [items, manualCollectionGroups],
  );
  const groupedItems = useMemo(
    () => groupCourseItems(items, copy.courseCollectionFallback, manualCollections, collectionOrder, collectionGroupAssignments),
    [items, copy.courseCollectionFallback, manualCollections, collectionOrder, collectionGroupAssignments],
  );
  const libraryEntries = useMemo(
    () => groupLibraryCollections(groupedItems, manualCollectionGroups, collectionGroupOrder),
    [groupedItems, manualCollectionGroups, collectionGroupOrder],
  );
  const topLevelCollectionKeys = useMemo(
    () => libraryEntries
      .filter((entry): entry is Extract<LibraryCollectionEntry, { type: "collection" }> => entry.type === "collection")
      .map((entry) => entry.group.key),
    [libraryEntries],
  );
  const libraryCategoryEntries = useMemo(
    () => libraryEntries.filter((entry): entry is Extract<LibraryCollectionEntry, { type: "group" }> => entry.type === "group"),
    [libraryEntries],
  );
  const courseMoves = useMemo(() => courseMoveAvailability(items), [items]);
  const collapsedCollectionKeys = useMemo(() => new Set(collapsedCollections), [collapsedCollections]);
  const collapsedCollectionGroupKeys = useMemo(() => new Set(collapsedCollectionGroups), [collapsedCollectionGroups]);

  useEffect(() => {
    setTimeMapOpen(selectedHasStudy && timeMapAutoOpen);
  }, [selected?.id, selectedHasStudy, timeMapAutoOpen]);

  function selectCourse(item: CourseSummary | CourseItem | null) {
    if (viewRef.current === "asr" && activeIdRef.current && item?.id !== activeIdRef.current) return;
    activeIdRef.current = item?.id ?? null;
    setActiveId(activeIdRef.current);
    if (!item) {
      setSelected(null);
      return;
    }
    if (viewRef.current !== "asr") {
      if (item.source_url) setUrl(item.source_url);
      if (!isPreviewItem(item)) saveSelectedCourseId(item.id);
    }
    if ("transcript" in item) {
      details.put(item);
      setSelected(item);
      return;
    }
    const cached = details.get(item);
    if (cached) {
      setSelected(cached);
      return;
    }
    setSelected((current) => current?.id === item.id && current.instance_id === item.instance_id ? current : null);
    void fetchCourse(item).catch((err) => {
      if (activeIdRef.current === item.id) setError(errorMessage(err, copy.unknownError));
    });
  }

  async function fetchCourse(row: CourseSummary) {
    const item = await details.load(row);
    if (!item || !appMountedRef.current) return;
    if (activeIdRef.current === row.id) setSelected(item);
    const updated = summarize(item);
    if (Object.keys(updated).some((key) => updated[key as keyof CourseSummary] !== row[key as keyof CourseSummary])) {
      replaceRows(sortCourseItems(itemsRef.current.map((entry) => entry.id === row.id ? updated : entry)));
    }
  }

  async function refreshItems(nextSelectedId?: string) {
    const loaded = await loadItems();
    if (!loaded) return;
    const id = viewRef.current === "asr" ? activeIdRef.current : nextSelectedId ?? activeIdRef.current;
    selectCourse(loaded.find((item) => item.id === id) ?? initialSelectedCourse(loaded));
  }

  async function refreshItemInList(itemId: string) {
    const row = itemsRef.current.find((item) => item.id === itemId);
    if (!row) return;
    details.invalidate(itemId);
    await fetchCourse(row);
  }

  // Agent jobs can start outside this tab. Read only scheduler state, and
  // invalidate the affected details once after a successful save. Never
  // switch courses, move the player or interrupt a subtitle edit.
  useEffect(() => {
    let stopped = false;
    let checking = false;
    let timer: number | undefined;
    const observed = new Map<string, string>();
    const check = async () => {
      if (stopped || document.hidden || checking) return;
      checking = true;
      window.clearTimeout(timer);
      let delay = 15000;
      try {
        const { active, saved } = await getAgentJobs();
        if (stopped) return;
        setAgentJobs(prev => prev.length || active.length ? active : prev);
        if (active.length) delay = 2500;
        for (const [itemId, jobId] of Object.entries(saved)) {
          if (observed.get(itemId) === jobId) continue;
          if (activeIdRef.current === itemId) {
            if (viewRef.current === "asr") continue;
            await refreshItemInList(itemId);
            if (stopped) return;
          } else {
            details.invalidate(itemId);
          }
          observed.set(itemId, jobId);
        }
      } catch {
        // The agent endpoint is optional on older servers.
        delay = 60000;
      } finally {
        checking = false;
        if (!stopped && !document.hidden) timer = window.setTimeout(check, delay);
      }
    };
    void check();
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, [details]);

  function updateCourseItem(...args: Parameters<typeof patchCourse>) {
    if (isNas) args[2]=itemsRef.current.find(item=>item.id===args[0])?.nas_revision;
    return writeCourse(patchCourse(...args));
  }

  async function writeCourse<T>(operation: Promise<T>): Promise<T> {
    try {
      return await operation;
    } catch (err) {
      if ((err as { status?: number })?.status === 409) {
        details.invalidate();
        await refreshItems();
      }
      throw err;
    }
  }

  function updateStudyQueueTasks(updater: (current: StudyQueueTask[]) => StudyQueueTask[]) {
    const next = updater(studyQueueTasksRef.current);
    studyQueueTasksRef.current = next;
    if (appMountedRef.current) {
      setStudyQueueTasks(next);
    }
  }

  function enqueueStudyTask(section: StudySection) {
    if (studyActionBusy) return;
    if (!selected?.transcript.length) {
      setError(copy.noTranscriptForStudy);
      return;
    }
    const task: StudyQueueTask = {
      id: `study-${Date.now()}-${++studyQueueTaskIdRef.current}`,
      itemId: selected.id,
      itemTitle: selected.title,
      section,
      isInitialGeneration: section === "all" && !hasStudyMaterial(selected.study ?? null),
      outputLanguage,
      detailLevel: studyMapDetailMode,
      status: "queued",
      message: copy.studyQueueQueued,
      error: null,
      jobId: null,
    };
    setError(null);
    updateStudyQueueTasks((current) => [...current, task]);
    void processStudyQueue();
  }

  function retryStudyTask(taskId: string) {
    updateStudyQueueTasks((current) =>
      current.map((task) =>
        task.id === taskId
          ? { ...task, status: "queued", message: copy.studyQueueQueued, error: null, jobId: null }
          : task,
      ),
    );
    void processStudyQueue();
  }

  function dismissStudyTask(taskId: string) {
    updateStudyQueueTasks((current) => current.filter((task) => task.id !== taskId));
  }

  function cancelQueuedStudyTask(taskId: string) {
    updateStudyQueueTasks((current) => current.filter((task) => task.id !== taskId || task.status !== "queued"));
  }

  async function cancelActiveJob() {
    if (!canCancelActiveJob || !jobStatus || activeJobCancelling) return;
    try {
      const nextStatus = await cancelJob(jobStatus.job_id);
      if (!appMountedRef.current) return;
      setJobStatus(nextStatus);
      setBusy(nextStatus.message || copy.cancellingCurrentJob);
      if (activeJobKind === "study") {
        updateStudyQueueTasks((current) =>
          current.map((task) =>
            task.jobId === nextStatus.job_id ? { ...task, message: nextStatus.message, jobId: nextStatus.job_id } : task,
          ),
        );
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  async function processStudyQueue() {
    if (studyQueueProcessingRef.current) return;
    studyQueueProcessingRef.current = true;
    try {
      while (true) {
        if (!appMountedRef.current) break;
        const task = studyQueueTasksRef.current.find((entry) => entry.status === "queued");
        if (!task) break;
        updateStudyQueueTasks((current) =>
          current.map((entry) =>
            entry.id === task.id ? { ...entry, status: "running", message: copy.studyQueueRunning, error: null } : entry,
          ),
        );
        try {
          await runStudyJob(task);
          updateStudyQueueTasks((current) => current.filter((entry) => entry.id !== task.id));
        } catch (err) {
          updateStudyQueueTasks((current) =>
            current.map((entry) =>
              entry.id === task.id
                ? { ...entry, status: "failed", message: copy.studyQueueFailed, error: errorMessage(err, copy.unknownError) }
                : entry,
            ),
          );
        }
      }
    } finally {
      studyQueueProcessingRef.current = false;
      if (!appMountedRef.current) return;
      const hasActiveStudyTask = studyQueueTasksRef.current.some((task) => task.status === "queued" || task.status === "running");
      if (!hasActiveStudyTask) {
        setBusy(null);
        setJobStatus(null);
        setActiveJobKind(null);
      }
      if (studyQueueTasksRef.current.some((task) => task.status === "queued")) {
        void processStudyQueue();
      }
    }
  }

  function applyCourseUpdates(updated: CourseItem[], insert = false) {
    const rows = new Map(itemsRef.current.map((row) => [row.id, row]));
    for (const item of updated) {
      const row = rows.get(item.id);
      if (!insert && (!row || row.instance_id !== item.instance_id)) continue;
      changeMarks.current.set(item.id, listRequestCountRef.current);
      details.put(item);
      rows.set(item.id, summarize(item));
      if (activeIdRef.current === item.id) setSelected(item);
    }
    replaceRows(sortCourseItems([...rows.values()]));
  }

  function applyVideoSourceUpdate(item: CourseItem) {
    applyCourseUpdates([item]);
    if (selected?.id === item.id) {
      setUrl(item.source_url);
      setSourceMode(preferredSourceModeForItem(item));
    }
  }

  async function importWorkspaceVideoForItem(item: CourseItem | CourseSummary): Promise<CourseItem> {
    const file = isNas ? await chooseUpload() : null;
    if(isNas && !file) return getItem(item.id);
    const next = await writeCourse(file ? importLocalVideo(file,item.id,item.nas_revision) : importWorkspaceVideoFromPicker(item.id));
    applyVideoSourceUpdate(next);
    return next;
  }

  async function bindFileVideoSourceForItem(item: CourseItem | CourseSummary): Promise<CourseItem> {
    const [path] = isNas ? await mediaPicker.pick(false) : [];
    if(isNas && !path) return getItem(item.id);
    const next = await writeCourse(path ? bindVideoSource(item.id,{source_type:"external",path},item.nas_revision) : bindVideoSourceFromPicker(item.id));
    applyVideoSourceUpdate(next);
    return next;
  }

  async function saveVideoSourceForItem(item: CourseItem | CourseSummary, value: string): Promise<CourseItem> {
    const input = videoSourceBindingInputFromValue(value);
    const next = await writeCourse(isNas ? bindVideoSource(item.id,input,item.nas_revision) : bindVideoSource(item.id, input));
    applyVideoSourceUpdate(next);
    return next;
  }

  async function deleteWorkspaceVideoForItem(item: CourseItem | CourseSummary): Promise<CourseItem> {
    const next = await writeCourse(isNas ? deleteLocalVideo(item.id,item.nas_revision) : deleteLocalVideo(item.id));
    applyVideoSourceUpdate(next);
    return next;
  }

  async function handleOpenUrl() {
    const normalizedUrl = url.trim();
    if (!normalizedUrl) return;
    if (subtitleSource === "local_upload") {
      openLocalSubtitlePicker();
      return;
    }
    if (shouldBlockOnlineAsrSource()) return;
    const existing = findExistingItemForUrl(items, normalizedUrl);
    const selectedMatchesUrl = selected ? canonicalSourceKey(selected.source_url) === canonicalSourceKey(normalizedUrl) : false;
    const nextSourceMode = preferredSourceModeForSource(normalizedUrl, existing);
    setError(null);
    setJobStatus(null);
    setSourceMode(nextSourceMode);
    setSeekTime(0);
    setPlayheadTime(0);
    if (!existing && !selectedMatchesUrl) {
      selectCourse(null);
    }
    if (existing?.has_transcript) {
      selectCourse(existing);
      return;
    }
    try {
      let previewItem = existing;
      if (existing) {
        selectCourse(existing);
      }
      if (!previewItem?.has_metadata) {
        previewItem = summarize(await previewUrlToItem(normalizedUrl));
      }
      if (previewItem.has_transcript) {
        return;
      }
      if (usesBackgroundSubtitleExtraction(subtitleSource)) {
        await runExtractJob(normalizedUrl, nextSourceMode);
      } else {
        await extractUrlToItem(normalizedUrl);
      }
    } catch (err) {
      setError(extractionErrorMessage(err, mode, uiLanguage, copy.unknownError));
    } finally {
      setBusy(null);
      setJobStatus(null);
      setActiveJobKind(null);
    }
  }

  async function handleGetSubtitles() {
    if (subtitleSource === "local_upload") {
      openLocalSubtitlePicker();
      return;
    }
    if (shouldBlockOnlineAsrSource()) return;
    const normalizedUrl = url.trim() || selected?.source_url.trim() || "";
    if (!normalizedUrl) return;
    const existing = findExistingItemForUrl(items, normalizedUrl);
    const selectedMatchesUrl = selected ? canonicalSourceKey(selected.source_url) === canonicalSourceKey(normalizedUrl) : false;
    const targetItem = selectedMatchesUrl && selected ? selected : existing;
    const nextSourceMode = preferredSourceModeForSource(normalizedUrl, targetItem);
    if ((existing?.has_transcript || (selectedMatchesUrl && selected?.transcript.length)) && !window.confirm(copy.getSubtitlesConfirm)) {
      return;
    }
    setError(null);
    setJobStatus(null);
    setSourceMode(nextSourceMode);
    setSeekTime(0);
    setPlayheadTime(0);
    if (!targetItem) {
      selectCourse(null);
    }
    try {
      if (usesBackgroundSubtitleExtraction(subtitleSource)) {
        await runExtractJob(normalizedUrl, nextSourceMode);
      } else {
        await extractUrlToItem(normalizedUrl);
      }
    } catch (err) {
      setError(extractionErrorMessage(err, mode, uiLanguage, copy.unknownError));
    } finally {
      setBusy(null);
      setJobStatus(null);
      setActiveJobKind(null);
    }
  }

  function handleSubtitleSourceChange(nextSource: SubtitleSourceChoice) {
    if (isNas && nextSource === "online_asr") {
      setSubtitleSource(nextSource);
      if (onlineAsrSettings?.provider === "none") setSettingsOpen(true);
      return;
    }
    if (nextSource === "online_asr" && onlineAsrSettings?.provider === "none") {
      window.alert(copy.onlineAsrNotConfigured);
      return;
    }
    setSubtitleSource(nextSource);
    if (nextSource === "local_upload") {
      window.setTimeout(() => openLocalSubtitlePicker(), 0);
    }
  }

  function shouldBlockOnlineAsrSource() {
    if (subtitleSource !== "online_asr" || onlineAsrSettings?.provider !== "none") {
      return false;
    }
    window.alert(copy.onlineAsrNotConfigured);
    return true;
  }

  function openLocalSubtitlePicker() {
    subtitleUploadInputRef.current?.click();
  }

  async function handleSaveCookieText() {
    const nextCookieText = cookieText.trim();
    if (!nextCookieText) return;
    setCookieSaveBusy(true);
    setCookieSaveMessage(null);
    try {
      const result = await saveCookieText(nextCookieText);
      setCookiesPath(result.path);
      setCookieText("");
      setCookieSaveMessage(copy.cookieSaved);
      setCookieTextModalOpen(false);
    } catch (err) {
      setCookieSaveMessage(errorMessage(err, copy.unknownError));
    } finally {
      setCookieSaveBusy(false);
    }
  }

  async function handleLocalSubtitleFile(event: ReactChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0] ?? null;
    event.currentTarget.value = "";
    if (!file) return;
    setError(null);
    setJobStatus(null);
    setBusy(copy.importingLocalSubtitle);
    try {
      const normalizedUrl = url.trim();
      const selectedMatchesUrl =
        selected && normalizedUrl ? canonicalSourceKey(selected.source_url) === canonicalSourceKey(normalizedUrl) : true;
      let target = selectedMatchesUrl && selected && !isPreviewItem(selected) ? selected : null;
      if (!target && normalizedUrl) {
        target = await previewUrlToItem(normalizedUrl);
      }
      if (!target) {
        throw new Error(copy.localSubtitleNoTarget);
      }
      const text = await file.text();
      const transcript = parseUploadedSubtitleText(text, file.name, target.duration);
      if (!transcript.length) {
        throw new Error(copy.localSubtitleEmpty);
      }
      if (target.transcript.length && !window.confirm(copy.localSubtitleReplaceConfirm)) return;
      // An uploaded file replaces the track; its language is not known.
      await persistTranscript(target.id, transcript, null);
      setSubtitleSource("local_upload");
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  async function handleLocalVideoFile(event: ReactChangeEvent<HTMLInputElement>) {
    const files = Array.from(event.currentTarget.files ?? []);
    event.currentTarget.value = "";
    if (!files.length) return;
    setError(null);
    setJobStatus(null);
    setLocalVideoBusy(true);
    setBusy(copy.importingLocalVideo);
    try {
      for (const [index,file] of files.entries()) {
        if (isNas) setBusy((uiLanguage==="en"?"Uploading to NAS":"正在上传到 NAS")+" "+(index+1)+"/"+files.length+" · "+file.name);
        const item = await importLocalVideo(file);
        applyCourseUpdates([item], true);
        if (!index) { selectCourse(item); setSourceMode("local"); }
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setLocalVideoBusy(false);
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  async function handleVideoImportMode(importMode: LocalVideoImportMode) {
    setError(null);
    setJobStatus(null);
    setLocalVideoBusy(true);
    setVideoImportModalOpen(false);
    setBusy(importMode === "external" ? copy.linkingLocalVideo : copy.importingLocalVideo);
    try {
      if(isNas && importMode==="workspace"){
        localVideoInputRef.current?.click();
        return;
      }
      const paths = isNas ? await mediaPicker.pick(true) : [];
      if (isNas && !paths.length) return;
      const imported = isNas ? await linkNasVideos(paths) : await importLocalVideosFromPicker(importMode);
      if (!imported.length) return;
      applyCourseUpdates(imported, true);
      selectCourse(imported[0]);
      setSourceMode("local");
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setLocalVideoBusy(false);
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  async function handleImportWorkspaceVideoSource() {
    if (!selected || isPreviewItem(selected) || !isMissingVideoSourceItem(selected)) return;
    setError(null);
    setJobStatus(null);
    setVideoSourceBusy(true);
    setBusy(copy.importingWorkspaceVideo);
    try {
      await importWorkspaceVideoForItem(selected);
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setVideoSourceBusy(false);
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  function openVideoSourceModal() {
    if (!selected || isPreviewItem(selected) || selectedHasWorkspaceVideoSource) return;
    setVideoSourceUrlDraft(isRemoteVideoSource(selected.source_url) ? selected.source_url : "");
    setVideoSourceModalOpen(true);
  }

  async function handleBindRemoteVideoSource(event: ReactFormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selected || isPreviewItem(selected) || selectedHasWorkspaceVideoSource) return;
    const nextUrl = videoSourceUrlDraft.trim();
    if (!nextUrl) return;
    setError(null);
    setJobStatus(null);
    setVideoSourceBusy(true);
    setBusy(copy.bindingVideoSource);
    try {
      await saveVideoSourceForItem(selected, nextUrl);
      setVideoSourceModalOpen(false);
      setVideoSourceUrlDraft("");
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setVideoSourceBusy(false);
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  async function handleBindFileVideoSource() {
    if (!selected || isPreviewItem(selected) || selectedHasWorkspaceVideoSource) return;
    setError(null);
    setJobStatus(null);
    setVideoSourceBusy(true);
    setBusy(copy.bindingVideoSource);
    try {
      await bindFileVideoSourceForItem(selected);
      setVideoSourceModalOpen(false);
      setVideoSourceUrlDraft("");
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setVideoSourceBusy(false);
      setBusy(null);
      setActiveJobKind(null);
    }
  }

  function openExportModal() {
    setExportSelectedIds(selected && !isPreviewItem(selected) ? [selected.id] : []);
    setExportMessage("");
    setExportModalOpen(true);
  }

  function toggleExportCourse(itemId: string) {
    setExportSelectedIds((current) =>
      current.includes(itemId) ? current.filter((id) => id !== itemId) : [...current, itemId],
    );
  }

  function toggleExportGroup(group: LibraryCollectionGroup) {
    const groupIds = group.items.map((item) => item.id);
    if (!groupIds.length) return;
    setExportSelectedIds((current) => {
      const selectedSet = new Set(current);
      const allSelected = groupIds.every((id) => selectedSet.has(id));
      if (allSelected) {
        return current.filter((id) => !groupIds.includes(id));
      }
      return mergeStringKeys([...current, ...groupIds]);
    });
  }

  async function handleExportCourses() {
    const selectedSet = new Set(exportSelectedIds);
    if (!selectedSet.size) {
      setError(copy.noExportSelection);
      return;
    }
    const selectedItems = items.filter((item) => selectedSet.has(item.id));
    if (selectedItems.some((item) => !item.has_transcript)) {
      setError(copy.noTranscript);
      return;
    }
    const fullCollectionKeys = new Set(
      groupedItems
        .filter((group) => group.items.length > 0 && group.items.every((item) => selectedSet.has(item.id)))
        .map((group) => group.key),
    );
    const unfiledKey = collectionStorageKey("");
    const packageItems: CourseSharePackage["items"] = [];
    for (const row of sortCourseItems(selectedItems)) {
      // Bound concurrency and never silently export a replaced instance.
      let item: CourseItem | null;
      try {
        item = await details.load(row);
      } catch (err) {
        setError(errorMessage(err, copy.unknownError));
        return;
      }
      if (!item || item.instance_id !== row.instance_id || !item.transcript.length) {
        setError(copy.noTranscript);
        return;
      }
      const itemCollectionKey = collectionStorageKey(item.collection_title);
      const keepCollection = itemCollectionKey !== unfiledKey && fullCollectionKeys.has(itemCollectionKey);
      packageItems.push({
        id: item.id,
        source_url: item.source_url,
        title: item.title,
        custom_title: item.custom_title ?? false,
        collection_group_title: keepCollection ? item.collection_group_title ?? null : null,
        collection_title: keepCollection ? item.collection_title ?? "" : null,
        course_index: keepCollection ? item.course_index ?? null : null,
        sort_order: keepCollection ? item.sort_order ?? null : null,
        duration: item.duration,
        created_at: item.created_at,
        transcript: item.transcript,
        transcript_source: "imported" as const,
        transcript_language: item.transcript_language ?? null,
        metadata: sharedCourseMetadata(item),
        study: item.study ?? null,
      });
    }
    const packagePayload: CourseSharePackage = {
      format: "course-navigator-share",
      version: 1,
      exported_at: new Date().toISOString(),
      message: exportMessage.trim() || null,
      items: packageItems,
    };
    downloadJsonFile(packagePayload, coursePackageFileName(packageItems));
    setExportModalOpen(false);
    setExportMessage("");
    setExportSelectedIds([]);
  }

  async function handleImportPackageFile(event: ReactChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    setImportBusy(true);
    setError(null);
    try {
      const raw = await file.text();
      const payload = JSON.parse(raw) as CourseSharePackage;
      const response = await writeCourse(importCoursePackage(payload));
      await refreshItems(response.items[0]?.id);
      if (response.message?.trim()) {
        setImportMessage(response.message.trim());
      }
    } catch (err) {
      setError(`${copy.importPackageFailed}: ${errorMessage(err, copy.unknownError)}`);
    } finally {
      setImportBusy(false);
    }
  }

  async function handleTranslate() {
    if (!selected?.transcript.length) return;
    setError(null);
    try {
      await runTranslationJob(selected.id);
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setBusy(null);
      setJobStatus(null);
      setActiveJobKind(null);
    }
  }

  function handleGenerateStudy() {
    enqueueStudyTask(hasStudyMaterial(selected?.study ?? null) ? activeTab : "all");
  }

  function handleRegenerateFullStudy() {
    enqueueStudyTask("all");
  }

  async function runStudyJob(task: StudyQueueTask) {
    const label = studyTaskActionLabel(task, copy);
    setActiveJobKind("study");
    setBusy(`${task.itemTitle} · ${label}`);
    const firstStatus = await startStudyJob(task.itemId, task.outputLanguage, task.section, task.detailLevel);
    if (!appMountedRef.current) return;
    updateStudyQueueTasks((current) =>
      current.map((entry) => (entry.id === task.id ? { ...entry, jobId: firstStatus.job_id, message: firstStatus.message } : entry)),
    );
    setJobStatus(firstStatus);
    let current = firstStatus;
    while (current.status === "queued" || current.status === "running" || current.status === "cancelling") {
      await delay(1000);
      if (!appMountedRef.current) return;
      current = await getStudyJob(firstStatus.job_id);
      if (!appMountedRef.current) return;
      updateStudyQueueTasks((currentTasks) =>
        currentTasks.map((entry) => (entry.id === task.id ? { ...entry, message: current.message, jobId: current.job_id } : entry)),
      );
      setJobStatus(current);
      setBusy(`${task.itemTitle} · ${label}: ${current.message} ${current.progress}%`);
      if (current.status === "running") {
        await refreshItemInList(task.itemId);
      }
    }
    await refreshItemInList(task.itemId);
    if (current.status === "failed") {
      throw new Error(current.error ?? current.message);
    }
    if (current.status === "cancelled") {
      return;
    }
  }

  async function runTranslationJob(itemId: string) {
    setActiveJobKind("translation");
    setBusy(copy.translateSubtitles);
    const firstStatus = await startTranslationJob(itemId, outputLanguage);
    setJobStatus(firstStatus);
    setBusy(`${firstStatus.message} ${firstStatus.progress}%`);
    let current = firstStatus;
    while (current.status === "queued" || current.status === "running" || current.status === "cancelling") {
      await delay(1000);
      if (!appMountedRef.current) return;
      current = await getStudyJob(firstStatus.job_id);
      if (!appMountedRef.current) return;
      setJobStatus(current);
      setBusy(`${current.message} ${current.progress}%`);
      if (current.status === "running" && current.phase === "translation") {
        await refreshItemInList(itemId);
      }
    }
    await refreshItemInList(itemId);
    if (current.status === "failed") {
      throw new Error(current.error ?? current.message);
    }
    if (current.status === "cancelled") {
      return;
    }
  }

  async function runDownloadJob(itemId: string) {
    const item = items.find((entry) => entry.id === itemId);
    if (!item) return;
    if (!canCacheVideoSource(item)) return;
    setActiveJobKind("download");
    setBusy(`${copy.caching} 0%`);
    const firstStatus = await startDownloadJob(itemId, {
      url: item.source_url,
      mode,
      browser,
      cookies_path: mode === "cookies" ? cookiesPath : undefined,
    });
    setJobStatus(firstStatus);
    setBusy(`${firstStatus.message} ${firstStatus.progress}%`);
    let current = firstStatus;
    while (current.status === "queued" || current.status === "running" || current.status === "cancelling") {
      await delay(1000);
      if (!appMountedRef.current) return;
      current = await getStudyJob(firstStatus.job_id);
      if (!appMountedRef.current) return;
      setJobStatus(current);
      setBusy(`${current.message} ${current.progress}%`);
    }
    if (current.status === "failed") {
      throw new Error(current.error ?? current.message);
    }
    if (current.status === "cancelled") {
      return;
    }
    await refreshItems(itemId);
    setSourceMode("local");
  }

  async function runExtractJob(sourceUrl: string, nextSourceMode?: SourceMode) {
    function progressText(status: StudyJobStatus) {
      // The ASR message reports the download or transcription percentage.
      // The progress bar still represents the whole extraction job.
      return (status.phase === "asr" || status.phase === "desktop_asr") && status.message.endsWith("%")
        ? status.message
        : `${status.message} ${status.progress}%`;
    }
    setActiveJobKind("extract");
    setBusy(`${copy.extracting} 0%`);
    const firstStatus = await startExtractJob({
      url: sourceUrl,
      mode,
      browser,
      cookies_path: mode === "cookies" ? cookiesPath : undefined,
      subtitle_source: requestTranscriptSource(subtitleSource),
    });
    setJobStatus(firstStatus);
    setBusy(progressText(firstStatus));
    let current = firstStatus;
    while (current.status === "queued" || current.status === "running" || current.status === "cancelling") {
      await delay(1000);
      if (!appMountedRef.current) return;
      current = await getStudyJob(firstStatus.job_id);
      if (!appMountedRef.current) return;
      setJobStatus(current);
      setBusy(progressText(current));
    }
    if (current.status === "failed") {
      setDesktopFailure(current.phase === "desktop_asr" ? current.error ?? current.message : null);
      throw new Error(current.error ?? current.message);
    }
    if (current.status === "cancelled") {
      return;
    }
    await refreshItems(current.item_id || undefined);
    if (nextSourceMode) {
      setSourceMode(nextSourceMode);
    }
  }

  async function handleDownload() {
    if (!selected || isPreviewItem(selected) || !canCacheVideoSource(selected)) return;
    setError(null);
    try {
      await runDownloadJob(selected.id);
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setBusy(null);
      setJobStatus(null);
      setActiveJobKind(null);
    }
  }

  async function handleRemoveLocalCache() {
    if (!selected?.local_video_path || isLocalVideoItem(selected) || isExternalVideoItem(selected)) return;
    if (!window.confirm(copy.removeLocalCacheConfirm)) return;
    setError(null);
    try {
      const next = await writeCourse(isNas ? deleteLocalVideo(selected.id,selected.nas_revision) : deleteLocalVideo(selected.id));
      await refreshItems(next.id);
      setSourceMode("embed");
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  async function handleDeleteCourse(item: CourseSummary) {
    // Several deletions can overlap; each course stays locked until its own one
    // ends, and a course already being deleted is not sent again.
    if (deletingCourseIdsRef.current.has(item.id)) return;
    if (!window.confirm(copy.deleteCourseConfirm)) return;
    setError(null);
    deletingCourseIdsRef.current.add(item.id);
    setDeletingCourseIds(new Set(deletingCourseIdsRef.current));
    try {
      await writeCourse(isNas ? deleteCourse(item.id,item.nas_revision) : deleteCourse(item.id));
      // Gone on the server: drop it here at once, so a failed or late list
      // refresh cannot leave it open for editing.
      changeMarks.current.set(item.id, listRequestCountRef.current);
      details.invalidate(item.id);
      replaceRows(itemsRef.current.filter((row) => row.id !== item.id));
      if (activeIdRef.current === item.id) selectCourse(initialSelectedCourse(itemsRef.current));
      await refreshItems();
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      deletingCourseIdsRef.current.delete(item.id);
      setDeletingCourseIds(new Set(deletingCourseIdsRef.current));
    }
  }

  async function handleCopyCourseUrl(item: CourseSummary) {
    try {
      await navigator.clipboard?.writeText(item.source_url);
    } catch {
      setError(item.source_url);
    }
  }

  function startEditingTitle(item: CourseSummary) {
    setEditingTitleId(item.id);
    setEditingCourseDraft({
      title: item.title,
      translated_title: item.translated_title ?? "",
      collection_group_title: item.collection_group_title ?? "",
      collection_title: item.collection_title ?? "",
      course_index: formatCourseIndexInput(item.course_index),
    });
  }

  function cancelEditingTitle() {
    setEditingTitleId(null);
    setEditingCourseDraft({ title: "", translated_title: "", collection_group_title: "", collection_title: "", course_index: "" });
  }

  function addManualCollectionName(name: string): string {
    const nextName = name.trim();
    if (!nextName) return "";
    setManualCollections((current) => {
      const next = mergeCollectionNames([...current, nextName]);
      saveStoredStrings(MANUAL_COLLECTIONS_STORAGE_KEY, next);
      return next;
    });
    setCollectionOrder((current) => {
      const next = mergeStringKeys([...current, collectionStorageKey(nextName)]);
      saveStoredStrings(COLLECTION_ORDER_STORAGE_KEY, next);
      return next;
    });
    return nextName;
  }

  function addManualCollectionGroupName(name: string): string {
    const nextName = name.trim();
    if (!nextName) return "";
    setManualCollectionGroups((current) => {
      const next = mergeCollectionNames([...current, nextName]);
      saveStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY, next);
      return next;
    });
    setCollapsedCollectionGroups((current) => {
      const key = collectionGroupStorageKey(nextName);
      const next = current.filter((entry) => entry !== key);
      saveStoredStrings(COLLAPSED_COLLECTION_GROUPS_STORAGE_KEY, next);
      return next;
    });
    setCollectionGroupOrder((current) => {
      const next = mergeStringKeys([...current, collectionGroupStorageKey(nextName)]);
      saveStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY, next);
      return next;
    });
    return nextName;
  }

  function handleAddCollection() {
    setLibraryCreateMenuOpen(false);
    addManualCollectionName(window.prompt(copy.newCollectionPrompt) ?? "");
  }

  function handleAddCollectionGroup() {
    setLibraryCreateMenuOpen(false);
    addManualCollectionGroupName(window.prompt(copy.newCollectionGroupPrompt) ?? "");
  }

  function handleCollectionDraftChange(value: string) {
    if (value === CREATE_COLLECTION_OPTION_VALUE) {
      const name = addManualCollectionName(window.prompt(copy.newCollectionPrompt) ?? "");
      if (name) {
        setEditingCourseDraft((current) => ({ ...current, collection_title: name }));
      }
      return;
    }
    setEditingCourseDraft((current) => ({ ...current, collection_title: value }));
  }

  function handleCollectionGroupDraftChange(value: string) {
    if (value === CREATE_COLLECTION_GROUP_OPTION_VALUE) {
      const name = addManualCollectionGroupName(window.prompt(copy.newCollectionGroupPrompt) ?? "");
      if (name) {
        setEditingCollectionGroupDraft(name);
      }
      return;
    }
    setEditingCollectionGroupDraft(value);
  }

  function setTimeMapPreference(nextOpen: boolean) {
    setTimeMapAutoOpen(nextOpen);
    try {
      window.localStorage.setItem(TIME_MAP_AUTO_OPEN_STORAGE_KEY, String(nextOpen));
    } catch {
      // Local storage is a convenience; the UI state still updates if it is unavailable.
    }
    setTimeMapOpen(selectedHasStudy && nextOpen);
  }

  function toggleCollectionCollapse(collectionKey: string) {
    setCollapsedCollections((current) => {
      const next = current.includes(collectionKey)
        ? current.filter((key) => key !== collectionKey)
        : [...current, collectionKey];
      saveStoredStrings(COLLAPSED_COLLECTIONS_STORAGE_KEY, next);
      return next;
    });
  }

  function toggleCollectionGroupCollapse(collectionGroupKey: string) {
    setCollapsedCollectionGroups((current) => {
      const next = current.includes(collectionGroupKey)
        ? current.filter((key) => key !== collectionGroupKey)
        : [...current, collectionGroupKey];
      saveStoredStrings(COLLAPSED_COLLECTION_GROUPS_STORAGE_KEY, next);
      return next;
    });
  }

  function handleMoveCollection(group: LibraryCollectionGroup, direction: -1 | 1, siblingKeys: string[]) {
    const visibleKeys = mergeStringKeys(siblingKeys);
    const index = visibleKeys.indexOf(group.key);
    const targetIndex = index + direction;
    if (index < 0 || targetIndex < 0 || targetIndex >= visibleKeys.length) return;
    const nextVisibleKeys = [...visibleKeys];
    [nextVisibleKeys[index], nextVisibleKeys[targetIndex]] = [nextVisibleKeys[targetIndex], nextVisibleKeys[index]];
    setCollectionOrder((current) => {
      const visibleSet = new Set(visibleKeys);
      const nextSiblingQueue = [...nextVisibleKeys];
      const next = mergeStringKeys([...current, ...visibleKeys]).map((key) => {
        if (!visibleSet.has(key)) return key;
        return nextSiblingQueue.shift() ?? key;
      });
      saveStoredStrings(COLLECTION_ORDER_STORAGE_KEY, next);
      return next;
    });
  }

  function handleMoveCollectionGroup(entry: Extract<LibraryCollectionEntry, { type: "group" }>, direction: -1 | 1) {
    const visibleKeys = libraryCategoryEntries.map((category) => category.key);
    const index = visibleKeys.indexOf(entry.key);
    const targetIndex = index + direction;
    if (index < 0 || targetIndex < 0 || targetIndex >= visibleKeys.length) return;
    const nextVisibleKeys = [...visibleKeys];
    [nextVisibleKeys[index], nextVisibleKeys[targetIndex]] = [nextVisibleKeys[targetIndex], nextVisibleKeys[index]];
    setCollectionGroupOrder((current) => {
      const visibleSet = new Set(visibleKeys);
      const hiddenKeys = current.filter((key) => !visibleSet.has(key));
      const next = mergeStringKeys([...nextVisibleKeys, ...hiddenKeys]);
      saveStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY, next);
      return next;
    });
  }

  function startEditingCollection(group: LibraryCollectionGroup) {
    setEditingCollectionKey(group.key);
    setEditingCollectionDraft(group.value);
    setEditingCollectionGroupDraft(group.groupTitle);
  }

  function cancelEditingCollection() {
    setEditingCollectionKey(null);
    setEditingCollectionDraft("");
    setEditingCollectionGroupDraft("");
  }

  async function handleRenameCollection(group: LibraryCollectionGroup) {
    const nextTitle = editingCollectionDraft.trim();
    if (!nextTitle) {
      setError(copy.collectionTitleRequired);
      return;
    }
    const nextKey = collectionStorageKey(nextTitle);
    const nextGroupTitle = editingCollectionGroupDraft.trim();
    setError(null);
    setSavingCollectionKey(group.key);
    try {
      const affectedItems = items.filter((item) => collectionStorageKey(item.collection_title) === group.key);
      const updatedItems = await Promise.all(
        affectedItems.map((item) =>
          updateCourseItem(item.id, {
            collection_group_title: nextGroupTitle || null,
            collection_title: nextTitle,
            course_index: item.course_index ?? null,
            sort_order: item.sort_order ?? null,
          }),
        ),
      );
      applyCourseUpdates(updatedItems);
      setManualCollections((current) => {
        const renamed = current.map((name) => (collectionStorageKey(name) === group.key ? nextTitle : name));
        const next = mergeCollectionNames(affectedItems.length ? renamed : [...renamed, nextTitle]);
        saveStoredStrings(MANUAL_COLLECTIONS_STORAGE_KEY, next);
        return next;
      });
      setCollapsedCollections((current) => {
        const next = mergeStringKeys(current.map((key) => (key === group.key ? nextKey : key)));
        saveStoredStrings(COLLAPSED_COLLECTIONS_STORAGE_KEY, next);
        return next;
      });
      setCollectionOrder((current) => {
        const next = mergeStringKeys(current.map((key) => (key === group.key ? nextKey : key)));
        saveStoredStrings(COLLECTION_ORDER_STORAGE_KEY, next);
        return next;
      });
      setCollectionGroupAssignments((current) => {
        const next = { ...current };
        delete next[group.key];
        if (nextGroupTitle) {
          next[nextKey] = nextGroupTitle;
        }
        saveStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY, next);
        return next;
      });
      if (nextGroupTitle) {
        setManualCollectionGroups((current) => {
          const next = mergeCollectionNames([...current, nextGroupTitle]);
          saveStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY, next);
          return next;
        });
      }
      cancelEditingCollection();
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setSavingCollectionKey(null);
    }
  }

  async function handleDeleteCollection(group: LibraryCollectionGroup) {
    if (group.key === collectionStorageKey("")) return;
    if (!window.confirm(copy.deleteCollectionConfirm)) return;
    setError(null);
    setSavingCollectionKey(group.key);
    try {
      const affectedItems = items.filter((item) => collectionStorageKey(item.collection_title) === group.key);
      const updatedItems = await Promise.all(
        affectedItems.map((item) =>
          updateCourseItem(item.id, {
            collection_group_title: null,
            collection_title: null,
            course_index: null,
            sort_order: null,
          }),
        ),
      );
      applyCourseUpdates(updatedItems);
      setManualCollections((current) => {
        const next = current.filter((name) => collectionStorageKey(name) !== group.key);
        saveStoredStrings(MANUAL_COLLECTIONS_STORAGE_KEY, next);
        return next;
      });
      setCollapsedCollections((current) => {
        const next = current.filter((key) => key !== group.key);
        saveStoredStrings(COLLAPSED_COLLECTIONS_STORAGE_KEY, next);
        return next;
      });
      setCollectionOrder((current) => {
        const next = current.filter((key) => key !== group.key);
        saveStoredStrings(COLLECTION_ORDER_STORAGE_KEY, next);
        return next;
      });
      setCollectionGroupAssignments((current) => {
        const next = { ...current };
        delete next[group.key];
        saveStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY, next);
        return next;
      });
      if (editingCollectionKey === group.key) {
        cancelEditingCollection();
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setSavingCollectionKey(null);
    }
  }

  async function handleDeleteCollectionGroup(entry: Extract<LibraryCollectionEntry, { type: "group" }>) {
    if (!window.confirm(copy.deleteCollectionGroupConfirm)) return;
    setError(null);
    setSavingCollectionGroupKey(entry.key);
    try {
      const collectionKeys = new Set(entry.collections.map((collection) => collection.key));
      const affectedItems = items.filter((item) => collectionKeys.has(collectionStorageKey(item.collection_title)));
      const updatedItems = await Promise.all(
        affectedItems.map((item) =>
          updateCourseItem(item.id, {
            collection_group_title: null,
            collection_title: item.collection_title ?? null,
            course_index: item.course_index ?? null,
            sort_order: item.sort_order ?? null,
          }),
        ),
      );
      applyCourseUpdates(updatedItems);
      setManualCollectionGroups((current) => {
        const next = current.filter((name) => collectionGroupStorageKey(name) !== entry.key);
        saveStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY, next);
        return next;
      });
      setCollapsedCollectionGroups((current) => {
        const next = current.filter((key) => key !== entry.key);
        saveStoredStrings(COLLAPSED_COLLECTION_GROUPS_STORAGE_KEY, next);
        return next;
      });
      setCollectionGroupOrder((current) => {
        const next = current.filter((key) => key !== entry.key);
        saveStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY, next);
        return next;
      });
      setCollectionGroupAssignments((current) => {
        const next = { ...current };
        for (const collection of entry.collections) {
          delete next[collection.key];
        }
        for (const [collectionKey, groupTitle] of Object.entries(next)) {
          if (collectionGroupStorageKey(groupTitle) === entry.key) {
            delete next[collectionKey];
          }
        }
        saveStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY, next);
        return next;
      });
      if (editingCollectionGroupDraft && collectionGroupStorageKey(editingCollectionGroupDraft) === entry.key) {
        setEditingCollectionGroupDraft("");
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setSavingCollectionGroupKey(null);
    }
  }

  async function handleRenameCourse(item: CourseSummary) {
    const title = editingCourseDraft.title.trim();
    if (!title) {
      setError(copy.courseTitleRequired);
      return;
    }
    const courseIndex = parseCourseIndex(editingCourseDraft.course_index);
    const nextCollectionKey = collectionStorageKey(editingCourseDraft.collection_title);
    const nextCollectionGroupTitle = collectionGroupTitleForCollectionKey(groupedItems, nextCollectionKey, collectionGroupAssignments);
    setError(null);
    setSavingTitleId(item.id);
    try {
      const renamed = await updateCourseItem(item.id, {
        title,
        translated_title: editingCourseDraft.translated_title.trim() || null,
        collection_group_title: nextCollectionGroupTitle || null,
        collection_title: editingCourseDraft.collection_title.trim() || null,
        course_index: courseIndex,
        sort_order: courseIndex ?? item.sort_order ?? null,
      });
      applyCourseUpdates([renamed]);
      cancelEditingTitle();
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    } finally {
      setSavingTitleId(null);
    }
  }

  async function handleMoveCourse(item: CourseSummary, direction: -1 | 1) {
    const group = courseGroupForItem(items, item);
    const index = group.findIndex((entry) => entry.id === item.id);
    if (index < 0) return;
    const swapWith = group[index + direction];
    if (!swapWith) return;
    const normalized = group.map((entry, entryIndex) => ({
      ...entry,
      course_index: entry.course_index ?? entryIndex + 1,
    }));
    const current = normalized[index];
    const target = normalized[index + direction];
    setError(null);
    try {
      const [nextCurrent, nextTarget] = await Promise.all([
        updateCourseItem(current.id, {
          course_index: target.course_index,
          sort_order: target.course_index,
        }),
        updateCourseItem(target.id, {
          course_index: current.course_index,
          sort_order: current.course_index,
        }),
      ]);
      applyCourseUpdates([nextCurrent, nextTarget]);
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  function seek(seconds: number) {
    const nextTime = Math.max(0, seconds);
    setSeekTime(nextTime);
    setSeekRequestId((current) => current + 1);
    setPlayheadTime(nextTime);
  }

  function switchSource(nextMode: SourceMode) {
    setSourceMode(nextMode);
    setSeekTime(Math.max(0, playheadTime));
    setSeekRequestId((current) => current + 1);
  }

  function forceBilibiliStreaming(itemId: string) {
    setForcedBilibiliEmbedIds((current) => (current.includes(itemId) ? current : [...current, itemId]));
    setSourceMode("embed");
  }

  async function previewUrlToItem(sourceUrl: string): Promise<CourseItem> {
    setBusy(copy.previewing);
    const item = await previewCourse({
      url: sourceUrl,
      mode,
      browser,
      cookies_path: mode === "cookies" ? cookiesPath : undefined,
      subtitle_source: requestTranscriptSource(subtitleSource),
    });
    selectCourse(item);
    applyCourseUpdates([item], true);
    return item;
  }

  async function extractUrlToItem(sourceUrl: string): Promise<CourseItem> {
    setBusy(copy.extracting);
    const item = await extractCourse({
      url: sourceUrl,
      mode,
      browser,
      cookies_path: mode === "cookies" ? cookiesPath : undefined,
      subtitle_source: requestTranscriptSource(subtitleSource),
    });
    selectCourse(item);
    applyCourseUpdates([item], true);
    return item;
  }

  function startLayoutDrag(kind: LayoutDragKind, event: ReactPointerEvent<HTMLButtonElement>) {
    event.preventDefault();
    dragCleanupRef.current?.();
    const workspaceBox = workspaceRef.current?.getBoundingClientRect();
    const mainBox = mainColumnRef.current?.getBoundingClientRect();
    if (!workspaceBox || (kind === "player" && !mainBox)) return;
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    let active = true;
    let frameId: number | null = null;
    let latestPoint = { x: event.clientX, y: event.clientY };

    const applyLayout = (clientX: number, clientY: number) => {
      setLayout((current) => {
        if (kind === "left") {
          const maxLeft = Math.min(
            MAX_LEFT_WIDTH,
            Math.max(MIN_LEFT_WIDTH, workspaceBox.width - current.rightWidth - MIN_MAIN_WIDTH - 12),
          );
          const leftWidth = clamp(clientX - workspaceBox.left, MIN_LEFT_WIDTH, maxLeft);
          if (leftWidth === current.leftWidth) return current;
          return {
            ...current,
            leftWidth,
          };
        }
        if (kind === "right") {
          const maxRight = Math.min(
            MAX_RIGHT_WIDTH,
            Math.max(MIN_RIGHT_WIDTH, workspaceBox.width - current.leftWidth - MIN_MAIN_WIDTH - 12),
          );
          const rightWidth = clamp(workspaceBox.right - clientX, MIN_RIGHT_WIDTH, maxRight);
          if (rightWidth === current.rightWidth) return current;
          return {
            ...current,
            rightWidth,
          };
        }
        const minPlayerHeight = playerHeightMinimum(videoCaptionPlacement);
        const maxPlayerHeight = Math.max(minPlayerHeight, (mainBox?.height ?? 720) - 190);
        const playerHeight = clamp(clientY - (mainBox?.top ?? 0), minPlayerHeight, maxPlayerHeight);
        if (playerHeight === current.playerHeight) return current;
        return {
          ...current,
          playerHeight,
        };
      });
    };

    const handlePointerMove = (moveEvent: PointerEvent) => {
      latestPoint = { x: moveEvent.clientX, y: moveEvent.clientY };
      if (frameId !== null) return;
      frameId = window.requestAnimationFrame(() => {
        frameId = null;
        applyLayout(latestPoint.x, latestPoint.y);
      });
    };

    const stopDrag = () => {
      if (!active) return;
      active = false;
      if (frameId !== null) {
        window.cancelAnimationFrame(frameId);
        frameId = null;
      }
      handle.removeEventListener("pointermove", handlePointerMove);
      handle.removeEventListener("pointerup", stopDrag);
      handle.removeEventListener("pointercancel", stopDrag);
      handle.removeEventListener("lostpointercapture", stopDrag);
      window.removeEventListener("pointerup", stopDrag);
      window.removeEventListener("blur", stopDrag);
      document.body.classList.remove("is-resizing-layout");
      if (handle.hasPointerCapture?.(pointerId)) {
        handle.releasePointerCapture(pointerId);
      }
      dragCleanupRef.current = null;
    };

    document.body.classList.add("is-resizing-layout");
    handle.setPointerCapture?.(pointerId);
    handle.addEventListener("pointermove", handlePointerMove);
    handle.addEventListener("pointerup", stopDrag);
    handle.addEventListener("pointercancel", stopDrag);
    handle.addEventListener("lostpointercapture", stopDrag);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("blur", stopDrag);
    dragCleanupRef.current = stopDrag;
  }

  async function handleSaveSettings() {
    setSettingsBusy(true);
    setSettingsMessage(null);
    try {
      const next = await saveModelSettings(settingsDraftToInput(settingsDraft));
      const nextOnlineAsr = await saveOnlineAsrSettings(onlineAsrDraftToInput(onlineAsrDraft));
      setModelSettings(next);
      setSettingsDraft(draftFromModelSettings(next, settingsDraft.active_profile_id));
      setOnlineAsrSettings(nextOnlineAsr);
      setOnlineAsrDraft(draftFromOnlineAsrSettings(nextOnlineAsr));
      setSettingsMessage(copy.settingsSaved);
    } catch (err) {
      setSettingsMessage(errorMessage(err, copy.unknownError));
    } finally {
      setSettingsBusy(false);
    }
  }

  async function handleOnlineAsrProviderChange(provider: OnlineAsrProvider) {
    setOnlineAsrDraft((current) => ({ ...current, provider }));
    setSettingsMessage(null);
    try {
      const next = await saveOnlineAsrSettings({ provider });
      setOnlineAsrSettings(next);
      setOnlineAsrDraft((current) => ({ ...current, provider: next.provider }));
      setSettingsMessage(copy.onlineAsrProviderSaved);
    } catch (err) {
      setSettingsMessage(errorMessage(err, copy.unknownError));
    }
  }

  async function handleAsrCacheAutoCleanupChange(enabled: boolean) {
    setAsrCacheSettings((current) =>
      current ? { ...current, auto_cleanup_enabled: enabled } : current,
    );
    setAsrCacheBusy(true);
    setSettingsMessage(null);
    try {
      const next = await saveAsrCacheSettings({ auto_cleanup_enabled: enabled });
      setAsrCacheSettings(next);
    } catch (err) {
      setSettingsMessage(errorMessage(err, copy.unknownError));
      setAsrCacheSettings((current) =>
        current ? { ...current, auto_cleanup_enabled: !enabled } : current,
      );
    } finally {
      setAsrCacheBusy(false);
    }
  }

  async function handleAsrCacheCleanup() {
    setAsrCacheBusy(true);
    setSettingsMessage(null);
    try {
      const next = await cleanupAsrCache();
      setAsrCacheSettings(next);
      setSettingsMessage(copy.asrCacheCleaned);
    } catch (err) {
      setSettingsMessage(errorMessage(err, copy.unknownError));
    } finally {
      setAsrCacheBusy(false);
    }
  }

  async function handleSaveModelRole(role: ModelRoleKey, profileId: string) {
    const previousRoleId = settingsDraft[role];
    setSettingsDraft((current) => ({ ...current, [role]: profileId }));
    if (!modelSettings?.profiles.some((profile) => profile.id === profileId)) {
      // A profile not saved yet (the first one on a fresh install): the choice
      // stays in the draft and is saved together with the profile.
      return;
    }
    setRoleSettingsBusy(true);
    setRoleSettingsMessage(copy.modelRolesSaving);
    try {
      const source: ModelSettingsInput = modelSettings
        ? modelSettingsToInput(modelSettings)
        : settingsDraftToInput(settingsDraft);
      const next = await saveModelSettings({ ...source, [role]: profileId });
      setModelSettings(next);
      setSettingsDraft((current) => ({
        ...current,
        translation_model_id: next.translation_model_id,
        learning_model_id: next.learning_model_id,
        global_model_id: next.global_model_id,
        asr_model_id: next.asr_model_id,
        study_detail_level: next.study_detail_level,
        task_parameters: taskParametersToDraft(next.task_parameters),
      }));
      setRoleSettingsMessage(copy.modelRolesSaved);
    } catch (err) {
      setSettingsDraft((current) => ({ ...current, [role]: previousRoleId }));
      setRoleSettingsMessage(`${copy.modelRolesSaveFailed}: ${errorMessage(err, copy.unknownError)}`);
    } finally {
      setRoleSettingsBusy(false);
    }
  }

  async function handleSaveAsrModelRole(profileId: string) {
    if (!profileId) return;
    const previousRoleId = settingsDraft.asr_model_id;
    setSettingsDraft((current) => ({ ...current, asr_model_id: profileId }));
    setRoleSettingsBusy(true);
    setRoleSettingsMessage(copy.modelRolesSaving);
    try {
      const source: ModelSettingsInput = modelSettings
        ? modelSettingsToInput(modelSettings)
        : settingsDraftToInput(settingsDraft);
      const next = await saveModelSettings({ ...source, asr_model_id: profileId });
      setModelSettings(next);
      setSettingsDraft(draftFromModelSettings(next, settingsDraft.active_profile_id));
      setRoleSettingsMessage(copy.modelRolesSaved);
    } catch (err) {
      setSettingsDraft((current) => ({ ...current, asr_model_id: previousRoleId }));
      setRoleSettingsMessage(`${copy.modelRolesSaveFailed}: ${errorMessage(err, copy.unknownError)}`);
    } finally {
      setRoleSettingsBusy(false);
    }
  }

  async function persistTranscript(
    itemId: string,
    transcript: TranscriptSegment[],
    language?: string | null,
  ): Promise<CourseItem> {
    const next = await writeCourse(isNas ? saveTranscript(itemId, transcript, language, itemsRef.current.find(row=>row.id===itemId)?.nas_revision) : saveTranscript(itemId, transcript, language));
    applyCourseUpdates([next]);
    return next;
  }

  async function handleSaveWorkbenchTranscript(
    itemId: string,
    transcript: TranscriptSegment[],
    language?: string | null,
  ): Promise<CourseItem | null> {
    const target = selected?.id === itemId ? selected : null;
    // Saving a changed transcript drops the whole translation, which is aligned line by line.
    if (target?.study?.translated_transcript?.length && !sameTranscript(target.transcript, transcript)
      && !window.confirm(copy.transcriptSaveClearsTranslationConfirm)) {
      return null;
    }
    return persistTranscript(itemId, transcript, language);
  }

  function handleAddModelProfile() {
    const id = `profile-${Date.now()}`;
    setSettingsDraft((current) => {
      const nextProfile: ModelProfileDraft = {
        id,
        name: "",
        provider_type: "openai",
        base_url: "",
        model: "",
        context_window: "",
        max_tokens: "",
        has_api_key: false,
        api_key_preview: null,
        api_key: "",
      };
      return {
        profiles: [...current.profiles, nextProfile],
        active_profile_id: id,
        translation_model_id: current.translation_model_id || id,
        learning_model_id: current.learning_model_id || id,
        global_model_id: current.global_model_id || id,
        asr_model_id: current.asr_model_id || id,
        study_detail_level: current.study_detail_level,
        task_parameters: current.task_parameters,
      };
    });
  }

  function handleAddAsrModelProfile() {
    const id = `profile-${Date.now()}`;
    setSettingsDraft((current) => {
      const nextProfile: ModelProfileDraft = {
        id,
        name: "",
        provider_type: "openai",
        base_url: "",
        model: "",
        context_window: "",
        max_tokens: "",
        has_api_key: false,
        api_key_preview: null,
        api_key: "",
      };
      return {
        profiles: [...current.profiles, nextProfile],
        active_profile_id: id,
        translation_model_id: current.translation_model_id || id,
        learning_model_id: current.learning_model_id || id,
        global_model_id: current.global_model_id || id,
        asr_model_id: id,
        study_detail_level: current.study_detail_level,
        task_parameters: current.task_parameters,
      };
    });
  }

  function renderLibraryCollection(group: LibraryCollectionGroup, siblingKeys: string[]) {
    const groupIndex = siblingKeys.indexOf(group.key);
    const collectionCollapsed = collapsedCollectionKeys.has(group.key);
    const collectionEditing = editingCollectionKey === group.key;
    const canDeleteCollection = group.key !== collectionStorageKey("");
    return (
      <section
        className={[
          "library-collection",
          collectionCollapsed ? "collapsed" : "",
          !group.items.length ? "empty-collection" : "",
        ].filter(Boolean).join(" ")}
        key={group.key}
      >
        {collectionEditing ? (
          <form
            className="library-collection-edit-form"
            onSubmit={(event) => {
              event.preventDefault();
              void handleRenameCollection(group);
            }}
          >
            <label>
              <span>{copy.collectionTitle}</span>
              <input
                aria-label={copy.collectionTitle}
                autoFocus
                value={editingCollectionDraft}
                onChange={(event) => setEditingCollectionDraft(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    event.preventDefault();
                    cancelEditingCollection();
                  }
                }}
              />
            </label>
            <label>
              <span>{copy.collectionGroupTitle}</span>
              <select
                aria-label={copy.collectionGroupTitle}
                value={editingCollectionGroupDraft}
                onChange={(event) => handleCollectionGroupDraftChange(event.target.value)}
              >
                <option value="">{copy.noCollectionGroup}</option>
                {collectionGroupOptions.map((collectionGroup) => (
                  <option key={collectionGroup} value={collectionGroup}>
                    {collectionGroup}
                  </option>
                ))}
                <option value={CREATE_COLLECTION_GROUP_OPTION_VALUE}>{copy.createCollectionGroupOption}</option>
              </select>
            </label>
            <div className="library-collection-edit-actions">
              <button
                aria-label={`${copy.saveCollection} ${editingCollectionDraft || group.title}`}
                className="library-collection-save"
                disabled={savingCollectionKey === group.key}
                type="submit"
              >
                {savingCollectionKey === group.key ? <Loader2 className="spin" size={13} /> : <Check size={13} />}
              </button>
              <button
                aria-label={copy.cancelCollectionEdit}
                className="library-collection-cancel"
                onClick={cancelEditingCollection}
                type="button"
              >
                <X size={13} />
              </button>
            </div>
          </form>
        ) : (
          <div className="library-collection-head">
            <button
              aria-label={`${collectionCollapsed ? copy.expandCollection : copy.collapseCollection} ${group.title}`}
              className="library-collection-toggle"
              onClick={() => toggleCollectionCollapse(group.key)}
            >
              <span
                aria-hidden="true"
                className={collectionCollapsed ? "collection-disclosure collapsed" : "collection-disclosure"}
              />
              <span>{group.title}</span>
            </button>
            <div className="library-collection-actions">
              {groupIndex > 0 ? (
                <button
                  aria-label={`${copy.moveCollectionUp} ${group.title}`}
                  className="library-collection-move"
                  title={copy.moveCollectionUp}
                  onClick={() => handleMoveCollection(group, -1, siblingKeys)}
                >
                  <ArrowUp size={12} />
                </button>
              ) : <span className="library-collection-spacer" aria-hidden="true" />}
              {groupIndex >= 0 && groupIndex < siblingKeys.length - 1 ? (
                <button
                  aria-label={`${copy.moveCollectionDown} ${group.title}`}
                  className="library-collection-move"
                  title={copy.moveCollectionDown}
                  onClick={() => handleMoveCollection(group, 1, siblingKeys)}
                >
                  <ArrowDown size={12} />
                </button>
              ) : <span className="library-collection-spacer" aria-hidden="true" />}
              <button
                aria-label={`${copy.editCollection} ${group.title}`}
                className="library-collection-edit"
                title={copy.editCollection}
                onClick={() => startEditingCollection(group)}
              >
                <Pencil size={13} />
              </button>
              {canDeleteCollection ? (
                <button
                  aria-label={`${copy.deleteCollection} ${group.title}`}
                  className="library-collection-delete"
                  disabled={savingCollectionKey === group.key}
                  title={copy.deleteCollection}
                  onClick={() => void handleDeleteCollection(group)}
                >
                  {savingCollectionKey === group.key ? <Loader2 className="spin" size={13} /> : <Trash2 size={13} />}
                </button>
              ) : <span className="library-collection-spacer" aria-hidden="true" />}
            </div>
            <small>{group.items.length}</small>
          </div>
        )}
        {!collectionCollapsed && group.items.length ? group.items.map((item) => (
          <div className={item.id === activeId ? "library-entry active" : "library-entry"} key={item.id}>
            {editingTitleId === item.id ? (
              <form
                className="library-title-form"
                onSubmit={(event) => {
                  event.preventDefault();
                  void handleRenameCourse(item);
                }}
              >
                <label className="title-field">
                  <span>{copy.courseTitle}</span>
                  <input
                    aria-label={copy.courseTitle}
                    autoFocus
                    value={editingCourseDraft.title}
                    onChange={(event) =>
                      setEditingCourseDraft((current) => ({ ...current, title: event.target.value }))
                    }
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        event.preventDefault();
                        cancelEditingTitle();
                      }
                    }}
                  />
                </label>
                <label className="translated-title-field">
                  <span>{copy.courseTranslatedTitle}</span>
                  <input
                    aria-label={copy.courseTranslatedTitle}
                    value={editingCourseDraft.translated_title}
                    onChange={(event) =>
                      setEditingCourseDraft((current) => ({ ...current, translated_title: event.target.value }))
                    }
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        event.preventDefault();
                        cancelEditingTitle();
                      }
                    }}
                  />
                </label>
                <label className="collection-field">
                  <span>{copy.courseCollection}</span>
                  <select
                    aria-label={copy.courseCollection}
                    value={editingCourseDraft.collection_title}
                    onChange={(event) => handleCollectionDraftChange(event.target.value)}
                  >
                    {collectionOptions.map((collection) => (
                      <option key={collection.value} value={collection.value}>
                        {collection.label}
                      </option>
                    ))}
                    <option value={CREATE_COLLECTION_OPTION_VALUE}>{copy.createCollectionOption}</option>
                  </select>
                </label>
                <label className="index-field">
                  <span>{copy.courseIndex}</span>
                  <input
                    aria-label={copy.courseIndex}
                    inputMode="decimal"
                    value={editingCourseDraft.course_index}
                    onChange={(event) =>
                      setEditingCourseDraft((current) => ({ ...current, course_index: event.target.value }))
                    }
                  />
                </label>
                <div className="library-title-actions">
                  <button
                    aria-label={`${copy.saveTitle} ${editingCourseDraft.title || item.title}`}
                    className="library-save"
                    disabled={savingTitleId === item.id}
                    type="submit"
                  >
                    {savingTitleId === item.id ? <Loader2 className="spin" size={14} /> : <Check size={14} />}
                  </button>
                  <button
                    aria-label={copy.cancelTitleEdit}
                    className="library-cancel"
                    onClick={cancelEditingTitle}
                    type="button"
                  >
                    <X size={14} />
                  </button>
                </div>
              </form>
            ) : (
              <>
                <button
                  className="library-item"
                  onClick={() => selectCourse(item)}
                  onDoubleClick={() => startEditingTitle(item)}
                >
                  <span className="library-title-line">
                    {displayCourseNumber(item) ? <small className="library-index-badge">{displayCourseNumber(item)}</small> : null}
                    <span>{item.title}</span>
                  </span>
                  {item.translated_title ? (
                    <span className="library-translated-title">{item.translated_title}</span>
                  ) : null}
                  <small>{formatCourseDuration(item) ?? copy.noDuration}</small>
                </button>
                <div className="library-actions">
                  <button
                    className="library-move"
                    aria-label={`${copy.moveCourseUp} ${item.title}`}
                    title={copy.moveCourseUp}
                    disabled={!courseMoves.get(item.id)?.up}
                    onClick={() => void handleMoveCourse(item, -1)}
                  >
                    <ArrowUp size={13} />
                  </button>
                  <button
                    className="library-move"
                    aria-label={`${copy.moveCourseDown} ${item.title}`}
                    title={copy.moveCourseDown}
                    disabled={!courseMoves.get(item.id)?.down}
                    onClick={() => void handleMoveCourse(item, 1)}
                  >
                    <ArrowDown size={13} />
                  </button>
                  <button
                    className="library-edit"
                    aria-label={`${copy.editTitle} ${item.title}`}
                    title={copy.editTitle}
                    onClick={() => startEditingTitle(item)}
                  >
                    <Pencil size={14} />
                  </button>
                  <button
                    className="library-copy"
                    aria-label={`${copy.copyUrl} ${item.title}`}
                    data-tooltip={copy.copyUrl}
                    onClick={() => void handleCopyCourseUrl(item)}
                  >
                    <Copy size={14} />
                  </button>
                  <button
                    className="library-delete"
                    aria-label={`${copy.deleteCourse} ${item.title}`}
                    title={copy.deleteCourse}
                    disabled={deletingCourseIds.has(item.id)}
                    onClick={() => handleDeleteCourse(item)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </>
            )}
          </div>
        )) : !collectionCollapsed ? <p className="empty library-empty library-node-empty">{copy.emptyCollection}</p> : null}
      </section>
    );
  }

  if (view === "asr") {
    return (
      <main className="app-shell">
        <AsrWorkbench
          copy={copy}
          item={selected}
          outputLanguage={outputLanguage}
          modelSettings={modelSettings}
          roleBusy={roleSettingsBusy}
          roleMessage={roleSettingsMessage}
          onBack={() => setView("workspace")}
          onOpenSettings={() => setAsrSettingsOpen(true)}
          onAsrModelChange={handleSaveAsrModelRole}
          onSaveTranscript={handleSaveWorkbenchTranscript}
        />
        {asrSettingsOpen ? (
          <SettingsModal
            scope="asr"
            copy={copy}
            draft={settingsDraft}
            onlineAsrDraft={onlineAsrDraft}
            asrCacheSettings={asrCacheSettings}
            modelSettings={modelSettings}
            busy={settingsBusy}
            asrCacheBusy={asrCacheBusy}
            message={settingsMessage}
            roleBusy={roleSettingsBusy}
            roleMessage={roleSettingsMessage}
            onClose={() => {
              setAsrSettingsOpen(false);
              setSettingsMessage(null);
              setRoleSettingsMessage(null);
              if (modelSettings) {
                setSettingsDraft(draftFromModelSettings(modelSettings, settingsDraft.active_profile_id));
              }
              if (onlineAsrSettings) {
                setOnlineAsrDraft(draftFromOnlineAsrSettings(onlineAsrSettings));
              }
            }}
            onAddProfile={handleAddAsrModelProfile}
            onDraftChange={setSettingsDraft}
            onOnlineAsrDraftChange={setOnlineAsrDraft}
            onOnlineAsrProviderChange={handleOnlineAsrProviderChange}
            onAsrCacheAutoCleanupChange={handleAsrCacheAutoCleanupChange}
            onAsrCacheCleanup={handleAsrCacheCleanup}
            onRoleChange={handleSaveModelRole}
            onSave={handleSaveSettings}
          />
        ) : null}
      </main>
    );
  }

  return (
    <main className="app-shell">
      {feedback && <div className="material-copy-feedback" role="status">{copy[feedback]}</div>}
      <header className="topbar">
        <div className="brand-cluster">
          <div className="brand">
            <div className="brand-mark" aria-hidden="true">
              <img src="/brand/course-navigator-learning-icon.png" alt="" />
            </div>
            <div>
              <h1>Course Navigator</h1>
              <p>{copy.subtitle}</p>
            </div>
          </div>
          <a
            className="topbar-icon-link"
            href="https://github.com/Liu-Bot24/course-navigator"
            target="_blank"
            rel="noreferrer"
            aria-label="GitHub"
            title="GitHub"
          >
            <svg aria-hidden="true" viewBox="0 0 24 24" width="18" height="18">
              <path
                fill="currentColor"
                d="M12 2C6.48 2 2 6.58 2 12.25c0 4.53 2.87 8.37 6.84 9.73.5.1.68-.22.68-.49 0-.24-.01-.88-.01-1.73-2.78.62-3.37-1.37-3.37-1.37-.45-1.18-1.11-1.49-1.11-1.49-.91-.64.07-.63.07-.63 1 .07 1.53 1.06 1.53 1.06.89 1.56 2.34 1.11 2.91.85.09-.66.35-1.11.63-1.36-2.22-.26-4.56-1.14-4.56-5.07 0-1.12.39-2.03 1.03-2.75-.1-.26-.45-1.31.1-2.71 0 0 .84-.28 2.75 1.05A9.32 9.32 0 0 1 12 7.01c.85 0 1.71.12 2.51.34 1.91-1.33 2.75-1.05 2.75-1.05.55 1.4.2 2.45.1 2.71.64.72 1.03 1.63 1.03 2.75 0 3.94-2.34 4.81-4.57 5.07.36.32.68.95.68 1.92 0 1.39-.01 2.5-.01 2.84 0 .27.18.59.69.49A10.2 10.2 0 0 0 22 12.25C22 6.58 17.52 2 12 2Z"
              />
            </svg>
          </a>
          <button
            className="settings-trigger"
            aria-label={copy.modelSettings}
            onClick={() => setSettingsOpen(true)}
          >
            <SettingsIcon size={18} />
          </button>
        </div>
        <form
          className="url-form"
          onSubmit={(event) => {
            event.preventDefault();
            void handleOpenUrl();
          }}
        >
          <button
            aria-label={copy.importLocalVideo}
            className="top-icon-button local-video-import-button"
            title={copy.importLocalVideo}
            type="button"
            disabled={Boolean(busy) || localVideoBusy}
            onClick={() => setVideoImportModalOpen(true)}
          >
            {localVideoBusy ? <Loader2 className="spin" size={17} /> : <FileInput size={18} />}
          </button>
          <input
            ref={localVideoInputRef}
            multiple={isNas}
            aria-label={copy.importLocalVideoFile}
            className="visually-hidden"
            type="file"
            accept="video/*,.mp4,.m4v,.mov,.webm,.mkv,.avi,.wmv"
            onChange={(event) => void handleLocalVideoFile(event)}
          />
          <input
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void handleOpenUrl();
              }
            }}
            placeholder={copy.urlPlaceholder}
          />
          <button
            aria-label={copy.openUrl}
            className="open-url-button"
            title={copy.openUrlTitle}
            type="submit"
            disabled={!url.trim() || Boolean(busy)}
          >
            <Play size={15} />
          </button>
          <label className="control-field">
            <span>{copy.extractAuth}</span>
            <select value={mode} onChange={(event) => setMode(event.target.value as ExtractMode)}>
              <option value="normal">{copy.modeNormal}</option>
              {(!isNas || desktopMedia) && <option value="browser">{copy.modeBrowser}</option>}
              <option value="cookies">{copy.modeCookies}</option>
            </select>
          </label>
          {mode === "browser" ? (
            <label className="control-field auth-source-field">
              <span>{copy.cookieSource}</span>
              {isNas ? <select value={browser} onChange={event => setBrowser(event.target.value)} title={copy.browserCookieHint}>
                <option value="chrome">Chrome</option>
                <option value="edge">Edge</option>
                <option value="firefox">Firefox</option>
                {/Macintosh/.test(navigator.userAgent) && <option value="safari">Safari</option>}
                <option value="brave">Brave</option>
                <option value="chromium">Chromium</option>
                <option value="opera">Opera</option>
                <option value="vivaldi">Vivaldi</option>
              </select> : <input
                className="short-input"
                value={browser}
                onChange={(event) => setBrowser(event.target.value)}
                placeholder={copy.browserCookieHint}
              />}
            </label>
          ) : mode === "cookies" ? (
            <div className="auth-cookie-field">
              {!isNas && <label className="control-field auth-source-field">
                <span>{copy.cookieFile}</span>
                <input
                  className="path-input"
                  value={cookiesPath}
                  onChange={(event) => setCookiesPath(event.target.value)}
                  placeholder="/path/to/cookies.txt"
                />
              </label>}
              <button
                aria-label={copy.fillCookieText}
                className="top-icon-button cookie-text-button"
                title={copy.fillCookieText}
                type="button"
                onClick={() => {
                  setCookieSaveMessage(null);
                  setCookieTextModalOpen(true);
                }}
              >
                <FileText size={16} />
              </button>
            </div>
          ) : (
            <div className="auth-source-placeholder" aria-hidden="true" />
          )}
          <label className="control-field">
            <span>{copy.subtitleSource}</span>
            <select
              aria-label={copy.subtitleSource}
              title={isNas ? copy.onlineAsrSettingsHelp : undefined}
              value={subtitleSource}
              onChange={(event) => handleSubtitleSourceChange(event.target.value as SubtitleSourceChoice)}
            >
              <option value="subtitles">{copy.subtitleSourceOriginal}</option>
              <option value="asr">{copy.subtitleSourceAsr}</option>
              <option value="online_asr">{copy.subtitleSourceOnlineAsr}</option>
              <option value="local_upload">{copy.subtitleSourceLocalUpload}</option>
            </select>
          </label>
          <input
            ref={subtitleUploadInputRef}
            aria-label={copy.uploadSubtitleFile}
            className="visually-hidden"
            type="file"
            accept=".srt,.vtt,.txt,.md,.markdown,.lrc,.ass,.ssa,text/plain,text/markdown,text/vtt"
            onChange={(event) => void handleLocalSubtitleFile(event)}
          />
          <label className="control-field">
            <span>{copy.interfaceLanguage}</span>
            <select
              aria-label={copy.interfaceLanguage}
              className="language-select"
              value={uiLanguage}
              onChange={(event) => setUiLanguage(event.target.value as UiLanguage)}
            >
              <option value="zh-CN">中文</option>
              <option value="en">English</option>
            </select>
          </label>
          <label className="control-field">
            <span>{copy.outputLanguage}</span>
            <select
              aria-label={copy.outputLanguage}
              className="language-select"
              value={outputLanguage}
              onChange={(event) => setOutputLanguage(event.target.value as OutputLanguage)}
            >
              <option value="zh-CN">{copy.outputZh}</option>
              <option value="en">{copy.outputEn}</option>
              <option value="ja">{copy.outputJa}</option>
            </select>
          </label>
          <button
            className="top-subtitle-button"
            type="button"
            title={copy.getSubtitlesTitle}
            onClick={() => void handleGetSubtitles()}
            disabled={Boolean(busy) || !(url.trim() || selected?.source_url)}
          >
            {activeJobKind === "extract" ? <Loader2 className="spin" size={16} /> : <Captions size={16} />}
            {copy.getSubtitles}
          </button>
          <button
            className="top-translate-button"
            type="button"
            onClick={handleTranslate}
            disabled={Boolean(busy) || !selected?.transcript.length}
          >
            {activeJobKind === "translation" ? <Loader2 className="spin" size={16} /> : <Languages size={16} />}
            {copy.translateSubtitles}
          </button>
        </form>
      </header>

      {settingsOpen ? (
        <SettingsModal
          copy={copy}
          draft={settingsDraft}
          onlineAsrDraft={onlineAsrDraft}
          asrCacheSettings={asrCacheSettings}
          modelSettings={modelSettings}
          busy={settingsBusy}
          asrCacheBusy={asrCacheBusy}
          message={settingsMessage}
          roleBusy={roleSettingsBusy}
          roleMessage={roleSettingsMessage}
          onClose={() => {
            setSettingsOpen(false);
            setSettingsMessage(null);
            setRoleSettingsMessage(null);
            if (modelSettings) {
              setSettingsDraft(draftFromModelSettings(modelSettings, settingsDraft.active_profile_id));
            }
            if (onlineAsrSettings) {
              setOnlineAsrDraft(draftFromOnlineAsrSettings(onlineAsrSettings));
            }
          }}
          onAddProfile={handleAddModelProfile}
          onDraftChange={setSettingsDraft}
          onOnlineAsrDraftChange={setOnlineAsrDraft}
          onOnlineAsrProviderChange={handleOnlineAsrProviderChange}
          onAsrCacheAutoCleanupChange={handleAsrCacheAutoCleanupChange}
          onAsrCacheCleanup={handleAsrCacheCleanup}
          onRoleChange={handleSaveModelRole}
          onSave={handleSaveSettings}
        />
      ) : null}

      {mediaPicker.dialog}
      {videoImportModalOpen ? (
        <VideoImportModal
          copy={copy}
          busy={localVideoBusy}
          onChoose={(nextMode) => void handleVideoImportMode(nextMode)}
          onClose={() => setVideoImportModalOpen(false)}
        />
      ) : null}

      {cookieTextModalOpen ? (
        <CookieTextModal
          copy={copy}
          busy={cookieSaveBusy}
          message={cookieSaveMessage}
          text={cookieText}
          onTextChange={setCookieText}
          onSave={() => void handleSaveCookieText()}
          onClose={() => {
            setCookieTextModalOpen(false);
            setCookieSaveMessage(null);
          }}
        />
      ) : null}

      {videoSourceModalOpen && selected ? (
        <VideoSourceModal
          copy={copy}
          busy={videoSourceBusy}
          modeLabel={videoSourceActionLabel}
          urlDraft={videoSourceUrlDraft}
          onUrlDraftChange={setVideoSourceUrlDraft}
          onChooseFile={() => void handleBindFileVideoSource()}
          onSubmitRemote={(event) => void handleBindRemoteVideoSource(event)}
          onClose={() => setVideoSourceModalOpen(false)}
        />
      ) : null}

      {bulkVideoSourceModalOpen ? (
        <BulkVideoSourceModal
          copy={copy}
          groups={groupedItems}
          onBindFile={(item) => bindFileVideoSourceForItem(item)}
          onClose={() => setBulkVideoSourceModalOpen(false)}
          onDeleteWorkspace={(item) => deleteWorkspaceVideoForItem(item)}
          onImportWorkspace={(item) => importWorkspaceVideoForItem(item)}
          onSaveSource={(item, value) => saveVideoSourceForItem(item, value)}
        />
      ) : null}

      {exportModalOpen ? (
        <CourseShareExportModal
          copy={copy}
          groups={groupedItems}
          selectedIds={exportSelectedIds}
          message={exportMessage}
          onMessageChange={setExportMessage}
          onToggleCourse={toggleExportCourse}
          onToggleGroup={toggleExportGroup}
          onExport={handleExportCourses}
          onClose={() => setExportModalOpen(false)}
        />
      ) : null}

      {importMessage ? (
        <ImportMessageModal copy={copy} message={importMessage} onClose={() => setImportMessage(null)} />
      ) : null}

      {isNas && <LauncherNotice language={uiLanguage} onDesktopMedia={setDesktopMedia}/>}
      {error ? <div className="error-strip" role="alert" aria-live="polite">
        {error}
        {isNas && subtitleSource !== "online_asr" && error === desktopFailure &&
          <button className="asr-switch" type="button" onClick={()=>{
            handleSubtitleSourceChange("online_asr");
            setError(null);
          }}>{uiLanguage==="en"?"Switch to ASR API":"改用 ASR 接口"}</button>}
      </div> : null}
      {Object.keys(libraryErrors).length ? (
        <details className="error-strip" role="alert">
          <summary>{uiLanguage === "zh-CN" ? "部分课程文件无法读取，其他课程仍可使用" : "Some course files could not be read; other courses are available"}</summary>
          <p>{uiLanguage === "zh-CN" ? "原文件已保留。可先下载备份，再用有效备份替换 Workspace/items 中的对应文件并刷新页面。" : "Original files are preserved. Download a copy, restore a valid backup in Workspace/items, then reload this page."}</p>
          <ul>{Object.entries(libraryErrors).map(([filename, message]) => (
            <li key={filename}><a href={`/api/library-errors/${encodeURIComponent(filename)}`}>{filename}</a>: {message}</li>
          ))}</ul>
        </details>
      ) : null}
      {!busy && agentJob && view === "workspace" && (
        <div role="status" className="status-strip has-cancel">
          <span>Agent · {uiLanguage === "zh-CN" ? agentJob.message : "Generating study map"} {agentJob.progress}%</span>
          <div className="status-strip-progress"><span style={{ width: agentJob.progress + "%" }}/></div>
          <button type="button" className="status-strip-cancel" aria-label={copy.cancelStudyJobButton}
            title={copy.cancelStudyJobButton} onClick={() => void cancelJob(agentJob.job_id)
              .then(() => setAgentJobs(prev => prev.filter(j => j.job_id !== agentJob.job_id)))
              .catch(err => setError(errorMessage(err, copy.unknownError)))}>
            <X size={14}/>
          </button>
        </div>
      )}
      {busy ? (
        <div className={canCancelActiveJob ? "status-strip has-cancel" : "status-strip"}>
          <span>{busy}</span>
          {jobStatus ? (
            <div
              className="status-strip-progress"
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(jobStatus.progress)}
            >
              <span style={{ width: `${Math.min(100, Math.max(0, jobStatus.progress))}%` }} />
            </div>
          ) : null}
          {canCancelActiveJob ? (
            <button
              className="status-strip-cancel"
              type="button"
              aria-label={activeJobCancelLabel}
              title={activeJobCancelLabel}
              disabled={activeJobCancelling}
              onClick={() => void cancelActiveJob()}
            >
              {activeJobCancelling ? <Loader2 className="spin" size={14} /> : <X size={14} />}
              <span>{activeJobCancelling ? copy.cancellingCurrentJob : copy.cancelStudyJobButton}</span>
            </button>
          ) : null}
        </div>
      ) : null}
      {visibleStudyQueueTasks.length ? (
        <section className={studyQueueDrawerOpen ? "study-queue-drawer open" : "study-queue-drawer"} aria-label={copy.studyQueueStatus}>
          <button
            className="study-queue-drawer-toggle"
            type="button"
            aria-label={studyQueueAriaLabel}
            aria-expanded={studyQueueDrawerOpen}
            title={studyQueueDrawerOpen ? copy.collapseStudyQueue : copy.expandStudyQueue}
            onClick={() => setStudyQueueDrawerOpen((value) => !value)}
          >
            <span>
              {copy.studyQueueStatus}
              {studyQueueTaskCount ? <b>{studyQueueTaskCount}</b> : null}
            </span>
            {studyQueueFailedTasks.length ? <small>{copy.studyQueueFailed} {studyQueueFailedTasks.length}</small> : null}
            {studyQueueDrawerOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
          </button>
          {studyQueueDrawerOpen ? (
            <div className="study-queue-drawer-list">
              {visibleStudyQueueTasks.map((task) => {
                const taskLabel = studyTaskActionLabel(task, copy);
                return (
                  <div className={`study-queue-drawer-item ${task.status}`} key={task.id}>
                    <span className="study-queue-task-status">{studyTaskStatusLabel(task.status, copy)}</span>
                    <strong>{task.itemTitle}</strong>
                    <span>{taskLabel}</span>
                    {task.status === "queued" ? (
                      <button
                        className="study-queue-cancel"
                        type="button"
                        title={copy.cancelQueuedStudyTask}
                        aria-label={`${copy.cancelQueuedStudyTask} ${task.itemTitle} ${taskLabel}`}
                        onClick={() => cancelQueuedStudyTask(task.id)}
                      >
                        <X size={14} />
                      </button>
                    ) : null}
                    {task.error ? <small>{task.error}</small> : null}
                    {task.status === "failed" ? (
                      <div className="study-queue-actions">
                        <button
                          type="button"
                          onClick={() => retryStudyTask(task.id)}
                          aria-label={`${copy.retryStudyTask} ${task.itemTitle} ${taskLabel}`}
                        >
                          {copy.retryStudyTask}
                        </button>
                        <button
                          type="button"
                          onClick={() => dismissStudyTask(task.id)}
                          aria-label={`${copy.dismissStudyTask} ${task.itemTitle} ${taskLabel}`}
                        >
                          {copy.dismissStudyTask}
                        </button>
                      </div>
                    ) : null}
                  </div>
                );
              })}
            </div>
          ) : null}
        </section>
      ) : null}

      <section
        className="workspace"
        ref={workspaceRef}
        style={
          {
            "--left-rail-width": `${layout.leftWidth}px`,
            "--right-rail-width": `${layout.rightWidth}px`,
          } as CSSProperties
        }
      >
        <aside className={leftRailClassName}>
          <section className="panel open-panel">
            <div className="panel-header library-panel-header">
              <h2>{copy.library}</h2>
              <div className="library-panel-actions">
                <button
                  aria-label={copy.importCourses}
                  className="panel-icon-button"
                  disabled={importBusy}
                  title={copy.importCourses}
                  onClick={() => importFileInputRef.current?.click()}
                >
                  {importBusy ? <Loader2 className="spin" size={14} /> : <Download size={14} />}
                </button>
                <button
                  aria-label={copy.exportCourses}
                  className="panel-icon-button"
                  disabled={!items.length}
                  title={copy.exportCourses}
                  onClick={openExportModal}
                >
                  <Upload size={14} />
                </button>
                <button
                  aria-label={copy.bulkVideoSourceBinding}
                  className="panel-icon-button"
                  disabled={!items.length}
                  title={copy.bulkVideoSourceBinding}
                  onClick={() => setBulkVideoSourceModalOpen(true)}
                >
                  <Link2 size={14} />
                </button>
                <div className="library-create-control">
                  <button
                    aria-expanded={libraryCreateMenuOpen}
                    aria-label={copy.addLibraryEntry}
                    className="panel-icon-button"
                    title={copy.addLibraryEntry}
                    onClick={() => setLibraryCreateMenuOpen((open) => !open)}
                  >
                    <FolderPlus size={14} />
                  </button>
                  {libraryCreateMenuOpen ? (
                    <div aria-label={copy.addLibraryEntry} className="library-create-menu" role="menu">
                      <button onClick={handleAddCollection} type="button">
                        {copy.addCollection}
                      </button>
                      <button onClick={handleAddCollectionGroup} type="button">
                        {copy.addCollectionGroup}
                      </button>
                    </div>
                  ) : null}
                </div>
                <input
                  ref={importFileInputRef}
                  className="visually-hidden"
                  type="file"
                  accept=".course-nav.json,application/json"
                  onChange={(event) => void handleImportPackageFile(event)}
                />
              </div>
            </div>
            <div className="library-list">
              {libraryEntries.map((entry) => {
                if (entry.type === "collection") {
                  return renderLibraryCollection(entry.group, topLevelCollectionKeys);
                }
                const collectionGroupCollapsed = collapsedCollectionGroupKeys.has(entry.key);
                const collectionGroupEmpty = entry.collections.length === 0;
                const collectionGroupIndex = libraryCategoryEntries.findIndex((category) => category.key === entry.key);
                const collectionGroupClassName = [
                  "library-collection-group",
                  collectionGroupCollapsed ? "collapsed" : "",
                  collectionGroupEmpty ? "empty-category" : "",
                ].filter(Boolean).join(" ");
                return (
                  <section
                    className={collectionGroupClassName}
                    key={entry.key}
                  >
                    <div className="library-collection-group-head">
                      <button
                        aria-label={`${collectionGroupCollapsed ? copy.expandCollectionGroup : copy.collapseCollectionGroup} ${entry.title}`}
                        className="library-collection-group-toggle"
                        onClick={() => toggleCollectionGroupCollapse(entry.key)}
                      >
                        <span
                          aria-hidden="true"
                          className={collectionGroupCollapsed ? "collection-disclosure collapsed" : "collection-disclosure"}
                        />
                        <span>{entry.title}</span>
                      </button>
                      <div className="library-collection-group-actions">
                        {collectionGroupIndex > 0 ? (
                          <button
                            aria-label={`${copy.moveCollectionGroupUp} ${entry.title}`}
                            className="library-collection-group-move"
                            title={copy.moveCollectionGroupUp}
                            onClick={() => handleMoveCollectionGroup(entry, -1)}
                          >
                            <ArrowUp size={12} />
                          </button>
                        ) : <span className="library-collection-group-spacer" aria-hidden="true" />}
                        {collectionGroupIndex < libraryCategoryEntries.length - 1 ? (
                          <button
                            aria-label={`${copy.moveCollectionGroupDown} ${entry.title}`}
                            className="library-collection-group-move"
                            title={copy.moveCollectionGroupDown}
                            onClick={() => handleMoveCollectionGroup(entry, 1)}
                          >
                            <ArrowDown size={12} />
                          </button>
                        ) : <span className="library-collection-group-spacer" aria-hidden="true" />}
                        <button
                          aria-label={`${copy.deleteCollectionGroup} ${entry.title}`}
                          className="library-collection-group-delete"
                          disabled={savingCollectionGroupKey === entry.key}
                          title={copy.deleteCollectionGroup}
                          onClick={() => void handleDeleteCollectionGroup(entry)}
                        >
                          {savingCollectionGroupKey === entry.key ? <Loader2 className="spin" size={13} /> : <Trash2 size={13} />}
                        </button>
                      </div>
                      <small className="library-collection-group-count">{entry.collectionCount}</small>
                    </div>
                    {!collectionGroupCollapsed ? (
                      <div
                        className={
                          collectionGroupEmpty
                            ? "library-collection-group-body empty-category-body"
                            : "library-collection-group-body"
                        }
                      >
                        {entry.collections.length ? (
                          entry.collections.map((group) => renderLibraryCollection(
                            group,
                            entry.collections.map((candidate) => candidate.key),
                          ))
                        ) : (
                          <p className="empty library-empty library-node-empty library-category-empty">{copy.emptyCollectionGroup}</p>
                        )}
                      </div>
                    ) : null}
                  </section>
                );
              })}
              {!items.length && !manualCollections.length && !manualCollectionGroups.length ? <p className="empty">{copy.emptyLibrary}</p> : null}
            </div>
          </section>

          {timeMapVisible ? (
            <section className="panel open-panel">
              <div className="panel-header">
                <h2>{copy.timeMap}</h2>
                <button
                  aria-label={copy.collapseTimeMap}
                  className="panel-icon-button"
                  title={copy.collapseTimeMap}
                  onClick={() => setTimeMapPreference(false)}
                >
                  <ChevronDown size={14} />
                </button>
              </div>
              <TimeMap
                study={selectedStudy}
                currentTime={playheadTime}
                onSeek={seek}
                emptyLabel={copy.noTimeMap}
              />
            </section>
          ) : null}
          {selectedHasStudy && !timeMapOpen ? (
            <section className="panel open-panel time-map-mini-panel">
              <button
                aria-label={copy.expandTimeMap}
                className="time-map-toggle-row"
                title={copy.expandTimeMap}
                onClick={() => setTimeMapPreference(true)}
              >
                <span>{copy.timeMap}</span>
                <ChevronDown className="rotate-180" size={14} />
              </button>
            </section>
          ) : null}
        </aside>

        <ResizeHandle
          ariaLabel="调整课程库和主视频区域宽度"
          kind="vertical"
          onPointerDown={(event) => startLayoutDrag("left", event)}
        />

        <section
          className="main-column"
          ref={mainColumnRef}
          style={
            {
              "--player-row-height": `${layout.playerHeight}px`,
              "--player-row-min-height": `${playerHeightMinimum(videoCaptionPlacement)}px`,
            } as CSSProperties
          }
        >
          <section className="player-wrap">
            <div className="player-toolbar">
              <div className="player-info">
                <h2>{selected?.title ?? copy.noCourse}</h2>
                {selected?.study?.translated_title ? (
                  <p className="player-title-translation">{selected.study.translated_title}</p>
                ) : null}
              </div>
              <div className="source-controls">
                <button
                  className={sourceMode === "embed" ? "seg active" : "seg"}
                  onClick={() => switchSource("embed")}
                >
                  {copy.stream}
                </button>
                <button
                  className={sourceMode === "local" ? "seg active" : "seg"}
                  onClick={() => switchSource("local")}
                  disabled={!selected?.local_video_path}
                >
                  {copy.local}
                </button>
                <button
                  className="icon-button"
                  onClick={handleDownload}
                  disabled={!selected || isPreviewItem(selected) || !canCacheVideoSource(selected) || Boolean(busy)}
                  title={
                    selectedIsExternalVideo
                      ? copy.linkedVideoAlreadyMounted
                      : selectedIsLocalVideo
                        ? copy.localVideoAlreadyCached
                        : copy.cache
                  }
                >
                  {activeJobKind === "download" ? <Loader2 className="spin" size={16} /> : <Download size={16} />}
                  {copy.cache}
                </button>
                <button
                  className="icon-button"
                  type="button"
                  onClick={() => void handleImportWorkspaceVideoSource()}
                  disabled={!selected || isPreviewItem(selected) || !selectedHasMissingVideoSource || Boolean(busy) || videoSourceBusy}
                  title={copy.importToWorkspaceTitle}
                >
                  {videoSourceBusy && selectedHasMissingVideoSource ? <Loader2 className="spin" size={15} /> : <FileInput size={15} />}
                  {copy.importToWorkspace}
                </button>
                {selected?.local_video_path && !selectedIsFileVideo ? (
                  <button
                    className="icon-button subtle-danger"
                    onClick={handleRemoveLocalCache}
                    disabled={Boolean(busy)}
                    title={copy.removeLocalCache}
                  >
                    <Trash2 size={15} />
                    {copy.removeLocalCache}
                  </button>
                ) : null}
                {selectedCanShowVideoSourceAction ? (
                  <button
                    className="icon-button"
                    type="button"
                    onClick={openVideoSourceModal}
                    disabled={Boolean(busy) || videoSourceBusy || selectedHasWorkspaceVideoSource}
                    title={selectedHasWorkspaceVideoSource ? copy.workspaceVideoChangeDisabled : videoSourceActionLabel}
                  >
                    {videoSourceBusy ? <Loader2 className="spin" size={15} /> : <Link2 size={15} />}
                    {videoSourceActionLabel}
                  </button>
                ) : null}
              </div>
            </div>
            <Player
              item={selected}
              seekTime={seekTime}
              seekRequestId={seekRequestId}
              sourceMode={sourceMode}
              onProgress={setPlayheadTime}
              copy={copy}
              translatedTranscript={translatedTranscript}
              textDisplayMode={videoCaptionDisplayMode}
              captionPlacement={videoCaptionPlacement}
              fullscreenRequestId={fullscreenRequestId}
              allowBilibiliEmbed={forcedBilibiliEmbed}
              onForceBilibiliEmbed={forceBilibiliStreaming}
            />
            {showVideoCaptionDock ? (
              <VideoCaptionDock
                copy={copy}
                sourceSegments={selected?.transcript ?? []}
                translatedSegments={translatedTranscript}
                currentTime={playheadTime}
                mode={videoCaptionDisplayMode}
                placement={videoCaptionPlacement}
                captionControlsAvailable={videoCaptionControlsAvailable}
                onModeChange={setVideoCaptionDisplayMode}
                onPlacementChange={setVideoCaptionPlacement}
                onFullscreen={() => setFullscreenRequestId((value) => value + 1)}
              />
            ) : null}
          </section>

          <ResizeHandle
            ariaLabel="调整视频和字幕区域高度"
            kind="horizontal"
            onPointerDown={(event) => startLayoutDrag("player", event)}
          />

          <section className="transcript-panel">
            <div className="section-title">
              <div className="section-heading">
                <Captions size={16} />
                <h2>
                  <button
                    type="button"
                    className="transcript-copy-title"
                    title={copy.copyTranscriptHint}
                    disabled={!selected?.transcript.length}
                    onClick={() => void copyMaterial(
                      transcriptText(selected?.transcript ?? [], translatedTranscript, transcriptDisplayMode),
                      "transcript",
                    )}
                  >
                    {copy.transcript}
                  </button>
                </h2>
              </div>
              <div className="transcript-tools">
                <button
                  className="asr-workbench-trigger"
                  type="button"
                  title={copy.openAsrCorrection}
                  onClick={() => setView("asr")}
                  // A course being deleted can't take edits, and the workbench would keep it.
                  disabled={!selected?.transcript.length || deletingCourseIds.has(selected.id)}
                >
                  <GitCompare size={17} />
                  {copy.asrCorrection}
                </button>
                <DisplayModeControls
                  copy={copy}
                  scopeLabel={copy.transcript}
                  value={transcriptDisplayMode}
                  onChange={(value) => {
                    if (value !== "hidden") setTranscriptDisplayMode(value);
                  }}
                />
              </div>
            </div>
            <Transcript
              item={selected}
              translatedTranscript={translatedTranscript}
              textDisplayMode={transcriptDisplayMode}
              copy={copy}
              currentTime={playheadTime}
              onSeek={seek}
              emptyLabel={copy.noTranscript}
            />
          </section>
        </section>

        <ResizeHandle
          ariaLabel="调整学习材料区域宽度"
          kind="vertical"
          onPointerDown={(event) => startLayoutDrag("right", event)}
        />

        <aside className={rightRailClassName}>
          <div className="ai-tab-strip">
            <div className="ai-tabs">
              {(["guide", "outline", "detailed", "high"] as const).map((tab) => {
                const active = activeTab === tab;
                return (
                  <button
                    key={tab}
                    type="button"
                    className={active ? "tab active" : "tab"}
                    aria-pressed={active}
                    title={active && selectedHasStudy ? copy.copyStudyHint : undefined}
                    onClick={(event) => {
                      if (!active) setActiveTab(tab);
                      else if (event.detail < 2) copyActiveTab(false, event.detail === 1);
                    }}
                    onDoubleClick={active ? () => copyActiveTab(true) : undefined}
                  >
                    {copy[tab]}
                  </button>
                );
              })}
            </div>
            <button
              className={studySettingsOpen ? "study-settings-toggle open" : "study-settings-toggle"}
              type="button"
              aria-label={studySettingsOpen ? copy.collapseStudySettings : copy.expandStudySettings}
              title={studySettingsOpen ? copy.collapseStudySettings : copy.expandStudySettings}
              aria-expanded={studySettingsOpen}
              onClick={() => setStudySettingsOpen((value) => !value)}
            >
              {studySettingsOpen ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
            </button>
          </div>
          {studySettingsOpen ? (
            <div className="study-settings-panel">
              <button
                className="player-subtle-action study-full-regenerate-action"
                type="button"
                onClick={handleRegenerateFullStudy}
                disabled={studyActionBusy || !selectedHasStudy || !selected?.transcript.length}
                title={selectedHasStudy ? copy.regenerateFullStudy : copy.generateStudy}
              >
                <RefreshCcw size={13} />
                <span>{selectedHasStudy ? copy.regenerateFullStudy : copy.generateStudy}</span>
              </button>
              <div className="study-detail-control" aria-label={copy.studyMapDetailLevel}>
                <span>{copy.studyMapDetailLevel}</span>
                <div className="study-detail-segment">
                  <button
                    type="button"
                    className={studyMapDetailMode === "standard" ? "active" : ""}
                    aria-pressed={studyMapDetailMode === "standard"}
                    onClick={() => setStudyMapDetailMode("standard")}
                  >
                    {copy.studyMapDetailStandard}
                  </button>
                  <button
                    type="button"
                    className={studyMapDetailMode === "faithful" ? "active" : ""}
                    aria-pressed={studyMapDetailMode === "faithful"}
                    onClick={() => setStudyMapDetailMode("faithful")}
                  >
                    {copy.studyMapDetailFaithful}
                  </button>
                </div>
              </div>
            </div>
          ) : null}
          {selectedHasStudy ? (
            <div className="study-actions">
              <button
                className="study-primary-action"
                onClick={handleGenerateStudy}
                disabled={studyActionBusy || !selected?.transcript.length}
              >
                {regenerateLabelForTab(activeTab, copy)}
              </button>
              <small>
                {translatedTranscript.length ? copy.translationReady : selected?.transcript.length ? copy.subtitlesReady : copy.studyActionHint}
              </small>
              {selectedStudy?.outline_pending && <span role="status" className="outline-pending">{copy.outlinePending}</span>}
            </div>
          ) : null}
          <StudyView
            tab={activeTab}
            item={selected}
            currentTime={playheadTime}
            onSeek={seek}
            copy={copy}
            busy={studyActionBusy}
            onGenerateStudy={handleGenerateStudy}
          />
        </aside>
      </section>
    </main>
  );
}

function VideoImportModal({
  copy,
  busy,
  onChoose,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  busy: boolean;
  onChoose: (mode: LocalVideoImportMode) => void;
  onClose: () => void;
}) {
  return (
    <div className="modal-backdrop" role="presentation">
      <section className="settings-modal video-import-modal" role="dialog" aria-modal="true" aria-labelledby="video-import-title">
        <div className="modal-head">
          <div>
            <h2 id="video-import-title">{copy.importVideoTitle}</h2>
            <p>{copy.importVideoHelp}</p>
          </div>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <div className="video-import-options">
          <button type="button" className="video-import-option" disabled={busy} onClick={() => onChoose("workspace")}>
            <Download size={18} />
            <span>{copy.importVideoCopyToWorkspace}</span>
            <small>{copy.importVideoCopyHelp}</small>
          </button>
          <button type="button" className="video-import-option" disabled={busy} onClick={() => onChoose("external")}>
            <Link2 size={18} />
            <span>{copy.importVideoLinkOriginal}</span>
            <small>{copy.importVideoLinkHelp}</small>
          </button>
        </div>
      </section>
    </div>
  );
}

function CookieTextModal({
  copy,
  busy,
  message,
  text,
  onTextChange,
  onSave,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  busy: boolean;
  message: string | null;
  text: string;
  onTextChange: (value: string) => void;
  onSave: () => void;
  onClose: () => void;
}) {
  function handleSubmit(event: ReactFormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSave();
  }

  return (
    <div className="modal-backdrop" role="presentation">
      <section className="settings-modal cookie-text-modal" role="dialog" aria-modal="true" aria-labelledby="cookie-text-title">
        <div className="modal-head">
          <div>
            <h2 id="cookie-text-title">{copy.fillCookieText}</h2>
            <p>{copy.cookieTextHelp}</p>
          </div>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <form className="cookie-text-form" onSubmit={handleSubmit}>
          <label>
            <span>{copy.cookieText}</span>
            <textarea
              aria-label={copy.cookieText}
              value={text}
              onChange={(event) => onTextChange(event.target.value)}
              placeholder={copy.cookieTextPlaceholder}
              rows={8}
            />
          </label>
          <div className="modal-actions">
            {message ? <span>{message}</span> : null}
            <button className="secondary-modal-action" type="button" onClick={onClose}>
              {copy.cancel}
            </button>
            <button type="submit" disabled={busy || !text.trim()}>
              {busy ? <Loader2 className="spin" size={16} /> : <Save size={16} />}
              {copy.saveCookie}
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}

function VideoSourceModal({
  copy,
  busy,
  modeLabel,
  urlDraft,
  onUrlDraftChange,
  onChooseFile,
  onSubmitRemote,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  busy: boolean;
  modeLabel: string;
  urlDraft: string;
  onUrlDraftChange: (value: string) => void;
  onChooseFile: () => void;
  onSubmitRemote: (event: ReactFormEvent<HTMLFormElement>) => void;
  onClose: () => void;
}) {
  return (
    <div className="modal-backdrop" role="presentation">
      <section className="settings-modal video-import-modal" role="dialog" aria-modal="true" aria-labelledby="video-source-title">
        <div className="modal-head">
          <div>
            <h2 id="video-source-title">{modeLabel}</h2>
            <p>{copy.videoSourceDialogHelp}</p>
          </div>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <form className="video-source-form" onSubmit={onSubmitRemote}>
          <label>
            <span>{copy.onlineVideoLink}</span>
            <input
              value={urlDraft}
              onChange={(event) => onUrlDraftChange(event.target.value)}
              placeholder={copy.onlineVideoLinkPlaceholder}
            />
          </label>
          <button type="submit" className="primary-action" disabled={busy || !urlDraft.trim()}>
            {busy ? <Loader2 className="spin" size={16} /> : <Link2 size={16} />}
            {copy.useOnlineVideoLink}
          </button>
        </form>
        <div className="video-source-divider" aria-hidden="true" />
        <button
          type="button"
          className="video-import-option video-source-file-option"
          aria-label={copy.chooseLocalOrNasVideo}
          disabled={busy}
          onClick={onChooseFile}
        >
          {busy ? <Loader2 className="spin" size={18} /> : <FileInput size={18} />}
          <span>{copy.chooseLocalOrNasVideo}</span>
          <small>{copy.importVideoLinkHelp}</small>
        </button>
      </section>
    </div>
  );
}

function BulkVideoSourceModal({
  copy,
  groups,
  onImportWorkspace,
  onBindFile,
  onDeleteWorkspace,
  onSaveSource,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  groups: LibraryCollectionGroup[];
  onImportWorkspace: (item: CourseItem | CourseSummary) => Promise<CourseItem>;
  onBindFile: (item: CourseItem | CourseSummary) => Promise<CourseItem>;
  onDeleteWorkspace: (item: CourseItem | CourseSummary) => Promise<CourseItem>;
  onSaveSource: (item: CourseItem | CourseSummary, value: string) => Promise<CourseItem>;
  onClose: () => void;
}) {
  const [expandedKeys, setExpandedKeys] = useState<string[]>([]);
  const [editingIds, setEditingIds] = useState<string[]>([]);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busyIds, setBusyIds] = useState<string[]>([]);
  const [rowErrors, setRowErrors] = useState<Record<string, string>>({});
  const inputRefs = useRef<Record<string, HTMLInputElement | null>>({});
  const expandedSet = useMemo(() => new Set(expandedKeys), [expandedKeys]);
  const editingSet = useMemo(() => new Set(editingIds), [editingIds]);
  const busySet = useMemo(() => new Set(busyIds), [busyIds]);

  function toggleGroup(groupKey: string) {
    setExpandedKeys((current) =>
      current.includes(groupKey) ? current.filter((key) => key !== groupKey) : [...current, groupKey],
    );
  }

  function startEditing(item: CourseItem | CourseSummary) {
    if (videoSourceStatus(item) === "workspace") return;
    if (!editingSet.has(item.id)) {
      setDrafts((current) => ({ ...current, [item.id]: videoSourceValue(item) }));
    }
    setEditingIds((current) => (current.includes(item.id) ? current : [...current, item.id]));
    setRowErrors((current) => ({ ...current, [item.id]: "" }));
  }

  function startAndFocusEditing(item: CourseItem | CourseSummary) {
    startEditing(item);
    window.setTimeout(() => inputRefs.current[item.id]?.focus(), 0);
  }

  function cancelEditing(itemId: string) {
    setEditingIds((current) => current.filter((id) => id !== itemId));
    setRowErrors((current) => ({ ...current, [itemId]: "" }));
  }

  function setRowBusy(itemId: string, value: boolean) {
    setBusyIds((current) => {
      if (value) {
        return current.includes(itemId) ? current : [...current, itemId];
      }
      return current.filter((id) => id !== itemId);
    });
  }

  async function runRowAction(item: CourseItem | CourseSummary, action: () => Promise<CourseItem>) {
    setRowBusy(item.id, true);
    setRowErrors((current) => ({ ...current, [item.id]: "" }));
    try {
      await action();
      setEditingIds((current) => current.filter((id) => id !== item.id));
      setDrafts((current) => ({ ...current, [item.id]: "" }));
    } catch (err) {
      setRowErrors((current) => ({ ...current, [item.id]: errorMessage(err, copy.unknownError) }));
    } finally {
      setRowBusy(item.id, false);
    }
  }

  function handleImportWorkspace(item: CourseItem | CourseSummary) {
    if (videoSourceStatus(item) !== "missing") return;
    void runRowAction(item, () => onImportWorkspace(item));
  }

  function handleBindingAction(item: CourseItem | CourseSummary) {
    const status = videoSourceStatus(item);
    if (status === "workspace") return;
    if (status === "remote") {
      startAndFocusEditing(item);
      return;
    }
    void runRowAction(item, () => onBindFile(item));
  }

  function handleDeleteWorkspace(item: CourseItem | CourseSummary) {
    if (videoSourceStatus(item) !== "workspace") return;
    if (!window.confirm(copy.deleteWorkspaceVideoConfirm)) return;
    void runRowAction(item, () => onDeleteWorkspace(item));
  }

  function handleSaveSource(item: CourseItem | CourseSummary) {
    if (videoSourceStatus(item) === "workspace") return;
    const nextValue = (drafts[item.id] ?? "").trim();
    if (!nextValue) {
      setRowErrors((current) => ({ ...current, [item.id]: copy.videoSourceRequired }));
      return;
    }
    void runRowAction(item, () => onSaveSource(item, nextValue));
  }

  return (
    <div className="modal-backdrop" role="presentation">
      <section
        aria-labelledby="bulk-video-source-title"
        aria-modal="true"
        className="settings-modal bulk-video-source-modal"
        role="dialog"
      >
        <div className="modal-head">
          <div>
            <h2 id="bulk-video-source-title">{copy.bulkVideoSourceBinding}</h2>
          </div>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <div className="bulk-video-source-body">
          {groups.map((group) => {
            const expanded = expandedSet.has(group.key);
            return (
              <section className="bulk-video-source-group" key={group.key}>
                <button
                  aria-expanded={expanded}
                  aria-label={`${expanded ? copy.collapseVideoSourceGroup : copy.expandVideoSourceGroup} ${group.title}`}
                  className="bulk-video-source-group-toggle"
                  type="button"
                  onClick={() => toggleGroup(group.key)}
                >
                  {expanded ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
                  <span>{group.title}</span>
                  <small>{group.items.length}</small>
                </button>
                {expanded ? (
                  <div className="bulk-video-source-rows">
                    {group.items.map((item) => {
                      const status = videoSourceStatus(item);
                      const sourceValue = videoSourceValue(item);
                      const editing = editingSet.has(item.id);
                      const busy = busySet.has(item.id);
                      const draft = editing ? drafts[item.id] ?? "" : sourceValue;
                      const statusLabel = videoSourceStatusLabel(status, copy);
                      const bindingLabel = status === "missing" ? copy.bindFileVideoSource : copy.changeVideoSourceBinding;
                      const courseNumber = displayCourseNumber(item);
                      return (
                        <div className="bulk-video-source-row" key={item.id}>
                          <div className="bulk-video-source-course">
                            {courseNumber ? <span className="bulk-video-source-index">{courseNumber}</span> : null}
                            <span title={item.title}>{item.title}</span>
                          </div>
                          <span className={`video-source-status status-${status}`}>{statusLabel}</span>
                          <div className={status === "missing" ? "bulk-video-source-actions split" : "bulk-video-source-actions single"}>
                            {status === "missing" ? (
                              <>
                                <button
                                  aria-label={`${copy.importToWorkspace} ${item.title}`}
                                  className="bulk-video-source-action"
                                  disabled={busy}
                                  title={copy.importToWorkspaceTitle}
                                  type="button"
                                  onClick={() => handleImportWorkspace(item)}
                                >
                                  {busy ? <Loader2 className="spin" size={14} /> : <FileInput size={14} />}
                                  <span>{copy.importToWorkspace}</span>
                                </button>
                                <button
                                  aria-label={`${bindingLabel} ${item.title}`}
                                  className="bulk-video-source-action"
                                  disabled={busy}
                                  title={copy.chooseLocalOrNasVideo}
                                  type="button"
                                  onClick={() => handleBindingAction(item)}
                                >
                                  {busy ? <Loader2 className="spin" size={14} /> : <Link2 size={14} />}
                                  <span>{bindingLabel}</span>
                                </button>
                              </>
                            ) : status === "workspace" ? (
                              <button
                                aria-label={`${copy.deleteWorkspaceVideo} ${item.title}`}
                                className="bulk-video-source-action danger"
                                disabled={busy}
                                title={copy.deleteWorkspaceVideoTitle}
                                type="button"
                                onClick={() => handleDeleteWorkspace(item)}
                              >
                                {busy ? <Loader2 className="spin" size={14} /> : <Trash2 size={14} />}
                                <span>{copy.deleteWorkspaceVideo}</span>
                              </button>
                            ) : (
                              <button
                                aria-label={`${bindingLabel} ${item.title}`}
                                className="bulk-video-source-action"
                                disabled={busy}
                                title={status === "remote" ? copy.videoSourceField : copy.chooseLocalOrNasVideo}
                                type="button"
                                onClick={() => handleBindingAction(item)}
                              >
                                {busy ? <Loader2 className="spin" size={14} /> : <Link2 size={14} />}
                                <span>{bindingLabel}</span>
                              </button>
                            )}
                          </div>
                          <div className={editing ? "bulk-video-source-editor editing" : "bulk-video-source-editor"}>
                            <input
                              aria-label={`${copy.videoSourceField} ${item.title}`}
                              className="bulk-video-source-input"
                              onChange={(event) => setDrafts((current) => ({ ...current, [item.id]: event.target.value }))}
                              onClick={() => startEditing(item)}
                              onFocus={() => startEditing(item)}
                              readOnly={status === "workspace"}
                              ref={(element) => {
                                inputRefs.current[item.id] = element;
                              }}
                              value={draft}
                            />
                            {editing ? (
                              <div className="bulk-video-source-edit-actions">
                                <button
                                  aria-label={`${copy.saveVideoSource} ${item.title}`}
                                  className="bulk-video-source-save"
                                  disabled={busy}
                                  type="button"
                                  onClick={() => handleSaveSource(item)}
                                >
                                  {busy ? <Loader2 className="spin" size={13} /> : <Check size={13} />}
                                </button>
                                <button
                                  aria-label={`${copy.cancelVideoSourceEdit} ${item.title}`}
                                  className="bulk-video-source-cancel"
                                  disabled={busy}
                                  type="button"
                                  onClick={() => cancelEditing(item.id)}
                                >
                                  <X size={13} />
                                </button>
                              </div>
                            ) : null}
                          </div>
                          {rowErrors[item.id] ? <p className="bulk-video-source-error">{rowErrors[item.id]}</p> : null}
                        </div>
                      );
                    })}
                  </div>
                ) : null}
              </section>
            );
          })}
        </div>
      </section>
    </div>
  );
}

function CourseShareExportModal({
  copy,
  groups,
  selectedIds,
  message,
  onMessageChange,
  onToggleCourse,
  onToggleGroup,
  onExport,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  groups: LibraryCollectionGroup[];
  selectedIds: string[];
  message: string;
  onMessageChange: (value: string) => void;
  onToggleCourse: (itemId: string) => void;
  onToggleGroup: (group: LibraryCollectionGroup) => void;
  onExport: () => void;
  onClose: () => void;
}) {
  const selectedSet = new Set(selectedIds);
  const selectedCount = selectedIds.length;
  const [collapsedExportGroupKeys, setCollapsedExportGroupKeys] = useState<string[]>(() => groups.map((group) => group.key));
  useEffect(() => {
    setCollapsedExportGroupKeys(groups.map((group) => group.key));
  }, [groups]);
  function toggleExportGroupCollapse(groupKey: string) {
    setCollapsedExportGroupKeys((current) =>
      current.includes(groupKey) ? current.filter((key) => key !== groupKey) : [...current, groupKey],
    );
  }
  return (
    <div className="modal-backdrop" role="presentation">
      <section className="settings-modal course-share-modal" role="dialog" aria-modal="true" aria-labelledby="course-share-title">
        <div className="modal-head">
          <div>
            <h2 id="course-share-title">{copy.exportCoursePackage}</h2>
            <p>{copy.exportCoursePackageHelp}</p>
          </div>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <div className="course-share-body">
          <section className="course-share-list" aria-label={copy.selectCoursesToExport}>
            {groups.map((group) => {
              const groupIds = group.items.map((item) => item.id);
              const allChecked = groupIds.length > 0 && groupIds.every((id) => selectedSet.has(id));
              const someChecked = groupIds.some((id) => selectedSet.has(id));
              const collapsed = collapsedExportGroupKeys.includes(group.key);
              return (
                <div className="course-share-group" key={group.key}>
                  <div
                    className="course-share-group-head"
                    onClick={() => toggleExportGroupCollapse(group.key)}
                  >
                    <input
                      type="checkbox"
                      aria-label={`${copy.selectCoursesToExport} ${group.title}`}
                      checked={allChecked}
                      ref={(element) => {
                        if (element) element.indeterminate = someChecked && !allChecked;
                      }}
                      onClick={(event) => event.stopPropagation()}
                      onChange={() => onToggleGroup(group)}
                      disabled={!group.items.length}
                    />
                    <span>{group.title}</span>
                    <button
                      className="course-share-group-toggle"
                      type="button"
                      aria-label={`${collapsed ? copy.expandExportCollection : copy.collapseExportCollection} ${group.title}`}
                      onClick={(event) => {
                        event.stopPropagation();
                        toggleExportGroupCollapse(group.key);
                      }}
                    >
                      <small>{group.items.length}</small>
                      {collapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
                    </button>
                  </div>
                  {!collapsed && group.items.length ? (
                    <div className="course-share-courses">
                      {group.items.map((item) => (
                        <label className="course-share-course" key={item.id}>
                          <input
                            type="checkbox"
                            checked={selectedSet.has(item.id)}
                            onChange={() => onToggleCourse(item.id)}
                          />
                          <span>{displayCourseNumber(item) ? `${displayCourseNumber(item)}. ${item.title}` : item.title}</span>
                        </label>
                      ))}
                    </div>
                  ) : null}
                </div>
              );
            })}
          </section>
          <label className="settings-field course-share-message">
            <span>{copy.shareMessage}</span>
            <textarea
              value={message}
              onChange={(event) => onMessageChange(event.target.value)}
              placeholder={copy.shareMessagePlaceholder}
              maxLength={4000}
            />
          </label>
        </div>
        <div className="modal-actions">
          <span>{selectedCount ? `${copy.selectCoursesToExport} · ${selectedCount}` : copy.noExportSelection}</span>
          <button className="secondary-modal-action" type="button" onClick={onClose}>
            {copy.closeDialog}
          </button>
          <button type="button" onClick={onExport} disabled={!selectedCount}>
            <Download size={15} />
            {copy.exportSelected}
          </button>
        </div>
      </section>
    </div>
  );
}

function ImportMessageModal({
  copy,
  message,
  onClose,
}: {
  copy: (typeof COPY)[UiLanguage];
  message: string;
  onClose: () => void;
}) {
  return (
    <div className="modal-backdrop import-message-backdrop" role="presentation">
      <section className="settings-modal import-message-modal" role="dialog" aria-modal="true" aria-labelledby="import-message-title">
        <div className="modal-head">
          <h2 id="import-message-title">{copy.importMessageTitle}</h2>
          <button className="icon-only" aria-label={copy.closeDialog} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        <p>{message}</p>
        <div className="modal-actions">
          <button type="button" onClick={onClose}>{copy.closeImportMessage}</button>
        </div>
      </section>
    </div>
  );
}

function ResizeHandle({
  ariaLabel,
  kind,
  onPointerDown,
}: {
  ariaLabel: string;
  kind: "vertical" | "horizontal";
  onPointerDown: (event: ReactPointerEvent<HTMLButtonElement>) => void;
}) {
  return (
    <button
      className={`resize-handle ${kind}`}
      aria-label={ariaLabel}
      onPointerDown={onPointerDown}
      type="button"
    />
  );
}

function DisplayModeControls({
  copy,
  scopeLabel,
  value,
  onChange,
  allowHidden = false,
}: {
  copy: (typeof COPY)[UiLanguage];
  scopeLabel: string;
  value: CaptionDisplayMode;
  onChange: (value: CaptionDisplayMode) => void;
  allowHidden?: boolean;
}) {
  return (
    <div className="display-mode-controls" role="group" aria-label={`${scopeLabel}${copy.displayMode}`}>
      <button
        className={value === "source" ? "mode-chip active" : "mode-chip"}
        aria-label={`${scopeLabel}${copy.sourceOnly}`}
        title={copy.sourceOnly}
        onClick={() => onChange("source")}
      >
        <span className="mode-glyph">原</span>
      </button>
      <button
        className={value === "target" ? "mode-chip active" : "mode-chip"}
        aria-label={`${scopeLabel}${copy.targetOnly}`}
        title={copy.targetOnly}
        onClick={() => onChange("target")}
      >
        <span className="mode-glyph">译</span>
      </button>
      <button
        className={value === "bilingual" ? "mode-chip active" : "mode-chip"}
        aria-label={`${scopeLabel}${copy.bilingual}`}
        title={copy.bilingual}
        onClick={() => onChange("bilingual")}
      >
        <span className="mode-glyph bilingual-glyph">双</span>
      </button>
      {allowHidden ? (
        <button
          className={value === "hidden" ? "mode-chip active" : "mode-chip"}
          aria-label={`${scopeLabel}${copy.hideCaption}`}
          title={copy.hideCaption}
          onClick={() => onChange("hidden")}
        >
          <span className="mode-glyph">隐</span>
        </button>
      ) : null}
    </div>
  );
}

function AsrWorkbench({
  copy,
  item,
  outputLanguage,
  modelSettings,
  roleBusy,
  roleMessage,
  onBack,
  onOpenSettings,
  onAsrModelChange,
  onSaveTranscript,
}: {
  copy: (typeof COPY)[UiLanguage];
  item: CourseItem | null;
  outputLanguage: OutputLanguage;
  modelSettings: ModelSettings | null;
  roleBusy: boolean;
  roleMessage: string | null;
  onBack: () => void;
  onOpenSettings: () => void;
  onAsrModelChange: (profileId: string) => Promise<void>;
  onSaveTranscript: (itemId: string, transcript: TranscriptSegment[], language?: string | null) => Promise<CourseItem | null>;
}) {
  const editorRef = useRef<HTMLTextAreaElement | null>(null);
  const previewRef = useRef<HTMLTextAreaElement | null>(null);
  const asrGridRef = useRef<HTMLDivElement | null>(null);
  const scrollSyncRef = useRef(false);
  const asrDragCleanupRef = useRef<(() => void) | null>(null);
  const hoverHideTimerRef = useRef<number | null>(null);
  const [editorText, setEditorText] = useState(() => transcriptToEditorText(item?.transcript ?? []));
  const [suggestions, setSuggestions] = useState<AsrCorrectionSuggestion[]>([]);
  const [suggestionsExpanded, setSuggestionsExpanded] = useState(false);
  const [saveAcceptedChanges, setSaveAcceptedChanges] = useState(() =>
    loadBooleanPreference(ASR_SAVE_ACCEPTED_CHANGES_STORAGE_KEY, false),
  );
  const [sortSuggestionsByConfidence, setSortSuggestionsByConfidence] = useState(() =>
    loadBooleanPreference(ASR_SORT_BY_CONFIDENCE_STORAGE_KEY, true),
  );
  const [confidenceThreshold, setConfidenceThreshold] = useState("95");
  const [activeSuggestionId, setActiveSuggestionId] = useState<string | null>(null);
  const [reviewWidth, setReviewWidth] = useState(420);
  const [hoverCard, setHoverCard] = useState<AsrSuggestionHover | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [jobStatus, setJobStatus] = useState<StudyJobStatus | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [userContext, setUserContext] = useState("");
  // Text typed into the after preview that does not parse yet; never written to the source.
  const [previewDraft, setPreviewDraft] = useState<string | null>(null);
  // From pressing Run until the suggestions are shown, including the moments
  // with no job id yet and after the job succeeded while its result loads.
  const [correctionInFlight, setCorrectionInFlight] = useState(false);
  const acceptSuggestionRef = useRef<(suggestionId: string) => Promise<void>>(async () => undefined);
  const [searchSettings, setSearchSettings] = useState<AsrSearchSettings | null>(null);
  const [searchDraft, setSearchDraft] = useState<AsrSearchDraft>({
    enabled: false,
    provider: "tavily",
    api_key: "",
    api_key_preview: null,
    base_url: "",
    result_limit: "5",
    min_confidence: String(DEFAULT_ASR_MIN_CONFIDENCE),
  });
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    setEditorText(transcriptToEditorText(item?.transcript ?? []));
    setSuggestions([]);
    setPreviewDraft(null);
    setMessage(null);
    setError(null);
    setJobStatus(null);
    setUserContext("");
    setSuggestionsExpanded(false);
    setHoverCard(null);
    setActiveSuggestionId(null);
  }, [item?.id]);

  useEffect(() => {
    let cancelled = false;
    getAsrSearchSettings()
      .then((settings) => {
        if (cancelled) return;
        setSearchSettings(settings);
        setSearchDraft(settingsToSearchDraft(settings));
      })
      .catch(() => {
        if (!cancelled) {
          setSearchSettings(null);
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    return () => {
      if (hoverHideTimerRef.current !== null) {
        window.clearTimeout(hoverHideTimerRef.current);
      }
      asrDragCleanupRef.current?.();
    };
  }, []);

  const profiles = modelSettings?.profiles ?? [];
  const selectedModelId = modelSettings?.asr_model_id && profiles.some((profile) => profile.id === modelSettings.asr_model_id)
    ? modelSettings.asr_model_id
    : (profiles[0]?.id ?? "");
  const counts = suggestionCounts(suggestions);
  const pendingSuggestions = useMemo(
    () => suggestions.filter((suggestion) => suggestion.status === "pending"),
    [suggestions],
  );
  const reviewSuggestions = useMemo(
    () => sortAsrReviewSuggestions(pendingSuggestions, sortSuggestionsByConfidence),
    [pendingSuggestions, sortSuggestionsByConfidence],
  );
  const navigationSuggestions = useMemo(
    () => sortAsrNavigationSuggestions(pendingSuggestions),
    [pendingSuggestions],
  );
  const suggestionById = useMemo(
    () => new Map(suggestions.map((suggestion) => [suggestion.id, suggestion])),
    [suggestions],
  );
  const hasCorrectionSuggestions = pendingSuggestions.length > 0;
  const effectiveSuggestionsExpanded = suggestionsExpanded && hasCorrectionSuggestions;
  const activeSuggestionIndex = activeSuggestionId
    ? navigationSuggestions.findIndex((suggestion) => suggestion.id === activeSuggestionId)
    : -1;
  const activeSuggestion =
    navigationSuggestions[activeSuggestionIndex >= 0 ? activeSuggestionIndex : 0] ?? null;
  const displaySuggestionIndex = activeSuggestion ? Math.max(0, activeSuggestionIndex) + 1 : 0;
  const hoverSuggestion = hoverCard ? suggestionById.get(hoverCard.suggestionId) ?? null : null;
  const progressInfo = jobStatus && busy ? asrProgressInfo(jobStatus, copy) : null;
  const canCancelCorrectionJob = isPendingJob(jobStatus);
  const correctionJobCancelling = jobStatus?.status === "cancelling";
  const confidenceThresholdPercent = normalizedConfidenceThreshold(confidenceThreshold);
  const thresholdAcceptCount = useMemo(
    () => filterAsrSuggestionsByConfidence(pendingSuggestions, confidenceThresholdPercent).length,
    [confidenceThresholdPercent, pendingSuggestions],
  );
  const reviewTranscript = useMemo(() => {
    try {
      return editorTextToTranscript(editorText);
    } catch {
      return item?.transcript ?? [];
    }
  }, [editorText, item?.transcript]);
  const editorHighlights = useMemo(
    () => asrEditorHighlightRanges(editorText, suggestions),
    [editorText, suggestions],
  );
  const previewText = useMemo(() => {
    try {
      const transcript = applyAsrSuggestions(editorTextToTranscript(editorText), pendingSuggestions);
      return transcriptToEditorText(transcript);
    } catch {
      return editorText;
    }
  }, [editorText, pendingSuggestions]);
  const previewHighlights = useMemo(
    () => asrEditorHighlightRanges(previewText, suggestions, "corrected"),
    [previewText, suggestions],
  );
  const savedEditorText = useMemo(() => transcriptToEditorText(item?.transcript ?? []), [item?.transcript]);
  // Everything here lives only in this view: edits, accepted or unreviewed
  // suggestions, and a running correction whose result would be lost.
  const hasUnsavedWork = editorText !== savedEditorText || previewDraft !== null
    || pendingSuggestions.length > 0 || canCancelCorrectionJob || correctionInFlight;

  useEffect(() => {
    if (!hasUnsavedWork) return;
    const warnBeforeUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", warnBeforeUnload);
    return () => window.removeEventListener("beforeunload", warnBeforeUnload);
  }, [hasUnsavedWork]);

  function leaveWorkbench() {
    if (hasUnsavedWork && !window.confirm(copy.asrLeaveConfirm)) return;
    if (jobStatus && canCancelCorrectionJob && !correctionJobCancelling) {
      // Nobody can collect the result after leaving, so stop the model calls.
      void cancelJob(jobStatus.job_id).catch(() => undefined);
    }
    onBack();
  }

  useEffect(() => {
    if (pendingSuggestions.length) return;
    setSuggestionsExpanded(false);
    setHoverCard(null);
    setActiveSuggestionId(null);
  }, [pendingSuggestions.length]);

  useEffect(() => {
    if (!navigationSuggestions.length) return;
    if (activeSuggestionId && navigationSuggestions.some((suggestion) => suggestion.id === activeSuggestionId)) return;
    setActiveSuggestionId(navigationSuggestions[0].id);
  }, [activeSuggestionId, navigationSuggestions]);

  useEffect(() => {
    if (!hoverSuggestion || hoverSuggestion.status === "pending") return;
    setHoverCard(null);
  }, [hoverSuggestion]);

  acceptSuggestionRef.current = acceptSuggestion;

  useEffect(() => {
    if (!hasCorrectionSuggestions) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      if (!asrReviewShortcutAllowed(event.target, previewRef.current, event.key)) return;
      if (event.key === "ArrowUp") {
        event.preventDefault();
        navigateSuggestion(-1);
        return;
      }
      if (event.key === "ArrowDown") {
        event.preventDefault();
        navigateSuggestion(1);
        return;
      }
      if (event.key === "Enter" && activeSuggestion) {
        event.preventDefault();
        // Through the ref: this listener outlives renders, and an old
        // acceptSuggestion would see old text, an old draft and old settings.
        void acceptSuggestionRef.current(activeSuggestion.id);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeSuggestion, hasCorrectionSuggestions, navigationSuggestions]);

  async function runCorrection() {
    // New suggestions would replace the ones the unreadable draft was typed over.
    if (!item || suggestionsFrozenByDraft()) return;
    setError(null);
    setMessage(null);
    setSuggestions([]);
    setSuggestionsExpanded(false);
    setHoverCard(null);
    try {
      const transcript = editorTextToTranscript(editorText);
      setBusy(`${copy.runAsrCorrection} 0%`);
      setCorrectionInFlight(true);
      const searchConfig = searchDraftToConfig(searchDraft);
      const nextSearchSettings = await saveAsrSearchSettings(searchDraftToSettingsInput(searchDraft));
      // Left while the settings were saving: never start a job nobody follows.
      if (!mountedRef.current) return;
      setSearchSettings(nextSearchSettings);
      const firstStatus = await startAsrCorrectionJob(item.id, {
        output_language: outputLanguage,
        transcript,
        model_id: selectedModelId || undefined,
        user_context: userContext.trim() || undefined,
        search: searchConfig,
      });
      if (!mountedRef.current) {
        // The job was created after the workbench closed; stop its model calls.
        void cancelJob(firstStatus.job_id).catch(() => undefined);
        return;
      }
      setJobStatus(firstStatus);
      let current = firstStatus;
      while (current.status === "queued" || current.status === "running" || current.status === "cancelling") {
        await delay(1000);
        if (!mountedRef.current) return;
        current = await getStudyJob(firstStatus.job_id);
        if (!mountedRef.current) return;
        setJobStatus(current);
        setBusy(`${current.message} ${current.progress}%`);
      }
      if (current.status === "failed") {
        throw new Error(current.error ?? current.message);
      }
      if (current.status === "cancelled") {
        setMessage(current.message);
        return;
      }
      const result = await getAsrCorrectionResult(firstStatus.job_id);
      setSuggestions(result.suggestions);
      setActiveSuggestionId(result.suggestions.find((suggestion) => suggestion.status === "pending")?.id ?? null);
      setMessage(result.suggestions.length ? null : copy.noCorrectionSuggestions);
    } catch (err) {
      setError(asrCorrectionErrorMessage(err, copy));
    } finally {
      if (mountedRef.current) setCorrectionInFlight(false);
      setBusy(null);
    }
  }

  async function cancelCorrectionJob() {
    if (!jobStatus || !canCancelCorrectionJob || correctionJobCancelling) return;
    try {
      const nextStatus = await cancelJob(jobStatus.job_id);
      setJobStatus(nextStatus);
      setBusy(nextStatus.message || copy.cancellingCurrentJob);
    } catch (err) {
      setError(asrCorrectionErrorMessage(err, copy));
    }
  }

  function toggleSaveAcceptedChanges(checked: boolean) {
    setSaveAcceptedChanges(checked);
    saveBooleanPreference(ASR_SAVE_ACCEPTED_CHANGES_STORAGE_KEY, checked);
  }

  function toggleSortSuggestionsByConfidence(checked: boolean) {
    setSortSuggestionsByConfidence(checked);
    saveBooleanPreference(ASR_SORT_BY_CONFIDENCE_STORAGE_KEY, checked);
  }

  function changeSearchProvider(provider: AsrSearchProvider) {
    const savedBaseUrl = searchSettings?.[provider]?.base_url ?? "";
    const apiKeyPreview = searchSettings?.[provider]?.api_key_preview ?? null;
    setSearchDraft((current) => ({
      ...current,
      provider,
      api_key: maskedSecretValue(apiKeyPreview),
      api_key_preview: apiKeyPreview,
      base_url: provider === "firecrawl" ? savedBaseUrl : "",
    }));
  }

  async function saveCurrentTranscript() {
    if (!item) return;
    setError(null);
    setMessage(null);
    if (previewDraft !== null) {
      setError(copy.asrPreviewInvalid);
      return;
    }
    try {
      await saveTranscriptText(editorText);
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  async function saveTranscriptText(nextEditorText: string) {
    if (!item) return;
    // Every save path, including auto-save after accepting, waits for the
    // after preview to read again.
    if (previewDraft !== null) throw new Error(copy.asrPreviewInvalid);
    const transcript = editorTextToTranscript(nextEditorText);
    const next = await onSaveTranscript(item.id, transcript, item.transcript_language ?? null);
    if (!next) return;
    // Edits typed while the save was in flight stay in the editor.
    setEditorText((current) => (current === nextEditorText ? transcriptToEditorText(next.transcript) : current));
    setMessage(copy.transcriptSaved);
  }

  async function acceptSuggestion(suggestionId: string) {
    const suggestion = suggestions.find((entry) => entry.id === suggestionId);
    if (!suggestion || suggestionsFrozenByDraft()) return;
    try {
      const transcript = editorTextToTranscript(editorText);
      const nextTranscript = applyAsrSuggestion(transcript, suggestion);
      const nextEditorText = transcriptToEditorText(nextTranscript);
      setEditorText(nextEditorText);
      setSuggestions((current) =>
        current.map((entry) => (entry.id === suggestionId ? { ...entry, status: "accepted" } : entry)),
      );
      if (saveAcceptedChanges) {
        await saveTranscriptText(nextEditorText);
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  // The unreadable preview draft was typed over the current suggestions;
  // accepting or rejecting one now would change what the draft means.
  function suggestionsFrozenByDraft() {
    if (previewDraft === null) return false;
    setError(copy.asrPreviewInvalid);
    return true;
  }

  function discardPreviewDraft() {
    setPreviewDraft(null);
    setError(null);
  }

  // A source edit while the draft exists would be overwritten when the draft reads again.
  function changeSourceText(nextEditorText: string) {
    if (suggestionsFrozenByDraft()) return;
    setEditorText(nextEditorText);
  }

  function rejectSuggestion(suggestionId: string) {
    if (suggestionsFrozenByDraft()) return;
    setSuggestions((current) =>
      current.map((entry) => (entry.id === suggestionId ? { ...entry, status: "rejected" } : entry)),
    );
  }

  async function acceptAllSuggestions() {
    await acceptSuggestionBatch(pendingSuggestions);
  }

  async function acceptSuggestionsAboveThreshold() {
    await acceptSuggestionBatch(
      filterAsrSuggestionsByConfidence(pendingSuggestions, Number(confidenceThreshold)),
    );
  }

  async function acceptSuggestionBatch(targetSuggestions: AsrCorrectionSuggestion[]) {
    if (!targetSuggestions.length || suggestionsFrozenByDraft()) return;
    try {
      const acceptedIds = new Set(targetSuggestions.map((suggestion) => suggestion.id));
      const transcript = applyAsrSuggestions(editorTextToTranscript(editorText), targetSuggestions);
      const nextEditorText = transcriptToEditorText(transcript);
      setEditorText(nextEditorText);
      setSuggestions((current) =>
        current.map((entry) => (acceptedIds.has(entry.id) ? { ...entry, status: "accepted" } : entry)),
      );
      if (saveAcceptedChanges) {
        await saveTranscriptText(nextEditorText);
      }
    } catch (err) {
      setError(errorMessage(err, copy.unknownError));
    }
  }

  function changePreviewText(nextPreviewText: string) {
    let nextEditorText: string;
    let nextSuggestions: AsrCorrectionSuggestion[];
    try {
      nextEditorText = previewTextToEditorText(nextPreviewText, suggestions, editorText);
      nextSuggestions = reconcilePreviewEditedSuggestions(nextPreviewText, suggestions, editorText);
    } catch (err) {
      // The preview has every pending suggestion applied, so it must never
      // become the source text; keep the typed text aside until it parses.
      setPreviewDraft(nextPreviewText);
      setError(`${copy.asrPreviewInvalid}: ${errorMessage(err, copy.unknownError)}`);
      return;
    }
    if (previewDraft !== null) {
      setPreviewDraft(null);
      setError(null);
    }
    setEditorText(nextEditorText);
    setSuggestions(nextSuggestions);
  }

  function focusSuggestionInPreview(suggestion: AsrCorrectionSuggestion) {
    setActiveSuggestionId(suggestion.id);
    const [range] = asrEditorHighlightRanges(previewText, [suggestion], "corrected");
    if (!range || !previewRef.current) return;
    const previewEditor = previewRef.current;
    previewEditor.focus();
    previewEditor.setSelectionRange(range.start, range.end);
    window.requestAnimationFrame(() => {
      if (!previewRef.current) return;
      const marker = findAsrEditorMarker("preview", suggestion.id, "corrected");
      if (marker) {
        const maxTop = Math.max(0, previewRef.current.scrollHeight - previewRef.current.clientHeight);
        const targetTop = marker.offsetTop - previewRef.current.clientHeight * 0.28;
        previewRef.current.scrollTop = clamp(targetTop, 0, maxTop);
        showSuggestionCardAtEditorMarker(suggestion.id, marker, previewRef.current);
      }
      syncTranscriptScroll("preview", {
        left: previewRef.current.scrollLeft,
        top: previewRef.current.scrollTop,
      });
    });
  }

  function navigateSuggestion(direction: AsrSuggestionDirection) {
    if (!navigationSuggestions.length) return;
    const currentIndex = activeSuggestionIndex >= 0 ? activeSuggestionIndex : 0;
    const nextIndex = clamp(currentIndex + direction, 0, navigationSuggestions.length - 1);
    focusSuggestionInPreview(navigationSuggestions[nextIndex]);
  }

  function syncTranscriptScroll(source: "editor" | "preview", scroll: { left: number; top: number }) {
    if (scrollSyncRef.current) return;
    scrollSyncRef.current = true;
    if (source === "editor" && previewRef.current) {
      previewRef.current.scrollLeft = scroll.left;
      previewRef.current.scrollTop = scroll.top;
    }
    if (source === "preview" && editorRef.current) {
      editorRef.current.scrollLeft = scroll.left;
      editorRef.current.scrollTop = scroll.top;
    }
    window.requestAnimationFrame(() => {
      scrollSyncRef.current = false;
    });
  }

  function clearHoverHideTimer() {
    if (hoverHideTimerRef.current === null) return;
    window.clearTimeout(hoverHideTimerRef.current);
    hoverHideTimerRef.current = null;
  }

  function scheduleHoverClose() {
    clearHoverHideTimer();
    hoverHideTimerRef.current = window.setTimeout(() => {
      setHoverCard(null);
      hoverHideTimerRef.current = null;
    }, 180);
  }

  function showSuggestionHover(suggestionId: string, event: ReactMouseEvent<HTMLElement>) {
    const suggestion = suggestionById.get(suggestionId);
    if (!suggestion || suggestion.status !== "pending") return;
    showSuggestionCardAtMarker(suggestionId, event.currentTarget);
  }

  function showSuggestionCardAtMarker(suggestionId: string, marker: HTMLElement) {
    const suggestion = suggestionById.get(suggestionId);
    if (!suggestion || suggestion.status !== "pending") return;
    clearHoverHideTimer();
    const rect = marker.getBoundingClientRect();
    showSuggestionCardAtRect(suggestionId, rect);
  }

  function showSuggestionCardAtEditorMarker(
    suggestionId: string,
    marker: HTMLElement,
    editor: HTMLTextAreaElement | null,
  ) {
    const suggestion = suggestionById.get(suggestionId);
    if (!suggestion || !editor || suggestion.status !== "pending") return;
    clearHoverHideTimer();
    const editorRect = editor.getBoundingClientRect();
    const top = editorRect.top + marker.offsetTop - editor.scrollTop;
    const left = editorRect.left + marker.offsetLeft - editor.scrollLeft;
    const rect = {
      left,
      right: left + marker.offsetWidth,
      top,
      bottom: top + marker.offsetHeight,
    };
    showSuggestionCardAtRect(suggestionId, rect);
  }

  function showSuggestionCardAtRect(
    suggestionId: string,
    rect: Pick<DOMRect, "left" | "right" | "top" | "bottom">,
  ) {
    const width = 320;
    const height = 188;
    const left = Math.min(Math.max(12, rect.left), Math.max(12, window.innerWidth - width - 12));
    const below = rect.bottom + 8;
    const top = below + height > window.innerHeight ? Math.max(12, rect.top - height - 8) : below;
    setHoverCard({ suggestionId, left, top });
  }

  function acceptHoveredSuggestion(suggestionId: string) {
    void acceptSuggestion(suggestionId);
    setHoverCard(null);
  }

  function rejectHoveredSuggestion(suggestionId: string) {
    rejectSuggestion(suggestionId);
    setHoverCard(null);
  }

  function startAsrReviewDrag(event: ReactPointerEvent<HTMLButtonElement>) {
    event.preventDefault();
    asrDragCleanupRef.current?.();
    const gridBox = asrGridRef.current?.getBoundingClientRect();
    if (!gridBox) return;
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    let active = true;
    let frameId: number | null = null;
    let latestX = event.clientX;

    const applyLayout = (clientX: number) => {
      setReviewWidth((current) => {
        const maxWidth = Math.min(
          MAX_ASR_REVIEW_WIDTH,
          Math.max(MIN_ASR_REVIEW_WIDTH, gridBox.width - MIN_ASR_EDITOR_WIDTH - 6),
        );
        const nextWidth = clamp(gridBox.right - clientX, MIN_ASR_REVIEW_WIDTH, maxWidth);
        return nextWidth === current ? current : nextWidth;
      });
    };

    const handlePointerMove = (moveEvent: PointerEvent) => {
      latestX = moveEvent.clientX;
      if (frameId !== null) return;
      frameId = window.requestAnimationFrame(() => {
        frameId = null;
        applyLayout(latestX);
      });
    };

    const stopDrag = () => {
      if (!active) return;
      active = false;
      if (frameId !== null) {
        window.cancelAnimationFrame(frameId);
        frameId = null;
      }
      handle.removeEventListener("pointermove", handlePointerMove);
      handle.removeEventListener("pointerup", stopDrag);
      handle.removeEventListener("pointercancel", stopDrag);
      handle.removeEventListener("lostpointercapture", stopDrag);
      window.removeEventListener("pointerup", stopDrag);
      window.removeEventListener("blur", stopDrag);
      document.body.classList.remove("is-resizing-layout");
      if (handle.hasPointerCapture?.(pointerId)) {
        handle.releasePointerCapture(pointerId);
      }
      asrDragCleanupRef.current = null;
    };

    document.body.classList.add("is-resizing-layout");
    handle.setPointerCapture?.(pointerId);
    handle.addEventListener("pointermove", handlePointerMove);
    handle.addEventListener("pointerup", stopDrag);
    handle.addEventListener("pointercancel", stopDrag);
    handle.addEventListener("lostpointercapture", stopDrag);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("blur", stopDrag);
    asrDragCleanupRef.current = stopDrag;
  }

  const gridClassName = hasCorrectionSuggestions ? "asr-grid has-suggestions" : "asr-grid";
  const reviewPanelClassName = [
    "asr-review-panel",
    hasCorrectionSuggestions ? "has-suggestions" : "",
    effectiveSuggestionsExpanded ? "suggestions-expanded" : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <section className="asr-workbench">
      <header className="asr-topbar">
        <button className="asr-back-button" type="button" onClick={leaveWorkbench}>
          <ArrowLeft size={16} />
          {copy.backToWorkspace}
        </button>
        <div className="asr-title-block">
          <h1>{copy.asrWorkbenchTitle}</h1>
          <p>{item?.title ?? copy.noCourse}</p>
        </div>
        <button className="settings-trigger" aria-label={copy.asrModelSettingsTitle} onClick={onOpenSettings}>
          <SettingsIcon size={18} />
        </button>
      </header>

      {error ? <div className="error-strip" role="alert" aria-live="polite">{error}</div> : null}
      {!hasCorrectionSuggestions && message ? (
        <div className="status-strip">{message}</div>
      ) : null}
      {progressInfo ? (
        <div className="asr-progress-card" aria-live="polite">
          <div className="asr-progress-topline">
            <div>
              <span>{copy.asrProgressTitle}</span>
              <strong>{progressInfo.phaseLabel}</strong>
            </div>
            <div className="asr-progress-actions">
              <b>{jobStatus?.progress ?? 0}%</b>
              {canCancelCorrectionJob ? (
                <button
                  className="status-strip-cancel"
                  type="button"
                  aria-label={copy.cancelAsrCorrectionJob}
                  title={copy.cancelAsrCorrectionJob}
                  disabled={correctionJobCancelling}
                  onClick={() => void cancelCorrectionJob()}
                >
                  {correctionJobCancelling ? <Loader2 className="spin" size={14} /> : <X size={14} />}
                  <span>{correctionJobCancelling ? copy.cancellingCurrentJob : copy.cancelStudyJobButton}</span>
                </button>
              ) : null}
            </div>
          </div>
          {jobStatus ? <progress max={100} value={jobStatus.progress} /> : null}
          <p>{jobStatus?.message ?? busy}</p>
          <div className="asr-progress-meta">
            <span>{copy.asrProgressElapsed} {progressInfo.elapsed}</span>
            <span>{copy.asrProgressUpdated} {progressInfo.lastUpdate}</span>
          </div>
          {progressInfo.stale ? <p className="asr-progress-warning">{copy.asrProgressStale}</p> : null}
        </div>
      ) : null}

      {!item?.transcript.length ? (
        <div className="asr-empty-state">
          <FileText size={28} />
          <p>{copy.noAsrTranscript}</p>
          <button type="button" onClick={leaveWorkbench}>{copy.backToWorkspace}</button>
        </div>
      ) : (
        <div
          className={gridClassName}
          ref={asrGridRef}
          style={{ "--asr-review-width": `${reviewWidth}px` } as CSSProperties}
        >
          <section className="asr-editor-panel">
            <div className="asr-panel-head">
              <div>
                <h2>{copy.sourceTranscriptEditor}</h2>
                <p>{copy.asrWorkbenchSubtitle}</p>
              </div>
              <button className="asr-primary-action" type="button" onClick={saveCurrentTranscript} disabled={Boolean(busy)}>
                <Save size={15} />
                {copy.saveTranscript}
              </button>
            </div>
            {hasCorrectionSuggestions || previewDraft !== null ? (
              <div className="asr-transcript-compare">
                <div className="asr-transcript-pane source">
                  <div className="asr-pane-label">{copy.asrBeforeTranscript}</div>
                  <AsrSourceEditor
                    refObject={editorRef}
                    value={editorText}
                    highlights={editorHighlights}
                    activeSuggestionId={activeSuggestion?.id}
                    suggestionById={suggestionById}
                    copy={copy}
                    onChange={changeSourceText}
                    onScroll={(scroll) => syncTranscriptScroll("editor", scroll)}
                    onMarkerEnter={showSuggestionHover}
                    onMarkerLeave={scheduleHoverClose}
                  />
                </div>
                <div className="asr-transcript-pane preview">
                  <div className="asr-pane-label with-nav">
                    <span>{copy.asrAfterTranscript}</span>
                    {previewDraft !== null ? (
                      <button type="button" onClick={discardPreviewDraft}>
                        <X size={13} />
                        {copy.asrDiscardPreviewDraft}
                      </button>
                    ) : null}
                    <div className="asr-pane-review-nav" aria-label={copy.correctionSuggestions}>
                      <button
                        type="button"
                        onClick={() => navigateSuggestion(-1)}
                        disabled={!activeSuggestion || displaySuggestionIndex <= 1}
                        title={`${copy.previousSuggestion} (↑)`}
                      >
                        <ArrowUp size={13} />
                        {copy.previousSuggestion}
                      </button>
                      <strong>{displaySuggestionIndex}/{navigationSuggestions.length}</strong>
                      <button
                        type="button"
                        onClick={() => navigateSuggestion(1)}
                        disabled={!activeSuggestion || displaySuggestionIndex >= navigationSuggestions.length}
                        title={`${copy.nextSuggestion} (↓)`}
                      >
                        <ArrowDown size={13} />
                        {copy.nextSuggestion}
                      </button>
                    </div>
                  </div>
                  <AsrSourceEditor
                    refObject={previewRef}
                    value={previewDraft ?? previewText}
                    highlights={previewHighlights}
                    activeSuggestionId={activeSuggestion?.id}
                    suggestionById={suggestionById}
                    copy={copy}
                    onChange={changePreviewText}
                    onScroll={(scroll) => syncTranscriptScroll("preview", scroll)}
                    onMarkerEnter={showSuggestionHover}
                    onMarkerLeave={scheduleHoverClose}
                  />
                </div>
              </div>
            ) : (
              <div className="asr-manual-editor">
                <AsrSourceEditor
                  refObject={editorRef}
                  value={editorText}
                  highlights={editorHighlights}
                  suggestionById={suggestionById}
                  copy={copy}
                  onChange={changeSourceText}
                />
              </div>
            )}
          </section>

          <ResizeHandle
            ariaLabel="调整字幕编辑区和 ASR 侧栏宽度"
            kind="vertical"
            onPointerDown={startAsrReviewDrag}
          />

          <aside className={reviewPanelClassName}>
            <section className="asr-config-panel">
              <label className="settings-field">
                <span>{copy.asrModel}</span>
                <select
                  value={selectedModelId}
                  disabled={roleBusy || !profiles.length}
                  onChange={(event) => void onAsrModelChange(event.target.value)}
                >
                  {profiles.length ? (
                    profiles.map((profile) => (
                      <option value={profile.id} key={profile.id}>
                        {profile.name || profile.model || copy.unnamedModelProfile}
                      </option>
                    ))
                  ) : (
                    <option value="">{copy.noModelProfiles}</option>
                  )}
                </select>
                <small>{copy.asrModelHelp}</small>
              </label>
              {roleMessage ? (
                <div className="settings-role-status" aria-live="polite">
                  {roleBusy ? <Loader2 className="spin" size={13} /> : null}
                  <span>{roleMessage}</span>
                </div>
              ) : null}
              <label className="settings-field asr-context-field">
                <span>{copy.asrUserContext}</span>
                <textarea
                  value={userContext}
                  onChange={(event) => setUserContext(event.target.value)}
                  placeholder={copy.asrUserContextPlaceholder}
                />
                <small>{copy.asrUserContextHelp}</small>
              </label>
              <label className="settings-field asr-min-confidence-field">
                <span>{copy.asrMinConfidence}</span>
                <input
                  inputMode="numeric"
                  value={searchDraft.min_confidence}
                  onBlur={(event) => {
                    const value = String(normalizedMinConfidence(event.currentTarget.value));
                    setSearchDraft((current) => ({ ...current, min_confidence: value }));
                  }}
                  onChange={(event) => setSearchDraft((current) => ({ ...current, min_confidence: event.target.value }))}
                />
                <small>{copy.asrMinConfidenceHelp}</small>
              </label>
              <div className="asr-config-actions">
                <button className="secondary-action" type="button" onClick={onOpenSettings}>
                  {copy.configureModelProfiles}
                </button>
                <label className="asr-switch">
                  <input
                    type="checkbox"
                    checked={searchDraft.enabled}
                    onChange={(event) => setSearchDraft((current) => ({ ...current, enabled: event.target.checked }))}
                  />
                  <span className="asr-switch-track" aria-hidden="true">
                    <span />
                  </span>
                  <span>{copy.searchCalibration}</span>
                </label>
              </div>
              {searchDraft.enabled ? (
                <div className="asr-search-grid">
                  <label className="settings-field">
                    <span>{copy.searchProvider}</span>
                    <select
                      value={searchDraft.provider}
                      onChange={(event) => changeSearchProvider(event.target.value as AsrSearchProvider)}
                    >
                      <option value="tavily">Tavily</option>
                      <option value="firecrawl">Firecrawl</option>
                    </select>
                  </label>
                  {searchDraft.provider === "firecrawl" ? (
                    <label className="settings-field">
                      <span>{copy.firecrawlBaseUrl}</span>
                      <input
                        value={searchDraft.base_url}
                        onChange={(event) => setSearchDraft((current) => ({ ...current, base_url: event.target.value }))}
                        placeholder="http://127.0.0.1:3002"
                      />
                    </label>
                  ) : null}
                  <label className="settings-field">
                    <span>{copy.searchApiKey}</span>
                    <input
                      autoComplete="off"
                      value={searchDraft.api_key}
                      onChange={(event) => setSearchDraft((current) => ({
                        ...current,
                        api_key: event.target.value,
                      }))}
                    />
                  </label>
                  <label className="settings-field">
                    <span>{copy.searchResultLimit}</span>
                    <input
                      inputMode="numeric"
                      value={searchDraft.result_limit}
                      onChange={(event) => setSearchDraft((current) => ({ ...current, result_limit: event.target.value }))}
                    />
                  </label>
                </div>
              ) : null}
              <button className="asr-primary-action wide" type="button" onClick={() => void runCorrection()} disabled={Boolean(busy) || !selectedModelId}>
                {busy ? <Loader2 className="spin" size={15} /> : <Sparkles size={15} />}
                {suggestions.length ? copy.rerunAsrCorrection : copy.runAsrCorrection}
              </button>
            </section>

            {hasCorrectionSuggestions ? (
              <section className="asr-suggestion-panel">
                <div className="asr-panel-head compact">
                  <div>
                    <h2>{copy.correctionSuggestions}</h2>
                    <p>
                      {copy.pendingChanges} {counts.pending} · {copy.acceptedChanges} {counts.accepted} · {copy.rejectedChanges} {counts.rejected}
                    </p>
                  </div>
                  <div className="asr-review-control-block">
                    <div className="asr-review-options">
                      <label className="asr-inline-check">
                        <input
                          type="checkbox"
                          checked={sortSuggestionsByConfidence}
                          onChange={(event) => toggleSortSuggestionsByConfidence(event.target.checked)}
                        />
                        <span>{copy.sortSuggestionsByConfidence}</span>
                      </label>
                      <label className="asr-inline-check">
                        <input
                          type="checkbox"
                          checked={saveAcceptedChanges}
                          onChange={(event) => toggleSaveAcceptedChanges(event.target.checked)}
                        />
                        <span>{copy.saveAcceptedChanges}</span>
                      </label>
                    </div>
                    <div className="asr-confidence-bulk">
                      <span className="asr-confidence-line">
                        <span>{copy.acceptConfidencePrefix}</span>
                        <input
                          aria-label={copy.confidence}
                          inputMode="decimal"
                          value={confidenceThreshold}
                          onBlur={(event) => setConfidenceThreshold(String(normalizedConfidenceThreshold(event.currentTarget.value)))}
                          onChange={(event) => setConfidenceThreshold(event.target.value)}
                        />
                        <span>{copy.acceptConfidenceSuffix}</span>
                      </span>
                      <button
                        type="button"
                        aria-label={copy.acceptConfidenceAction}
                        title={copy.acceptConfidenceAction}
                        onClick={() => void acceptSuggestionsAboveThreshold()}
                        disabled={!thresholdAcceptCount}
                      >
                        <Check size={14} />
                      </button>
                    </div>
                  </div>
                  <button
                    className="asr-expand-toggle"
                    type="button"
                    onClick={() => setSuggestionsExpanded((current) => !current)}
                    aria-label={effectiveSuggestionsExpanded ? copy.collapseSuggestions : copy.expandSuggestions}
                    title={effectiveSuggestionsExpanded ? copy.collapseSuggestions : copy.expandSuggestions}
                  >
                    {effectiveSuggestionsExpanded ? <ChevronDown size={18} /> : <ChevronUp size={18} />}
                  </button>
                  <div className="asr-panel-actions">
                    <button
                      className="secondary-action"
                      type="button"
                      onClick={() => void acceptAllSuggestions()}
                      disabled={!counts.pending}
                    >
                      <CheckCheck size={14} />
                      {copy.acceptAllChanges}
                    </button>
                  </div>
                </div>
                <div className="asr-suggestions">
                  {reviewSuggestions.map((suggestion) => {
                    const context = asrSuggestionContext(reviewTranscript, suggestion);
                    const tooltip = asrSuggestionTitle(suggestion, copy);
                    return (
                      <article
                        className={`asr-suggestion ${suggestion.status} ${suggestion.id === activeSuggestion?.id ? "active" : ""}`}
                        data-asr-suggestion-id={suggestion.id}
                        key={suggestion.id}
                      >
                        <div className="asr-suggestion-meta">
                          <button
                            className="asr-jump-link"
                            type="button"
                            onClick={() => focusSuggestionInPreview(suggestion)}
                          >
                            {formatTime(suggestion.start)}
                          </button>
                          <span>{copy.confidence} {Math.round(suggestion.confidence * 100)}%</span>
                          <span>{suggestion.source === "search" ? copy.searchCalibration : copy.modelCalibration}</span>
                          {!context.originalMatched ? <span className="warning">{copy.originalSpanNotFound}</span> : null}
                          <span className="asr-suggestion-detail">
                            {copy.suggestionDetail}
                          </span>
                        </div>
                        <div className="asr-diff contextual">
                          <div>
                            <small>{copy.originalText}</small>
                            <HighlightedSuggestionText
                              text={context.originalLine}
                              highlight={suggestion.original_text}
                              variant="original"
                              tooltip={tooltip}
                              suggestionId={suggestion.id}
                              onMarkerEnter={showSuggestionHover}
                              onMarkerLeave={scheduleHoverClose}
                            />
                            {!context.originalMatched ? <em>{copy.candidateSpan}: {suggestion.original_text}</em> : null}
                          </div>
                          <div>
                            <small>{copy.correctedText}</small>
                            <HighlightedSuggestionText
                              text={context.correctedLine}
                              highlight={suggestion.corrected_text}
                              variant="corrected"
                              tooltip={tooltip}
                              suggestionId={suggestion.id}
                              onMarkerEnter={showSuggestionHover}
                              onMarkerLeave={scheduleHoverClose}
                            />
                          </div>
                        </div>
                        <div className="asr-suggestion-note">
                          <p><strong>{copy.reason}</strong>{suggestion.reason}</p>
                          {suggestion.evidence ? <p><strong>{copy.evidence}</strong>{suggestion.evidence}</p> : null}
                        </div>
                        <div className="asr-suggestion-actions">
                          <button
                            type="button"
                            onClick={() => void acceptSuggestion(suggestion.id)}
                            disabled={suggestion.status !== "pending"}
                            title={suggestion.id === activeSuggestion?.id ? `${copy.acceptCurrentSuggestionShortcut} (Enter)` : copy.acceptChange}
                          >
                            <Check size={14} />
                            {copy.acceptChange}
                          </button>
                          <button type="button" onClick={() => rejectSuggestion(suggestion.id)} disabled={suggestion.status !== "pending"}>
                            <X size={14} />
                            {copy.rejectChange}
                          </button>
                        </div>
                      </article>
                    );
                  })}
                </div>
              </section>
            ) : null}
          </aside>
        </div>
      )}
      {hoverCard && hoverSuggestion && hoverSuggestion.status === "pending" ? (
        <div
          className="asr-hover-card"
          style={{ left: hoverCard.left, top: hoverCard.top }}
          onMouseEnter={clearHoverHideTimer}
          onMouseLeave={scheduleHoverClose}
          role="dialog"
          aria-label={copy.suggestionDetail}
        >
          <div className="asr-hover-card-meta">
            <span>{formatTime(hoverSuggestion.start)}</span>
            <span>{copy.confidence} {Math.round(hoverSuggestion.confidence * 100)}%</span>
          </div>
          <p><strong>{copy.reason}</strong>{hoverSuggestion.reason}</p>
          {hoverSuggestion.evidence ? <p><strong>{copy.evidence}</strong>{hoverSuggestion.evidence}</p> : null}
          <div className="asr-hover-actions">
            <button type="button" onClick={() => acceptHoveredSuggestion(hoverSuggestion.id)}>
              <Check size={13} />
              {copy.acceptChange}
            </button>
            <button type="button" onClick={() => rejectHoveredSuggestion(hoverSuggestion.id)}>
              <X size={13} />
              {copy.rejectChange}
            </button>
          </div>
        </div>
      ) : null}
    </section>
  );
}

function HighlightedSuggestionText({
  text,
  highlight,
  variant,
  tooltip,
  suggestionId,
  onMarkerEnter,
  onMarkerLeave,
}: {
  text: string;
  highlight: string;
  variant: "original" | "corrected";
  tooltip?: string;
  suggestionId?: string;
  onMarkerEnter?: (suggestionId: string, event: ReactMouseEvent<HTMLElement>) => void;
  onMarkerLeave?: () => void;
}) {
  const index = highlight ? text.indexOf(highlight) : -1;
  if (index < 0) {
    return <span className="asr-diff-text">{text}</span>;
  }
  return (
    <span className="asr-diff-text">
      {text.slice(0, index)}
      <mark
        className={`asr-highlight ${variant}`}
        data-tooltip={tooltip}
        onMouseEnter={(event) => {
          if (suggestionId) onMarkerEnter?.(suggestionId, event);
        }}
        onMouseLeave={onMarkerLeave}
      >
        {highlight}
      </mark>
      {text.slice(index + highlight.length)}
    </span>
  );
}

function AsrSourceEditor({
  refObject,
  value,
  highlights,
  activeSuggestionId,
  suggestionById,
  copy,
  onChange,
  onScroll,
  onMarkerEnter,
  onMarkerLeave,
}: {
  refObject: MutableRefObject<HTMLTextAreaElement | null>;
  value: string;
  highlights: AsrEditorHighlightRange[];
  activeSuggestionId?: string;
  suggestionById?: Map<string, AsrCorrectionSuggestion>;
  copy?: (typeof COPY)[UiLanguage];
  onChange: (value: string) => void;
  onScroll?: (scroll: { left: number; top: number }) => void;
  onMarkerEnter?: (suggestionId: string, event: ReactMouseEvent<HTMLElement>) => void;
  onMarkerLeave?: () => void;
}) {
  const [scroll, setScroll] = useState({ left: 0, top: 0 });
  const renderOptions = {
    activeSuggestionId,
    suggestionById,
    copy,
    onMarkerEnter,
    onMarkerLeave,
    onMarkerMouseDown: (range: AsrEditorHighlightRange, event: ReactMouseEvent<HTMLElement>) => {
      event.preventDefault();
      refObject.current?.focus();
      refObject.current?.setSelectionRange(range.start, range.end);
    },
  };
  return (
    <div className="asr-editor-shell">
      <div className="asr-editor-backdrop" aria-hidden="true">
        <pre style={{ transform: `translate(${-scroll.left}px, ${-scroll.top}px)` }}>
          {renderAsrEditorText(value, highlights, renderOptions)}
        </pre>
      </div>
      <textarea
        ref={refObject}
        className="asr-editor"
        value={value}
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
        onScroll={(event) => {
          const nextScroll = {
            left: event.currentTarget.scrollLeft,
            top: event.currentTarget.scrollTop,
          };
          setScroll(nextScroll);
          onScroll?.(nextScroll);
        }}
      />
      {onMarkerEnter ? (
        <div className="asr-editor-hover-layer" aria-hidden="true">
          <pre style={{ transform: `translate(${-scroll.left}px, ${-scroll.top}px)` }}>
            {renderAsrEditorText(value, highlights, renderOptions)}
          </pre>
        </div>
      ) : null}
    </div>
  );
}

function renderAsrEditorText(
  value: string,
  highlights: AsrEditorHighlightRange[],
  options: {
    activeSuggestionId?: string;
    suggestionById?: Map<string, AsrCorrectionSuggestion>;
    copy?: (typeof COPY)[UiLanguage];
    onMarkerEnter?: (suggestionId: string, event: ReactMouseEvent<HTMLElement>) => void;
    onMarkerLeave?: () => void;
    onMarkerMouseDown?: (range: AsrEditorHighlightRange, event: ReactMouseEvent<HTMLElement>) => void;
  } = {},
): ReactNode[] {
  const nodes: ReactNode[] = [];
  let cursor = 0;
  for (const range of highlights) {
    if (range.start < cursor) continue;
    if (range.start > cursor) {
      nodes.push(value.slice(cursor, range.start));
    }
    const suggestion = options.suggestionById?.get(range.id);
    const tooltip = suggestion && options.copy ? asrSuggestionTitle(suggestion, options.copy) : undefined;
    nodes.push(
      <mark
        className={`asr-editor-mark ${range.variant} ${range.status} ${
          range.id === options.activeSuggestionId ? "active" : ""
        }`}
        data-tooltip={tooltip}
        data-asr-marker-id={range.id}
        data-asr-marker-variant={range.variant}
        key={`${range.id}-${range.start}`}
        onMouseEnter={(event) => options.onMarkerEnter?.(range.id, event)}
        onMouseLeave={options.onMarkerLeave}
        onMouseDown={(event) => options.onMarkerMouseDown?.(range, event)}
      >
        {value.slice(range.start, range.end)}
      </mark>,
    );
    cursor = range.end;
  }
  nodes.push(value.slice(cursor) || " ");
  return nodes;
}

function asrSuggestionTitle(suggestion: AsrCorrectionSuggestion, copy: (typeof COPY)[UiLanguage]): string {
  const lines = [`${copy.reason}: ${suggestion.reason || ""}`];
  if (suggestion.evidence) {
    lines.push(`${copy.evidence}: ${suggestion.evidence}`);
  }
  return lines.join("\n");
}

function findAsrEditorMarker(
  scope: "source" | "preview",
  suggestionId: string,
  variant: "original" | "corrected",
): HTMLElement | null {
  const escapedId = typeof CSS !== "undefined" && CSS.escape ? CSS.escape(suggestionId) : suggestionId;
  return document.querySelector<HTMLElement>(
    `.asr-transcript-pane.${scope} .asr-editor-backdrop [data-asr-marker-id="${escapedId}"][data-asr-marker-variant="${variant}"]`,
  );
}

function asrReviewShortcutAllowed(target: EventTarget | null, previewEditor: HTMLTextAreaElement | null, key: string): boolean {
  const element = target instanceof HTMLElement ? target : document.activeElement;
  if (!(element instanceof HTMLElement)) return true;
  if (previewEditor && element === previewEditor) return true;
  if (element.isContentEditable) return false;
  const tagName = element.tagName.toLowerCase();
  if (tagName === "input" || tagName === "select" || tagName === "textarea") return false;
  if (key === "Enter" && element.closest("button, a, [role='button']")) return false;
  return true;
}

function draftFromModelSettings(settings: ModelSettings, preferredActiveProfileId?: string): SettingsDraft {
  const profiles =
    settings.profiles.length > 0
      ? settings.profiles.map((profile) => ({
          ...profile,
          context_window: formatNullableNumberInput(profile.context_window),
          max_tokens: formatNullableNumberInput(profile.max_tokens),
          api_key: maskedSecretValue(profile.api_key_preview),
        }))
      : [
          {
            id: "default",
            name: "",
            provider_type: "openai" as ModelProviderType,
            base_url: "",
            model: "",
            context_window: "",
            max_tokens: "",
            has_api_key: false,
            api_key_preview: null,
            api_key: "",
          },
        ];
  const firstId = profiles[0]?.id ?? "default";
  const activeProfileId =
    preferredActiveProfileId && profiles.some((profile) => profile.id === preferredActiveProfileId)
      ? preferredActiveProfileId
      : firstId;
  return {
    profiles,
    active_profile_id: activeProfileId,
    translation_model_id: settings.translation_model_id || firstId,
    learning_model_id: settings.learning_model_id || firstId,
    global_model_id: settings.global_model_id || firstId,
    asr_model_id: settings.asr_model_id || firstId,
    study_detail_level: settings.study_detail_level,
    task_parameters: taskParametersToDraft(settings.task_parameters),
  };
}

function modelProfileDraftToInput(profile: ModelProfileDraft): ModelProfileInput {
  return {
    id: profile.id,
    name: profile.name.trim(),
    provider_type: profile.provider_type,
    base_url: profile.base_url.trim(),
    model: profile.model.trim(),
    context_window: parsePositiveIntegerInput(profile.context_window),
    max_tokens: parsePositiveIntegerInput(profile.max_tokens),
    api_key: secretInputValue(profile.api_key, profile.api_key_preview),
  };
}

function modelProfileDraftsToInput(profiles: ModelProfileDraft[]): ModelProfileInput[] {
  return profiles.filter((profile) => !isBlankModelProfileDraft(profile)).map(modelProfileDraftToInput);
}

function isBlankModelProfileDraft(profile: ModelProfileDraft): boolean {
  return (
    !profile.name.trim() &&
    !profile.base_url.trim() &&
    !profile.model.trim() &&
    !profile.api_key.trim() &&
    !profile.api_key_preview &&
    !profile.context_window.trim() &&
    !profile.max_tokens.trim()
  );
}

function settingsDraftToInput(draft: SettingsDraft): ModelSettingsInput {
  const profiles = modelProfileDraftsToInput(draft.profiles);
  const savedIds = new Set(profiles.map((profile) => profile.id));
  // Blank profiles are not saved (the starter one on a fresh install); a role
  // still pointing at one moves to the first profile that is saved.
  const savedRole = (id: string) => (savedIds.has(id) || !profiles.length ? id : profiles[0].id);
  return {
    profiles,
    translation_model_id: savedRole(draft.translation_model_id),
    learning_model_id: savedRole(draft.learning_model_id),
    global_model_id: savedRole(draft.global_model_id),
    asr_model_id: savedRole(draft.asr_model_id),
    study_detail_level: draft.study_detail_level,
    task_parameters: taskParameterDraftsToInput(draft.task_parameters),
  };
}

function savedProfileToInput(profile: ModelProfile): ModelProfileInput {
  return {
    id: profile.id,
    name: profile.name,
    provider_type: profile.provider_type,
    base_url: profile.base_url,
    model: profile.model,
    context_window: profile.context_window ?? null,
    max_tokens: profile.max_tokens ?? null,
  };
}

function modelSettingsToInput(settings: ModelSettings): ModelSettingsInput {
  return {
    profiles: settings.profiles.map(savedProfileToInput),
    translation_model_id: settings.translation_model_id,
    learning_model_id: settings.learning_model_id,
    global_model_id: settings.global_model_id,
    asr_model_id: settings.asr_model_id,
    study_detail_level: settings.study_detail_level,
    task_parameters: settings.task_parameters,
  };
}

function emptyTaskParameterDrafts(): Record<TaskParameterKey, TaskParameterDraft> {
  return TASK_PARAMETER_KEYS.reduce(
    (accumulator, key) => {
      accumulator[key] = { temperature: "", max_tokens: "" };
      return accumulator;
    },
    {} as Record<TaskParameterKey, TaskParameterDraft>,
  );
}

function taskParametersToDraft(
  taskParameters: Partial<Record<TaskParameterKey, TaskParameterOverride>> | undefined,
): Record<TaskParameterKey, TaskParameterDraft> {
  const draft = emptyTaskParameterDrafts();
  TASK_PARAMETER_KEYS.forEach((key) => {
    const parameter = taskParameters?.[key];
    draft[key] = {
      temperature: formatNullableNumberInput(parameter?.temperature ?? null),
      max_tokens: formatNullableNumberInput(parameter?.max_tokens ?? null),
    };
  });
  return draft;
}

function taskParameterDraftsToInput(
  drafts: Record<TaskParameterKey, TaskParameterDraft>,
): Partial<Record<TaskParameterKey, TaskParameterOverride>> {
  return TASK_PARAMETER_KEYS.reduce(
    (accumulator, key) => {
      const temperature = parseNullableNumberInput(drafts[key].temperature);
      const maxTokens = parsePositiveIntegerInput(drafts[key].max_tokens);
      if (temperature !== null || maxTokens !== null) {
        accumulator[key] = {
          temperature,
          max_tokens: maxTokens,
        };
      }
      return accumulator;
    },
    {} as Partial<Record<TaskParameterKey, TaskParameterOverride>>,
  );
}

function taskParameterLabel(key: TaskParameterKey, copy: (typeof COPY)[UiLanguage]): string {
  return {
    title_translation: copy.titleTranslationTask,
    subtitle_translation: copy.subtitleTranslationTask,
    asr_correction: copy.asrCorrectionTask,
    semantic_segmentation: copy.semanticSegmentationTask,
    guide: copy.guideTask,
    outline: copy.outlineTask,
    interpretation: copy.interpretationTask,
    high_fidelity: copy.highFidelityTask,
  }[key];
}

function SettingsModal({
  scope = "workspace",
  copy,
  draft,
  onlineAsrDraft,
  asrCacheSettings,
  modelSettings,
  busy,
  asrCacheBusy,
  message,
  roleBusy,
  roleMessage,
  onClose,
  onAddProfile,
  onDraftChange,
  onOnlineAsrDraftChange,
  onOnlineAsrProviderChange,
  onAsrCacheAutoCleanupChange,
  onAsrCacheCleanup,
  onRoleChange,
  onSave,
}: {
  scope?: "workspace" | "asr";
  copy: (typeof COPY)[UiLanguage];
  draft: SettingsDraft;
  onlineAsrDraft: OnlineAsrDraft;
  asrCacheSettings: AsrCacheSettings | null;
  modelSettings: ModelSettings | null;
  busy: boolean;
  asrCacheBusy: boolean;
  message: string | null;
  roleBusy: boolean;
  roleMessage: string | null;
  onClose: () => void;
  onAddProfile: () => void;
  onDraftChange: (draft: SettingsDraft) => void;
  onOnlineAsrDraftChange: (draft: OnlineAsrDraft) => void;
  onOnlineAsrProviderChange: (provider: OnlineAsrProvider) => void;
  onAsrCacheAutoCleanupChange: (enabled: boolean) => void;
  onAsrCacheCleanup: () => void;
  onRoleChange: (role: ModelRoleKey, profileId: string) => void;
  onSave: () => void;
}) {
  const isAsrScope = scope === "asr";
  const selectedProfile = draft.profiles.find((profile) => profile.id === draft.active_profile_id) ?? draft.profiles[0];
  const [modelOptions, setModelOptions] = useState<string[]>([]);
  const [modelsBusy, setModelsBusy] = useState(false);
  const [modelsMessage, setModelsMessage] = useState<string | null>(null);
  const [onlineAsrOpen, setOnlineAsrOpen] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const roleProfiles = modelSettings?.profiles.length ? modelSettings.profiles : draft.profiles;
  const roleProfileIds = useMemo(() => new Set(roleProfiles.map((profile) => profile.id)), [roleProfiles]);
  const profileOptions = draft.profiles.map((profile) => (
    <option value={profile.id} key={profile.id}>
      {profile.name || profile.model || copy.unnamedModelProfile}
    </option>
  ));
  const roleProfileOptions = roleProfiles.map((profile) => (
    <option value={profile.id} key={profile.id}>
      {profile.name || profile.model || copy.unnamedModelProfile}
    </option>
  ));
  const filteredModelOptions = useMemo(() => {
    const query = (selectedProfile?.model ?? "").trim().toLowerCase();
    const candidates = query
      ? modelOptions.filter((model) => model.toLowerCase().includes(query))
      : modelOptions;
    return candidates.slice(0, 10);
  }, [modelOptions, selectedProfile?.model]);

  useEffect(() => {
    setModelOptions([]);
    setModelsMessage(null);
  }, [selectedProfile?.id]);

  function updateSelectedProfile(update: Partial<ModelProfileDraft>) {
    if (!selectedProfile) return;
    onDraftChange({
      ...draft,
      profiles: draft.profiles.map((profile) =>
        profile.id === selectedProfile.id ? { ...profile, ...update } : profile,
      ),
    });
  }

  function updateTaskParameter(key: TaskParameterKey, field: keyof TaskParameterDraft, value: string) {
    onDraftChange({
      ...draft,
      task_parameters: {
        ...draft.task_parameters,
        [key]: {
          ...draft.task_parameters[key],
          [field]: value,
        },
      },
    });
  }

  function updateOnlineAsrDraft(update: Partial<OnlineAsrDraft>) {
    onOnlineAsrDraftChange({ ...onlineAsrDraft, ...update });
  }

  function updateProviderType(providerType: ModelProviderType) {
    if (!selectedProfile || selectedProfile.provider_type === providerType) return;
    setModelOptions([]);
    setModelsMessage(null);
    updateSelectedProfile({ provider_type: providerType });
  }

  function setRole(role: ModelRoleKey, id: string) {
    onRoleChange(role, id);
  }

  function roleValue(role: ModelRoleKey): string {
    return roleProfileIds.has(draft[role]) ? draft[role] : (roleProfiles[0]?.id ?? "");
  }

  async function handleFetchModels() {
    if (!selectedProfile?.base_url.trim()) return;
    setModelsBusy(true);
    setModelsMessage(null);
    try {
      const payload = await listAvailableModels({
        provider_type: selectedProfile.provider_type ?? "openai",
        base_url: selectedProfile.base_url,
        api_key: secretInputValue(selectedProfile.api_key, selectedProfile.api_key_preview),
        profile_id: selectedProfile.id,
      });
      setModelOptions(payload.models);
      setModelsMessage(payload.models.length ? null : copy.noModelCandidates);
    } catch (err) {
      setModelsMessage(`${copy.modelFetchFailed}: ${errorMessage(err, copy.unknownError)}`);
    } finally {
      setModelsBusy(false);
    }
  }

  const configuredCount = modelSettings?.profiles.filter((profile) => profile.has_api_key).length ?? 0;
  const baseUrlPlaceholder =
    selectedProfile?.provider_type === "anthropic" ? "https://api.anthropic.com/v1" : "https://api.openai.com/v1";
  const taskParameterKeys: TaskParameterKey[] = isAsrScope ? ["asr_correction"] : TASK_PARAMETER_KEYS;

  return (
    <div className="modal-backdrop" role="presentation">
      <section className="settings-modal" role="dialog" aria-modal="true" aria-labelledby="settings-title">
        <div className="modal-head">
          <div>
            <h2 id="settings-title">{isAsrScope ? copy.asrModelSettingsTitle : copy.modelSettingsTitle}</h2>
            <p>
              {configuredCount ? `${copy.modelConfigured} · ${configuredCount}` : copy.modelNotConfigured}
              {selectedProfile?.api_key_preview ? ` · ${selectedProfile.api_key_preview}` : ""}
            </p>
          </div>
          <button className="icon-only" aria-label={copy.closeSettings} onClick={onClose}>
            <X size={18} />
          </button>
        </div>
        {!isAsrScope ? (
          <div className="settings-grid">
            <label className="settings-field">
              <span>{copy.translationModel}</span>
              <select
                value={roleValue("translation_model_id")}
                disabled={roleBusy || !roleProfiles.length}
                onChange={(event) => setRole("translation_model_id", event.target.value)}
              >
                {roleProfileOptions}
              </select>
              <small>{copy.translationModelHelp}</small>
            </label>
            <label className="settings-field">
              <span>{copy.learningModel}</span>
              <select
                value={roleValue("learning_model_id")}
                disabled={roleBusy || !roleProfiles.length}
                onChange={(event) => setRole("learning_model_id", event.target.value)}
              >
                {roleProfileOptions}
              </select>
              <small>{copy.learningModelHelp}</small>
            </label>
            <label className="settings-field">
              <span>{copy.globalModel}</span>
              <select
                value={roleValue("global_model_id")}
                disabled={roleBusy || !roleProfiles.length}
                onChange={(event) => setRole("global_model_id", event.target.value)}
              >
                {roleProfileOptions}
              </select>
              <small>{copy.globalModelHelp}</small>
            </label>
          </div>
        ) : null}
        {!isAsrScope && roleMessage ? (
          <div className="settings-role-status" aria-live="polite">
            {roleBusy ? <Loader2 className="spin" size={13} /> : null}
            <span>{roleMessage}</span>
          </div>
        ) : null}
        {!isAsrScope ? (
          <div className="settings-advanced online-asr-settings">
            <button
              type="button"
              className="settings-advanced-toggle"
              aria-expanded={onlineAsrOpen}
              onClick={() => setOnlineAsrOpen((value) => !value)}
            >
              <ChevronRight size={16} className={onlineAsrOpen ? "rotate" : ""} />
              {copy.onlineAsrSettingsTitle}
            </button>
            {onlineAsrOpen ? (
              <>
                <p>{copy.onlineAsrSettingsHelp}</p>
                <div className="settings-module">
                  <div className="settings-module-head">
                    <span>{copy.onlineAsrProvider}</span>
                    <small>{copy.onlineAsrPresetHelp}</small>
                  </div>
                  <div className="settings-grid compact-settings-grid">
                    <label className="settings-field">
                      <select
                        aria-label={copy.onlineAsrProvider}
                        value={onlineAsrDraft.provider}
                        onChange={(event) => onOnlineAsrProviderChange(event.target.value as OnlineAsrProvider)}
                      >
                        <option value="none">{copy.onlineAsrProviderNone}</option>
                        <option value="openai">{copy.onlineAsrProviderOpenAI}</option>
                        <option value="groq">{copy.onlineAsrProviderGroq}</option>
                        <option value="xai">{copy.onlineAsrProviderXai}</option>
                        <option value="custom">{copy.onlineAsrProviderCustom}</option>
                      </select>
                    </label>
                    {onlineAsrDraft.provider === "custom" ? (
                      <label className="settings-field">
                        <input
                          aria-label={copy.onlineAsrCustomModel}
                          placeholder={copy.onlineAsrCustomModel}
                          value={onlineAsrDraft.custom_model}
                          onChange={(event) => updateOnlineAsrDraft({ custom_model: event.target.value })}
                        />
                      </label>
                    ) : null}
                  </div>
                  {onlineAsrDraft.provider === "custom" ? (
                    <label className="settings-field">
                      <span>{copy.onlineAsrCustomBaseUrl}</span>
                      <input
                        value={onlineAsrDraft.custom_base_url}
                        onChange={(event) => updateOnlineAsrDraft({ custom_base_url: event.target.value })}
                        placeholder="https://api.example.com/v1/audio/transcriptions"
                      />
                      <small>{copy.onlineAsrCustomHelp}</small>
                    </label>
                  ) : null}
                </div>
                {onlineAsrDraft.provider !== "none" ? (
                  <label className="settings-field">
                    <span>{copy.onlineAsrApiKey}</span>
                    <input
                      aria-label={copy.onlineAsrApiKey}
                      autoComplete="off"
                      value={onlineAsrApiKeyValue(onlineAsrDraft)}
                      onChange={(event) =>
                        updateOnlineAsrDraft(onlineAsrApiKeyUpdate(onlineAsrDraft.provider, event.target.value))
                      }
                    />
                    <small>{copy.onlineAsrProviderHelp}</small>
                  </label>
                ) : null}
                <div className="settings-module">
                  <div className="settings-module-head">
                    <span>{copy.asrCacheCleanupTitle}</span>
                  </div>
                  <div className="asr-cache-controls">
                    <label className="settings-checkbox-field">
                      <input
                        type="checkbox"
                        checked={asrCacheSettings?.auto_cleanup_enabled ?? true}
                        disabled={asrCacheBusy}
                        onChange={(event) => onAsrCacheAutoCleanupChange(event.currentTarget.checked)}
                      />
                      <span>{copy.asrCacheAutoCleanup}</span>
                    </label>
                    <button
                      type="button"
                      className="secondary-action compact-action"
                      disabled={asrCacheBusy}
                      onClick={onAsrCacheCleanup}
                    >
                      {asrCacheBusy ? <Loader2 className="spin" size={13} /> : <Trash2 size={13} />}
                      {copy.asrCacheCleanupNow}
                    </button>
                  </div>
                </div>
              </>
            ) : null}
          </div>
        ) : null}
        <div className="settings-subhead">
          <span>{isAsrScope ? copy.asrModelProfileLibrary : copy.modelProfileLibrary}</span>
          <button type="button" className="secondary-action" onClick={onAddProfile}>
            {copy.addModelProfile}
          </button>
        </div>
        <label className="settings-field">
          <span>{copy.activeModelProfile}</span>
          <select
            value={selectedProfile?.id ?? ""}
            onChange={(event) => onDraftChange({ ...draft, active_profile_id: event.target.value })}
          >
            {profileOptions}
          </select>
        </label>
        <label className="settings-field">
          <span>{copy.providerType}</span>
          <select
            value={selectedProfile?.provider_type ?? "openai"}
            onChange={(event) => updateProviderType(event.target.value as ModelProviderType)}
          >
            <option value="openai">{copy.providerOpenAI}</option>
            <option value="anthropic">{copy.providerAnthropic}</option>
          </select>
        </label>
        <label className="settings-field">
          <span>{copy.profileName}</span>
          <input
            value={selectedProfile?.name ?? ""}
            onChange={(event) => updateSelectedProfile({ name: event.target.value })}
          />
        </label>
        <label className="settings-field">
          <span>{copy.modelBaseUrl}</span>
          <input
            value={selectedProfile?.base_url ?? ""}
            onChange={(event) => updateSelectedProfile({ base_url: event.target.value })}
            placeholder={baseUrlPlaceholder}
          />
        </label>
        <label className="settings-field">
          <span>{copy.modelApiKey}</span>
          <input
            autoComplete="off"
            value={selectedProfile?.api_key ?? ""}
            onChange={(event) => updateSelectedProfile({ api_key: event.target.value })}
          />
        </label>
        <label className="settings-field">
          <span>{copy.modelName}</span>
          <input
            list="course-navigator-model-options"
            value={selectedProfile?.model ?? ""}
            onChange={(event) => updateSelectedProfile({ model: event.target.value })}
          />
          <datalist id="course-navigator-model-options">
            {modelOptions.map((model) => (
              <option value={model} key={model} />
            ))}
          </datalist>
        </label>
        <div className="settings-fetch-row">
          <button type="button" className="secondary-action" onClick={handleFetchModels} disabled={modelsBusy || !selectedProfile?.base_url.trim()}>
            {modelsBusy ? <Loader2 className="spin" size={14} /> : null}
            {modelsBusy ? copy.fetchingModels : copy.fetchModels}
          </button>
          {modelsMessage ? <span>{modelsMessage}</span> : null}
        </div>
        {filteredModelOptions.length ? (
          <div className="model-candidates" aria-label={copy.modelName}>
            {filteredModelOptions.map((model) => (
              <button type="button" key={model} onClick={() => updateSelectedProfile({ model })}>
                {model}
              </button>
            ))}
          </div>
        ) : null}
        <div className="settings-advanced">
          <button
            type="button"
            className="settings-advanced-toggle"
            aria-expanded={advancedOpen}
            onClick={() => setAdvancedOpen((value) => !value)}
          >
            <ChevronRight size={16} className={advancedOpen ? "rotate" : ""} />
            {copy.advancedModelSettings}
          </button>
          {advancedOpen ? (
            <>
              <p>{copy.advancedModelSettingsHelp}</p>
              <h3 className="settings-mini-title">{copy.modelCapabilitySettings}</h3>
              <div className="settings-grid compact-settings-grid">
                <label className="settings-field">
                  <span>{copy.contextWindow}</span>
                  <input
                    inputMode="numeric"
                    value={selectedProfile?.context_window ?? ""}
                    onChange={(event) => updateSelectedProfile({ context_window: event.target.value })}
                  />
                </label>
                <label className="settings-field">
                  <span>{copy.maxTokens}</span>
                  <input
                    inputMode="numeric"
                    value={selectedProfile?.max_tokens ?? ""}
                    onChange={(event) => updateSelectedProfile({ max_tokens: event.target.value })}
                  />
                </label>
              </div>
              <div className="task-parameters-head">
                <h3 className="settings-mini-title">{copy.taskStrategySettings}</h3>
                <p>{copy.taskStrategyHelp}</p>
              </div>
              <div className="task-parameter-grid">
                <div className="task-parameter-grid-head" aria-hidden="true">
                  <span />
                  <span>Temperature</span>
                  <span>{copy.taskMaxTokens}</span>
                </div>
                {taskParameterKeys.map((key) => {
                  const label = taskParameterLabel(key, copy);
                  return (
                    <div className="task-parameter-row" key={key}>
                      <span>{label}</span>
                      <input
                        aria-label={`${label} Temperature`}
                        inputMode="decimal"
                        value={draft.task_parameters[key].temperature}
                        onChange={(event) => updateTaskParameter(key, "temperature", event.target.value)}
                      />
                      <input
                        aria-label={`${label} ${copy.taskMaxTokens}`}
                        inputMode="numeric"
                        value={draft.task_parameters[key].max_tokens}
                        onChange={(event) => updateTaskParameter(key, "max_tokens", event.target.value)}
                      />
                    </div>
                  );
                })}
              </div>
            </>
          ) : null}
        </div>
        <div className="modal-actions">
          {message ? <span>{message}</span> : null}
          <button onClick={onSave} disabled={busy}>
            {busy ? <Loader2 className="spin" size={15} /> : null}
            {isAsrScope ? copy.saveAsrSettings : copy.saveSettings}
          </button>
        </div>
      </section>
    </div>
  );
}

function Player({
  item,
  seekTime,
  seekRequestId,
  sourceMode,
  onProgress,
  copy,
  translatedTranscript,
  textDisplayMode,
  captionPlacement,
  fullscreenRequestId,
  allowBilibiliEmbed,
  onForceBilibiliEmbed,
}: {
  item: CourseItem | null;
  seekTime: number;
  seekRequestId: number;
  sourceMode: SourceMode;
  onProgress: (seconds: number) => void;
  copy: (typeof COPY)[UiLanguage];
  translatedTranscript: TranscriptSegment[];
  textDisplayMode: CaptionDisplayMode;
  captionPlacement: CaptionPlacement;
  fullscreenRequestId: number;
  allowBilibiliEmbed: boolean;
  onForceBilibiliEmbed: (itemId: string) => void;
}) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const shellRef = useRef<HTMLDivElement | null>(null);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const youtubePlayerRef = useRef<YouTubePlayer | null>(null);
  const fullscreenHintTimerRef = useRef<number | undefined>(undefined);
  const pendingSeekTimeRef = useRef(0);
  const [localTime, setLocalTime] = useState(0);
  const [embedTime, setEmbedTime] = useState(0);
  const [isShellFullscreen, setIsShellFullscreen] = useState(false);
  const [showFullscreenHint, setShowFullscreenHint] = useState(false);
  const [nativeCaptionTrackUrl, setNativeCaptionTrackUrl] = useState<string | null>(null);
  const lastFullscreenRequestRef = useRef(fullscreenRequestId);
  const youtubeId = item ? getYouTubeVideoId(item.source_url) : null;
  const bilibiliId = useMemo(() => (item ? itemBilibiliVideoId(item) : null), [item]);
  const streamUrl = item?.metadata?.stream_url ?? null;
  const nativeVideoSrc =
    sourceMode === "local" && item?.local_video_path
      ? itemVideoPath(item.id)
      : sourceMode === "embed" && !youtubeId && !bilibiliId && streamUrl
        ? streamUrl
        : null;
  const youtubeEmbedSrc = useMemo(() => {
    if (!youtubeId) return null;
    const params = new URLSearchParams({
      enablejsapi: "1",
      origin: window.location.origin,
      rel: "0",
      modestbranding: "1",
      playsinline: "1",
      cc_load_policy: "0",
      fs: "0",
      iv_load_policy: "3",
    });
    return `https://www.youtube.com/embed/${youtubeId}?${params.toString()}`;
  }, [youtubeId]);
  const bilibiliEmbedSrc = useMemo(() => {
    if (!bilibiliId || !allowBilibiliEmbed) return null;
    const nextTime = Math.max(0, Math.floor(seekTime));
    const params = new URLSearchParams({
      bvid: bilibiliId,
      autoplay: nextTime > 0 ? "1" : "0",
      high_quality: "1",
      quality: "120",
      as_wide: "1",
      isOutside: "true",
      danmaku: "0",
    });
    if (nextTime > 0) {
      params.set("t", String(nextTime));
    }
    return `https://player.bilibili.com/player.html?${params.toString()}`;
  }, [allowBilibiliEmbed, bilibiliId, seekTime]);
  const nativeCaptionSegments = useMemo(() => {
    if (!item || !nativeVideoSrc || textDisplayMode === "hidden") return [];
    const translations = alignTranscriptTranslations(item.transcript, translatedTranscript);
    return item.transcript
      .map((segment, index) => {
        const translated = translations[index];
        return {
          start: segment.start,
          end: segment.end,
          text: composeSegmentLines(segment, translated, textDisplayMode)
            .map((line) => line.text)
            .join("\n"),
        };
      })
      .filter((segment) => segment.text.trim().length > 0);
  }, [item, nativeVideoSrc, textDisplayMode, translatedTranscript]);

  useEffect(() => {
    if (!nativeCaptionSegments.length) {
      setNativeCaptionTrackUrl(null);
      return undefined;
    }
    const url = URL.createObjectURL(new Blob([buildWebVttTrack(nativeCaptionSegments)], { type: "text/vtt" }));
    setNativeCaptionTrackUrl(url);
    return () => {
      URL.revokeObjectURL(url);
    };
  }, [nativeCaptionSegments]);

  useEffect(() => {
    if (nativeVideoSrc && videoRef.current) {
      videoRef.current.currentTime = seekTime;
      setLocalTime(seekTime);
      if (seekTime > 0) {
        void videoRef.current.play().catch(() => undefined);
      }
    }
  }, [nativeVideoSrc, seekTime, seekRequestId]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return undefined;
    const syncNativeTrackMode = () => {
      const shouldShowNativeTrack = Boolean(nativeCaptionTrackUrl && document.fullscreenElement === video);
      for (const track of Array.from(video.textTracks)) {
        track.mode = shouldShowNativeTrack ? "showing" : "disabled";
      }
    };
    syncNativeTrackMode();
    document.addEventListener("fullscreenchange", syncNativeTrackMode);
    video.addEventListener("loadedmetadata", syncNativeTrackMode);
    return () => {
      document.removeEventListener("fullscreenchange", syncNativeTrackMode);
      video.removeEventListener("loadedmetadata", syncNativeTrackMode);
    };
  }, [nativeCaptionTrackUrl]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video || !nativeVideoSrc || !nativeVideoSrc.includes(".m3u8")) return;
    if (video.canPlayType("application/vnd.apple.mpegurl")) {
      video.src = nativeVideoSrc;
      return;
    }
    let cancelled = false;
    let hls: { destroy: () => void } | null = null;
    void import("hls.js").then(({ default: Hls }) => {
      if (cancelled || !Hls.isSupported()) return;
      const instance = new Hls();
      instance.loadSource(nativeVideoSrc);
      instance.attachMedia(video);
      hls = instance;
    });
    return () => {
      cancelled = true;
      hls?.destroy();
    };
  }, [nativeVideoSrc]);

  useEffect(() => {
    if (sourceMode !== "embed") return;
    const nextTime = Math.max(0, seekTime);
    pendingSeekTimeRef.current = nextTime;
    setEmbedTime(nextTime);
    const player = youtubePlayerRef.current;
    if (player?.seekTo) {
      player.seekTo(nextTime, true);
      if (nextTime > 0) {
        player.playVideo?.();
      }
    }
  }, [bilibiliEmbedSrc, seekTime, seekRequestId, sourceMode, youtubeEmbedSrc]);

  useEffect(() => {
    if (sourceMode !== "embed" || !youtubeEmbedSrc || !iframeRef.current) return;

    let cancelled = false;
    let poller: number | undefined;
    youtubePlayerRef.current = null;

    void loadYouTubeIframeApi().then(() => {
      if (cancelled || !iframeRef.current || !window.YT?.Player) return;
      let player: YouTubePlayer | null = null;
      player = new window.YT.Player(iframeRef.current, {
        events: {
          onReady: () => {
            suppressYouTubeCaptions(player);
            const startAt = pendingSeekTimeRef.current;
            if (startAt > 0) {
              player?.seekTo?.(startAt, true);
              player?.playVideo?.();
            }
            setEmbedTime(startAt);
            poller = window.setInterval(() => {
              const seconds = safeGetYouTubeTime(player);
              if (seconds === null) return;
              setEmbedTime(seconds);
              onProgress(seconds);
            }, 250);
          },
          onStateChange: () => {
            suppressYouTubeCaptions(player);
            const seconds = safeGetYouTubeTime(player);
            if (seconds === null) return;
            setEmbedTime(seconds);
            onProgress(seconds);
          },
        },
      });
      youtubePlayerRef.current = player;
    });

    return () => {
      cancelled = true;
      if (poller) {
        window.clearInterval(poller);
      }
      youtubePlayerRef.current = null;
    };
  }, [youtubeEmbedSrc, onProgress, sourceMode]);

  useEffect(() => () => {
    if (fullscreenHintTimerRef.current) {
      window.clearTimeout(fullscreenHintTimerRef.current);
    }
  }, []);

  useEffect(() => {
    const handleFullscreenChange = () => {
      const fullscreenElement = document.fullscreenElement;
      const isFullscreen = Boolean(fullscreenElement && shellRef.current?.contains(fullscreenElement));
      setIsShellFullscreen(isFullscreen);
      if (fullscreenHintTimerRef.current) {
        window.clearTimeout(fullscreenHintTimerRef.current);
      }
      if (isFullscreen && sourceMode === "embed") {
        setShowFullscreenHint(true);
        fullscreenHintTimerRef.current = window.setTimeout(() => setShowFullscreenHint(false), 1200);
      } else {
        setShowFullscreenHint(false);
        fullscreenHintTimerRef.current = undefined;
      }
    };
    document.addEventListener("fullscreenchange", handleFullscreenChange);
    return () => {
      document.removeEventListener("fullscreenchange", handleFullscreenChange);
    };
  }, [sourceMode]);

  function toggleShellFullscreen() {
    const shell = shellRef.current;
    if (!shell) return;
    if (document.fullscreenElement && shell.contains(document.fullscreenElement)) {
      void document.exitFullscreen().catch(() => undefined);
      return;
    }
    void shell.requestFullscreen?.().catch(() => undefined);
  }

  useEffect(() => {
    if (fullscreenRequestId === lastFullscreenRequestRef.current) return;
    lastFullscreenRequestRef.current = fullscreenRequestId;
    toggleShellFullscreen();
  }, [fullscreenRequestId]);

  if (!item) {
    return (
      <div className="player-empty">
        <Play size={28} />
        <span>{copy.noVideo}</span>
      </div>
    );
  }

  if (nativeVideoSrc) {
    const showOverlay = captionPlacement === "overlay" || isShellFullscreen;
    return (
      <div className="local-player-shell" ref={shellRef}>
        <video
          ref={videoRef}
          className="player-frame"
          src={nativeVideoSrc.includes(".m3u8") ? undefined : nativeVideoSrc}
          controls
          onTimeUpdate={(event) => {
            setLocalTime(event.currentTarget.currentTime);
            onProgress(event.currentTarget.currentTime);
          }}
        >
          {nativeCaptionTrackUrl ? (
            <track key={nativeCaptionTrackUrl} kind="subtitles" src={nativeCaptionTrackUrl} label={copy.videoCaption} default />
          ) : null}
        </video>
        <button
          className="player-fullscreen-button"
          aria-label={isShellFullscreen ? copy.exitFullscreen : copy.fullscreenVideo}
          title={isShellFullscreen ? copy.exitFullscreen : copy.fullscreenVideo}
          onClick={toggleShellFullscreen}
        >
          {isShellFullscreen ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
        </button>
        {showFullscreenHint ? <div className="fullscreen-hint">{copy.fullscreenEscHint}</div> : null}
        {showOverlay ? (
          <CaptionOverlay
            sourceSegments={item.transcript}
            translatedSegments={translatedTranscript}
            currentTime={localTime}
            mode={textDisplayMode}
            copy={copy}
          />
        ) : null}
      </div>
    );
  }

  if (sourceMode === "embed" && bilibiliId && !allowBilibiliEmbed) {
    return (
      <div className="player-empty bilibili-embed-gate">
        <FileText size={28} />
        <span>{copy.bilibiliEmbedUnavailable}</span>
        <button className="force-stream-button" type="button" onClick={() => onForceBilibiliEmbed(item.id)}>
          {copy.forceStream}
        </button>
      </div>
    );
  }

  const iframeSrc = youtubeEmbedSrc ?? bilibiliEmbedSrc;
  if (iframeSrc) {
    const showOverlay = Boolean(youtubeEmbedSrc) && (captionPlacement === "overlay" || isShellFullscreen);
    return (
      <div className="player-shell" ref={shellRef}>
        <iframe
          // Bilibili seeks by reloading at a start time, so the same time again needs a fresh frame.
          key={youtubeEmbedSrc ? "youtube" : `bilibili-${seekRequestId}`}
          ref={iframeRef}
          className="player-frame"
          // YouTube requires a referring origin (error 153). Keep paths and queries private.
          referrerPolicy={youtubeEmbedSrc ? "strict-origin" : undefined}
          src={iframeSrc}
          title={item.title}
          allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share; fullscreen"
          allowFullScreen
        />
        <button
          className="player-fullscreen-button"
          aria-label={isShellFullscreen ? copy.exitFullscreen : copy.fullscreenVideo}
          title={isShellFullscreen ? copy.exitFullscreen : copy.fullscreenVideo}
          onClick={toggleShellFullscreen}
        >
          {isShellFullscreen ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
        </button>
        {showFullscreenHint ? <div className="fullscreen-hint">{copy.fullscreenEscHint}</div> : null}
        {showOverlay ? (
          <CaptionOverlay
            sourceSegments={item.transcript}
            translatedSegments={translatedTranscript}
            currentTime={embedTime}
            mode={textDisplayMode}
            copy={copy}
          />
        ) : null}
      </div>
    );
  }

  return (
    <div className="player-empty">
      <FileText size={28} />
      <span>{copy.notEmbeddable}</span>
    </div>
  );
}

function CaptionOverlay({
  sourceSegments,
  translatedSegments,
  currentTime,
  mode,
  copy,
}: {
  sourceSegments: TranscriptSegment[];
  translatedSegments: TranscriptSegment[];
  currentTime: number;
  mode: CaptionDisplayMode;
  copy: (typeof COPY)[UiLanguage];
}) {
  const source = findActiveSegment(sourceSegments, currentTime);
  const translated = findActiveSegment(translatedSegments, currentTime);
  const lines = composeSegmentLines(source, translated, mode);
  if (!lines.length) return null;
  return (
    <div className="caption-overlay">
      {lines.map((line) => (
        <span className={line.kind === "target" ? "caption-target" : "caption-source"} key={line.key}>
          {mode === "bilingual" ? <small>{line.kind === "target" ? copy.targetLabel : copy.sourceLabel}</small> : null}
          {line.text}
        </span>
      ))}
    </div>
  );
}

function VideoCaptionDock({
  copy,
  sourceSegments,
  translatedSegments,
  currentTime,
  mode,
  placement,
  captionControlsAvailable,
  onModeChange,
  onPlacementChange,
  onFullscreen,
}: {
  copy: (typeof COPY)[UiLanguage];
  sourceSegments: TranscriptSegment[];
  translatedSegments: TranscriptSegment[];
  currentTime: number;
  mode: CaptionDisplayMode;
  placement: CaptionPlacement;
  captionControlsAvailable: boolean;
  onModeChange: (value: CaptionDisplayMode) => void;
  onPlacementChange: (value: CaptionPlacement) => void;
  onFullscreen: () => void;
}) {
  const source = findActiveSegment(sourceSegments, currentTime);
  const translated = findActiveSegment(translatedSegments, currentTime);
  const lines = composeSegmentLines(source, translated, mode);
  const captionsHidden = mode === "hidden";

  return (
    <div className="video-caption-dock">
      <div className="video-caption-toolbar">
        <div className="video-caption-toolbar-controls">
          <span>{copy.videoCaption}</span>
          {captionControlsAvailable ? (
            <>
              <DisplayModeControls
                copy={copy}
                scopeLabel={copy.videoCaption}
                value={mode}
                onChange={onModeChange}
                allowHidden
              />
              <div className="caption-placement-controls" role="group" aria-label={copy.videoCaption}>
                <button
                  className={placement === "overlay" ? "mode-chip active" : "mode-chip"}
                  aria-label={copy.captionOverlay}
                  title={copy.captionOverlay}
                  onClick={() => onPlacementChange("overlay")}
                >
                  <span className="mode-glyph">浮</span>
                </button>
                <button
                  className={placement === "panel" ? "mode-chip active" : "mode-chip"}
                  aria-label={copy.captionPanel}
                  title={copy.captionPanel}
                  onClick={() => onPlacementChange("panel")}
                >
                  <span className="mode-glyph">栏</span>
                </button>
              </div>
            </>
          ) : (
            <span className="caption-dock-note">{copy.bilibiliEmbedUnavailable}</span>
          )}
          <button className="caption-fullscreen-button" type="button" onClick={onFullscreen}>
            <Maximize2 size={14} />
            <span>{copy.fullscreenVideo}</span>
          </button>
        </div>
      </div>
      {captionControlsAvailable && placement === "panel" && !captionsHidden ? (
        <div className="video-caption-panel">
          {lines.length ? (
            lines.map((line) => (
              <p className={line.kind === "target" ? "caption-panel-target" : "caption-panel-source"} key={line.key}>
                {mode === "bilingual" ? <small>{line.kind === "target" ? copy.targetLabel : copy.sourceLabel}</small> : null}
                {line.text}
              </p>
            ))
          ) : (
            <p className="empty">{copy.noTranscript}</p>
          )}
        </div>
      ) : null}
    </div>
  );
}

function Transcript({
  item,
  translatedTranscript,
  textDisplayMode,
  copy,
  currentTime,
  onSeek,
  emptyLabel,
}: {
  item: CourseItem | null;
  translatedTranscript: TranscriptSegment[];
  textDisplayMode: TextDisplayMode;
  copy: (typeof COPY)[UiLanguage];
  currentTime: number;
  onSeek: (seconds: number) => void;
  emptyLabel: string;
}) {
  const rowRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const activeIndex = item ? findActiveSegmentIndex(item.transcript, currentTime) : -1;
  // The playhead ticks several times a second; rows get only stable props so
  // each tick re-renders just the rows whose active state changes.
  const onSeekRef = useRef(onSeek);
  useEffect(() => {
    onSeekRef.current = onSeek;
  });
  const handleSeek = useCallback((seconds: number) => onSeekRef.current(seconds), []);
  const registerRow = useCallback((index: number, element: HTMLButtonElement | null) => {
    rowRefs.current[index] = element;
  }, []);
  const segments = item?.transcript;
  const translations = useMemo(
    () => segments ? alignTranscriptTranslations(segments, translatedTranscript) : [],
    [segments, translatedTranscript],
  );

  useEffect(() => {
    if (activeIndex < 0) return;
    scrollIntoViewIfPossible(rowRefs.current[activeIndex]);
  }, [activeIndex]);

  if (!item?.transcript.length) {
    return <p className="empty">{emptyLabel}</p>;
  }
  return (
    <div className="transcript-list">
      {item.transcript.map((segment, index) => (
        <TranscriptRow
          key={`${segment.start}-${index}`}
          index={index}
          segment={segment}
          translated={translations[index]}
          active={index === activeIndex}
          textDisplayMode={textDisplayMode}
          copy={copy}
          onSeek={handleSeek}
          registerRow={registerRow}
        />
      ))}
    </div>
  );
}

const TranscriptRow = memo(function TranscriptRow({
  index,
  segment,
  translated,
  active,
  textDisplayMode,
  copy,
  onSeek,
  registerRow,
}: {
  index: number;
  segment: TranscriptSegment;
  translated: TranscriptSegment | undefined;
  active: boolean;
  textDisplayMode: TextDisplayMode;
  copy: (typeof COPY)[UiLanguage];
  onSeek: (seconds: number) => void;
  registerRow: (index: number, element: HTMLButtonElement | null) => void;
}) {
  const lines = composeSegmentLines(segment, translated, textDisplayMode);
  return (
    <button
      className={active ? "transcript-row active" : "transcript-row"}
      onClick={() => onSeek(segment.start)}
      ref={(element) => registerRow(index, element)}
    >
      <time>{formatTime(segment.start)}</time>
      <span className="text-stack">
        {lines.map((line) => (
          <span className={line.kind === "target" ? "target-text" : "source-text"} key={line.key}>
            {textDisplayMode === "bilingual" ? <small>{line.kind === "target" ? copy.targetLabel : copy.sourceLabel}</small> : null}
            {line.text}
          </span>
        ))}
      </span>
    </button>
  );
});

function TimeMap({
  study,
  currentTime,
  onSeek,
  emptyLabel,
}: {
  study: StudyMaterial | null;
  currentTime: number;
  onSeek: (seconds: number) => void;
  emptyLabel: string;
}) {
  const ranges = study?.time_map ?? [];
  if (!ranges.length) {
    return <p className="empty">{emptyLabel}</p>;
  }
  return (
    <div className="time-map">
      {ranges.map((range, index) => {
        return (
          <button
            className={isTimeRangeActive(range, currentTime) ? "time-map-row active" : "time-map-row"}
            key={`${range.start}-${range.title}-${index}`}
            onClick={() => onSeek(range.start)}
          >
            <time>
              {formatTime(range.start)}-{formatTime(range.end)}
            </time>
            <span className="text-stack compact">
              <span className="target-text">{range.title}</span>
              {range.summary ? <span className="source-text">{range.summary}</span> : null}
            </span>
          </button>
        );
      })}
    </div>
  );
}

function StudyView({
  tab,
  item,
  currentTime,
  onSeek,
  copy,
  busy,
  onGenerateStudy,
}: {
  tab: AiTab;
  item: CourseItem | null;
  currentTime: number;
  onSeek: (seconds: number) => void;
  copy: (typeof COPY)[UiLanguage];
  busy: boolean;
  onGenerateStudy: () => void;
}) {
  if (!item) {
    return <p className="empty padded">{copy.selectFirst}</p>;
  }
  if (!item.transcript.length) {
    return (
      <div className="empty-state">
        <Captions size={24} />
        <p>{copy.noTranscriptForStudy}</p>
      </div>
    );
  }
  if (!hasStudyMaterial(item.study)) {
    return (
      <div className="empty-state">
        <BookOpen size={24} />
        <button
          className="study-primary-action empty-study-action"
          onClick={onGenerateStudy}
          disabled={busy || !item.transcript.length}
        >
          {copy.generateStudy}
        </button>
        <p>{copy.noStudy}</p>
      </div>
    );
  }
  const study = item.study;
  if (!study) return null;

  if (tab === "guide") {
    return (
      <div className="study-scroll">
        <section className="guide-lead">
          <h2>{study.one_line}</h2>
          {study.time_map.length ? (
            <p>{studyBlockCount(study, copy)}</p>
          ) : null}
        </section>
        {guideSections(study, copy).map((section) => <InfoList key={section.title} {...section} />)}
      </div>
    );
  }

  if (tab === "outline") {
    return <OutlineStudy copy={copy} nodes={study.outline} currentTime={currentTime} onSeek={onSeek} />;
  }

  const text = tab === "detailed" ? study.detailed_notes : study.high_fidelity_text;
  return <TextStudy text={text} timeMap={study.time_map} currentTime={currentTime} onSeek={onSeek} />;
}

function OutlineStudy({
  copy,
  nodes,
  currentTime,
  onSeek,
}: {
  copy: (typeof COPY)[UiLanguage];
  nodes: OutlineNode[];
  currentTime: number;
  onSeek: (seconds: number) => void;
}) {
  const [openIds, setOpenIds] = useState<Set<string>>(() => collectOutlineOpenIds(nodes, 2));
  const nodeRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const maxDepth = getOutlineMaxDepth(nodes);
  const activeNodeId = findVisibleActiveOutlineNodeId(nodes, currentTime, openIds);

  useEffect(() => {
    setOpenIds(collectOutlineOpenIds(nodes, 2));
  }, [nodes]);

  useEffect(() => {
    if (!activeNodeId) return;
    scrollIntoViewIfPossible(nodeRefs.current.get(activeNodeId));
  }, [activeNodeId]);

  function setDepth(depth: number) {
    setOpenIds(collectOutlineOpenIds(nodes, depth));
  }

  function toggleNode(id: string) {
    setOpenIds((current) => {
      const next = new Set(current);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  return (
    <div className="study-scroll outline-study">
      <div className="outline-controls" aria-label="大纲层级">
        <button onClick={() => setDepth(1)}>{copy.outlineLevel1}</button>
        <button onClick={() => setDepth(2)}>{copy.outlineLevel2}</button>
        {maxDepth > 2 ? (
          <button onClick={() => setDepth(Number.POSITIVE_INFINITY)}>{copy.outlineExpandAll}</button>
        ) : null}
      </div>
      {nodes.map((node) => (
        <OutlineTree
          key={node.id}
          node={node}
          onSeek={onSeek}
          openIds={openIds}
          activeNodeId={activeNodeId}
          nodeRefs={nodeRefs}
          onToggle={toggleNode}
        />
      ))}
    </div>
  );
}

function InfoList({ title, items, fallback }: { title: string; items: string[]; fallback: string }) {
  return (
    <section className="info-list">
      <h3>{title}</h3>
      {items.length ? (
        <ul>
          {items.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      ) : (
        <p>{fallback}</p>
      )}
    </section>
  );
}

function OutlineTree({
  node,
  onSeek,
  openIds,
  activeNodeId,
  nodeRefs,
  onToggle,
}: {
  node: OutlineNode;
  onSeek: (seconds: number) => void;
  openIds: Set<string>;
  activeNodeId: string | null;
  nodeRefs: MutableRefObject<Map<string, HTMLDivElement>>;
  onToggle: (id: string) => void;
}) {
  const open = openIds.has(node.id);
  const hasChildren = node.children.length > 0;
  const active = node.id === activeNodeId;
  return (
    <div
      className={active ? "outline-node active" : "outline-node"}
      ref={(element) => {
        if (element) {
          nodeRefs.current.set(node.id, element);
        } else {
          nodeRefs.current.delete(node.id);
        }
      }}
    >
      <div className="outline-head">
        {hasChildren ? (
          <button className="disclosure" onClick={() => onToggle(node.id)}>
            {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </button>
        ) : (
          <span className="disclosure-spacer" />
        )}
        <button className="outline-title" onClick={() => onSeek(node.start)}>
          <time>{formatTime(node.start)}</time>
          <span>{node.title}</span>
        </button>
      </div>
      {open ? (
        <div className="outline-body">
          <p>{node.summary}</p>
          {node.children.map((child) => (
            <OutlineTree
              key={child.id}
              node={child}
              onSeek={onSeek}
              openIds={openIds}
              activeNodeId={activeNodeId}
              nodeRefs={nodeRefs}
              onToggle={onToggle}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}

function TextStudy({ text, timeMap, currentTime, onSeek }: {
  text: string;
  timeMap: StudyMaterial["time_map"];
  currentTime: number;
  onSeek: (seconds: number) => void;
}) {
  const sections = useMemo(() => parseTextStudySections(text, timeMap), [text, timeMap]);
  const sectionRefs = useRef<Array<HTMLElement | null>>([]);
  const activeIndex = findActiveStudySectionIndex(sections, currentTime);

  useEffect(() => {
    if (activeIndex < 0) return;
    scrollIntoViewIfPossible(sectionRefs.current[activeIndex]);
  }, [activeIndex]);

  return (
    <div className="study-scroll prose">
      {sections.map((section, index) => (
        <section
          className={index === activeIndex ? "study-section active" : "study-section"}
          key={`${section.label}-${index}`}
          ref={(element) => {
            sectionRefs.current[index] = element;
          }}
        >
          {section.label ? (
            <button className="study-section-head" onClick={() => onSeek(section.seconds)}>
              <time>{section.label}</time>
              <span>{renderInlineMarkdown(section.title || "\u00a0")}</span>
            </button>
          ) : null}
          <div className="study-section-body">
            {section.body.map((line, lineIndex) => (
              <MarkdownBlock line={line} key={`${line}-${lineIndex}`} />
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}

function MarkdownBlock({ line }: { line: string }) {
  if (!line.trim()) {
    return <p className="blank-line">&nbsp;</p>;
  }
  const heading = line.match(/^ {0,3}(#{1,6})\s+(.+)$/);
  if (heading) {
    return <h3 className="md-heading">{renderInlineMarkdown(heading[2])}</h3>;
  }
  const listItem = line.match(/^\s*[-*]\s+(.+)$/);
  if (listItem) {
    return (
      <p className="md-list-item">
        <span>•</span>
        <span>{renderInlineMarkdown(listItem[1])}</span>
      </p>
    );
  }
  return <p>{renderInlineMarkdown(line)}</p>;
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const parts = text.split(/(\*\*[^*]+\*\*)/g);
  return parts.map((part, index) => {
    if (part.startsWith("**") && part.endsWith("**")) {
      return <strong key={`${part}-${index}`}>{part.slice(2, -2)}</strong>;
    }
    return <span key={`${part}-${index}`}>{part}</span>;
  });
}

function parseTextStudySections(text: string, timeMap: StudyMaterial["time_map"]) {
  const sections: Array<{ label: string; seconds: number; title: string; body: string[] }> = [];
  const lines = text.split(/\r?\n/);
  // A quoted example can start with a timestamp, too. Follow the exact ordered
  // headers supplied by the generator when they resolve the entire map. Older
  // courses with a different map still use their original timestamp headings.
  const headers = new Set<number>();
  for (const [index, line] of lines.entries()) {
    const range = timeMap[headers.size];
    if (!range) break;
    const span = formatTime(range.start) + "-" + formatTime(range.end);
    if (line === "[" + span + "] " + range.title || line === span + " " + range.title) headers.add(index);
  }
  const matched = headers.size > 0 && headers.size === timeMap.length;
  for (const [index, line] of lines.entries()) {
    const parsed = !matched || headers.has(index) ? parseTimestampLine(line) : null;
    if (parsed) {
      sections.push({ label: parsed.label, seconds: parsed.seconds, title: parsed.text, body: [] });
      continue;
    }
    if (!sections.length) {
      sections.push({ label: "", seconds: 0, title: "", body: [] });
    }
    sections[sections.length - 1].body.push(line);
  }
  return sections;
}

function findActiveStudySectionIndex(
  sections: Array<{ seconds: number }>,
  currentTime: number,
): number {
  if (!sections.length) return -1;
  for (let index = sections.length - 1; index >= 0; index -= 1) {
    const section = sections[index];
    if (currentTime >= section.seconds) {
      return index;
    }
  }
  return -1;
}

function parseTimestampLine(line: string): { label: string; seconds: number; text: string } | null {
  const bracketMatch = line.match(/^\[(\d{2}:\d{2}(?::\d{2})?)-[^\]]+\]\s*(.*)$/);
  if (bracketMatch) {
    return {
      label: bracketMatch[1],
      seconds: displayTimeToSeconds(bracketMatch[1]),
      text: bracketMatch[2],
    };
  }

  const rangeMatch = line.match(/^(\d{2}:\d{2}(?::\d{2})?)-\d{2}:\d{2}(?::\d{2})?\s+(.*)$/);
  if (rangeMatch) {
    return {
      label: rangeMatch[1],
      seconds: displayTimeToSeconds(rangeMatch[1]),
      text: rangeMatch[2],
    };
  }

  return null;
}

function displayTimeToSeconds(value: string): number {
  const parts = value.split(":").map((part) => Number.parseInt(part, 10));
  if (parts.length === 3) {
    return parts[0] * 3600 + parts[1] * 60 + parts[2];
  }
  return parts[0] * 60 + parts[1];
}

function maskedSecretValue(preview: string | null | undefined): string {
  return preview ?? "";
}

function secretInputValue(value: string, preview: string | null | undefined): string | undefined {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  return preview && trimmed === preview.trim() ? undefined : trimmed;
}

function draftFromOnlineAsrSettings(settings: OnlineAsrSettings): OnlineAsrDraft {
  return {
    provider: settings.provider,
    openai_api_key: maskedSecretValue(settings.openai.api_key_preview),
    openai_api_key_preview: settings.openai.api_key_preview,
    groq_api_key: maskedSecretValue(settings.groq.api_key_preview),
    groq_api_key_preview: settings.groq.api_key_preview,
    xai_api_key: maskedSecretValue(settings.xai.api_key_preview),
    xai_api_key_preview: settings.xai.api_key_preview,
    custom_base_url: settings.custom.base_url ?? "",
    custom_model: settings.custom.model ?? "",
    custom_api_key: maskedSecretValue(settings.custom.api_key_preview),
    custom_api_key_preview: settings.custom.api_key_preview,
  };
}

function onlineAsrDraftToInput(draft: OnlineAsrDraft): OnlineAsrSettingsInput {
  const openaiApiKey = secretInputValue(draft.openai_api_key, draft.openai_api_key_preview);
  const groqApiKey = secretInputValue(draft.groq_api_key, draft.groq_api_key_preview);
  const xaiApiKey = secretInputValue(draft.xai_api_key, draft.xai_api_key_preview);
  const customApiKey = secretInputValue(draft.custom_api_key, draft.custom_api_key_preview);
  return {
    provider: draft.provider,
    openai: openaiApiKey ? { api_key: openaiApiKey } : {},
    groq: groqApiKey ? { api_key: groqApiKey } : {},
    xai: xaiApiKey ? { api_key: xaiApiKey } : {},
    custom: {
      base_url: draft.custom_base_url.trim() || null,
      model: draft.custom_model.trim() || null,
      ...(customApiKey ? { api_key: customApiKey } : {}),
    },
  };
}

function onlineAsrApiKeyValue(draft: OnlineAsrDraft): string {
  return {
    none: "",
    openai: draft.openai_api_key,
    groq: draft.groq_api_key,
    xai: draft.xai_api_key,
    custom: draft.custom_api_key,
  }[draft.provider];
}

function onlineAsrApiKeyUpdate(provider: OnlineAsrProvider, value: string): Partial<OnlineAsrDraft> {
  return {
    none: {},
    openai: { openai_api_key: value },
    groq: { groq_api_key: value },
    xai: { xai_api_key: value },
    custom: { custom_api_key: value },
  }[provider];
}

function searchDraftToConfig(draft: AsrSearchDraft): AsrCorrectionSearchConfig {
  const apiKey = secretInputValue(draft.api_key, draft.api_key_preview);
  return {
    enabled: draft.enabled,
    provider: draft.provider,
    api_key: apiKey,
    base_url: draft.base_url.trim() || undefined,
    result_limit: parsePositiveIntegerInput(draft.result_limit) ?? 5,
  };
}

function settingsToSearchDraft(settings: AsrSearchSettings): AsrSearchDraft {
  const service = settings[settings.provider];
  return {
    enabled: settings.enabled,
    provider: settings.provider,
    api_key: maskedSecretValue(service.api_key_preview),
    api_key_preview: service.api_key_preview,
    base_url: settings.provider === "firecrawl" ? settings.firecrawl.base_url ?? "" : "",
    result_limit: String(settings.result_limit || 5),
    min_confidence: String(settings.min_confidence ?? DEFAULT_ASR_MIN_CONFIDENCE),
  };
}

function searchDraftToSettingsInput(draft: AsrSearchDraft): AsrSearchSettingsInput {
  const resultLimit = parsePositiveIntegerInput(draft.result_limit) ?? 5;
  const apiKey = secretInputValue(draft.api_key, draft.api_key_preview);
  const input: AsrSearchSettingsInput = {
    enabled: draft.enabled,
    provider: draft.provider,
    result_limit: resultLimit,
    min_confidence: normalizedMinConfidence(draft.min_confidence),
  };
  if (draft.provider === "firecrawl") {
    input.firecrawl = {
      base_url: draft.base_url.trim() || null,
      ...(apiKey ? { api_key: apiKey } : {}),
    };
  } else if (apiKey) {
    input.tavily = { api_key: apiKey };
  }
  return input;
}

function suggestionCounts(suggestions: AsrCorrectionSuggestion[]): Record<"pending" | "accepted" | "rejected", number> {
  return suggestions.reduce(
    (counts, suggestion) => {
      counts[suggestion.status] += 1;
      return counts;
    },
    { pending: 0, accepted: 0, rejected: 0 },
  );
}

function isPreviewItem(item: CourseItem | CourseSummary): boolean {
  return item.id.startsWith("preview-");
}

function isBilibiliItem(item: CourseItem): boolean {
  const extractor = item.metadata?.extractor?.toLowerCase() ?? "";
  return Boolean(
    getBilibiliVideoId(item.source_url) ||
      getBilibiliVideoId(item.metadata?.webpage_url ?? "") ||
      extractor.includes("bilibili"),
  );
}

function isLocalVideoItem(item: CourseItem | CourseSummary): boolean {
  return item.source_url.startsWith("local-video://");
}

function isExternalVideoItem(item: CourseItem | CourseSummary): boolean {
  return item.video_source_type === "external" || item.source_url.startsWith("external-video://");
}

function isWorkspaceLocalVideoItem(item: CourseItem | CourseSummary): boolean {
  return Boolean(item.local_video_path && isLocalVideoItem(item) && !isExternalVideoItem(item));
}

function isAvailableExternalVideoItem(item: CourseItem | CourseSummary): boolean {
  return Boolean(item.local_video_path && isExternalVideoItem(item));
}

function isRemoteVideoSource(sourceUrl: string): boolean {
  const normalized = sourceUrl.trim();
  return Boolean(normalized && !normalized.startsWith("local-video://") && !normalized.startsWith("external-video://"));
}

function canCacheVideoSource(item: CourseItem | CourseSummary): boolean {
  return Boolean(isRemoteVideoSource(item.source_url) && !item.local_video_path && !isExternalVideoItem(item));
}

function hasPlayableVideoSource(item: CourseItem | CourseSummary): boolean {
  return Boolean(item.local_video_path || isRemoteVideoSource(item.source_url));
}

function isMissingVideoSourceItem(item: CourseItem | CourseSummary): boolean {
  return !hasPlayableVideoSource(item);
}

function videoSourceStatus(item: CourseItem | CourseSummary): VideoSourceStatus {
  if (hasWorkspaceManagedVideoSource(item)) return "workspace";
  if (isAvailableExternalVideoItem(item)) return "external";
  if (isRemoteVideoSource(item.source_url)) return "remote";
  return "missing";
}

function videoSourceStatusLabel(status: VideoSourceStatus, copy: (typeof COPY)[UiLanguage]): string {
  return {
    missing: copy.unboundVideoSource,
    remote: copy.onlineVideoSource,
    external: copy.fileVideoSource,
    workspace: copy.workspaceVideoSource,
  }[status];
}

function videoSourceValue(item: CourseItem | CourseSummary): string {
  const status = videoSourceStatus(item);
  if (status === "workspace" || status === "external") {
    return item.local_video_path ?? "";
  }
  if (status === "remote") {
    return item.source_url;
  }
  return "";
}

function videoSourceBindingInputFromValue(value: string): VideoSourceBindingInput {
  const trimmed = value.trim();
  if (/^https?:\/\//i.test(trimmed)) {
    return { source_type: "remote", url: trimmed };
  }
  return { source_type: "external", path: trimmed };
}

function hasWorkspaceManagedVideoSource(item: CourseItem | CourseSummary): boolean {
  return Boolean(item.local_video_path && !isExternalVideoItem(item) && (item.video_source_type === "workspace" || isLocalVideoItem(item)));
}

function preferredSourceModeForItem(item: CourseItem | CourseSummary | null | undefined): SourceMode {
  return item?.local_video_path ? "local" : "embed";
}

function preferredSourceModeForSource(sourceUrl: string, item?: CourseItem | CourseSummary | null): SourceMode {
  const normalized = sourceUrl.trim();
  return normalized.startsWith("local-video://") || normalized.startsWith("external-video://")
    ? "local"
    : preferredSourceModeForItem(item);
}

function formatCourseDuration(item: CourseSummary): string | null {
  const duration = item.duration;
  return duration && duration > 0 ? formatTime(duration) : null;
}

function formatCourseIndexInput(value: number | null | undefined): string {
  if (value === null || value === undefined) return "";
  return Number.isInteger(value) ? String(value) : String(Number(value.toFixed(2)));
}

function parseCourseIndex(value: string): number | null {
  const trimmed = value.trim();
  if (!trimmed) return null;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

function parseNullableNumberInput(value: string): number | null {
  const trimmed = value.trim();
  if (!trimmed) return null;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) ? parsed : null;
}

function formatNullableNumberInput(value: number | null | undefined): string {
  return value === null || value === undefined ? "" : String(value);
}

function parsePositiveIntegerInput(value: string): number | null {
  const parsed = parseNullableNumberInput(value);
  if (parsed === null) return null;
  return parsed > 0 ? Math.round(parsed) : null;
}

function displayCourseNumber(item: CourseSummary): string | null {
  if (item.course_index === null || item.course_index === undefined) return null;
  return formatCourseIndexInput(item.course_index);
}

function groupCourseItems(
  items: CourseSummary[],
  fallbackTitle: string,
  extraCollections: string[] = [],
  collectionOrder: string[] = [],
  collectionGroupAssignments: Record<string, string> = {},
): LibraryCollectionGroup[] {
  const groups = new Map<string, LibraryCollectionGroup>();
  for (const item of sortCourseItems(items)) {
    const value = item.collection_title?.trim() ?? "";
    const key = collectionStorageKey(value);
    const groupTitle = item.collection_group_title?.trim() || collectionGroupAssignments[key] || "";
    const existing = groups.get(key);
    if (existing) {
      existing.items.push(item);
      if (!existing.groupTitle && groupTitle) {
        existing.groupTitle = groupTitle;
      }
    } else {
      groups.set(key, {
        key,
        title: value || fallbackTitle,
        value,
        groupTitle,
        items: [item],
      });
    }
  }
  for (const collection of extraCollections) {
    const value = collection.trim();
    const key = collectionStorageKey(value);
    if (value && !groups.has(key)) {
      groups.set(key, { key, title: value, value, groupTitle: collectionGroupAssignments[key] || "", items: [] });
    }
  }
  const orderIndex = new Map(collectionOrder.map((key, index) => [key, index]));
  return [...groups.values()].sort((left, right) => {
    const leftIndex = orderIndex.get(left.key);
    const rightIndex = orderIndex.get(right.key);
    if (leftIndex !== undefined || rightIndex !== undefined) {
      if (leftIndex === undefined) return 1;
      if (rightIndex === undefined) return -1;
      return leftIndex - rightIndex;
    }
    return libraryCollator.compare(left.title, right.title);
  });
}

function groupLibraryCollections(
  collections: LibraryCollectionGroup[],
  manualCollectionGroups: string[] = [],
  collectionGroupOrder: string[] = [],
): LibraryCollectionEntry[] {
  const uncategorizedEntries: LibraryCollectionEntry[] = [];
  const folderMap = new Map<string, Extract<LibraryCollectionEntry, { type: "group" }>>();
  for (const collection of collections) {
    const value = collection.groupTitle.trim();
    if (!value) {
      uncategorizedEntries.push({ type: "collection", group: collection });
      continue;
    }
    const key = collectionGroupStorageKey(value);
    const existing = folderMap.get(key);
    if (existing) {
      existing.collections.push(collection);
      existing.collectionCount += 1;
    } else {
      const folder: Extract<LibraryCollectionEntry, { type: "group" }> = {
        type: "group",
        key,
        title: value,
        value,
        collections: [collection],
        collectionCount: 1,
      };
      folderMap.set(key, folder);
    }
  }
  for (const rawName of manualCollectionGroups) {
    const value = rawName.trim();
    const key = collectionGroupStorageKey(value);
    if (!value || folderMap.has(key)) continue;
    const folder: Extract<LibraryCollectionEntry, { type: "group" }> = {
      type: "group",
      key,
      title: value,
      value,
      collections: [],
      collectionCount: 0,
    };
    folderMap.set(key, folder);
  }
  const orderIndex = new Map(collectionGroupOrder.map((key, index) => [key, index]));
  const categoryEntries = [...folderMap.values()].sort((left, right) => {
    const leftIndex = orderIndex.get(left.key);
    const rightIndex = orderIndex.get(right.key);
    if (leftIndex !== undefined || rightIndex !== undefined) {
      if (leftIndex === undefined) return 1;
      if (rightIndex === undefined) return -1;
      return leftIndex - rightIndex;
    }
    return libraryCollator.compare(left.title, right.title);
  });
  return [...categoryEntries, ...uncategorizedEntries];
}

function collectionNames(
  items: CourseSummary[],
  extraCollections: string[],
  fallbackTitle: string,
): Array<{ value: string; label: string }> {
  const names = mergeCollectionNames([
    "",
    ...items.map((item) => item.collection_title ?? ""),
    ...extraCollections,
  ]);
  return names.map((name) => ({
    value: name,
    label: name || fallbackTitle,
  }));
}

function collectionGroupNames(items: CourseSummary[], extraCollectionGroups: string[]): string[] {
  return mergeCollectionNames([
    ...items.map((item) => item.collection_group_title ?? ""),
    ...extraCollectionGroups,
  ]).filter(Boolean);
}

function mergeCollectionNames(names: string[]): string[] {
  const seen = new Set<string>();
  const merged: string[] = [];
  for (const rawName of names) {
    const name = rawName.trim();
    const key = name.toLocaleLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    merged.push(name);
  }
  return merged;
}

function loadManualCollections(): string[] {
  return loadStoredStrings(MANUAL_COLLECTIONS_STORAGE_KEY);
}

function loadLocalLibraryState(): LibraryState {
  return currentLibraryState(
    loadManualCollections(),
    loadStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY),
    loadStoredStrings(COLLECTION_ORDER_STORAGE_KEY),
    loadStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY),
    loadStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY),
  );
}

function currentLibraryState(
  manualCollections: string[],
  manualCollectionGroups: string[],
  collectionOrder: string[],
  collectionGroupOrder: string[],
  collectionGroupAssignments: Record<string, string>,
): LibraryState {
  return {
    manual_collections: mergeCollectionNames(manualCollections),
    manual_collection_groups: mergeCollectionNames(manualCollectionGroups),
    collection_order: mergeStringKeys(collectionOrder),
    collection_group_order: mergeStringKeys(collectionGroupOrder),
    collection_group_assignments: normalizedStringRecord(collectionGroupAssignments),
  };
}

function isLibraryStateEmpty(state: LibraryState): boolean {
  return state.manual_collections.length === 0
    && state.manual_collection_groups.length === 0
    && state.collection_order.length === 0
    && state.collection_group_order.length === 0
    && Object.keys(state.collection_group_assignments).length === 0;
}

function applyLibraryStateToLocalStorage(state: LibraryState) {
  saveStoredStrings(MANUAL_COLLECTIONS_STORAGE_KEY, state.manual_collections);
  saveStoredStrings(MANUAL_COLLECTION_GROUPS_STORAGE_KEY, state.manual_collection_groups);
  saveStoredStrings(COLLECTION_ORDER_STORAGE_KEY, state.collection_order);
  saveStoredStrings(COLLECTION_GROUP_ORDER_STORAGE_KEY, state.collection_group_order);
  saveStoredStringRecord(COLLECTION_GROUP_ASSIGNMENTS_STORAGE_KEY, state.collection_group_assignments);
}

function loadStoredStrings(key: string): string[] {
  try {
    const raw = window.localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? mergeCollectionNames(parsed.filter((value): value is string => typeof value === "string")) : [];
  } catch {
    return [];
  }
}

function saveStoredStrings(key: string, values: string[]) {
  try {
    window.localStorage.setItem(key, JSON.stringify(values));
  } catch {
    // Storage is a convenience layer. Losing it should not block the current edit.
  }
}

function loadStoredStringRecord(key: string): Record<string, string> {
  try {
    const raw = window.localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : {};
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed)
        .filter((entry): entry is [string, string] => typeof entry[0] === "string" && typeof entry[1] === "string")
        .map(([entryKey, value]) => [entryKey, value.trim()])
        .filter(([, value]) => Boolean(value)),
    );
  } catch {
    return {};
  }
}

function saveStoredStringRecord(key: string, values: Record<string, string>) {
  try {
    window.localStorage.setItem(key, JSON.stringify(normalizedStringRecord(values)));
  } catch {
    // Storage is a convenience layer. Losing it should not block the current edit.
  }
}

function normalizedStringRecord(values: Record<string, string>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(values)
      .map(([key, value]) => [key.trim(), value.trim()])
      .filter(([key, value]) => Boolean(key) && Boolean(value)),
  );
}

function loadBooleanPreference(key: string, fallback: boolean): boolean {
  try {
    const raw = window.localStorage.getItem(key);
    if (raw === "true") return true;
    if (raw === "false") return false;
  } catch {
    return fallback;
  }
  return fallback;
}

function saveBooleanPreference(key: string, value: boolean) {
  try {
    window.localStorage.setItem(key, String(value));
  } catch {
    // Local storage is optional; the in-memory state already changed.
  }
}

function loadStudyDetailModePreference(): StudyMapDetailMode {
  try {
    const raw = window.localStorage.getItem(STUDY_DETAIL_LEVEL_STORAGE_KEY);
    return raw === "faithful" ? "faithful" : "standard";
  } catch {
    return "standard";
  }
}

function saveStudyDetailModePreference(value: StudyMapDetailMode) {
  try {
    window.localStorage.setItem(STUDY_DETAIL_LEVEL_STORAGE_KEY, value);
  } catch {
    // Local storage is optional; the in-memory state already changed.
  }
}

function downloadJsonFile(payload: unknown, fileName: string) {
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = fileName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

/**
 * YouTube and Bilibili lessons play through the site's own embed, so their
 * downloaded stream addresses are useless to a receiver and carry the
 * exporter's network address and a signature; other sites play from them.
 */
function sharedCourseMetadata(item: CourseItem): VideoMetadata | null {
  const metadata = item.metadata ?? null;
  if (!metadata) return null;
  // The same checks the player uses to pick the site's embed.
  const playsThroughEmbed = Boolean(getYouTubeVideoId(item.source_url) || itemBilibiliVideoId(item));
  return playsThroughEmbed ? { ...metadata, stream_url: null, hls_manifest_url: null } : metadata;
}

function itemBilibiliVideoId(item: CourseItem): string | null {
  const directId = getBilibiliVideoId(item.source_url) ?? getBilibiliVideoId(item.metadata?.webpage_url ?? "");
  if (directId) return directId;
  const extractor = item.metadata?.extractor?.toLowerCase() ?? "";
  return extractor.includes("bilibili") && item.metadata?.id?.startsWith("BV") ? item.metadata.id : null;
}

function coursePackageFileName(items: CourseSharePackage["items"]): string {
  const firstTitle = items[0]?.title ?? "course-navigator";
  const slug = firstTitle
    .trim()
    .toLocaleLowerCase()
    .replace(/[^a-z0-9\u4e00-\u9fa5]+/gi, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60);
  return `${slug || "course-navigator"}${items.length > 1 ? `-${items.length}` : ""}.course-nav.json`;
}

function initialSelectedCourse(items: CourseSummary[]): CourseSummary | null {
  const selectedId = loadSelectedCourseId();
  return (selectedId ? items.find((item) => item.id === selectedId) : null) ?? items[0] ?? null;
}

function loadSelectedCourseId(): string | null {
  try {
    return window.localStorage.getItem(SELECTED_COURSE_STORAGE_KEY);
  } catch {
    return null;
  }
}

function saveSelectedCourseId(itemId: string) {
  try {
    window.localStorage.setItem(SELECTED_COURSE_STORAGE_KEY, itemId);
  } catch {
    // Remembering the last selected course is a convenience only.
  }
}

function mergeStringKeys(keys: string[]): string[] {
  return [...new Set(keys.filter(Boolean))];
}

function collectionStorageKey(value: string | null | undefined): string {
  const normalized = (value ?? "").trim().toLocaleLowerCase();
  return normalized ? `collection:${normalized}` : "collection:";
}

function collectionGroupStorageKey(value: string | null | undefined): string {
  const normalized = (value ?? "").trim().toLocaleLowerCase();
  return normalized ? `collection-group:${normalized}` : "collection-group:";
}

function collectionGroupTitleForCollectionKey(
  groups: LibraryCollectionGroup[],
  collectionKey: string,
  assignments: Record<string, string>,
): string {
  return groups.find((group) => group.key === collectionKey)?.groupTitle || assignments[collectionKey] || "";
}

const libraryCollator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

function sortCourseItems(items: CourseSummary[]): CourseSummary[] {
  return [...items].sort(compareCourseItems);
}

function compareCourseItems(left: CourseSummary, right: CourseSummary): number {
  const collectionGroupCompare = libraryCollator.compare(left.collection_group_title ?? "", right.collection_group_title ?? "");
  if (collectionGroupCompare !== 0) return collectionGroupCompare;
  const collectionCompare = libraryCollator.compare(left.collection_title ?? "", right.collection_title ?? "");
  if (collectionCompare !== 0) return collectionCompare;
  const leftHasIndex = left.course_index !== null && left.course_index !== undefined;
  const rightHasIndex = right.course_index !== null && right.course_index !== undefined;
  if (leftHasIndex !== rightHasIndex) return leftHasIndex ? -1 : 1;
  // Same rule as the service's library order: numbered courses before
  // unnumbered ones, then newest first. Comparing a numbered course with an
  // unnumbered one by date made the order depend on the input order.
  const leftOrder = left.course_index ?? left.sort_order;
  const rightOrder = right.course_index ?? right.sort_order;
  const leftHasOrder = leftOrder !== null && leftOrder !== undefined;
  const rightHasOrder = rightOrder !== null && rightOrder !== undefined;
  if (leftHasOrder !== rightHasOrder) return leftHasOrder ? -1 : 1;
  if (leftHasOrder && rightHasOrder && leftOrder !== rightOrder) return leftOrder - rightOrder;
  const dateCompare = createdAtTime(right.created_at) - createdAtTime(left.created_at);
  if (dateCompare !== 0) return dateCompare;
  return libraryCollator.compare(left.title, right.title);
}

function createdAtTime(value: string): number {
  const time = Date.parse(value);
  return Number.isFinite(time) ? time : 0;
}

function courseGroupForItem(items: CourseSummary[], item: CourseSummary): CourseSummary[] {
  const collectionKey = item.collection_title ?? "";
  return sortCourseItems(items.filter((entry) => (entry.collection_title ?? "") === collectionKey));
}

/** Whether each course can move up or down within its collection, computed once per library. */
function courseMoveAvailability(items: CourseSummary[]): Map<string, { up: boolean; down: boolean }> {
  const collections = new Map<string, CourseSummary[]>();
  for (const item of items) {
    const key = item.collection_title ?? "";
    const collection = collections.get(key);
    if (collection) collection.push(item);
    else collections.set(key, [item]);
  }
  const moves = new Map<string, { up: boolean; down: boolean }>();
  for (const collection of collections.values()) {
    sortCourseItems(collection).forEach((item, index, sorted) => {
      moves.set(item.id, { up: index > 0, down: index < sorted.length - 1 });
    });
  }
  return moves;
}

function scrollIntoViewIfPossible(element: Element | null | undefined) {
  if (typeof element?.scrollIntoView === "function") {
    element.scrollIntoView({ block: "center", behavior: "smooth" });
  }
}

function findExistingItemForUrl(items: CourseSummary[], sourceUrl: string): CourseSummary | null {
  const sourceKey = canonicalSourceKey(sourceUrl);
  return items.find((item) => canonicalSourceKey(item.source_url) === sourceKey) ?? null;
}

function hasStudyMaterial(study: StudyMaterial | null): boolean {
  if (!study) return false;
  return Boolean(
    study.time_map.length ||
      study.outline.length ||
      study.detailed_notes.trim() ||
      study.high_fidelity_text.trim() ||
      study.prerequisites.length ||
      study.thought_prompts.length ||
      study.review_suggestions.length ||
      (study.beginner_focus?.length ?? 0) ||
      (study.experienced_guidance?.length ?? 0),
  );
}

function regenerateLabelForTab(tab: StudySection, copy: (typeof COPY)[UiLanguage]): string {
  if (tab === "outline") return copy.regenerateOutline;
  if (tab === "detailed") return copy.regenerateDetailed;
  if (tab === "high") return copy.regenerateHigh;
  return copy.regenerateGuide;
}

function studyTaskActionLabel(task: Pick<StudyQueueTask, "section" | "isInitialGeneration">, copy: (typeof COPY)[UiLanguage]): string {
  if (task.section === "all") {
    return task.isInitialGeneration ? copy.generateStudy : copy.regenerateFullStudy;
  }
  return regenerateLabelForTab(task.section, copy);
}

function studyTaskStatusLabel(status: StudyQueueTaskStatus, copy: (typeof COPY)[UiLanguage]): string {
  if (status === "running") return copy.studyQueueCurrent;
  if (status === "failed") return copy.studyQueueFailed;
  return copy.studyQueueQueued;
}

function findActiveSegment(segments: TranscriptSegment[], currentTime: number): TranscriptSegment | undefined {
  const index = findActiveSegmentIndex(segments, currentTime);
  return index >= 0 ? segments[index] : undefined;
}

function findActiveSegmentIndex(segments: TranscriptSegment[], currentTime: number): number {
  return segments.findIndex(
    (segment) => currentTime >= segment.start && currentTime < Math.max(segment.end, segment.start + 0.8),
  );
}

function isTimeRangeActive(range: StudyMaterial["time_map"][number], currentTime: number): boolean {
  return currentTime >= range.start && currentTime < Math.max(range.end, range.start + 0.8);
}

function findVisibleActiveOutlineNodeId(
  nodes: OutlineNode[],
  currentTime: number,
  openIds: Set<string>,
): string | null {
  for (const node of nodes) {
    if (!isOutlineNodeActive(node, currentTime)) continue;
    if (openIds.has(node.id)) {
      const activeChild = findVisibleActiveOutlineNodeId(node.children, currentTime, openIds);
      if (activeChild) return activeChild;
    }
    return node.id;
  }
  return null;
}

function isOutlineNodeActive(node: OutlineNode, currentTime: number): boolean {
  return currentTime >= node.start && currentTime < Math.max(node.end, node.start + 0.8);
}

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object") {
    const payload = error as Record<string, unknown>;
    const detail = payload.detail;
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
    if (typeof payload.message === "string") return payload.message;
    if (typeof payload.error === "string") return payload.error;
  }
  return fallback;
}

function asrProgressInfo(status: StudyJobStatus, copy: (typeof COPY)[UiLanguage]) {
  const now = Date.now();
  const startedAt = status.started_at ? Date.parse(status.started_at) : Number.NaN;
  const updatedAt = status.updated_at ? Date.parse(status.updated_at) : Number.NaN;
  const elapsedMs = Number.isFinite(startedAt) ? Math.max(0, now - startedAt) : 0;
  const staleMs = Number.isFinite(updatedAt) ? Math.max(0, now - updatedAt) : 0;
  return {
    phaseLabel: asrPhaseLabel(status.phase, copy),
    elapsed: formatShortDuration(elapsedMs),
    lastUpdate: Number.isFinite(updatedAt) ? formatShortDuration(staleMs) : "-",
    stale: status.status === "running" && staleMs > 30000,
  };
}

function asrPhaseLabel(phase: string, copy: (typeof COPY)[UiLanguage]): string {
  return {
    queued: copy.asrPhaseQueued,
    preparing: copy.asrPhasePreparing,
    candidate: copy.asrPhaseCandidate,
    search: copy.asrPhaseSearch,
    background: copy.asrPhaseBackground,
    review: copy.asrPhaseReview,
    model_request: copy.asrPhaseModelRequest,
    model_wait: copy.asrPhaseModelWait,
    model_parse: copy.asrPhaseModelParse,
    finalizing: copy.asrPhaseFinalizing,
    complete: copy.asrPhaseComplete,
    failed: copy.asrPhaseFailed,
  }[phase] ?? phase;
}

function formatShortDuration(ms: number): string {
  const totalSeconds = Math.max(0, Math.round(ms / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return minutes ? `${minutes}m ${seconds}s` : `${seconds}s`;
}

function asrCorrectionErrorMessage(error: unknown, copy: (typeof COPY)[UiLanguage]): string {
  const message = errorMessage(error, copy.unknownError);
  return message.trim().toLowerCase() === "not found" ? copy.asrCorrectionApiUnavailable : message;
}

function extractionErrorMessage(
  error: unknown,
  mode: ExtractMode,
  language: UiLanguage,
  fallback: string,
): string {
  const message = errorMessage(error, fallback);
  const english = language === "en";
  // Older servers may wrap HTTP 429 in a generic sign-in error.
  const blockedBrowser = /无法读取(?:所选)?浏览器的登录状态|无法读取浏览器 Cookie|could not copy.*cookie database|failed to decrypt with dpapi/i.test(message);
  if (/(?:\b(?:http(?: error)?|status(?: code)?)[: =]+429\b|too many requests|限制了访问频率)/i.test(message)) {
    if (blockedBrowser) {
      return english
        ? "The app couldn't read your browser session. The site also rate-limited public access (HTTP 429). Try again later."
        : "客户端无法读取浏览器的登录状态，公开请求也被限流（HTTP 429）。请稍后重试。";
    }
    return english
      ? "The video site is limiting requests (HTTP 429). Try again later."
      : "视频网站限制了请求频率（HTTP 429），请稍后重试。";
  }
  if (blockedBrowser) {
    return english
      ? "The app couldn't read your browser session. The browser can block access even when you're signed in."
      : "客户端无法读取浏览器的登录状态。即使已登录，浏览器也可能限制其他程序读取。";
  }
  if (/sign in to confirm|要求登录验证/i.test(message)) {
    if (mode === "normal") {
      return english
        ? "This site requires verification. Select a signed-in browser or imported cookies."
        : "视频网站要求登录验证。请在「提取登录」中选择浏览器或已导入的 Cookie。";
    }
    return english
      ? "The site requested additional verification for this download. Check that the video is available in your account."
      : "视频网站要求对本次提取进行额外验证，请确认当前账号可以观看这条视频。";
  }
  return message;
}

function loadYouTubeIframeApi(): Promise<void> {
  if (window.YT?.Player) {
    return Promise.resolve();
  }
  if (youtubeApiPromise) {
    return youtubeApiPromise;
  }
  youtubeApiPromise = new Promise((resolve) => {
    const previousReady = window.onYouTubeIframeAPIReady;
    window.onYouTubeIframeAPIReady = () => {
      previousReady?.();
      resolve();
    };
    if (!document.querySelector('script[src="https://www.youtube.com/iframe_api"]')) {
      const script = document.createElement("script");
      script.src = "https://www.youtube.com/iframe_api";
      script.async = true;
      document.head.appendChild(script);
    }
  });
  return youtubeApiPromise;
}

function safeGetYouTubeTime(player: YouTubePlayer | null): number | null {
  try {
    const seconds = player?.getCurrentTime?.();
    return typeof seconds === "number" && Number.isFinite(seconds) ? seconds : null;
  } catch {
    return null;
  }
}

function suppressYouTubeCaptions(player: YouTubePlayer | null): void {
  try {
    player?.setOption?.("captions", "track", {});
    player?.setOption?.("cc", "track", {});
    player?.unloadModule?.("captions");
    player?.unloadModule?.("cc");
  } catch {
    // YouTube's iframe API exposes caption controls inconsistently across embeds.
  }
}

function delay(milliseconds: number): Promise<void> {
  return new Promise((resolve) => {
    window.setTimeout(resolve, milliseconds);
  });
}

function collectOutlineOpenIds(nodes: OutlineNode[], depth: number): Set<string> {
  const ids = new Set<string>();
  function visit(node: OutlineNode, currentDepth: number) {
    if (currentDepth < depth && node.children.length) {
      ids.add(node.id);
      node.children.forEach((child) => visit(child, currentDepth + 1));
    }
  }
  nodes.forEach((node) => visit(node, 1));
  return ids;
}

function getOutlineMaxDepth(nodes: OutlineNode[]): number {
  if (!nodes.length) return 0;
  return Math.max(
    ...nodes.map((node) => 1 + getOutlineMaxDepth(node.children)),
  );
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

function normalizedMinConfidence(value: string): number {
  const parsed = parseNullableNumberInput(value);
  if (parsed === null) return DEFAULT_ASR_MIN_CONFIDENCE;
  return Math.round(clamp(parsed, 0, 100));
}

function normalizedConfidenceThreshold(value: string): number {
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) return 95;
  return clamp(parsed, 0, 100);
}

function playerHeightMinimum(placement: CaptionPlacement): number {
  return placement === "panel" ? MIN_PLAYER_HEIGHT_PANEL : MIN_PLAYER_HEIGHT_OVERLAY;
}
