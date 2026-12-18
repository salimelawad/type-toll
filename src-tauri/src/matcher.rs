use url::Url;

/// Normalizes a user-supplied block pattern like:
/// - "youtube.com" -> ("youtube.com", None)
/// - "https://www.youtube.com/shorts/" -> ("youtube.com", Some("/shorts"))
/// - "subdomain.example.org/feed" -> ("subdomain.example.org", Some("/feed"))
pub fn parse_rule_pattern(raw: &str) -> Result<(String, Option<String>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Site pattern cannot be empty".into());
    }
    if trimmed.chars().any(|c| c.is_whitespace()) {
        return Err("Site pattern cannot contain spaces".into());
    }

    let without_wildcard = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    let candidate = if without_wildcard.contains("://") {
        without_wildcard.to_string()
    } else {
        format!("https://{}", without_wildcard)
    };

    let parsed = Url::parse(&candidate).map_err(|_| format!("Invalid site pattern: {}", raw))?;
    let mut host = parsed
        .host_str()
        .ok_or_else(|| format!("Missing domain in pattern: {}", raw))?
        .trim_end_matches('.')
        .to_ascii_lowercase();

    // Strip leading "www." when it's a subdomain of a domain (e.g. www.youtube.com -> youtube.com)
    if let Some(stripped) = host.strip_prefix("www.") {
        if stripped.contains('.') {
            host = stripped.to_string();
        }
    }

    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return Err(format!("Please enter a valid domain (e.g. youtube.com): {}", raw));
    }

    if host == "localhost" || host == "127.0.0.1" {
        return Err("Cannot block localhost".into());
    }

    let path_raw = parsed.path().trim_end_matches('/');
    let path_prefix = if path_raw.is_empty() || path_raw == "/" {
        if let Some(q) = parsed.query() {
            Some(format!("/?{}", q.to_ascii_lowercase()))
        } else {
            None
        }
    } else if let Some(q) = parsed.query() {
        Some(format!("{}?{}", path_raw.to_ascii_lowercase(), q.to_ascii_lowercase()))
    } else {
        Some(path_raw.to_ascii_lowercase())
    };

    Ok((host, path_prefix))
}

/// Checks whether a URL matches a normalized rule `(rule_host, rule_path_prefix)`.
///
/// Rules:
/// - `youtube.com` blocks `youtube.com`, `*.youtube.com`, and any path.
/// - `youtube.com/shorts` blocks `youtube.com/shorts*` and `*.youtube.com/shorts*`
///   (on path segment boundary), without blocking `*.youtube.com` or `*.youtube.com/watch`.
#[allow(dead_code)]
pub fn url_matches_rule(url_str: &str, rule_host: &str, rule_path_prefix: Option<&str>) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };

    match parsed.scheme() {
        "http" | "https" => {}
        _ => return false,
    }

    let Some(raw_host) = parsed.host_str() else {
        return false;
    };
    let url_host = raw_host.trim_end_matches('.').to_ascii_lowercase();

    // Never block loopback / local challenge server
    if url_host == "localhost" || url_host == "127.0.0.1" || url_host == "::1" {
        return false;
    }

    let host_matches = url_host == rule_host || url_host.ends_with(&format!(".{}", rule_host));
    if !host_matches {
        return false;
    }

    let Some(rule_path) = rule_path_prefix else {
        return true;
    };

    let url_path = parsed.path().to_ascii_lowercase();
    if rule_path.contains('?') {
        let full = match parsed.query() {
            Some(q) => format!("{}?{}", url_path, q.to_ascii_lowercase()),
            None => url_path,
        };
        full.starts_with(rule_path)
    } else {
        let normalized_url_path = url_path.trim_end_matches('/');
        normalized_url_path == rule_path
            || url_path.starts_with(&format!("{}/", rule_path))
    }
}

pub fn format_canonical_pattern(host: &str, path_prefix: Option<&str>) -> String {
    match path_prefix {
        Some(p) => format!("{}{}", host, p),
        None => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_blocks_subdomains_and_paths() {
        let (h, p) = parse_rule_pattern("youtube.com").unwrap();
        assert_eq!(h, "youtube.com");
        assert_eq!(p, None);

        assert!(url_matches_rule("https://youtube.com", &h, p.as_deref()));
        assert!(url_matches_rule("https://www.youtube.com/watch?v=1", &h, p.as_deref()));
        assert!(url_matches_rule("https://m.youtube.com/shorts/abc", &h, p.as_deref()));
        assert!(url_matches_rule("http://music.youtube.com/feed", &h, p.as_deref()));
        assert!(!url_matches_rule("https://notyoutube.com", &h, p.as_deref()));
        assert!(!url_matches_rule("https://example.com/?q=youtube.com", &h, p.as_deref()));
    }

    #[test]
    fn domain_with_path_blocks_path_across_subdomains_only() {
        let (h, p) = parse_rule_pattern("https://www.youtube.com/shorts/").unwrap();
        assert_eq!(h, "youtube.com");
        assert_eq!(p.as_deref(), Some("/shorts"));

        assert!(url_matches_rule("https://youtube.com/shorts", &h, p.as_deref()));
        assert!(url_matches_rule("https://youtube.com/shorts/xyz123", &h, p.as_deref()));
        assert!(url_matches_rule("https://subdomain.youtube.com/shorts", &h, p.as_deref()));
        assert!(url_matches_rule("https://subdomain.youtube.com/Shorts/abc", &h, p.as_deref()));
        assert!(!url_matches_rule("https://subdomain.youtube.com", &h, p.as_deref()));
        assert!(!url_matches_rule("https://subdomain.youtube.com/watch?v=1", &h, p.as_deref()));
        assert!(!url_matches_rule("https://youtube.com/shortstories", &h, p.as_deref()));
    }

    #[test]
    fn never_blocks_internal_or_localhost() {
        let (h, p) = parse_rule_pattern("reddit.com").unwrap();
        assert!(!url_matches_rule("chrome://extensions", &h, p.as_deref()));
        assert!(!url_matches_rule("http://127.0.0.1:47823/challenge", &h, p.as_deref()));
        assert!(parse_rule_pattern("localhost").is_err());
    }
}
