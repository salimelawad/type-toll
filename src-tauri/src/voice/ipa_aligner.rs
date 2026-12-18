use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use rspanphon::featuretable::FeatureTable;
use serde::Serialize;

use crate::voice::g2p::{tokenize_transcript, NeuralG2p};

/// Default forgiving accuracy threshold for Read-Aloud mode (85% of words matched).
pub const DEFAULT_VOICE_ACCURACY_PERCENT: u32 = 85;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WordStatus {
    Pending,
    Active,
    Matched,
    Missed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignedWordView {
    pub index: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub status: WordStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignmentProgress {
    pub total_words: usize,
    pub matched_words: usize,
    pub missed_words: usize,
    pub cursor_index: usize,
    pub accuracy_percent: f64,
    pub required_accuracy_percent: u32,
    pub reached_end: bool,
    pub passed: bool,
    pub word_statuses: Vec<WordStatus>,
    pub word_spans: Vec<AlignedWordView>,
    pub recent_heard: String,
    pub acoustic_rescues: usize,
}

static PANPHON: OnceLock<FeatureTable> = OnceLock::new();

pub fn panphon_table() -> &'static FeatureTable {
    PANPHON.get_or_init(FeatureTable::new)
}

#[derive(Debug, Clone)]
pub struct IpaSeg {
    pub symbol: String,
    pub vec: Vec<i8>,
}

/// Converts an eSpeak IPA string into normalized PanPhon articulatory feature segments.
/// Strips prosodic stress/length markers (`ˈ`, `ˌ`, `ː`) so vowel duration differences
/// never penalize natural speaking speed.
pub fn ipa_to_segments(ipa: &str) -> Vec<IpaSeg> {
    let ft = panphon_table();
    let cleaned: String = ipa
        .chars()
        .filter(|&c| !matches!(c, 'ˈ' | 'ˌ' | 'ː' | ' ' | '\u{0361}'))
        .map(|c| match c {
            // Normalize eSpeak's ASCII 'g' to IPA 'ɡ' and rhotic schwa/flap variants
            'g' => 'ɡ',
            'ᵻ' => 'ɪ',
            'ɐ' => 'ə',
            'ɾ' => 't',
            'ɚ' => 'ɝ',
            other => other,
        })
        .collect();

    let raw_syms = ft.phonemes(&cleaned);
    let mut out = Vec::with_capacity(raw_syms.len());
    for sym in raw_syms {
        if let Some(v) = ft.ft.get(&sym) {
            out.push(IpaSeg {
                symbol: sym,
                vec: v.clone(),
            });
        } else {
            // Try base char fallback if a diacritic combo isn't in ipa_all.csv
            if let Some(first) = sym.chars().next() {
                let single = first.to_string();
                if let Some(v) = ft.ft.get(&single) {
                    out.push(IpaSeg {
                        symbol: single,
                        vec: v.clone(),
                    });
                }
            }
        }
    }
    out
}

/// Exact normalized PanPhon 24-feature articulatory distance in [0.0, 1.0].
/// - Identical phonemes: 0.0
/// - Voicing-only pairs (s/z, p/b, t/d, k/g, f/v, θ/ð): ~0.042
/// - Close fricatives/vowels (θ/f, ɛ/æ, ɪ/i): ~0.08 - 0.14
/// - Unrelated consonant vs vowel: ~0.45 - 0.85
pub fn panphon_distance(a: &IpaSeg, b: &IpaSeg) -> f32 {
    if a.symbol == b.symbol {
        return 0.0;
    }
    let len = a.vec.len().min(b.vec.len());
    if len == 0 {
        return 1.0;
    }
    let mut diff: i32 = 0;
    for i in 0..len {
        diff += (a.vec[i] as i32 - b.vec[i] as i32).abs();
    }
    // Each feature ranges in {-1, 0, +1}, so max diff per feature is 2
    (diff as f32) / ((2 * len) as f32)
}

/// Alignment score for pairing phoneme `a` with phoneme `b` using PanPhon's 24 articulatory features.
/// In English, PanPhon's active dynamic range is narrow (~0.04 for voicing pairs, ~0.08 for close
/// fricatives/vowels, ~0.16-0.30 for unrelated same-class sounds), because many universal IPA features
/// (clicks, implosives, ejectives, etc.) are `-1` for all English phonemes.
#[inline]
fn phoneme_pair_score(a: &IpaSeg, b: &IpaSeg) -> f32 {
    if a.symbol == b.symbol {
        return 1.0;
    }
    // Feature 0 in PanPhon (`syl`) separates vowels (+1) from consonants (-1).
    // Never let a consonant masquerade as a vowel (except weak schwa/rhotic interactions).
    if !a.vec.is_empty() && !b.vec.is_empty() && a.vec[0] != b.vec[0] {
        return -1.15;
    }
    let d = panphon_distance(a, b);
    // d = 0.000 -> +1.00 (exact)
    // d = 0.042 -> +0.58 (voicing-only pair: s/z, p/b, t/d, k/g, f/v)
    // d = 0.063 -> +0.37 (close vowel or place shift: ɪ/i, ɛ/æ)
    // d = 0.083 -> +0.17 (close fricative: θ/f)
    // d = 0.11+ -> negative (unrelated sounds cleanly penalized!)
    (1.0 - 10.0 * d).max(-1.20)
}

const GAP_DEL_PENALTY: f32 = -0.65; // Skipping an expected passage phoneme
const GAP_INS_PENALTY: f32 = -0.55; // Extra/filler spoken phoneme
const WORD_MATCH_MIN_SCORE: f32 = 0.42; // Average per-phoneme score required to credit a word

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TargetIpaWord {
    pub index: usize,
    pub display: String,
    pub start_char: usize,
    pub end_char: usize,
    /// Raw eSpeak IPA strings (preserved for Layer 2 Wav2Vec2 CTC GOP verification!)
    pub ipa_variants: Vec<String>,
    /// PanPhon segmented variants used by the Variant-DAG continuous phoneme aligner
    pub seg_variants: Vec<Vec<IpaSeg>>,
}

/// Parses a passage into speakable words with exact character spans and dynamic
/// OpenPhonemizer eSpeak IPA variants (zero static homophone/brand maps).
pub fn parse_passage_ipa_words(passage: &str, g2p: &NeuralG2p) -> Vec<TargetIpaWord> {
    let chars: Vec<char> = passage.chars().collect();
    let mut words = Vec::new();
    let mut i = 0;

    let mut push_token = |sub_display: String, start_char: usize, end_char: usize| {
        let ipa_variants = g2p.phonemize_target_token(&sub_display);
        let mut seg_variants: Vec<Vec<IpaSeg>> = Vec::new();
        let mut valid_ipas: Vec<String> = Vec::new();
        for ipa in ipa_variants {
            let segs = ipa_to_segments(&ipa);
            if !segs.is_empty() {
                valid_ipas.push(ipa);
                seg_variants.push(segs);
            }
        }
        if !seg_variants.is_empty() {
            words.push(TargetIpaWord {
                index: words.len(),
                display: sub_display,
                start_char,
                end_char,
                ipa_variants: valid_ipas,
                seg_variants,
            });
        }
    };

    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        let end = i;

        let token_slice = &chars[start..end];
        let mut sub_start = 0;
        for (offset, &ch) in token_slice.iter().enumerate() {
            if ch == '\u{2014}' || ch == '\u{2013}' {
                if offset > sub_start {
                    let sub_display: String = token_slice[sub_start..offset].iter().collect();
                    push_token(sub_display, start + sub_start, start + offset);
                }
                sub_start = offset + 1;
            }
        }
        if sub_start < token_slice.len() {
            let sub_display: String = token_slice[sub_start..].iter().collect();
            push_token(sub_display, start + sub_start, end);
        }
    }

    words
}

/// Flattened node in the Variant-DAG phoneme lattice for fast DP alignment.
#[derive(Debug, Clone)]
struct LatticeNode {
    word_idx: usize,
    seg: IpaSeg,
    /// Predecessor node indices in the lattice (for variant start nodes, these are the
    /// exit nodes of all variants of `word_idx - 1`; for internal nodes, `[self_idx - 1]`).
    preds: Vec<usize>,
    is_word_start: bool,
    is_word_end: bool,
}

#[derive(Debug, Clone, Copy)]
enum BackPtr {
    Start,
    Match { prev_node: usize }, // came from (prev_node, j - 1) or (Start, j - 1) if prev_node == usize::MAX
    Delete { prev_node: usize }, // came from (prev_node, j)
    Insert,                      // came from (same node, j - 1)
}

/// Information about a word currently marked Missed, along with the estimated
/// audio sample position so Layer 2 (Wav2Vec2 CTC GOP) can verify it directly from audio.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MissedWordCandidate {
    pub word_idx: usize,
    pub ipa_variants: Vec<String>,
    pub crossed_at_sample: u64,
}

/// Dynamic, boundary-free, continuous IPA phoneme-stream aligner powered by OpenPhonemizer + PanPhon.
pub struct IpaStreamAligner {
    g2p: Arc<NeuralG2p>,
    targets: Vec<TargetIpaWord>,
    nodes: Vec<LatticeNode>,
    /// Committed utterance words from past ASR endpoints
    committed_words: Vec<String>,
    /// High-water matched words (prevents flickering backwards on live revisions)
    locked_matched: Vec<bool>,
    /// Words directly verified/rescued from raw mic audio by Layer 2 Wav2Vec2 CTC GOP!
    gop_rescued: HashSet<usize>,
    /// Estimated 16 kHz sample index when the reading cursor first crossed each word
    word_crossed_sample: HashMap<usize, u64>,
    required_accuracy_percent: u32,
    recent_heard_words: Vec<String>,
    last_cursor: usize,
    last_statuses: Vec<WordStatus>,
}

impl IpaStreamAligner {
    pub fn new(passage: &str, required_accuracy_percent: u32, g2p: Arc<NeuralG2p>) -> Self {
        let targets = parse_passage_ipa_words(passage, &g2p);
        let nodes = Self::build_lattice(&targets);
        let n_words = targets.len();
        Self {
            g2p,
            targets,
            nodes,
            committed_words: Vec::new(),
            locked_matched: vec![false; n_words],
            gop_rescued: HashSet::new(),
            word_crossed_sample: HashMap::new(),
            required_accuracy_percent: required_accuracy_percent.clamp(60, 100),
            recent_heard_words: Vec::new(),
            last_cursor: 0,
            last_statuses: vec![WordStatus::Pending; n_words],
        }
    }

    fn build_lattice(targets: &[TargetIpaWord]) -> Vec<LatticeNode> {
        let mut nodes = Vec::new();
        let mut word_exit_nodes: Vec<Vec<usize>> = Vec::with_capacity(targets.len());

        for (w_idx, tw) in targets.iter().enumerate() {
            let prev_exits: Vec<usize> = if w_idx == 0 {
                Vec::new()
            } else {
                word_exit_nodes[w_idx - 1].clone()
            };
            let mut this_exits = Vec::new();

            for variant in &tw.seg_variants {
                if variant.is_empty() {
                    continue;
                }
                let vlen = variant.len();
                let base_idx = nodes.len();
                for (k, seg) in variant.iter().enumerate() {
                    let preds = if k == 0 {
                        prev_exits.clone()
                    } else {
                        vec![base_idx + k - 1]
                    };
                    nodes.push(LatticeNode {
                        word_idx: w_idx,
                        seg: seg.clone(),
                        preds,
                        is_word_start: k == 0,
                        is_word_end: k + 1 == vlen,
                    });
                }
                this_exits.push(base_idx + vlen - 1);
            }
            word_exit_nodes.push(this_exits);
        }

        nodes
    }

    #[allow(dead_code)]
    pub fn targets(&self) -> &[TargetIpaWord] {
        &self.targets
    }

    /// Marks a word as acoustically verified by Layer 2 (Wav2Vec2 CTC GOP) and recomputes progress.
    pub fn mark_gop_rescued(&mut self, word_idx: usize) -> AlignmentProgress {
        if word_idx < self.targets.len() {
            self.gop_rescued.insert(word_idx);
            self.locked_matched[word_idx] = true;
            self.last_statuses[word_idx] = WordStatus::Matched;
        }
        self.build_progress(&self.last_statuses.clone(), self.last_cursor)
    }

    /// Returns words currently marked `Missed` that haven't yet been checked/rescued by GOP.
    pub fn missed_candidates(&self, already_checked: &HashSet<usize>) -> Vec<MissedWordCandidate> {
        let mut out = Vec::new();
        for (w_idx, &st) in self.last_statuses.iter().enumerate() {
            if st == WordStatus::Missed
                && !self.gop_rescued.contains(&w_idx)
                && !already_checked.contains(&w_idx)
            {
                let crossed = self
                    .word_crossed_sample
                    .get(&w_idx)
                    .copied()
                    .unwrap_or(0);
                out.push(MissedWordCandidate {
                    word_idx: w_idx,
                    ipa_variants: self.targets[w_idx].ipa_variants.clone(),
                    crossed_at_sample: crossed,
                });
            }
        }
        out
    }

    pub fn current_progress(&self) -> AlignmentProgress {
        self.build_progress(&self.last_statuses, self.last_cursor)
    }

    /// Feeds the current live ASR utterance (plus current 16 kHz audio sample counter)
    /// and runs boundary-free continuous IPA alignment over the full passage lattice.
    pub fn update_transcript(
        &mut self,
        current_utterance: &str,
        is_final: bool,
        current_audio_sample: u64,
    ) -> AlignmentProgress {
        let live_words = tokenize_transcript(current_utterance);

        let all_words: Vec<String> = self
            .committed_words
            .iter()
            .cloned()
            .chain(live_words.iter().cloned())
            .collect();

        // Update rolling "Heard: ..." display
        let skip = all_words.len().saturating_sub(10);
        self.recent_heard_words = all_words[skip..].to_vec();

        if is_final {
            self.committed_words.extend(live_words);
        }

        if self.nodes.is_empty() || all_words.is_empty() {
            return self.build_progress(&self.last_statuses, self.last_cursor);
        }

        // Dynamically convert ALL heard words into one continuous IPA phoneme stream (NO spaces!)
        let heard_ipa = self.g2p.phonemize_words_to_ipa(&all_words);
        let heard_segs = ipa_to_segments(&heard_ipa);
        if heard_segs.is_empty() {
            return self.build_progress(&self.last_statuses, self.last_cursor);
        }

        let (dp_statuses, dp_cursor) = self.align_continuous_ipa(&heard_segs);

        // Merge with monotonic high-water matched locks + GOP-rescued words
        let prev_cursor = self.last_cursor;
        let new_cursor = dp_cursor.max(prev_cursor);

        // Record audio sample timestamps for newly crossed words (used by Layer 2 GOP rescue)
        for w in prev_cursor..new_cursor.min(self.targets.len()) {
            self.word_crossed_sample
                .entry(w)
                .or_insert(current_audio_sample);
        }

        let mut merged = vec![WordStatus::Pending; self.targets.len()];
        for w in 0..self.targets.len() {
            if self.gop_rescued.contains(&w) || self.locked_matched[w] {
                merged[w] = WordStatus::Matched;
                continue;
            }
            if dp_statuses[w] == WordStatus::Matched {
                merged[w] = WordStatus::Matched;
                // Lock in matched words once cursor has moved cleanly past them (or at passage end)
                if new_cursor > w + 1 || new_cursor >= self.targets.len() {
                    self.locked_matched[w] = true;
                }
            } else if w < new_cursor {
                merged[w] = WordStatus::Missed;
            } else {
                merged[w] = dp_statuses[w];
            }
        }

        self.last_cursor = new_cursor;
        self.last_statuses = merged.clone();
        self.build_progress(&merged, new_cursor)
    }

    /// Runs semi-global Variant-DAG DP aligning `heard` continuous IPA phonemes against
    /// the passage's continuous IPA lattice (free word boundaries, free start/end skip of extra noise).
    fn align_continuous_ipa(&self, heard: &[IpaSeg]) -> (Vec<WordStatus>, usize) {
        let num_nodes = self.nodes.len();
        let h_len = heard.len();
        let neg_inf = f32::NEG_INFINITY / 2.0;

        // dp[node][j] = best score aligning passage prefix ending at `node` with heard[0..j]
        // Use flat Vec for cache locality (num_nodes * (h_len + 1))
        let stride = h_len + 1;
        let mut dp = vec![neg_inf; num_nodes * stride];
        let mut bp = vec![BackPtr::Start; num_nodes * stride];

        // Column j = 0 (skipping passage phonemes before any speech)
        for u in 0..num_nodes {
            let node = &self.nodes[u];
            if node.word_idx == 0 && node.is_word_start {
                dp[u * stride] = GAP_DEL_PENALTY;
                bp[u * stride] = BackPtr::Start;
            } else {
                let mut best = neg_inf;
                let mut best_p = 0usize;
                for &p in &node.preds {
                    let cand = dp[p * stride] + GAP_DEL_PENALTY;
                    if cand > best {
                        best = cand;
                        best_p = p;
                    }
                }
                dp[u * stride] = best;
                bp[u * stride] = BackPtr::Delete { prev_node: best_p };
            }
        }

        // Require the overall aligned prefix to achieve a genuine positive phonetic density
        // (>= +0.28 per heard phoneme) so unrelated gibberish can never sneak through on chance vowels.
        let mut best_overall_score = (0.28 * (h_len as f32)).max(0.8);
        let mut best_end_node: Option<usize> = None;
        let mut best_end_j: usize = 0;

        for j in 1..=h_len {
            let h_seg = &heard[j - 1];
            // Allow 1-2 leading filler phonemes ("um", breath) cheaply, but penalize skipping long unrelated chatter
            let start_base = -0.25 * ((j - 1) as f32);

            for u in 0..num_nodes {
                let node = &self.nodes[u];
                let sub = phoneme_pair_score(&node.seg, h_seg);

                // 1. Match / Substitute: pair node.seg with heard[j - 1]
                let mut best_val = neg_inf;
                let mut best_ptr = BackPtr::Start;

                if node.word_idx == 0 && node.is_word_start {
                    let cand = start_base + sub;
                    if cand > best_val {
                        best_val = cand;
                        best_ptr = BackPtr::Match {
                            prev_node: usize::MAX,
                        };
                    }
                }
                for &p in &node.preds {
                    let prev_score = dp[p * stride + (j - 1)];
                    if prev_score > neg_inf * 0.5 {
                        let cand = prev_score + sub;
                        if cand > best_val {
                            best_val = cand;
                            best_ptr = BackPtr::Match { prev_node: p };
                        }
                    }
                }

                // 2. Insertion in heard (extra spoken phoneme while staying on `u`)
                let ins_prev = dp[u * stride + (j - 1)];
                if ins_prev > neg_inf * 0.5 {
                    let cand = ins_prev + GAP_INS_PENALTY;
                    if cand > best_val {
                        best_val = cand;
                        best_ptr = BackPtr::Insert;
                    }
                }

                // 3. Deletion of passage phoneme `u` (advancing from pred at same j)
                for &p in &node.preds {
                    let del_prev = dp[p * stride + j];
                    if del_prev > neg_inf * 0.5 {
                        let cand = del_prev + GAP_DEL_PENALTY;
                        if cand > best_val {
                            best_val = cand;
                            best_ptr = BackPtr::Delete { prev_node: p };
                        }
                    }
                }

                dp[u * stride + j] = best_val;
                bp[u * stride + j] = best_ptr;

                // Track the highest-scoring completed word boundary reached by the end of heard speech
                // (or up to 4 trailing noise phonemes before the end of heard speech)
                if node.is_word_end && j + 4 >= h_len {
                    let trailing_pen = -0.15 * (h_len - j) as f32;
                    let total = best_val + trailing_pen;
                    if total > best_overall_score {
                        best_overall_score = total;
                        best_end_node = Some(u);
                        best_end_j = j;
                    }
                }
            }
        }

        let Some(end_u) = best_end_node else {
            return (vec![WordStatus::Pending; self.targets.len()], 0);
        };

        // Backtrack optimal path and accumulate per-word phonetic score
        let n_words = self.targets.len();
        let mut word_score_sum = vec![0.0f32; n_words];
        let mut word_ph_count = vec![0usize; n_words];
        let mut word_matched_ph = vec![0usize; n_words];

        let mut cur_u = end_u;
        let mut cur_j = best_end_j;
        let end_word_idx = self.nodes[end_u].word_idx;

        loop {
            let w = self.nodes[cur_u].word_idx;
            match bp[cur_u * stride + cur_j] {
                BackPtr::Start => break,
                BackPtr::Match { prev_node } => {
                    let s = phoneme_pair_score(&self.nodes[cur_u].seg, &heard[cur_j - 1]);
                    word_score_sum[w] += s;
                    word_ph_count[w] += 1;
                    if s >= 0.25 {
                        word_matched_ph[w] += 1;
                    }
                    cur_j -= 1;
                    if prev_node == usize::MAX || cur_j == 0 {
                        break;
                    }
                    cur_u = prev_node;
                }
                BackPtr::Delete { prev_node } => {
                    word_score_sum[w] += GAP_DEL_PENALTY;
                    word_ph_count[w] += 1;
                    cur_u = prev_node;
                }
                BackPtr::Insert => {
                    if cur_j == 0 {
                        break;
                    }
                    cur_j -= 1;
                }
            }
        }

        let mut statuses = vec![WordStatus::Pending; n_words];
        let mut furthest_matched: Option<usize> = None;

        for w in 0..=end_word_idx {
            let cnt = word_ph_count[w];
            if cnt == 0 {
                statuses[w] = WordStatus::Missed;
                continue;
            }
            let avg_score = word_score_sum[w] / (cnt as f32);
            let match_ratio = (word_matched_ph[w] as f32) / (cnt as f32);
            if avg_score >= WORD_MATCH_MIN_SCORE && match_ratio >= 0.55 {
                statuses[w] = WordStatus::Matched;
                furthest_matched = Some(w);
            } else {
                statuses[w] = WordStatus::Missed;
            }
        }

        let cursor = match furthest_matched {
            Some(last_m) => (last_m + 1).min(n_words),
            None => 0,
        };

        // Never mark words *after* cursor as Missed
        for w in cursor..n_words {
            statuses[w] = WordStatus::Pending;
        }

        (statuses, cursor)
    }

    fn build_progress(&self, statuses: &[WordStatus], cursor: usize) -> AlignmentProgress {
        let total_words = self.targets.len();
        if total_words == 0 {
            return AlignmentProgress {
                total_words: 0,
                matched_words: 0,
                missed_words: 0,
                cursor_index: 0,
                accuracy_percent: 0.0,
                required_accuracy_percent: self.required_accuracy_percent,
                reached_end: false,
                passed: false,
                word_statuses: Vec::new(),
                word_spans: Vec::new(),
                recent_heard: self.recent_heard_words.join(" "),
                acoustic_rescues: self.gop_rescued.len(),
            };
        }

        let matched_words = statuses
            .iter()
            .filter(|&&s| s == WordStatus::Matched)
            .count();
        let missed_words = statuses
            .iter()
            .filter(|&&s| s == WordStatus::Missed)
            .count();

        let accuracy_percent = (matched_words as f64 / total_words as f64) * 100.0;
        let reached_end = cursor >= total_words;

        let max_allowed_misses = ((total_words * (100 - self.required_accuracy_percent as usize))
            / 100)
            .max(1);
        let unverified = total_words.saturating_sub(matched_words);
        let passed = reached_end && unverified <= max_allowed_misses && matched_words > 0;

        let mut display_statuses = statuses.to_vec();
        if cursor < total_words && display_statuses[cursor] == WordStatus::Pending {
            display_statuses[cursor] = WordStatus::Active;
        }

        let word_spans = self
            .targets
            .iter()
            .enumerate()
            .map(|(i, tw)| AlignedWordView {
                index: i,
                start_char: tw.start_char,
                end_char: tw.end_char,
                status: display_statuses[i],
            })
            .collect();

        AlignmentProgress {
            total_words,
            matched_words,
            missed_words,
            cursor_index: cursor.min(total_words),
            accuracy_percent,
            required_accuracy_percent: self.required_accuracy_percent,
            reached_end,
            passed,
            word_statuses: display_statuses,
            word_spans,
            recent_heard: self.recent_heard_words.join(" "),
            acoustic_rescues: self.gop_rescued.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::resolve_g2p_paths;

    fn load_g2p() -> Option<Arc<NeuralG2p>> {
        let (json_p, onnx_p) = resolve_g2p_paths()?;
        Some(Arc::new(NeuralG2p::load(&json_p, &onnx_p).unwrap()))
    }

    #[test]
    fn dynamically_matches_ec2_s3_and_aws_oronyms_without_static_maps() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Amazon EC2 instances read data from Amazon S3 and DynamoDB over IPv4.";
        let mut aligner = IpaStreamAligner::new(passage, 85, g2p);

        // Terrible ASR word boundaries & mishearings:
        // "EC2" -> "easy to"
        // "S3" -> "as three"
        // "DynamoDB" -> "dynamo d b"
        // "IPv4" -> "i p v four"
        let heard = "amazon easy to instances read data from amazon as three and dynamo d b over i p v four";
        let prog = aligner.update_transcript(heard, true, 160_000);
        println!("EC2/S3 test progress: matched={}/{}, acc={:.1}%, statuses={:?}",
            prog.matched_words, prog.total_words, prog.accuracy_percent, prog.word_statuses);
        assert_eq!(prog.matched_words, prog.total_words, "every word including EC2 & S3 should match dynamically");
        assert!(prog.passed);
    }

    #[test]
    fn dynamically_matches_s3_as_s_free_and_ec2_as_i_see_two() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Store files in S3 and run compute on EC2.";
        let mut aligner = IpaStreamAligner::new(passage, 85, g2p);
        let heard = "store files in s free and run compute on e see too";
        let prog = aligner.update_transcript(heard, true, 80_000);
        println!("s free / e see too: matched={}/{}, statuses={:?}",
            prog.matched_words, prog.total_words, prog.word_statuses);
        assert_eq!(prog.matched_words, prog.total_words);
        assert!(prog.passed);
    }

    #[test]
    fn dynamically_resolves_homophones_and_cross_word_oronyms() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Their knight wants ice cream to recognize speech.";
        let mut aligner = IpaStreamAligner::new(passage, 85, g2p);
        // "Their" -> "there", "knight" -> "night", "ice cream" -> "I scream", "recognize speech" -> "wreck a nice beach"
        let heard = "there night wants i scream to wreck a nice beach";
        let prog = aligner.update_transcript(heard, true, 96_000);
        println!("Oronym test: matched={}/{}, statuses={:?}",
            prog.matched_words, prog.total_words, prog.word_statuses);
        assert_eq!(prog.matched_words, prog.total_words);
        assert!(prog.passed);
    }

    #[test]
    fn dynamically_matches_oov_technical_jargon_via_neural_g2p() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Kubernetes clusters automate container deployment.";
        let mut aligner = IpaStreamAligner::new(passage, 85, g2p);
        // Neural G2P predicts "kubernetes" -> "kjuːbɚniːts"; ASR hears "cooper net ease" or "cube are needs"
        let heard = "cooper needs clusters automate container deployment";
        let prog = aligner.update_transcript(heard, true, 80_000);
        println!("Kubernetes OOV test: matched={}/{}, statuses={:?}",
            prog.matched_words, prog.total_words, prog.word_statuses);
        assert!(prog.passed);
    }

    #[test]
    fn strictly_rejects_unrelated_gibberish() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Focus is a deliberate choice that protects your attention every single day.";
        let mut aligner = IpaStreamAligner::new(passage, 85, g2p);
        let heard = "banana elephant toaster purple mountain bicycle refrigerator umbrella";
        let prog = aligner.update_transcript(heard, true, 96_000);
        println!("Gibberish test: matched={}/{}, cursor={}", prog.matched_words, prog.total_words, prog.cursor_index);
        assert!(!prog.passed);
        assert!(prog.matched_words <= 1);
    }

    #[test]
    fn marks_skipped_word_missed_and_allows_gop_rescue() {
        let Some(g2p) = load_g2p() else { return };
        let passage = "Choose clarity over distraction today.";
        let mut aligner = IpaStreamAligner::new(passage, 95, g2p);
        // Suppose ASR mangled "clarity" completely into "banana"
        let p1 = aligner.update_transcript("choose banana over distraction today", true, 64_000);
        assert_eq!(p1.word_statuses[1], WordStatus::Missed);
        let cands = aligner.missed_candidates(&HashSet::new());
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].word_idx, 1);

        // Layer 2 Wav2Vec2 CTC GOP verifies the raw voice audio actually said "clarity"!
        let p2 = aligner.mark_gop_rescued(1);
        assert_eq!(p2.word_statuses[1], WordStatus::Matched);
        assert!(p2.passed);
    }
}
