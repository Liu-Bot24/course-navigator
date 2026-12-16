use super::*;
use asr::{confidence, field, fold, scaled, truncate};
use std::collections::HashSet;
fn normalize(query: &str) -> String {
    let normalized = icu_normalizer::ComposingNormalizer::new_nfkc().normalize(query);
    fold(&normalized)
        .chars()
        .filter(|c| !"\"'“”‘’`".contains(*c))
        .map(|c| {
            if "/_\\-–—:：".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
#[derive(Default)]
struct Plan {
    query: String,
    score: f64,
    examples: Vec<V>,
    count: usize,
}
fn plans(candidates: &[V]) -> (usize, Vec<Plan>) {
    let mut groups: Vec<Plan> = vec![];
    let mut lookup = HashMap::new();
    let mut raw = 0;
    for c in candidates {
        let mut queries = rows(&c["q"])
            .iter()
            .map(|x| string(x).to_owned())
            .collect::<Vec<_>>();
        if queries.is_empty() {
            let f = string(&c["f"]);
            let t = string(&c["t"]);
            queries.push(cut(
                if !t.is_empty() && fold(t) != fold(f) {
                    t
                } else {
                    f
                },
                80,
            ))
        }
        let k = fold(string(&c["k"]));
        let boost = if ["model", "product", "term", "name", "person", "acronym"]
            .iter()
            .any(|t| k.contains(t))
        {
            1.5
        } else {
            0.
        };
        let score = (7. - num(&c["p"])).max(0.2) + num(&c["c"]) * 2. + boost;
        for q in queries {
            raw += 1;
            let key = normalize(&q);
            if key.is_empty() {
                continue;
            }
            let i = *lookup.entry(key).or_insert_with(|| {
                groups.push(Plan {
                    query: q.clone(),
                    ..Default::default()
                });
                groups.len() - 1
            });
            let plan = &mut groups[i];
            plan.score += score;
            plan.count += 1;
            if plan.examples.len() < 3 {
                plan.examples.push(c.clone())
            }
            if q.chars().count() < plan.query.chars().count() {
                plan.query = q
            }
        }
    }
    groups.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.query.chars().count().cmp(&b.query.chars().count()))
            .then_with(|| fold(&a.query).cmp(&fold(&b.query)))
    });
    (raw, groups)
}
fn budget(n: usize) -> usize {
    (((n as f64).sqrt() * 3.).ceil() as usize).clamp(6, 48)
}
fn cards(raw: &V) -> Vec<V> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for v in rows(&raw["background"]) {
        let topic = string(&v["topic"]).trim();
        let summary = string(&v["summary"]).trim();
        if topic.is_empty() || summary.is_empty() || !seen.insert(normalize(topic)) {
            continue;
        }
        let short = |k: &str, n| {
            let mut used = HashSet::new();
            rows(&v[k])
                .iter()
                .map(|x| string(x).trim())
                .filter(|s| !s.is_empty() && used.insert(fold(s)))
                .map(|s| cut(s, n))
                .take(12)
                .collect::<Vec<_>>()
        };
        out.push(json!({
            "topic":cut(topic,120),"summary":cut(summary,700),
            "aliases":short("aliases",80),"key_facts":short("key_facts",180),
            "source_queries":short("source_queries",80),"confidence":confidence(&v["confidence"])
        }));
    }
    out.sort_by(|a, b| {
        num(&b["confidence"])
            .total_cmp(&num(&a["confidence"]))
            .then_with(|| fold(string(&a["topic"])).cmp(&fold(string(&b["topic"]))))
    });
    out.truncate(24);
    out
}
fn request(config: &V, q: &str) -> Result<(String, V)> {
    if config["provider"] == "tavily" {
        if string(&config["api_key"]).is_empty() {
            return Err(bad(
                "Tavily API key is required when search calibration is enabled",
            ));
        }
        return Ok((
            "https://api.tavily.com/search".into(),
            json!({"query":q,"max_results":config["result_limit"]}),
        ));
    }
    let url = navigator_core::settings::endpoint("firecrawl", string(&config["base_url"]));
    if url.is_empty() {
        return Err(bad(
            "Firecrawl base URL is required when search calibration is enabled",
        ));
    }
    Ok((url, json!({"query":q,"limit":config["result_limit"]})))
}
impl Run<'_> {
    pub(super) async fn background(
        &self,
        p: &Provider,
        context: &str,
        candidates: &[V],
    ) -> Result<Vec<V>> {
        self.progress(32, "search", "正在搜索校验证据")?;
        let (raw, mut groups) = plans(candidates);
        let unique = groups.len();
        groups.truncate(budget(candidates.len()));
        let total = groups.len();
        if total == 0 {
            return Ok(vec![]);
        }
        self.progress(
            32,
            "search",
            &format!("已将 {raw} 个候选查询归一化为 {unique} 个唯一术语，准备搜索 {total} 个"),
        )?;
        let mut evidence = vec![];
        for (i, plan) in groups.into_iter().enumerate() {
            let n = i + 1;
            self.progress(
                scaled(32, 64, i, total),
                "search",
                &format!("正在搜索第 {n}/{total} 个唯一术语背景"),
            )?;
            let config = &self.req["search"];
            let (url, body) = request(config, &plan.query)?;
            let payload = transport::search(
                &url,
                string(&config["api_key"]),
                body,
                &self.token,
                &self.service.environment(),
            )
            .await?;
            let data = if config["provider"] == "firecrawl" && !rows(&payload["data"]).is_empty() {
                &payload["data"]
            } else {
                &payload["results"]
            };
            let facts = rows(data)
                .iter()
                .take(10)
                .filter(|v| v.is_object())
                .take(3)
                .map(|v| {
                    json!({
                        "title":string(&v["title"]).trim(),
                        "snippet":cut(field(v,&["content","snippet","description"]),360),
                        "url":field(v,&["url","link"])
                    })
                })
                .collect::<Vec<_>>();
            if !facts.is_empty() {
                evidence.push(json!({"query":plan.query,"candidate_count":plan.count,"candidate_examples":plan.examples,"facts":facts}))
            }
            self.progress(
                scaled(32, 64, n, total),
                "search",
                &format!("已获取第 {n}/{total} 个唯一术语背景"),
            )?;
        }
        self.progress(64, "background", "正在归纳搜索背景信息")?;
        let text = if evidence.is_empty() {
            "No useful external search background.".into()
        } else {
            truncate(&compact(&json!(evidence)), 22000)
        };
        let user = prompt!(
            "background_user",
            self.target(),
            self.title(),
            context,
            compact(&json!(candidates)),
            text
        );
        let v = self
            .wait_chat(
                p,
                (prompt!("background_system"), user),
                (0.04, 7000),
                (64, 68),
                "正在等待大模型归纳搜索背景信息",
            )
            .await?;
        Ok(cards(&v))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_budget_and_cards() {
        assert_eq!(normalize(" “ＦｏＯ” – BAR "), "foo bar");
        assert_eq!(budget(240), 47);
        let (_, p) = plans(&[json!({"q":["A B","a-b"]}), json!({"q":["C"]})]);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].count, 2);
        let result = cards(
            &json!({"background":[{"topic":"x","summary":"a","aliases":["A","a"]},{"topic":"X","summary":"b"}]}),
        );
        assert_eq!(result.len(), 1);
        assert_eq!(result[0]["aliases"], json!(["A"]));
        let (url, v) = request(
            &json!({"provider":"tavily","api_key":"test","base_url":"ignored","result_limit":4}),
            "q",
        )
        .unwrap();
        assert_eq!(url, "https://api.tavily.com/search");
        assert_eq!(v, json!({"query":"q","max_results":4}));
    }
}
