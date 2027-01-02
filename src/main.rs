#![forbid(unsafe_code)]

// SPDX-License-Identifier: GPL-3.0-or-later
//! grep-dctrl — grep Debian control files (dctrl-tools compatible CLI).

use sigmaos_grep_dctrl_lib::dctrl::{parse, regex_lite_match, Stanza};
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;

const HELP: &str = "Usage: grep-dctrl [OPTION...] FILTER [FILENAME...]
grep-dctrl -- grep Debian control files

  -!, --not                  Negate the following filters.
  -a, --and                  Conjunct filters.
      --compat               Override the effect of an earlier --ensure-dctrl
  -c, --count                Show only the count of matching paragraphs.
  -C, --copying              Print out the copyright license.
  -d                         Show only the first line of the \"Description\"
                             field from the matching paragraphs.
      --ensure-dctrl         Ensure that the output is in dctrl format
                             (overridden by -n)
      --eq                   Test for version number equality.
      --errorlevel=LEVEL     Set log level to LEVEL.
  -e, --eregex               Regard the pattern as an extended POSIX regular
                             expression.
  -F, --field=FIELD,FIELD,...   Restrict pattern matching to the FIELDs given.
      --ge                   Version number comparison: >=.
      --gt                   Version number comparison: >>.
      --ignore-parse-errors  Ignore parse errors
  -i, --ignore-case          Ignore case when looking for a match.
  -I, --invert-show          Show those fields that have NOT been selected with
                             -s
  -l, --files-with-matches   Show only the names of the files that contain
                             matching paragraphs.
  -L, --files-without-matches   Show only the names of the files that do not
                             contain matching paragraphs.
      --le                   Version number comparison: <=.
      --lt                   Version number comparison: <<.
  -n, --no-field-names       Suppress field names when showing specified
                             fields.
  -o, --or                   Disjunct filters.
      --pattern=PATTERN      Specify the pattern to search for
  -P                         This is a shorthand for -FPackage.
  -q, --quiet                Do not output to stdout.
  -r, --regex                Regard the pattern as a standard POSIX regular
                             expression.
  -s, --show-field=FIELD,FIELD,...
                             Show only the body of these fields from the
                             matching paragraphs.
  -S                         This is a shorthand for -FSource:Package.
  -v, --invert-match         Show only paragraphs that do not match.
  -w, --whole-pkg            Match only whole package names (this implies -e)
  -X, --exact-match          Do an exact match.
  -?, --help                 Give this help list
      --usage                Give a short usage message
  -V, --version              Print program version
";

const VERSION: &str = "grep-dctrl (dctrl-tools) 2.24\n\
Copyright (C) 1998-2006 Antti-Juhani Kaijanaho.\n\
License GPLv2+: GNU GPL version 2 or later <https://gnu.org/licenses/>.\n\
This is free software: you are free to change and redistribute it.\n";

#[derive(Clone, Copy, PartialEq)]
enum Comb {
    And,
    Or,
}

struct Filter {
    text: String,
    regex: bool,
    fields: Vec<String>,
    neg: bool,
    comb: Option<Comb>, // how this filter joins the previous one
    fixed: bool,        // --pattern/positional (only one allowed)
}

#[derive(Default)]
struct Opts {
    filters: Vec<Filter>,
    pending_fields: Vec<String>,
    pending_neg: bool,
    pending_comb: Option<Comb>,
    show_fields: Vec<String>,
    ignore_case: bool,
    invert: bool,
    count_only: bool,
    files_with_matches: bool,
    files_without_matches: bool,
    quiet: bool,
    desc_only: bool,
    no_field_names: bool,
    exact: bool,
    whole_pkg: bool,
    ver_cmp: Option<&'static str>,
    saw_positional: bool,
}

fn die2(prog: &str, msg: &str) -> ExitCode {
    eprintln!("{}: {}", prog, msg);
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().collect();
    let prog = argv[0].as_str();
    let mut o = Opts::default();
    let mut files: Vec<String> = Vec::new();
    let mut i = 1;
    let mut no_more = false;

    while i < argv.len() {
        let a = argv[i].clone();
        if no_more || a == "-" || !a.starts_with('-') {
            // positional: the FILTER only when no filter exists yet;
            // otherwise it is a filename
            if o.filters.is_empty() && !o.saw_positional {
                if let Err(c) = add_filter(&mut o, prog, a.clone(), false, true) {
                    return c;
                }
                o.saw_positional = true;
            } else {
                files.push(a);
            }
            i += 1;
            continue;
        }
        if a == "--" {
            no_more = true;
            i += 1;
            continue;
        }
        if let Some(body) = a.strip_prefix("--") {
            let (name, val) = match body.find('=') {
                Some(p) => (&body[..p], Some(body[p + 1..].to_string())),
                None => (body, None),
            };
            macro_rules! need {
                () => {
                    match val.clone() {
                        Some(v) => v,
                        None => {
                            i += 1;
                            match argv.get(i) {
                                Some(v) => v.clone(),
                                None => {
                                    return die2(
                                        prog,
                                        &format!("option '--{}' requires an argument", name),
                                    )
                                }
                            }
                        }
                    }
                };
            }
            match name {
                "help" => {
                    print!("{}", HELP);
                    return ExitCode::SUCCESS;
                }
                "usage" => {
                    println!("Usage: grep-dctrl [OPTION...] FILTER [FILENAME...]");
                    return ExitCode::SUCCESS;
                }
                "version" => {
                    print!("{}", VERSION);
                    return ExitCode::SUCCESS;
                }
                "not" => o.pending_neg = true,
                "and" => {
                    if o.filters.is_empty() {
                        return die2(prog, "unexpected '--and' in command line.");
                    }
                    o.pending_comb = Some(Comb::And);
                }
                "or" => {
                    if o.filters.is_empty() {
                        return die2(prog, "unexpected '--or' in command line.");
                    }
                    o.pending_comb = Some(Comb::Or);
                }
                "count" => o.count_only = true,
                "copying" => {
                    println!("grep-dctrl is part of dctrl-tools.");
                    return ExitCode::SUCCESS;
                }
                "invert-match" => o.invert = true,
                "ignore-case" => o.ignore_case = true,
                "quiet" | "silent" => o.quiet = true,
                "files-with-matches" => o.files_with_matches = true,
                "files-without-matches" => o.files_without_matches = true,
                "no-field-names" => o.no_field_names = true,
                "exact-match" => o.exact = true,
                "whole-pkg" => {
                    o.whole_pkg = true;
                    o.pending_fields.push("package".into());
                }
                "pattern" => {
                    let v = need!();
                    if let Err(c) = add_filter(&mut o, prog, v, false, true) {
                        return c;
                    }
                }
                "eregex" => {
                    let v = need!();
                    if let Err(c) = add_filter(&mut o, prog, v, true, false) {
                        return c;
                    }
                }
                "regex" => {
                    let v = need!();
                    if let Err(c) = add_filter(&mut o, prog, v, true, false) {
                        return c;
                    }
                }
                "field" => {
                    let v = need!();
                    for f in v.split(',') {
                        add_pending_field(&mut o, f);
                    }
                }
                "show-field" => {
                    let v = need!();
                    for f in v.split(',') {
                        o.show_fields.push(f.trim().to_ascii_lowercase());
                    }
                }
                "eq" | "ge" | "gt" | "le" | "lt" => {
                    o.ver_cmp = Some(match name {
                        "eq" => "eq",
                        "ge" => "ge",
                        "gt" => "gt",
                        "le" => "le",
                        _ => "lt",
                    });
                }
                "compat"
                | "ensure-dctrl"
                | "ignore-parse-errors"
                | "mmap"
                | "debug-optparse"
                | "errorlevel"
                | "invert-show" => {}
                _ => {
                    eprintln!("{}: unrecognized option '--{}'", prog, name);
                    eprintln!("Try '{} --help' for more information.", prog);
                    return ExitCode::from(2);
                }
            }
            i += 1;
            continue;
        }
        // short option cluster
        let chars: Vec<char> = a[1..].chars().collect();
        let mut j = 0usize;
        while j < chars.len() {
            let c = chars[j];
            macro_rules! sarg {
                () => {{
                    if j + 1 < chars.len() {
                        chars[j + 1..].iter().collect::<String>()
                    } else {
                        i += 1;
                        match argv.get(i) {
                            Some(v) => v.clone(),
                            None => {
                                eprintln!("{}: option requires an argument -- '{}'", prog, c);
                                eprintln!("Try '{} --help' for more information.", prog);
                                return ExitCode::from(2);
                            }
                        }
                    }
                }};
            }
            match c {
                '!' => o.pending_neg = true,
                'a' => {
                    if o.filters.is_empty() {
                        return die2(prog, "unexpected '-a' in command line.");
                    }
                    o.pending_comb = Some(Comb::And);
                }
                'o' => {
                    if o.filters.is_empty() {
                        return die2(prog, "unexpected '-o' in command line.");
                    }
                    o.pending_comb = Some(Comb::Or);
                }
                'c' => o.count_only = true,
                'C' => {
                    println!("grep-dctrl is part of dctrl-tools.");
                    return ExitCode::SUCCESS;
                }
                'd' => o.desc_only = true,
                'e' | 'r' => {
                    let v = sarg!();
                    if let Err(c) = add_filter(&mut o, prog, v, true, false) {
                        return c;
                    }
                    break;
                }
                'F' => {
                    let v = sarg!();
                    for f in v.split(',') {
                        add_pending_field(&mut o, f);
                    }
                    break;
                }
                'i' => o.ignore_case = true,
                'I' => {}
                'l' => o.files_with_matches = true,
                'L' => o.files_without_matches = true,
                'n' => o.no_field_names = true,
                'P' => add_pending_field(&mut o, "package"),
                'q' => o.quiet = true,
                's' => {
                    let v = sarg!();
                    for f in v.split(',') {
                        o.show_fields.push(f.trim().to_ascii_lowercase());
                    }
                    break;
                }
                'S' => {
                    for f in "source".split(',') {
                        add_pending_field(&mut o, f);
                    }
                    add_pending_field(&mut o, "package");
                }
                'v' => o.invert = true,
                'w' => {
                    o.whole_pkg = true;
                    add_pending_field(&mut o, "package");
                }
                'X' => o.exact = true,
                '?' => {
                    print!("{}", HELP);
                    return ExitCode::SUCCESS;
                }
                'V' => {
                    print!("{}", VERSION);
                    return ExitCode::SUCCESS;
                }
                _ => {
                    eprintln!("{}: invalid option -- '{}'", prog, c);
                    eprintln!("Try '{} --help' for more information.", prog);
                    return ExitCode::from(2);
                }
            }
            j += 1;
        }
        i += 1;
    }

    if o.filters.is_empty() {
        return die2(prog, "A pattern is mandatory.");
    }
    if o.no_field_names && o.show_fields.is_empty() && !o.desc_only {
        return die2(
            prog,
            "cannot suppress field names when showing whole paragraphs.",
        );
    }

    // version-comparison options consume the last pattern as the version
    if let Some(cmp) = o.ver_cmp {
        if let Some(f) = o.filters.pop() {
            return run_version_cmp(&o, &f.text, cmp, &files, prog);
        }
        return die2(prog, "A pattern is mandatory.");
    }

    run(&o, &files, prog)
}

fn add_pending_field(o: &mut Opts, f: &str) {
    let f = f.trim().to_ascii_lowercase();
    if !f.is_empty() && !o.pending_fields.contains(&f) {
        o.pending_fields.push(f);
    }
}

fn add_filter(
    o: &mut Opts,
    prog: &str,
    text: String,
    regex: bool,
    fixed: bool,
) -> Result<(), ExitCode> {
    if fixed && o.filters.iter().any(|f| f.fixed) {
        eprintln!(
            "{}: Multiple patterns for the same simple filter are not allowed.",
            prog
        );
        return Err(ExitCode::from(2));
    }
    if !o.filters.is_empty() && o.pending_comb.is_none() {
        eprintln!("{}: inconsistent modifiers of simple filters.", prog);
        return Err(ExitCode::from(2));
    }
    let f = Filter {
        text,
        regex,
        fields: std::mem::take(&mut o.pending_fields),
        neg: std::mem::take(&mut o.pending_neg),
        comb: o.pending_comb.take(),
        fixed,
    };
    o.filters.push(f);
    Ok(())
}

fn stanza_text(s: &Stanza) -> String {
    let mut out = String::new();
    for f in &s.order {
        let key = f.to_ascii_lowercase();
        out.push_str(f);
        out.push_str(": ");
        out.push_str(s.get(&key).unwrap_or(""));
        out.push('\n');
    }
    out
}

fn stanza_matches(s: &Stanza, o: &Opts) -> bool {
    let mut acc: Option<bool> = None;
    for f in &o.filters {
        let mut m = filter_match(s, f, o);
        if f.neg {
            m = !m;
        }
        acc = Some(match (acc, f.comb) {
            (None, _) => m,
            (Some(a), Some(Comb::And)) | (Some(a), None) => a && m,
            (Some(a), Some(Comb::Or)) => a || m,
        });
    }
    let mut result = acc.unwrap_or(false);
    if o.invert {
        result = !result;
    }
    result
}

fn filter_match(s: &Stanza, f: &Filter, o: &Opts) -> bool {
    // haystacks: field values if restricted, else whole-stanza text
    let hays: Vec<String> = if f.fields.is_empty() {
        vec![stanza_text(s)]
    } else {
        f.fields
            .iter()
            .filter_map(|fl| s.get(fl).map(str::to_string))
            .collect()
    };
    let pat = if o.whole_pkg {
        format!("^{}$", f.text)
    } else {
        f.text.clone()
    };
    let regex = f.regex || o.whole_pkg;
    hays.iter().any(|h| pat_matches(&pat, regex, h, o))
}

fn pat_matches(pat: &str, regex: bool, hay: &str, o: &Opts) -> bool {
    let (p, h) = if o.ignore_case {
        (pat.to_lowercase(), hay.to_lowercase())
    } else {
        (pat.to_string(), hay.to_string())
    };
    if regex {
        regex_lite_match(&p, &h)
    } else if o.exact {
        p == h
    } else {
        h.contains(&p)
    }
}

fn run(o: &Opts, files: &[String], prog: &str) -> ExitCode {
    let operands: Vec<String> = if files.is_empty() {
        vec!["-".to_string()]
    } else {
        files.to_vec()
    };
    let mut stdout = io::stdout().lock();
    let mut any_match = false;
    let mut total_count = 0usize;
    let mut status = 0u8;

    for fname in &operands {
        let data = if fname == "-" {
            let mut d = Vec::new();
            let _ = io::stdin().read_to_end(&mut d);
            d
        } else {
            match fs::read(fname) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{}: {}: {}", prog, fname, io_err(&e));
                    status = 1;
                    continue;
                }
            }
        };
        let text = String::from_utf8_lossy(&data);
        let stanzas = parse(&text);
        let matches: Vec<usize> = stanzas
            .iter()
            .enumerate()
            .filter(|(_, s)| stanza_matches(s, o))
            .map(|(i, _)| i)
            .collect();

        if o.count_only {
            total_count += matches.len();
            if !matches.is_empty() {
                any_match = true;
            }
            continue;
        }
        if o.files_with_matches {
            if !matches.is_empty() {
                any_match = true;
                let _ = writeln!(stdout, "{}", fname);
            }
            continue;
        }
        if o.files_without_matches {
            if matches.is_empty() {
                any_match = true;
                let _ = writeln!(stdout, "{}", fname);
            }
            continue;
        }
        if o.quiet {
            if !matches.is_empty() {
                any_match = true;
            }
            continue;
        }
        if !matches.is_empty() {
            any_match = true;
        }
        for &idx in &matches {
            let s = &stanzas[idx];
            if o.desc_only {
                if let Some(d) = s.get("description") {
                    let first = d.lines().next().unwrap_or("");
                    if o.no_field_names {
                        let _ = writeln!(stdout, "{}", first);
                    } else {
                        let _ = writeln!(stdout, "Description: {}", first);
                    }
                }
                continue;
            }
            if !o.show_fields.is_empty() {
                let single = o.show_fields.len() == 1;
                for f in &o.show_fields {
                    if let Some(v) = s.get(f) {
                        if o.no_field_names {
                            let _ = writeln!(stdout, "{}", v);
                        } else {
                            let _ = writeln!(stdout, "{}: {}", capitalize(f), v);
                        }
                    }
                }
                if !single {
                    let _ = writeln!(stdout);
                }
            } else {
                for f in &s.order {
                    let key = f.to_ascii_lowercase();
                    let _ = writeln!(stdout, "{}: {}", f, s.get(&key).unwrap_or(""));
                }
                let _ = writeln!(stdout);
            }
        }
    }

    if o.count_only {
        let _ = writeln!(stdout, "{}", total_count);
        return if status != 0 {
            ExitCode::from(status)
        } else {
            ExitCode::SUCCESS
        };
    }
    if any_match {
        ExitCode::from(status)
    } else {
        ExitCode::from(if status != 0 { status } else { 1 })
    }
}

fn capitalize(f: &str) -> String {
    let mut c = f.chars();
    match c.next() {
        Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn io_err(e: &io::Error) -> String {
    e.to_string()
        .split(" (os error")
        .next()
        .unwrap_or("")
        .to_string()
}

fn run_version_cmp(_o: &Opts, ver: &str, cmp: &str, files: &[String], prog: &str) -> ExitCode {
    let operands: Vec<String> = if files.is_empty() {
        vec!["-".to_string()]
    } else {
        files.to_vec()
    };
    let mut any = false;
    let mut out = io::stdout().lock();
    for fname in &operands {
        let data = if fname == "-" {
            let mut d = Vec::new();
            let _ = io::stdin().read_to_end(&mut d);
            d
        } else {
            match fs::read(fname) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{}: {}: {}", prog, fname, io_err(&e));
                    continue;
                }
            }
        };
        let text = String::from_utf8_lossy(&data);
        for s in parse(&text) {
            if let Some(v) = s.get("version") {
                let ord = vercmp(v, ver);
                let hit = match cmp {
                    "eq" => ord == 0,
                    "ge" => ord >= 0,
                    "gt" => ord > 0,
                    "le" => ord <= 0,
                    _ => ord < 0,
                };
                if hit {
                    any = true;
                    let _ = out.write_all(stanza_text(&s).as_bytes());
                    let _ = writeln!(out);
                }
            }
        }
    }
    if any {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Rough Debian version comparison (epoch:upstream-revision).
fn vercmp(a: &str, b: &str) -> i32 {
    fn split(v: &str) -> (i64, &str, &str) {
        let (epoch, rest) = match v.split_once(':') {
            Some((e, r)) => (e.parse().unwrap_or(0), r),
            None => (0, v),
        };
        let (up, rev) = match rest.rsplit_once('-') {
            Some((u, r)) => (u, r),
            None => (rest, ""),
        };
        (epoch, up, rev)
    }
    fn order(x: &str, y: &str) -> i32 {
        let xb = x.as_bytes();
        let yb = y.as_bytes();
        let (mut i, mut j) = (0, 0);
        while i < xb.len() || j < yb.len() {
            if i >= xb.len() {
                return -1;
            }
            if j >= yb.len() {
                return 1;
            }
            let xc = xb[i];
            let yc = yb[j];
            let xd = xc.is_ascii_digit();
            let yd = yc.is_ascii_digit();
            if xd && yd {
                let (mut xi, mut yj) = (i, j);
                while xi < xb.len() && xb[xi].is_ascii_digit() {
                    xi += 1;
                }
                while yj < yb.len() && yb[yj].is_ascii_digit() {
                    yj += 1;
                }
                let xv: u64 = xb[i..xi]
                    .iter()
                    .fold(0u64, |a, c| a * 10 + (c - b'0') as u64);
                let yv: u64 = yb[j..yj]
                    .iter()
                    .fold(0u64, |a, c| a * 10 + (c - b'0') as u64);
                if xv != yv {
                    return if xv < yv { -1 } else { 1 };
                }
                i = xi;
                j = yj;
            } else if xd != yd {
                return if xd { 1 } else { -1 };
            } else {
                if xc != yc {
                    return if xc < yc { -1 } else { 1 };
                }
                i += 1;
                j += 1;
            }
        }
        0
    }
    let (ea, ua, ra) = split(a);
    let (eb, ub, rb) = split(b);
    if ea != eb {
        return if ea < eb { -1 } else { 1 };
    }
    let o = order(ua, ub);
    if o != 0 {
        return o;
    }
    order(ra, rb)
}
