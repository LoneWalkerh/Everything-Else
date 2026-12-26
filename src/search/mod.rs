use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use rayon::prelude::*;
use regex::{Regex, RegexBuilder};

use crate::config::{SearchFilter, SortColumn};
use crate::index::{cmp_ascii_ci, FileIndex};

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub match_case: bool,
    pub match_whole_word: bool,
    pub match_path: bool,
    pub use_regex: bool,
    pub filter: SearchFilter,
    pub sort_column: SortColumn,
    pub sort_ascending: bool,
}

#[derive(Debug, Clone)]
enum TermKind {
    Substring {
        text: String,
        lower: String,
        match_path: bool,
    },
    Wildcard {
        regex: Regex,
        match_path: bool,
    },
    Regex {
        regex: Regex,
        match_path: bool,
    },
    Ext(Vec<String>),
    FileOnly,
    FolderOnly,
    SizeCmp(SizeFilter),
    DateCmp(DateFilter),
}

#[derive(Debug, Clone)]
enum SizeFilter {
    Gt(u64),
    Lt(u64),
    Eq(u64),
    Range(u64, u64),
}

#[derive(Debug, Clone)]
enum DateFilter {
    After(i64),
    Before(i64),
    Range(i64, i64),
}

#[derive(Debug, Clone)]
struct ParsedTerm {
    negated: bool,
    kind: TermKind,
}

#[derive(Debug, Clone)]
pub struct ParsedQuery {
    /// OR-branches; each branch is a list of ANDed terms.
    branches: Vec<Vec<ParsedTerm>>,
    /// Plain highlight needles (lowercased when !match_case) for bolding in Name column.
    pub highlight_terms: Vec<String>,
    pub match_case: bool,
    pub match_whole_word: bool,
    pub is_empty: bool,
}

impl ParsedQuery {
    pub fn parse(raw: &str, opts: &SearchOptions) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self {
                branches: Vec::new(),
                highlight_terms: Vec::new(),
                match_case: opts.match_case,
                match_whole_word: opts.match_whole_word,
                is_empty: true,
            };
        }

        if opts.use_regex {
            let re = RegexBuilder::new(trimmed)
                .case_insensitive(!opts.match_case)
                .build();
            let branches = match re {
                Ok(regex) => vec![vec![ParsedTerm {
                    negated: false,
                    kind: TermKind::Regex {
                        regex,
                        match_path: opts.match_path,
                    },
                }]],
                Err(_) => vec![vec![]],
            };
            return Self {
                branches,
                highlight_terms: Vec::new(),
                match_case: opts.match_case,
                match_whole_word: opts.match_whole_word,
                is_empty: false,
            };
        }

        let tokens = tokenize(trimmed);
        let mut branches: Vec<Vec<ParsedTerm>> = vec![Vec::new()];
        let mut highlight_terms = Vec::new();

        for tok in tokens {
            if tok == "|" {
                if !branches.last().unwrap().is_empty() {
                    branches.push(Vec::new());
                }
                continue;
            }

            let (negated, body) = if let Some(rest) = tok.strip_prefix('!') {
                if rest.is_empty() {
                    continue;
                }
                (true, rest)
            } else {
                (false, tok.as_str())
            };

            let lower_body = body.to_lowercase();

            if lower_body == "file:" || lower_body == "files:" {
                branches.last_mut().unwrap().push(ParsedTerm {
                    negated,
                    kind: TermKind::FileOnly,
                });
                continue;
            }
            if lower_body == "folder:" || lower_body == "folders:" || lower_body == "dir:" {
                branches.last_mut().unwrap().push(ParsedTerm {
                    negated,
                    kind: TermKind::FolderOnly,
                });
                continue;
            }
            if lower_body == "empty:" {
                branches.last_mut().unwrap().push(ParsedTerm {
                    negated,
                    kind: TermKind::SizeCmp(SizeFilter::Eq(0)),
                });
                continue;
            }
            if let Some(ext_spec) = lower_body.strip_prefix("ext:") {
                let exts: Vec<String> = ext_spec
                    .split([';', ','])
                    .map(|s| s.trim().trim_start_matches('.').to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !exts.is_empty() {
                    branches.last_mut().unwrap().push(ParsedTerm {
                        negated,
                        kind: TermKind::Ext(exts),
                    });
                }
                continue;
            }
            if let Some(size_spec) = lower_body.strip_prefix("size:") {
                if let Some(sf) = parse_size_filter(size_spec) {
                    branches.last_mut().unwrap().push(ParsedTerm {
                        negated,
                        kind: TermKind::SizeCmp(sf),
                    });
                }
                continue;
            }
            if let Some(dm_spec) = lower_body
                .strip_prefix("dm:")
                .or_else(|| lower_body.strip_prefix("datemodified:"))
            {
                if let Some(df) = parse_date_filter(dm_spec) {
                    branches.last_mut().unwrap().push(ParsedTerm {
                        negated,
                        kind: TermKind::DateCmp(df),
                    });
                }
                continue;
            }
            if let Some(re_spec) = body.strip_prefix("regex:").or_else(|| body.strip_prefix("REGEX:")) {
                if let Ok(regex) = RegexBuilder::new(re_spec)
                    .case_insensitive(!opts.match_case)
                    .build()
                {
                    branches.last_mut().unwrap().push(ParsedTerm {
                        negated,
                        kind: TermKind::Regex {
                            regex,
                            match_path: opts.match_path,
                        },
                    });
                }
                continue;
            }

            let (term_body, force_path) = if let Some(p) = body.strip_prefix("path:") {
                (p, true)
            } else {
                (body, opts.match_path || body.contains('\\') || body.contains('/'))
            };

            let term_norm = term_body.replace('/', "\\");
            if term_norm.contains('*') || term_norm.contains('?') {
                if let Some(re) = wildcard_to_regex(&term_norm, opts.match_case) {
                    branches.last_mut().unwrap().push(ParsedTerm {
                        negated,
                        kind: TermKind::Wildcard {
                            regex: re,
                            match_path: force_path,
                        },
                    });
                }
            } else {
                let lower = term_norm.to_lowercase();
                if !negated && !term_norm.is_empty() {
                    highlight_terms.push(if opts.match_case {
                        term_norm.clone()
                    } else {
                        lower.clone()
                    });
                }
                branches.last_mut().unwrap().push(ParsedTerm {
                    negated,
                    kind: TermKind::Substring {
                        text: term_norm,
                        lower,
                        match_path: force_path,
                    },
                });
            }
        }

        branches.retain(|b| !b.is_empty());

        Self {
            branches,
            highlight_terms,
            match_case: opts.match_case,
            match_whole_word: opts.match_whole_word,
            is_empty: false,
        }
    }

    #[inline]
    pub fn matches(&self, index: &FileIndex, idx: usize) -> bool {
        if self.branches.is_empty() {
            return true;
        }
        for branch in &self.branches {
            if self.matches_branch(index, idx, branch) {
                return true;
            }
        }
        false
    }

    fn matches_branch(&self, index: &FileIndex, idx: usize, branch: &[ParsedTerm]) -> bool {
        for term in branch {
            let hit = self.matches_term(index, idx, &term.kind);
            if term.negated == hit {
                return false;
            }
        }
        true
    }

    fn matches_term(&self, index: &FileIndex, idx: usize, kind: &TermKind) -> bool {
        let entry = &index.entries[idx];
        match kind {
            TermKind::FileOnly => !entry.is_dir(),
            TermKind::FolderOnly => entry.is_dir(),
            TermKind::Ext(exts) => {
                if entry.is_dir() {
                    return false;
                }
                exts.iter().any(|e| index.entry_ext_eq_ignore_case(idx, e))
            }
            TermKind::SizeCmp(sf) => {
                if entry.is_dir() {
                    return false;
                }
                let sz = index.entry_size(idx);
                match sf {
                    SizeFilter::Gt(v) => sz > *v,
                    SizeFilter::Lt(v) => sz < *v,
                    SizeFilter::Eq(v) => sz == *v,
                    SizeFilter::Range(a, b) => sz >= *a && sz <= *b,
                }
            }
            TermKind::DateCmp(df) => {
                let m = index.entry_modified(idx);
                match df {
                    DateFilter::After(t) => m >= *t,
                    DateFilter::Before(t) => m <= *t,
                    DateFilter::Range(a, b) => m >= *a && m <= *b,
                }
            }
            TermKind::Substring {
                text,
                lower,
                match_path,
            } => {
                let name = index.entry_name(idx);
                if *match_path {
                    let dir = index.entry_dir(idx);
                    if self.match_case {
                        if contains_with_word_opt(name, text, self.match_whole_word)
                            || contains_with_word_opt(dir, text, self.match_whole_word)
                        {
                            return true;
                        }
                        let full = format!("{dir}\\{name}");
                        contains_with_word_opt(&full, text, self.match_whole_word)
                    } else {
                        if !self.match_whole_word
                            && (contains_ci(name, lower) || contains_ci(dir, lower))
                        {
                            return true;
                        }
                        let full = format!("{dir}\\{name}");
                        contains_ci_word(&full, lower, self.match_whole_word)
                    }
                } else if self.match_case {
                    contains_with_word_opt(name, text, self.match_whole_word)
                } else {
                    contains_ci_word(name, lower, self.match_whole_word)
                }
            }
            TermKind::Wildcard { regex, match_path } | TermKind::Regex { regex, match_path } => {
                if *match_path {
                    let full = index.entry_full_path(idx);
                    regex.is_match(&full)
                } else {
                    regex.is_match(index.entry_name(idx))
                }
            }
        }
    }
}

#[inline]
fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    let h = hay.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    if hay.is_ascii() && needle_lower.is_ascii() {
        let first = n[0];
        let first_upper = first.to_ascii_uppercase();
        let limit = h.len() - n.len();
        for i in 0..=limit {
            let b = h[i];
            if (b == first || b == first_upper)
                && h[i..i + n.len()].eq_ignore_ascii_case(n)
            {
                return true;
            }
        }
        return false;
    }
    hay.to_lowercase().contains(needle_lower)
}

#[inline]
fn contains_ci_word(hay: &str, needle_lower: &str, whole_word: bool) -> bool {
    if !whole_word {
        return contains_ci(hay, needle_lower);
    }
    let hay_lower = hay.to_lowercase();
    contains_with_word_opt(&hay_lower, needle_lower, true)
}

#[inline]
fn contains_with_word_opt(hay: &str, needle: &str, whole_word: bool) -> bool {
    if !whole_word {
        return hay.contains(needle);
    }
    let mut start = 0;
    while let Some(pos) = hay[start..].find(needle) {
        let abs = start + pos;
        let before_ok = abs == 0
            || !hay[..abs]
                .chars()
                .next_back()
                .is_some_and(is_word_char);
        let after_pos = abs + needle.len();
        let after_ok = after_pos >= hay.len()
            || !hay[after_pos..]
                .chars()
                .next()
                .is_some_and(is_word_char);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
        while start < hay.len() && !hay.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn tokenize(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;

    for ch in input.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn wildcard_to_regex(pat: &str, match_case: bool) -> Option<Regex> {
    let mut re = String::with_capacity(pat.len() * 2 + 4);
    for ch in pat.chars() {
        match ch {
            '*' => re.push_str(".*"),
            '?' => re.push('.'),
            _ => re.push_str(&regex::escape(&ch.to_string())),
        }
    }
    RegexBuilder::new(&re)
        .case_insensitive(!match_case)
        .build()
        .ok()
}

fn parse_size_filter(s: &str) -> Option<SizeFilter> {
    if let Some((a, b)) = s.split_once("..") {
        let min = parse_size_bytes(a)?;
        let max = parse_size_bytes(b)?;
        return Some(SizeFilter::Range(min, max));
    }
    if let Some(rest) = s.strip_prefix(">=") {
        return Some(SizeFilter::Gt(parse_size_bytes(rest)?.saturating_sub(1)));
    }
    if let Some(rest) = s.strip_prefix("<=") {
        return Some(SizeFilter::Lt(parse_size_bytes(rest)?.saturating_add(1)));
    }
    if let Some(rest) = s.strip_prefix('>') {
        return Some(SizeFilter::Gt(parse_size_bytes(rest)?));
    }
    if let Some(rest) = s.strip_prefix('<') {
        return Some(SizeFilter::Lt(parse_size_bytes(rest)?));
    }
    Some(SizeFilter::Eq(parse_size_bytes(s)?))
}

fn parse_size_bytes(s: &str) -> Option<u64> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let num: u64 = s[..split].parse().ok()?;
    let unit = s[split..].trim();
    let mult = match unit {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        "g" | "gb" => 1024 * 1024 * 1024,
        "t" | "tb" => 1024 * 1024 * 1024 * 1024,
        _ => return None,
    };
    Some(num.saturating_mul(mult))
}

fn parse_date_filter(s: &str) -> Option<DateFilter> {
    let now = Local::now();
    let today_start = Local
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .single()?
        .timestamp();
    let day_secs = 86_400;

    match s {
        "today" => return Some(DateFilter::Range(today_start, today_start + day_secs)),
        "yesterday" => return Some(DateFilter::Range(today_start - day_secs, today_start)),
        "thisweek" => return Some(DateFilter::After(today_start - 7 * day_secs)),
        "thismonth" => return Some(DateFilter::After(today_start - 30 * day_secs)),
        "thisyear" => {
            let y_start = Local
                .with_ymd_and_hms(now.year(), 1, 1, 0, 0, 0)
                .single()?
                .timestamp();
            return Some(DateFilter::After(y_start));
        }
        _ => {}
    }

    if let Some(rest) = s.strip_prefix('>') {
        let ts = parse_ymd_ts(rest)?;
        return Some(DateFilter::After(ts));
    }
    if let Some(rest) = s.strip_prefix('<') {
        let ts = parse_ymd_ts(rest)?;
        return Some(DateFilter::Before(ts));
    }
    if let Ok(year) = s.parse::<i32>() {
        let start = Local.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single()?.timestamp();
        let end = Local.with_ymd_and_hms(year + 1, 1, 1, 0, 0, 0).single()?.timestamp();
        return Some(DateFilter::Range(start, end));
    }
    None
}

fn parse_ymd_ts(s: &str) -> Option<i64> {
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    let dt = d.and_hms_opt(0, 0, 0)?;
    Local.from_local_datetime(&dt).single().map(|x| x.timestamp())
}

pub enum ResultSet {
    AllSequential(usize),
    Filtered(Vec<u32>),
}

impl ResultSet {
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            Self::AllSequential(n) => *n,
            Self::Filtered(v) => v.len(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn get(&self, row: usize) -> Option<usize> {
        match self {
            Self::AllSequential(n) => (row < *n).then_some(row),
            Self::Filtered(v) => v.get(row).map(|&x| x as usize),
        }
    }
}

/// Executes a parallel search and sort against `index`.
/// Returns `None` if cancelled by a newer `generation` ID.
pub fn execute_search_set(
    index: &FileIndex,
    query_str: &str,
    opts: &SearchOptions,
    generation: &AtomicU64,
    my_gen: u64,
) -> Option<(ResultSet, ParsedQuery)> {
    let parsed = ParsedQuery::parse(query_str, opts);
    let len = index.entries.len();

    // Zero-allocation, zero-sort instant path when empty query + Everything + Name ascending + no deletions
    if parsed.is_empty
        && opts.filter == SearchFilter::Everything
        && opts.sort_column == SortColumn::Name
        && opts.sort_ascending
        && index.pre_sorted_by_name
        && index.active_count == len
    {
        return Some((ResultSet::AllSequential(len), parsed));
    }

    let (matches, parsed) = execute_search(index, query_str, opts, generation, my_gen)?;
    Some((ResultSet::Filtered(matches), parsed))
}

pub fn execute_search(
    index: &FileIndex,
    query_str: &str,
    opts: &SearchOptions,
    generation: &AtomicU64,
    my_gen: u64,
) -> Option<(Vec<u32>, ParsedQuery)> {
    let parsed = ParsedQuery::parse(query_str, opts);
    let len = index.entries.len();

    let mut matches: Vec<u32> = if parsed.is_empty && opts.filter == SearchFilter::Everything {
        // Ultra-fast path: no filtering needed, just collect active indices
        (0..len as u32)
            .into_par_iter()
            .filter(|&i| !index.entries[i as usize].is_deleted())
            .collect()
    } else {
        (0..len as u32)
            .into_par_iter()
            .filter(|&i| {
                if (i & 4095) == 0 && generation.load(AtomicOrdering::Relaxed) != my_gen {
                    return false;
                }
                let idx = i as usize;
                let e = &index.entries[idx];
                if e.is_deleted() {
                    return false;
                }
                if opts.filter != SearchFilter::Everything {
                    let ext = index.entry_ext_lower(idx);
                    if !opts.filter.matches_ext(&ext, e.is_dir()) {
                        return false;
                    }
                }
                parsed.matches(index, idx)
            })
            .collect()
    };

    if generation.load(AtomicOrdering::Relaxed) != my_gen {
        return None;
    }

    let asc = opts.sort_ascending;
    let col = opts.sort_column;

    // Zero-sort fast path: if index is already sorted by Name, rayon's filter preserves order!
    if col == SortColumn::Name && index.pre_sorted_by_name {
        if !asc {
            matches.reverse();
        }
        return Some((matches, parsed));
    }

    matches.par_sort_unstable_by(|&a, &b| {
        let ai = a as usize;
        let bi = b as usize;

        let ord = match col {
            SortColumn::Name => cmp_ascii_ci(index.entry_name(ai).as_bytes(), index.entry_name(bi).as_bytes()),
            SortColumn::Path => cmp_ascii_ci(index.entry_dir(ai).as_bytes(), index.entry_dir(bi).as_bytes())
                .then_with(|| cmp_ascii_ci(index.entry_name(ai).as_bytes(), index.entry_name(bi).as_bytes())),
            SortColumn::Size => index
                .entry_size(ai)
                .cmp(&index.entry_size(bi))
                .then_with(|| cmp_ascii_ci(index.entry_name(ai).as_bytes(), index.entry_name(bi).as_bytes())),
            SortColumn::Type => index
                .entry_ext_lower(ai)
                .cmp(&index.entry_ext_lower(bi))
                .then_with(|| cmp_ascii_ci(index.entry_name(ai).as_bytes(), index.entry_name(bi).as_bytes())),
            SortColumn::DateModified => index
                .entry_modified(ai)
                .cmp(&index.entry_modified(bi))
                .then_with(|| cmp_ascii_ci(index.entry_name(ai).as_bytes(), index.entry_name(bi).as_bytes())),
        };

        if asc { ord } else { ord.reverse() }
    });

    if generation.load(AtomicOrdering::Relaxed) != my_gen {
        return None;
    }

    Some((matches, parsed))
}

/// Finds byte ranges in `text` that match any highlight term (for bolding in UI).
pub fn find_highlight_ranges(text: &str, terms: &[String], match_case: bool) -> Vec<(usize, usize)> {
    if terms.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let hay_owned;
    let hay: &str = if match_case {
        text
    } else {
        hay_owned = text.to_lowercase();
        &hay_owned
    };

    // Only highlight if byte lengths match when lowercased (true for 99.99% of filenames)
    if hay.len() != text.len() {
        return Vec::new();
    }

    let mut ranges = Vec::new();
    for term in terms {
        if term.is_empty() {
            continue;
        }
        let mut start = 0;
        while let Some(pos) = hay[start..].find(term.as_str()) {
            let abs = start + pos;
            ranges.push((abs, abs + term.len()));
            start = abs + term.len().max(1);
        }
    }
    if ranges.len() > 1 {
        ranges.sort_unstable_by_key(|r| r.0);
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SearchFilter, SortColumn};
    use crate::index::FileIndex;
    use std::sync::atomic::AtomicU64;
    use std::time::Instant;

    fn sample_opts() -> SearchOptions {
        SearchOptions {
            match_case: false,
            match_whole_word: false,
            match_path: false,
            use_regex: false,
            filter: SearchFilter::Everything,
            sort_column: SortColumn::Name,
            sort_ascending: true,
        }
    }

    fn build_sample_index() -> FileIndex {
        let mut idx = FileIndex::new();
        let d1 = idx.get_or_insert_dir(r"C:\Projects\EverythingElse\src");
        let d2 = idx.get_or_insert_dir(r"C:\Users\Test\Documents");
        idx.add_entry(d1, "main.rs", 2048, 1_780_000_000, false);
        idx.add_entry(d1, "ZTest.cs.meta", 243, 1_780_000_100, false);
        idx.add_entry(d1, "ziptestdata.zip", 15_000, 1_780_000_200, false);
        idx.add_entry(d2, "test_notes.txt", 512, 1_780_000_300, false);
        idx.add_entry(d2, "TestFolder", 0, 1_780_000_400, true);
        idx
    }

    #[test]
    fn test_search_syntax_and_filters() {
        let idx = build_sample_index();
        let gen = AtomicU64::new(1);
        let opts = sample_opts();

        // Partial match
        let (res, _) = execute_search(&idx, "test", &opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 4);

        // Exclusion
        let (res, _) = execute_search(&idx, "test !zip", &opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 3);

        // Extension filter
        let (res, _) = execute_search(&idx, "ext:rs", &opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(idx.entry_name(res[0] as usize), "main.rs");

        // Folder only
        let (res, _) = execute_search(&idx, "folder: test", &opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(idx.entry_name(res[0] as usize), "TestFolder");

        // Size filter
        let (res, _) = execute_search(&idx, "size:>10kb", &opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(idx.entry_name(res[0] as usize), "ziptestdata.zip");

        // Regex
        let mut re_opts = opts.clone();
        re_opts.use_regex = true;
        let (res, _) = execute_search(&idx, r"^ZTest\.cs", &re_opts, &gen, 1).unwrap();
        assert_eq!(res.len(), 1);
    }

    #[test]
    fn test_search_performance_250k_entries() {
        let mut idx = FileIndex::new();
        for d in 0..500 {
            let dir_id = idx.get_or_insert_dir(&format!(r"C:\Data\Folder_{d}\Sub"));
            for f in 0..500 {
                let name = if f % 250 == 0 {
                    format!("target_test_file_{d}_{f}.rs")
                } else {
                    format!("document_item_{d}_{f}.txt")
                };
                idx.add_entry(dir_id, &name, (f as u64 + 1) * 1024, 1_780_000_000 + f as i64, false);
            }
        }
        assert_eq!(idx.active_count, 250_000);
        idx.sort_by_name_in_place();

        let gen = AtomicU64::new(1);
        let opts = sample_opts();
        let t0 = Instant::now();
        let (res, _) = execute_search(&idx, "target_test", &opts, &gen, 1).unwrap();
        let elapsed = t0.elapsed();

        assert_eq!(res.len(), 1000);
        println!("Searched 250,000 entries in {:?}", elapsed);
        assert!(elapsed.as_millis() < 500, "Search too slow: {:?}", elapsed);
    }
}
