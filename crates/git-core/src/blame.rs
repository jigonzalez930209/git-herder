//! Parser for `git blame --porcelain`.
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlameLine {
    pub oid: String,
    pub line_no: u32,
    pub author: String,
    pub author_time: i64,
    pub summary: String,
    pub content: String,
}

pub fn parse_blame_porcelain(text: &str) -> Vec<BlameLine> {
    let mut meta: HashMap<String, (String, i64, String)> = HashMap::new();
    let mut out = Vec::new();
    let mut cur_oid = String::new();
    let mut cur_line = 0u32;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if let Some(content) = line.strip_prefix('\t') {
            let m = meta.get(&cur_oid).cloned().unwrap_or_default();
            out.push(BlameLine {
                oid: cur_oid.clone(),
                line_no: cur_line,
                author: m.0,
                author_time: m.1,
                summary: m.2,
                content: content.to_owned(),
            });
            continue;
        }
        let mut parts = line.split(' ');
        let first = parts.next().unwrap_or("");
        if first.len() == 40 || first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
            if first.chars().all(|c| c.is_ascii_hexdigit()) {
                cur_oid = first.to_owned();
                parts.next();
                cur_line = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                meta.entry(cur_oid.clone()).or_default();
                continue;
            }
        }
        let entry = meta.entry(cur_oid.clone()).or_default();
        if let Some(a) = line.strip_prefix("author ") {
            entry.0 = a.to_owned();
        } else if let Some(t) = line.strip_prefix("author-time ") {
            entry.1 = t.parse().unwrap_or(0);
        } else if let Some(s) = line.strip_prefix("summary ") {
            entry.2 = s.to_owned();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_porcelain() {
        let o = "a".repeat(40);
        let t = format!(
            "{o} 1 1 2\nauthor Ana\nauthor-time 10\nsummary init\nfilename f\n\tline one\n{o} 2 2\n\tline two\n"
        );
        let b = parse_blame_porcelain(&t);
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].author, "Ana");
        assert_eq!(b[1].line_no, 2);
        assert_eq!(b[1].content, "line two");
    }
}
