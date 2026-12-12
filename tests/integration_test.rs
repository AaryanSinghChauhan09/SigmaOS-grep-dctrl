use sigmaos_grep_dctrl_lib::dctrl::{parse, regex_lite_match, search, SearchOpts};

const PKG: &str = "Package: alpha\nVersion: 1.0-1\nArchitecture: amd64\n\nPackage: beta\nVersion: 2.0-1\nArchitecture: arm64\n\n";

#[test]
fn parses_stanzas_and_fields() {
    let s = parse(PKG);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].get("package"), Some("alpha"));
    assert_eq!(s[1].get("architecture"), Some("arm64"));
}

#[test]
fn substring_search() {
    let s = parse(PKG);
    let o = SearchOpts {
        patterns: vec!["alpha".into()],
        ..Default::default()
    };
    let r = search(&s, &o);
    assert_eq!(r.matches, vec![0]);
}

#[test]
fn regex_lite_matches() {
    assert!(regex_lite_match("V.r", "Version: 1.0"));
    assert!(regex_lite_match("^Package", "Package: x"));
    assert!(!regex_lite_match("^ack", "Package: x"));
    assert!(regex_lite_match("[0-9]+\\.[0-9]+", "v 1.2"));
}

#[test]
fn continuation_lines_keep_whitespace() {
    let s = parse("Package: x\nDescription: line one\n line two\n\n");
    assert_eq!(s[0].get("description").unwrap(), "line one\n line two");
}

#[test]
fn field_names_keep_original_case() {
    let s = parse("Package: x\nXBb-Field: y\n\n");
    assert_eq!(s[0].order, vec!["Package", "XBb-Field"]);
    assert_eq!(s[0].get("xbb-field"), Some("y"));
}
