use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, RwLock};

use ort::session::Session;
use ort::value::Tensor;
use serde::Deserialize;

use crate::voice::ort_bridge::ort_environment;

/// eSpeak US-English IPA pronunciations of the 26 English alphabet letters.
/// Used strictly for universal letter-by-letter spelling of uppercase/consonant-only chunks
/// (e.g., "EC" in "EC2", "S" in "S3", "DB" in "DynamoDB", "VPC", "CLI").
pub fn letter_ipa(ch: char) -> Option<&'static str> {
    match ch.to_ascii_lowercase() {
        'a' => Some("eɪ"),
        'b' => Some("biː"),
        'c' => Some("siː"),
        'd' => Some("diː"),
        'e' => Some("iː"),
        'f' => Some("ɛf"),
        'g' => Some("dʒiː"),
        'h' => Some("eɪtʃ"),
        'i' => Some("aɪ"),
        'j' => Some("dʒeɪ"),
        'k' => Some("keɪ"),
        'l' => Some("ɛl"),
        'm' => Some("ɛm"),
        'n' => Some("ɛn"),
        'o' => Some("oʊ"),
        'p' => Some("piː"),
        'q' => Some("kjuː"),
        'r' => Some("ɑːɹ"),
        's' => Some("ɛs"),
        't' => Some("tiː"),
        'u' => Some("juː"),
        'v' => Some("viː"),
        'w' => Some("dʌbəljuː"),
        'x' => Some("ɛks"),
        'y' => Some("waɪ"),
        'z' => Some("ziː"),
        _ => None,
    }
}

#[derive(Deserialize)]
struct OpenPhonemizerJson {
    char_repeats: usize,
    start_index: i64,
    end_index: i64,
    #[serde(default)]
    lowercase: bool,
    text_tokens: HashMap<String, i64>,
    phoneme_tokens: HashMap<String, String>,
    dictionary: HashMap<String, String>,
}

/// Dynamic US-English Grapheme-to-Phoneme (G2P) engine powered by OpenPhonemizer:
/// - O(1) lookup across 274,927 US-English words mapped to eSpeak IPA
/// - DeepPhonemizer Forward Transformer ONNX inference for ANY out-of-vocabulary word
/// - Zero static homophone tables or hardcoded brand/acronym lists
pub struct NeuralG2p {
    char_repeats: usize,
    start_index: i64,
    end_index: i64,
    lowercase: bool,
    text_tokens: HashMap<char, i64>,
    phoneme_tokens: Vec<String>,
    dictionary: HashMap<String, String>,
    session: Mutex<Session>,
    input_name: String,
    cache: RwLock<HashMap<String, String>>,
}

impl NeuralG2p {
    pub fn load(json_path: &Path, onnx_path: &Path) -> Result<Self, String> {
        let env = ort_environment()?;

        let raw = fs::read_to_string(json_path)
            .map_err(|e| format!("Failed reading OpenPhonemizer JSON: {}", e))?;
        let parsed: OpenPhonemizerJson = serde_json::from_str(&raw)
            .map_err(|e| format!("Failed parsing OpenPhonemizer JSON: {}", e))?;

        let mut text_tokens = HashMap::new();
        for (k, v) in parsed.text_tokens {
            let mut chars = k.chars();
            if let (Some(ch), None) = (chars.next(), chars.next()) {
                text_tokens.insert(ch, v);
            }
        }

        let max_ph_id = parsed
            .phoneme_tokens
            .keys()
            .filter_map(|k| k.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        let mut phoneme_tokens = vec![String::new(); max_ph_id + 1];
        for (k, v) in parsed.phoneme_tokens {
            if let Ok(idx) = k.parse::<usize>() {
                if idx < phoneme_tokens.len() {
                    phoneme_tokens[idx] = v;
                }
            }
        }

        let session = Session::builder(env)
            .map_err(|e| format!("Failed creating ORT session builder: {}", e))?
            .with_intra_threads(2)
            .map_err(|e| format!("Failed setting ORT threads: {}", e))?
            .commit_from_file(onnx_path)
            .map_err(|e| format!("Failed loading OpenPhonemizer ONNX model: {}", e))?;

        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "text".to_string());

        tracing::info!(
            "Loaded OpenPhonemizer neural G2P ({} dict words, input='{}')",
            parsed.dictionary.len(),
            input_name
        );

        Ok(Self {
            char_repeats: parsed.char_repeats.max(1),
            start_index: parsed.start_index,
            end_index: parsed.end_index,
            lowercase: parsed.lowercase,
            text_tokens,
            phoneme_tokens,
            dictionary: parsed.dictionary,
            session: Mutex::new(session),
            input_name,
            cache: RwLock::new(HashMap::new()),
        })
    }

    /// Returns clean eSpeak IPA (stress marks stripped) for any single alphabetic word.
    /// Uses the 274k dictionary first, then dynamically runs the ONNX Transformer for OOV words.
    pub fn phonemize_word(&self, raw_word: &str) -> String {
        let word = if self.lowercase {
            raw_word.to_ascii_lowercase()
        } else {
            raw_word.to_string()
        };
        let clean = word.trim_matches(|c: char| !c.is_ascii_alphabetic() && c != '\'');
        if clean.is_empty() {
            return String::new();
        }

        // Single letter spoken standalone (e.g., "a", "i", "s", "c", "e"):
        // For "a" and "i" in natural prose use natural dictionary / letter pronunciation;
        // single consonant letters like "s", "c", "b", "d" aren't in the dictionary and use letter_ipa.
        if clean.len() == 1 {
            let ch = clean.chars().next().unwrap();
            if let Some(entry) = self.dictionary.get(clean) {
                return strip_stress(entry);
            }
            if let Some(lipa) = letter_ipa(ch) {
                return lipa.to_string();
            }
        }

        if let Some(entry) = self.dictionary.get(clean) {
            return strip_stress(entry);
        }

        // Also check apostrophe-stripped form if dictionary omits contraction punctuation
        let no_apos: String = clean.chars().filter(|&c| c != '\'').collect();
        if no_apos != clean {
            if let Some(entry) = self.dictionary.get(&no_apos) {
                return strip_stress(entry);
            }
        }

        if let Ok(guard) = self.cache.read() {
            if let Some(cached) = guard.get(clean) {
                return cached.clone();
            }
        }

        let predicted = self.infer_onnx(clean).unwrap_or_default();
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(clean.to_string(), predicted.clone());
        }
        predicted
    }

    fn infer_onnx(&self, word: &str) -> Result<String, String> {
        let mut seq: Vec<i64> = Vec::with_capacity(word.len() * self.char_repeats + 2);
        seq.push(self.start_index);
        for ch in word.chars() {
            let lookup_ch = if self.lowercase {
                ch.to_ascii_lowercase()
            } else {
                ch
            };
            if let Some(&id) = self.text_tokens.get(&lookup_ch) {
                for _ in 0..self.char_repeats {
                    seq.push(id);
                }
            }
        }
        seq.push(self.end_index);
        if seq.len() <= 2 {
            return Ok(String::new());
        }

        let seq_len = seq.len();
        let input_tensor = Tensor::from_array(([1usize, seq_len], seq))
            .map_err(|e| format!("Failed creating G2P input tensor: {}", e))?;

        let mut session = self
            .session
            .lock()
            .map_err(|_| "G2P session lock poisoned".to_string())?;
        let outputs = session
            .run(ort::inputs![self.input_name.as_str() => input_tensor])
            .map_err(|e| format!("G2P ONNX inference failed: {}", e))?;

        let (shape, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Failed extracting G2P logits: {}", e))?;

        // Expected shape: [1, seq_len, vocab_size]
        if shape.len() != 3 {
            return Err(format!("Unexpected G2P output tensor rank: {:?}", shape));
        }
        let frames = shape[1] as usize;
        let vocab = shape[2] as usize;

        // CTC-style greedy decode: argmax per step, collapse consecutive repeats, drop blank (0) and special tokens
        let mut out = String::new();
        let mut prev_id: usize = 0;
        for t in 0..frames {
            let offset = t * vocab;
            let mut best_id = 0usize;
            let mut best_val = f32::NEG_INFINITY;
            for v in 0..vocab {
                let val = data[offset + v];
                if val > best_val {
                    best_val = val;
                    best_id = v;
                }
            }
            if best_id != 0 && best_id != prev_id {
                if let Some(tok) = self.phoneme_tokens.get(best_id) {
                    if tok != "_" && !tok.starts_with('<') {
                        out.push_str(tok);
                    }
                }
            }
            prev_id = best_id;
        }

        Ok(strip_stress(&out))
    }

    /// Phonemizes a multi-word spoken phrase into a continuous eSpeak IPA string (no spaces).
    pub fn phonemize_words_to_ipa(&self, words: &[String]) -> String {
        let mut out = String::new();
        for w in words {
            for sub in split_structural_chunks(w) {
                match sub {
                    StructuralChunk::Number(n) => {
                        if let Some(first_words) = integer_to_english_variants(n).into_iter().next()
                        {
                            for nw in first_words {
                                out.push_str(&self.phonemize_word(&nw));
                            }
                        }
                    }
                    StructuralChunk::Letters { raw, .. } => {
                        let lower = raw.to_ascii_lowercase();
                        if raw.len() == 1 {
                            if lower == "a" || lower == "i" {
                                out.push_str(&self.phonemize_word(&lower));
                            } else if let Some(l) = letter_ipa(lower.chars().next().unwrap()) {
                                out.push_str(l);
                            }
                        } else if should_spell_only(&raw) {
                            for ch in lower.chars() {
                                if let Some(l) = letter_ipa(ch) {
                                    out.push_str(l);
                                }
                            }
                        } else {
                            out.push_str(&self.phonemize_word(&lower));
                        }
                    }
                }
            }
        }
        out
    }

    /// Dynamically generates all plausible eSpeak IPA pronunciation alternatives for ANY
    /// passage token (handling CamelCase, Letter<->Digit splits like EC2/S3/IPv4/Route53,
    /// numbers, years, percentages, currency, contractions, and acronym spell-out vs word reading)
    /// without ANY hardcoded brand/word mappings.
    pub fn phonemize_target_token(&self, raw_display: &str) -> Vec<String> {
        let trimmed = raw_display.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\''
                    | '\u{2018}'
                    | '\u{2019}'
                    | '\u{201C}'
                    | '\u{201D}'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | ','
                    | ';'
                    | ':'
                    | '!'
                    | '?'
            )
        });
        if trimmed.is_empty() {
            return Vec::new();
        }

        // Pure symbol tokens that have universal spoken equivalents
        let cleaned = trimmed.trim_end_matches('.');
        let lower_trim = trimmed.to_ascii_lowercase();
        match lower_trim.as_str() {
            "&" => return vec![self.phonemize_word("and")],
            "+" => return vec![self.phonemize_word("plus")],
            "<=" | "≤" => {
                return vec![
                    self.phonemize_words_to_ipa(&[
                        "less".into(),
                        "than".into(),
                        "or".into(),
                        "equal".into(),
                        "to".into(),
                    ]),
                    self.phonemize_words_to_ipa(&["at".into(), "most".into()]),
                ]
            }
            ">=" | "≥" => {
                return vec![
                    self.phonemize_words_to_ipa(&[
                        "greater".into(),
                        "than".into(),
                        "or".into(),
                        "equal".into(),
                        "to".into(),
                    ]),
                    self.phonemize_words_to_ipa(&["at".into(), "least".into()]),
                ]
            }
            "%" => return vec![self.phonemize_word("percent")],
            _ => {}
        }

        // Percentage: e.g., "5%", "99.5%"
        if let Some(num_str) = cleaned.strip_suffix('%') {
            let num_alts = self.phonemize_number_string(num_str);
            if !num_alts.is_empty() {
                let pct = self.phonemize_word("percent");
                return num_alts
                    .into_iter()
                    .map(|n| format!("{}{}", n, pct))
                    .collect();
            }
        }

        // Currency: e.g., "$100"
        if let Some(num_str) = cleaned.strip_prefix('$') {
            let digits: String = num_str.chars().filter(|c| *c != ',').collect();
            if let Ok(n) = digits.parse::<u64>() {
                let unit = self.phonemize_word(if n == 1 { "dollar" } else { "dollars" });
                return integer_to_english_variants(n)
                    .into_iter()
                    .map(|ws| format!("{}{}", self.phonemize_words_to_ipa(&ws), unit))
                    .collect();
            }
        }

        // General decimal like "3.14"
        if let Some((a, b)) = cleaned.split_once('.') {
            if !a.is_empty()
                && !b.is_empty()
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_digit())
            {
                let alts = self.phonemize_number_string(cleaned);
                if !alts.is_empty() {
                    return alts;
                }
            }
        }

        // Ordinal like "1st", "2nd", "3rd", "4th", "21st"
        if let Some(ord_words) = parse_ordinal_words(&cleaned.to_ascii_lowercase()) {
            let ipa = self.phonemize_words_to_ipa(&ord_words);
            if !ipa.is_empty() {
                return vec![ipa];
            }
        }

        // Universal structural decomposition:
        // Splits hyphens/slashes/dots, CamelCase, and Letter<->Digit transitions!
        // Example: "EC2" -> [Letters("EC"), Number(2)]
        // Example: "S3" -> [Letters("S"), Number(3)]
        // Example: "DynamoDB" -> [Letters("Dynamo"), Letters("DB")]
        // Example: "IPv4" -> [Letters("IP"), Letters("v"), Number(4)]
        // Example: "Route53" -> [Letters("Route"), Number(53)]
        let chunks = split_structural_chunks(cleaned);
        if chunks.is_empty() {
            return Vec::new();
        }

        let mut per_chunk_alts: Vec<Vec<String>> = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            let mut alts: Vec<String> = Vec::new();
            match chunk {
                StructuralChunk::Number(n) => {
                    for word_seq in integer_to_english_variants(n) {
                        let ipa = self.phonemize_words_to_ipa(&word_seq);
                        if !ipa.is_empty() && !alts.contains(&ipa) {
                            alts.push(ipa);
                        }
                    }
                    // Also allow digit-by-digit reading for 2-4 digit numbers (e.g. "53" -> "five three")
                    let ds = n.to_string();
                    if ds.len() >= 2 && ds.len() <= 4 {
                        let digit_words: Vec<String> = ds
                            .chars()
                            .filter_map(|c| c.to_digit(10))
                            .filter_map(|d| {
                                integer_to_english_variants(d as u64)
                                    .into_iter()
                                    .next()
                                    .and_then(|v| v.into_iter().next())
                            })
                            .collect();
                        let digit_ipa = self.phonemize_words_to_ipa(&digit_words);
                        if !digit_ipa.is_empty() && !alts.contains(&digit_ipa) {
                            alts.push(digit_ipa);
                        }
                    }
                }
                StructuralChunk::Letters { raw, all_upper } => {
                    let lower = raw.to_ascii_lowercase();

                    // 1. Standard word / neural G2P pronunciation
                    let word_ipa = self.phonemize_word(&lower);
                    if !word_ipa.is_empty() && !alts.contains(&word_ipa) {
                        alts.push(word_ipa);
                    }

                    // 2. Universal letter-by-letter spelling for:
                    //    - single letters ("S", "v", "x")
                    //    - short ALL-CAPS tokens (2..=5 letters like "EC", "DB", "IAM", "VPC", "AWS", "RDS", "API", "SQL")
                    //    - short consonant-only tokens (no vowels: "ec", "db", "vpc", "grpc", "cli", "sdk", "tls")
                    if raw.len() == 1
                        || (all_upper && raw.len() <= 5)
                        || (raw.len() <= 5 && has_no_vowel(&lower))
                    {
                        let spelled: String = lower
                            .chars()
                            .filter_map(letter_ipa)
                            .collect();
                        if !spelled.is_empty() && !alts.contains(&spelled) {
                            // Prefer spelled-out form first when all-uppercase or consonant-only
                            if all_upper || has_no_vowel(&lower) || raw.len() == 1 {
                                alts.insert(0, spelled);
                            } else {
                                alts.push(spelled);
                            }
                        }
                    }

                    // 3. Universal contraction expansion (e.g. "don't" -> also "do not", "it's" -> "it is")
                    if lower.contains('\'') {
                        if let Some(exp) = general_contraction_expansion(&lower) {
                            let exp_ipa = self.phonemize_words_to_ipa(
                                &exp.into_iter().map(String::from).collect::<Vec<_>>(),
                            );
                            if !exp_ipa.is_empty() && !alts.contains(&exp_ipa) {
                                alts.push(exp_ipa);
                            }
                        }
                    }
                }
            }
            if !alts.is_empty() {
                per_chunk_alts.push(alts);
            }
        }

        if per_chunk_alts.is_empty() {
            return Vec::new();
        }

        // Cartesian product capped at 8 alternatives so multi-chunk tokens stay compact
        let mut combined = vec![String::new()];
        for chunk_alts in per_chunk_alts {
            let mut next = Vec::new();
            for prefix in &combined {
                for alt in &chunk_alts {
                    let s = format!("{}{}", prefix, alt);
                    if !next.contains(&s) {
                        next.push(s);
                    }
                    if next.len() >= 8 {
                        break;
                    }
                }
                if next.len() >= 8 {
                    break;
                }
            }
            combined = next;
        }
        combined
    }

    fn phonemize_number_string(&self, s: &str) -> Vec<String> {
        let no_commas: String = s.chars().filter(|c| *c != ',').collect();
        if let Ok(n) = no_commas.parse::<u64>() {
            return integer_to_english_variants(n)
                .into_iter()
                .map(|ws| self.phonemize_words_to_ipa(&ws))
                .filter(|p| !p.is_empty())
                .collect();
        }
        if let Some((a, b)) = no_commas.split_once('.') {
            if let Ok(int_part) = a.parse::<u64>() {
                if !b.is_empty() && b.chars().all(|c| c.is_ascii_digit()) {
                    let mut words = integer_to_english_variants(int_part)
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    words.push("point".into());
                    for ch in b.chars() {
                        if let Some(d) = ch.to_digit(10) {
                            if let Some(dw) = integer_to_english_variants(d as u64).into_iter().next()
                            {
                                words.extend(dw);
                            }
                        }
                    }
                    let ipa = self.phonemize_words_to_ipa(&words);
                    if !ipa.is_empty() {
                        return vec![ipa];
                    }
                }
            }
        }
        Vec::new()
    }
}

pub fn strip_stress(ipa: &str) -> String {
    ipa.chars()
        .filter(|&c| !matches!(c, 'ˈ' | 'ˌ' | ' '))
        .collect()
}

/// Tokenizes a raw ASR transcript string into clean lowercase alphanumeric/apostrophe words.
pub fn tokenize_transcript(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(|c: char| {
        c.is_whitespace() || c == '-' || c == '\u{2013}' || c == '\u{2014}'
    }) {
        let mut s = String::with_capacity(part.len());
        for ch in part.chars() {
            match ch {
                '\u{2018}' | '\u{2019}' | '\u{2032}' | '`' => s.push('\''),
                c if c.is_ascii_alphanumeric() || c == '\'' => s.push(c.to_ascii_lowercase()),
                _ => {}
            }
        }
        let norm = s.trim_matches('\'').to_string();
        if !norm.is_empty() {
            out.push(norm);
        }
    }
    out
}

fn has_no_vowel(lower: &str) -> bool {
    !lower
        .chars()
        .any(|c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y'))
}

fn should_spell_only(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    raw.len() >= 2 && raw.len() <= 4 && has_no_vowel(&lower)
}

#[derive(Debug, PartialEq, Eq)]
pub enum StructuralChunk {
    Letters { raw: String, all_upper: bool },
    Number(u64),
}

/// Universally splits any token on punctuation delimiters (`-`, `/`, `_`, `.`),
/// `CamelCase` transitions (`DynamoDB` -> `Dynamo`, `DB`), and `letter <-> digit`
/// transitions (`EC2` -> `EC`, `2`; `S3` -> `S`, `3`; `IPv4` -> `IP`, `v`, `4`).
pub fn split_structural_chunks(token: &str) -> Vec<StructuralChunk> {
    let mut out = Vec::new();
    for segment in token.split(|c: char| matches!(c, '-' | '/' | '_' | '.' | ':' | ',')) {
        let chars: Vec<char> = segment
            .chars()
            .map(|c| match c {
                '\u{2018}' | '\u{2019}' | '\u{2032}' | '`' => '\'',
                other => other,
            })
            .filter(|c| c.is_ascii_alphanumeric() || *c == '\'')
            .collect();
        if chars.is_empty() {
            continue;
        }

        let mut i = 0;
        while i < chars.len() {
            if chars[i].is_ascii_digit() {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let num_str: String = chars[start..i].iter().collect();
                if let Ok(n) = num_str.parse::<u64>() {
                    out.push(StructuralChunk::Number(n));
                }
                continue;
            }

            if chars[i] == '\'' {
                i += 1;
                continue;
            }

            // Collect alphabetic run, splitting on CamelCase boundaries:
            //   lower -> Upper  (e.g. "Dynamo|DB", "i|OS", "g|RPC")
            //   Upper Upper -> lower+lower  (e.g. "HTTP|Server", "XML|Parser")
            //   Upper Upper -> single lower at end/before digit (e.g. "IP|v|4")
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '\'') {
                let prev = chars[i - 1];
                let curr = chars[i];
                let next = chars.get(i + 1).copied();
                let next2 = chars.get(i + 2).copied();

                if prev.is_ascii_lowercase() && curr.is_ascii_uppercase() {
                    break;
                }
                // "HTTP|Server": break before 'S' when followed by lowercase
                if prev.is_ascii_uppercase()
                    && curr.is_ascii_uppercase()
                    && next.map(|n| n.is_ascii_lowercase()).unwrap_or(false)
                    && next2.map(|n| n.is_ascii_lowercase()).unwrap_or(false)
                {
                    break;
                }
                // "IP|v4": break between uppercase run (>=2) and single trailing lowercase letter
                if (i - start) >= 2
                    && prev.is_ascii_uppercase()
                    && curr.is_ascii_lowercase()
                    && !next.map(|n| n.is_ascii_lowercase()).unwrap_or(false)
                {
                    break;
                }
                i += 1;
            }

            let raw: String = chars[start..i].iter().collect();
            let trimmed = raw.trim_matches('\'').to_string();
            if !trimmed.is_empty() {
                let all_upper = trimmed
                    .chars()
                    .filter(|c| c.is_ascii_alphabetic())
                    .all(|c| c.is_ascii_uppercase());
                out.push(StructuralChunk::Letters {
                    raw: trimmed,
                    all_upper,
                });
            }
        }
    }
    out
}

fn integer_to_english_variants(n: u64) -> Vec<Vec<String>> {
    const ONES: &[&str] = &[
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen",
        "nineteen",
    ];
    const TENS: &[&str] = &[
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];

    fn under_thousand(n: u64) -> Vec<String> {
        let mut out = Vec::new();
        if n >= 100 {
            out.push(ONES[(n / 100) as usize].to_string());
            out.push("hundred".to_string());
            let rem = n % 100;
            if rem > 0 {
                out.extend(under_thousand(rem));
            }
            return out;
        }
        if n >= 20 {
            out.push(TENS[(n / 10) as usize].to_string());
            let rem = n % 10;
            if rem > 0 {
                out.push(ONES[rem as usize].to_string());
            }
        } else {
            out.push(ONES[n as usize].to_string());
        }
        out
    }

    let mut variants = Vec::new();
    if n < 1000 {
        if n == 100 {
            variants.push(vec!["one".into(), "hundred".into()]);
            variants.push(vec!["a".into(), "hundred".into()]);
            variants.push(vec!["hundred".into()]);
        } else {
            variants.push(under_thousand(n));
        }
        return variants;
    }

    if n < 1_000_000 {
        let thousands = n / 1000;
        let rem = n % 1000;
        let mut standard = under_thousand(thousands);
        standard.push("thousand".into());
        if rem > 0 {
            standard.extend(under_thousand(rem));
        }
        variants.push(standard);

        if (1900..=2099).contains(&n) {
            let hi = n / 100;
            let lo = n % 100;
            if lo == 0 {
                let mut yr = under_thousand(hi);
                yr.push("hundred".into());
                variants.push(yr);
            } else if lo < 10 {
                let mut yr = under_thousand(hi);
                yr.push("oh".into());
                yr.push(ONES[lo as usize].to_string());
                variants.push(yr);
            } else {
                let mut yr = under_thousand(hi);
                yr.extend(under_thousand(lo));
                variants.push(yr);
            }
        }
        return variants;
    }

    variants
}

fn parse_ordinal_words(lower: &str) -> Option<Vec<String>> {
    let num_str = lower
        .strip_suffix("st")
        .or_else(|| lower.strip_suffix("nd"))
        .or_else(|| lower.strip_suffix("rd"))
        .or_else(|| lower.strip_suffix("th"))?;
    if num_str.is_empty() || !num_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u64 = num_str.parse().ok()?;
    let w = match n {
        1 => "first",
        2 => "second",
        3 => "third",
        4 => "fourth",
        5 => "fifth",
        6 => "sixth",
        7 => "seventh",
        8 => "eighth",
        9 => "ninth",
        10 => "tenth",
        11 => "eleventh",
        12 => "twelfth",
        _ => return None,
    };
    Some(vec![w.into()])
}

fn general_contraction_expansion(word: &str) -> Option<Vec<&'static str>> {
    match word {
        "i'm" => Some(vec!["i", "am"]),
        "i've" => Some(vec!["i", "have"]),
        "i'll" => Some(vec!["i", "will"]),
        "i'd" => Some(vec!["i", "would"]),
        "you're" => Some(vec!["you", "are"]),
        "you've" => Some(vec!["you", "have"]),
        "you'll" => Some(vec!["you", "will"]),
        "you'd" => Some(vec!["you", "would"]),
        "he's" => Some(vec!["he", "is"]),
        "she's" => Some(vec!["she", "is"]),
        "it's" => Some(vec!["it", "is"]),
        "we're" => Some(vec!["we", "are"]),
        "we've" => Some(vec!["we", "have"]),
        "we'll" => Some(vec!["we", "will"]),
        "they're" => Some(vec!["they", "are"]),
        "they've" => Some(vec!["they", "have"]),
        "they'll" => Some(vec!["they", "will"]),
        "that's" => Some(vec!["that", "is"]),
        "there's" => Some(vec!["there", "is"]),
        "here's" => Some(vec!["here", "is"]),
        "what's" => Some(vec!["what", "is"]),
        "who's" => Some(vec!["who", "is"]),
        "let's" => Some(vec!["let", "us"]),
        "don't" => Some(vec!["do", "not"]),
        "doesn't" => Some(vec!["does", "not"]),
        "didn't" => Some(vec!["did", "not"]),
        "can't" => Some(vec!["cannot"]),
        "won't" => Some(vec!["will", "not"]),
        "wouldn't" => Some(vec!["would", "not"]),
        "shouldn't" => Some(vec!["should", "not"]),
        "couldn't" => Some(vec!["could", "not"]),
        "isn't" => Some(vec!["is", "not"]),
        "aren't" => Some(vec!["are", "not"]),
        "wasn't" => Some(vec!["was", "not"]),
        "weren't" => Some(vec!["were", "not"]),
        "haven't" => Some(vec!["have", "not"]),
        "hasn't" => Some(vec!["has", "not"]),
        "hadn't" => Some(vec!["had", "not"]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::resolve_g2p_paths;

    #[test]
    fn structural_chunking_handles_alphanumerics_and_camel_case_generically() {
        assert_eq!(
            split_structural_chunks("EC2"),
            vec![
                StructuralChunk::Letters {
                    raw: "EC".into(),
                    all_upper: true
                },
                StructuralChunk::Number(2)
            ]
        );
        assert_eq!(
            split_structural_chunks("S3"),
            vec![
                StructuralChunk::Letters {
                    raw: "S".into(),
                    all_upper: true
                },
                StructuralChunk::Number(3)
            ]
        );
        assert_eq!(
            split_structural_chunks("DynamoDB"),
            vec![
                StructuralChunk::Letters {
                    raw: "Dynamo".into(),
                    all_upper: false
                },
                StructuralChunk::Letters {
                    raw: "DB".into(),
                    all_upper: true
                }
            ]
        );
        assert_eq!(
            split_structural_chunks("IPv4"),
            vec![
                StructuralChunk::Letters {
                    raw: "IP".into(),
                    all_upper: true
                },
                StructuralChunk::Letters {
                    raw: "v".into(),
                    all_upper: false
                },
                StructuralChunk::Number(4)
            ]
        );
    }

    #[test]
    fn neural_g2p_loads_and_phonemizes_dictionary_and_oov_words() {
        let Some((json_p, onnx_p)) = resolve_g2p_paths() else {
            return;
        };
        let g2p = NeuralG2p::load(&json_p, &onnx_p).expect("NeuralG2p should load cleanly via shared ORT");
        assert_eq!(g2p.phonemize_word("knight"), g2p.phonemize_word("night"));
        assert_eq!(g2p.phonemize_word("colonel"), g2p.phonemize_word("kernel"));

        // Out-of-vocabulary word inferred dynamically by neural ONNX model!
        let kube = g2p.phonemize_word("kubernetes");
        assert!(!kube.is_empty(), "expected neural G2P IPA for 'kubernetes', got empty");
        println!("Neural G2P 'kubernetes' -> {}", kube);

        // Dynamic alphanumeric decomposition (zero hardcoded brand list!)
        let ec2 = g2p.phonemize_target_token("EC2");
        let s3 = g2p.phonemize_target_token("S3");
        println!("EC2 -> {:?}, S3 -> {:?}", ec2, s3);
        assert!(ec2.iter().any(|p| p == "iːsiːtuː"));
        assert!(s3.iter().any(|p| p == "ɛsθɹiː"));
    }
}
