use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("failed to run git");
    assert!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn setup_repo(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init"]);
    git(dir, &["config", "user.email", "test@test.com"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["checkout", "-b", "main"]);

    // Initial commit on main with an annotated file
    fs::write(
        dir.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    println!(\"{}\", x);\n}\n",
    )
    .unwrap();
    git(dir, &["add", "lib.rs"]);
    git(dir, &["commit", "-m", "initial"]);

    // Create a feature branch
    git(dir, &["checkout", "-b", "feature"]);
}

#[test]
fn detects_committed_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Make a committed change near the annotation
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n    println!(\"{}\", y);\n}\n",
    )
    .unwrap();
    git(repo, &["add", "lib.rs"]);
    git(repo, &["commit", "-m", "modify process"]);

    let files = marginalia::diff::changed_files(repo, "main").unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "lib.rs");
    assert!(!files[0].hunks.is_empty());
}

#[test]
fn detects_uncommitted_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Make an uncommitted (unstaged) change near the annotation
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n    println!(\"{}\", y);\n}\n",
    )
    .unwrap();

    // Do NOT commit — this is the bug scenario
    let files = marginalia::diff::changed_files(repo, "main").unwrap();
    assert_eq!(files.len(), 1, "should detect uncommitted changes");
    assert_eq!(files[0].path, "lib.rs");
    assert!(!files[0].hunks.is_empty());
}

#[test]
fn detects_staged_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Make a staged but uncommitted change
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n    println!(\"{}\", y);\n}\n",
    )
    .unwrap();
    git(repo, &["add", "lib.rs"]);

    // Staged but not committed
    let files = marginalia::diff::changed_files(repo, "main").unwrap();
    assert_eq!(files.len(), 1, "should detect staged changes");
    assert_eq!(files[0].path, "lib.rs");
    assert!(!files[0].hunks.is_empty());
}

fn marginalia_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_marginalia"))
}

fn run_marginalia(repo: &Path) -> std::process::Output {
    Command::new(marginalia_bin())
        .arg("--base")
        .arg("main")
        .current_dir(repo)
        .output()
        .expect("failed to run marginalia")
}

#[test]
fn dead_pattern_in_marginalia_file() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Add a .marginalia file with a pattern that matches no tracked files
    fs::write(
        repo.join(".marginalia"),
        "when src/**/*.go changes:\n  Check Go bindings.\n",
    )
    .unwrap();
    git(repo, &["add", ".marginalia"]);
    git(repo, &["commit", "-m", "add marginalia config"]);

    // Make a change so there are changed files
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        !output.status.success(),
        "marginalia should exit with error for dead pattern"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("matches no files"),
        "stderr should mention the dead pattern: {}",
        stderr
    );
    assert!(
        stderr.contains("src/**/*.go"),
        "stderr should include the pattern: {}",
        stderr
    );
}

#[test]
fn dead_pattern_in_source_file() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Add a file with a check-all that has a pattern matching no tracked files.
    let check_all = format!("// [check:{} nonexistent/**/*.xyz] Update the docs\nfn foo() {{}}\n", "all");
    fs::write(repo.join("notes.rs"), &check_all).unwrap();
    git(repo, &["add", "notes.rs"]);
    git(repo, &["commit", "-m", "add notes"]);

    // Make a change so there are changed files
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        !output.status.success(),
        "marginalia should exit with error for dead pattern in source file"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nonexistent/**/*.xyz"),
        "stderr should include the pattern: {}",
        stderr
    );
}

#[test]
fn orphan_ref_errors() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Add a file with [check:ref] but no matching [check:tag]
    fs::write(
        repo.join("decoder.rs"),
        "// [check:ref WireFormat]\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "decoder.rs"]);
    git(repo, &["commit", "-m", "add decoder"]);

    // Make a change so there are changed files
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        !output.status.success(),
        "marginalia should exit with error for orphan ref"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no matching [check:tag WireFormat]"),
        "stderr should mention the orphan ref: {}",
        stderr
    );
}

#[test]
fn orphan_ref_errors_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    fs::write(
        repo.join("decoder.rs"),
        "// [check:ref WireFormat]\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "decoder.rs"]);
    git(repo, &["commit", "-m", "add decoder"]);

    let output = Command::new(marginalia_bin())
        .args(["--base", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("failed to run marginalia");
    assert!(
        !output.status.success(),
        "marginalia should exit with error for orphan ref without changes"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no matching [check:tag WireFormat]"),
        "stderr should mention the orphan ref: {}",
        stderr
    );
}

// A Nix sandbox only has a fresh repository, without the base branch.
#[test]
fn orphan_ref_errors_without_base_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    fs::write(
        repo.join("decoder.rs"),
        "// [check:ref WireFormat]\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "decoder.rs"]);

    let output = Command::new(marginalia_bin())
        .args(["--base", "nonexistent"])
        .current_dir(repo)
        .output()
        .expect("failed to run marginalia");
    assert!(
        !output.status.success(),
        "marginalia should exit with error for orphan ref without a base branch"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no matching [check:tag WireFormat]"),
        "stderr should mention the orphan ref: {}",
        stderr
    );
}

#[test]
fn dead_pattern_errors_without_base_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    fs::write(
        repo.join(".marginalia"),
        "when nonexistent/**/*.xyz changes:\n  Update the docs\n",
    )
    .unwrap();

    let output = Command::new(marginalia_bin())
        .args(["--base", "nonexistent"])
        .current_dir(repo)
        .output()
        .expect("failed to run marginalia");
    assert!(
        !output.status.success(),
        "marginalia should exit with error for dead pattern without a base branch"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nonexistent/**/*.xyz"),
        "stderr should include the pattern: {}",
        stderr
    );
}

#[test]
fn missing_base_branch_is_fine_with_valid_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    let output = Command::new(marginalia_bin())
        .args(["--base", "nonexistent"])
        .current_dir(repo)
        .output()
        .expect("failed to run marginalia");
    assert!(output.status.success());
}

#[test]
fn lone_tag_is_fine() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // A [check:tag] without any ref or other tag is fine
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Keep in sync\nfn encode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "encoder.rs"]);
    git(repo, &["commit", "-m", "add encoder"]);

    // Make a change so there are changed files
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        output.status.success(),
        "marginalia should succeed with a lone tag: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn ref_activates_tag() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // A tag in encoder.rs and a ref in decoder.rs
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Keep in sync\nfn encode() {}\n",
    )
    .unwrap();
    fs::write(
        repo.join("decoder.rs"),
        "// [check:ref WireFormat]\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "encoder.rs", "decoder.rs"]);
    git(repo, &["commit", "-m", "add encoder and decoder"]);

    // Change near the ref — should activate the tag
    fs::write(
        repo.join("decoder.rs"),
        "// [check:ref WireFormat]\nfn decode() {\n    todo!()\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        output.status.success(),
        "marginalia should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("tag WireFormat"),
        "stdout should show activated tag: {}",
        stdout
    );
    assert!(
        stdout.contains("encoder.rs"),
        "stdout should mention encoder.rs: {}",
        stdout
    );
    assert!(
        stdout.contains("decoder.rs"),
        "stdout should mention decoder.rs: {}",
        stdout
    );
}

#[test]
fn tag_activates_counterpart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Add two files with matching [check:tag]
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Keep in sync\nfn encode() {}\n",
    )
    .unwrap();
    fs::write(
        repo.join("decoder.rs"),
        "// [check:tag WireFormat] Keep in sync\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "encoder.rs", "decoder.rs"]);
    git(repo, &["commit", "-m", "add encoder and decoder"]);

    // Change the encoder — should activate both tags
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Keep in sync\nfn encode() {\n    todo!()\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        output.status.success(),
        "marginalia should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("tag WireFormat"),
        "stdout should show activated tag: {}",
        stdout
    );
    // Both counterparts should appear
    assert!(
        stdout.contains("encoder.rs"),
        "stdout should mention encoder.rs: {}",
        stdout
    );
    assert!(
        stdout.contains("decoder.rs"),
        "stdout should mention decoder.rs: {}",
        stdout
    );
}

#[test]
fn two_tags_produce_one_message() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Two files with the same [check:tag], each with its own description
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Encoder side\nfn encode() {}\n",
    )
    .unwrap();
    fs::write(
        repo.join("decoder.rs"),
        "// [check:tag WireFormat] Decoder side\nfn decode() {}\n",
    )
    .unwrap();
    git(repo, &["add", "encoder.rs", "decoder.rs"]);
    git(repo, &["commit", "-m", "add encoder and decoder"]);

    // Change the encoder
    fs::write(
        repo.join("encoder.rs"),
        "// [check:tag WireFormat] Encoder side\nfn encode() {\n    todo!()\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        output.status.success(),
        "marginalia should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Should produce exactly one "---" separator (one check item)
    let separator_count = stdout.matches("---").count();
    assert_eq!(
        separator_count, 1,
        "two tags with the same name should produce one message, got {}:\n{}",
        separator_count, stdout
    );

    // Both locations should appear in the check list
    assert!(
        stdout.contains("encoder.rs:1"),
        "should list encoder.rs location: {}",
        stdout
    );
    assert!(
        stdout.contains("decoder.rs:1"),
        "should list decoder.rs location: {}",
        stdout
    );
}

#[test]
fn markdown_html_comments() {
    let source = "<!-- [check:all src/**/*.rs] Update examples -->\nSome text\n";
    let tokens = marginalia::comment_tokens("md").unwrap();
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    let anns = marginalia::annotations::extract_annotations(&comments, "README.md");
    assert_eq!(anns.len(), 1);
    assert_eq!(
        anns[0].kind,
        marginalia::annotations::CheckKind::All {
            pattern: "src/**/*.rs".to_string()
        }
    );
}

#[test]
fn hamlet_line_comments() {
    let tokens = marginalia::comment_tokens("hamlet").unwrap();
    let source = "$# [check:tag PrivacyPolicy] Check the privacy policy page.\n<div .block>\n  <h2>Privacy Policy\n";
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].line, 1);
    let anns = marginalia::annotations::extract_annotations(&comments, "privacy.hamlet");
    assert_eq!(anns.len(), 1);
    assert_eq!(
        anns[0].kind,
        marginalia::annotations::CheckKind::Tag {
            name: "PrivacyPolicy".to_string()
        }
    );
    assert_eq!(anns[0].description, "Check the privacy policy page.");
}

#[test]
fn hamlet_does_not_use_html_comments() {
    let tokens = marginalia::comment_tokens("hamlet").unwrap();
    // HTML comments in hamlet are output verbatim, not stripped — they are not comment syntax.
    let source = "<!-- [check] This should not be found -->\n$# [check] This should be found\n";
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].line, 2);
    assert_eq!(comments[0].text, "[check] This should be found");
}

#[test]
fn cassius_block_comments() {
    let tokens = marginalia::comment_tokens("cassius").unwrap();
    let source = "/* [check:tag Branding] Check the branding colors. */\nbody\n  color: #333\n";
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    let anns = marginalia::annotations::extract_annotations(&comments, "style.cassius");
    assert_eq!(anns.len(), 1);
    assert_eq!(
        anns[0].kind,
        marginalia::annotations::CheckKind::Tag {
            name: "Branding".to_string()
        }
    );
}

#[test]
fn lucius_block_comments() {
    let tokens = marginalia::comment_tokens("lucius").unwrap();
    let source = "/* [check:ref Branding] */\nbody {\n  color: #333;\n}\n";
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    let anns = marginalia::annotations::extract_annotations(&comments, "style.lucius");
    assert_eq!(anns.len(), 1);
    assert_eq!(
        anns[0].kind,
        marginalia::annotations::CheckKind::Ref {
            name: "Branding".to_string()
        }
    );
}

#[test]
fn julius_line_and_block_comments() {
    let tokens = marginalia::comment_tokens("julius").unwrap();
    let source = "// [check] Test the JS behavior in all browsers.\nfunction init() {}\n";
    let comments = marginalia::comments::extract_comments(source, &tokens);
    assert_eq!(comments.len(), 1);
    let anns = marginalia::annotations::extract_annotations(&comments, "app.julius");
    assert_eq!(anns.len(), 1);
    assert_eq!(anns[0].kind, marginalia::annotations::CheckKind::Check);
    assert_eq!(
        anns[0].description,
        "Test the JS behavior in all browsers."
    );
}

#[test]
fn custom_comments_for_txt_files() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Add a .marginalia config with custom comment syntax for .txt files
    fs::write(
        repo.join(".marginalia"),
        "base: main\ncomments for *.txt: --\n",
    )
    .unwrap();
    git(repo, &["add", ".marginalia"]);

    // Add a .txt file with a [check:tag] using -- comments
    fs::write(
        repo.join("routes.txt"),
        "-- [check:tag MyRoute] This route is hardcoded elsewhere.\n/my-route MyRouteR GET\n",
    )
    .unwrap();
    // Add a .rs file with a matching check:ref
    let ref_line = ["// [check", ":ref MyRoute]\n"].concat();
    fs::write(
        repo.join("link.rs"),
        format!("{}fn hardcoded_url() -> &'static str {{ \"/my-route\" }}\n", ref_line),
    )
    .unwrap();
    git(repo, &["add", "routes.txt", "link.rs"]);
    git(repo, &["commit", "-m", "add routes and link"]);

    // Change near the ref — should activate the tag
    fs::write(
        repo.join("link.rs"),
        format!("{}fn hardcoded_url() -> &'static str {{ \"/my-route/v2\" }}\n", ref_line),
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        output.status.success(),
        "marginalia should succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("tag MyRoute"),
        "stdout should show activated tag: {}",
        stdout
    );
    assert!(
        stdout.contains("routes.txt"),
        "stdout should mention routes.txt: {}",
        stdout
    );
}

#[test]
fn custom_comments_orphan_ref_in_txt_detected() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    setup_repo(repo);

    // Custom comment syntax for .txt
    fs::write(
        repo.join(".marginalia"),
        "base: main\ncomments for *.txt: --\n",
    )
    .unwrap();
    git(repo, &["add", ".marginalia"]);

    // A .txt file with a [check:ref] but no matching tag
    fs::write(
        repo.join("routes.txt"),
        "-- [check:ref NoSuchTag]\n/foo FooR GET\n",
    )
    .unwrap();
    git(repo, &["add", "routes.txt"]);
    git(repo, &["commit", "-m", "add orphan ref in txt"]);

    // Make a change so marginalia runs
    fs::write(
        repo.join("lib.rs"),
        "// [check] Ensure bounds are checked\nfn process(x: usize) {\n    let y = x + 1;\n}\n",
    )
    .unwrap();

    let output = run_marginalia(repo);
    assert!(
        !output.status.success(),
        "marginalia should fail for orphan ref in .txt"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("no matching [check:tag NoSuchTag]"),
        "stderr should mention the orphan ref: {}",
        stderr
    );
}
