use crate::{bad, inputs::dumps, library::private_text, models::Models, string, Error, Result};
use navigator_shared::{
    cache_files, llm_service_identity, parse_env_text, preview_key, profile_name_from_model,
    transcription_endpoint, update_env_text_with_values, THRESHOLD_BYTES,
};
use serde_json::{json, Value as V};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const ROLES: [&str; 4] = [
    "translation_model_id",
    "learning_model_id",
    "global_model_id",
    "asr_model_id",
];
const SERVICES: [&str; 6] = ["tavily", "firecrawl", "openai", "groq", "xai", "custom"];
fn section(s: &str) -> &'static str {
    if matches!(s, "tavily" | "firecrawl") {
        "asr-search"
    } else {
        "online-asr"
    }
}
fn prefix(s: &str) -> String {
    if section(s) == "asr-search" {
        s.to_uppercase()
    } else {
        format!("{}_ASR", s.to_uppercase())
    }
}
pub fn identity(p: &V) -> (String, String) {
    llm_service_identity(string(&p["base_url"]), string(&p["provider_type"]))
}
pub fn endpoint(name: &str, base: &str) -> String {
    let s = base.trim().trim_end_matches('/');
    match name {
        "custom" => transcription_endpoint(s),
        "firecrawl" if !s.is_empty() && !s.ends_with("/search") => {
            if s.ends_with("/v1") {
                format!("{s}/search")
            } else {
                format!("{s}/v1/search")
            }
        }
        "firecrawl" => s.into(),
        _ => String::new(),
    }
}
fn mask(profile: &mut V) {
    let key = profile
        .as_object_mut()
        .unwrap()
        .shift_remove("api_key")
        .unwrap_or_default();
    profile["has_api_key"] = json!(!string(&key).is_empty());
    profile["api_key_preview"] = json!(preview_key(key.as_str()));
}
fn read(path: Option<&Path>) -> Result<String> {
    match path {
        Some(p) => match fs::read_to_string(p) {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e.into()),
        },
        _ => Ok(String::new()),
    }
}
pub struct Settings {
    path: Option<PathBuf>,
    data: PathBuf,
    workspace: Option<PathBuf>,
    values: V,
    pub artifacts: crate::artifacts::Artifacts,
}
impl Settings {
    pub fn load(
        path: Option<PathBuf>,
        data: PathBuf,
        workspace: Option<PathBuf>,
        models: &Models,
    ) -> Result<Self> {
        Self::read_file(path, data, workspace, models, Default::default())
    }

    // Launcher edits and HTTP updates share the service settings lock.
    // Reload without replacing the file leases held by running jobs.
    pub fn reload(&mut self) -> Result<()> {
        *self = Self::read_file(
            self.path.clone(),
            self.data.clone(),
            self.workspace.clone(),
            &Models::default(),
            self.artifacts.clone(),
        )?;
        Ok(())
    }

    fn read_file(
        path: Option<PathBuf>,
        data: PathBuf,
        workspace: Option<PathBuf>,
        models: &Models,
        artifacts: crate::artifacts::Artifacts,
    ) -> Result<Self> {
        let map = parse_env_text(&read(path.as_deref())?);
        let get = |key: &str| {
            map.get(&format!("COURSE_NAVIGATOR_{key}"))
                .map(String::as_str)
        };
        let value = |key: &str, default: &str| get(key).unwrap_or(default).to_string();
        let boolean = |key: &str, default: bool| {
            get(key).map_or(default, |s| {
                matches!(
                    s.trim().to_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                )
            })
        };
        let integer = |key: &str, default: i64, min, max| {
            get(key)
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(default)
                .clamp(min, max)
        };
        let parse = |key: &str| serde_json::from_str::<V>(&value(key, "")).unwrap_or_default();
        let mut profiles: Vec<_> = parse("MODEL_PROFILES")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| models.validate("ModelProfileConfig", p).ok())
            .collect();
        if let Some(model) = get("LLM_MODEL").filter(|s| !s.is_empty() && profiles.is_empty()) {
            profiles.push(models.validate("ModelProfileConfig",&json!({"id":"default","name":profile_name_from_model(model),"base_url":value("LLM_BASE_URL",""),"model":model,"api_key":get("LLM_API_KEY")}))?);
        }
        let mut model = json!({"profiles":profiles,"study_detail_level":value("STUDY_DETAIL_LEVEL","faithful"),"task_parameters":{}});
        for key in ROLES {
            model[key] = json!(value(&key.to_uppercase(), "default"));
        }
        if let Some(tasks) = parse("TASK_PARAMETERS").as_object() {
            for (k, v) in tasks {
                let test = json!({"profiles":[],"translation_model_id":"","learning_model_id":"","global_model_id":"","task_parameters":{k:v}});
                if let Ok(valid) = models.validate("ModelSettingsUpdate", &test) {
                    model["task_parameters"][k] = valid["task_parameters"][k].clone();
                }
            }
        }
        let mut values = json!({"model":model,"asr-cache":{"auto_cleanup_enabled":boolean("ASR_CACHE_AUTO_CLEANUP_ENABLED",true)},
 "asr-search":{"enabled":boolean("ASR_SEARCH_ENABLED",false),"provider":if get("ASR_SEARCH_PROVIDER")==Some("firecrawl"){"firecrawl"}else{"tavily"},"result_limit":integer("ASR_SEARCH_RESULT_LIMIT",5,1,10),"min_confidence":integer("ASR_MIN_CONFIDENCE",80,0,100)},
 "online-asr":{"provider":"none"}});
        for s in SERVICES {
            let key = get(&format!("{}_API_KEY", prefix(s)))
                .filter(|k| !k.is_empty())
                .or_else(|| {
                    if s == "custom" {
                        None
                    } else {
                        map.get(&format!("{}_API_KEY", s.to_uppercase()))
                            .map(String::as_str)
                    }
                });
            let mut row = json!({"api_key":key});
            if matches!(s, "tavily" | "firecrawl" | "custom") {
                let base = get(&format!("{}_BASE_URL", prefix(s)));
                row["base_url"] = json!(match s {
                    "tavily" => base
                        .filter(|v| !v.is_empty())
                        .or(Some("https://api.tavily.com")),
                    "firecrawl" => base
                        .filter(|v| !v.is_empty())
                        .or_else(|| map.get("FIRECRAWL_API_URL").map(String::as_str)),
                    _ => base,
                });
            }
            if s == "xai" {
                row["model"] = json!(get("XAI_ASR_MODEL")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("grok-2-voice-1212"));
            }
            if s == "custom" {
                row["model"] = json!(get("CUSTOM_ASR_MODEL"));
            }
            values[section(s)][s] = row;
        }
        let explicit = get("ONLINE_ASR_PROVIDER").unwrap_or("");
        let provider = match explicit {
            "openai" | "groq" | "xai" | "custom" => explicit,
            "" => ["xai", "openai", "groq", "custom"]
                .into_iter()
                .find(|s| !string(&values["online-asr"][s]["api_key"]).is_empty())
                .unwrap_or("none"),
            _ => "none",
        };
        values["online-asr"]["provider"] = json!(provider);
        let mut settings = Self {
            values,
            path,
            data,
            workspace,
            artifacts,
        };
        settings.auto_cleanup();
        Ok(settings)
    }
    pub fn public(&self, kind: &str) -> V {
        let mut out = self.values[kind].clone();
        match kind {
            "model" => {
                let profiles = out["profiles"].as_array_mut().unwrap();
                for p in profiles.iter_mut() {
                    mask(p);
                }
                if let Some(first) = out["profiles"].get(0).map(|p| p["id"].clone()) {
                    for k in ROLES {
                        if !out["profiles"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|p| p["id"] == out[k])
                        {
                            out[k] = first.clone();
                        }
                    }
                }
            }
            "asr-cache" => {
                out["size_bytes"] = json!(self.size());
                out["threshold_bytes"] = json!(THRESHOLD_BYTES);
            }
            _ => {
                for s in SERVICES {
                    if section(s) == kind {
                        mask(&mut out[s]);
                        if kind == "online-asr" && s != "custom" {
                            out[s].as_object_mut().unwrap().shift_remove("model");
                        }
                    }
                }
            }
        }
        out
    }
    pub fn update(&mut self, kind: &str, mut req: V, raw: &V) -> Result<V> {
        let mut next = self.values.clone();
        if kind == "model" {
            let profiles = req["profiles"].as_array_mut().unwrap();
            if profiles.is_empty() {
                return Err(bad(
                    "至少需要一个模型档案 / At least one model profile is required",
                ));
            }
            for p in profiles.iter_mut() {
                for k in ["id", "name", "model", "base_url"] {
                    p[k] = json!(string(&p[k]).trim())
                }
                p["base_url"] = json!(string(&p["base_url"]).trim_end_matches('/'));
                if ["id", "model", "base_url"].iter().any(|k| p[*k] == "") {
                    return Err(bad("模型档案要填写 Base URL 和模型名 / A model profile needs a Base URL and a model"));
                }
                if p["name"] == "" {
                    p["name"] = p["model"].clone();
                }
                let previous = self.values[kind]["profiles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .rev()
                    .find(|q| q["id"] == p["id"] && identity(p) == identity(q));
                p["api_key"] = if !string(&p["api_key"]).is_empty() {
                    json!(string(&p["api_key"]).trim())
                } else {
                    previous.map(|x| x["api_key"].clone()).unwrap_or_default()
                };
            }
            for key in ROLES {
                req[key] = json!(string(&req[key]).trim());
                if !req["profiles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["id"] == req[key])
                {
                    if key == "asr_model_id" && raw.get(key).is_none() {
                        req[key] = req["global_model_id"].clone();
                    } else {
                        return Err(bad("每个模型用途都要选一个已保存的模型档案 / Every model role must use a saved profile"));
                    }
                }
            }
            next[kind] = req;
        } else {
            for (k, v) in req.as_object().unwrap() {
                if v.is_null() {
                    continue;
                }
                if !v.is_object() {
                    next[kind][k] = v.clone();
                    continue;
                }
                let row = &mut next[kind][k];
                for field in ["base_url", "model", "api_key"] {
                    if raw[k].get(field).is_none() || v.get(field).is_none() {
                        continue;
                    }
                    let s = string(&v[field]).trim();
                    if field == "base_url" && endpoint(k, s) != endpoint(k, string(&row[field])) {
                        row["api_key"] = V::Null;
                    }
                    if field != "api_key" || !s.is_empty() {
                        row[field] = json!((!s.is_empty()).then_some(s));
                    }
                }
            }
        }
        if let Some(p) = &self.path {
            self.persist(p, &next).map_err(|_| {
                Error(
                    500,
                    json!("无法保存设置，原设置保持不变。请检查磁盘空间和写入权限。"),
                )
            })?;
        }
        self.values = next;
        if kind == "asr-cache" {
            self.auto_cleanup();
        }
        Ok(self.public(kind))
    }
    fn persist(&self, path: &Path, values: &V) -> Result<()> {
        let mut updates = Vec::new();
        let mut put = |k: &str, v: &V| {
            let value = match v {
                V::Null => String::new(),
                V::String(s) => s.clone(),
                _ => dumps(v, false),
            };
            updates.push((
                format!("COURSE_NAVIGATOR_{}", k.to_uppercase()),
                format!(
                    "\"{}\"",
                    value
                        .replace('\\', "\\\\")
                        .replace('"', "\\\"")
                        .replace('\n', "\\n")
                ),
            ));
        };
        let model = &values["model"];
        put("DATA_DIR", &json!(self.data));
        let mut profiles = model["profiles"].clone();
        for p in profiles.as_array_mut().unwrap() {
            if p["api_key"].is_null() {
                p["api_key"] = json!("")
            }
        }
        let default = profiles
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == model["learning_model_id"])
            .or_else(|| profiles.get(0))
            .unwrap_or(&V::Null);
        for k in ["base_url", "api_key", "model"] {
            put(&format!("LLM_{k}"), &default[k]);
        }
        put("MODEL_PROFILES", &profiles);
        for k in ROLES {
            put(k, &model[k]);
        }
        let search = &values["asr-search"];
        for k in ["enabled", "provider", "result_limit"] {
            put(&format!("ASR_SEARCH_{k}"), &search[k]);
        }
        put("ASR_MIN_CONFIDENCE", &search["min_confidence"]);
        for s in SERVICES {
            if s == "openai" {
                put("ONLINE_ASR_PROVIDER", &values["online-asr"]["provider"]);
            }
            let service = &values[section(s)][s];
            for field in ["base_url", "model", "api_key"] {
                if (field == "model" && !matches!(s, "custom" | "xai"))
                    || service.get(field).is_none()
                {
                    continue;
                }
                put(&format!("{}_{field}", prefix(s)), &service[field]);
            }
        }
        put(
            "ASR_CACHE_AUTO_CLEANUP_ENABLED",
            &values["asr-cache"]["auto_cleanup_enabled"],
        );
        put("STUDY_DETAIL_LEVEL", &model["study_detail_level"]);
        let mut tasks = model["task_parameters"].clone();
        tasks.as_object_mut().unwrap().retain(|_, v| {
            let m = v.as_object_mut().unwrap();
            m.retain(|_, x| !x.is_null());
            !m.is_empty()
        });
        put("TASK_PARAMETERS", &tasks);
        if let Some(w) = &self.workspace {
            put("WORKSPACE_DIR", &json!(w));
        }
        let keys: Vec<_> = updates.iter().map(|(k, _)| k.as_str()).collect();
        let map: BTreeMap<_, _> = updates
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        private_text(
            path,
            &update_env_text_with_values(&read(Some(path))?, &keys, &map),
        )
    }
    pub fn model_request(&self, req: &V) -> Result<(String, String, String)> {
        if string(&req["base_url"])
            .trim()
            .trim_end_matches('/')
            .is_empty()
        {
            return Err(bad("Base URL is required"));
        }
        let (provider, base) = identity(req);
        let mut key = string(&req["api_key"]);
        if key.is_empty() {
            if let Some(p) = self.values["model"]["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == req["profile_id"])
            {
                if identity(p) != identity(req) {
                    return Err(bad("服务地址或类型已更改，请为新服务重新填写 API Key。"));
                }
                key = string(&p["api_key"]);
            }
        }
        Ok((provider, format!("{base}/models"), key.to_owned()))
    }
    fn root(&self) -> PathBuf {
        self.data.join("subtitles")
    }
    fn size(&self) -> u64 {
        cache_files(&self.root())
            .filter_map(|p| p.metadata().ok().map(|m| m.len()))
            .sum()
    }
    pub fn generation(&self) -> (V, V) {
        (
            self.values["model"].clone(),
            self.values["asr-search"].clone(),
        )
    }
    pub fn online_asr(&self) -> V {
        self.values["online-asr"].clone()
    }
    pub fn auto_cleanup(&mut self) {
        self.cleanup_above(THRESHOLD_BYTES)
    }
    pub fn cleanup_above(&mut self, threshold: u64) {
        if self.values["asr-cache"]["auto_cleanup_enabled"] == true && self.size() > threshold {
            self.cleanup();
        }
    }
    pub fn cleanup(&self) -> V {
        let n = self.artifacts.cleanup_audio(&self.root());
        let mut out = self.public("asr-cache");
        out["cleaned_bytes"] = json!(n);
        out
    }
}
