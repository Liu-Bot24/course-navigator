//! Only the model chooses reading headings. The body stays immutable and
//! displayed clocks can only come from the original timed transcript.
use super::{
    check, compact, json, num, rows, string, time, translation, Provider, Result, Run, Task, V,
};

fn paragraphs(body: &str) -> Vec<(usize, &str)> {
    let mut starts = Vec::new();
    let mut start = None;
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        if line.trim().is_empty() {
            if let Some(i) = start.take() {
                starts.push((i, body[i..offset].trim_end()));
            }
        } else if start.is_none() {
            start = Some(offset);
        }
        offset += line.len();
    }
    if let Some(i) = start {
        starts.push((i, body[i..].trim_end()));
    }
    starts
}

fn eligible(body: &str) -> bool {
    // Approximate reading width, excluding formatting. A short block or
    // an account with its own headings needs no additional model call.
    !body.lines().any(|line| line.trim_start().starts_with('#'))
        && body
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '*')
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<usize>()
            >= 800
        && paragraphs(body).len() >= 3
}

fn request_item(task: &Task<'_>, block: &V) -> Option<V> {
    let body = string(&block["high_fidelity_text"]);
    if !eligible(body) || task.recap.is_empty() {
        return None;
    }
    let paras: Vec<_> = paragraphs(body)
        .iter()
        .enumerate()
        .map(|(i, (_, s))| (i + 1, *s))
        .collect();
    let cues: Vec<_> = task
        .recap
        .iter()
        .enumerate()
        .map(|(i, c)| (i + 1, c.source))
        .collect();
    Some(json!({"id":task.i+1,"block_title":block["title"],"paragraphs":paras,"cues":cues}))
}

fn clock_for(task: &Task<'_>, heading: &V) -> Option<f64> {
    let index = usize::try_from(heading["cue"].as_u64()?)
        .ok()?
        .checked_sub(1)?;
    let cue = task.recap.get(index)?;
    let quote = heading["quote"].as_str()?.trim();
    if quote.chars().filter(|c| c.is_alphanumeric()).count() < 2 || !cue.source.contains(quote) {
        return None;
    }
    cue.line["start"].as_f64()
}

// Invalid or contradictory formatting data must never damage a saved
// narrative. If just the clocks are uncertain show the titles without times.
fn insert(task: &Task<'_>, block: &V, plan: &V) -> Option<String> {
    let body = block["high_fidelity_text"].as_str()?;
    let paras = paragraphs(body);
    let headings = plan.as_array()?;
    if !eligible(body) || !(2..=4).contains(&headings.len()) {
        return None;
    }
    let mut labels = Vec::new();
    let mut clocks = vec![num(&block["start"])];
    let mut prev = 0;
    for h in headings {
        let p = usize::try_from(h["p"].as_u64()?).ok()?;
        let title = h["title"].as_str()?;
        if p <= prev
            || (prev == 0 && p != 1)
            || title.trim().is_empty()
            || title.trim() != title
            || title.chars().count() > 68
            || title.chars().any(|c| c.is_control())
            || title.contains(['#', '*', '[', ']', '<', '>', '\u{2028}', '\u{2029}'])
            || title == string(&block["title"]).trim()
            || title
                .as_bytes()
                .windows(3)
                .any(|w| w[0].is_ascii_digit() && w[1] == b':' && w[2].is_ascii_digit())
            || labels.iter().any(|&(_, t)| t == title)
        {
            return None;
        }
        labels.push((paras.get(p - 1)?.0, title));
        if prev > 0 {
            if let Some(at) = clock_for(task, h) {
                clocks.push(at);
            }
        }
        prev = p;
    }
    clocks.push(num(&block["end"]));
    let timed =
        clocks.len() == labels.len() + 1 && clocks.windows(2).all(|w| w[1].floor() > w[0].floor());
    let mut text = String::with_capacity(body.len());
    let mut previous = 0;
    for (i, (offset, title)) in labels.iter().enumerate() {
        text.push_str(&body[previous..*offset]);
        text.push_str("### ");
        text.push_str(title);
        if timed {
            text.push_str(&format!("（{}‑{}）", time(clocks[i]), time(clocks[i + 1])));
        }
        text.push('\n');
        previous = *offset;
    }
    text.push_str(&body[previous..]);
    Some(text)
}

pub(super) async fn add(
    run: &Run<'_>,
    p: &Provider,
    tasks: &[Task<'_>],
    blocks: &mut [V],
    whole: bool,
) -> Result<()> {
    let system = format!(include_str!("../prompts/recap_headings.txt"), run.target());
    let output = p.output_limit("high_fidelity", 3200) as usize;
    let window = match p.window() {
        0 => 16_384,
        w => w,
    };
    let room = window
        .saturating_sub(output)
        .saturating_sub(translation::estimate(&system) + 512);
    let batch_size = (output / 320).clamp(1, 8);
    let mut candidates = tasks
        .iter()
        .filter_map(|t| {
            let item = request_item(t, &blocks[t.i])?;
            let size = translation::estimate(&compact(&item)) + 16;
            (size <= room).then_some((t, item, size))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    while candidates.peek().is_some() {
        let mut batch = Vec::new();
        let mut remaining = room;
        while batch.len() < batch_size
            && candidates
                .peek()
                .is_some_and(|(_, _, size)| *size <= remaining)
        {
            let (t, entry, n) = candidates.next().unwrap();
            batch.push((t, entry));
            remaining -= n;
        }
        run.progress(
            if whole { 89 } else { 87 },
            "learning_blocks",
            "正在为长篇回顾添加小标题",
        )?;
        let entries: Vec<_> = batch.iter().map(|(_, entry)| entry).collect();
        let msg = compact(&json!({"blocks":entries}));
        let result = p
            .chat(system.clone(), msg, "high_fidelity", json!(0.0), 3200, 120)
            .await;
        check(&run.token)?;
        let Ok(answer) = result else {
            break;
        };
        for (task, _) in batch {
            let mut matching = rows(&answer["blocks"])
                .iter()
                .filter(|x| x["id"].as_u64() == Some((task.i + 1) as u64));
            if let (Some(entry), None) = (matching.next(), matching.next()) {
                let block = &mut blocks[task.i];
                if let Some(text) = insert(task, block, &entry["headings"]) {
                    block["high_fidelity_text"] = json!(text);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Cue;
    use super::*;

    fn account() -> V {
        let body = format!(
            "{}\r\n\r\n**{}**\r\n{}\r\n\r\n{}",
            "a".repeat(274),
            "b".repeat(134),
            "c".repeat(137),
            "d".repeat(255)
        );
        json!({"title":"Section","start":10.2,"end":65.9,"high_fidelity_text":body})
    }
    fn sample(lines: &[V]) -> Task<'_> {
        Task {
            i: 1,
            prose: vec![],
            original: vec![],
            base: V::Null,
            neighbor: String::new(),
            recap: lines
                .iter()
                .map(|line| Cue {
                    line,
                    source: string(&line["text"]),
                    translation: "unrelated",
                })
                .collect(),
        }
    }
    fn plan() -> V {
        json!([{"p":1,"title":"A","cue":1,"quote":"alpha"},{"p":3,"title":"B","cue":2,"quote":"beta"}])
    }
    #[test]
    fn only_long_unstructured_prose_is_eligible() {
        assert!(!eligible("a\n\nb\n\nc"));
        assert!(!eligible(&"中文".repeat(300)));
        let body = account()["high_fidelity_text"].as_str().unwrap().to_owned();
        assert!(eligible(&body));
        assert!(!eligible(&body[1..]));
        assert!(!eligible(&format!("### Existing\n{body}")));
        assert!(eligible(&format!(
            "{}\n\n{}\n\n{}",
            "开".repeat(160),
            "中".repeat(120),
            "末".repeat(120)
        )));
        assert!(!eligible(&format!(
            "{}\n\n{}\n\n{}",
            "开".repeat(160),
            "中".repeat(120),
            "末".repeat(119)
        )));
        assert!(request_item(&sample(&[]), &account()).is_none());
    }
    #[test]
    fn inserted_titles_cannot_rewrite_a_paragraph_or_change_its_order() {
        let cues = [
            json!({"text":"alpha","start":10.2}),
            json!({"text":"beta","start":44.8}),
        ];
        let task = sample(&cues);
        let block = account();
        let input = request_item(&task, &block).unwrap();
        assert_eq!(input["id"], 2);
        assert_eq!(input["cues"], json!([[1, "alpha"], [2, "beta"]]));
        assert_eq!(rows(&input["paragraphs"]).len(), 3);
        let mut proposed = plan();
        proposed[0]["body"] = json!("rewritten");
        let output = insert(&task, &block, &proposed).unwrap();
        let expected = string(&block["high_fidelity_text"]);
        assert!(output.starts_with("### A（00:10‑00:44）\n"));
        assert!(output.ends_with(&format!("### B（00:44‑01:05）\n{}", "d".repeat(255))));
        let restored = output
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("### "))
            .collect::<String>();
        assert_eq!(restored, expected);
    }
    #[test]
    fn lack_of_time_evidence_cannot_invent_an_interval() {
        for (text, at) in [("other", 44.), ("beta", 10.7), ("beta", 66.)] {
            let cues = [
                json!({"text":"alpha","start":10.2}),
                json!({"text":text,"start":at}),
            ];
            let output = insert(&sample(&cues), &account(), &plan()).unwrap();
            assert_eq!(
                output
                    .lines()
                    .filter(|s| s.starts_with("### "))
                    .collect::<Vec<_>>(),
                ["### A", "### B"]
            );
        }
    }
    #[test]
    fn unsafe_duplicate_or_invalid_positions_preserve_plain_body() {
        let task = sample(&[]);
        assert!(insert(&task, &account(), &json!([])).is_none());
        for (key, value) in [
            ("p", json!(0)),
            ("p", json!(1)),
            ("p", json!(4)),
            ("p", json!("2")),
            ("title", json!("A")),
            ("title", json!("Section")),
            ("title", json!("00:41")),
            ("title", json!("foo\n### bar")),
            ("title", json!("<img>")),
            ("title", json!("")),
        ] {
            let mut proposal = plan();
            proposal[1][key] = value;
            assert!(insert(&task, &account(), &proposal).is_none());
        }
    }
}
