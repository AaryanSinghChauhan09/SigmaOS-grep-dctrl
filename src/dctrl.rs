//! grep-dctrl(1)-compatible Debian control-file search.
//!
//! Parses RFC-822-style control files (Packages, Sources, .dsc,
//! .changes) into stanzas and applies grep-style pattern matching
//! with field selection, boolean operators, and context output.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;

/// One control-file stanza (paragraph).
#[derive(Debug, Clone, Default)]
pub struct Stanza {
    /// Ordered fields (name → values; multiline values joined with \n).
    pub fields: BTreeMap<String, String>,
    /// Field order as they appeared.
    pub order: Vec<String>,
    /// Byte offset of stanza start in source.
    pub offset: usize,
}

impl Stanza {
    /// Field value lookup (case-insensitive field names).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Parse a control file into stanzas. Handles `Field: value`,
/// continuation lines (leading whitespace), comments (#).
pub fn parse(text: &str) -> Vec<Stanza> {
    let mut stanzas = Vec::new();
    let mut cur: Option<Stanza> = None;
    let mut offset = 0usize;

    for (i, line) in text.split_inclusive('\n').enumerate() {
        let _ = i;
        let trimmed = line.trim_end_matches(['\n', '\r']);
        let is_blank = trimmed.trim().is_empty();
        if is_blank {
            if let Some(s) = cur.take() {
                stanzas.push(s);
            }
            offset += line.len();
            continue;
        }
        if cur.is_none() {
            cur = Some(Stanza {
                offset,
                ..Default::default()
            });
        }
        let s = cur.as_mut().unwrap();
        if trimmed.starts_with(' ') || trimmed.starts_with('\t') {
            // continuation — append to last field
            if let Some(last) = s.order.last().cloned() {
                let key = last.to_ascii_lowercase();
                if let Some(val) = s.fields.get_mut(&key) {
                    val.push('\n');
                    val.push_str(trimmed);
                }
            }
        } else if trimmed.starts_with('#') {
            // comment — skip
        } else if let Some(colon) = trimmed.find(':') {
            let orig = trimmed[..colon].trim().to_string();
            let name = orig.to_ascii_lowercase();
            let value = trimmed[colon + 1..].trim().to_string();
            if !s.fields.contains_key(&name) {
                s.order.push(orig);
            }
            s.fields.insert(name, value);
        }
        offset += line.len();
    }
    if let Some(s) = cur.take() {
        stanzas.push(s);
    }
    stanzas
}

// ---------- matching ----------

/// A search pattern: substring or regex-lite (`/re/` form).
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// Plain substring (case-sensitive).
    Substring(String),
    /// Case-insensitive substring.
    SubstringI(String),
    /// Field-restricted: `Field: regex` or `Field~regex`.
    Field {
        /// Field name (lowercased).
        field: String,
        /// Pattern text.
        pat: String,
        /// True when `~` (regex) was used.
        regex: bool,
    },
    /// Regex-lite pattern (supports `.` `*` `+` `?` `[]` `^` `$` `|`).
    Regex(String),
    /// Boolean AND of sub-patterns.
    And(Vec<Pattern>),
    /// Boolean OR.
    Or(Vec<Pattern>),
    /// Negation.
    Not(Box<Pattern>),
}

impl Pattern {
    /// Parse a grep-dctrl-style pattern expression.
    /// `&&`/`||`/`!` for boolean ops; `Field:value` / `Field~value`
    /// for field matches; `/regex/` for regex.
    pub fn parse(expr: &str) -> Pattern {
        let expr = expr.trim();
        // top-level || / && split (naive, no parens)
        if let Some((l, r)) = split_bool(expr, "||") {
            return Pattern::Or(vec![Pattern::parse(l), Pattern::parse(r)]);
        }
        if let Some((l, r)) = split_bool(expr, "&&") {
            return Pattern::And(vec![Pattern::parse(l), Pattern::parse(r)]);
        }
        if let Some(rest) = expr.strip_prefix('!') {
            return Pattern::Not(Box::new(Pattern::parse(rest)));
        }
        if expr.starts_with('/') && expr.ends_with('/') && expr.len() > 2 {
            return Pattern::Regex(expr[1..expr.len() - 1].to_string());
        }
        // Field:value or Field~value or Field=value
        for sep in [':', '~', '='] {
            if let Some(pos) = expr.find(sep) {
                let field = expr[..pos].trim();
                let val = expr[pos + 1..].trim();
                if is_field_name(field) && !val.is_empty() {
                    return Pattern::Field {
                        field: field.to_ascii_lowercase(),
                        pat: val.to_string(),
                        regex: sep == '~',
                    };
                }
            }
        }
        if expr.to_lowercase().contains("(?i)") || expr.contains("(?i") {
            return Pattern::SubstringI(expr.replace("(?i)", "").replace("(?i", ""));
        }
        Pattern::Substring(expr.to_string())
    }

    /// Does this pattern match a stanza?
    pub fn matches(&self, s: &Stanza) -> bool {
        match self {
            Pattern::Substring(p) => stanza_text(s).contains(p.as_str()),
            Pattern::SubstringI(p) => stanza_text(s).to_lowercase().contains(&p.to_lowercase()),
            Pattern::Field { field, pat, regex } => {
                let Some(v) = s.get(field) else { return false };
                if *regex {
                    regex_lite_match(pat, v)
                } else {
                    v.contains(pat.as_str())
                }
            }
            Pattern::Regex(r) => regex_lite_match(r, &stanza_text(s)),
            Pattern::And(ps) => ps.iter().all(|p| p.matches(s)),
            Pattern::Or(ps) => ps.iter().any(|p| p.matches(s)),
            Pattern::Not(p) => !p.matches(s),
        }
    }
}

fn is_field_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && s.chars().next().unwrap().is_ascii_alphabetic()
}

fn split_bool<'a>(expr: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    // find top-level occurrence (outside brackets/quotes — naive)
    let mut depth = 0i32;
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i + op.len() <= bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            _ => {}
        }
        if depth == 0 && &expr[i..i + op.len()] == op {
            return Some((&expr[..i], &expr[i + op.len()..]));
        }
        i += 1;
    }
    None
}

/// Concatenated searchable text of a stanza ("Field: value" lines).
fn stanza_text(s: &Stanza) -> String {
    s.order
        .iter()
        .map(|f| {
            let key = f.to_ascii_lowercase();
            format!(
                "{}: {}",
                f,
                s.fields.get(&key).map(String::as_str).unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------- regex-lite ----------

/// Minimal regex engine: literals, `.`, `*`, `+`, `?`, `[]`, `^`, `$`, `|`.
/// Not a full regex — covers grep-dctrl's common cases.
pub fn regex_lite_match(pattern: &str, text: &str) -> bool {
    // try each start position (unanchored unless ^)
    let anchored_start = pattern.starts_with('^');
    let pat = pattern.trim_start_matches('^');
    let bytes = text.as_bytes();
    if anchored_start {
        return regex_match_here(pat, bytes);
    }
    for i in 0..=bytes.len() {
        if regex_match_here(pat, &bytes[i..]) {
            return true;
        }
    }
    false
}

/// Match pattern against text prefix; returns true if pattern
/// consumed (possibly with trailing `$` requirement).
fn regex_match_here(pattern: &str, text: &[u8]) -> bool {
    let mut p = pattern.as_bytes();
    // strip trailing $
    let mut end_anchor = false;
    if p.last() == Some(&b'$') {
        end_anchor = true;
        p = &p[..p.len() - 1];
    }
    if end_anchor {
        // must match entire text
        return regex_full(p, text);
    }
    regex_prefix(p, text)
}

fn regex_prefix(pat: &[u8], text: &[u8]) -> bool {
    if pat.is_empty() {
        return true;
    }
    // alternation
    if let Some(pos) = find_top_alt(pat) {
        return regex_prefix(&pat[..pos], text) || regex_prefix(&pat[pos + 1..], text);
    }
    // parse one atom + quantifier
    let (atom, rest) = parse_atom(pat);
    let (min, max) = parse_quant(rest);
    let rest = &rest[quant_len(rest)..];
    // try counts greedily
    for count in (min..=max.min(64)).rev() {
        if count == 0 {
            if regex_prefix(rest, text) {
                return true;
            }
            continue;
        }
        // consume `count` atoms
        let mut t = text;
        let mut ok = true;
        for _ in 0..count {
            match atom_match(&atom, t) {
                Some(n) => t = &t[n..],
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && regex_prefix(rest, t) {
            return true;
        }
    }
    false
}

fn regex_full(pat: &[u8], text: &[u8]) -> bool {
    // $ anchor: pattern must consume entire text
    // try all prefix lengths
    regex_prefix(pat, text) && {
        // ensure the match reaches end — approximate by requiring
        // a full-match attempt
        full_match(pat, text)
    }
}

fn full_match(pat: &[u8], text: &[u8]) -> bool {
    // simple recursive full matcher
    if pat.is_empty() {
        return text.is_empty();
    }
    if let Some(pos) = find_top_alt(pat) {
        return full_match(&pat[..pos], text) || full_match(&pat[pos + 1..], text);
    }
    let (atom, rest) = parse_atom(pat);
    let (min, max) = parse_quant(rest);
    let rest = &rest[quant_len(rest)..];
    for count in (min..=max.min(64)).rev() {
        let mut t = text;
        let mut ok = true;
        for _ in 0..count {
            match atom_match(&atom, t) {
                Some(n) => t = &t[n..],
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && full_match(rest, t) {
            return true;
        }
    }
    false
}

enum Atom {
    Lit(u8),
    Any,
    Class { neg: bool, ranges: Vec<(u8, u8)> },
}

fn parse_atom(pat: &[u8]) -> (Atom, &[u8]) {
    match pat[0] {
        b'.' => (Atom::Any, &pat[1..]),
        b'[' => {
            let mut i = 1;
            let neg = pat.get(i) == Some(&b'^');
            if neg {
                i += 1;
            }
            let mut ranges = Vec::new();
            while i < pat.len() && pat[i] != b']' {
                if i + 2 < pat.len() && pat[i + 1] == b'-' && pat[i + 2] != b']' {
                    ranges.push((pat[i], pat[i + 2]));
                    i += 3;
                } else {
                    ranges.push((pat[i], pat[i]));
                    i += 1;
                }
            }
            (Atom::Class { neg, ranges }, &pat[(i + 1).min(pat.len())..])
        }
        b'\\' if pat.len() > 1 => (Atom::Lit(pat[1]), &pat[2..]),
        c => (Atom::Lit(c), &pat[1..]),
    }
}

fn parse_quant(rest: &[u8]) -> (usize, usize) {
    match rest.first() {
        Some(b'*') => (0, usize::MAX),
        Some(b'+') => (1, usize::MAX),
        Some(b'?') => (0, 1),
        Some(b'{') => {
            // {n} or {n,} or {n,m}
            let s = String::from_utf8_lossy(rest).to_string();
            if let Some(end) = s.find('}') {
                let inner = &s[1..end];
                let parts: Vec<&str> = inner.split(',').collect();
                let min: usize = parts[0].parse().unwrap_or(0);
                let max = if parts.len() > 1 && !parts[1].is_empty() {
                    parts[1].parse().unwrap_or(usize::MAX)
                } else if parts.len() > 1 {
                    usize::MAX
                } else {
                    min
                };
                return (min, max);
            }
            (1, 1)
        }
        _ => (1, 1),
    }
}

fn quant_len(rest: &[u8]) -> usize {
    match rest.first() {
        Some(b'*') | Some(b'+') | Some(b'?') => 1,
        Some(b'{') => {
            let s = String::from_utf8_lossy(rest).to_string();
            s.find('}').map(|e| e + 1).unwrap_or(0)
        }
        _ => 0,
    }
}

fn atom_match(atom: &Atom, text: &[u8]) -> Option<usize> {
    if text.is_empty() {
        return None;
    }
    match atom {
        Atom::Lit(c) => {
            if text[0] == *c {
                Some(1)
            } else {
                None
            }
        }
        Atom::Any => Some(1),
        Atom::Class { neg, ranges } => {
            let c = text[0];
            let hit = ranges.iter().any(|(lo, hi)| c >= *lo && c <= *hi);
            if hit != *neg {
                Some(1)
            } else {
                None
            }
        }
    }
}

fn find_top_alt(pat: &[u8]) -> Option<usize> {
    let mut depth = 0i32;
    for (i, &c) in pat.iter().enumerate() {
        match c {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'|' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

// ---------- grep-dctrl options ----------

/// Search options (subset of grep-dctrl flags).
#[derive(Debug, Clone, Default)]
pub struct SearchOpts {
    /// -i: case-insensitive.
    pub ignore_case: bool,
    /// -F: fixed strings (no regex).
    pub fixed: bool,
    /// -e patterns (positional patterns also allowed).
    pub patterns: Vec<String>,
    /// -s fields: restrict output to these fields.
    pub show_fields: Vec<String>,
    /// -n: show stanza number.
    pub stanza_numbers: bool,
    /// -A/-B/-C context (in stanzas).
    pub after: usize,
    /// -C context lines before each match (in stanzas).
    pub before: usize,
    /// -c: count only.
    pub count_only: bool,
    /// -l: list filenames (here: stanza offsets).
    pub files_with_matches: bool,
    /// -v: invert match.
    pub invert: bool,
    /// -o: disjunct patterns (default is conjunct).
    pub or_patterns: bool,
}

/// Result of a search.
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// Matching stanza indices.
    pub matches: Vec<usize>,
    /// Total stanzas scanned.
    pub total: usize,
}

/// Run a search over parsed stanzas.
pub fn search(stanzas: &[Stanza], opts: &SearchOpts) -> SearchResult {
    let pats: Vec<Pattern> = opts
        .patterns
        .iter()
        .map(|p| {
            if opts.fixed {
                Pattern::Substring(p.clone())
            } else {
                Pattern::parse(p)
            }
        })
        .collect();
    let mut matches = Vec::new();
    for (i, s) in stanzas.iter().enumerate() {
        let mut m = if opts.or_patterns {
            pats.iter().any(|p| pattern_hit(p, s, opts))
        } else {
            pats.iter().all(|p| pattern_hit(p, s, opts))
        };
        if opts.invert {
            m = !m;
        }
        if m {
            matches.push(i);
        }
    }
    SearchResult {
        matches,
        total: stanzas.len(),
    }
}

fn pattern_hit(p: &Pattern, s: &Stanza, opts: &SearchOpts) -> bool {
    if opts.ignore_case {
        // approximate case-insensitivity by lowering both sides
        match p {
            Pattern::Substring(sub) => stanza_text(s).to_lowercase().contains(&sub.to_lowercase()),
            Pattern::Field { field, pat, regex } => s
                .get(field)
                .map(|v| {
                    if *regex {
                        regex_lite_match(&pat.to_lowercase(), &v.to_lowercase())
                    } else {
                        v.to_lowercase().contains(&pat.to_lowercase())
                    }
                })
                .unwrap_or(false),
            _ => p.matches(s),
        }
    } else {
        p.matches(s)
    }
}

/// Format a stanza for output (-s field selection, -n numbering).
pub fn format_stanza(s: &Stanza, idx: usize, opts: &SearchOpts) -> String {
    let mut out = String::new();
    if opts.stanza_numbers {
        out.push_str(&format!("[{}] ", idx + 1));
    }
    if !opts.show_fields.is_empty() {
        for f in &opts.show_fields {
            if let Some(v) = s.get(f) {
                out.push_str(&format!("{}: {}\n", f, v));
            }
        }
    } else {
        for f in &s.order {
            let key = f.to_ascii_lowercase();
            out.push_str(&format!(
                "{}: {}\n",
                f,
                s.fields.get(&key).map(String::as_str).unwrap_or("")
            ));
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGES: &str = "\
Package: bash
Version: 5.2-1
Architecture: amd64
Depends: base-files, debianutils (>= 2.15)

Package: coreutils
Version: 9.1-1
Architecture: amd64
Depends: libc6 (>= 2.34)

Package: grep
Version: 3.8-1
Architecture: amd64
Depends: libc6 (>= 2.34), libpcre2-8-0
";

    #[test]
    fn parses_stanzas() {
        let stanzas = parse(PACKAGES);
        assert_eq!(stanzas.len(), 3);
        assert_eq!(stanzas[0].get("Package"), Some("bash"));
        assert_eq!(
            stanzas[2].get("Depends"),
            Some("libc6 (>= 2.34), libpcre2-8-0")
        );
    }

    #[test]
    fn substring_and_field_patterns() {
        let stanzas = parse(PACKAGES);
        let o = SearchOpts {
            patterns: vec!["Package: grep".into()],
            ..Default::default()
        };
        let r = search(&stanzas, &o);
        assert_eq!(r.matches, vec![2]);
        let o = SearchOpts {
            patterns: vec!["libc6".into()],
            ..Default::default()
        };
        let r2 = search(&stanzas, &o);
        assert_eq!(r2.matches.len(), 2);
    }

    #[test]
    fn boolean_patterns() {
        let stanzas = parse(PACKAGES);
        let o = SearchOpts {
            patterns: vec!["amd64 && !grep".into()],
            ..Default::default()
        };
        let r = search(&stanzas, &o);
        assert_eq!(r.matches, vec![0, 1]);
        let o2 = SearchOpts {
            patterns: vec!["bash || coreutils".into()],
            ..Default::default()
        };
        let r2 = search(&stanzas, &o2);
        assert_eq!(r2.matches.len(), 2);
    }

    #[test]
    fn regex_lite() {
        assert!(regex_lite_match("libc6 \\(>=", "Depends: libc6 (>= 2.34)"));
        assert!(regex_lite_match("^Package: gr.p$", "Package: grep"));
        assert!(!regex_lite_match("^Pack", "xPackage: grep"));
        assert!(regex_lite_match("[0-9]+\\.[0-9]+", "version 3.8"));
    }

    #[test]
    fn field_selection_output() {
        let stanzas = parse(PACKAGES);
        let o = SearchOpts {
            show_fields: vec!["Package".into(), "Version".into()],
            ..Default::default()
        };
        let out = format_stanza(&stanzas[0], 0, &o);
        assert_eq!(out, "Package: bash\nVersion: 5.2-1");
    }

    #[test]
    fn continuation_lines() {
        let text = "Package: x\nDepends: a,\n b,\n c\n\n";
        let stanzas = parse(text);
        assert!(stanzas[0].get("Depends").unwrap().contains('\n'));
        assert!(stanzas[0].get("Depends").unwrap().contains("b,"));
    }
}
