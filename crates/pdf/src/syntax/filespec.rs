//! File specifications and embedded files (ISO 32000-2, 7.11).

use std::sync::Arc;

use rupdf_codec::crypto::md5;
use rupdf_codec::{Decoded, encode_flate};

use super::edit::Edit;
use super::file::File;
use super::object::{Dict, Name, ObjRef, Object, Stream, int};
use super::string::{PdfDate, PdfString};
use super::trees::{read_name_tree, write_name_tree};

/// The name entries of a file specification, best first.
const NAME_KEYS: [&str; 5] = ["UF", "F", "Unix", "DOS", "Mac"];

/// The compression level for new attachments, a balance of size and time.
const FLATE_LEVEL: u8 = 6;

/// A reference to a file, which may be embedded in the document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileSpec {
    /// The file name as stored. It may hold path separators, so never use it as a path unchecked.
    pub name: String,
    /// Text about the file.
    pub description: Option<String>,
    /// The media type, such as `text/xml`.
    pub mime_type: Option<String>,
    /// The size stated for the embedded file, which may be wrong.
    pub size: Option<u64>,
    /// When the file was created.
    pub created: Option<PdfDate>,
    /// When the file was last changed.
    pub modified: Option<PdfDate>,
    /// The MD5 digest stated for the embedded file.
    pub checksum: Option<[u8; 16]>,
    /// What the file is to the document, such as `Source` or `Data`.
    pub relationship: Option<Name>,
    stream: Option<Arc<Stream>>,
}

impl FileSpec {
    /// Creates a file specification with the given file name.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Reads a file specification: a dictionary, or a plain string with the name.
    #[must_use]
    pub fn read(file: &File, object: &Object) -> Option<Self> {
        let object = file.resolve(object);
        if let Some(name) = object.as_string() {
            return Some(Self {
                name: name.to_text(),
                ..Self::default()
            });
        }
        let dict = object.as_dict()?;
        let text = |dict: &Dict, key: &str| file.get(dict, key).as_string().map(PdfString::to_text);
        let mut found = Self {
            name: NAME_KEYS
                .iter()
                .find_map(|key| text(dict, key))
                .unwrap_or_default(),
            description: text(dict, "Desc"),
            relationship: file.get(dict, "AFRelationship").as_name().cloned(),
            ..Self::default()
        };
        let embedded = file.get(dict, "EF");
        let stream = embedded.as_dict().and_then(|embedded| {
            NAME_KEYS
                .iter()
                .find_map(|key| match file.get(embedded, key) {
                    Object::Stream(stream) => Some(stream),
                    _ => None,
                })
        });
        if let Some(stream) = &stream {
            let mime_type = file.get(&stream.dict, "Subtype");
            found.mime_type = mime_type.as_name().map(|name| name.to_text().into_owned());
            let params = file.get(&stream.dict, "Params");
            if let Some(params) = params.as_dict() {
                let date = |key| PdfDate::parse(&text(params, key)?);
                found.created = date("CreationDate");
                found.modified = date("ModDate");
                let size = file.get(params, "Size").as_int();
                found.size = size.and_then(|size| u64::try_from(size).ok());
                let checksum = file.get(params, "CheckSum");
                found.checksum = checksum
                    .as_string()
                    .and_then(|sum| <[u8; 16]>::try_from(sum.as_bytes()).ok());
            }
        }
        found.stream = stream;
        Some(found)
    }

    /// Returns whether the file's contents are inside the document.
    #[must_use]
    pub const fn is_embedded(&self) -> bool {
        self.stream.is_some()
    }

    /// Returns the contents of an embedded file.
    #[must_use]
    pub fn data(&self, file: &File) -> Option<Decoded> {
        self.stream.as_ref().map(|stream| file.stream_bytes(stream))
    }

    /// Returns whether `data` has the stated digest, or `None` if none is stated.
    #[must_use]
    pub fn checksum_matches(&self, data: &[u8]) -> Option<bool> {
        self.checksum.map(|checksum| checksum == md5(data))
    }
}

impl File {
    /// Lists the files attached to the document, with the names they are filed under.
    #[must_use]
    pub fn attachments(&self) -> Vec<(String, FileSpec)> {
        read_name_tree(self, &attachment_tree(self))
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_text(), FileSpec::read(self, &value)?)))
            .collect()
    }
}

fn attachment_tree(file: &File) -> Object {
    let names = file.get(&file.root(), "Names");
    names
        .as_dict()
        .map_or(Object::Null, |names| file.get(names, "EmbeddedFiles"))
}

impl Edit {
    /// Embeds `data`, described by `spec`, without attaching it to anything.
    ///
    /// The size and digest are computed; those in `spec` are ignored. Returns the file
    /// specification, for use in an annotation or in `/AF`.
    pub fn embed_file(&mut self, spec: &FileSpec, data: &[u8]) -> ObjRef {
        let mut params = Dict::new();
        params.set("Size", int(data.len()));
        params.set("CheckSum", PdfString::new_hex(md5(data)));
        if let Some(date) = &spec.created {
            params.set("CreationDate", date.to_pdf_string());
        }
        if let Some(date) = &spec.modified {
            params.set("ModDate", date.to_pdf_string());
        }
        let mut dict = Dict::new();
        dict.set("Type", Object::name("EmbeddedFile"));
        if let Some(mime_type) = &spec.mime_type {
            dict.set("Subtype", Object::name(mime_type));
        }
        dict.set("Params", params);
        let packed = encode_flate(data, FLATE_LEVEL);
        let stream = if packed.len() < data.len() {
            dict.set("Filter", Object::name("FlateDecode"));
            Stream::new(dict, packed)
        } else {
            Stream::new(dict, data)
        };
        let stream = self.add(stream);

        let mut embedded = Dict::new();
        embedded.set("F", stream);
        embedded.set("UF", stream);
        let mut dict = Dict::new();
        dict.set("Type", Object::name("Filespec"));
        dict.set("F", PdfString::from_text(&spec.name));
        dict.set("UF", PdfString::from_text(&spec.name));
        dict.set("EF", embedded);
        if let Some(description) = &spec.description {
            dict.set("Desc", PdfString::from_text(description));
        }
        if let Some(relationship) = &spec.relationship {
            dict.set("AFRelationship", relationship.clone());
        }
        self.add(dict)
    }

    /// Embeds `data` and attaches it to the document under `spec.name`, replacing an attachment
    /// of that name.
    pub fn attach_file(&mut self, spec: &FileSpec, data: &[u8]) -> ObjRef {
        let id = self.embed_file(spec, data);
        let mut entries = self.attachment_entries(&spec.name);
        entries.push((PdfString::from_text(&spec.name), id.into()));
        self.set_attachments(entries);
        id
    }

    /// Removes the attachment filed under `name` from `/Names /EmbeddedFiles` and removes any
    /// `/AF` associated-file links referencing the same file specification on the catalog, pages,
    /// or other indirect dictionaries/streams. Returns whether any entry was removed.
    pub fn remove_attachment(&mut self, name: &str) -> bool {
        let snap = self.file().clone();
        let all_entries = read_name_tree(&snap, &attachment_tree(&snap));
        let before = all_entries.len();
        let mut removed_refs: Vec<ObjRef> = Vec::new();
        let mut kept: Vec<(PdfString, Object)> = Vec::with_capacity(before);
        for (key, value) in all_entries {
            if key.to_text() == name {
                if let Some(id) = value.as_reference() {
                    removed_refs.push(id);
                }
            } else {
                kept.push((key, value));
            }
        }
        let mut removed = kept.len() < before;
        if removed {
            self.set_attachments(kept);
        }

        // Also unlink any `/AF` entry matching the removed file specification(s) or name on the
        // catalog, pages, and any other indirect objects so no dangling `/AF` link retains it.
        let matches_af_entry = |file: &File, entry: &Object| -> bool {
            if let Some(id) = entry.as_reference()
                && removed_refs.contains(&id)
            {
                return true;
            }
            FileSpec::read(file, entry).is_some_and(|spec| spec.name == name)
        };

        let cur = self.file().clone();
        if let Object::Array(af) = cur.get(&cur.root(), "AF") {
            let filtered: Vec<Object> = af
                .iter()
                .filter(|entry| !matches_af_entry(&cur, entry))
                .cloned()
                .collect();
            if filtered.len() < af.len() {
                removed = true;
                self.update_root(|root| {
                    if filtered.is_empty() {
                        root.remove("AF");
                    } else {
                        root.set("AF", filtered);
                    }
                });
            }
        }

        let cur = self.file().clone();
        for page_index in 0..cur.page_count() {
            let Ok(page) = cur.page(page_index) else {
                continue;
            };
            let Some(page_id) = page.id() else {
                continue;
            };
            if let Object::Array(af) = cur.get(page.dict(), "AF") {
                let filtered: Vec<Object> = af
                    .iter()
                    .filter(|entry| !matches_af_entry(&cur, entry))
                    .cloned()
                    .collect();
                if filtered.len() < af.len() {
                    removed = true;
                    let _ = self.update_dict(page_id, |dict| {
                        if filtered.is_empty() {
                            dict.remove("AF");
                        } else {
                            dict.set("AF", filtered);
                        }
                    });
                }
            }
        }

        let cur = self.file().clone();
        for id in cur.object_ids() {
            match cur.object(id) {
                Object::Dict(dict) if dict.contains_key("AF") => {
                    if let Object::Array(af) = cur.get(&dict, "AF") {
                        let filtered: Vec<Object> = af
                            .iter()
                            .filter(|entry| !matches_af_entry(&cur, entry))
                            .cloned()
                            .collect();
                        if filtered.len() < af.len() {
                            removed = true;
                            let _ = self.update_dict(id, |d| {
                                if filtered.is_empty() {
                                    d.remove("AF");
                                } else {
                                    d.set("AF", filtered);
                                }
                            });
                        }
                    }
                }
                Object::Stream(stream) if stream.dict.contains_key("AF") => {
                    if let Object::Array(af) = cur.get(&stream.dict, "AF") {
                        let filtered: Vec<Object> = af
                            .iter()
                            .filter(|entry| !matches_af_entry(&cur, entry))
                            .cloned()
                            .collect();
                        if filtered.len() < af.len() {
                            removed = true;
                            let mut updated = Stream::clone(&stream);
                            if filtered.is_empty() {
                                updated.dict.remove("AF");
                            } else {
                                updated.dict.set("AF", filtered);
                            }
                            self.set(id, updated);
                        }
                    }
                }
                _ => {}
            }
        }

        removed
    }

    /// Returns every attachment except the one filed under `name`.
    fn attachment_entries(&self, name: &str) -> Vec<(PdfString, Object)> {
        let mut entries = read_name_tree(self.file(), &attachment_tree(self.file()));
        entries.retain(|(key, _)| key.to_text() != name);
        entries
    }

    fn set_attachments(&mut self, entries: Vec<(PdfString, Object)>) {
        let is_empty = entries.is_empty();
        let tree = write_name_tree(self, entries);
        let names = self.file().get(&self.file().root(), "Names");
        let mut names = names.as_dict().cloned().unwrap_or_default();
        if is_empty {
            names.remove("EmbeddedFiles");
        } else {
            names.set("EmbeddedFiles", tree);
        }
        self.update_root(|root| root.set("Names", names));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_round_trip() {
        let spec = FileSpec {
            name: "r\u{e9}sum\u{e9} \u{4e2d}.txt".into(),
            mime_type: Some("text/plain".into()),
            modified: PdfDate::parse("D:20260102030405Z"),
            relationship: Some(Name::new("Data")),
            ..FileSpec::default()
        };
        let data = b"hello hello hello hello hello hello hello hello";
        let mut edit = Edit::new(&File::empty());
        edit.attach_file(&spec, b"old");
        edit.attach_file(&spec, data);
        let file = edit.commit();
        let found = file.attachments();
        assert_eq!(found.len(), 1);
        let (name, found) = &found[0];
        assert_eq!((name, &found.name), (&spec.name, &spec.name));
        assert_eq!(found.mime_type, spec.mime_type);
        assert_eq!(found.modified, spec.modified);
        assert_eq!(found.size, Some(47));
        let read = found.data(&file).expect("embedded").data;
        assert_eq!(read, data);
        assert_eq!(found.checksum_matches(&read), Some(true));
        assert_eq!(found.checksum_matches(b"other"), Some(false));

        let mut edit = Edit::new(&file);
        assert!(!edit.remove_attachment("nothing"));
        assert!(edit.remove_attachment(&spec.name));
        assert!(edit.commit().attachments().is_empty());
    }

    #[test]
    fn a_plain_string_names_a_file() {
        let object = Object::String(PdfString::new("a.pdf"));
        let found = FileSpec::read(&File::empty(), &object).expect("a name");
        assert_eq!(found.name, "a.pdf");
        assert!(!found.is_embedded());
        assert!(FileSpec::read(&File::empty(), &Object::Null).is_none());
    }

    #[test]
    fn remove_attachment_also_unlinks_catalog_and_page_af() {
        let mut edit = Edit::new(&File::empty());
        edit.insert_page(0, Dict::new()).expect("page");
        let spec = FileSpec::new("secret.txt");
        let spec_ref = edit.attach_file(&spec, b"TOPSECRET");
        let page_id = edit.file().page(0).expect("page 0").id().expect("page id");
        edit.update_root(|root| root.set("AF", vec![Object::Reference(spec_ref)]));
        edit.update_dict(page_id, |d| d.set("AF", vec![Object::Reference(spec_ref)]))
            .expect("page AF");
        let file = edit.commit();

        let mut remove_edit = Edit::new(&file);
        assert!(remove_edit.remove_attachment("secret.txt"));
        let cleaned = remove_edit.commit();
        assert!(cleaned.attachments().is_empty());
        assert!(cleaned.get(&cleaned.root(), "AF").is_null());
        assert!(
            cleaned
                .get(cleaned.page(0).expect("p0").dict(), "AF")
                .is_null()
        );
    }
}
