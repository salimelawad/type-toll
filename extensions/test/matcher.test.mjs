import test from "node:test";
import assert from "node:assert/strict";
import { urlMatchesRule, urlMatchesAnyRule } from "../src/matcher.js";

test("domain-only rule blocks domain, subdomains, and all paths", () => {
  const rule = { host: "youtube.com", pathPrefix: null };
  assert.equal(urlMatchesRule("https://youtube.com", rule), true);
  assert.equal(urlMatchesRule("https://www.youtube.com/watch?v=123", rule), true);
  assert.equal(urlMatchesRule("https://m.youtube.com/shorts/abc", rule), true);
  assert.equal(urlMatchesRule("http://subdomain.youtube.com/feed", rule), true);
  assert.equal(urlMatchesRule("https://notyoutube.com/", rule), false);
});

test("domain+path rule blocks that path across subdomains but not other paths", () => {
  const rule = { host: "youtube.com", pathPrefix: "/shorts" };
  assert.equal(urlMatchesRule("https://youtube.com/shorts", rule), true);
  assert.equal(urlMatchesRule("https://youtube.com/shorts/abc123", rule), true);
  assert.equal(urlMatchesRule("https://subdomain.youtube.com/shorts", rule), true);
  assert.equal(urlMatchesRule("https://subdomain.youtube.com/Shorts/xyz", rule), true);
  assert.equal(urlMatchesRule("https://subdomain.youtube.com", rule), false);
  assert.equal(urlMatchesRule("https://subdomain.youtube.com/watch?v=1", rule), false);
  assert.equal(urlMatchesRule("https://youtube.com/shortstories", rule), false);
});

test("never blocks localhost or browser internal URLs", () => {
  const rules = [{ host: "youtube.com", pathPrefix: null }];
  assert.equal(urlMatchesAnyRule("http://127.0.0.1:47823/challenge", rules), false);
  assert.equal(urlMatchesAnyRule("chrome://extensions", rules), false);
  assert.equal(urlMatchesAnyRule("about:debugging", rules), false);
});
