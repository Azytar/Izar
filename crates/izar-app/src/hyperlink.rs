//! Safe opening of OSC 8 hyperlink targets.
//!
//! A Ctrl+click is an explicit user request. The URI still comes from
//! terminal output, so only web and mail schemes are eligible and the
//! opener is spawned with an argv array (never through a shell).

use std::io;
use std::process::{Child, Command, Stdio};

/// True when `uri` may be handed to the system opener: an http, https or
/// mailto URI with no whitespace or control characters.
pub fn is_openable_uri(uri: &str) -> bool {
    if uri.is_empty() || uri.len() > 2048 || uri.chars().any(|ch| ch <= ' ' || ch == '\u{7f}') {
        return false;
    }
    let Some((scheme, rest)) = uri.split_once(':') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "https" => rest.starts_with("//") && rest.len() > 2,
        "mailto" => rest.contains('@'),
        _ => false,
    }
}

/// Spawns `xdg-open` for `uri` detached from the terminal's stdio.
/// The caller keeps the handle and reaps it when it exits.
pub fn spawn_open(uri: &str) -> io::Result<Child> {
    Command::new("xdg-open")
        .arg(uri)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::is_openable_uri;

    #[test]
    fn only_web_and_mail_schemes_open() {
        assert!(is_openable_uri("https://example.org/path?q=1"));
        assert!(is_openable_uri("http://127.0.0.1:8080/"));
        assert!(is_openable_uri("mailto:user@example.org"));
        assert!(!is_openable_uri("file:///etc/passwd"));
        assert!(!is_openable_uri("javascript:alert(1)"));
        assert!(!is_openable_uri("data:text/html;base64,AAAA"));
        assert!(!is_openable_uri("https://exa mple.org"));
        assert!(!is_openable_uri("https://example.org/\u{1b}[31m"));
        assert!(!is_openable_uri(""));
        assert!(!is_openable_uri("www.example.org"));
        assert!(!is_openable_uri("https://"));
    }
}
