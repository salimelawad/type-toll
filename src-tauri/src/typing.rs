use serde::Serialize;

/// Normalizes typographic punctuation and line endings so users on standard keyboards
/// are never unfairly penalized by smart quotes or CRLF endings.
pub fn normalize_for_typing(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_cr = false;

    for ch in input.trim().chars() {
        match ch {
            '\r' => {
                out.push('\n');
                prev_cr = true;
            }
            '\n' => {
                if !prev_cr {
                    out.push('\n');
                }
                prev_cr = false;
            }
            '\u{2018}' | '\u{2019}' | '\u{2032}' => {
                out.push('\'');
                prev_cr = false;
            }
            '\u{201C}' | '\u{201D}' | '\u{2033}' => {
                out.push('"');
                prev_cr = false;
            }
            '\u{2013}' | '\u{2014}' => {
                out.push('-');
                prev_cr = false;
            }
            '\u{00A0}' => {
                out.push(' ');
                prev_cr = false;
            }
            _ => {
                out.push(ch);
                prev_cr = false;
            }
        }
    }

    out
}

/// Computes exact character-level Levenshtein edit distance in O(min(m, n)) memory.
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();

    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }

    let (short, long) = if a_chars.len() <= b_chars.len() {
        (&a_chars, &b_chars)
    } else {
        (&b_chars, &a_chars)
    };

    let mut prev: Vec<usize> = (0..=short.len()).collect();
    let mut curr: Vec<usize> = vec![0; short.len() + 1];

    for (i, &lc) in long.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &sc) in short.iter().enumerate() {
            let cost = usize::from(lc != sc);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[short.len()]
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypingEvaluation {
    pub passed: bool,
    pub distance: usize,
    pub target_len: usize,
    pub max_allowed_errors: usize,
    pub error_rate_percent: f64,
}

/// Evaluates whether the typed attempt satisfies the <= 5% error rate rule.
pub fn evaluate_attempt(target: &str, typed: &str) -> TypingEvaluation {
    let norm_target = normalize_for_typing(target);
    let norm_typed = normalize_for_typing(typed);

    let target_len = norm_target.chars().count();
    if target_len == 0 {
        return TypingEvaluation {
            passed: false,
            distance: 0,
            target_len: 0,
            max_allowed_errors: 0,
            error_rate_percent: 100.0,
        };
    }

    let distance = levenshtein_distance(&norm_target, &norm_typed);
    let max_allowed_errors = (target_len * 5) / 100;
    let passed = distance * 100 <= target_len * 5;
    let error_rate_percent = (distance as f64 / target_len as f64) * 100.0;

    TypingEvaluation {
        passed,
        distance,
        target_len,
        max_allowed_errors,
        error_rate_percent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_match_passes() {
        let eval = evaluate_attempt("Focus is a choice.", "Focus is a choice.");
        assert!(eval.passed);
        assert_eq!(eval.distance, 0);
    }

    #[test]
    fn five_percent_threshold_enforced() {
        // 100 characters -> up to 5 edits pass, 6 fail
        let target = "a".repeat(100);
        let five_errors = format!("{}{}", "b".repeat(5), "a".repeat(95));
        let six_errors = format!("{}{}", "b".repeat(6), "a".repeat(94));

        assert!(evaluate_attempt(&target, &five_errors).passed);
        assert!(!evaluate_attempt(&target, &six_errors).passed);
    }

    #[test]
    fn missed_space_counts_as_one_error() {
        let target = "The quick brown fox jumps over the lazy dog and keeps on running far away.";
        let typed = "The quick brownfox jumps over the lazy dog and keeps on running far away.";
        let eval = evaluate_attempt(target, typed);
        assert_eq!(eval.distance, 1);
        assert!(eval.passed);
    }

    #[test]
    fn smart_quotes_and_crlf_normalized() {
        let target = "It\u{2019}s a \u{201C}great\u{201D} day\u{2014}focus!\r\nSecond line.";
        let typed = "It's a \"great\" day-focus!\nSecond line.";
        let eval = evaluate_attempt(target, typed);
        assert_eq!(eval.distance, 0);
        assert!(eval.passed);
    }

    #[test]
    fn empty_target_never_passes() {
        assert!(!evaluate_attempt("   ", "").passed);
    }
}
