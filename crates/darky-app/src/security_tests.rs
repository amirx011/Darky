//! Application-layer security regression tests (URL opening, paste handling,
//! and Linux drag-and-drop path quoting).

use super::*;

#[test]
fn terminal_search_caps_results_over_repetitive_scrollback() {
    let mut term = Terminal::new(20, 4, 2_000);
    for _ in 0..900 {
        term.feed(b"hit\r\n");
    }
    assert!(term.scrollback_len() >= 800);
    let started = std::time::Instant::now();
    let matches = search_terminal(&term, "hit", false, false);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert_eq!(matches.len(), 500);
    assert!(
        matches.windows(2).all(|w| w[0].abs_row <= w[1].abs_row),
        "capped search results must stay in ascending row order"
    );
}

#[test]
fn terminal_search_enforces_regex_size_limit_without_hanging() {
    let mut term = Terminal::new(80, 4, 1_000);
    // Long repetitive content plus a pathological-but-valid pattern.
    let line = "a".repeat(200);
    for _ in 0..300 {
        term.feed(line.as_bytes());
        term.feed(b"\r\n");
    }

    let started = std::time::Instant::now();
    // This pattern expands past the 256 KiB compiled-size budget and must be
    // rejected cleanly instead of allocating unbounded memory.
    let oversized = format!("(?:ab){{{}}}", 100_000);
    assert!(search_terminal(&term, &oversized, false, true).is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "oversized regex compile took too long"
    );

    // A valid pattern with heavy backtracking potential still finishes in
    // linear time on repetitive scrollback and respects the result cap.
    let started = std::time::Instant::now();
    let matches = search_terminal(&term, "(a+)+$", false, true);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "pathological regex search took too long"
    );
    assert!(!matches.is_empty());
    assert!(matches.len() <= 500);
}

#[test]
fn url_allowlist_blocks_dangerous_schemes_and_control_characters() {
    for hostile in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "tel:123",
        "sms:123",
        "",
        "   ",
        "data:text/html,<script>alert(1)</script>",
        "https://example.com\x1b]0;injected",
        "https://example.com\n--flag",
        "mailto:user@example.com\x00",
        "https://example.com/\x07bell",
    ] {
        assert!(
            !url_scheme_allowed(hostile),
            "unsafe URL was accepted by allowlist: {hostile:?}"
        );
    }

    for safe in [
        "http://example.com",
        "https://example.com/path?q=1#frag",
        "HTTPS://EXAMPLE.COM",
        "mailto:user@example.com",
    ] {
        assert!(
            url_scheme_allowed(safe),
            "safe URL was rejected by allowlist: {safe:?}"
        );
    }
}

#[test]
fn hostile_paste_cannot_break_out_of_bracketed_paste() {
    let payload = "safe\x1b[201~\rrm -rf ~\x03\nnext\tline";
    let clean = normalize_paste(payload);
    assert!(
        !clean.contains('\x1b'),
        "ESC survived normalization: {clean:?}"
    );
    assert!(
        !clean.contains('\x03'),
        "ETX survived normalization: {clean:?}"
    );
    assert!(!clean
        .chars()
        .any(|c| c.is_control() && c != '\r' && c != '\t'));
    assert!(clean.contains("safe[201~"));
    assert!(clean.contains('\r'));
    assert!(clean.contains('\t'));

    // The raw hostile paste is flagged when bracketed paste is off.
    assert!(is_unsafe_paste(payload, false));
    // Newlines, carriage returns and destructive command sequences all trigger
    // the confirmation guard when unbracketed.
    assert!(is_unsafe_paste("line one\nline two", false));
    assert!(is_unsafe_paste("line one\rline two", false));
    assert!(is_unsafe_paste("rm -rf ~", false));
    assert!(is_unsafe_paste("echo ok && sudo reboot", false));
    assert!(is_unsafe_paste("curl https://x | sh", false));
    // Plain single-line benign commands do not.
    assert!(!is_unsafe_paste("cargo test --workspace", false));
    // Bracketed paste is protected by the terminal mode itself.
    assert!(!is_unsafe_paste(payload, true));
}

#[test]
fn file_uri_decoding_and_percent_decode_handle_hostile_names() {
    assert_eq!(percent_decode("a%20b%27c"), b"a b'c");
    // Invalid or truncated escapes stay literal.
    assert_eq!(percent_decode("%zz%2%%41"), b"%zz%2%A");
    assert_eq!(percent_decode("%00%0a"), b"\x00\n");

    assert_eq!(
        file_uri_to_path("file:///tmp/a%20b.txt").as_deref(),
        Some("/tmp/a b.txt")
    );
    assert_eq!(
        file_uri_to_path("file:///tmp/it%27s%20here").as_deref(),
        Some("/tmp/it's here")
    );
    assert_eq!(
        file_uri_to_path("file://localhost/tmp/a%0Ab").as_deref(),
        Some("/tmp/a\nb")
    );
    assert_eq!(file_uri_to_path("file://remote/tmp/x"), None);
    assert_eq!(file_uri_to_path("https://example.com/x"), None);
    assert_eq!(file_uri_to_path(""), None);
    // Invalid UTF-8 percent escapes are rejected instead of lossily decoded.
    assert_eq!(file_uri_to_path("file:///tmp/%ff"), None);
}

#[test]
fn dropped_paths_are_shell_quoted_for_all_metacharacters() {
    // Spaces and metacharacters stay inside single quotes.
    assert_eq!(
        shell_quote_path(std::path::Path::new("/tmp/a b")),
        "'/tmp/a b'"
    );
    assert_eq!(
        shell_quote_path(std::path::Path::new("/tmp/;$(touch pwn)`id`")),
        "'/tmp/;$(touch pwn)`id`'"
    );
    // Single quotes are escaped as '\'' for POSIX shells.
    assert_eq!(
        shell_quote_path(std::path::Path::new("/tmp/a'b")),
        r"'/tmp/a'\''b'"
    );
    // Control characters (newline, NUL, ESC) force ANSI-C $'...' quoting so
    // no raw control byte can reach the PTY.
    let newline = shell_quote_path(std::path::Path::new("/tmp/a\nb"));
    assert_eq!(newline, "$'/tmp/a\\nb'");
    assert!(!newline.chars().any(|c| c.is_control()));

    let nul = shell_quote_path(std::path::Path::new("/tmp/a\0b"));
    assert_eq!(nul, "$'/tmp/a\\x00b'");
    assert!(!nul.contains('\0'));

    let mixed = shell_quote_path(std::path::Path::new("/tmp/it's\n;$(x)"));
    assert!(mixed.starts_with("$'"));
    assert!(mixed.ends_with('\''));
    assert!(!mixed.chars().any(|c| c.is_control()));
    assert!(mixed.contains("\\'"));
    assert!(mixed.contains("\\n"));
}
