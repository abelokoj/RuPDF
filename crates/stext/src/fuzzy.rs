//! OCR-aware fuzzy text search (`E-33`) using weighted `Damerau-Levenshtein` distance.
//!
//! [`search_fuzzy`] matches queries against flattened page text with sliding-window and
//! token-aligned candidate evaluation, discounting common `OCR` character and digraph confusions
//! (`0`/`O`, `1`/`l`/`I`, `rn`/`m`, `cl`/`d`, `5`/`S`, `8`/`B`) and mapping every hit back to
//! exact page-space [`Quad`]s.

use rupdf_core::Quad;

use crate::{FlattenOptions, TextPage};

/// Case sensitivity for [`search_fuzzy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CaseMode {
    /// Fold ASCII and Unicode case before comparing characters.
    #[default]
    Insensitive,
    /// Distinguish upper-case and lower-case characters.
    Sensitive,
}

/// Whether common `OCR` glyph confusion pairs receive reduced substitution penalties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum OcrConfusionWeights {
    /// Discount common `OCR` misreadings (`0/O`, `1/l/I`, `rn/m`, `cl/d`, `5/S`, `8/B`).
    #[default]
    Enabled,
    /// Use uniform unit edit distance without `OCR` confusion discounts.
    Disabled,
}

/// Configuration for [`search_fuzzy`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FuzzySearchOptions {
    /// Maximum weighted edit distance accepted for a hit (default `2`).
    pub max_distance: usize,
    /// Minimum normalized similarity in `[0.0, 1.0]` required for a hit (default `0.7`).
    pub min_similarity: f32,
    /// Whether `OCR` confusion discounts apply during distance calculation.
    pub ocr_confusion_weights: OcrConfusionWeights,
    /// Case comparison behavior.
    pub case_mode: CaseMode,
    /// How page lines are flattened before fuzzy matching.
    pub flatten: FlattenOptions,
}

impl Default for FuzzySearchOptions {
    fn default() -> Self {
        Self {
            max_distance: 2,
            min_similarity: 0.7,
            ocr_confusion_weights: OcrConfusionWeights::Enabled,
            case_mode: CaseMode::Insensitive,
            flatten: FlattenOptions::default(),
        }
    }
}

/// One fuzzy match returned by [`search_fuzzy`].
#[derive(Debug, Clone, PartialEq)]
pub struct FuzzySearchHit {
    /// Zero-based page index provided by the caller.
    pub page: usize,
    /// Exact matched text slice on the page.
    pub text: String,
    /// Weighted `Damerau-Levenshtein` edit distance from the query.
    pub distance: f32,
    /// Normalized similarity score in `[0.0, 1.0]`, where `1.0` is an exact match.
    pub similarity: f32,
    /// Highlight quads in page space covering the matched characters.
    pub quads: Vec<Quad>,
}

/// Searches `page` for fuzzy matches of `needle` under `options`, returning non-overlapping hits
/// sorted in reading order with exact page-space [`Quad`]s.
#[must_use]
pub fn search_fuzzy(
    page: &TextPage,
    page_index: usize,
    needle: &str,
    options: &FuzzySearchOptions,
) -> Vec<FuzzySearchHit> {
    let trimmed = needle.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let flat = page.flatten(&options.flatten);
    let hay_str = flat.as_str();
    if hay_str.is_empty() {
        return Vec::new();
    }

    let needle_chars = normalize_chars(trimmed, options.case_mode);
    if needle_chars.is_empty() {
        return Vec::new();
    }

    // Build parallel vectors of normalized chars and their exact byte ranges in `hay_str`.
    let mut hay_chars: Vec<char> = Vec::with_capacity(hay_str.len());
    let mut hay_bytes: Vec<(usize, usize)> = Vec::with_capacity(hay_str.len());
    for (byte_start, raw_ch) in hay_str.char_indices() {
        let byte_end = byte_start + raw_ch.len_utf8();
        match options.case_mode {
            CaseMode::Sensitive => {
                hay_chars.push(raw_ch);
                hay_bytes.push((byte_start, byte_end));
            }
            CaseMode::Insensitive => {
                for lc in raw_ch.to_lowercase() {
                    hay_chars.push(lc);
                    hay_bytes.push((byte_start, byte_end));
                }
            }
        }
    }

    if hay_chars.is_empty() {
        return Vec::new();
    }

    let max_dist = options.max_distance as f32;
    let min_sim = options.min_similarity.clamp(0.0, 1.0);
    let n_len = needle_chars.len();
    let needle_words = trimmed.split_whitespace().count().max(1);

    // Collect candidate character spans `(start, end)`: both token-aligned windows and
    // character sliding windows around likely starts.
    let mut spans: Vec<(usize, usize)> = Vec::new();

    // 1. Token-aligned spans (sequences of `needle_words - 1..=needle_words + 1` tokens).
    let tokens = extract_token_spans(&hay_chars);
    let min_tok = needle_words.saturating_sub(1).max(1);
    let max_tok = needle_words + 1;
    for t_start in 0..tokens.len() {
        for count in min_tok..=max_tok {
            let Some(t_end) = tokens.get(t_start + count - 1) else {
                break;
            };
            let s = tokens[t_start].0;
            let e = t_end.1;
            let span_len = e - s;
            if span_len + options.max_distance + 2 >= n_len
                && span_len <= n_len + options.max_distance + 4
            {
                spans.push((s, e));
            }
        }
    }

    // 2. Sliding-window candidates (for substrings inside tokens or broken words).
    let min_win = n_len.saturating_sub(options.max_distance + 1).max(1);
    let max_win = (n_len + options.max_distance + 2).min(hay_chars.len());
    for start in 0..hay_chars.len() {
        if hay_chars[start].is_whitespace() {
            continue;
        }
        // Only evaluate inner-word starts when the query is a single word or starts nearby.
        let is_boundary = start == 0 || !hay_chars[start - 1].is_alphanumeric();
        if needle_words > 1 && !is_boundary {
            continue;
        }
        for win in min_win..=max_win {
            let end = start + win;
            if end > hay_chars.len() {
                break;
            }
            if hay_chars[end - 1].is_whitespace() {
                continue;
            }
            spans.push((start, end));
        }
    }

    spans.sort_unstable();
    spans.dedup();

    let limit = max_dist + 1e-4;
    let mut scratch = DamerauScratch::default();
    let mut raw_hits: Vec<CandidateHit> = Vec::new();
    for (c_start, c_end) in spans {
        let slice = &hay_chars[c_start..c_end];
        let dist = weighted_damerau_levenshtein_bounded(
            &needle_chars,
            slice,
            options.ocr_confusion_weights,
            limit,
            &mut scratch,
        );
        if dist > limit {
            continue;
        }
        let denom = n_len.max(slice.len()).max(1) as f32;
        let similarity = (1.0 - dist / denom).clamp(0.0, 1.0);
        if similarity + 1e-5 < min_sim {
            continue;
        }
        raw_hits.push(CandidateHit {
            c_start,
            c_end,
            distance: dist,
            similarity,
        });
    }

    // Greedily pick best non-overlapping hits (lowest distance, highest similarity, earliest start).
    raw_hits.sort_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then_with(|| b.similarity.total_cmp(&a.similarity))
            .then_with(|| a.c_start.cmp(&b.c_start))
            .then_with(|| a.c_end.cmp(&b.c_end))
    });

    let mut chosen: Vec<CandidateHit> = Vec::new();
    for cand in raw_hits {
        let overlaps = chosen
            .iter()
            .any(|kept| cand.c_start < kept.c_end && kept.c_start < cand.c_end);
        if !overlaps {
            chosen.push(cand);
        }
    }

    // Return hits in reading order.
    chosen.sort_by_key(|h| (h.c_start, h.c_end));

    let mut results = Vec::with_capacity(chosen.len());
    for hit in chosen {
        let byte_start = hay_bytes[hit.c_start].0;
        let byte_end = hay_bytes[hit.c_end - 1].1;
        let text = hay_str.get(byte_start..byte_end).unwrap_or("").to_owned();
        let char_range = flat.chars(byte_start..byte_end);
        let quads = if char_range.is_empty() {
            Vec::new()
        } else {
            page.quads(char_range)
        };
        results.push(FuzzySearchHit {
            page: page_index,
            text,
            distance: hit.distance,
            similarity: hit.similarity,
            quads,
        });
    }

    results
}

#[derive(Debug, Clone, Copy)]
struct CandidateHit {
    c_start: usize,
    c_end: usize,
    distance: f32,
    similarity: f32,
}

fn normalize_chars(text: &str, case_mode: CaseMode) -> Vec<char> {
    match case_mode {
        CaseMode::Sensitive => text.chars().collect(),
        CaseMode::Insensitive => text.chars().flat_map(char::to_lowercase).collect(),
    }
}

fn extract_token_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut tokens = Vec::new();
    let mut i = 0_usize;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        if start < i {
            tokens.push((start, i));
        }
    }
    tokens
}

/// Reusable 3-row rolling scratch buffer for `Damerau-Levenshtein` DP.
#[derive(Default)]
struct DamerauScratch {
    prev2: Vec<f32>,
    prev1: Vec<f32>,
    curr: Vec<f32>,
}

/// Computes weighted `Damerau-Levenshtein` distance between `a` and `b`, including adjacent
/// transpositions and optional `OCR` single-character and digraph confusion discounts.
#[cfg(test)]
#[must_use]
fn weighted_damerau_levenshtein(a: &[char], b: &[char], ocr: OcrConfusionWeights) -> f32 {
    let mut scratch = DamerauScratch::default();
    weighted_damerau_levenshtein_bounded(a, b, ocr, f32::INFINITY, &mut scratch)
}

/// Computes weighted `Damerau-Levenshtein` distance using a 3-row rolling buffer with diagonal
/// banding and early row-minimum bailout when the distance must exceed `limit`.
#[must_use]
fn weighted_damerau_levenshtein_bounded(
    a: &[char],
    b: &[char],
    ocr: OcrConfusionWeights,
    limit: f32,
    scratch: &mut DamerauScratch,
) -> f32 {
    let m = a.len();
    let n = b.len();
    if m == 0 {
        return n as f32;
    }
    if n == 0 {
        return m as f32;
    }

    let min_step = if ocr == OcrConfusionWeights::Enabled {
        0.30_f32
    } else {
        1.0_f32
    };
    let band = if limit.is_finite() {
        if (m.abs_diff(n) as f32) * min_step > limit {
            return f32::INFINITY;
        }
        ((limit / min_step).ceil() as usize).saturating_add(1)
    } else {
        m.max(n)
    };

    let cols = n + 1;
    scratch.prev2.clear();
    scratch.prev2.resize(cols, f32::INFINITY);
    scratch.prev1.clear();
    scratch.prev1.reserve(cols);
    for j in 0..cols {
        scratch.prev1.push(j as f32);
    }
    scratch.curr.clear();
    scratch.curr.resize(cols, f32::INFINITY);

    let mut prev1_min = 0.0_f32;
    for i in 1..=m {
        scratch.curr.fill(f32::INFINITY);
        scratch.curr[0] = i as f32;
        let mut curr_min = scratch.curr[0];
        let ca = a[i - 1];
        let j_start = i.saturating_sub(band).max(1);
        let j_end = i.saturating_add(band).min(n);

        for j in j_start..=j_end {
            let cb = b[j - 1];
            let sub = substitution_cost(ca, cb, ocr);
            let del = scratch.prev1[j] + 1.0;
            let ins = scratch.curr[j - 1] + 1.0;
            let rep = scratch.prev1[j - 1] + sub;
            let mut best = del.min(ins).min(rep);

            // Adjacent transposition (Damerau).
            if i > 1 && j > 1 && ca == b[j - 2] && a[i - 2] == cb {
                let trans = scratch.prev2[j - 2] + 1.0;
                best = best.min(trans);
            }

            // OCR 2-to-1 and 1-to-2 digraph confusions (`rn` <-> `m`, `cl` <-> `d`, etc.).
            if ocr == OcrConfusionWeights::Enabled {
                if i > 1
                    && let Some(cost) = digraph_confusion_cost(a[i - 2], ca, cb)
                {
                    best = best.min(scratch.prev2[j - 1] + cost);
                }
                if j > 1
                    && let Some(cost) = digraph_confusion_cost(b[j - 2], cb, ca)
                {
                    best = best.min(scratch.prev1[j - 2] + cost);
                }
            }

            scratch.curr[j] = best;
            if best < curr_min {
                curr_min = best;
            }
        }

        if curr_min > limit && prev1_min > limit {
            return f32::INFINITY;
        }
        std::mem::swap(&mut scratch.prev2, &mut scratch.prev1);
        std::mem::swap(&mut scratch.prev1, &mut scratch.curr);
        prev1_min = curr_min;
    }

    scratch.prev1[n]
}

fn substitution_cost(a: char, b: char, ocr: OcrConfusionWeights) -> f32 {
    if a == b {
        return 0.0;
    }
    if ocr == OcrConfusionWeights::Disabled {
        return 1.0;
    }
    let la = a.to_ascii_lowercase();
    let lb = b.to_ascii_lowercase();
    let pair = if la <= lb { (la, lb) } else { (lb, la) };
    match pair {
        ('0', 'o')
        | ('1', 'i')
        | ('1', 'l')
        | ('i', 'l')
        | ('1', '|')
        | ('i', '|')
        | ('l', '|')
        | ('5', 's')
        | ('8', 'b') => 0.25,
        ('2', 'z') | ('6', 'g') | ('9', 'g') | ('c', 'e') | ('u', 'v') => 0.35,
        _ => 1.0,
    }
}

fn digraph_confusion_cost(c1: char, c2: char, single: char) -> Option<f32> {
    let a = c1.to_ascii_lowercase();
    let b = c2.to_ascii_lowercase();
    let s = single.to_ascii_lowercase();
    match (a, b, s) {
        ('r', 'n', 'm') | ('c', 'l', 'd') | ('v', 'v', 'w') => Some(0.30),
        ('l', 'i', 'h') | ('i', 'i', 'u') => Some(0.35),
        _ => None,
    }
}

const _: () = {
    const fn assert_shared<T: Send + Sync + 'static>() {}
    assert_shared::<CaseMode>();
    assert_shared::<OcrConfusionWeights>();
    assert_shared::<FuzzySearchOptions>();
    assert_shared::<FuzzySearchHit>();
};

#[cfg(test)]
mod tests {
    use rupdf_core::{ColorRgba8, Point, Rect};
    use rupdf_font::WritingMode;

    use super::*;
    use crate::{Block, BlockContent, FontId, Line, Style, TextBlock, TextChar, TextRole};

    fn make_text_page(lines_text: &[&str]) -> TextPage {
        let mut chars = Vec::new();
        let mut lines = Vec::new();
        for (line_idx, text) in lines_text.iter().enumerate() {
            let y = 20.0 + line_idx as f32 * 18.0;
            let start = chars.len() as u32;
            let mut x = 10.0_f32;
            let mut bbox = Rect::INVALID;
            for c in text.chars() {
                let quad = Quad {
                    ul: Point::new(x, y - 10.0),
                    ur: Point::new(x + 7.0, y - 10.0),
                    ll: Point::new(x, y + 2.0),
                    lr: Point::new(x + 7.0, y + 2.0),
                };
                bbox = bbox.enclose(quad.bounds());
                chars.push(TextChar {
                    c,
                    origin: Point::new(x, y),
                    quad,
                    size: 12.0,
                    color: ColorRgba8::BLACK,
                    style: Style::default(),
                    bidi_level: 0,
                    font: FontId(0),
                    language: None,
                    structure: None,
                });
                x += 7.0;
            }
            let end = chars.len() as u32;
            lines.push(Line {
                chars: start..end,
                bbox,
                direction: Point::new(1.0, 0.0),
                writing_mode: WritingMode::Horizontal,
                size: 12.0,
                starts_block: line_idx == 0,
                is_joined: false,
            });
        }
        let line_count = lines.len() as u32;
        TextPage {
            bounds: Rect::new(0.0, 0.0, 500.0, 400.0),
            blocks: vec![Block {
                bbox: Rect::new(10.0, 10.0, 400.0, 200.0),
                content: BlockContent::Text(TextBlock {
                    lines: 0..line_count,
                    role: TextRole::Body,
                }),
            }],
            lines,
            chars,
            ..TextPage::default()
        }
    }

    #[test]
    fn finds_ocr_confusions_and_transpositions_with_quads() {
        let page = make_text_page(&[
            "The rnapping of m0dern clata in 5ample 8ook",
            "Invoce number 1042",
        ]);
        let opts = FuzzySearchOptions::default();

        // OCR digraph `rn` -> `m`
        let hits = search_fuzzy(&page, 0, "mapping", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "rnapping");
        assert!(hits[0].distance < 0.5);
        assert!(!hits[0].quads.is_empty());

        // OCR `0/O`
        let hits = search_fuzzy(&page, 0, "modern", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "m0dern");
        assert!(hits[0].distance <= 0.3);

        // OCR `cl` -> `d`
        let hits = search_fuzzy(&page, 0, "data", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "clata");

        // OCR `5/S` and `8/B`
        let hits = search_fuzzy(&page, 0, "Sample", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "5ample");

        let hits = search_fuzzy(&page, 0, "Book", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "8ook");

        // Regular missing-letter typo
        let hits = search_fuzzy(&page, 2, "Invoice", &opts);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 2);
        assert_eq!(hits[0].text, "Invoce");
        assert!((hits[0].distance - 1.0).abs() < 1e-4);
        assert!(!hits[0].quads.is_empty());
    }

    #[test]
    fn ocr_discount_outperforms_uniform_distance_on_noisy_ocr() {
        let ocr_dist = weighted_damerau_levenshtein(
            &['m', 'o', 'd', 'e', 'r', 'n'],
            &['r', 'n', '0', 'c', 'l', 'e', 'r', 'n'],
            OcrConfusionWeights::Enabled,
        );
        let plain_dist = weighted_damerau_levenshtein(
            &['m', 'o', 'd', 'e', 'r', 'n'],
            &['r', 'n', '0', 'c', 'l', 'e', 'r', 'n'],
            OcrConfusionWeights::Disabled,
        );
        assert!(ocr_dist < 1.0, "expected < 1.0, got {ocr_dist}");
        assert!(plain_dist >= 4.0, "expected >= 4.0, got {plain_dist}");
    }
}
