/**
 * Matches a URL against a single normalized rule `{ host, pathPrefix }`.
 * Mirrors `src-tauri/src/matcher.rs` exactly:
 * - Domain-only (`youtube.com`): blocks `youtube.com`, `*.youtube.com`, and all paths.
 * - Domain + path (`youtube.com/shorts`): blocks `youtube.com/shorts*` and
 *   `*.youtube.com/shorts*` on path segment boundaries, without blocking `*.youtube.com`.
 */
export function urlMatchesRule(urlStr, rule) {
  if (!urlStr || !rule || !rule.host) return false;

  let parsed;
  try {
    parsed = new URL(urlStr);
  } catch {
    return false;
  }

  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return false;
  }

  const urlHost = parsed.hostname.replace(/\.$/, "").toLowerCase();
  if (urlHost === "localhost" || urlHost === "127.0.0.1" || urlHost === "::1") {
    return false;
  }

  const ruleHost = rule.host.toLowerCase();
  const hostMatches = urlHost === ruleHost || urlHost.endsWith("." + ruleHost);
  if (!hostMatches) {
    return false;
  }

  if (!rule.pathPrefix) {
    return true;
  }

  const rp = rule.pathPrefix.toLowerCase();
  const urlPath = parsed.pathname.toLowerCase();

  if (rp.includes("?")) {
    const full = parsed.search ? urlPath + parsed.search.toLowerCase() : urlPath;
    return full.startsWith(rp);
  }

  const normalizedUrlPath = urlPath.replace(/\/+$/, "") || "/";
  return normalizedUrlPath === rp || urlPath.startsWith(rp + "/");
}

export function urlMatchesAnyRule(urlStr, rules) {
  if (!Array.isArray(rules) || rules.length === 0) return false;
  for (const rule of rules) {
    if (urlMatchesRule(urlStr, rule)) return true;
  }
  return false;
}
