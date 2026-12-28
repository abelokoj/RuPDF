//! Reads content streams: operators with their operands, and inline images
//! (ISO 32000-2, 7.8.2 and 8.9.7).

use super::lexer::{is_delimiter, is_whitespace};
use super::object::{Dict, Name, Object};
use super::parser::{Item, Parser};
use super::stream_end::filter_end;

/// Operands kept for one operator. No operator takes more than 33.
const MAX_OPERANDS: usize = 256;

/// Bytes to look past a doubtful `EI` for a better one.
const EI_REACH: usize = 4096;

/// One step of a content stream.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentItem<'a> {
    /// An operator with the operands before it.
    Operation {
        /// The operands, in order.
        operands: Vec<Object>,
        /// The operator, such as `Tj`.
        operator: &'a [u8],
    },
    /// An inline image: everything from `BI` to `EI`.
    InlineImage {
        /// The image dictionary, with abbreviated keys, filters, and color spaces written out.
        dict: Dict,
        /// The encoded image data.
        data: &'a [u8],
    },
}

/// One step of a content stream when reusing a caller-owned operand buffer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ContentStep<'a> {
    /// An operator whose operands were placed in the caller's buffer.
    Operation(&'a [u8]),
    /// An inline image: everything from `BI` to `EI`.
    InlineImage {
        /// The image dictionary, with abbreviated keys, filters, and color spaces written out.
        dict: Dict,
        /// The encoded image data.
        data: &'a [u8],
    },
}

/// Iterates over the operations of a decoded content stream, skipping what makes no sense.
#[derive(Debug, Clone)]
pub struct ContentParser<'a> {
    data: &'a [u8],
    parser: Parser<'a>,
}

impl<'a> ContentParser<'a> {
    /// Starts reading; anything nested deeper than `max_depth` reads as null.
    #[must_use]
    pub const fn new(data: &'a [u8], max_depth: usize) -> Self {
        Self {
            data,
            parser: Parser::for_content(data, max_depth),
        }
    }

    /// Returns the offset of the next byte to read.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.parser.position()
    }

    /// Reads the next operation, reusing `operands` across calls to avoid per-operator allocations.
    pub(crate) fn next_into(&mut self, operands: &mut Vec<Object>) -> Option<ContentStep<'a>> {
        operands.clear();
        loop {
            match self.parser.item() {
                Item::Value(value) => {
                    if operands.len() == MAX_OPERANDS {
                        // The operator uses the operands nearest to it.
                        operands.drain(..MAX_OPERANDS / 2);
                    }
                    operands.push(value);
                }
                Item::Keyword(b"BI") => {
                    operands.clear();
                    let ContentItem::InlineImage { dict, data } = self.inline_image() else {
                        unreachable!();
                    };
                    return Some(ContentStep::InlineImage { dict, data });
                }
                Item::Keyword(operator) => return Some(ContentStep::Operation(operator)),
                Item::ArrayClose | Item::DictClose => {}
                Item::Eof => return None,
            }
        }
    }

    fn inline_image(&mut self) -> ContentItem<'a> {
        let mut dict = Dict::new();
        let mut abbreviated = 0_u16;
        loop {
            let before = self.parser.position();
            match self.parser.item() {
                Item::Value(Object::Name(key)) => {
                    let before = self.parser.position();
                    match self.parser.item() {
                        Item::Value(value) => {
                            let (key, skip) = match abbreviated_key(key.as_bytes()) {
                                Some((full, bit)) => {
                                    abbreviated |= bit;
                                    (Name::new(full), false)
                                }
                                None => {
                                    let bit = full_key_bit(key.as_bytes());
                                    (key, bit != 0 && (abbreviated & bit) != 0)
                                }
                            };
                            if !skip {
                                let value = if key == "ColorSpace" {
                                    full_color_space(value)
                                } else if key == "Filter" {
                                    full_filter_value(value)
                                } else {
                                    value
                                };
                                dict.insert(key, value);
                            }
                        }
                        Item::Keyword(_) => self.parser.seek(before),
                        Item::Eof => break,
                        Item::ArrayClose | Item::DictClose => {}
                    }
                }
                Item::Keyword(word) if word.starts_with(b"ID") => {
                    // Data may touch the keyword; exactly one white-space byte follows it.
                    self.parser.seek(self.parser.position() - word.len() + 2);
                    break;
                }
                Item::Keyword(b"EI") => {
                    return ContentItem::InlineImage { dict, data: &[] };
                }
                Item::Keyword(b"BI") => {
                    self.parser.seek(before);
                    return ContentItem::InlineImage { dict, data: &[] };
                }
                Item::Eof => break,
                _ => {}
            }
        }
        let mut start = self.parser.position();
        if self.data.get(start).copied().is_some_and(is_whitespace) {
            start += 1;
        }
        let rest = self.data.get(start..).unwrap_or_default();
        let known = known_length(&dict, rest);
        let (length, after) = find_ei(rest, known);
        self.parser.seek(start + after);
        ContentItem::InlineImage {
            dict,
            data: &rest[..length],
        }
    }
}

impl<'a> Iterator for ContentParser<'a> {
    type Item = ContentItem<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut operands = Vec::new();
        loop {
            match self.parser.item() {
                Item::Value(value) => {
                    if operands.len() == MAX_OPERANDS {
                        // The operator uses the operands nearest to it.
                        operands.drain(..MAX_OPERANDS / 2);
                    }
                    operands.push(value);
                }
                Item::Keyword(b"BI") => return Some(self.inline_image()),
                Item::Keyword(operator) => {
                    return Some(ContentItem::Operation { operands, operator });
                }
                Item::ArrayClose | Item::DictClose => {}
                Item::Eof => return None,
            }
        }
    }
}

/// Maps an abbreviated inline image key to its full name and a unique precedence bit
/// (ISO 32000-2, table 91).
fn abbreviated_key(key: &[u8]) -> Option<(&'static str, u16)> {
    Some(match key {
        b"BPC" => ("BitsPerComponent", 1 << 0),
        b"CS" => ("ColorSpace", 1 << 1),
        b"D" => ("Decode", 1 << 2),
        b"DP" => ("DecodeParms", 1 << 3),
        b"F" => ("Filter", 1 << 4),
        b"H" => ("Height", 1 << 5),
        b"IM" => ("ImageMask", 1 << 6),
        b"I" => ("Interpolate", 1 << 7),
        b"L" => ("Length", 1 << 8),
        b"W" => ("Width", 1 << 9),
        _ => return None,
    })
}

/// Returns the precedence bit for a full inline image key that has an abbreviation.
fn full_key_bit(key: &[u8]) -> u16 {
    match key {
        b"BitsPerComponent" => 1 << 0,
        b"ColorSpace" => 1 << 1,
        b"Decode" => 1 << 2,
        b"DecodeParms" => 1 << 3,
        b"Filter" => 1 << 4,
        b"Height" => 1 << 5,
        b"ImageMask" => 1 << 6,
        b"Interpolate" => 1 << 7,
        b"Length" => 1 << 8,
        b"Width" => 1 << 9,
        _ => 0,
    }
}

/// Writes out abbreviated inline image color space names (ISO 32000-2, table 92).
fn full_color_space(value: Object) -> Object {
    match value {
        Object::Name(name) => {
            let full = match name.as_bytes() {
                b"G" => "DeviceGray",
                b"RGB" => "DeviceRGB",
                b"CMYK" => "DeviceCMYK",
                b"I" => "Indexed",
                _ => return Object::Name(name),
            };
            Object::name(full)
        }
        Object::Array(items) => {
            let items: Vec<Object> = items.iter().cloned().map(full_color_space).collect();
            items.into()
        }
        other => other,
    }
}

/// Writes out abbreviated inline image filter names (ISO 32000-2, table 92).
fn full_filter_value(value: Object) -> Object {
    match value {
        Object::Name(name) => match full_filter_name(name.as_bytes()) {
            Some(full) => Object::name(full),
            None => Object::Name(name),
        },
        Object::Array(items) => {
            let items: Vec<Object> = items.iter().cloned().map(full_filter_value).collect();
            items.into()
        }
        other => other,
    }
}

/// Returns the full name of an abbreviated filter.
pub(crate) fn full_filter_name(short: &[u8]) -> Option<&'static str> {
    Some(match short {
        b"AHx" => "ASCIIHexDecode",
        b"A85" => "ASCII85Decode",
        b"LZW" => "LZWDecode",
        b"Fl" => "FlateDecode",
        b"RL" => "RunLengthDecode",
        b"CCF" => "CCITTFaxDecode",
        b"DCT" => "DCTDecode",
        b"Br" => "BrotliDecode",
        _ => return None,
    })
}

/// Works out how long the data must be, from `/Length`, the filter, or the image size.
fn known_length(dict: &Dict, data: &[u8]) -> Option<usize> {
    let number = |key| usize::try_from(dict.get(key)?.as_int()?).ok();
    if let Some(length) = number("Length")
        && length <= data.len()
        && ei_at(data, skip_space(data, length))
    {
        return Some(length);
    }
    let filter = match dict.get("Filter") {
        Some(Object::Array(filters)) => filters.first(),
        other => other,
    };
    if let Some(filter) = filter.and_then(Object::as_name) {
        return filter_end(filter.as_bytes(), data);
    }
    let mask = dict.get("ImageMask").and_then(Object::as_bool) == Some(true);
    let (components, bits) = if mask {
        (1, 1)
    } else {
        let components = match dict.get("ColorSpace")? {
            Object::Name(name) if *name == "DeviceGray" => 1,
            Object::Name(name) if *name == "DeviceRGB" => 3,
            Object::Name(name) if *name == "DeviceCMYK" => 4,
            Object::Array(items) if items.first() == Some(&Object::name("Indexed")) => 1,
            _ => return None,
        };
        (components, number("BitsPerComponent")?)
    };
    let row = number("Width")?
        .checked_mul(components)?
        .checked_mul(bits)?;
    row.div_ceil(8)
        .checked_mul(number("Height")?)
        .filter(|length| *length <= data.len())
}

/// Finds the `EI` that ends inline image data.
///
/// Returns the length of the data and the offset just past `EI`.
fn find_ei(data: &[u8], known: Option<usize>) -> (usize, usize) {
    if let Some(length) = known {
        let at = skip_space(data, length);
        if ei_at(data, at) {
            return (length, at + 2);
        }
    }
    let mut doubtful = None;
    let mut at = known.unwrap_or(0).min(data.len());
    while at < data.len() {
        if doubtful.is_some_and(|first| at > first + EI_REACH) {
            break;
        }
        let spaced = at == 0 || is_whitespace(data[at - 1]);
        if spaced && ei_at(data, at) {
            // Compressed data can contain these bytes too. What follows a real one is text.
            let following = &data[at + 2..data.len().min(at + 18)];
            let is_text = following
                .iter()
                .all(|byte| is_whitespace(*byte) && *byte != 0 || (b' '..=b'~').contains(byte));
            if is_text {
                return (at.saturating_sub(1), at + 2);
            }
            doubtful = doubtful.or(Some(at));
        }
        at += 1;
    }
    match doubtful {
        Some(at) => (at.saturating_sub(1), at + 2),
        None => (data.len(), data.len()),
    }
}

fn skip_space(data: &[u8], from: usize) -> usize {
    let rest = data.get(from..).unwrap_or_default();
    from + rest.iter().take_while(|byte| is_whitespace(**byte)).count()
}

fn ei_at(data: &[u8], at: usize) -> bool {
    let rest = data.get(at..).unwrap_or_default();
    rest.starts_with(b"EI")
        && rest
            .get(2)
            .is_none_or(|byte| is_whitespace(*byte) || is_delimiter(*byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(data: &[u8]) -> Vec<ContentItem<'_>> {
        ContentParser::new(data, 256).collect()
    }

    #[test]
    fn operators_take_the_operands_before_them() {
        let found = items(b"q 1 0 0 1 5 6 cm[(a)-20(b)]TJ\nT* Q");
        assert_eq!(found.len(), 5);
        let ContentItem::Operation { operands, operator } = &found[1] else {
            panic!("an operation");
        };
        assert_eq!((operands.len(), *operator), (6, &b"cm"[..]));
        // `0 1 R` style references do not exist here.
        let found = items(b"1 0 R");
        assert!(
            matches!(&found[..], [ContentItem::Operation { operands, .. }] if operands.len() == 2)
        );
    }

    #[test]
    fn inline_image_by_size_even_with_ei_inside() {
        let found = items(b"BI /W 2 /H 2 /BPC 8 /CS /G ID \nEI  EI Q");
        let ContentItem::InlineImage { dict, data } = &found[0] else {
            panic!("an image");
        };
        assert_eq!(*data, b"\nEI ");
        assert_eq!(dict.get("ColorSpace"), Some(&Object::name("DeviceGray")));
        assert_eq!(dict.get("Width"), Some(&Object::Int(2)));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn inline_image_abbreviated_keys_take_precedence_over_full_keys() {
        // When both abbreviated (table 91) and full keys appear, abbreviated keys must win
        // regardless of key order.
        let both = items(
            b"BI /W 20 /Width 10 /Height 40 /H 10 /BPC 8 /BitsPerComponent 4 \
              /CS /RGB /ColorSpace /CustomCS /F [/AHx /Fl] /Filter [/A85] \
              /D [0 1 0 1 0 1] /Decode [1 0 1 0 1 0] /I false /Interpolate true \
              /DP [null <</Predictor 15>>] /DecodeParms [null null] \
              /L 4 /Length 999 ID abcd\nEI",
        );
        let ContentItem::InlineImage { dict, data } = &both[0] else {
            panic!("an inline image");
        };
        assert_eq!(*data, b"abcd");
        assert_eq!(dict.get("Width"), Some(&Object::Int(20)));
        assert_eq!(dict.get("Height"), Some(&Object::Int(10)));
        assert_eq!(dict.get("BitsPerComponent"), Some(&Object::Int(8)));
        assert_eq!(dict.get("ColorSpace"), Some(&Object::name("DeviceRGB")));
        assert_eq!(
            dict.get("Filter"),
            Some(&Object::from(vec![
                Object::name("ASCIIHexDecode"),
                Object::name("FlateDecode"),
            ]))
        );
        assert_eq!(
            dict.get("Decode"),
            Some(&Object::from(vec![
                Object::Int(0),
                Object::Int(1),
                Object::Int(0),
                Object::Int(1),
                Object::Int(0),
                Object::Int(1),
            ]))
        );
        assert_eq!(dict.get("Interpolate"), Some(&Object::Bool(false)));
        assert_eq!(dict.get("Length"), Some(&Object::Int(4)));
        let dp = dict
            .get("DecodeParms")
            .and_then(Object::as_array)
            .expect("decode parms array");
        assert_eq!(
            dp.get(1)
                .and_then(Object::as_dict)
                .and_then(|d| d.get("Predictor")),
            Some(&Object::Int(15))
        );

        // Full keys alone still work, and custom color space names matching filter abbreviations
        // are not rewritten as filter names.
        let full_only =
            items(b"BI /Width 2 /Height 1 /BitsPerComponent 8 /ColorSpace /Fl ID ab\nEI");
        let ContentItem::InlineImage { dict, .. } = &full_only[0] else {
            panic!("an inline image");
        };
        assert_eq!(dict.get("Width"), Some(&Object::Int(2)));
        assert_eq!(dict.get("ColorSpace"), Some(&Object::name("Fl")));
    }

    #[test]
    fn inline_image_of_unknown_size_skips_binary_ei() {
        let found = items(b"BI /W 9 /H 9 /F /LZW ID \x80 EI \x01\x02 zz\nEI\nQ");
        let ContentItem::InlineImage { data, .. } = &found[0] else {
            panic!("an image");
        };
        assert_eq!(*data, b"\x80 EI \x01\x02 zz");
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn unfinished_inline_images_end_quietly() {
        assert_eq!(items(b"BI /W 9").len(), 1);
        assert_eq!(items(b"BI /W 9 ID abc").len(), 1);
        assert_eq!(items(b"BI BI EI").len(), 2);
    }

    #[test]
    fn endless_operands_are_bounded() {
        let data = b"1 ".repeat(10_000);
        let mut data = data;
        data.extend_from_slice(b"m");
        let found = items(&data);
        assert!(
            matches!(&found[..], [ContentItem::Operation { operands, .. }] if operands.len() <= MAX_OPERANDS)
        );
    }
}
