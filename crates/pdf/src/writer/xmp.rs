//! Reading, modifying, and writing XMP metadata packets (ISO 16684-1, ISO 19005, ISO 14289).

use std::collections::{BTreeMap, HashMap, HashSet};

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
        let stripped = strip_xpacket_wrapper(bytes);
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
            (Some(1), Some("B" | "A")) => Some(PdfALevel::A1b),
            (Some(2), Some("B")) => Some(PdfALevel::A2b),
            (Some(2), Some("U" | "A")) => Some(PdfALevel::A2u),
            (Some(3), Some("B" | "U" | "A")) => Some(PdfALevel::A3b),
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
            write_pdfua_extension_schema(&mut out, self.pdfua_rev.is_some());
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
    }
    if let Some(day_str) = date_segments.get(2) {
        if day_str.len() != 2 || !day_str.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let Ok(day) = day_str.parse::<u8>() else {
            return false;
        };
        if !(1..=31).contains(&day) {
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
        if !zone_str.is_empty() && zone_str != "Z" {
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
pub(super) struct XmpValidationIssue {
    pub(super) clause: &'static str,
    pub(super) message: String,
}

/// Validates a raw XMP packet stream against PDF/A schema, extension-declaration, packet-wrapper,
/// and RDF value-type rules (ISO 19005-1 6.7, ISO 19005-2 6.6, ISO 19005-4 6.7).
#[must_use]
pub(super) fn validate_xmp_for_pdfa(raw_bytes: &[u8], pdf_a: PdfALevel) -> Vec<XmpValidationIssue> {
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

    // Decode UTF-8 or UTF-16 (with BOM) into UTF-8 text.
    let decoded_utf8: String = if let Some(rest) = raw_bytes.strip_prefix(&[0xFE, 0xFF]) {
        if !rest.len().is_multiple_of(2) {
            issues.push(XmpValidationIssue {
                clause: clause_packet,
                message: "XMP packet has truncated UTF-16BE encoding".to_owned(),
            });
            return issues;
        }
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes)
            .collect();
        match String::from_utf16(&units) {
            Ok(s) => s,
            Err(_) => {
                issues.push(XmpValidationIssue {
                    clause: clause_packet,
                    message: "XMP packet contains invalid UTF-16BE code units".to_owned(),
                });
                return issues;
            }
        }
    } else if let Some(rest) = raw_bytes.strip_prefix(&[0xFF, 0xFE]) {
        if !rest.len().is_multiple_of(2) {
            issues.push(XmpValidationIssue {
                clause: clause_packet,
                message: "XMP packet has truncated UTF-16LE encoding".to_owned(),
            });
            return issues;
        }
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect();
        match String::from_utf16(&units) {
            Ok(s) => s,
            Err(_) => {
                issues.push(XmpValidationIssue {
                    clause: clause_packet,
                    message: "XMP packet contains invalid UTF-16LE code units".to_owned(),
                });
                return issues;
            }
        }
    } else {
        let slice = raw_bytes
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(raw_bytes);
        match std::str::from_utf8(slice) {
            Ok(s) => s.to_owned(),
            Err(_) => {
                issues.push(XmpValidationIssue {
                    clause: clause_packet,
                    message: "XMP packet is not valid UTF-8 or UTF-16".to_owned(),
                });
                return issues;
            }
        }
    };

    // Inspect <?xpacket ...?> header and trailer processing instructions.
    validate_xpacket_instructions(&decoded_utf8, clause_packet, &mut issues);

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

    // Collect top-level rdf:Description elements directly under rdf:RDF.
    let mut descriptions: Vec<Node<'_>> = Vec::new();
    for rdf in &rdf_roots {
        for child in rdf.elements() {
            if child.local_name() == "Description" && child.namespace() == Some(NS_RDF) {
                descriptions.push(child);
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

    // Pass 1: parse and validate pdfaExtension:schemas declarations across all descriptions.
    let mut declared_extensions: HashMap<String, HashSet<String>> = HashMap::new();
    for &desc in &descriptions {
        for child in desc.elements() {
            if child.namespace() == Some(NS_PDFA_EXTENSION) && child.local_name() == "schemas" {
                collect_pdfa_extension_schemas(
                    child,
                    clause_schema,
                    &mut declared_extensions,
                    &mut issues,
                );
            }
        }
    }

    // Pass 2: validate every top-level property (attributes and child elements) on each
    // rdf:Description against predefined PDF/A schemas, declared extensions, and value types.
    for &desc in &descriptions {
        for attr in desc.attributes() {
            let name = attr.name();
            if name == "xmlns" || name.starts_with("xmlns:") {
                continue;
            }
            let ns = attr.namespace().unwrap_or("");
            let local = attr.local_name();
            if (ns == NS_RDF && matches!(local, "about" | "ID" | "nodeID")) || ns == NS_XML {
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
                &mut issues,
            );
        }
    }

    issues
}

fn validate_xpacket_instructions(
    text: &str,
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

fn collect_pdfa_extension_schemas(
    schemas_node: Node<'_>,
    clause: &'static str,
    declared: &mut HashMap<String, HashSet<String>>,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let Some(bag) = schemas_node
        .elements()
        .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Bag")
    else {
        issues.push(XmpValidationIssue {
            clause,
            message: "pdfaExtension:schemas must contain an rdf:Bag".to_owned(),
        });
        return;
    };

    for li in bag
        .elements()
        .filter(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "li")
    {
        // Schema fields may sit directly on rdf:li or inside a single child rdf:Description.
        let container = li
            .elements()
            .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
            .unwrap_or(li);

        let ns_uri = xmp_field_text(container, NS_PDFA_SCHEMA, "namespaceURI");
        let prefix = xmp_field_text(container, NS_PDFA_SCHEMA, "prefix");
        let schema_name = xmp_field_text(container, NS_PDFA_SCHEMA, "schema");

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
        let entry = declared.entry(ns_uri).or_default();

        // Parse pdfaSchema:property sequence.
        if let Some(prop_node) = container
            .elements()
            .find(|n| n.namespace() == Some(NS_PDFA_SCHEMA) && n.local_name() == "property")
            && let Some(seq) = prop_node
                .elements()
                .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Seq")
        {
            for prop_li in seq
                .elements()
                .filter(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "li")
            {
                let pnode = prop_li
                    .elements()
                    .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
                    .unwrap_or(prop_li);
                let pname = xmp_field_text(pnode, NS_PDFA_PROPERTY, "name");
                let ptype = xmp_field_text(pnode, NS_PDFA_PROPERTY, "valueType");
                let pcat = xmp_field_text(pnode, NS_PDFA_PROPERTY, "category");
                let pdesc = xmp_field_text(pnode, NS_PDFA_PROPERTY, "description");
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
                if let Some(name) = pname
                    && !name.is_empty()
                {
                    entry.insert(name);
                }
            }
        }

        // Validate optional pdfaSchema:valueType entries.
        if let Some(vt_node) = container
            .elements()
            .find(|n| n.namespace() == Some(NS_PDFA_SCHEMA) && n.local_name() == "valueType")
            && let Some(seq) = vt_node
                .elements()
                .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Seq")
        {
            for vt_li in seq
                .elements()
                .filter(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "li")
            {
                let vnode = vt_li
                    .elements()
                    .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Description")
                    .unwrap_or(vt_li);
                if xmp_field_text(vnode, NS_PDFA_TYPE, "type")
                    .as_deref()
                    .is_none_or(str::is_empty)
                    || xmp_field_text(vnode, NS_PDFA_TYPE, "namespaceURI")
                        .as_deref()
                        .is_none_or(str::is_empty)
                    || xmp_field_text(vnode, NS_PDFA_TYPE, "prefix")
                        .as_deref()
                        .is_none_or(str::is_empty)
                    || xmp_field_text(vnode, NS_PDFA_TYPE, "description")
                        .as_deref()
                        .is_none_or(str::is_empty)
                {
                    issues.push(XmpValidationIssue {
                        clause,
                        message: "pdfaType valueType declaration is missing required type, namespaceURI, prefix, or description".to_owned(),
                    });
                }
                if let Some(field_node) = vnode
                    .elements()
                    .find(|n| n.namespace() == Some(NS_PDFA_TYPE) && n.local_name() == "field")
                    && let Some(fseq) = field_node
                        .elements()
                        .find(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "Seq")
                {
                    for fli in fseq
                        .elements()
                        .filter(|n| n.namespace() == Some(NS_RDF) && n.local_name() == "li")
                    {
                        let fnode = fli
                            .elements()
                            .find(|n| {
                                n.namespace() == Some(NS_RDF) && n.local_name() == "Description"
                            })
                            .unwrap_or(fli);
                        if xmp_field_text(fnode, NS_PDFA_FIELD, "name")
                            .as_deref()
                            .is_none_or(str::is_empty)
                            || xmp_field_text(fnode, NS_PDFA_FIELD, "valueType")
                                .as_deref()
                                .is_none_or(str::is_empty)
                            || xmp_field_text(fnode, NS_PDFA_FIELD, "description")
                                .as_deref()
                                .is_none_or(str::is_empty)
                        {
                            issues.push(XmpValidationIssue {
                                clause,
                                message: "pdfaField declaration is missing required name, valueType, or description".to_owned(),
                            });
                        }
                    }
                }
            }
        }
    }
}

fn xmp_field_text(node: Node<'_>, ns: &str, local: &str) -> Option<String> {
    if let Some(attr) = node.attr_ns(ns, local) {
        let trimmed = attr.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    node.elements()
        .find(|n| n.namespace() == Some(ns) && n.local_name() == local)
        .map(|el| el.text().trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[expect(
    clippy::too_many_arguments,
    reason = "XMP property validator threads namespace/name/value/element plus PDF/A part, clause, declared extensions, and issues"
)]
fn validate_xmp_property(
    ns: &str,
    prefix: &str,
    local: &str,
    attr_value: Option<&str>,
    element: Option<Node<'_>>,
    part: u8,
    clause_schema: &'static str,
    declared: &HashMap<String, HashSet<String>>,
    issues: &mut Vec<XmpValidationIssue>,
) {
    let is_declared = declared.get(ns).is_some_and(|props| props.contains(local));
    let is_predefined = is_predefined_xmp_property(ns, local, part);
    if !is_predefined && !is_declared {
        let display = if prefix.is_empty() {
            local.to_owned()
        } else {
            format!("{prefix}:{local}")
        };
        issues.push(XmpValidationIssue {
            clause: clause_schema,
            message: format!(
                "XMP property '{display}' (namespace '{ns}') is neither predefined for PDF/A-{part} nor declared in pdfaExtension:schemas"
            ),
        });
        return;
    }

    // Validate RDF container types for core Dublin Core properties.
    if ns == NS_DC {
        let expected_container = match local {
            "title" | "description" | "rights" => Some("Alt"),
            "creator" | "date" => Some("Seq"),
            "subject" | "language" | "contributor" | "publisher" | "relation" | "type" => {
                Some("Bag")
            }
            _ => None,
        };
        if let Some(expected) = expected_container {
            let has_container = element.is_some_and(|el| {
                el.elements()
                    .any(|c| c.namespace() == Some(NS_RDF) && c.local_name() == expected)
            });
            if !has_container {
                issues.push(XmpValidationIssue {
                    clause: clause_schema,
                    message: format!(
                        "XMP property 'dc:{local}' must use an rdf:{expected} container"
                    ),
                });
            }
        }
    }

    // Validate scalar ISO 8601 date values on xmp date properties.
    if ns == NS_XMP && matches!(local, "CreateDate" | "ModifyDate" | "MetadataDate") {
        let text = attr_value
            .map(str::to_owned)
            .or_else(|| element.map(|el| el.text()));
        if let Some(val) = text
            && !val.trim().is_empty()
            && !is_valid_iso8601_xmp_date(&val)
        {
            issues.push(XmpValidationIssue {
                clause: clause_schema,
                message: format!(
                    "XMP property 'xmp:{local}' has invalid ISO 8601 date '{}'",
                    val.trim()
                ),
            });
        }
    }

    // Validate pdf:Trapped closed choice (True | False | Unknown).
    if ns == NS_PDF && local == "Trapped" {
        let text = attr_value
            .map(str::to_owned)
            .or_else(|| element.map(|el| el.text()));
        if let Some(val) = text {
            let trimmed = val.trim();
            if !matches!(trimmed, "True" | "False" | "Unknown") {
                issues.push(XmpValidationIssue {
                    clause: clause_schema,
                    message: format!(
                        "XMP property 'pdf:Trapped' must be True, False, or Unknown, found '{trimmed}'"
                    ),
                });
            }
        }
    }

    // Validate pdfaid:part integer type.
    if ns == NS_PDFA_ID && local == "part" {
        let text = attr_value
            .map(str::to_owned)
            .or_else(|| element.map(|el| el.text()));
        if let Some(val) = text
            && val.trim().parse::<u8>().is_err()
        {
            issues.push(XmpValidationIssue {
                clause: clause_schema,
                message: format!(
                    "XMP property 'pdfaid:part' must be an integer, found '{}'",
                    val.trim()
                ),
            });
        }
    }
}

/// Returns whether `(namespace_uri, local_name)` is a predefined XMP schema property for
/// PDF/A `part` (`1` = XMP 2004; `2..=4` = XMP 2005 / ISO 16684-1).
fn is_predefined_xmp_property(ns: &str, local: &str, part: u8) -> bool {
    match ns {
        NS_DC => matches!(
            local,
            "contributor"
                | "coverage"
                | "creator"
                | "date"
                | "description"
                | "format"
                | "identifier"
                | "language"
                | "publisher"
                | "relation"
                | "rights"
                | "source"
                | "subject"
                | "title"
                | "type"
        ),
        NS_XMP => {
            matches!(
                local,
                "Advisory"
                    | "BaseURL"
                    | "CreateDate"
                    | "CreatorTool"
                    | "Identifier"
                    | "MetadataDate"
                    | "ModifyDate"
                    | "Nickname"
                    | "Thumbnails"
            ) || (part >= 2 && matches!(local, "Label" | "Rating"))
        }
        NS_XMP_RIGHTS => matches!(
            local,
            "Certificate" | "Marked" | "Owner" | "UsageTerms" | "WebStatement"
        ),
        NS_XMP_MM => {
            matches!(
                local,
                "DerivedFrom"
                    | "DocumentID"
                    | "History"
                    | "ManagedFrom"
                    | "Manager"
                    | "ManageTo"
                    | "ManageUI"
                    | "ManagerVariant"
                    | "RenditionClass"
                    | "RenditionParams"
                    | "VersionID"
                    | "Versions"
                    | "LastURL"
                    | "RenditionOf"
                    | "SaveID"
            ) || (part >= 2
                && matches!(
                    local,
                    "InstanceID" | "OriginalDocumentID" | "Ingredients" | "Pantry"
                ))
        }
        NS_XMP_BJ => local == "JobRef",
        NS_XMP_TPG => {
            matches!(
                local,
                "MaxPageSize" | "NPages" | "Fonts" | "Colorants" | "PlateNames"
            ) || (part >= 2
                && matches!(
                    local,
                    "HasVisibleOverprint" | "HasVisibleTransparency" | "SwatchGroups"
                ))
        }
        NS_PDF => {
            matches!(local, "Keywords" | "PDFVersion" | "Producer")
                || (part >= 2 && local == "Trapped")
        }
        NS_PDFA_ID => match part {
            1 => matches!(local, "part" | "conformance" | "amd"),
            2 | 3 => matches!(local, "part" | "conformance" | "amd" | "corr"),
            4 => matches!(local, "part" | "conformance" | "rev"),
            _ => false,
        },
        NS_PHOTOSHOP => {
            matches!(
                local,
                "AuthorsPosition"
                    | "CaptionWriter"
                    | "Category"
                    | "City"
                    | "Country"
                    | "Credit"
                    | "DateCreated"
                    | "Headline"
                    | "Instructions"
                    | "Source"
                    | "State"
                    | "SupplementalCategories"
                    | "TransmissionReference"
                    | "Urgency"
            ) || (part >= 2
                && matches!(
                    local,
                    "ColorMode"
                        | "DocumentAncestors"
                        | "History"
                        | "ICCProfile"
                        | "LegacyIPTCDigest"
                        | "SidecarForExtension"
                        | "TextLayers"
                ))
        }
        NS_TIFF => matches!(
            local,
            "ImageWidth"
                | "ImageLength"
                | "BitsPerSample"
                | "Compression"
                | "PhotometricInterpretation"
                | "Orientation"
                | "SamplesPerPixel"
                | "PlanarConfiguration"
                | "YCbCrSubSampling"
                | "YCbCrPositioning"
                | "XResolution"
                | "YResolution"
                | "ResolutionUnit"
                | "TransferFunction"
                | "WhitePoint"
                | "PrimaryChromaticities"
                | "YCbCrCoefficients"
                | "ReferenceBlackWhite"
                | "DateTime"
                | "ImageDescription"
                | "Make"
                | "Model"
                | "Software"
                | "Artist"
                | "Copyright"
                | "NativeDigest"
        ),
        NS_EXIF => matches!(
            local,
            "ExifVersion"
                | "FlashpixVersion"
                | "ColorSpace"
                | "ComponentsConfiguration"
                | "CompressedBitsPerPixel"
                | "PixelXDimension"
                | "PixelYDimension"
                | "UserComment"
                | "RelatedSoundFile"
                | "DateTimeOriginal"
                | "DateTimeDigitized"
                | "ExposureTime"
                | "FNumber"
                | "ExposureProgram"
                | "SpectralSensitivity"
                | "ISOSpeedRatings"
                | "OECF"
                | "ShutterSpeedValue"
                | "ApertureValue"
                | "BrightnessValue"
                | "ExposureBiasValue"
                | "MaxApertureValue"
                | "SubjectDistance"
                | "MeteringMode"
                | "LightSource"
                | "Flash"
                | "FocalLength"
                | "SubjectArea"
                | "FlashEnergy"
                | "SpatialFrequencyResponse"
                | "FocalPlaneXResolution"
                | "FocalPlaneYResolution"
                | "FocalPlaneResolutionUnit"
                | "SubjectLocation"
                | "ExposureIndex"
                | "SensingMethod"
                | "FileSource"
                | "SceneType"
                | "CFAPattern"
                | "CustomRendered"
                | "ExposureMode"
                | "WhiteBalance"
                | "DigitalZoomRatio"
                | "FocalLengthIn35mmFilm"
                | "SceneCaptureType"
                | "GainControl"
                | "Contrast"
                | "Saturation"
                | "Sharpness"
                | "DeviceSettingDescription"
                | "SubjectDistanceRange"
                | "ImageUniqueID"
                | "GPSVersionID"
                | "GPSLatitude"
                | "GPSLongitude"
                | "GPSAltitudeRef"
                | "GPSAltitude"
                | "GPSTimeStamp"
                | "GPSSatellites"
                | "GPSStatus"
                | "GPSMeasureMode"
                | "GPSDOP"
                | "GPSSpeedRef"
                | "GPSSpeed"
                | "GPSTrackRef"
                | "GPSTrack"
                | "GPSImgDirectionRef"
                | "GPSImgDirection"
                | "GPSMapDatum"
                | "GPSDestLatitude"
                | "GPSDestLongitude"
                | "GPSDestBearingRef"
                | "GPSDestBearing"
                | "GPSDestDistanceRef"
                | "GPSDestDistance"
                | "GPSProcessingMethod"
                | "GPSAreaInformation"
                | "GPSDifferential"
                | "NativeDigest"
        ),
        NS_XMP_DM => matches!(
            local,
            "projectRef"
                | "videoFrameRate"
                | "videoFrameSize"
                | "videoPixelAspectRatio"
                | "videoPixelDepth"
                | "videoColorSpace"
                | "videoAlphaMode"
                | "videoAlphaPremultipleColor"
                | "videoAlphaUnityIsTransparent"
                | "videoCompressor"
                | "videoFieldOrder"
                | "pullDown"
                | "audioSampleRate"
                | "audioSampleType"
                | "audioChannelType"
                | "audioCompressor"
                | "speakerPlacement"
                | "fileDataRate"
                | "tapeName"
                | "altTapeName"
                | "startTimecode"
                | "altTimecode"
                | "duration"
                | "scene"
                | "shotName"
                | "shotDate"
                | "shotLocation"
                | "logComment"
                | "markers"
                | "contributedMedia"
                | "absPeakAudioFilePath"
                | "relativePeakAudioFilePath"
                | "videoModDate"
                | "audioModDate"
                | "metadataModDate"
                | "artist"
                | "album"
                | "trackNumber"
                | "genre"
                | "copyright"
                | "releaseDate"
                | "composer"
                | "engineer"
                | "tempo"
                | "instrument"
                | "introTime"
                | "outCue"
                | "relativeTimestamp"
                | "loop"
                | "numberOfBeats"
                | "key"
                | "stretchMode"
                | "timeScaleParams"
                | "resampleParams"
                | "beatSpliceParams"
                | "timeSignature"
                | "scaleType"
        ),
        NS_EXIF_AUX if part >= 2 => matches!(
            local,
            "Lens"
                | "SerialNumber"
                | "LensInfo"
                | "ImageNumber"
                | "FlashCompensation"
                | "OwnerName"
                | "Firmware"
        ),
        NS_CRS if part >= 2 => !local.is_empty(),
        NS_XMP_IDQ if part >= 2 => local == "Scheme",
        _ => false,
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

fn write_pdfua_extension_schema(out: &mut String, include_rev: bool) {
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
    if include_rev {
        out.push_str(
            "       <rdf:li rdf:parseType=\"Resource\">\n\
             \x20       <pdfaProperty:name>rev</pdfaProperty:name>\n\
             \x20       <pdfaProperty:valueType>Text</pdfaProperty:valueType>\n\
             \x20       <pdfaProperty:category>internal</pdfaProperty:category>\n\
             \x20       <pdfaProperty:description>Revision year of ISO 14289</pdfaProperty:description>\n\
             \x20      </rdf:li>\n",
        );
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
}
