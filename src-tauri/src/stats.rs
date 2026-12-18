use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::Serialize;

use crate::config::{McqAttempt, McqQuestion};
use crate::mcq::McqOption;

pub const UNGROUPED_LABEL: &str = "Ungrouped";

pub fn resolve_group_name(label: Option<&str>) -> String {
    match label.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s.to_string(),
        None => UNGROUPED_LABEL.to_string(),
    }
}

pub fn attempt_local_date(attempt: &McqAttempt) -> NaiveDate {
    if !attempt.local_date.is_empty() {
        if let Ok(d) = NaiveDate::parse_from_str(&attempt.local_date, "%Y-%m-%d") {
            return d;
        }
    }
    attempt.answered_at.with_timezone(&Local).date_naive()
}

fn round_1dp(val: f64) -> f64 {
    (val * 10.0).round() / 10.0
}

fn calc_pct(correct: usize, total: usize) -> Option<f64> {
    if total == 0 {
        None
    } else {
        Some(round_1dp((correct as f64 * 100.0) / total as f64))
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McqStatsSummary {
    pub total_attempts: usize,
    pub total_correct: usize,
    pub today_attempts: usize,
    pub today_correct: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupStats {
    pub group: String,
    pub question_count: usize,
    pub attempted_question_count: usize,
    pub total_attempts: usize,
    pub correct_attempts: usize,
    pub incorrect_attempts: usize,
    pub accuracy_pct: Option<f64>,
    pub incorrect_pct: Option<f64>,
    pub today_attempts: usize,
    pub today_correct: usize,
    pub today_pct: Option<f64>,
    pub last_7d_attempts: usize,
    pub last_7d_correct: usize,
    pub last_7d_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStatPoint {
    pub date: String,
    pub total: usize,
    pub correct: usize,
    pub incorrect: usize,
    pub daily_pct: Option<f64>,
    pub rolling_7d_total: usize,
    pub rolling_7d_correct: usize,
    pub rolling_7d_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionStat {
    pub question_id: String,
    pub question: String,
    pub group: String,
    pub options: Vec<McqOption>,
    pub explanation: String,
    pub total_attempts: usize,
    pub correct_attempts: usize,
    pub incorrect_attempts: usize,
    pub accuracy_pct: f64,
    pub miss_rate_pct: f64,
    pub recent_results: Vec<bool>,
    pub last_answered_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McqStatsReport {
    pub today: String,
    pub selected_group: Option<String>,
    pub overall: GroupStats,
    pub groups: Vec<GroupStats>,
    pub daily_series: Vec<DailyStatPoint>,
    pub question_stats: Vec<QuestionStat>,
}

pub fn build_mcq_stats_summary(attempts: &[McqAttempt], today: NaiveDate) -> McqStatsSummary {
    let mut summary = McqStatsSummary::default();
    for a in attempts {
        summary.total_attempts += 1;
        if a.correct {
            summary.total_correct += 1;
        }
        if attempt_local_date(a) == today {
            summary.today_attempts += 1;
            if a.correct {
                summary.today_correct += 1;
            }
        }
    }
    summary
}

pub fn build_mcq_stats_report(
    questions: &[McqQuestion],
    attempts: &[McqAttempt],
    group_filter: Option<&str>,
    days: u32,
) -> McqStatsReport {
    let today = Local::now().date_naive();
    build_mcq_stats_report_at(questions, attempts, group_filter, days, today)
}

pub fn resolve_attempt_group(
    attempt: &McqAttempt,
    questions_by_id: &HashMap<&str, &McqQuestion>,
) -> String {
    if let Some(q) = questions_by_id.get(attempt.question_id.as_str()) {
        resolve_group_name(q.batch_label.as_deref())
    } else {
        resolve_group_name(attempt.group_label.as_deref())
    }
}

pub fn build_mcq_stats_report_at(
    questions: &[McqQuestion],
    attempts: &[McqAttempt],
    group_filter: Option<&str>,
    days: u32,
    today: NaiveDate,
) -> McqStatsReport {
    let normalized_filter = group_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let questions_by_id: HashMap<&str, &McqQuestion> =
        questions.iter().map(|q| (q.id.as_str(), q)).collect();

    let mut all_group_names: BTreeSet<String> = BTreeSet::new();
    let mut group_question_counts: HashMap<String, usize> = HashMap::new();
    for q in questions {
        let g = resolve_group_name(q.batch_label.as_deref());
        all_group_names.insert(g.clone());
        *group_question_counts.entry(g).or_insert(0) += 1;
    }

    #[derive(Default)]
    struct GroupAcc {
        attempted_qids: HashSet<String>,
        total: usize,
        correct: usize,
        today_total: usize,
        today_correct: usize,
        last7_total: usize,
        last7_correct: usize,
    }

    let window_7d_start = today - Duration::days(6);

    let mut group_accs: HashMap<String, GroupAcc> = HashMap::new();
    let mut overall_acc = GroupAcc::default();
    let mut filtered_daily_counts: HashMap<NaiveDate, (usize, usize)> = HashMap::new();
    let mut earliest_filtered_date: Option<NaiveDate> = None;
    let mut per_question_attempts: HashMap<&str, Vec<&McqAttempt>> = HashMap::new();

    for attempt in attempts {
        let g = resolve_attempt_group(attempt, &questions_by_id);
        let d = attempt_local_date(attempt);
        let is_today = d == today;
        let is_last7 = d >= window_7d_start && d <= today;
        let is_active_question = questions_by_id.contains_key(attempt.question_id.as_str());

        all_group_names.insert(g.clone());

        // Update overall rollup
        overall_acc.total += 1;
        if attempt.correct {
            overall_acc.correct += 1;
        }
        if is_active_question {
            overall_acc.attempted_qids.insert(attempt.question_id.clone());
        }
        if is_today {
            overall_acc.today_total += 1;
            if attempt.correct {
                overall_acc.today_correct += 1;
            }
        }
        if is_last7 {
            overall_acc.last7_total += 1;
            if attempt.correct {
                overall_acc.last7_correct += 1;
            }
        }

        // Update per-group rollup
        let gacc = group_accs.entry(g.clone()).or_default();
        gacc.total += 1;
        if attempt.correct {
            gacc.correct += 1;
        }
        if is_active_question {
            gacc.attempted_qids.insert(attempt.question_id.clone());
        }
        if is_today {
            gacc.today_total += 1;
            if attempt.correct {
                gacc.today_correct += 1;
            }
        }
        if is_last7 {
            gacc.last7_total += 1;
            if attempt.correct {
                gacc.last7_correct += 1;
            }
        }

        let matches_filter = match normalized_filter.as_deref() {
            Some(target) => g == target,
            None => true,
        };

        if matches_filter {
            let entry = filtered_daily_counts.entry(d).or_insert((0, 0));
            entry.0 += 1;
            if attempt.correct {
                entry.1 += 1;
            }
            if earliest_filtered_date.map(|e| d < e).unwrap_or(true) {
                earliest_filtered_date = Some(d);
            }
            if is_active_question {
                per_question_attempts
                    .entry(attempt.question_id.as_str())
                    .or_default()
                    .push(attempt);
            }
        }
    }

    let make_group_stats = |name: String, q_count: usize, acc: &GroupAcc| -> GroupStats {
        let incorrect = acc.total.saturating_sub(acc.correct);
        GroupStats {
            group: name,
            question_count: q_count,
            attempted_question_count: acc.attempted_qids.len(),
            total_attempts: acc.total,
            correct_attempts: acc.correct,
            incorrect_attempts: incorrect,
            accuracy_pct: calc_pct(acc.correct, acc.total),
            incorrect_pct: calc_pct(incorrect, acc.total),
            today_attempts: acc.today_total,
            today_correct: acc.today_correct,
            today_pct: calc_pct(acc.today_correct, acc.today_total),
            last_7d_attempts: acc.last7_total,
            last_7d_correct: acc.last7_correct,
            last_7d_pct: calc_pct(acc.last7_correct, acc.last7_total),
        }
    };

    let overall = make_group_stats("All Groups".to_string(), questions.len(), &overall_acc);

    let empty_acc = GroupAcc::default();
    let mut groups: Vec<GroupStats> = all_group_names
        .into_iter()
        .map(|name| {
            let q_count = group_question_counts.get(&name).copied().unwrap_or(0);
            let acc = group_accs.get(&name).unwrap_or(&empty_acc);
            make_group_stats(name, q_count, acc)
        })
        .collect();

    groups.sort_by(|a, b| {
        b.total_attempts
            .cmp(&a.total_attempts)
            .then_with(|| a.group.to_ascii_lowercase().cmp(&b.group.to_ascii_lowercase()))
    });

    // Build daily series + 7-day rolling accuracy moving average
    let span_days: i64 = if days == 0 {
        match earliest_filtered_date {
            Some(first) if first <= today => ((today - first).num_days() + 1).clamp(14, 365),
            _ => 14,
        }
    } else {
        (days as i64).clamp(7, 365)
    };

    let start_date = today - Duration::days(span_days - 1);
    let mut daily_series = Vec::with_capacity(span_days as usize);
    for i in 0..span_days {
        let d = start_date + Duration::days(i);
        let (total, correct) = filtered_daily_counts.get(&d).copied().unwrap_or((0, 0));
        let incorrect = total.saturating_sub(correct);

        let mut r_total = 0usize;
        let mut r_correct = 0usize;
        for offset in 0..7i64 {
            let wd = d - Duration::days(offset);
            if let Some(&(t, c)) = filtered_daily_counts.get(&wd) {
                r_total += t;
                r_correct += c;
            }
        }

        daily_series.push(DailyStatPoint {
            date: d.format("%Y-%m-%d").to_string(),
            total,
            correct,
            incorrect,
            daily_pct: calc_pct(correct, total),
            rolling_7d_total: r_total,
            rolling_7d_correct: r_correct,
            rolling_7d_pct: calc_pct(r_correct, r_total),
        });
    }

    // Build per-question stats (active questions with at least 1 attempt in filter)
    let mut question_stats: Vec<QuestionStat> = Vec::with_capacity(per_question_attempts.len());
    for (qid, mut q_attempts) in per_question_attempts {
        let Some(&q) = questions_by_id.get(qid) else {
            continue;
        };
        q_attempts.sort_by_key(|a| a.answered_at);
        let total = q_attempts.len();
        let correct = q_attempts.iter().filter(|a| a.correct).count();
        let incorrect = total.saturating_sub(correct);
        let accuracy_pct = round_1dp((correct as f64 * 100.0) / total as f64);
        let miss_rate_pct = round_1dp((incorrect as f64 * 100.0) / total as f64);
        let recent_start = total.saturating_sub(5);
        let recent_results: Vec<bool> = q_attempts[recent_start..]
            .iter()
            .map(|a| a.correct)
            .collect();
        let last_answered_at = q_attempts.last().map(|a| a.answered_at);

        question_stats.push(QuestionStat {
            question_id: q.id.clone(),
            question: q.question.clone(),
            group: resolve_group_name(q.batch_label.as_deref()),
            options: q.options.clone(),
            explanation: q.explanation.clone(),
            total_attempts: total,
            correct_attempts: correct,
            incorrect_attempts: incorrect,
            accuracy_pct,
            miss_rate_pct,
            recent_results,
            last_answered_at,
        });
    }

    question_stats.sort_by(|a, b| {
        b.miss_rate_pct
            .total_cmp(&a.miss_rate_pct)
            .then_with(|| b.incorrect_attempts.cmp(&a.incorrect_attempts))
            .then_with(|| b.total_attempts.cmp(&a.total_attempts))
            .then_with(|| a.question.cmp(&b.question))
    });

    McqStatsReport {
        today: today.format("%Y-%m-%d").to_string(),
        selected_group: normalized_filter,
        overall,
        groups,
        daily_series,
        question_stats,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_question(id: &str, text: &str, group: Option<&str>) -> McqQuestion {
        McqQuestion {
            id: id.into(),
            question: text.into(),
            options: vec![
                McqOption {
                    text: "Right".into(),
                    correct: true,
                },
                McqOption {
                    text: "Wrong".into(),
                    correct: false,
                },
            ],
            explanation: "A sufficiently long explanation for testing stats calculations.".into(),
            created_at: Utc::now(),
            batch_id: group.map(|g| format!("batch-{}", g)),
            batch_label: group.map(str::to_string),
        }
    }

    fn sample_attempt(
        qid: &str,
        group: Option<&str>,
        correct: bool,
        date: &str,
        secs_offset: i64,
    ) -> McqAttempt {
        let naive = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        let dt = Utc
            .from_utc_datetime(&naive.and_hms_opt(12, 0, 0).unwrap())
            + Duration::seconds(secs_offset);
        McqAttempt {
            id: format!("a-{}-{}-{}", qid, date, secs_offset),
            question_id: qid.into(),
            group_label: group.map(str::to_string),
            correct,
            answered_at: dt,
            local_date: date.into(),
        }
    }

    #[test]
    fn computes_group_rollups_daily_pct_and_7d_moving_average() {
        let q1 = sample_question("q1", "AWS Question 1", Some("AWS"));
        let q2 = sample_question("q2", "AWS Question 2", Some("AWS"));
        let q3 = sample_question("q3", "Ungrouped Question", None);
        let questions = vec![q1, q2, q3];

        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let attempts = vec![
            // Outside 7-day window of Dec 10 (Dec 1)
            sample_attempt("q1", Some("AWS"), false, "2026-12-01", 1),
            // Inside 7-day window: Dec 4 (1/1 = 100%)
            sample_attempt("q1", Some("AWS"), true, "2026-12-04", 2),
            // Dec 8: 1/2 = 50% for AWS, plus 1/1 for Ungrouped
            sample_attempt("q1", Some("AWS"), false, "2026-12-08", 3),
            sample_attempt("q2", Some("AWS"), true, "2026-12-08", 4),
            sample_attempt("q3", None, true, "2026-12-08", 5),
            // Dec 10 (today): 2/3 for AWS
            sample_attempt("q1", Some("AWS"), false, "2026-12-10", 6),
            sample_attempt("q1", Some("AWS"), true, "2026-12-10", 7),
            sample_attempt("q2", Some("AWS"), true, "2026-12-10", 8),
        ];

        // Overall report (14 days)
        let report = build_mcq_stats_report_at(&questions, &attempts, None, 14, today);
        assert_eq!(report.overall.total_attempts, 8);
        assert_eq!(report.overall.correct_attempts, 5);
        assert_eq!(report.overall.incorrect_attempts, 3);
        assert_eq!(report.overall.accuracy_pct, Some(62.5));
        assert_eq!(report.overall.incorrect_pct, Some(37.5));
        assert_eq!(report.overall.today_attempts, 3);
        assert_eq!(report.overall.today_correct, 2);
        assert_eq!(report.overall.today_pct, Some(66.7));
        // Last 7 days: Dec 4..=Dec 10 => 7 attempts, 5 correct => 71.4%
        assert_eq!(report.overall.last_7d_attempts, 7);
        assert_eq!(report.overall.last_7d_correct, 5);
        assert_eq!(report.overall.last_7d_pct, Some(71.4));

        // Groups breakdown
        assert_eq!(report.groups.len(), 2);
        let aws = report.groups.iter().find(|g| g.group == "AWS").unwrap();
        assert_eq!(aws.question_count, 2);
        assert_eq!(aws.attempted_question_count, 2);
        assert_eq!(aws.total_attempts, 7);
        assert_eq!(aws.correct_attempts, 4);
        assert_eq!(aws.accuracy_pct, Some(57.1));
        assert_eq!(aws.last_7d_attempts, 6);
        assert_eq!(aws.last_7d_correct, 4);
        assert_eq!(aws.last_7d_pct, Some(66.7));

        let ungrouped = report
            .groups
            .iter()
            .find(|g| g.group == UNGROUPED_LABEL)
            .unwrap();
        assert_eq!(ungrouped.question_count, 1);
        assert_eq!(ungrouped.total_attempts, 1);
        assert_eq!(ungrouped.accuracy_pct, Some(100.0));

        // Daily series checks
        assert_eq!(report.daily_series.len(), 14);
        let dec01 = report
            .daily_series
            .iter()
            .find(|p| p.date == "2026-12-01")
            .unwrap();
        assert_eq!(dec01.daily_pct, Some(0.0));
        assert_eq!(dec01.rolling_7d_pct, Some(0.0));

        // Dec 4 rolling window is Nov 28..=Dec 4 -> Dec 1 (0/1) + Dec 4 (1/1) = 1/2 = 50%
        let dec04 = report
            .daily_series
            .iter()
            .find(|p| p.date == "2026-12-04")
            .unwrap();
        assert_eq!(dec04.daily_pct, Some(100.0));
        assert_eq!(dec04.rolling_7d_total, 2);
        assert_eq!(dec04.rolling_7d_correct, 1);
        assert_eq!(dec04.rolling_7d_pct, Some(50.0));

        // Dec 5 has no daily attempts, but still carries rolling 7d avg from Dec 1 + Dec 4
        let dec05 = report
            .daily_series
            .iter()
            .find(|p| p.date == "2026-12-05")
            .unwrap();
        assert_eq!(dec05.total, 0);
        assert_eq!(dec05.daily_pct, None);
        assert_eq!(dec05.rolling_7d_pct, Some(50.0));

        // Dec 10 rolling window is Dec 4..=Dec 10 -> 5/7 = 71.4%
        let dec10 = report.daily_series.last().unwrap();
        assert_eq!(dec10.date, "2026-12-10");
        assert_eq!(dec10.daily_pct, Some(66.7));
        assert_eq!(dec10.rolling_7d_pct, Some(71.4));

        // Question ranking: q1 has 3 misses / 5 attempts (60% miss rate) -> ranked #1
        assert_eq!(report.question_stats[0].question_id, "q1");
        assert_eq!(report.question_stats[0].total_attempts, 5);
        assert_eq!(report.question_stats[0].incorrect_attempts, 3);
        assert_eq!(report.question_stats[0].miss_rate_pct, 60.0);
        assert_eq!(
            report.question_stats[0].recent_results,
            vec![false, true, false, false, true]
        );
    }

    #[test]
    fn group_filter_scopes_daily_series_and_questions_while_preserving_all_groups() {
        let q1 = sample_question("q1", "Networking Q", Some("Networking"));
        let q2 = sample_question("q2", "Security Q", Some("Security"));
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let attempts = vec![
            sample_attempt("q1", Some("Networking"), false, "2026-12-10", 1),
            sample_attempt("q2", Some("Security"), true, "2026-12-10", 2),
        ];

        let report =
            build_mcq_stats_report_at(&[q1, q2], &attempts, Some("Networking"), 7, today);
        assert_eq!(report.selected_group.as_deref(), Some("Networking"));
        assert_eq!(report.groups.len(), 2);
        assert_eq!(report.question_stats.len(), 1);
        assert_eq!(report.question_stats[0].question_id, "q1");

        let last_day = report.daily_series.last().unwrap();
        assert_eq!(last_day.total, 1);
        assert_eq!(last_day.correct, 0);
        assert_eq!(last_day.daily_pct, Some(0.0));
    }

    #[test]
    fn deleted_questions_stay_in_group_history_but_not_in_active_question_list() {
        let q1 = sample_question("q1", "Active Q", Some("Deck A"));
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let attempts = vec![
            sample_attempt("q1", Some("Deck A"), true, "2026-12-10", 1),
            sample_attempt("deleted-q", Some("Deck A"), false, "2026-12-10", 2),
        ];

        let report = build_mcq_stats_report_at(&[q1], &attempts, None, 7, today);
        assert_eq!(report.overall.total_attempts, 2);
        assert_eq!(report.overall.correct_attempts, 1);
        assert_eq!(report.overall.attempted_question_count, 1);
        assert_eq!(report.question_stats.len(), 1);
        assert_eq!(report.question_stats[0].question_id, "q1");
    }
}
