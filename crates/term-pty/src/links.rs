//! Link detection and plain-text search in terminal output.

/// A clickable link or path found in terminal text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub target: String,
    pub is_url: bool,
}

/// Find URLs and `path/to/file.ext[:line[:col]]` references in a line.
pub fn find_links(line: &str) -> Vec<Link> {
    let mut v = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        if !line.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &line[i..];
        let is_url = rest.starts_with("https://") || rest.starts_with("http://");
        let word_start = i == 0 || bytes[i - 1].is_ascii_whitespace() || b"('\"".contains(&bytes[i - 1]);
        if is_url || word_start {
            let end = rest
                .find(|c: char| c.is_whitespace() || "'\"<>()".contains(c))
                .map_or(line.len(), |e| i + e);
            let token = line[i..end].trim_end_matches(['.', ',', ';']);
            let looks_path = !is_url
                && token.contains('.')
                && (token.contains('/') || token.contains('\\'))
                && token
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '/' || c == '~')
                && !token.contains("://");
            if is_url || looks_path {
                v.push(Link {
                    start: i,
                    end: i + token.len(),
                    target: token.to_owned(),
                    is_url,
                });
                i = end.max(i + 1);
                continue;
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    v
}

/// Case-insensitive search in screen text: `(row, column)` of each match.
pub fn search(text: &str, needle: &str) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let n = needle.to_lowercase();
    text.lines()
        .enumerate()
        .flat_map(|(r, l)| {
            let lower = l.to_lowercase();
            lower.match_indices(&n).map(|(c, _)| (r, c)).collect::<Vec<_>>()
        })
        .collect()
}
