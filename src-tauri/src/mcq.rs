use serde::{Deserialize, Serialize};

use crate::typing::normalize_for_typing;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McqOption {
    pub text: String,
    pub correct: bool,
}

#[derive(Debug, Clone)]
pub struct ParsedMcq {
    pub question: String,
    pub options: Vec<McqOption>,
    pub explanation: String,
}

fn unescape_basic_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn extract_tag_content(input: &str, open_tag: &str, close_tag: &str) -> Option<String> {
    let lower = input.to_ascii_lowercase();
    let start_idx = lower.find(open_tag)?;
    let content_start = start_idx + open_tag.len();
    let end_rel = lower[content_start..].find(close_tag)?;
    let raw = &input[content_start..content_start + end_rel];
    Some(normalize_for_typing(&unescape_basic_entities(raw)))
}

fn extract_answer_options(input: &str) -> Vec<McqOption> {
    let mut options = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b'<' && i + 1 < len && (bytes[i + 1] == b'a' || bytes[i + 1] == b'A') {
            // Ensure tag name is exactly `a` followed by `>` or whitespace
            let next_pos = i + 2;
            if next_pos < len
                && (bytes[next_pos] == b'>' || bytes[next_pos].is_ascii_whitespace())
            {
                if let Some(gt_rel) = input[next_pos..].find('>') {
                    let open_end = next_pos + gt_rel;
                    let attr_str = &input[next_pos..open_end];
                    let content_start = open_end + 1;

                    let rest_lower = input[content_start..].to_ascii_lowercase();
                    if let Some(close_rel) = rest_lower.find("</a>") {
                        let raw_text = &input[content_start..content_start + close_rel];
                        let clean_text = normalize_for_typing(&unescape_basic_entities(raw_text));
                        let attr_lower = attr_str.to_ascii_lowercase();
                        let is_correct = attr_lower.contains("correct=\"true\"")
                            || attr_lower.contains("correct='true'")
                            || attr_lower.contains("correct=true")
                            || attr_lower.split_whitespace().any(|tok| tok == "correct");

                        if !clean_text.is_empty() {
                            options.push(McqOption {
                                text: clean_text,
                                correct: is_correct,
                            });
                        }
                        i = content_start + close_rel + 4;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }

    options
}

/// Parses a single line in the format:
/// `<question>...</question><a>...</a><a correct="true">...</a><explanation>...</explanation>`
pub fn parse_mcq_line(raw_line: &str) -> Result<ParsedMcq, String> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() {
        return Err("Line is empty".into());
    }

    let question = extract_tag_content(trimmed, "<question>", "</question>")
        .filter(|q| !q.is_empty())
        .ok_or_else(|| "Missing or empty <question>...</question> tag".to_string())?;

    let options = extract_answer_options(trimmed);
    if options.len() < 2 {
        return Err("Need at least 2 <a>...</a> answer choices".into());
    }

    let correct_count = options.iter().filter(|o| o.correct).count();
    if correct_count < 1 {
        return Err("Expected at least 1 <a correct=\"true\"> option, found 0".into());
    }

    let explanation = extract_tag_content(trimmed, "<explanation>", "</explanation>")
        .filter(|e| e.chars().count() >= 20)
        .ok_or_else(|| {
            "Missing <explanation>...</explanation> tag (or explanation shorter than 20 chars)"
                .to_string()
        })?;

    Ok(ParsedMcq {
        question,
        options,
        explanation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exact_user_example() {
        let line = r#"<question>A company must keep customer data inside one country to satisfy data sovereignty rules. Which architectural decision is typically the first control used to meet this requirement?</question><a>Spreading the workload across several Availability Zones</a><a correct="true">Choosing a Region in that country</a><a>Serving the data through CloudFront edge locations in that country</a><a>Choosing whichever Region offers the lowest price</a><explanation>Data stored in a Region stays there unless it is explicitly copied or replicated elsewhere, so Region selection is often the first control for sovereignty. Spreading across Availability Zones improves resilience but does not decide which country holds the data, edge locations bring content delivery and DNS close to users rather than controlling residency, and picking the cheapest Region optimizes price while ignoring where the data must reside.</explanation>"#;

        let parsed = parse_mcq_line(line).unwrap();
        assert!(parsed.question.starts_with("A company must keep customer data"));
        assert_eq!(parsed.options.len(), 4);
        assert!(!parsed.options[0].correct);
        assert!(parsed.options[1].correct);
        assert_eq!(parsed.options[1].text, "Choosing a Region in that country");
        assert!(parsed.explanation.starts_with("Data stored in a Region"));
    }

    #[test]
    fn parses_multi_answer_and_two_option_questions() {
        let multi = r#"<question>Choose TWO controls for high availability.</question><a correct="true">Multi-AZ deployment</a><a>Single EC2 instance</a><a correct="true">Auto Scaling across AZs</a><a>Manual snapshots</a><a correct="false">Local instance store</a><explanation>Multi-AZ and Auto Scaling keep workloads available across Availability Zone failures.</explanation>"#;
        let parsed = parse_mcq_line(multi).unwrap();
        assert_eq!(parsed.options.len(), 5);
        assert_eq!(parsed.options.iter().filter(|o| o.correct).count(), 2);

        let two_opts = r#"<question>Is S3 regional?</question><a correct>Yes</a><a>No</a><explanation>Amazon S3 buckets are created within a specific AWS Region and store objects redundantly across AZs.</explanation>"#;
        let parsed2 = parse_mcq_line(two_opts).unwrap();
        assert_eq!(parsed2.options.len(), 2);
        assert!(parsed2.options[0].correct);
        assert!(!parsed2.options[1].correct);
    }

    #[test]
    fn rejects_missing_correct_answer_or_short_explanation() {
        let no_correct = "<question>Q?</question><a>One</a><a>Two</a><explanation>This explanation is plenty long enough to pass.</explanation>";
        assert!(parse_mcq_line(no_correct).is_err());

        let one_opt = "<question>Q?</question><a correct=\"true\">Only one</a><explanation>This explanation is plenty long enough to pass.</explanation>";
        assert!(parse_mcq_line(one_opt).is_err());

        let short_exp = "<question>Q?</question><a correct=\"true\">One</a><a>Two</a><explanation>Too short</explanation>";
        assert!(parse_mcq_line(short_exp).is_err());
    }
}
