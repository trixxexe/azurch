use crate::index::{FileEntry, FileId, FileIndex};
use chrono::Utc;
use memchr::memmem;
use rayon::prelude::*;
use regex::Regex;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterPreset {
    All,
    Files,
    Folders,
    Code,
    Docs,
    Media,
    Archives,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Relevance,
    Name,
    Size,
    Modified,
    Extension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone)]
pub enum Term {
    Substring {
        raw: String,
        lower: String,
    },
    Fuzzy(String),
    Exact {
        raw: String,
        lower: String,
    },
    Regex(Regex),
    Extension(Vec<String>),
    SizeRange {
        min: Option<u64>,
        max: Option<u64>,
    },
    ModifiedAfter(i64),
    ModifiedBefore(i64),
    PathContains(String),
    PathPrefix(String),
    OnlyFiles,
    OnlyFolders,
    OnlyEmpty,
}

#[derive(Debug, Clone)]
pub struct QueryClause {
    pub negated: bool,
    pub term: Term,
}

#[derive(Debug, Clone)]
pub struct ParsedQuery {
    /// OR-of-ANDs: each inner `Vec<QueryClause>` is an AND group; groups are ORed.
    pub or_groups: Vec<Vec<QueryClause>>,
    /// Mandatory AND clauses (UI filter pills, drive/folder scopes) that apply even across `OR`.
    pub required_clauses: Vec<QueryClause>,
    /// Extracted `content:` or `c:` search term if present.
    pub content_query: Option<String>,
    pub case_sensitive: bool,
    pub preset: FilterPreset,
    /// Directory/file names excluded across the entire path tree.
    pub exclusions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub id: FileId,
    pub score: i32,
    pub match_ranges: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total_matched: usize,
    pub elapsed_us: u64,
    pub content_query: Option<String>,
}

impl ParsedQuery {
    pub fn parse(input: &str, preset: FilterPreset, case_sensitive: bool) -> Self {
        Self::parse_with_exclusions(input, preset, case_sensitive, Vec::new())
    }

    pub fn parse_with_exclusions(
        input: &str,
        preset: FilterPreset,
        case_sensitive: bool,
        exclusions: Vec<String>,
    ) -> Self {
        let mut content_query: Option<String> = None;
        let mut or_groups: Vec<Vec<QueryClause>> = Vec::new();
        let mut current_and: Vec<QueryClause> = Vec::new();

        let tokens = tokenize(input);
        for tok in tokens {
            if tok == "|" || tok.eq_ignore_ascii_case("OR") {
                if !current_and.is_empty() {
                    or_groups.push(std::mem::take(&mut current_and));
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

            if let Some(cq) = strip_prefix_ci(body, "content:")
                .or_else(|| strip_prefix_ci(body, "c:"))
            {
                if !negated {
                    let clean = cq.trim_matches('"').to_string();
                    if !clean.is_empty() {
                        content_query = Some(clean);
                    }
                }
                continue;
            }

            if let Some(term) = parse_term(body, case_sensitive) {
                current_and.push(QueryClause { negated, term });
            }
        }

        if !current_and.is_empty() {
            or_groups.push(current_and);
        }

        let normalized_exclusions = exclusions
            .into_iter()
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();

        Self {
            or_groups,
            required_clauses: Vec::new(),
            content_query,
            case_sensitive,
            preset,
            exclusions: normalized_exclusions,
        }
    }

    /// Appends mandatory AND filter clauses (e.g. `dm:7d`, `size:>1mb`, `file:`)
    /// that every hit must satisfy regardless of `|` / `OR` operators in the main query.
    pub fn with_required_filters(mut self, required_input: &str) -> Self {
        for tok in tokenize(required_input) {
            if tok == "|" || tok.eq_ignore_ascii_case("OR") {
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
            if let Some(term) = parse_term(body, self.case_sensitive) {
                self.required_clauses.push(QueryClause { negated, term });
            }
        }
        self
    }

    /// Restricts results to entries equal to or strictly inside `scope_path`
    /// using normalized `/` separators and segment-boundary matching.
    pub fn with_scope_prefix(mut self, scope_path: Option<&str>) -> Self {
        if let Some(raw) = scope_path {
            let norm = normalize_path_filter(raw);
            if !norm.is_empty() {
                self.required_clauses.push(QueryClause {
                    negated: false,
                    term: Term::PathPrefix(norm),
                });
            }
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.or_groups.is_empty()
            && self.required_clauses.is_empty()
            && self.content_query.is_none()
            && self.preset == FilterPreset::All
            && self.exclusions.is_empty()
    }
}

#[inline]
fn normalize_path_filter(raw: &str) -> String {
    let mut s = raw.trim().trim_matches('"').replace('\\', "/").to_ascii_lowercase();
    while s.len() > 1 && s.ends_with('/') {
        // Keep drive roots like "d:/" intact so prefix matching matches only that drive.
        if s.len() == 3 && s.as_bytes()[1] == b':' {
            break;
        }
        s.pop();
    }
    s
}

#[inline]
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.as_bytes().get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix.as_bytes()) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut buf = String::new();
    let mut in_quotes = false;
    let mut in_regex = false;
    let mut prev_backslash = false;

    for ch in input.chars() {
        if in_regex {
            buf.push(ch);
            if ch == '/' && !prev_backslash {
                in_regex = false;
            }
            prev_backslash = ch == '\\' && !prev_backslash;
            continue;
        }
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                buf.push(ch);
            }
            '/' if !in_quotes && (buf.is_empty() || buf == "!") => {
                in_regex = true;
                prev_backslash = false;
                buf.push(ch);
            }
            c if c.is_whitespace() && !in_quotes => {
                if !buf.is_empty() {
                    tokens.push(std::mem::take(&mut buf));
                }
            }
            '|' if !in_quotes => {
                if !buf.is_empty() {
                    tokens.push(std::mem::take(&mut buf));
                }
                tokens.push("|".to_string());
            }
            _ => buf.push(ch),
        }
    }
    if !buf.is_empty() {
        tokens.push(buf);
    }
    tokens
}

fn parse_term(body: &str, case_sensitive: bool) -> Option<Term> {
    if body.eq_ignore_ascii_case("file:") {
        return Some(Term::OnlyFiles);
    }
    if body.eq_ignore_ascii_case("folder:") || body.eq_ignore_ascii_case("dir:") {
        return Some(Term::OnlyFolders);
    }
    if body.eq_ignore_ascii_case("empty:") {
        return Some(Term::OnlyEmpty);
    }

    if let Some(exts) = strip_prefix_ci(body, "ext:") {
        let list: Vec<String> = exts
            .split([';', ','])
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            return Some(Term::Extension(list));
        }
    }

    if let Some(p) = strip_prefix_ci(body, "path:").or_else(|| strip_prefix_ci(body, "parent:")) {
        let clean = normalize_path_filter(p);
        if !clean.is_empty() {
            return Some(Term::PathContains(clean));
        }
    }

    if let Some(sz) = strip_prefix_ci(body, "size:")
        && let Some((min, max)) = parse_size_filter(sz)
    {
        return Some(Term::SizeRange { min, max });
    }

    if let Some(dm) = strip_prefix_ci(body, "dm:") {
        let now = Utc::now().timestamp();
        let dm_low = dm.to_ascii_lowercase();
        if dm_low == "today" {
            return Some(Term::ModifiedAfter(now - 86_400));
        } else if dm_low == "yesterday" {
            return Some(Term::ModifiedAfter(now - 2 * 86_400));
        } else if dm_low == "thisweek" || dm_low == "week" {
            return Some(Term::ModifiedAfter(now - 7 * 86_400));
        } else if dm_low == "thismonth" || dm_low == "month" {
            return Some(Term::ModifiedAfter(now - 30 * 86_400));
        } else if let Some(days_str) = dm_low.strip_suffix('d')
            && let Ok(days) = days_str.parse::<i64>()
        {
            return Some(Term::ModifiedAfter(now - days * 86_400));
        } else if let Some(weeks_str) = dm_low.strip_suffix('w')
            && let Ok(weeks) = weeks_str.parse::<i64>()
        {
            return Some(Term::ModifiedAfter(now - weeks * 7 * 86_400));
        } else if let Some(months_str) = dm_low.strip_suffix('m')
            && let Ok(months) = months_str.parse::<i64>()
        {
            return Some(Term::ModifiedAfter(now - months * 30 * 86_400));
        } else if let Some(years_str) = dm_low.strip_suffix('y')
            && let Ok(years) = years_str.parse::<i64>()
        {
            return Some(Term::ModifiedAfter(now - years * 365 * 86_400));
        } else if let Some(hours_str) = dm_low.strip_suffix('h')
            && let Ok(hours) = hours_str.parse::<i64>()
        {
            return Some(Term::ModifiedAfter(now - hours * 3_600));
        }
    }

    if let Some(fz) = strip_prefix_ci(body, "fz:").or_else(|| body.strip_prefix('~')) {
        let clean = fz.trim_matches('"').to_ascii_lowercase();
        if !clean.is_empty() {
            return Some(Term::Fuzzy(clean));
        }
    }

    if body.len() > 2 && body.starts_with('/') && body.ends_with('/') {
        let pat = &body[1..body.len() - 1];
        let full_pat = if case_sensitive {
            pat.to_string()
        } else {
            format!("(?i){pat}")
        };
        if let Ok(re) = Regex::new(&full_pat) {
            return Some(Term::Regex(re));
        }
    }

    if body.len() >= 2 && body.starts_with('"') && body.ends_with('"') {
        let inner = body[1..body.len() - 1].to_string();
        if !inner.is_empty() {
            let lower = inner.to_ascii_lowercase();
            return Some(Term::Exact { raw: inner, lower });
        }
    }

    Some(Term::Substring {
        raw: body.to_string(),
        lower: body.to_ascii_lowercase(),
    })
}

fn parse_size_filter(s: &str) -> Option<(Option<u64>, Option<u64>)> {
    let s = s.trim();
    if let Some((a, b)) = s.split_once("..") {
        let a = a.trim();
        let b = b.trim();
        if a.is_empty() && b.is_empty() {
            return None;
        }
        let min = if a.is_empty() {
            None
        } else {
            Some(parse_bytes(a)?)
        };
        let max = if b.is_empty() {
            None
        } else {
            Some(parse_bytes(b)?)
        };
        return Some((min, max));
    }
    if let Some(rest) = s.strip_prefix(">=") {
        return Some((Some(parse_bytes(rest)?), None));
    }
    if let Some(rest) = s.strip_prefix('>') {
        return Some((Some(parse_bytes(rest)?.saturating_add(1)), None));
    }
    if let Some(rest) = s.strip_prefix("<=") {
        return Some((None, Some(parse_bytes(rest)?)));
    }
    if let Some(rest) = s.strip_prefix('<') {
        return Some((None, Some(parse_bytes(rest)?.saturating_sub(1))));
    }
    parse_bytes(s).map(|v| (Some(v), Some(v)))
}

fn parse_bytes(s: &str) -> Option<u64> {
    let s = s.trim().to_ascii_lowercase();
    let (num_str, mult): (&str, f64) = if let Some(n) = s.strip_suffix("gb") {
        (n, (1024u64 * 1024 * 1024) as f64)
    } else if let Some(n) = s.strip_suffix("mb") {
        (n, (1024u64 * 1024) as f64)
    } else if let Some(n) = s.strip_suffix("kb") {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix('b') {
        (n, 1.0)
    } else {
        (s.as_str(), 1.0)
    };
    let val = num_str.trim().parse::<f64>().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let bytes = val * mult;
    if bytes >= u64::MAX as f64 {
        Some(u64::MAX)
    } else {
        Some(bytes.round() as u64)
    }
}

#[inline]
fn ext_in_list(ext: &str, list: &[&str]) -> bool {
    !ext.is_empty() && list.iter().any(|cand| ext.eq_ignore_ascii_case(cand))
}

#[inline]
pub(crate) fn find_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    if needle_lower.is_empty() {
        return Some(0);
    }
    if haystack.len() < needle_lower.len() {
        return None;
    }
    let first_lo = needle_lower[0];
    let first_hi = first_lo.to_ascii_uppercase();
    let tail = &needle_lower[1..];
    let max_start = haystack.len() - needle_lower.len();
    let mut offset = 0usize;

    while offset <= max_start {
        let rel = if first_lo == first_hi {
            memchr::memchr(first_lo, &haystack[offset..=max_start])
        } else {
            memchr::memchr2(first_lo, first_hi, &haystack[offset..=max_start])
        }?;
        let pos = offset + rel;
        if tail.is_empty()
            || haystack[pos + 1..pos + 1 + tail.len()].eq_ignore_ascii_case(tail)
        {
            return Some(pos);
        }
        offset = pos + 1;
    }
    None
}

#[inline]
pub(crate) fn cmp_ascii_ci(a: &str, b: &str) -> std::cmp::Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let len = ab.len().min(bb.len());
    for i in 0..len {
        let ord = ab[i].to_ascii_lowercase().cmp(&bb[i].to_ascii_lowercase());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    ab.len().cmp(&bb.len())
}

#[inline]
fn matches_preset(preset: FilterPreset, entry: &FileEntry, ext: &str) -> bool {
    const CODE_EXTS: &[&str] = &[
        "rs", "ts", "tsx", "js", "jsx", "py", "go", "c", "cpp", "h", "hpp", "cs", "java", "kt",
        "swift", "zig", "toml", "yaml", "yml", "json", "sql", "sh", "ps1", "html", "css",
    ];
    const DOC_EXTS: &[&str] = &[
        "md", "txt", "pdf", "doc", "docx", "rtf", "odt", "csv", "xlsx", "pptx",
    ];
    const MEDIA_EXTS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "mp4", "mkv", "mov", "avi",
        "webm", "wmv", "mp3", "wav", "flac", "ogg", "m4a", "aac",
    ];
    const ARCHIVE_EXTS: &[&str] = &["zip", "7z", "rar", "tar", "gz", "xz", "zst", "iso"];

    match preset {
        FilterPreset::All => true,
        FilterPreset::Files => !entry.flags.is_dir(),
        FilterPreset::Folders => entry.flags.is_dir(),
        FilterPreset::Code => !entry.flags.is_dir() && ext_in_list(ext, CODE_EXTS),
        FilterPreset::Docs => !entry.flags.is_dir() && ext_in_list(ext, DOC_EXTS),
        FilterPreset::Media => !entry.flags.is_dir() && ext_in_list(ext, MEDIA_EXTS),
        FilterPreset::Archives => !entry.flags.is_dir() && ext_in_list(ext, ARCHIVE_EXTS),
    }
}

/// Evaluates `query` against `index`, returning up to `limit` top-scored results.
pub fn execute_query(index: &FileIndex, query: &ParsedQuery, limit: usize) -> SearchResponse {
    execute_query_sorted(index, query, limit, SortColumn::Relevance, SortDirection::Desc)
}

/// Evaluates `query` against `index` with explicit column sorting.
pub fn execute_query_sorted(
    index: &FileIndex,
    query: &ParsedQuery,
    limit: usize,
    sort_col: SortColumn,
    sort_dir: SortDirection,
) -> SearchResponse {
    let start = Instant::now();
    let entries = &index.entries;

    if query.or_groups.is_empty()
        && query.required_clauses.is_empty()
        && query.content_query.is_none()
        && sort_col == SortColumn::Relevance
    {
        let mut hits = Vec::with_capacity(limit.min(entries.len()));
        let mut matched = 0usize;
        let count_all = query.exclusions.is_empty() && query.preset == FilterPreset::All;
        for (idx, entry) in entries.iter().enumerate() {
            if entry.flags.is_deleted() {
                continue;
            }
            let id = FileId(idx as u32);
            if !count_all {
                let ext = index.entry_ext(entry);
                if !matches_preset(query.preset, entry, ext) {
                    continue;
                }
                if index.is_excluded(id, &query.exclusions) {
                    continue;
                }
            }
            matched += 1;
            if hits.len() < limit {
                hits.push(SearchHit {
                    id,
                    score: 0,
                    match_ranges: Vec::new(),
                });
            } else if count_all {
                break;
            }
        }
        return SearchResponse {
            total_matched: if count_all { index.active_count } else { matched },
            hits,
            elapsed_us: start.elapsed().as_micros() as u64,
            content_query: query.content_query.clone(),
        };
    }

    let content_files_only = query.content_query.is_some();
    let eval_entry = |(idx, entry): (usize, &FileEntry), path_scratch: &mut String| -> Option<SearchHit> {
        if entry.flags.is_deleted() {
            return None;
        }
        if content_files_only && entry.flags.is_dir() {
            return None;
        }
        let id = FileId(idx as u32);
        let ext = index.entry_ext(entry);
        if !matches_preset(query.preset, entry, ext) {
            return None;
        }

        let name = index.entry_name(entry);
        let mut required_score = 0i32;
        for clause in &query.required_clauses {
            let (m, s, _) = eval_term(
                index,
                id,
                entry,
                name,
                ext,
                &clause.term,
                query.case_sensitive,
                path_scratch,
            );
            let passed = if clause.negated { !m } else { m };
            if !passed {
                return None;
            }
            if !clause.negated {
                required_score += s;
            }
        }

        if query.or_groups.is_empty() {
            if index.is_excluded(id, &query.exclusions) {
                return None;
            }
            return Some(SearchHit {
                id,
                score: 10 + required_score,
                match_ranges: Vec::new(),
            });
        }

        let mut best_score = i32::MIN;
        let mut best_ranges = Vec::new();
        let mut matched_any_or = false;

        for and_group in &query.or_groups {
            let mut group_ok = true;
            let mut group_score = 0i32;
            let mut group_ranges = Vec::new();

            for clause in and_group {
                let (m, s, range) = eval_term(
                    index,
                    FileId(idx as u32),
                    entry,
                    name,
                    ext,
                    &clause.term,
                    query.case_sensitive,
                    path_scratch,
                );
                let passed = if clause.negated { !m } else { m };
                if !passed {
                    group_ok = false;
                    break;
                }
                if !clause.negated {
                    group_score += s;
                    if let Some(r) = range {
                        group_ranges.push(r);
                    }
                }
            }

            if group_ok {
                matched_any_or = true;
                if group_score > best_score {
                    best_score = group_score;
                    best_ranges = group_ranges;
                }
            }
        }

        if matched_any_or {
            // Defer parent-chain exclusion walk until after cheap name/ext/size match.
            if index.is_excluded(id, &query.exclusions) {
                return None;
            }
            // Slight boost for exact/prefix matches and shorter names
            let len_penalty = (name.len() as i32).min(60);
            Some(SearchHit {
                id,
                score: best_score + required_score - len_penalty / 4,
                match_ranges: best_ranges,
            })
        } else {
            None
        }
    };

    let mut all_hits: Vec<SearchHit> = if entries.len() > 8_192 {
        entries
            .par_iter()
            .enumerate()
            .map_init(String::new, |scratch, item| eval_entry(item, scratch))
            .flatten()
            .collect()
    } else {
        let mut scratch = String::new();
        entries
            .iter()
            .enumerate()
            .filter_map(|item| eval_entry(item, &mut scratch))
            .collect()
    };

    let total_matched = all_hits.len();
    let cmp_hits = |a: &SearchHit, b: &SearchHit| -> std::cmp::Ordering {
        let ord = match sort_col {
            SortColumn::Relevance => b.score.cmp(&a.score),
            SortColumn::Name => {
                let na = index.entry_name(&entries[a.id.0 as usize]);
                let nb = index.entry_name(&entries[b.id.0 as usize]);
                cmp_ascii_ci(na, nb)
            }
            SortColumn::Size => {
                let sa = entries[a.id.0 as usize].size;
                let sb = entries[b.id.0 as usize].size;
                sa.cmp(&sb)
            }
            SortColumn::Modified => {
                let ma = entries[a.id.0 as usize].modified_secs;
                let mb = entries[b.id.0 as usize].modified_secs;
                ma.cmp(&mb)
            }
            SortColumn::Extension => {
                let ea = index.entry_ext(&entries[a.id.0 as usize]);
                let eb = index.entry_ext(&entries[b.id.0 as usize]);
                cmp_ascii_ci(ea, eb)
            }
        };
        if sort_col == SortColumn::Relevance {
            ord
        } else if sort_dir == SortDirection::Desc {
            ord.reverse()
        } else {
            ord
        }
    };

    if all_hits.len() > limit {
        all_hits.select_nth_unstable_by(limit, cmp_hits);
        all_hits.truncate(limit);
    }
    all_hits.sort_unstable_by(cmp_hits);

    SearchResponse {
        hits: all_hits,
        total_matched,
        elapsed_us: start.elapsed().as_micros() as u64,
        content_query: query.content_query.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_term(
    index: &FileIndex,
    id: FileId,
    entry: &FileEntry,
    name: &str,
    ext: &str,
    term: &Term,
    case_sensitive: bool,
    path_scratch: &mut String,
) -> (bool, i32, Option<(usize, usize)>) {
    match term {
        Term::Substring { raw, lower } => {
            if case_sensitive {
                if let Some(pos) = memmem::find(name.as_bytes(), raw.as_bytes()) {
                    let bonus = if pos == 0 { 100 } else { 40 };
                    return (true, bonus, Some((pos, pos + raw.len())));
                }
                (false, 0, None)
            } else if let Some(pos) = find_ascii_ci(name.as_bytes(), lower.as_bytes()) {
                let bonus = if name.len() == lower.len() && pos == 0 {
                    200
                } else if pos == 0 {
                    100
                } else {
                    40
                };
                (true, bonus, Some((pos, pos + lower.len())))
            } else {
                (false, 0, None)
            }
        }
        Term::Fuzzy(needle) => fuzzy_match(name, needle),
        Term::Exact { raw, lower } => {
            if case_sensitive {
                if let Some(pos) = memmem::find(name.as_bytes(), raw.as_bytes()) {
                    (true, 150, Some((pos, pos + raw.len())))
                } else {
                    (false, 0, None)
                }
            } else if let Some(pos) = find_ascii_ci(name.as_bytes(), lower.as_bytes()) {
                (true, 150, Some((pos, pos + lower.len())))
            } else {
                (false, 0, None)
            }
        }
        Term::Regex(re) => {
            if let Some(m) = re.find(name) {
                (true, 80, Some((m.start(), m.end())))
            } else {
                (false, 0, None)
            }
        }
        Term::Extension(exts) => {
            let ok = !ext.is_empty() && exts.iter().any(|e| ext.eq_ignore_ascii_case(e));
            (ok, if ok { 30 } else { 0 }, None)
        }
        Term::SizeRange { min, max } => {
            if entry.flags.is_dir() {
                return (false, 0, None);
            }
            let ok =
                min.is_none_or(|m| entry.size >= m) && max.is_none_or(|m| entry.size <= m);
            (ok, 20, None)
        }
        Term::ModifiedAfter(ts) => (entry.modified_secs >= *ts, 20, None),
        Term::ModifiedBefore(ts) => (entry.modified_secs <= *ts, 20, None),
        Term::PathContains(needle) => {
            let ok = index.path_contains_lower(id, needle, path_scratch);
            (ok, 30, None)
        }
        Term::PathPrefix(prefix) => {
            let ok = index.path_has_prefix_lower(id, prefix, path_scratch);
            (ok, 30, None)
        }
        Term::OnlyFiles => (!entry.flags.is_dir(), 10, None),
        Term::OnlyFolders => (entry.flags.is_dir(), 10, None),
        Term::OnlyEmpty => (!entry.flags.is_dir() && entry.size == 0, 10, None),
    }
}

fn fuzzy_match(name: &str, needle_lower: &str) -> (bool, i32, Option<(usize, usize)>) {
    let mut needle_chars = needle_lower.chars().peekable();
    let Some(mut target) = needle_chars.next() else {
        return (true, 0, None);
    };

    let mut score = 0i32;
    let mut first_byte = None;
    let mut prev_char: Option<char> = None;
    let mut prev_matched_idx: Option<usize> = None;

    for (char_idx, (byte_idx, ch)) in name.char_indices().enumerate() {
        let ch_low = ch.to_ascii_lowercase();
        if ch_low == target {
            if first_byte.is_none() {
                first_byte = Some(byte_idx);
            }
            // Consecutive match bonus + word boundary bonus
            if char_idx == 0 || matches!(prev_char, Some('_' | '-' | '.' | ' ')) {
                score += 20;
            } else if prev_matched_idx == Some(char_idx - 1) {
                score += 15;
            } else {
                score += 4;
            }
            prev_matched_idx = Some(char_idx);
            let last_end_byte = byte_idx + ch.len_utf8();
            if let Some(next_target) = needle_chars.next() {
                target = next_target;
            } else {
                let range = first_byte.map(|s| (s, last_end_byte.min(name.len())));
                return (true, score, range);
            }
        }
        prev_char = Some(ch);
    }

    (false, 0, None)
}

