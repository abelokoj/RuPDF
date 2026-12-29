//! Page range parser (`1-5,odd,even,N-1,r1,all`) with `MuPDF`-compatible upper-bound clamping.

use crate::error::{CliError, CliResult};

/// Parses one or more page-range specifications into 0-based page indices.
///
/// Supported syntax (comma-separated terms, 1-based page numbers):
/// - Single page: `1`, `N` (last page), `r1` (last page), `r2` (second-to-last)
/// - Inclusive range: `2-5`, `5-2` (reversed), `1-N`, `N-1`, `3-` (3 to end), `-5` (1 to 5)
/// - Keywords: `all`, `odd` (1, 3, 5, ...), `even` (2, 4, 6, ...)
/// - Parity-filtered range: `odd:1-10`, `even:1-10`
///
/// Out-of-range upper bounds in ranges (such as `1-9999` on an 8-page document) are clamped to
/// `1..=page_count`. When `specs` is empty, returns `0..page_count`.
///
/// # Errors
///
/// Returns [`CliError::Usage`] if a range token is syntactically malformed, uses page `0`, or
/// resolves to `0` valid pages.
pub(crate) fn parse_page_ranges(specs: &[String], page_count: usize) -> CliResult<Vec<usize>> {
    if specs.is_empty() {
        return Ok((0..page_count).collect());
    }
    let mut result = Vec::new();
    let mut had_explicit_selector = false;
    for spec in specs {
        had_explicit_selector |= parse_single_spec(spec, page_count, &mut result)?;
    }
    if had_explicit_selector && result.is_empty() {
        return Err(CliError::usage(format!(
            "page range {:?} selected 0 valid pages (document has {page_count} page(s))",
            specs.join(",")
        )));
    }
    Ok(result)
}

/// Parses a single comma-separated page-range string into 0-based page indices.
///
/// Out-of-range upper bounds in ranges are clamped to `1..=page_count`.
///
/// # Errors
///
/// Returns [`CliError::Usage`] for invalid syntax, page `0`, or a range resolving to `0` valid
/// pages.
pub(crate) fn parse_page_range(spec: &str, page_count: usize) -> CliResult<Vec<usize>> {
    let mut out = Vec::new();
    let had_explicit_selector = parse_single_spec(spec, page_count, &mut out)?;
    if had_explicit_selector && out.is_empty() {
        return Err(CliError::usage(format!(
            "page range {spec:?} selected 0 valid pages (document has {page_count} page(s))"
        )));
    }
    Ok(out)
}

/// Parses `spec` into `out` and returns whether at least one explicit page/range selector was seen.
fn parse_single_spec(spec: &str, page_count: usize, out: &mut Vec<usize>) -> CliResult<bool> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }
    let mut had_explicit_selector = false;
    for raw_token in trimmed.split(',') {
        let token = raw_token.trim();
        if token.is_empty() {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if lower == "all" || lower == "*" {
            out.extend(0..page_count);
            continue;
        }
        if lower == "odd" {
            out.extend((0..page_count).filter(|&i| i % 2 == 0));
            continue;
        }
        if lower == "even" {
            out.extend((0..page_count).filter(|&i| i % 2 == 1));
            continue;
        }

        had_explicit_selector = true;

        // Optional `odd:` / `even:` prefix over a sub-range.
        let (parity, body) = if let Some(rest) = lower.strip_prefix("odd:") {
            (Some(0_usize), rest)
        } else if let Some(rest) = lower.strip_prefix("even:") {
            (Some(1_usize), rest)
        } else {
            (None, token)
        };

        let mut expanded = Vec::new();
        if let Some((start_s, end_s)) = body.split_once('-') {
            if page_count == 0 {
                return Err(CliError::usage(format!(
                    "page range {token:?} invalid for empty document"
                )));
            }
            let start = if start_s.trim().is_empty() {
                1_isize
            } else {
                parse_page_endpoint_1based(start_s.trim(), page_count)?
            };
            let end = if end_s.trim().is_empty() {
                page_count as isize
            } else {
                parse_page_endpoint_1based(end_s.trim(), page_count)?
            };
            let max_page = page_count as isize;
            if start <= end {
                let lo = start.max(1);
                let hi = end.min(max_page);
                if lo <= hi {
                    expanded.extend(((lo - 1) as usize)..=((hi - 1) as usize));
                }
            } else {
                let hi = start.min(max_page);
                let lo = end.max(1);
                if lo <= hi {
                    expanded.extend((((lo - 1) as usize)..=((hi - 1) as usize)).rev());
                }
            }
        } else {
            let page = parse_page_endpoint_1based(body.trim(), page_count)?;
            if page >= 1 && (page as usize) <= page_count {
                expanded.push((page - 1) as usize);
            }
        }

        match parity {
            Some(rem) => out.extend(expanded.into_iter().filter(|&i| i % 2 == rem)),
            None => out.extend(expanded),
        }
    }
    Ok(had_explicit_selector)
}

/// Parses one 1-based page endpoint (`N`, `end`, `r<k>`, or positive integer), allowing upper
/// bounds beyond `page_count` so callers can clamp ranges cleanly while rejecting `0` and
/// syntactically invalid tokens.
fn parse_page_endpoint_1based(token: &str, page_count: usize) -> CliResult<isize> {
    if token.is_empty() {
        return Err(CliError::usage("empty page number in page range"));
    }
    if token.eq_ignore_ascii_case("n") || token.eq_ignore_ascii_case("end") {
        if page_count == 0 {
            return Err(CliError::usage(format!(
                "page {token:?} out of range: document has 0 pages"
            )));
        }
        return Ok(page_count as isize);
    }
    if let Some(rest) = token
        .strip_prefix('r')
        .or_else(|| token.strip_prefix('R'))
        .filter(|s| !s.is_empty())
    {
        let from_end: usize = rest
            .parse()
            .map_err(|_| CliError::usage(format!("invalid reverse page number {token:?}")))?;
        if from_end == 0 {
            return Err(CliError::usage(format!(
                "reverse page {token:?} must be >= r1"
            )));
        }
        let max_page = isize::try_from(page_count).unwrap_or(isize::MAX);
        let offset = isize::try_from(from_end).unwrap_or(isize::MAX);
        return Ok(max_page.saturating_add(1).saturating_sub(offset));
    }
    let one_based: usize = token
        .parse()
        .map_err(|_| CliError::usage(format!("invalid page number {token:?}")))?;
    if one_based == 0 {
        return Err(CliError::usage(
            "page 0 is invalid (page numbers are 1-based)",
        ));
    }
    Ok(isize::try_from(one_based).unwrap_or(isize::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_page_ranges() {
        assert_eq!(parse_page_range("1-3", 5).expect("range"), vec![0, 1, 2]);
        assert_eq!(parse_page_range("N-1", 4).expect("rev"), vec![3, 2, 1, 0]);
        assert_eq!(parse_page_range("odd", 5).expect("odd"), vec![0, 2, 4]);
        assert_eq!(parse_page_range("even", 5).expect("even"), vec![1, 3]);
        assert_eq!(
            parse_page_range("r2-r1,1", 5).expect("reverse"),
            vec![3, 4, 0]
        );
        assert_eq!(parse_page_range("3-", 5).expect("open end"), vec![2, 3, 4]);
        assert_eq!(parse_page_range("-2", 5).expect("open start"), vec![0, 1]);
        assert_eq!(
            parse_page_range("odd:2-5", 5).expect("filtered"),
            vec![2, 4]
        );
    }

    #[test]
    fn clamps_upper_bounds_to_document_page_count() {
        assert_eq!(
            parse_page_range("1-9999", 8).expect("clamped full range"),
            vec![0, 1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(
            parse_page_range("5-9999", 8).expect("clamped tail"),
            vec![4, 5, 6, 7]
        );
        assert_eq!(
            parse_page_range("9999-6", 8).expect("clamped reversed"),
            vec![7, 6, 5]
        );
        assert_eq!(
            parse_page_range("odd:1-9999", 5).expect("clamped odd"),
            vec![0, 2, 4]
        );
        assert_eq!(
            parse_page_range("r10-r1", 4).expect("clamped reverse lower"),
            vec![0, 1, 2, 3]
        );
        assert_eq!(parse_page_range("2,99", 5).expect("partial valid"), vec![1]);
    }

    #[test]
    fn rejects_zero_syntax_errors_and_empty_resolved_ranges() {
        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("0-3", 5).is_err());
        assert!(parse_page_range("6", 5).is_err());
        assert!(parse_page_range("10-20", 8).is_err());
        assert!(parse_page_range("20-10", 8).is_err());
        assert!(parse_page_range("r6", 5).is_err());
        assert!(parse_page_range("r0", 5).is_err());
        assert!(parse_page_range("abc", 5).is_err());
        assert!(parse_page_range("1-5", 0).is_err());
    }
}
