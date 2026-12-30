use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};
fn cli(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ranklute"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        child.stdin.take().unwrap().write_all(input).unwrap()
    }
    child.wait_with_output().unwrap()
}
#[test]
fn gate_uses_the_requested_probe_even_if_another_weight_would_work() {
    let fails = cli(&["sample.json", "--at", "7000", "--require-all"], &[]);
    assert_eq!(fails.status.code(), Some(1));
    let r: Value = serde_json::from_slice(&fails.stdout).unwrap();
    assert_eq!(r["probe_hits"], 2);
    assert_eq!(r["suggested"], 5616);
    let success = cli(
        &["-", "--at", "5616", "--require-all"],
        include_bytes!("sample.json"),
    );
    assert!(success.status.success());
}
#[test]
fn raw_response_and_utf8_bom() {
    let input = json!({"code":0,"data":{"chunks":[{"id":"guide","term_similarity":0.97,"vector_similarity":0.34,"content":"not public","document_id":"hidden-document"}]}});
    let data = format!("\u{feff}{input}");
    let out = cli(
        &[
            "-",
            "--target",
            "guide",
            "--k",
            "1",
            "--minimum",
            "0.97",
            "--require-all",
        ],
        data.as_bytes(),
    );
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains("not public") && !text.contains("hidden-document"));
    let r: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(r["probe"], 10000);
}
#[test]
fn rejects_malformed_inputs_and_ambiguous_flags() {
    for args in [
        &["-"][..],
        &["-", "--target", "x"],
        &["-", "--k", "1"],
        &["sample.json", "--minimum", "0.2"],
        &["sample.json", "--at", "10001"],
        &["sample.json", "--at", "0", "--at", "0"],
        &["sample.json", "--require-all", "--require-all"],
    ] {
        let data: &[u8] = if args.len() == 1 { b"{bad-json" } else { b"" };
        let out = cli(args, data);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}
#[test]
fn html_is_deterministic_and_existing_reports_are_preserved() {
    let path = std::env::temp_dir().join(format!(
        "ranklute-check-{}-{}.html",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let p = path.to_str().unwrap();
    let first = cli(&["sample.json", "--at", "7000", "--html", p], &[]);
    assert!(first.status.success());
    assert_eq!(
        cli(&["sample.json", "--at", "3000", "--html", p], &[])
            .status
            .code(),
        Some(2)
    );
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(bytes, include_bytes!("demo.html"));
}
