//! Reading, modifying, and writing XMP metadata packets (ISO 16684-1, ISO 19005, ISO 14289).

use std::collections::{BTreeMap, HashMap};

use rupdf_core::xml::{Document as XmlDocument, Node, escape_attribute, escape_text};

use super::error::WritePdfError;
use super::options::{Conformance, DocumentMetadata, PdfALevel, PdfUaLevel, Trapped};
use crate::syntax::{Dict, Edit, File, Object, PdfDate, PdfVersion, Stream};

const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";
const NS_XMP: &str = "http://ns.adobe.com/xap/1.0/";
const NS_XMP_MM: &str = "http://ns.adobe.com/xap/1.0/mm/";
const NS_PDF: &str = "http://ns.adobe.com/pdf/1.3/";
const NS_PDFA_ID: &str = "http://www.aiim.org/pdfa/ns/id/";
const NS_PDFUA_ID: &str = "http://www.aiim.org/pdfua/ns/id/";
const NS_PDFA_EXTENSION: &str = "http://www.aiim.org/pdfa/ns/extension/";
const NS_PDFA_SCHEMA: &str = "http://www.aiim.org/pdfa/ns/schema#";
const NS_PDFA_PROPERTY: &str = "http://www.aiim.org/pdfa/ns/property#";
const NS_PDFA_TYPE: &str = "http://www.aiim.org/pdfa/ns/type#";
const NS_PDFA_FIELD: &str = "http://www.aiim.org/pdfa/ns/field#";
const NS_XMP_RIGHTS: &str = "http://ns.adobe.com/xap/1.0/rights/";
const NS_XMP_BJ: &str = "http://ns.adobe.com/xap/1.0/bj/";
const NS_XMP_TPG: &str = "http://ns.adobe.com/xap/1.0/t/pg/";
const NS_XMP_DM: &str = "http://ns.adobe.com/xmp/1.0/DynamicMedia/";
const NS_PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const NS_TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const NS_EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const NS_EXIF_AUX: &str = "http://ns.adobe.com/exif/1.0/aux/";
const NS_CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const NS_XMP_IDQ: &str = "http://ns.adobe.com/xmp/Identifier/qual/1.0/";
const NS_ST_EVT: &str = "http://ns.adobe.com/xap/1.0/sType/ResourceEvent#";
const NS_ST_REF: &str = "http://ns.adobe.com/xap/1.0/sType/ResourceRef#";
const NS_ST_DIM: &str = "http://ns.adobe.com/xap/1.0/sType/Dimensions#";
const NS_ST_FNT: &str = "http://ns.adobe.com/xap/1.0/sType/Font#";
const NS_XMP_G: &str = "http://ns.adobe.com/xap/1.0/g/";
const NS_XMP_GIMG: &str = "http://ns.adobe.com/xap/1.0/g/img/";
const NS_ST_JOB: &str = "http://ns.adobe.com/xap/1.0/sType/Job#";
const NS_ST_VER: &str = "http://ns.adobe.com/xap/1.0/sType/Version#";
const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";

/// A parsed or constructed XMP metadata packet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct XmpPacket {
    /// Document title (`dc:title`).
    pub title: Option<String>,
    /// Authors in order (`dc:creator`).
    pub creators: Vec<String>,
    /// Description or subject (`dc:description`).
    pub description: Option<String>,
    /// Subject tags (`dc:subject`).
    pub subjects: Vec<String>,
    /// BCP 47 language tags (`dc:language`).
    pub languages: Vec<String>,
    /// MIME media type (`dc:format`), normally `"application/pdf"`.
    pub format: Option<String>,
    /// Creator tool (`xmp:CreatorTool`).
    pub creator_tool: Option<String>,
    /// Creation date in XMP / ISO 8601 form (`xmp:CreateDate`).
    pub create_date: Option<String>,
    /// Modification date in XMP / ISO 8601 form (`xmp:ModifyDate`).
    pub modify_date: Option<String>,
    /// Metadata modification date (`xmp:MetadataDate`).
    pub metadata_date: Option<String>,
    /// PDF producer (`pdf:Producer`).
    pub producer: Option<String>,
    /// PDF keywords (`pdf:Keywords`).
    pub keywords: Option<String>,
    /// PDF version string (`pdf:PDFVersion`).
    pub pdf_version: Option<String>,
    /// Trapped status (`pdf:Trapped`).
    pub trapped: Option<Trapped>,
    /// Document UUID (`xmpMM:DocumentID`).
    pub document_id: Option<String>,
    /// Instance UUID (`xmpMM:InstanceID`).
    pub instance_id: Option<String>,
    /// PDF/A part (`pdfaid:part`), e.g. `1`, `2`, `3`, `4`.
    pub pdfa_part: Option<u8>,
    /// PDF/A conformance level (`pdfaid:conformance`), e.g. `"B"`, `"U"`, `"A"`.
    pub pdfa_conformance: Option<String>,
    /// PDF/A revision (`pdfaid:rev`), e.g. `"2020"` for PDF/A-4.
    pub pdfa_rev: Option<String>,
    /// PDF/UA part (`pdfuaid:part`), e.g. `1` or `2`.
    pub pdfua_part: Option<u8>,
    /// PDF/UA revision (`pdfuaid:rev`), e.g. `"2024"` for PDF/UA-2.
    pub pdfua_rev: Option<String>,
    /// Additional scalar XMP properties keyed by `(namespace_uri, prefix, local_name)`.
    pub custom: BTreeMap<(String, String, String), String>,
}

impl XmpPacket {
    /// Creates an empty packet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses an XMP packet from raw XML bytes (with or without `<?xpacket ...?>` wrappers).
    ///
    /// # Errors
    ///
    /// Returns [`WritePdfError::InvalidInput`] if no valid RDF/XMP XML root can be read.
    pub fn parse(bytes: &[u8]) -> Result<Self, WritePdfError> {
        let decoded = decode_xmp_bytes(bytes)
            .map_err(|_| WritePdfError::InvalidInput("invalid XMP encoding"))?;
        let stripped = strip_xpacket_wrapper(decoded.as_bytes());
        let xml = XmlDocument::parse(stripped)
            .map_err(|_| WritePdfError::InvalidInput("malformed XMP XML"))?;
        let root = xml
            .root()
            .ok_or(WritePdfError::InvalidInput("empty XMP packet"))?;
        let mut packet = Self::new();
        for desc in root
            .descendants()
            .filter(|node| node.is_element() && node.local_name() == "Description")
        {
            read_description(&mut packet, desc);
        }
        Ok(packet)
    }

    /// Reads the catalog `/Metadata` XMP packet from `file`, if present and parseable.
    #[must_use]
    pub fn from_file(file: &File) -> Option<Self> {
        let Object::Stream(stream) = file.get(&file.root(), "Metadata") else {
            return None;
        };
        let bytes = file.stream_bytes(&stream).data;
        Self::parse(&bytes).ok()
    }

    /// Builds an XMP packet from [`DocumentMetadata`], PDF version, optional conformance claim,
    /// and a 32-byte deterministic seed used for `xmpMM:DocumentID` / `xmpMM:InstanceID`.
    #[must_use]
    pub fn from_metadata(
        meta: &DocumentMetadata,
        version: PdfVersion,
        conformance: Option<Conformance>,
        id_seed: &[u8; 32],
    ) -> Self {
        let mut packet = Self::new();
        packet.title.clone_from(&meta.title);
        if let Some(author) = &meta.author {
            let parts: Vec<String> = author
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if parts.is_empty() && !author.trim().is_empty() {
                packet.creators.push(author.trim().to_owned());
            } else {
                packet.creators = parts;
            }
        }
        packet.description.clone_from(&meta.subject);
        if let Some(keywords) = &meta.keywords {
            packet.keywords = Some(keywords.clone());
            for item in keywords.split([',', ';']).map(str::trim) {
                if !item.is_empty() {
                    packet.subjects.push(item.to_owned());
                }
            }
        }
        if let Some(lang) = &meta.language
            && !lang.trim().is_empty()
        {
            packet.languages.push(lang.trim().to_owned());
        }
        packet.format = Some("application/pdf".to_owned());
        packet.creator_tool.clone_from(&meta.creator);
        packet.producer = Some(meta.producer.clone().unwrap_or_else(|| "RuPDF".to_owned()));
        packet.create_date = meta.created.map(format_xmp_date);
        packet.modify_date = meta.modified.map(format_xmp_date);
        packet.metadata_date = meta.modified.or(meta.created).map(format_xmp_date);
        packet.pdf_version = Some(version.to_string());
        packet.trapped = meta.trapped;
        packet.document_id = Some(uuid_urn(&id_seed[..16]));
        packet.instance_id = Some(uuid_urn(&id_seed[16..32]));
        packet.custom.clone_from(&meta.custom_xmp);

        if let Some(conf) = conformance {
            packet.set_conformance(conf);
        }
        packet
    }

    /// Sets PDF/A and/or PDF/UA identification properties on this packet.
    pub fn set_conformance(&mut self, conformance: Conformance) {
        if let Some(a) = conformance.pdf_a {
            self.pdfa_part = Some(a.part());
            self.pdfa_conformance = a.conformance_letter().map(str::to_owned);
            self.pdfa_rev = a.revision().map(str::to_owned);
        } else {
            self.pdfa_part = None;
            self.pdfa_conformance = None;
            self.pdfa_rev = None;
        }
        if let Some(ua) = conformance.pdf_ua {
            self.pdfua_part = Some(ua.part());
            self.pdfua_rev = ua.revision().map(str::to_owned);
        } else {
            self.pdfua_part = None;
            self.pdfua_rev = None;
        }
    }

    /// Removes any PDF/A and PDF/UA conformance identification claims from this packet.
    pub fn clear_conformance(&mut self) {
        self.pdfa_part = None;
        self.pdfa_conformance = None;
        self.pdfa_rev = None;
        self.pdfua_part = None;
        self.pdfua_rev = None;
    }

    /// Returns the claimed PDF/A level, if any recognized `pdfaid:part` / `conformance` is set.
    #[must_use]
    pub fn claimed_pdf_a(&self) -> Option<PdfALevel> {
        let conf = self
            .pdfa_conformance
            .as_deref()
            .map(str::to_ascii_uppercase);
        match (self.pdfa_part, conf.as_deref()) {
            (Some(1), Some("A")) => Some(PdfALevel::A1a),
            (Some(1), Some("B")) => Some(PdfALevel::A1b),
            (Some(2), Some("A")) => Some(PdfALevel::A2a),
            (Some(2), Some("B")) => Some(PdfALevel::A2b),
            (Some(2), Some("U")) => Some(PdfALevel::A2u),
            (Some(3), Some("B" | "U" | "A")) => Some(PdfALevel::A3b),
            (Some(4), Some("E")) => Some(PdfALevel::A4e),
            (Some(4), Some("F")) => Some(PdfALevel::A4f),
            (Some(4), _) => Some(PdfALevel::A4),
            _ => None,
        }
    }

    /// Returns the claimed PDF/UA level, if `pdfuaid:part` is `1` or `2`.
    #[must_use]
    pub fn claimed_pdf_ua(&self) -> Option<PdfUaLevel> {
        match self.pdfua_part {
            Some(1) => Some(PdfUaLevel::Ua1),
            Some(2) => Some(PdfUaLevel::Ua2),
            _ => None,
        }
    }

    /// Serializes this packet as a UTF-8 XMP packet wrapped in `<?xpacket ...?>` instructions.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = String::with_capacity(2048);
        out.push_str("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
        out.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n");
        out.push_str(&format!(" <rdf:RDF xmlns:rdf=\"{NS_RDF}\">\n"));

        // Dublin Core, XMP Basic, PDF, and XMP Media Management description.
        out.push_str(&format!(
            "  <rdf:Description rdf:about=\"\"\n\
             \x20   xmlns:dc=\"{NS_DC}\"\n\
             \x20   xmlns:xmp=\"{NS_XMP}\"\n\
             \x20   xmlns:xmpMM=\"{NS_XMP_MM}\"\n\
             \x20   xmlns:pdf=\"{NS_PDF}\""
        ));
        if self.pdfa_part.is_some() {
            out.push_str(&format!("\n    xmlns:pdfaid=\"{NS_PDFA_ID}\""));
        }
        if self.pdfua_part.is_some() {
            out.push_str(&format!("\n    xmlns:pdfuaid=\"{NS_PDFUA_ID}\""));
        }
        // Declare any extra custom namespaces cleanly (deduplicated by prefix).
        let mut declared_ns: BTreeMap<&str, &str> = BTreeMap::new();
        for (ns, prefix, _) in self.custom.keys() {
            if !is_builtin_prefix(prefix) && is_valid_xml_name(prefix) {
                declared_ns.entry(prefix.as_str()).or_insert(ns.as_str());
            }
        }
        for (prefix, ns) in &declared_ns {
            out.push_str(&format!(
                "\n    xmlns:{prefix}=\"{}\"",
                escape_attribute(ns)
            ));
        }
        out.push_str(">\n");

        if let Some(title) = &self.title {
            write_alt_text(&mut out, "dc:title", title);
        }
        if !self.creators.is_empty() {
            out.push_str("   <dc:creator>\n    <rdf:Seq>\n");
            for creator in &self.creators {
                out.push_str(&format!("     <rdf:li>{}</rdf:li>\n", escape_text(creator)));
            }
            out.push_str("    </rdf:Seq>\n   </dc:creator>\n");
        }
        if let Some(desc) = &self.description {
            write_alt_text(&mut out, "dc:description", desc);
        }
        if !self.subjects.is_empty() {
            out.push_str("   <dc:subject>\n    <rdf:Bag>\n");
            for subject in &self.subjects {
                out.push_str(&format!("     <rdf:li>{}</rdf:li>\n", escape_text(subject)));
            }
            out.push_str("    </rdf:Bag>\n   </dc:subject>\n");
        }
        if !self.languages.is_empty() {
            out.push_str("   <dc:language>\n    <rdf:Bag>\n");
            for lang in &self.languages {
                out.push_str(&format!("     <rdf:li>{}</rdf:li>\n", escape_text(lang)));
            }
            out.push_str("    </rdf:Bag>\n   </dc:language>\n");
        }
        if let Some(format) = &self.format {
            write_simple(&mut out, "dc:format", format);
        }
        if let Some(tool) = &self.creator_tool {
            write_simple(&mut out, "xmp:CreatorTool", tool);
        }
        if let Some(date) = &self.create_date {
            write_simple(&mut out, "xmp:CreateDate", date);
        }
        if let Some(date) = &self.modify_date {
            write_simple(&mut out, "xmp:ModifyDate", date);
        }
        if let Some(date) = &self.metadata_date {
            write_simple(&mut out, "xmp:MetadataDate", date);
        }
        if let Some(producer) = &self.producer {
            write_simple(&mut out, "pdf:Producer", producer);
        }
        if let Some(keywords) = &self.keywords {
            write_simple(&mut out, "pdf:Keywords", keywords);
        }
        if let Some(version) = &self.pdf_version {
            // PDF/A-1 forbids pdf:PDFVersion outside declared extensions unless standard;
            // PDF 1.3 schema defines pdf:PDFVersion, pdf:Producer, pdf:Keywords.
            write_simple(&mut out, "pdf:PDFVersion", version);
        }
        if let Some(trapped) = self.trapped.and_then(Trapped::xmp_value)
            && self.pdfa_part != Some(1)
        {
            write_simple(&mut out, "pdf:Trapped", trapped);
        }
        if let Some(doc_id) = &self.document_id {
            write_simple(&mut out, "xmpMM:DocumentID", doc_id);
        }
        if let Some(inst_id) = &self.instance_id
            && self.pdfa_part != Some(1)
        {
            write_simple(&mut out, "xmpMM:InstanceID", inst_id);
        }
        if let Some(part) = self.pdfa_part {
            write_simple(&mut out, "pdfaid:part", &part.to_string());
            if let Some(conf) = &self.pdfa_conformance {
                write_simple(&mut out, "pdfaid:conformance", conf);
            }
            if let Some(rev) = &self.pdfa_rev {
                write_simple(&mut out, "pdfaid:rev", rev);
            }
        }
        if let Some(part) = self.pdfua_part {
            write_simple(&mut out, "pdfuaid:part", &part.to_string());
            if let Some(rev) = &self.pdfua_rev {
                write_simple(&mut out, "pdfuaid:rev", rev);
            }
        }
        for ((_, prefix, local), value) in &self.custom {
            if is_valid_xml_name(prefix) && is_valid_xml_name(local) {
                let tag = format!("{prefix}:{local}");
                write_simple(&mut out, &tag, value);
            }
        }
        out.push_str("  </rdf:Description>\n");

        // PDF/A-1/2/3/4 require an explicit PDF/A Extension Schema declaration for pdfuaid
        // whenever PDF/A and PDF/UA are combined in one document.
        if matches!(self.pdfa_part, Some(1..=4)) && self.pdfua_part.is_some() {
            write_pdfua_extension_schema(&mut out, self.pdfua_rev.as_deref());
        }

        out.push_str(" </rdf:RDF>\n");
        out.push_str("</x:xmpmeta>\n");
        out.push_str("<?xpacket end=\"w\"?>\n");
        out.into_bytes()
    }

    /// Builds an uncompressed PDF `/Metadata` stream holding this XMP packet.
    ///
    /// Metadata streams stay uncompressed so external tools can scan for `<?xpacket` directly
    /// (ISO 32000-2, 14.3.2; ISO 19005-1, 6.7.2).
    #[must_use]
    pub fn to_stream(&self) -> Stream {
        let mut dict = Dict::new();
        dict.set("Type", Object::name("Metadata"));
        dict.set("Subtype", Object::name("XML"));
        Stream::new(dict, self.to_bytes())
    }

    /// Stores this XMP packet as the catalog `/Metadata` stream of `edit`.
    pub fn write_to_edit(&self, edit: &mut Edit) {
        let stream_ref = edit.add(self.to_stream());
        edit.update_root(|root| root.set("Metadata", stream_ref));
    }
}

/// Converts a [`PdfDate`] into an XMP / ISO 8601 date string.
#[must_use]
pub(super) fn format_xmp_date(date: PdfDate) -> String {
    let zone = match date.utc_offset {
        None | Some(0) => "Z".to_owned(),
        Some(minutes) => {
            let sign = if minutes < 0 { '-' } else { '+' };
            let abs = minutes.unsigned_abs();
            format!("{sign}{:02}:{:02}", abs / 60, abs % 60)
        }
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
        date.year, date.month, date.day, date.hour, date.minute, date.second
    )
}

/// Parses an ISO 8601 / XMP date string into a [`PdfDate`].
#[must_use]
pub(super) fn parse_xmp_date(text: &str) -> Option<PdfDate> {
    let text = text.trim();
    let (date, time) = text.split_once('T').unwrap_or((text, ""));
    let zone_pos = time.find(['Z', 'z', '+', '-']).unwrap_or(time.len());
    let (time, zone) = time.split_at(zone_pos);
    let time = time.split('.').next().unwrap_or("");
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
    let zone = zone.replace(':', "'");
    PdfDate::parse(&format!("D:{}{}{zone}", digits(date), digits(time)))
}

/// Returns whether `text` is a syntactically valid XMP ISO 8601 date string
/// (`YYYY`, `YYYY-MM`, `YYYY-MM-DD`, or `YYYY-MM-DDThh:mm[:ss[.fff]](Z|+hh:mm|-hh:mm)`).
#[must_use]
fn is_valid_iso8601_xmp_date(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let (date_part, time_part) = match text.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (text, None),
    };
    let date_segments: Vec<&str> = date_part.split('-').collect();
    if !(1..=3).contains(&date_segments.len()) {
        return false;
    }
    if date_segments[0].len() != 4 || !date_segments[0].bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(year) = date_segments[0].parse::<u16>() else {
        return false;
    };
    let mut parsed_month = 1_u8;
    if let Some(month_str) = date_segments.get(1) {
        if month_str.len() != 2 || !month_str.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let Ok(month) = month_str.parse::<u8>() else {
            return false;
        };
        if !(1..=12).contains(&month) {
            return false;
        }
        parsed_month = month;
    }
    if let Some(day_str) = date_segments.get(2) {
        if day_str.len() != 2 || !day_str.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let Ok(day) = day_str.parse::<u8>() else {
            return false;
        };
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let max_day = match parsed_month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if !(1..=max_day).contains(&day) {
            return false;
        }
    }
    if let Some(time_and_zone) = time_part {
        if date_segments.len() != 3 || time_and_zone.is_empty() {
            return false;
        }
        let zone_pos = time_and_zone
            .find(['Z', '+', '-'])
            .unwrap_or(time_and_zone.len());
        let (time_str, zone_str) = time_and_zone.split_at(zone_pos);
        let (hms, frac) = match time_str.split_once('.') {
            Some((h, f)) => (h, Some(f)),
            None => (time_str, None),
        };
        if let Some(f) = frac
            && (f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
        {
            return false;
        }
        let hms_parts: Vec<&str> = hms.split(':').collect();
        if !(2..=3).contains(&hms_parts.len()) {
            return false;
        }
        for (idx, part) in hms_parts.iter().enumerate() {
            if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            let Ok(v) = part.parse::<u8>() else {
                return false;
            };
            let max = if idx == 0 {
                23
            } else if idx == 1 {
                59
            } else {
                60
            };
            if v > max {
                return false;
            }
        }
        if zone_str.is_empty() {
            return false;
        }
        if zone_str != "Z" {
            let Some(rest) = zone_str
                .strip_prefix('+')
                .or_else(|| zone_str.strip_prefix('-'))
            else {
                return false;
            };
            let Some((zh, zm)) = rest.split_once(':') else {
                return false;
            };
            if zh.len() != 2
                || zm.len() != 2
                || !zh.bytes().all(|b| b.is_ascii_digit())
                || !zm.bytes().all(|b| b.is_ascii_digit())
            {
                return false;
            }
            let (Ok(h), Ok(m)) = (zh.parse::<u8>(), zm.parse::<u8>()) else {
                return false;
            };
            if h > 23 || m > 59 {
                return false;
            }
        }
    }
    true
}

/// One XMP metadata conformance finding produced by [`validate_xmp_for_pdfa`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmpValidationIssue {
    pub(crate) clause: &'static str,
    pub(crate) message: String,
}

/// Decodes raw XMP stream bytes encoded as UTF-8, UTF-16BE/LE (with or without BOM), or
/// UTF-32BE/LE (with or without BOM) into UTF-8 text.
fn decode_xmp_bytes(raw_bytes: &[u8]) -> Result<String, &'static str> {
    if let Some(rest) = raw_bytes.strip_prefix(&[0x00, 0x00, 0xFE, 0xFF]) {
        return decode_utf32(rest, true);
    }
    if let Some(rest) = raw_bytes.strip_prefix(&[0xFF, 0xFE, 0x00, 0x00]) {
        return decode_utf32(rest, false);
    }
    if raw_bytes.len() >= 4
        && raw_bytes[0] == 0x00
        && raw_bytes[1] == 0x00
        && raw_bytes[2] == 0x00
        && matches!(raw_bytes[3], b'<' | b' ' | b'\t' | b'\n' | b'\r')
    {
        return decode_utf32(raw_bytes, true);
    }
    if raw_bytes.len() >= 4
        && matches!(raw_bytes[0], b'<' | b' ' | b'\t' | b'\n' | b'\r')
        && raw_bytes[1] == 0x00
        && raw_bytes[2] == 0x00
        && raw_bytes[3] == 0x00
    {
        return decode_utf32(raw_bytes, false);
    }
    if let Some(rest) = raw_bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, true);
    }
    if let Some(rest) = raw_bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, false);
    }
    if raw_bytes.len() >= 4
        && raw_bytes[0] == 0x00
        && matches!(raw_bytes[1], b'<' | b' ' | b'\t' | b'\n' | b'\r')
        && raw_bytes[2] == 0x00
        && raw_bytes[3].is_ascii()
    {
        return decode_utf16(raw_bytes, true);
    }
    if raw_bytes.len() >= 4
        && matches!(raw_bytes[0], b'<' | b' ' | b'\t' | b'\n' | b'\r')
        && raw_bytes[1] == 0x00
        && raw_bytes[2].is_ascii()
        && raw_bytes[3] == 0x00
    {
        return decode_utf16(raw_bytes, false);
    }
    let slice = raw_bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(raw_bytes);
    std::str::from_utf8(slice)
        .map(str::to_owned)
        .map_err(|_| "XMP packet is not valid UTF-8, UTF-16, or UTF-32")
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Result<String, &'static str> {
    if !bytes.len().is_multiple_of(2) {
        return Err(if big_endian {
            "XMP packet has truncated UTF-16BE encoding"
        } else {
            "XMP packet has truncated UTF-16LE encoding"
        });
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(if big_endian {
            u16::from_be_bytes
        } else {
            u16::from_le_bytes
        })
        .collect();
    String::from_utf16(&units).map_err(|_| {
        if big_endian {
            "XMP packet contains invalid UTF-16BE code units"
        } else {
            "XMP packet contains invalid UTF-16LE code units"
        }
    })
}

fn decode_utf32(bytes: &[u8], big_endian: bool) -> Result<String, &'static str> {
    if !bytes.len().is_multiple_of(4) {
        return Err("XMP packet has truncated UTF-32 encoding");
    }
    let mut out = String::with_capacity(bytes.len() / 4);
    for &chunk in bytes.as_chunks::<4>().0 {
        let code = if big_endian {
            u32::from_be_bytes(chunk)
        } else {
            u32::from_le_bytes(chunk)
        };
        let ch = char::from_u32(code).ok_or("XMP packet contains invalid UTF-32 scalar value")?;
        out.push(ch);
    }
    Ok(out)
}

/// Validates a raw `XMP` packet stream against `PDF/UA` identification schema rules
/// (`ISO 14289-1`, Clause 5; `ISO 14289-2`, Clause 5): canonical `pdfuaid` prefix, valid
/// `pdfuaid:part` (`1` or `2`), valid `pdfuaid:rev` (`2024` for `PDF/UA-2`), and scalar value
/// types.
#[must_use]
pub(super) fn validate_xmp_for_pdfua(
    raw_bytes: &[u8],
    pdf_ua: PdfUaLevel,
) -> Vec<XmpValidationIssue> {
    let mut issues = Vec::new();
    let clause_id = match pdf_ua {
        PdfUaLevel::Ua1 => "ISO 14289-1, 5",
        PdfUaLevel::Ua2 => "ISO 14289-2, 5",
    };
    let expected_part = match pdf_ua {
        PdfUaLevel::Ua1 => "1",
        PdfUaLevel::Ua2 => "2",
    };

    let decoded_utf8 = match decode_xmp_bytes(raw_bytes) {
        Ok(text) => text,
        Err(msg) => {
            issues.push(XmpValidationIssue {
                clause: clause_id,
                message: msg.to_owned(),
            });
            return issues;
        }
    };
    let stripped = strip_xpacket_wrapper(decoded_utf8.as_bytes());
    let Ok(xml) = XmlDocument::parse(stripped) else {
        issues.push(XmpValidationIssue {
            clause: clause_id,
            message: "XMP metadata packet is not well-formed XML".to_owned(),
        });
        return issues;
    };
    let Some(root) = xml.root() else {
        issues.push(XmpValidationIssue {
            clause: clause_id,
            message: "XMP metadata packet has no XML root element".to_owned(),
        });
        return issues;
    };

    let descriptions: Vec<Node<'_>> = root
        .descendants()
        .filter(|n| {
            n.is_element() && n.local_name() == "Description" && n.namespace() == Some(NS_RDF)
        })
        .collect();
    if descriptions.is_empty() {
        issues.push(XmpValidationIssue {
            clause: clause_id,
            message: "XMP packet contains no rdf:Description element with pdfuaid identification"
                .to_owned(),
        });
        return issues;
    }

    let mut found_part: Option<String> = None;
    let mut found_rev: Option<String> = None;
    let mut reported_bad_prefix = false;
    let mut reported_bad_prop = false;
    let mut reported_bad_part = false;
    let mut reported_bad_rev = false;

    let mut check_prop = |prefix: &str, local: &str, val: Option<&str>| {
        if prefix != "pdfuaid" && !reported_bad_prefix {
            issues.push(XmpValidationIssue {
                clause: clause_id,
                message: format!(
                    "PDF/UA identification property '{local}' must use canonical prefix 'pdfuaid', found '{prefix}'"
                ),
            });
            reported_bad_prefix = true;
        }
        let Some(raw_val) = val else {
            if !reported_bad_prop {
                issues.push(XmpValidationIssue {
                    clause: clause_id,
                    message: format!("pdfuaid:{local} must be a simple scalar XMP property"),
                });
                reported_bad_prop = true;
            }
            return;
        };
        let trimmed = raw_val.trim();
        match (pdf_ua, local) {
            (_, "part") => {
                found_part = Some(trimmed.to_owned());
                if trimmed != expected_part && !reported_bad_part {
                    issues.push(XmpValidationIssue {
                        clause: clause_id,
                        message: format!(
                            "XMP pdfuaid:part must be {expected_part} for {}, found '{trimmed}'",
                            pdf_ua.label()
                        ),
                    });
                    reported_bad_part = true;
                }
            }
            (PdfUaLevel::Ua1, "amd" | "corr") => {}
            (PdfUaLevel::Ua2, "rev") => {
                found_rev = Some(trimmed.to_owned());
                if trimmed != "2024" && !reported_bad_rev {
                    issues.push(XmpValidationIssue {
                        clause: clause_id,
                        message: format!(
                            "XMP pdfuaid:rev must be 2024 for PDF/UA-2, found '{trimmed}'"
                        ),
                    });
                    reported_bad_rev = true;
                }
            }
            _ => {
                if !reported_bad_prop {
                    issues.push(XmpValidationIssue {
                        clause: clause_id,
                        message: format!(
                            "unexpected pdfuaid property '{local}' for {}",
                            pdf_ua.label()
                        ),
                    });
                    reported_bad_prop = true;
                }
            }
        }
    };

    for &desc in &descriptions {
        for attr in desc.attributes() {
            let name = attr.name();
            if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
                continue;
            }
            if attr.namespace() != Some(NS_PDFUA_ID) {
                continue;
            }
            let prefix = name.split_once(':').map_or("", |(p, _)| p);
            check_prop(prefix, attr.local_name(), Some(attr.value()));
        }

        for child in desc.elements() {
            if child.namespace() != Some(NS_PDFUA_ID) {
                continue;
            }
            let prefix = child.prefix().unwrap_or("");
            let simple_val = if has_rdf_container_child(child) || is_structured_xmp_node(child) {
                None
            } else {
                extract_simple_element_value(child, false)
            };
            check_prop(prefix, child.local_name(), simple_val.as_deref());
        }
    }

    if found_part.is_none() {
        issues.push(XmpValidationIssue {
            clause: clause_id,
            message: format!(
                "XMP pdfuaid:part must be {expected_part} for {}",
                pdf_ua.label()
            ),
        });
    }
    if pdf_ua == PdfUaLevel::Ua2 && found_rev.is_none() {
        issues.push(XmpValidationIssue {
            clause: clause_id,
            message: "XMP pdfuaid:rev must be 2024 for PDF/UA-2".to_owned(),
        });
    }

    issues
}

/// Validates a raw XMP packet stream against PDF/A schema, extension-declaration, packet-wrapper,
/// and RDF value-type rules (ISO 19005-1 6.7, ISO 19005-2 6.6, ISO 19005-4 6.7).
#[must_use]
pub(crate) fn validate_xmp_for_pdfa(raw_bytes: &[u8], pdf_a: PdfALevel) -> Vec<XmpValidationIssue> {
    validate_xmp_for_pdfa_with_main(raw_bytes, None, pdf_a)
}

/// Validates a raw XMP packet stream against PDF/A rules, optionally inheriting extension schema
/// declarations from the document catalog's main XMP packet (`main_xmp_bytes`) per
/// ISO 19005-2, 6.6.2.3.1.
#[must_use]
pub(super) fn validate_xmp_for_pdfa_with_main(
    raw_bytes: &[u8],
    main_xmp_bytes: Option<&[u8]>,
    pdf_a: PdfALevel,
) -> Vec<XmpValidationIssue> {
    let mut issues = Vec::new();
    let part = pdf_a.part();
    let clause_packet = match part {
        1 => "ISO 19005-1, 6.7.5",
        4 => "ISO 19005-4, 6.7.2",
        _ => "ISO 19005-2, 6.6.2.3",
    };
    let clause_schema = match part {
        1 => "ISO 19005-1, 6.7.8",
        4 => "ISO 19005-4, 6.7.2",
        _ => "ISO 19005-2, 6.6.2.3",
    };

    // Decode UTF-8, UTF-16BE/LE (with or without BOM), or UTF-32BE/LE into UTF-8 text.
    let decoded_utf8 = match decode_xmp_bytes(raw_bytes) {
        Ok(text) => text,
        Err(msg) => {
            issues.push(XmpValidationIssue {
                clause: if part == 1 {
                    "ISO 19005-1, 6.7.9"
                } else {
                    clause_packet
                },
                message: msg.to_owned(),
            });
            return issues;
        }
    };

    // Inspect <?xpacket ...?> and optional <?xml ...?> processing instructions.
    validate_xpacket_instructions(&decoded_utf8, part, clause_packet, &mut issues);

    let stripped = strip_xpacket_wrapper(decoded_utf8.as_bytes());
    let Ok(xml) = XmlDocument::parse(stripped) else {
        issues.push(XmpValidationIssue {
            clause: clause_packet,
            message: "XMP metadata packet is not well-formed XML".to_owned(),
        });
        return issues;
    };
    let Some(root) = xml.root() else {
        issues.push(XmpValidationIssue {
            clause: clause_packet,
            message: "XMP metadata packet has no XML root element".to_owned(),
        });
        return issues;
    };

    let rdf_roots: Vec<Node<'_>> = if root.local_name() == "RDF" && root.namespace() == Some(NS_RDF)
    {
        vec![root]
    } else {
        root.descendants()
            .filter(|n| n.is_element() && n.local_name() == "RDF" && n.namespace() == Some(NS_RDF))
            .collect()
    };
    if rdf_roots.is_empty() {
        issues.push(XmpValidationIssue {
            clause: clause_packet,
            message: "XMP metadata packet contains no rdf:RDF element".to_owned(),
        });
        return issues;
    }

    // Collect top-level rdf:Description elements directly under rdf:RDF, rejecting typed node
    // elements and forbidden RDF/XML attributes anywhere within the rdf:RDF subtree.
    let mut descriptions: Vec<Node<'_>> = Vec::new();
    for rdf in &rdf_roots {
        for child in rdf.elements() {
            if child.local_name() == "Description" && child.namespace() == Some(NS_RDF) {
                descriptions.push(child);
            } else {
                issues.push(XmpValidationIssue {
                    clause: clause_packet,
                    message: format!(
                        "XMP rdf:RDF child element '{}' must be rdf:Description",
                        child.local_name()
                    ),
                });
            }
        }
        for node in rdf.descendants().filter(|n| n.is_element()) {
            for attr in node.attributes() {
                if attr.namespace() != Some(NS_RDF) {
                    continue;
                }
                match attr.local_name() {
                    "aboutEach" | "aboutEachPrefix" | "bagID" | "ID" | "nodeID" => {
                        issues.push(XmpValidationIssue {
                            clause: clause_packet,
                            message: format!(
                                "forbidden RDF attribute 'rdf:{}' in XMP metadata",
                                attr.local_name()
                            ),
                        });
                    }
                    "parseType" if attr.value() != "Resource" => {
                        issues.push(XmpValidationIssue {
                            clause: clause_packet,
                            message: format!(
                                "forbidden rdf:parseType='{}' in XMP metadata (only 'Resource' is allowed)",
                                attr.value()
                            ),
                        });
                    }
                    _ => {}
                }
            }
        }
    }
    if descriptions.is_empty() {
        issues.push(XmpValidationIssue {
            clause: clause_packet,
            message: "XMP rdf:RDF contains no rdf:Description element".to_owned(),
        });
        return issues;
    }

    // Pass 1: seed extension schemas from the catalog's main XMP packet when validating a
    // sub-object XMP stream (ISO 19005-2, 6.6.2.3.1), then parse and validate this packet's own
    // pdfaExtension:schemas declarations and top-level rdf:Description `rdf:about` values.
    let mut declared_extensions: HashMap<String, DeclaredExtensionSchema> = HashMap::new();
    let mut all_custom_types: HashMap<String, DeclaredCustomType> = HashMap::new();
    if part >= 2
        && let Some(main_bytes) = main_xmp_bytes
        && let Ok(main_utf8) = decode_xmp_bytes(main_bytes)
        && let Ok(main_xml) = XmlDocument::parse(strip_xpacket_wrapper(main_utf8.as_bytes()))
        && let Some(main_root) = main_xml.root()
    {
        let main_schema_nodes: Vec<Node<'_>> = main_root
            .descendants()
            .filter(|n| {
                n.is_element()
                    && n.namespace() == Some(NS_PDFA_EXTENSION)
                    && n.local_name() == "schemas"
            })
            .collect();
        if !main_schema_nodes.is_empty() {
            let mut ignored = Vec::new();
            collect_pdfa_extension_schemas(
                &main_schema_nodes,
                part,
                clause_schema,
                &mut declared_extensions,
                &mut all_custom_types,
                &mut ignored,
            );
        }
    }

    let mut schema_nodes: Vec<Node<'_>> = Vec::new();
    let mut first_about: Option<String> = None;
    for &desc in &descriptions {
        let about = desc
            .attr_ns(NS_RDF, "about")
            .or_else(|| desc.attr("rdf:about"));
        match about {
            None => issues.push(XmpValidationIssue {
                clause: clause_packet,
                message:
                    "top-level rdf:Description element is missing required rdf:about attribute"
                        .to_owned(),
            }),
            Some(val) => {
                if let Some(prev) = &first_about {
                    if prev != val {
                        issues.push(XmpValidationIssue {
                            clause: clause_packet,
                            message: format!(
                                "top-level rdf:Description rdf:about values disagree ('{prev}' vs '{val}')"
                            ),
                        });
                    }
                } else {
                    first_about = Some(val.to_owned());
                }
            }
        }
        for child in desc.elements() {
            if child.namespace() == Some(NS_PDFA_EXTENSION) {
                if child.local_name() != "schemas" {
                    issues.push(XmpValidationIssue {
                        clause: clause_schema,
                        message: format!(
                            "unknown pdfaExtension property '{}' (only 'schemas' is allowed)",
                            child.local_name()
                        ),
                    });
                    continue;
                }
                if part <= 3 && child.prefix() != Some("pdfaExtension") {
                    issues.push(XmpValidationIssue {
                        clause: clause_schema,
                        message: format!(
                            "pdfaExtension:schemas must use canonical prefix 'pdfaExtension' in PDF/A-{part}, found '{:?}'",
                            child.prefix()
                        ),
                    });
                }
                schema_nodes.push(child);
            }
        }
    }
    collect_pdfa_extension_schemas(
        &schema_nodes,
        part,
        clause_schema,
        &mut declared_extensions,
        &mut all_custom_types,
        &mut issues,
    );

    // Pass 2: validate every top-level property (attributes and child elements) on each
    // rdf:Description against predefined PDF/A schemas, declared extensions, and value types.
    for &desc in &descriptions {
        for attr in desc.attributes() {
            let name = attr.name();
            if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
                continue;
            }
            let ns = attr.namespace().unwrap_or("");
            let local = attr.local_name();
            if (ns == NS_RDF
                && matches!(
                    local,
                    "about" | "ID" | "nodeID" | "aboutEach" | "aboutEachPrefix" | "bagID"
                ))
                || ns == NS_XML
            {
                continue;
            }
            let prefix = name.split_once(':').map_or("", |(p, _)| p);
            validate_xmp_property(
                ns,
                prefix,
                local,
                Some(attr.value()),
                None,
                part,
                clause_schema,
                &declared_extensions,
                &all_custom_types,
                &mut issues,
            );
        }

        for child in desc.elements() {
            let ns = child.namespace().unwrap_or("");
            let local = child.local_name();
            let prefix = child.prefix().unwrap_or("");
            if ns == NS_PDFA_EXTENSION && local == "schemas" {
                continue;
            }
            validate_xmp_property(
                ns,
                prefix,
                local,
                None,
                Some(child),
                part,
                clause_schema,
                &declared_extensions,
                &all_custom_types,
                &mut issues,
            );
        }
    }

    issues
}

fn validate_xpacket_instructions(
    text: &str,
    part: u8,
    clause: &'static str,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let mut search = text;
    while let Some(pos) = search.find("<?xpacket") {
        let rest = &search[pos + "<?xpacket".len()..];
        let Some(end) = rest.find("?>") else {
            issues.push(XmpValidationIssue {
                clause,
                message: "unterminated <?xpacket processing instruction".to_owned(),
            });
            break;
        };
        let body = &rest[..end];
        if has_pi_attr(body, "bytes") {
            issues.push(XmpValidationIssue {
                clause,
                message:
                    "<?xpacket processing instruction must not contain a 'bytes' attribute in PDF/A"
                        .to_owned(),
            });
        }
        if has_pi_attr(body, "encoding") {
            issues.push(XmpValidationIssue {
                clause,
                message: "<?xpacket processing instruction must not contain an 'encoding' attribute in PDF/A".to_owned(),
            });
        }
        if let Some(id_val) = extract_pi_attr(body, "id")
            && id_val != "W5M0MpCehiHzreSzNTczkc9d"
        {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "<?xpacket id attribute must be 'W5M0MpCehiHzreSzNTczkc9d', found '{id_val}'"
                ),
            });
        }
        if let Some(end_val) = extract_pi_attr(body, "end")
            && end_val != "r"
            && end_val != "w"
        {
            issues.push(XmpValidationIssue {
                clause,
                message: format!("<?xpacket end attribute must be 'r' or 'w', found '{end_val}'"),
            });
        }
        search = &rest[end + 2..];
    }

    // If an XML declaration `<?xml ... encoding="..."?>` is present, verify it names a permitted
    // Unicode encoding (UTF-8, UTF-16, or UTF-32 per XMP 2004 / ISO 19005-1 §6.7.9).
    if let Some(pos) = text.find("<?xml")
        && let Some(end) = text[pos + 5..].find("?>")
    {
        let xml_decl = &text[pos + 5..pos + 5 + end];
        if let Some(enc) = extract_pi_attr(xml_decl, "encoding") {
            let upper = enc.trim().to_ascii_uppercase();
            let allowed = matches!(
                upper.as_str(),
                "UTF-8" | "UTF-16" | "UTF-16BE" | "UTF-16LE" | "UTF-32" | "UTF-32BE" | "UTF-32LE"
            );
            if !allowed {
                issues.push(XmpValidationIssue {
                    clause: if part == 1 {
                        "ISO 19005-1, 6.7.9"
                    } else {
                        clause
                    },
                    message: format!("XMP XML declaration uses forbidden encoding '{enc}'"),
                });
            }
        }
    }
}

fn has_pi_attr(body: &str, attr_name: &str) -> bool {
    extract_pi_attr(body, attr_name).is_some()
}

fn extract_pi_attr<'a>(body: &'a str, attr_name: &str) -> Option<&'a str> {
    let bytes = body.as_bytes();
    let needle = attr_name.as_bytes();
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        let at_word_start = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if at_word_start && &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                    let quote = bytes[j];
                    let start = j + 1;
                    if let Some(rel) = bytes[start..].iter().position(|&b| b == quote) {
                        return Some(&body[start..start + rel]);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[derive(Debug, Default)]
struct DeclaredExtensionSchema {
    properties: HashMap<String, String>,
}

#[derive(Debug, Default)]
struct DeclaredCustomType {
    namespace_uri: String,
    fields: HashMap<String, String>,
}

fn collect_pdfa_extension_schemas(
    schemas_nodes: &[Node<'_>],
    part: u8,
    clause: &'static str,
    declared: &mut HashMap<String, DeclaredExtensionSchema>,
    all_custom_types: &mut HashMap<String, DeclaredCustomType>,
    issues: &mut Vec<XmpValidationIssue>,
) {
    // Collect `(ns_uri, container)` pairs and all custom `pdfaSchema:valueType` declarations
    // across every schema first so properties and fields in one schema may reference value types
    // declared in another schema within the same packet.
    let mut containers: Vec<(String, Node<'_>)> = Vec::new();
    let mut pending_field_types: Vec<(String, String)> = Vec::new();
    for &schemas_node in schemas_nodes {
        let Some(bag) = find_exact_rdf_container(schemas_node, "Bag") else {
            issues.push(XmpValidationIssue {
                clause,
                message: "pdfaExtension:schemas must contain an rdf:Bag".to_owned(),
            });
            continue;
        };

        for li in bag.elements() {
            if li.namespace() != Some(NS_RDF) || li.local_name() != "li" {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "pdfaExtension:schemas rdf:Bag contains unexpected child element '{}'",
                        li.local_name()
                    ),
                });
                continue;
            }
            // Schema fields may sit directly on rdf:li or inside a single child rdf:Description.
            let container = li
                .elements()
                .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
                .unwrap_or(li);

            validate_extension_container_members(
                container,
                NS_PDFA_SCHEMA,
                "pdfaSchema",
                &["schema", "namespaceURI", "prefix", "property", "valueType"],
                &["property", "valueType"],
                part,
                clause,
                issues,
            );

            let ns_uri = xmp_simple_field_text(container, NS_PDFA_SCHEMA, "namespaceURI");
            let prefix = xmp_simple_field_text(container, NS_PDFA_SCHEMA, "prefix");
            let schema_name = xmp_simple_field_text(container, NS_PDFA_SCHEMA, "schema");

            if ns_uri.as_deref().is_none_or(str::is_empty)
                || prefix.as_deref().is_none_or(str::is_empty)
                || schema_name.as_deref().is_none_or(str::is_empty)
            {
                issues.push(XmpValidationIssue {
                    clause,
                    message: "pdfaExtension schema declaration is missing required namespaceURI, prefix, or schema description".to_owned(),
                });
                continue;
            }
            let ns_uri = ns_uri.unwrap_or_default();
            if ns_uri.chars().any(char::is_whitespace) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "pdfaSchema:namespaceURI must be a valid URI without whitespace, found '{ns_uri}'"
                    ),
                });
                continue;
            }
            declared.entry(ns_uri.clone()).or_default();

            if let Some(vt_node) = container
                .elements()
                .find(|n| n.namespace() == Some(NS_PDFA_SCHEMA) && n.local_name() == "valueType")
            {
                let Some(seq) = find_exact_rdf_container(vt_node, "Seq") else {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: "pdfaSchema:valueType must contain an rdf:Seq".to_owned(),
                    });
                    continue;
                };
                for vt_li in seq.elements() {
                    if vt_li.namespace() != Some(NS_RDF) || vt_li.local_name() != "li" {
                        issues.push(XmpValidationIssue {
                            clause,
                            message: format!(
                                "pdfaSchema:valueType rdf:Seq contains unexpected child element '{}'",
                                vt_li.local_name()
                            ),
                        });
                        continue;
                    }
                    let vnode = vt_li
                        .elements()
                        .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
                        .unwrap_or(vt_li);
                    validate_extension_container_members(
                        vnode,
                        NS_PDFA_TYPE,
                        "pdfaType",
                        &["type", "namespaceURI", "prefix", "description", "field"],
                        &["field"],
                        part,
                        clause,
                        issues,
                    );
                    let vt_name = xmp_simple_field_text(vnode, NS_PDFA_TYPE, "type");
                    let vt_ns = xmp_simple_field_text(vnode, NS_PDFA_TYPE, "namespaceURI");
                    let vt_prefix = xmp_simple_field_text(vnode, NS_PDFA_TYPE, "prefix");
                    let vt_desc = xmp_simple_field_text(vnode, NS_PDFA_TYPE, "description");
                    let mut custom_fields: HashMap<String, String> = HashMap::new();
                    if let Some(field_node) = vnode
                        .elements()
                        .find(|n| n.namespace() == Some(NS_PDFA_TYPE) && n.local_name() == "field")
                    {
                        let Some(fseq) = find_exact_rdf_container(field_node, "Seq") else {
                            issues.push(XmpValidationIssue {
                                clause,
                                message: "pdfaType:field must contain an rdf:Seq".to_owned(),
                            });
                            continue;
                        };
                        for fli in fseq.elements() {
                            if fli.namespace() != Some(NS_RDF) || fli.local_name() != "li" {
                                issues.push(XmpValidationIssue {
                                    clause,
                                    message: format!(
                                        "pdfaType:field rdf:Seq contains unexpected child element '{}'",
                                        fli.local_name()
                                    ),
                                });
                                continue;
                            }
                            let fnode = fli
                                .elements()
                                .find(|n| {
                                    n.namespace() == Some(NS_RDF) && n.local_name() == "Description"
                                })
                                .unwrap_or(fli);
                            validate_extension_container_members(
                                fnode,
                                NS_PDFA_FIELD,
                                "pdfaField",
                                &["name", "valueType", "description"],
                                &[],
                                part,
                                clause,
                                issues,
                            );
                            let fname = xmp_simple_field_text(fnode, NS_PDFA_FIELD, "name");
                            let fvt = xmp_simple_field_text(fnode, NS_PDFA_FIELD, "valueType");
                            let fdesc = xmp_simple_field_text(fnode, NS_PDFA_FIELD, "description");
                            if fname.as_deref().is_none_or(str::is_empty)
                                || fvt.as_deref().is_none_or(str::is_empty)
                                || fdesc.as_deref().is_none_or(str::is_empty)
                            {
                                issues.push(XmpValidationIssue {
                                    clause,
                                    message: "pdfaField declaration is missing required name, valueType, or description".to_owned(),
                                });
                            } else if let (Some(fn_name), Some(fn_vt)) = (fname, fvt) {
                                pending_field_types.push((fn_name.clone(), fn_vt.clone()));
                                custom_fields.insert(fn_name, fn_vt);
                            }
                        }
                    }
                    if vt_name.as_deref().is_none_or(str::is_empty)
                        || vt_ns.as_deref().is_none_or(str::is_empty)
                        || vt_prefix.as_deref().is_none_or(str::is_empty)
                        || vt_desc.as_deref().is_none_or(str::is_empty)
                    {
                        issues.push(XmpValidationIssue {
                            clause,
                            message: "pdfaType valueType declaration is missing required type, namespaceURI, prefix, or description".to_owned(),
                        });
                    } else if let (Some(name), Some(type_ns)) = (vt_name, vt_ns) {
                        if type_ns.chars().any(char::is_whitespace) {
                            issues.push(XmpValidationIssue {
                                clause,
                                message: format!(
                                    "pdfaType:namespaceURI must be a valid URI without whitespace, found '{type_ns}'"
                                ),
                            });
                        } else {
                            all_custom_types.insert(
                                name,
                                DeclaredCustomType {
                                    namespace_uri: type_ns,
                                    fields: custom_fields,
                                },
                            );
                        }
                    }
                }
            }

            containers.push((ns_uri, container));
        }
    }

    // Pass 1B: validate `pdfaField:valueType` and `pdfaSchema:property` declarations using the
    // complete set of custom types.
    for (fname, fvt) in pending_field_types {
        if parse_declared_value_type(&fvt, all_custom_types).is_none() {
            issues.push(XmpValidationIssue {
                clause,
                message: format!("pdfaField '{fname}' references unknown valueType '{fvt}'"),
            });
        }
    }

    for (ns_uri, container) in containers {
        let entry = declared.entry(ns_uri).or_default();
        if let Some(prop_node) = container
            .elements()
            .find(|n| n.namespace() == Some(NS_PDFA_SCHEMA) && n.local_name() == "property")
        {
            let Some(seq) = find_exact_rdf_container(prop_node, "Seq") else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: "pdfaSchema:property must contain an rdf:Seq".to_owned(),
                });
                continue;
            };
            for prop_li in seq.elements() {
                if prop_li.namespace() != Some(NS_RDF) || prop_li.local_name() != "li" {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "pdfaSchema:property rdf:Seq contains unexpected child element '{}'",
                            prop_li.local_name()
                        ),
                    });
                    continue;
                }
                let pnode = prop_li
                    .elements()
                    .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
                    .unwrap_or(prop_li);
                validate_extension_container_members(
                    pnode,
                    NS_PDFA_PROPERTY,
                    "pdfaProperty",
                    &["name", "valueType", "category", "description"],
                    &[],
                    part,
                    clause,
                    issues,
                );
                let pname = xmp_simple_field_text(pnode, NS_PDFA_PROPERTY, "name");
                let ptype = xmp_simple_field_text(pnode, NS_PDFA_PROPERTY, "valueType");
                let pcat = xmp_simple_field_text(pnode, NS_PDFA_PROPERTY, "category");
                let pdesc = xmp_simple_field_text(pnode, NS_PDFA_PROPERTY, "description");
                if pname.as_deref().is_none_or(str::is_empty)
                    || ptype.as_deref().is_none_or(str::is_empty)
                    || pdesc.as_deref().is_none_or(str::is_empty)
                {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: "pdfaProperty declaration is missing required name, valueType, or description".to_owned(),
                    });
                }
                if !matches!(pcat.as_deref(), Some("internal" | "external")) {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "pdfaProperty:category must be 'internal' or 'external', found {:?}",
                            pcat
                        ),
                    });
                }
                if let Some(vt) = ptype.as_deref()
                    && !vt.is_empty()
                    && parse_declared_value_type(vt, all_custom_types).is_none()
                {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "pdfaProperty:valueType '{vt}' is neither a standard XMP type nor declared in pdfaSchema:valueType"
                        ),
                    });
                }
                if let (Some(name), Some(vt)) = (pname, ptype)
                    && !name.is_empty()
                {
                    entry.properties.insert(name, vt);
                }
            }
        }
    }
}

/// Validates that every attribute and child element on a `pdfaSchema` / `pdfaProperty` /
/// `pdfaType` / `pdfaField` node belongs to `expected_ns`, uses `canonical_prefix` (for PDF/A-1..3),
/// names a permitted field, and does not encode sequence-valued fields as plain XML attributes.
#[expect(
    clippy::too_many_arguments,
    reason = "extension schema member validator checks namespace, canonical prefix, allowed/seq field sets, PDF/A part, clause, and issues"
)]
fn validate_extension_container_members(
    node: Node<'_>,
    expected_ns: &str,
    canonical_prefix: &str,
    allowed_fields: &[&str],
    seq_only_fields: &[&str],
    part: u8,
    clause: &'static str,
    issues: &mut Vec<XmpValidationIssue>,
) {
    for attr in node.attributes() {
        let name = attr.name();
        if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
            continue;
        }
        let ns = attr.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML || ns.is_empty() {
            continue;
        }
        let local = attr.local_name();
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        if ns != expected_ns || !allowed_fields.contains(&local) {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "unexpected attribute '{name}' inside {canonical_prefix} extension schema declaration"
                ),
            });
            continue;
        }
        if part <= 3 && prefix != canonical_prefix {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "{canonical_prefix}:{local} must use canonical prefix '{canonical_prefix}', found '{prefix}'"
                ),
            });
        }
        if seq_only_fields.contains(&local) {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "{canonical_prefix}:{local} must be an element containing rdf:Seq, not an XML attribute"
                ),
            });
        }
    }
    for child in node.elements() {
        let ns = child.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML {
            continue;
        }
        let local = child.local_name();
        let prefix = child.prefix().unwrap_or("");
        if ns != expected_ns || !allowed_fields.contains(&local) {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "unexpected element '{prefix}:{local}' inside {canonical_prefix} extension schema declaration"
                ),
            });
            continue;
        }
        if part <= 3 && prefix != canonical_prefix {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "{canonical_prefix}:{local} must use canonical prefix '{canonical_prefix}', found '{prefix}'"
                ),
            });
        }
    }
}

/// Reads a simple scalar field value from a PDF/A extension schema node, rejecting structured or
/// RDF array child elements.
fn xmp_simple_field_text(node: Node<'_>, ns: &str, local: &str) -> Option<String> {
    if let Some(attr) = node.attr_ns(ns, local) {
        let trimmed = attr.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let el = node
        .elements()
        .find(|n| n.namespace() == Some(ns) && n.local_name() == local)?;
    if has_rdf_container_child(el) {
        return None;
    }
    extract_simple_element_value(el, local == "namespaceURI")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XmpContainer {
    Simple,
    Bag,
    Seq,
    Alt,
    LangAlt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StructKind {
    Any,
    ResourceEvent,
    ResourceRef,
    Dimensions,
    Font,
    Colorant,
    Thumbnail,
    Job,
    Version,
    Flash,
    OecfSfr,
    CfaPattern,
    DeviceSettings,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XmpType {
    Text,
    Boolean,
    Integer,
    Real,
    Date,
    Rational,
    Uri,
    MimeType,
    Locale,
    GpsCoordinate,
    ClosedChoice(&'static [&'static str]),
    Struct(StructKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct XmpPropSpec {
    container: XmpContainer,
    item_type: XmpType,
}

impl XmpPropSpec {
    const fn simple(item_type: XmpType) -> Self {
        Self {
            container: XmpContainer::Simple,
            item_type,
        }
    }

    const fn bag(item_type: XmpType) -> Self {
        Self {
            container: XmpContainer::Bag,
            item_type,
        }
    }

    const fn seq(item_type: XmpType) -> Self {
        Self {
            container: XmpContainer::Seq,
            item_type,
        }
    }

    const fn alt(item_type: XmpType) -> Self {
        Self {
            container: XmpContainer::Alt,
            item_type,
        }
    }

    const fn lang_alt() -> Self {
        Self {
            container: XmpContainer::LangAlt,
            item_type: XmpType::Text,
        }
    }
}

fn parse_declared_value_type(
    raw: &str,
    custom_types: &HashMap<String, DeclaredCustomType>,
) -> Option<(XmpPropSpec, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("Lang Alt") {
        return Some((XmpPropSpec::lang_alt(), None));
    }
    for (prefix, container) in [
        ("Bag ", XmpContainer::Bag),
        ("Seq ", XmpContainer::Seq),
        ("Alt ", XmpContainer::Alt),
        ("bag ", XmpContainer::Bag),
        ("seq ", XmpContainer::Seq),
        ("alt ", XmpContainer::Alt),
    ] {
        if let Some(inner) = trimmed.strip_prefix(prefix) {
            let (inner_type, custom_name) = parse_declared_scalar_type(inner.trim(), custom_types)?;
            return Some((
                XmpPropSpec {
                    container,
                    item_type: inner_type,
                },
                custom_name,
            ));
        }
    }
    let (scalar, custom_name) = parse_declared_scalar_type(trimmed, custom_types)?;
    Some((XmpPropSpec::simple(scalar), custom_name))
}

fn parse_declared_scalar_type(
    raw: &str,
    custom_types: &HashMap<String, DeclaredCustomType>,
) -> Option<(XmpType, Option<String>)> {
    let lower = raw.to_ascii_lowercase();
    let raw = if lower.starts_with("closed choice of ") {
        &raw["closed choice of ".len()..]
    } else if lower.starts_with("open choice of ") {
        &raw["open choice of ".len()..]
    } else {
        raw
    }
    .trim();
    if custom_types.contains_key(raw) {
        return Some((XmpType::Struct(StructKind::Custom), Some(raw.to_owned())));
    }
    let ty = match raw {
        "Text" | "ProperName" | "AgentName" | "RenditionClass" | "XPath" | "GUID" | "Part"
        | "Choice" | "Open Choice" | "Closed Choice" | "Real/Integer" => Some(XmpType::Text),
        "Boolean" => Some(XmpType::Boolean),
        "Integer" => Some(XmpType::Integer),
        "Real" => Some(XmpType::Real),
        "Date" => Some(XmpType::Date),
        "Rational" => Some(XmpType::Rational),
        "URI" | "URL" => Some(XmpType::Uri),
        "MIMEType" | "MIME type" => Some(XmpType::MimeType),
        "Locale" => Some(XmpType::Locale),
        "GPSCoordinate" => Some(XmpType::GpsCoordinate),
        "ResourceRef" => Some(XmpType::Struct(StructKind::ResourceRef)),
        "ResourceEvent" => Some(XmpType::Struct(StructKind::ResourceEvent)),
        "Dimensions" => Some(XmpType::Struct(StructKind::Dimensions)),
        "Font" => Some(XmpType::Struct(StructKind::Font)),
        "Colorant" => Some(XmpType::Struct(StructKind::Colorant)),
        "Thumbnail" => Some(XmpType::Struct(StructKind::Thumbnail)),
        "Version" => Some(XmpType::Struct(StructKind::Version)),
        "Job" => Some(XmpType::Struct(StructKind::Job)),
        "Flash" => Some(XmpType::Struct(StructKind::Flash)),
        "OECF/SFR" => Some(XmpType::Struct(StructKind::OecfSfr)),
        "CFAPattern" => Some(XmpType::Struct(StructKind::CfaPattern)),
        "DeviceSettings" => Some(XmpType::Struct(StructKind::DeviceSettings)),
        "Time" | "Timecode" | "Marker" | "Media" | "ContactInfo" | "BeatSpliceStretch"
        | "ResampleStretch" | "TimeScaleStretch" | "SwatchGroup" | "Layer" | "Ancestor"
        | "Struct" | "Field" | "Property" | "Schema" | "ValueType" | "Location"
        | "ArtworkOrObject" | "RegistryEntry" => Some(XmpType::Struct(StructKind::Any)),
        _ => None,
    }?;
    Some((ty, None))
}

#[expect(
    clippy::too_many_arguments,
    reason = "XMP property validator threads namespace/name/value/element plus PDF/A part, clause, declared extensions, custom types, and issues"
)]
fn validate_xmp_property(
    ns: &str,
    prefix: &str,
    local: &str,
    attr_value: Option<&str>,
    element: Option<Node<'_>>,
    part: u8,
    clause_schema: &'static str,
    declared: &HashMap<String, DeclaredExtensionSchema>,
    all_custom_types: &HashMap<String, DeclaredCustomType>,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let display = if prefix.is_empty() {
        local.to_owned()
    } else {
        format!("{prefix}:{local}")
    };

    if ns == NS_PDFA_ID && part == 1 && !prefix.is_empty() && prefix != "pdfaid" {
        issues.push(XmpValidationIssue {
            clause: "ISO 19005-1, 6.7.11",
            message: format!(
                "PDF/A identification property '{display}' must use canonical prefix 'pdfaid'"
            ),
        });
    }

    let (spec, custom_type_name) = if let Some(predefined) =
        lookup_predefined_xmp_spec(ns, local, part)
    {
        (predefined, None)
    } else if let Some(schema) = declared.get(ns)
        && let Some(vt) = schema.properties.get(local)
    {
        parse_declared_value_type(vt, all_custom_types)
            .unwrap_or((XmpPropSpec::simple(XmpType::Text), None))
    } else if part == 4 {
        // ISO 19005-4 (PDF/A-4) no longer requires `pdfaExtension:schemas` declarations for
        // custom XMP namespaces (only predefined properties and declared schemas are checked).
        return;
    } else {
        issues.push(XmpValidationIssue {
                clause: clause_schema,
                message: format!(
                    "XMP property '{display}' (namespace '{ns}') is neither predefined for PDF/A-{part} nor declared in pdfaExtension:schemas"
                ),
            });
        return;
    };

    validate_xmp_spec_value(
        &display,
        spec,
        custom_type_name.as_deref(),
        attr_value,
        element,
        part,
        clause_schema,
        declared,
        all_custom_types,
        issues,
        0,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "recursive XMP value and struct-field validator threads spec, custom type name, XML node, PDF/A part, schemas, and issues"
)]
fn validate_xmp_spec_value(
    display: &str,
    spec: XmpPropSpec,
    custom_type_name: Option<&str>,
    attr_value: Option<&str>,
    element: Option<Node<'_>>,
    part: u8,
    clause: &'static str,
    declared: &HashMap<String, DeclaredExtensionSchema>,
    all_custom_types: &HashMap<String, DeclaredCustomType>,
    issues: &mut Vec<XmpValidationIssue>,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    match spec.container {
        XmpContainer::Simple => {
            if let Some(raw) = attr_value {
                if matches!(spec.item_type, XmpType::Struct(_)) {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP structured property '{display}' cannot be represented as a plain scalar attribute"
                        ),
                    });
                } else {
                    validate_xmp_primitive(display, raw, spec.item_type, clause, issues);
                }
                return;
            }
            let Some(el) = element else {
                return;
            };
            if let XmpType::Struct(struct_kind) = spec.item_type {
                if !is_structured_xmp_node(el) {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP property '{display}' must be a structured resource, not a plain scalar or RDF array"
                        ),
                    });
                } else {
                    validate_xmp_struct_fields(
                        el,
                        struct_kind,
                        custom_type_name,
                        part,
                        clause,
                        declared,
                        all_custom_types,
                        issues,
                        depth + 1,
                    );
                }
                return;
            }
            if has_rdf_container_child(el) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP simple property '{display}' must not use an RDF Bag/Seq/Alt array container"
                    ),
                });
                return;
            }
            if let Some(val) = extract_simple_element_value(el, spec.item_type == XmpType::Uri) {
                validate_xmp_primitive(display, &val, spec.item_type, clause, issues);
                validate_qualified_property_qualifiers(
                    el,
                    part,
                    clause,
                    declared,
                    all_custom_types,
                    issues,
                );
            } else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP simple property '{display}' has structured child elements instead of a simple value"
                    ),
                });
            }
        }
        XmpContainer::Bag | XmpContainer::Seq | XmpContainer::Alt => {
            let expected = match spec.container {
                XmpContainer::Bag => "Bag",
                XmpContainer::Seq => "Seq",
                XmpContainer::Alt => "Alt",
                _ => unreachable!(),
            };
            let Some(el) = element else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP array property '{display}' must use an rdf:{expected} container, not an XML attribute"
                    ),
                });
                return;
            };
            let Some(container) = find_exact_rdf_container(el, expected) else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must use an rdf:{expected} container"
                    ),
                });
                return;
            };
            for child in container.elements() {
                if child.namespace() != Some(NS_RDF) || child.local_name() != "li" {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP property '{display}' rdf:{expected} contains unexpected child element '{}'",
                            child.local_name()
                        ),
                    });
                    continue;
                }
                if let XmpType::Struct(struct_kind) = spec.item_type {
                    if !is_structured_xmp_node(child) {
                        issues.push(XmpValidationIssue {
                            clause,
                            message: format!(
                                "XMP property '{display}' rdf:li item must be a structured resource"
                            ),
                        });
                    } else {
                        validate_xmp_struct_fields(
                            child,
                            struct_kind,
                            custom_type_name,
                            part,
                            clause,
                            declared,
                            all_custom_types,
                            issues,
                            depth + 1,
                        );
                    }
                } else if has_rdf_container_child(child) {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP property '{display}' rdf:li item must be a simple value, not a nested RDF array"
                        ),
                    });
                } else if let Some(val) =
                    extract_simple_element_value(child, spec.item_type == XmpType::Uri)
                {
                    validate_xmp_primitive(display, &val, spec.item_type, clause, issues);
                    validate_qualified_property_qualifiers(
                        child,
                        part,
                        clause,
                        declared,
                        all_custom_types,
                        issues,
                    );
                } else {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP property '{display}' rdf:li item has unexpected nested structure"
                        ),
                    });
                }
            }
        }
        XmpContainer::LangAlt => {
            let Some(el) = element else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP language-alternative property '{display}' must use an rdf:Alt container"
                    ),
                });
                return;
            };
            let Some(alt) = find_exact_rdf_container(el, "Alt") else {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!("XMP property '{display}' must use an rdf:Alt container"),
                });
                return;
            };
            for child in alt.elements() {
                if child.namespace() != Some(NS_RDF) || child.local_name() != "li" {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP property '{display}' rdf:Alt contains unexpected child element '{}'",
                            child.local_name()
                        ),
                    });
                    continue;
                }
                let lang = child
                    .attr("xml:lang")
                    .or_else(|| child.attr_ns(NS_XML, "lang"));
                if lang.is_none_or(|l| !is_valid_xmp_locale(l.trim())) {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP LangAlt property '{display}' rdf:li entry is missing a valid xml:lang attribute"
                        ),
                    });
                }
                if child.elements().next().is_some() {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP LangAlt property '{display}' rdf:li entry must contain plain text"
                        ),
                    });
                }
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "validates fields of predefined and custom XMP structs against schema definitions"
)]
fn validate_xmp_struct_fields(
    el: Node<'_>,
    struct_kind: StructKind,
    custom_type_name: Option<&str>,
    part: u8,
    clause: &'static str,
    declared: &HashMap<String, DeclaredExtensionSchema>,
    all_custom_types: &HashMap<String, DeclaredCustomType>,
    issues: &mut Vec<XmpValidationIssue>,
    depth: usize,
) {
    let container = el
        .elements()
        .find(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "Description")
        .unwrap_or(el);
    let custom_def = custom_type_name.and_then(|name| all_custom_types.get(name));

    let mut check_field = |ns: &str,
                           prefix: &str,
                           local: &str,
                           attr_val: Option<&str>,
                           child_el: Option<Node<'_>>| {
        let field_display = if prefix.is_empty() {
            local.to_owned()
        } else {
            format!("{prefix}:{local}")
        };
        if struct_kind == StructKind::Custom
            && let Some(def) = custom_def
        {
            if ns == def.namespace_uri {
                if let Some(vt) = def.fields.get(local) {
                    if let Some((fspec, nested_custom)) =
                        parse_declared_value_type(vt, all_custom_types)
                    {
                        validate_xmp_spec_value(
                            &field_display,
                            fspec,
                            nested_custom.as_deref(),
                            attr_val,
                            child_el,
                            part,
                            clause,
                            declared,
                            all_custom_types,
                            issues,
                            depth,
                        );
                    }
                } else if part <= 3 && !def.fields.is_empty() {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: format!(
                            "XMP custom struct field '{field_display}' is not declared in pdfaType:field"
                        ),
                    });
                }
            } else if part <= 3
                && !declared
                    .get(ns)
                    .is_some_and(|s| s.properties.contains_key(local))
            {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP custom struct field '{field_display}' uses namespace '{ns}', expected '{}'",
                        def.namespace_uri
                    ),
                });
            }
            return;
        }
        if struct_kind != StructKind::Any {
            if let Some(fspec) = lookup_struct_field_for_kind(struct_kind, ns, local) {
                validate_xmp_spec_value(
                    &field_display,
                    fspec,
                    None,
                    attr_val,
                    child_el,
                    part,
                    clause,
                    declared,
                    all_custom_types,
                    issues,
                    depth,
                );
            } else if let Some(vt) = declared.get(ns).and_then(|s| s.properties.get(local)) {
                if let Some((fspec, nested_custom)) =
                    parse_declared_value_type(vt, all_custom_types)
                {
                    validate_xmp_spec_value(
                        &field_display,
                        fspec,
                        nested_custom.as_deref(),
                        attr_val,
                        child_el,
                        part,
                        clause,
                        declared,
                        all_custom_types,
                        issues,
                        depth,
                    );
                }
            } else if part <= 3 {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "unknown or mismatched field '{field_display}' (namespace '{ns}') in XMP structured value"
                    ),
                });
            }
            return;
        }
        if let Some(fspec) = lookup_predefined_struct_field_spec(ns, local) {
            validate_xmp_spec_value(
                &field_display,
                fspec,
                None,
                attr_val,
                child_el,
                part,
                clause,
                declared,
                all_custom_types,
                issues,
                depth,
            );
        } else if part <= 3
            && is_predefined_struct_namespace(ns)
            && !declared
                .get(ns)
                .is_some_and(|s| s.properties.contains_key(local))
        {
            issues.push(XmpValidationIssue {
                clause,
                message: format!(
                    "unknown field '{field_display}' in predefined XMP struct namespace '{ns}'"
                ),
            });
        }
    };

    for attr in container.attributes() {
        let name = attr.name();
        if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
            continue;
        }
        let ns = attr.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML || ns.is_empty() {
            continue;
        }
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        check_field(ns, prefix, attr.local_name(), Some(attr.value()), None);
    }
    for child in container.elements() {
        let ns = child.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML || ns.is_empty() {
            continue;
        }
        check_field(
            ns,
            child.prefix().unwrap_or(""),
            child.local_name(),
            None,
            Some(child),
        );
    }
}

/// Validates sibling qualifier attributes/elements attached to a qualified simple XMP value
/// (`<rdf:value>` or `rdf:value="..."`).
fn validate_qualified_property_qualifiers(
    el: Node<'_>,
    part: u8,
    clause: &'static str,
    declared: &HashMap<String, DeclaredExtensionSchema>,
    all_custom_types: &HashMap<String, DeclaredCustomType>,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let container = el
        .elements()
        .find(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "Description")
        .unwrap_or(el);
    let has_rdf_value = container.attr_ns(NS_RDF, "value").is_some()
        || container.attr("rdf:value").is_some()
        || container
            .elements()
            .any(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "value");
    if !has_rdf_value {
        return;
    }
    for attr in container.attributes() {
        let name = attr.name();
        if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
            continue;
        }
        let ns = attr.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML || ns.is_empty() {
            continue;
        }
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        validate_xmp_property(
            ns,
            prefix,
            attr.local_name(),
            Some(attr.value()),
            None,
            part,
            clause,
            declared,
            all_custom_types,
            issues,
        );
    }
    for child in container.elements() {
        let ns = child.namespace().unwrap_or("");
        if ns == NS_RDF || ns == NS_XML || ns.is_empty() {
            continue;
        }
        validate_xmp_property(
            ns,
            child.prefix().unwrap_or(""),
            child.local_name(),
            None,
            Some(child),
            part,
            clause,
            declared,
            all_custom_types,
            issues,
        );
    }
}

fn is_predefined_struct_namespace(ns: &str) -> bool {
    matches!(
        ns,
        NS_ST_EVT
            | NS_ST_REF
            | NS_ST_DIM
            | NS_ST_FNT
            | NS_XMP_G
            | NS_XMP_GIMG
            | NS_ST_JOB
            | NS_ST_VER
    )
}

fn lookup_struct_field_for_kind(kind: StructKind, ns: &str, local: &str) -> Option<XmpPropSpec> {
    match kind {
        StructKind::ResourceEvent if ns == NS_ST_EVT => {
            lookup_predefined_struct_field_spec(ns, local)
        }
        StructKind::ResourceRef if ns == NS_ST_REF => {
            lookup_predefined_struct_field_spec(ns, local)
        }
        StructKind::Dimensions if ns == NS_ST_DIM => lookup_predefined_struct_field_spec(ns, local),
        StructKind::Font if ns == NS_ST_FNT => lookup_predefined_struct_field_spec(ns, local),
        StructKind::Colorant if ns == NS_XMP_G => lookup_predefined_struct_field_spec(ns, local),
        StructKind::Thumbnail if ns == NS_XMP_GIMG => {
            lookup_predefined_struct_field_spec(ns, local)
        }
        StructKind::Job if ns == NS_ST_JOB => lookup_predefined_struct_field_spec(ns, local),
        StructKind::Version if ns == NS_ST_VER => lookup_predefined_struct_field_spec(ns, local),
        StructKind::Flash if ns == NS_EXIF => match local {
            "Fired" | "Function" | "RedEyeMode" => Some(XmpPropSpec::simple(XmpType::Boolean)),
            "Return" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["0", "2", "3"]))),
            "Mode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "0", "1", "2", "3",
            ]))),
            _ => None,
        },
        StructKind::OecfSfr if ns == NS_EXIF => match local {
            "Columns" | "Rows" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "Names" => Some(XmpPropSpec::seq(XmpType::Text)),
            "Values" => Some(XmpPropSpec::seq(XmpType::Rational)),
            _ => None,
        },
        StructKind::CfaPattern if ns == NS_EXIF => match local {
            "Columns" | "Rows" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "Values" => Some(XmpPropSpec::seq(XmpType::Integer)),
            _ => None,
        },
        StructKind::DeviceSettings if ns == NS_EXIF => match local {
            "Columns" | "Rows" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "Settings" => Some(XmpPropSpec::seq(XmpType::Text)),
            _ => None,
        },
        _ => None,
    }
}

fn lookup_predefined_struct_field_spec(ns: &str, local: &str) -> Option<XmpPropSpec> {
    match ns {
        NS_ST_EVT => match local {
            "action" | "changed" | "parameters" | "softwareAgent" => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            "instanceID" => Some(XmpPropSpec::simple(XmpType::Uri)),
            "when" => Some(XmpPropSpec::simple(XmpType::Date)),
            _ => None,
        },
        NS_ST_REF => match local {
            "documentID" | "instanceID" | "originalDocumentID" | "filePath" | "manageTo"
            | "manageUI" => Some(XmpPropSpec::simple(XmpType::Uri)),
            "fromPart" | "toPart" | "manager" | "managerVariant" | "renditionClass"
            | "renditionParams" | "versionID" | "partMapping" => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            "maskMarkers" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["All", "None"]))),
            "lastModifyDate" => Some(XmpPropSpec::simple(XmpType::Date)),
            "alternatePaths" => Some(XmpPropSpec::seq(XmpType::Uri)),
            _ => None,
        },
        NS_ST_DIM => match local {
            "w" | "h" => Some(XmpPropSpec::simple(XmpType::Real)),
            "unit" => Some(XmpPropSpec::simple(XmpType::Text)),
            _ => None,
        },
        NS_ST_FNT => match local {
            "fontName" | "fontFamily" | "fontFace" | "fontType" | "versionString"
            | "fontFileName" => Some(XmpPropSpec::simple(XmpType::Text)),
            "composite" => Some(XmpPropSpec::simple(XmpType::Boolean)),
            "childFontFiles" => Some(XmpPropSpec::seq(XmpType::Text)),
            _ => None,
        },
        NS_XMP_G => match local {
            "swatchName" => Some(XmpPropSpec::simple(XmpType::Text)),
            "mode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "CMYK", "RGB", "LAB",
            ]))),
            "type" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "PROCESS", "SPOT",
            ]))),
            "cyan" | "magenta" | "yellow" | "black" | "L" | "A" | "B" | "tint" => {
                Some(XmpPropSpec::simple(XmpType::Real))
            }
            "red" | "green" | "blue" => Some(XmpPropSpec::simple(XmpType::Integer)),
            _ => None,
        },
        NS_XMP_GIMG => match local {
            "width" | "height" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "format" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["JPEG"]))),
            "image" => Some(XmpPropSpec::simple(XmpType::Text)),
            _ => None,
        },
        NS_ST_JOB => match local {
            "name" | "id" => Some(XmpPropSpec::simple(XmpType::Text)),
            "url" => Some(XmpPropSpec::simple(XmpType::Uri)),
            _ => None,
        },
        NS_ST_VER => match local {
            "comments" | "modifier" | "version" => Some(XmpPropSpec::simple(XmpType::Text)),
            "event" => Some(XmpPropSpec::simple(XmpType::Struct(
                StructKind::ResourceEvent,
            ))),
            "modifyDate" => Some(XmpPropSpec::simple(XmpType::Date)),
            _ => None,
        },
        _ => None,
    }
}

fn find_exact_rdf_container<'a>(el: Node<'a>, expected: &str) -> Option<Node<'a>> {
    let mut iter = el.elements();
    let first = iter.next()?;
    if iter.next().is_some() {
        return None;
    }
    (first.namespace() == Some(NS_RDF) && first.local_name() == expected).then_some(first)
}

fn has_rdf_container_child(el: Node<'_>) -> bool {
    el.elements()
        .any(|c| c.namespace() == Some(NS_RDF) && matches!(c.local_name(), "Bag" | "Seq" | "Alt"))
}

fn is_structured_xmp_node(el: Node<'_>) -> bool {
    if has_rdf_container_child(el) {
        return false;
    }
    if el
        .attr_ns(NS_RDF, "parseType")
        .or_else(|| el.attr("rdf:parseType"))
        == Some("Resource")
    {
        return true;
    }
    if el.elements().next().is_some() {
        return true;
    }
    // Shorthand empty element with struct field attributes (excluding xmlns/rdf/xml attrs).
    el.attributes().any(|a| {
        let name = a.name();
        if name == "xmlns" || name.starts_with("xmlns:") || name.starts_with("xml:") {
            return false;
        }
        let ns = a.namespace().unwrap_or("");
        ns != NS_RDF && ns != NS_XML
    })
}

/// Extracts the simple scalar string value from an XMP element, supporting standard text elements,
/// `rdf:resource` URI shorthand, and qualified simple values carrying `<rdf:value>` / `rdf:value`.
fn extract_simple_element_value(el: Node<'_>, allow_rdf_resource: bool) -> Option<String> {
    if let Some(val) = el.attr_ns(NS_RDF, "value").or_else(|| el.attr("rdf:value")) {
        return Some(val.to_owned());
    }
    if allow_rdf_resource
        && let Some(res) = el
            .attr_ns(NS_RDF, "resource")
            .or_else(|| el.attr("rdf:resource"))
        && el.elements().next().is_none()
    {
        return Some(res.to_owned());
    }
    // Qualified property via `<rdf:Description>` or `rdf:parseType="Resource"` containing `<rdf:value>`.
    if let Some(rdf_val) = el
        .elements()
        .find(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "value")
    {
        return Some(rdf_val.text());
    }
    if let Some(desc) = el
        .elements()
        .find(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "Description")
    {
        if let Some(val) = desc
            .attr_ns(NS_RDF, "value")
            .or_else(|| desc.attr("rdf:value"))
        {
            return Some(val.to_owned());
        }
        if let Some(rdf_val) = desc
            .elements()
            .find(|c| c.namespace() == Some(NS_RDF) && c.local_name() == "value")
        {
            return Some(rdf_val.text());
        }
    }
    if el.elements().next().is_some() {
        return None;
    }
    Some(el.text())
}

fn validate_xmp_primitive(
    display: &str,
    raw: &str,
    expected: XmpType,
    clause: &'static str,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let trimmed = raw.trim();
    match expected {
        XmpType::Text | XmpType::Struct(_) => {}
        XmpType::Boolean => {
            if !matches!(trimmed, "True" | "False") {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be Boolean 'True' or 'False', found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::Integer => {
            if !is_valid_xmp_integer(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be an Integer, found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::Real => {
            if !is_valid_xmp_real(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!("XMP property '{display}' must be a Real, found '{trimmed}'"),
                });
            }
        }
        XmpType::Date => {
            if !is_valid_iso8601_xmp_date(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' has invalid ISO 8601 Date '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::Rational => {
            if !is_valid_xmp_rational(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be a Rational ('num/den'), found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::Uri => {
            if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be a valid URI, found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::MimeType => {
            if !is_valid_xmp_mime_type(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be a MIME type ('type/subtype'), found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::Locale => {
            if !is_valid_xmp_locale(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be a valid RFC 3066 Locale tag, found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::GpsCoordinate => {
            if !is_valid_gps_coordinate(trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' must be a valid GPSCoordinate, found '{trimmed}'"
                    ),
                });
            }
        }
        XmpType::ClosedChoice(choices) => {
            if !choices.contains(&trimmed) {
                issues.push(XmpValidationIssue {
                    clause,
                    message: format!(
                        "XMP property '{display}' has value '{trimmed}' outside allowed closed choice {choices:?}"
                    ),
                });
            }
        }
    }
}

fn is_valid_xmp_integer(s: &str) -> bool {
    let digits = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-'))
        .unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_xmp_real(s: &str) -> bool {
    let rest = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-'))
        .unwrap_or(s);
    if rest.is_empty() {
        return false;
    }
    match rest.split_once('.') {
        Some((int_part, frac_part)) => {
            (!int_part.is_empty() || !frac_part.is_empty())
                && int_part.bytes().all(|b| b.is_ascii_digit())
                && frac_part.bytes().all(|b| b.is_ascii_digit())
        }
        None => rest.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn is_valid_xmp_rational(s: &str) -> bool {
    let Some((num, den)) = s.split_once('/') else {
        return false;
    };
    if !is_valid_xmp_integer(num) || !is_valid_xmp_integer(den) {
        return false;
    }
    let den_digits = den
        .strip_prefix('+')
        .or_else(|| den.strip_prefix('-'))
        .unwrap_or(den);
    den_digits.bytes().any(|b| b != b'0')
}

fn is_valid_xmp_mime_type(s: &str) -> bool {
    let Some((major, minor)) = s.split_once('/') else {
        return false;
    };
    let is_token = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'-' | b'.' | b'+' | b'_' | b'!' | b'#' | b'$' | b'&' | b'^'
                    )
            })
    };
    is_token(major) && is_token(minor)
}

fn is_valid_xmp_locale(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut parts = s.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    if !(1..=8).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    parts.all(|sub| (1..=8).contains(&sub.len()) && sub.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn is_valid_gps_coordinate(s: &str) -> bool {
    let Some(dir) = s.bytes().last() else {
        return false;
    };
    if !matches!(dir, b'N' | b'S' | b'E' | b'W') {
        return false;
    }
    let body = &s[..s.len() - 1];
    let parts: Vec<&str> = body.split(',').collect();
    match parts.as_slice() {
        [deg, min] => {
            !deg.is_empty() && deg.bytes().all(|b| b.is_ascii_digit()) && is_valid_xmp_real(min)
        }
        [deg, min, sec] => {
            !deg.is_empty()
                && deg.bytes().all(|b| b.is_ascii_digit())
                && !min.is_empty()
                && min.bytes().all(|b| b.is_ascii_digit())
                && is_valid_xmp_real(sec)
        }
        _ => false,
    }
}

/// Looks up the expected RDF container and value type of a predefined XMP schema property for
/// PDF/A `part` (`1` = XMP 2004; `2..=4` = XMP 2005 / ISO 16684-1).
fn lookup_predefined_xmp_spec(ns: &str, local: &str, part: u8) -> Option<XmpPropSpec> {
    match ns {
        NS_DC => match local {
            "title" | "description" | "rights" => Some(XmpPropSpec::lang_alt()),
            "creator" => Some(XmpPropSpec::seq(XmpType::Text)),
            "date" => Some(XmpPropSpec::seq(XmpType::Date)),
            "language" => Some(XmpPropSpec::bag(XmpType::Locale)),
            "subject" | "contributor" | "publisher" | "relation" | "type" => {
                Some(XmpPropSpec::bag(XmpType::Text))
            }
            "format" => Some(XmpPropSpec::simple(XmpType::MimeType)),
            "coverage" | "identifier" | "source" => Some(XmpPropSpec::simple(XmpType::Text)),
            _ => None,
        },
        NS_XMP => match local {
            "Advisory" | "Identifier" => Some(XmpPropSpec::bag(XmpType::Text)),
            "BaseURL" => Some(XmpPropSpec::simple(XmpType::Uri)),
            "CreateDate" | "MetadataDate" | "ModifyDate" => {
                Some(XmpPropSpec::simple(XmpType::Date))
            }
            "CreatorTool" | "Nickname" => Some(XmpPropSpec::simple(XmpType::Text)),
            "Thumbnails" => Some(XmpPropSpec::alt(XmpType::Struct(StructKind::Thumbnail))),
            "Label" if part >= 2 => Some(XmpPropSpec::simple(XmpType::Text)),
            "Rating" if part >= 2 => Some(XmpPropSpec::simple(XmpType::Real)),
            _ => None,
        },
        NS_XMP_RIGHTS => match local {
            "Certificate" | "WebStatement" => Some(XmpPropSpec::simple(XmpType::Uri)),
            "Marked" => Some(XmpPropSpec::simple(XmpType::Boolean)),
            "Owner" => Some(XmpPropSpec::bag(XmpType::Text)),
            "UsageTerms" => Some(XmpPropSpec::lang_alt()),
            _ => None,
        },
        NS_XMP_MM => match local {
            "DerivedFrom" | "ManagedFrom" | "RenditionOf" => Some(XmpPropSpec::simple(
                XmpType::Struct(StructKind::ResourceRef),
            )),
            "DocumentID" | "ManageTo" | "ManageUI" | "LastURL" => {
                Some(XmpPropSpec::simple(XmpType::Uri))
            }
            "History" => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::ResourceEvent))),
            "Versions" => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::Version))),
            "Manager" | "ManagerVariant" | "RenditionClass" | "RenditionParams" | "VersionID" => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            "SaveID" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "InstanceID" | "OriginalDocumentID" if part >= 2 => {
                Some(XmpPropSpec::simple(XmpType::Uri))
            }
            "Ingredients" if part >= 2 => {
                Some(XmpPropSpec::bag(XmpType::Struct(StructKind::ResourceRef)))
            }
            "Pantry" if part >= 2 => Some(XmpPropSpec::bag(XmpType::Struct(StructKind::Any))),
            _ => None,
        },
        NS_XMP_BJ => {
            (local == "JobRef").then_some(XmpPropSpec::bag(XmpType::Struct(StructKind::Job)))
        }
        NS_XMP_TPG => match local {
            "MaxPageSize" => Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Dimensions))),
            "NPages" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "Fonts" => Some(XmpPropSpec::bag(XmpType::Struct(StructKind::Font))),
            "Colorants" => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::Colorant))),
            "PlateNames" => Some(XmpPropSpec::seq(XmpType::Text)),
            "HasVisibleOverprint" | "HasVisibleTransparency" if part >= 2 => {
                Some(XmpPropSpec::simple(XmpType::Boolean))
            }
            "SwatchGroups" if part >= 2 => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::Any))),
            _ => None,
        },
        NS_PDF => match local {
            "Keywords" | "PDFVersion" | "Producer" => Some(XmpPropSpec::simple(XmpType::Text)),
            "Trapped" if part >= 2 => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "True", "False", "Unknown",
            ]))),
            _ => None,
        },
        NS_PDFA_ID => match (part, local) {
            (_, "part") => Some(XmpPropSpec::simple(XmpType::Integer)),
            (1, "conformance") => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["A", "B"]))),
            (2 | 3, "conformance") => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["A", "B", "U"])))
            }
            (4, "conformance") => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["E", "F"]))),
            (1..=3, "amd") | (2 | 3, "corr") => Some(XmpPropSpec::simple(XmpType::Text)),
            (4, "rev") => Some(XmpPropSpec::simple(XmpType::Integer)),
            _ => None,
        },
        NS_PHOTOSHOP => match local {
            "AuthorsPosition"
            | "CaptionWriter"
            | "Category"
            | "City"
            | "Country"
            | "Credit"
            | "Headline"
            | "Instructions"
            | "Source"
            | "State"
            | "TransmissionReference" => Some(XmpPropSpec::simple(XmpType::Text)),
            "DateCreated" => Some(XmpPropSpec::simple(XmpType::Date)),
            "SupplementalCategories" => Some(XmpPropSpec::bag(XmpType::Text)),
            "Urgency" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "1", "2", "3", "4", "5", "6", "7", "8",
            ]))),
            "ColorMode" if part >= 2 => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "0", "1", "2", "3", "4", "7", "8", "9",
            ]))),
            "DocumentAncestors" if part >= 2 => {
                Some(XmpPropSpec::bag(XmpType::Struct(StructKind::Any)))
            }
            "TextLayers" if part >= 2 => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::Any))),
            "History" | "ICCProfile" | "LegacyIPTCDigest" | "SidecarForExtension" if part >= 2 => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            _ => None,
        },
        NS_TIFF => match local {
            "ImageWidth"
            | "ImageLength"
            | "SamplesPerPixel"
            | "Compression"
            | "PhotometricInterpretation" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "Orientation" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "1", "2", "3", "4", "5", "6", "7", "8",
            ]))),
            "PlanarConfiguration" | "YCbCrPositioning" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["1", "2"])))
            }
            "ResolutionUnit" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["2", "3"]))),
            "BitsPerSample" | "YCbCrSubSampling" | "TransferFunction" => {
                Some(XmpPropSpec::seq(XmpType::Integer))
            }
            "XResolution" | "YResolution" => Some(XmpPropSpec::simple(XmpType::Rational)),
            "WhitePoint"
            | "PrimaryChromaticities"
            | "YCbCrCoefficients"
            | "ReferenceBlackWhite" => Some(XmpPropSpec::seq(XmpType::Rational)),
            "DateTime" => Some(XmpPropSpec::simple(XmpType::Date)),
            "ImageDescription" | "Copyright" => Some(XmpPropSpec::lang_alt()),
            "Make" | "Model" | "Software" | "Artist" | "NativeDigest" => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            _ => None,
        },
        NS_EXIF => match local {
            "ExifVersion"
            | "FlashpixVersion"
            | "SpectralSensitivity"
            | "RelatedSoundFile"
            | "ImageUniqueID"
            | "GPSVersionID"
            | "GPSSatellites"
            | "GPSMapDatum"
            | "GPSProcessingMethod"
            | "GPSAreaInformation"
            | "NativeDigest" => Some(XmpPropSpec::simple(XmpType::Text)),
            "ColorSpace"
            | "PixelXDimension"
            | "PixelYDimension"
            | "FocalLengthIn35mmFilm"
            | "LightSource" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "ComponentsConfiguration" | "ISOSpeedRatings" | "SubjectArea" | "SubjectLocation" => {
                Some(XmpPropSpec::seq(XmpType::Integer))
            }
            "CompressedBitsPerPixel"
            | "ExposureTime"
            | "FNumber"
            | "ShutterSpeedValue"
            | "ApertureValue"
            | "BrightnessValue"
            | "ExposureBiasValue"
            | "MaxApertureValue"
            | "SubjectDistance"
            | "FocalLength"
            | "FlashEnergy"
            | "FocalPlaneXResolution"
            | "FocalPlaneYResolution"
            | "ExposureIndex"
            | "DigitalZoomRatio"
            | "GPSAltitude"
            | "GPSDOP"
            | "GPSSpeed"
            | "GPSTrack"
            | "GPSImgDirection"
            | "GPSDestBearing"
            | "GPSDestDistance" => Some(XmpPropSpec::simple(XmpType::Rational)),
            "DateTimeOriginal" | "DateTimeDigitized" | "GPSTimeStamp" => {
                Some(XmpPropSpec::simple(XmpType::Date))
            }
            "UserComment" => Some(XmpPropSpec::lang_alt()),
            "OECF" | "SpatialFrequencyResponse" => {
                Some(XmpPropSpec::simple(XmpType::Struct(StructKind::OecfSfr)))
            }
            "CFAPattern" => Some(XmpPropSpec::simple(XmpType::Struct(StructKind::CfaPattern))),
            "DeviceSettingDescription" => Some(XmpPropSpec::simple(XmpType::Struct(
                StructKind::DeviceSettings,
            ))),
            "Flash" => Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Flash))),
            "GPSLatitude" | "GPSLongitude" | "GPSDestLatitude" | "GPSDestLongitude" => {
                Some(XmpPropSpec::simple(XmpType::GpsCoordinate))
            }
            "ExposureProgram" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "0", "1", "2", "3", "4", "5", "6", "7", "8",
            ]))),
            "MeteringMode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "0", "1", "2", "3", "4", "5", "6", "255",
            ]))),
            "FocalPlaneResolutionUnit" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["2", "3"])))
            }
            "SensingMethod" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "1", "2", "3", "4", "5", "7", "8",
            ]))),
            "FileSource" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["3"]))),
            "SceneType" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["1"]))),
            "CustomRendered" | "WhiteBalance" | "GPSAltitudeRef" | "GPSDifferential" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["0", "1"])))
            }
            "ExposureMode" | "Contrast" | "Saturation" | "Sharpness" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["0", "1", "2"])))
            }
            "SceneCaptureType" | "SubjectDistanceRange" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                    "0", "1", "2", "3",
                ])))
            }
            "GainControl" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "0", "1", "2", "3", "4",
            ]))),
            "GPSStatus" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["A", "V"]))),
            "GPSMeasureMode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["2", "3"]))),
            "GPSSpeedRef" | "GPSDestDistanceRef" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["K", "M", "N"])))
            }
            "GPSTrackRef" | "GPSImgDirectionRef" | "GPSDestBearingRef" => {
                Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["T", "M"])))
            }
            _ => None,
        },
        NS_XMP_DM => match local {
            "projectRef" => Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Any))),
            "videoFrameSize" => Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Dimensions))),
            "videoAlphaPremultipleColor" => {
                Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Colorant)))
            }
            "startTimecode" | "altTimecode" | "duration" | "introTime" | "outCue"
            | "relativeTimestamp" | "timeScaleParams" | "resampleParams" | "beatSpliceParams" => {
                Some(XmpPropSpec::simple(XmpType::Struct(StructKind::Any)))
            }
            "markers" => Some(XmpPropSpec::seq(XmpType::Struct(StructKind::Any))),
            "contributedMedia" => Some(XmpPropSpec::bag(XmpType::Struct(StructKind::Any))),
            "videoAlphaUnityIsTransparent" | "loop" => Some(XmpPropSpec::simple(XmpType::Boolean)),
            "audioSampleRate" | "trackNumber" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "tempo" | "numberOfBeats" | "fileDataRate" => Some(XmpPropSpec::simple(XmpType::Real)),
            "shotDate" | "videoModDate" | "audioModDate" | "metadataModDate" | "releaseDate" => {
                Some(XmpPropSpec::simple(XmpType::Date))
            }
            "videoAlphaMode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "straight",
                "pre-multiplied",
                "none",
            ]))),
            "videoColorSpace" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "sRGB", "CCIR-601", "CCIR-709",
            ]))),
            "videoFieldOrder" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "Upper",
                "Lower",
                "Progressive",
            ]))),
            "videoPixelDepth" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "8Int", "16Int", "24Int", "32Int", "32Float", "Other",
            ]))),
            "audioSampleType" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "8Int",
                "16Int",
                "24Int",
                "32Int",
                "32Float",
                "Compressed",
                "Packed",
                "Other",
            ]))),
            "audioChannelType" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "Mono",
                "Stereo",
                "5.1",
                "7.1",
                "16 Channel",
                "Other",
            ]))),
            "pullDown" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "WSSWW",
                "SSWWW",
                "SWWWS",
                "WWWSS",
                "WWSSW",
                "WSSWW_24pAdvance",
                "SSWWW_24pAdvance",
                "SWWWS_24pAdvance",
                "WWWSS_24pAdvance",
                "WWSSW_24pAdvance",
            ]))),
            "stretchMode" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "Fixed length",
                "Time-Scale",
                "Resample",
                "Beat Splice",
                "Hybrid",
            ]))),
            "scaleType" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "Major", "Minor", "Both", "Neither",
            ]))),
            "key" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
            ]))),
            "timeSignature" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&[
                "2/4", "3/4", "4/4", "5/4", "7/4", "6/8", "9/8", "12/8", "other",
            ]))),
            "videoFrameRate"
            | "videoPixelAspectRatio"
            | "videoCompressor"
            | "audioCompressor"
            | "speakerPlacement"
            | "tapeName"
            | "altTapeName"
            | "scene"
            | "shotName"
            | "shotLocation"
            | "logComment"
            | "absPeakAudioFilePath"
            | "relativePeakAudioFilePath"
            | "artist"
            | "album"
            | "genre"
            | "copyright"
            | "composer"
            | "engineer"
            | "instrument" => Some(XmpPropSpec::simple(XmpType::Text)),
            _ => None,
        },
        NS_EXIF_AUX if part >= 2 => match local {
            "ImageNumber" => Some(XmpPropSpec::simple(XmpType::Integer)),
            "FlashCompensation" => Some(XmpPropSpec::simple(XmpType::Rational)),
            "Lens" | "SerialNumber" | "LensInfo" | "OwnerName" | "Firmware" => {
                Some(XmpPropSpec::simple(XmpType::Text))
            }
            _ => None,
        },
        NS_CRS if part >= 2 => lookup_crs_xmp_spec(local),
        NS_XMP_IDQ if local == "Scheme" => Some(XmpPropSpec::simple(XmpType::Text)),
        _ => None,
    }
}

fn lookup_crs_xmp_spec(local: &str) -> Option<XmpPropSpec> {
    match local {
        "AutoBrightness" | "AutoContrast" | "AutoExposure" | "AutoShadows" | "HasCrop"
        | "HasSettings" | "AlreadyApplied" | "ConvertToGrayscale" => {
            Some(XmpPropSpec::simple(XmpType::Boolean))
        }
        "BlueHue"
        | "BlueSaturation"
        | "Brightness"
        | "ChromaticAberrationB"
        | "ChromaticAberrationR"
        | "ColorNoiseReduction"
        | "Contrast"
        | "GreenHue"
        | "GreenSaturation"
        | "LuminanceSmoothing"
        | "RedHue"
        | "RedSaturation"
        | "Saturation"
        | "Shadows"
        | "ShadowTint"
        | "Sharpness"
        | "Temperature"
        | "Tint"
        | "VignetteAmount"
        | "VignetteMidpoint"
        | "Clarity"
        | "FillLight"
        | "HighlightRecovery"
        | "Vibrance" => Some(XmpPropSpec::simple(XmpType::Integer)),
        "CropTop" | "CropLeft" | "CropBottom" | "CropRight" | "CropAngle" | "CropWidth"
        | "CropHeight" | "Exposure" => Some(XmpPropSpec::simple(XmpType::Real)),
        "CropUnits" => Some(XmpPropSpec::simple(XmpType::ClosedChoice(&["0", "1", "2"]))),
        "ToneCurve" => Some(XmpPropSpec::seq(XmpType::Text)),
        "CameraProfile" | "RawFileName" | "ToneCurveName" | "Version" | "WhiteBalance" => {
            Some(XmpPropSpec::simple(XmpType::Text))
        }
        _ if local.starts_with("GrayMixer")
            || local.starts_with("HueAdjustment")
            || local.starts_with("LuminanceAdjustment")
            || local.starts_with("SaturationAdjustment")
            || local.starts_with("SplitToning")
            || local.starts_with("Parametric")
            || local.starts_with("Sharpen") =>
        {
            Some(XmpPropSpec::simple(XmpType::Real))
        }
        _ => None,
    }
}

fn uuid_urn(bytes: &[u8]) -> String {
    let mut b = [0u8; 16];
    let len = bytes.len().min(16);
    b[..len].copy_from_slice(&bytes[..len]);
    // Set RFC 4122 version 4 and variant bits deterministically from the hash bytes.
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "uuid:{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

fn write_alt_text(out: &mut String, tag: &str, text: &str) {
    out.push_str(&format!(
        "   <{tag}>\n    <rdf:Alt>\n     <rdf:li xml:lang=\"x-default\">{}</rdf:li>\n    </rdf:Alt>\n   </{tag}>\n",
        escape_text(text)
    ));
}

fn write_simple(out: &mut String, tag: &str, value: &str) {
    out.push_str(&format!("   <{tag}>{}</{tag}>\n", escape_text(value)));
}

fn write_pdfua_extension_schema(out: &mut String, rev: Option<&str>) {
    out.push_str(&format!(
        "  <rdf:Description rdf:about=\"\"\n\
         \x20   xmlns:pdfaExtension=\"{NS_PDFA_EXTENSION}\"\n\
         \x20   xmlns:pdfaSchema=\"{NS_PDFA_SCHEMA}\"\n\
         \x20   xmlns:pdfaProperty=\"{NS_PDFA_PROPERTY}\">\n\
         \x20  <pdfaExtension:schemas>\n\
         \x20   <rdf:Bag>\n\
         \x20    <rdf:li rdf:parseType=\"Resource\">\n\
         \x20     <pdfaSchema:schema>PDF/UA Universal Accessibility Schema</pdfaSchema:schema>\n\
         \x20     <pdfaSchema:namespaceURI>{NS_PDFUA_ID}</pdfaSchema:namespaceURI>\n\
         \x20     <pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>\n\
         \x20     <pdfaSchema:property>\n\
         \x20      <rdf:Seq>\n\
         \x20       <rdf:li rdf:parseType=\"Resource\">\n\
         \x20        <pdfaProperty:name>part</pdfaProperty:name>\n\
         \x20        <pdfaProperty:valueType>Integer</pdfaProperty:valueType>\n\
         \x20        <pdfaProperty:category>internal</pdfaProperty:category>\n\
         \x20        <pdfaProperty:description>Part of ISO 14289 standard</pdfaProperty:description>\n\
         \x20       </rdf:li>\n"
    ));
    if let Some(rev_val) = rev {
        let rev_type = if !rev_val.is_empty() && rev_val.bytes().all(|b| b.is_ascii_digit()) {
            "Integer"
        } else {
            "Text"
        };
        out.push_str(&format!(
            "       <rdf:li rdf:parseType=\"Resource\">\n\
             \x20       <pdfaProperty:name>rev</pdfaProperty:name>\n\
             \x20       <pdfaProperty:valueType>{rev_type}</pdfaProperty:valueType>\n\
             \x20       <pdfaProperty:category>internal</pdfaProperty:category>\n\
             \x20       <pdfaProperty:description>Revision year of ISO 14289</pdfaProperty:description>\n\
             \x20      </rdf:li>\n"
        ));
    }
    out.push_str(
        "      </rdf:Seq>\n\
         \x20    </pdfaSchema:property>\n\
         \x20   </rdf:li>\n\
         \x20  </rdf:Bag>\n\
         \x20 </pdfaExtension:schemas>\n\
         \x20</rdf:Description>\n",
    );
}

fn is_builtin_prefix(prefix: &str) -> bool {
    matches!(
        prefix,
        "rdf" | "dc" | "xmp" | "xmpMM" | "pdf" | "pdfaid" | "pdfuaid" | "xml" | "xmlns"
    )
}

fn is_valid_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn strip_xpacket_wrapper(bytes: &[u8]) -> &[u8] {
    let mut slice = bytes;
    // Strip UTF-8 BOM if present before the packet.
    if let Some(rest) = slice.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        slice = rest;
    }
    // Trim trailing <?xpacket end=...?> if present so strict XML parsing sees clean root.
    if let Some(pos) = find_subsequence(slice, b"<?xpacket end") {
        slice = &slice[..pos];
    }
    // Advance past leading <?xpacket begin=...?> processing instruction.
    if let Some(start) = find_subsequence(slice, b"<?xpacket")
        && let Some(end) = find_subsequence(&slice[start..], b"?>")
    {
        slice = &slice[start + end + 2..];
    }
    // Advance past any optional `<?xml ...?>` declaration (already converted to UTF-8 above).
    while let Some(&b) = slice.first()
        && b.is_ascii_whitespace()
    {
        slice = &slice[1..];
    }
    if slice.starts_with(b"<?xml")
        && let Some(end) = find_subsequence(slice, b"?>")
    {
        slice = &slice[end + 2..];
    }
    slice
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn read_description(packet: &mut XmpPacket, desc: Node<'_>) {
    // Attributes on rdf:Description hold shorthand simple properties.
    for attr in desc.attributes() {
        let name = attr.name();
        if name == "xmlns" || name.starts_with("xmlns:") || name == "rdf:about" {
            continue;
        }
        let ns = attr.namespace().unwrap_or("");
        let local = attr.local_name();
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        assign_scalar(packet, ns, prefix, local, attr.value());
    }

    // Child elements of rdf:Description hold structured or scalar properties.
    for child in desc.elements() {
        let ns = child.namespace().unwrap_or("");
        let local = child.local_name();
        let prefix = child.prefix().unwrap_or("");
        if ns == NS_PDFA_EXTENSION {
            continue;
        }
        match (ns, local) {
            (NS_DC, "title") => {
                if let Some(text) = read_alt_or_text(child) {
                    packet.title = Some(text);
                }
            }
            (NS_DC, "description") => {
                if let Some(text) = read_alt_or_text(child) {
                    packet.description = Some(text);
                }
            }
            (NS_DC, "creator") => {
                let items = read_list(child);
                if !items.is_empty() {
                    packet.creators = items;
                }
            }
            (NS_DC, "subject") => {
                let items = read_list(child);
                if !items.is_empty() {
                    packet.subjects = items;
                }
            }
            (NS_DC, "language") => {
                let items = read_list(child);
                if !items.is_empty() {
                    packet.languages = items;
                }
            }
            _ => {
                let value = child.text();
                let value = value.trim();
                if !value.is_empty() {
                    assign_scalar(packet, ns, prefix, local, value);
                }
            }
        }
    }
}

fn assign_scalar(packet: &mut XmpPacket, ns: &str, prefix: &str, local: &str, value: &str) {
    let val = value.trim();
    if val.is_empty() {
        return;
    }
    match (ns, local) {
        (NS_DC, "title") => packet.title = Some(val.to_owned()),
        (NS_DC, "description") => packet.description = Some(val.to_owned()),
        (NS_DC, "format") => packet.format = Some(val.to_owned()),
        (NS_DC, "creator") => packet.creators = vec![val.to_owned()],
        (NS_XMP, "CreatorTool") => packet.creator_tool = Some(val.to_owned()),
        (NS_XMP, "CreateDate") => packet.create_date = Some(val.to_owned()),
        (NS_XMP, "ModifyDate") => packet.modify_date = Some(val.to_owned()),
        (NS_XMP, "MetadataDate") => packet.metadata_date = Some(val.to_owned()),
        (NS_PDF, "Producer") => packet.producer = Some(val.to_owned()),
        (NS_PDF, "Keywords") => packet.keywords = Some(val.to_owned()),
        (NS_PDF, "PDFVersion") => packet.pdf_version = Some(val.to_owned()),
        (NS_PDF, "Trapped") => {
            packet.trapped = match val {
                "True" | "true" => Some(Trapped::True),
                "False" | "false" => Some(Trapped::False),
                _ => Some(Trapped::Unknown),
            };
        }
        (NS_XMP_MM, "DocumentID") => packet.document_id = Some(val.to_owned()),
        (NS_XMP_MM, "InstanceID") => packet.instance_id = Some(val.to_owned()),
        (NS_PDFA_ID, "part") => packet.pdfa_part = val.parse::<u8>().ok(),
        (NS_PDFA_ID, "conformance") => packet.pdfa_conformance = Some(val.to_owned()),
        (NS_PDFA_ID, "rev") => packet.pdfa_rev = Some(val.to_owned()),
        (NS_PDFUA_ID, "part") => packet.pdfua_part = val.parse::<u8>().ok(),
        (NS_PDFUA_ID, "rev") => packet.pdfua_rev = Some(val.to_owned()),
        _ if !ns.is_empty() && !prefix.is_empty() => {
            packet.custom.insert(
                (ns.to_owned(), prefix.to_owned(), local.to_owned()),
                val.to_owned(),
            );
        }
        _ => {}
    }
}

fn read_alt_or_text(node: Node<'_>) -> Option<String> {
    let mut first = None;
    for li in node.find_all("li") {
        let text = li.text();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if li.attr("xml:lang") == Some("x-default") {
            return Some(trimmed.to_owned());
        }
        if first.is_none() {
            first = Some(trimmed.to_owned());
        }
    }
    first.or_else(|| {
        let text = node.text();
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn read_list(node: Node<'_>) -> Vec<String> {
    let items: Vec<String> = node
        .find_all("li")
        .map(|li| li.text().trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if !items.is_empty() {
        return items;
    }
    let text = node.text();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Vec::new()
    } else {
        vec![trimmed.to_owned()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmp_round_trips_standard_conformance_and_custom_fields() {
        let mut meta = DocumentMetadata {
            title: Some("Archival & Accessible <Report>".to_owned()),
            author: Some("Ada Lovelace; Alan Turing".to_owned()),
            subject: Some("Annual summary".to_owned()),
            keywords: Some("pdf, archive".to_owned()),
            creator: Some("RuPDF Tests".to_owned()),
            producer: Some("RuPDF".to_owned()),
            created: PdfDate::parse("D:20260115102030Z"),
            modified: PdfDate::parse("D:20260115102500+02'00'"),
            language: Some("en-US".to_owned()),
            trapped: Some(Trapped::False),
            ..DocumentMetadata::default()
        };
        meta.custom_xmp.insert(
            (
                "http://example.org/ns/".to_owned(),
                "ex".to_owned(),
                "department".to_owned(),
            ),
            "Engineering".to_owned(),
        );

        let seed = [0x42u8; 32];
        let packet = XmpPacket::from_metadata(
            &meta,
            PdfVersion::new(1, 7),
            Some(Conformance::both(PdfALevel::A2u, PdfUaLevel::Ua1)),
            &seed,
        );
        let bytes = packet.to_bytes();
        let text = std::str::from_utf8(&bytes).expect("UTF-8");
        assert!(text.contains("pdfaExtension:schemas"));
        assert!(text.contains("pdfuaid:part"));

        let parsed = XmpPacket::parse(&bytes).expect("parses");
        assert_eq!(
            parsed.title.as_deref(),
            Some("Archival & Accessible <Report>")
        );
        assert_eq!(parsed.creators, vec!["Ada Lovelace", "Alan Turing"]);
        assert_eq!(parsed.description.as_deref(), Some("Annual summary"));
        assert_eq!(parsed.languages, vec!["en-US"]);
        assert_eq!(parsed.claimed_pdf_a(), Some(PdfALevel::A2u));
        assert_eq!(parsed.claimed_pdf_ua(), Some(PdfUaLevel::Ua1));
        assert_eq!(
            parsed
                .custom
                .get(&(
                    "http://example.org/ns/".to_owned(),
                    "ex".to_owned(),
                    "department".to_owned()
                ))
                .map(String::as_str),
            Some("Engineering")
        );
    }

    #[test]
    fn validate_xmp_for_pdfa_catches_undeclared_schemas_bad_xpacket_and_bad_containers() {
        // 1. Clean packet produced by XmpPacket::from_metadata (without undeclared custom props)
        // passes validation for PDF/A-1b, PDF/A-2b, and PDF/A-4.
        let meta = DocumentMetadata {
            title: Some("Clean Doc".to_owned()),
            author: Some("Jane Doe".to_owned()),
            created: PdfDate::parse("D:20260315102030Z"),
            ..DocumentMetadata::default()
        };
        let seed = [7u8; 32];
        for level in [PdfALevel::A1b, PdfALevel::A2b, PdfALevel::A4] {
            let pkt = XmpPacket::from_metadata(
                &meta,
                PdfVersion::new(1, 7),
                Some(Conformance::pdf_a(level)),
                &seed,
            );
            let issues = validate_xmp_for_pdfa(&pkt.to_bytes(), level);
            assert!(
                issues.is_empty(),
                "unexpected issues for {level:?}: {issues:?}"
            );
        }

        // 2. Undeclared custom property is rejected.
        let undeclared = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:acme="http://example.org/acme/1.0/"
    pdfaid:part="2" pdfaid:conformance="B"
    acme:secretTag="unregistered"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(undeclared, PdfALevel::A2b);
        assert!(
            issues.iter().any(|i| i.message.contains("acme:secretTag")),
            "expected undeclared property issue: {issues:?}"
        );

        // 3. The same custom property passes once properly declared in pdfaExtension:schemas.
        let declared = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:acme="http://example.org/acme/1.0/"
    pdfaid:part="2" pdfaid:conformance="B"
    acme:secretTag="registered"/>
  <rdf:Description rdf:about=""
    xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/"
    xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#"
    xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#">
   <pdfaExtension:schemas>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <pdfaSchema:schema>Acme Schema</pdfaSchema:schema>
      <pdfaSchema:namespaceURI>http://example.org/acme/1.0/</pdfaSchema:namespaceURI>
      <pdfaSchema:prefix>acme</pdfaSchema:prefix>
      <pdfaSchema:property>
       <rdf:Seq>
        <rdf:li rdf:parseType="Resource">
         <pdfaProperty:name>secretTag</pdfaProperty:name>
         <pdfaProperty:valueType>Text</pdfaProperty:valueType>
         <pdfaProperty:category>external</pdfaProperty:category>
         <pdfaProperty:description>Custom tag</pdfaProperty:description>
        </rdf:li>
       </rdf:Seq>
      </pdfaSchema:property>
     </rdf:li>
    </rdf:Bag>
   </pdfaExtension:schemas>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(declared, PdfALevel::A2b);
        assert!(
            issues.is_empty(),
            "declared extension should pass: {issues:?}"
        );

        // 4. Forbidden xpacket attributes, wrong dc:title container, and malformed xmp:CreateDate.
        let bad_packet =
            br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d" bytes="123" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    pdfaid:part="2" pdfaid:conformance="B"
    xmp:CreateDate="2026/03/15">
   <dc:title>Plain text instead of rdf:Alt</dc:title>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(bad_packet, PdfALevel::A2b);
        assert!(issues.iter().any(|i| i.message.contains("'bytes'")));
        assert!(issues.iter().any(|i| i.message.contains("'encoding'")));
        assert!(issues.iter().any(|i| i.message.contains("rdf:Alt")));
        assert!(issues.iter().any(|i| i.message.contains("ISO 8601")));
    }

    #[test]
    fn validate_xmp_for_pdfa_catches_wrong_value_types_and_extension_type_mismatches() {
        let bad_types = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpRights="http://ns.adobe.com/xap/1.0/rights/"
    xmlns:xmpTPg="http://ns.adobe.com/xap/1.0/t/pg/"
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:acme="http://example.org/acme/1.0/"
    pdfaid:part="2" pdfaid:conformance="B"
    xmpRights:Marked="true"
    xmpTPg:NPages="twelve"
    tiff:XResolution="72"
    tiff:Orientation="9"
    dc:format="not a mime type"
    xmp:CreateDate="2026-02-30T10:00:00Z"
    acme:count="notAnInt">
   <dc:title><rdf:Alt><rdf:li>Missing xml:lang</rdf:li></rdf:Alt></dc:title>
   <xmpTPg:MaxPageSize>plain text instead of struct</xmpTPg:MaxPageSize>
  </rdf:Description>
  <rdf:Description rdf:about=""
    xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/"
    xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#"
    xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#">
   <pdfaExtension:schemas>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <pdfaSchema:schema>Acme</pdfaSchema:schema>
      <pdfaSchema:namespaceURI>http://example.org/acme/1.0/</pdfaSchema:namespaceURI>
      <pdfaSchema:prefix>acme</pdfaSchema:prefix>
      <pdfaSchema:property>
       <rdf:Seq>
        <rdf:li rdf:parseType="Resource">
         <pdfaProperty:name>count</pdfaProperty:name>
         <pdfaProperty:valueType>Integer</pdfaProperty:valueType>
         <pdfaProperty:category>external</pdfaProperty:category>
         <pdfaProperty:description>Counter</pdfaProperty:description>
        </rdf:li>
       </rdf:Seq>
      </pdfaSchema:property>
     </rdf:li>
    </rdf:Bag>
   </pdfaExtension:schemas>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(bad_types, PdfALevel::A2b);
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("xmpRights:Marked"))
        );
        assert!(issues.iter().any(|i| i.message.contains("xmpTPg:NPages")));
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("tiff:XResolution"))
        );
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("tiff:Orientation"))
        );
        assert!(issues.iter().any(|i| i.message.contains("dc:format")));
        assert!(issues.iter().any(|i| i.message.contains("xmp:CreateDate")));
        assert!(issues.iter().any(|i| i.message.contains("acme:count")));
        assert!(issues.iter().any(|i| i.message.contains("xml:lang")));
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("xmpTPg:MaxPageSize"))
        );
    }

    #[test]
    fn validate_xmp_for_pdfa_accepts_qualified_values_and_valid_structs() {
        let valid = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpRights="http://ns.adobe.com/xap/1.0/rights/"
    xmlns:xmpTPg="http://ns.adobe.com/xap/1.0/t/pg/"
    xmlns:xmpidq="http://ns.adobe.com/xmp/Identifier/qual/1.0/"
    xmlns:stDim="http://ns.adobe.com/xap/1.0/sType/Dimensions#"
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    pdfaid:part="4" pdfaid:rev="2020"
    xmpRights:Marked="True"
    xmpTPg:NPages="3"
    dc:format="application/pdf"
    xmp:CreateDate="2026-03-15T10:20:30Z">
   <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Valid Doc</rdf:li></rdf:Alt></dc:title>
   <xmp:Identifier>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <rdf:value>DOC-123</rdf:value>
      <xmpidq:Scheme>Internal</xmpidq:Scheme>
     </rdf:li>
    </rdf:Bag>
   </xmp:Identifier>
   <xmpTPg:MaxPageSize rdf:parseType="Resource">
    <stDim:w>210.0</stDim:w>
    <stDim:h>297.0</stDim:h>
    <stDim:unit>Millimeters</stDim:unit>
   </xmpTPg:MaxPageSize>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(valid, PdfALevel::A4);
        assert!(issues.is_empty(), "valid XMP must pass: {issues:?}");

        // Official veraPDF PDF/A-4 pass fixtures emit double-encoded UTF-8 BOM (`ï»¿`) in
        // `<?xpacket begin='ï»¿' ...?>` and may carry `xml:lang` on `rdf:Description`.
        let verapdf_a4 = "<?xpacket begin='ï»¿' id='W5M0MpCehiHzreSzNTczkc9d'?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\" xml:lang=\"en\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" pdfaid:part=\"4\" pdfaid:rev=\"2020\"/>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end='w'?>";
        let a4_issues = validate_xmp_for_pdfa(verapdf_a4.as_bytes(), PdfALevel::A4);
        assert!(
            a4_issues.is_empty(),
            "veraPDF PDF/A-4 xpacket begin='ï»¿' and xml:lang must pass: {a4_issues:?}"
        );
    }

    #[test]
    fn xmp_parses_and_validates_utf16_without_bom_and_pdfa4_custom_namespaces() {
        let xml = "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
  <rdf:Description rdf:about=\"\"\n\
    xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\"\n\
    pdfaid:part=\"1\" pdfaid:conformance=\"B\"/>\n\
 </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>";

        // UTF-16BE without leading BOM (ISO 19005-1, 6.7.9).
        let utf16be_no_bom: Vec<u8> = xml.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let parsed_be = XmpPacket::parse(&utf16be_no_bom).expect("parses UTF-16BE without BOM");
        assert_eq!(parsed_be.pdfa_part, Some(1));
        assert_eq!(parsed_be.pdfa_conformance.as_deref(), Some("B"));
        let issues_be = validate_xmp_for_pdfa(&utf16be_no_bom, PdfALevel::A1b);
        assert!(
            issues_be.is_empty(),
            "valid UTF-16BE XMP without BOM must pass PDF/A-1b: {issues_be:?}"
        );

        // UTF-16LE without leading BOM.
        let utf16le_no_bom: Vec<u8> = xml.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let parsed_le = XmpPacket::parse(&utf16le_no_bom).expect("parses UTF-16LE without BOM");
        assert_eq!(parsed_le.pdfa_part, Some(1));
        assert!(
            validate_xmp_for_pdfa(&utf16le_no_bom, PdfALevel::A1b).is_empty(),
            "valid UTF-16LE XMP without BOM must pass PDF/A-1b"
        );

        // UTF-32BE is permitted in all PDF/A parts (ISO 19005-1 §6.7.9 / XMP 2004), while
        // non-Unicode encodings like ISO-8859-1 are rejected.
        let xml_utf32 = xml.replace("UTF-16", "UTF-32");
        let utf32be: Vec<u8> = xml_utf32
            .chars()
            .flat_map(|c| (c as u32).to_be_bytes())
            .collect();
        assert!(
            validate_xmp_for_pdfa(&utf32be, PdfALevel::A1b).is_empty(),
            "UTF-32 XMP must pass PDF/A-1b"
        );
        let utf32be_a2: Vec<u8> = xml_utf32
            .replace("pdfaid:part=\"1\"", "pdfaid:part=\"2\"")
            .chars()
            .flat_map(|c| (c as u32).to_be_bytes())
            .collect();
        assert!(
            validate_xmp_for_pdfa(&utf32be_a2, PdfALevel::A2b).is_empty(),
            "UTF-32 XMP must pass PDF/A-2b"
        );
        let latin1_xml = xml.replace("UTF-16", "ISO-8859-1");
        assert!(
            validate_xmp_for_pdfa(latin1_xml.as_bytes(), PdfALevel::A1b)
                .iter()
                .any(|i| i.clause == "ISO 19005-1, 6.7.9"),
            "ISO-8859-1 XMP declaration must fail PDF/A-1b"
        );

        // PDF/A-4 allows custom XMP namespaces without pdfaExtension:schemas (ISO 19005-4, 6.7.2).
        let a4_custom = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:custom="http://example.org/ns/custom/"
    pdfaid:part="4" pdfaid:rev="2020"
    custom:workflowTag="archive-2026"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        assert!(
            validate_xmp_for_pdfa(a4_custom, PdfALevel::A4).is_empty(),
            "PDF/A-4 must allow custom namespaces without pdfaExtension:schemas"
        );
    }

    #[test]
    fn validate_xmp_for_pdfa_checks_struct_fields_and_pdfafield_types() {
        let bad_struct = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmpTPg="http://ns.adobe.com/xap/1.0/t/pg/"
    xmlns:stDim="http://ns.adobe.com/xap/1.0/sType/Dimensions#"
    xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
    xmlns:stEvt="http://ns.adobe.com/xap/1.0/sType/ResourceEvent#"
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    pdfaid:part="2" pdfaid:conformance="B">
   <xmpTPg:MaxPageSize rdf:parseType="Resource">
    <stDim:w>not-a-real</stDim:w>
    <stDim:h>297.0</stDim:h>
    <stDim:unit>Millimeters</stDim:unit>
   </xmpTPg:MaxPageSize>
   <xmpMM:History>
    <rdf:Seq>
     <rdf:li rdf:parseType="Resource">
      <stEvt:action>saved</stEvt:action>
      <stEvt:when>yesterday</stEvt:when>
     </rdf:li>
    </rdf:Seq>
   </xmpMM:History>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(bad_struct, PdfALevel::A2b);
        assert!(
            issues.iter().any(|i| i.message.contains("stDim:w")),
            "expected invalid stDim:w Real violation: {issues:?}"
        );
        assert!(
            issues.iter().any(|i| i.message.contains("stEvt:when")),
            "expected invalid stEvt:when Date violation: {issues:?}"
        );
    }

    #[test]
    fn validate_xmp_for_pdfa_enforces_6_6_2_3_extension_structs_qualifiers_and_dates() {
        // 1. Mismatched struct field namespace (stDim inside xmpMM:DerivedFrom), undeclared
        // qualifier on qualified simple value, XMP Date with time missing timezone, and bogus crs
        // property must all fail 6.6.2.3.1.
        let bad = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/"
    xmlns:stDim="http://ns.adobe.com/xap/1.0/sType/Dimensions#"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:bogus="http://example.org/bogus/"
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    pdfaid:part="2" pdfaid:conformance="B"
    xmp:CreateDate="2026-03-15T10:20:30"
    crs:TotallyInvented="42">
   <xmpMM:DerivedFrom rdf:parseType="Resource">
    <stDim:w>100.0</stDim:w>
   </xmpMM:DerivedFrom>
   <xmp:Identifier>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <rdf:value>ID-1</rdf:value>
      <bogus:secretQual>oops</bogus:secretQual>
     </rdf:li>
    </rdf:Bag>
   </xmp:Identifier>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let issues = validate_xmp_for_pdfa(bad, PdfALevel::A2b);
        assert!(
            issues.iter().any(|i| i.message.contains("xmp:CreateDate")),
            "expected missing timezone Date failure: {issues:?}"
        );
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("crs:TotallyInvented")),
            "expected undeclared crs property failure: {issues:?}"
        );
        assert!(
            issues.iter().any(|i| i.message.contains("stDim:w")),
            "expected mismatched struct field namespace failure: {issues:?}"
        );
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("bogus:secretQual")),
            "expected undeclared qualifier failure: {issues:?}"
        );

        // 2. Malformed pdfaExtension:schemas with wrong prefix and unexpected extra field fails.
        let bad_ext = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:ext="http://www.aiim.org/pdfa/ns/extension/"
    xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#"
    pdfaid:part="2" pdfaid:conformance="B">
   <ext:schemas>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <pdfaSchema:schema>Acme</pdfaSchema:schema>
      <pdfaSchema:namespaceURI>http://example.org/acme/</pdfaSchema:namespaceURI>
      <pdfaSchema:prefix>acme</pdfaSchema:prefix>
      <pdfaSchema:extraBogus>nope</pdfaSchema:extraBogus>
     </rdf:li>
    </rdf:Bag>
   </ext:schemas>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let ext_issues = validate_xmp_for_pdfa(bad_ext, PdfALevel::A2b);
        assert!(
            ext_issues
                .iter()
                .any(|i| i.message.contains("canonical prefix 'pdfaExtension'")),
            "expected canonical prefix error: {ext_issues:?}"
        );
        assert!(
            ext_issues.iter().any(|i| i.message.contains("extraBogus")),
            "expected unexpected schema field error: {ext_issues:?}"
        );

        // 3. Sub-object XMP packet inheriting extension schema declared in main catalog XMP passes
        //    under PDF/A-2b (ISO 19005-2, 6.6.2.3.1).
        let main_xmp = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"
    xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/"
    xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#"
    xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#"
    pdfaid:part="2" pdfaid:conformance="B">
   <pdfaExtension:schemas>
    <rdf:Bag>
     <rdf:li rdf:parseType="Resource">
      <pdfaSchema:schema>Acme</pdfaSchema:schema>
      <pdfaSchema:namespaceURI>http://example.org/acme/</pdfaSchema:namespaceURI>
      <pdfaSchema:prefix>acme</pdfaSchema:prefix>
      <pdfaSchema:property>
       <rdf:Seq>
        <rdf:li rdf:parseType="Resource">
         <pdfaProperty:name>assetId</pdfaProperty:name>
         <pdfaProperty:valueType>Text</pdfaProperty:valueType>
         <pdfaProperty:category>external</pdfaProperty:category>
         <pdfaProperty:description>Asset identifier</pdfaProperty:description>
        </rdf:li>
       </rdf:Seq>
      </pdfaSchema:property>
     </rdf:li>
    </rdf:Bag>
   </pdfaExtension:schemas>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let sub_xmp = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:acme="http://example.org/acme/"
    acme:assetId="IMG-001"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        assert!(
            !validate_xmp_for_pdfa(sub_xmp, PdfALevel::A2b).is_empty(),
            "without main package schema, sub_xmp must fail"
        );
        let inherited_issues =
            validate_xmp_for_pdfa_with_main(sub_xmp, Some(main_xmp), PdfALevel::A2b);
        assert!(
            inherited_issues.is_empty(),
            "sub_xmp inheriting main catalog extension schema must pass: {inherited_issues:?}"
        );
    }

    #[test]
    fn validate_xmp_for_pdfua_checks_clause_5_prefix_part_and_rev() {
        let mut ua1_pkt = XmpPacket::new();
        ua1_pkt.title = Some("Accessible Report".to_owned());
        ua1_pkt.pdfua_part = Some(1);
        assert!(
            validate_xmp_for_pdfua(&ua1_pkt.to_bytes(), PdfUaLevel::Ua1).is_empty(),
            "canonical PDF/UA-1 packet must pass Clause 5"
        );

        let mut ua2_pkt = XmpPacket::new();
        ua2_pkt.title = Some("Accessible Report 2".to_owned());
        ua2_pkt.pdfa_part = Some(4);
        ua2_pkt.pdfa_rev = Some("2020".to_owned());
        ua2_pkt.pdfua_part = Some(2);
        ua2_pkt.pdfua_rev = Some("2024".to_owned());
        let ua2_bytes = ua2_pkt.to_bytes();
        assert!(
            validate_xmp_for_pdfua(&ua2_bytes, PdfUaLevel::Ua2).is_empty(),
            "canonical PDF/A-4 + PDF/UA-2 packet must pass Clause 5"
        );
        assert!(
            validate_xmp_for_pdfa(&ua2_bytes, PdfALevel::A4).is_empty(),
            "canonical PDF/A-4 + PDF/UA-2 packet must pass PDF/A-4 XMP extension validation"
        );

        let wrong_prefix_ua1 = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:ua="http://www.aiim.org/pdfua/ns/id/"
    ua:part="1"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let prefix_issues = validate_xmp_for_pdfua(wrong_prefix_ua1, PdfUaLevel::Ua1);
        assert!(
            prefix_issues
                .iter()
                .any(|i| i.clause == "ISO 14289-1, 5" && i.message.contains("prefix")),
            "wrong pdfuaid prefix must fail ISO 14289-1, 5: {prefix_issues:?}"
        );

        let wrong_prefix_ua2 = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfua="http://www.aiim.org/pdfua/ns/id/">
   <pdfua:part>2</pdfua:part>
   <pdfua:rev>2024</pdfua:rev>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let ua2_prefix_issues = validate_xmp_for_pdfua(wrong_prefix_ua2, PdfUaLevel::Ua2);
        assert!(
            ua2_prefix_issues
                .iter()
                .any(|i| i.clause == "ISO 14289-2, 5" && i.message.contains("prefix")),
            "wrong pdfuaid prefix must fail ISO 14289-2, 5: {ua2_prefix_issues:?}"
        );

        let missing_rev_ua2 = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:pdfuaid="http://www.aiim.org/pdfua/ns/id/"
    pdfuaid:part="2"/>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;
        let rev_issues = validate_xmp_for_pdfua(missing_rev_ua2, PdfUaLevel::Ua2);
        assert!(
            rev_issues
                .iter()
                .any(|i| i.clause == "ISO 14289-2, 5" && i.message.contains("rev")),
            "missing pdfuaid:rev must fail ISO 14289-2, 5: {rev_issues:?}"
        );
    }
}
