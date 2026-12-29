//! Fonts installed on the computer, discovered lazily and cached on disk.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::UNIX_EPOCH;

use fontique::{
    Attributes, Collection, CollectionOptions, FallbackKey, FontStyle, FontWeight, FontWidth,
    GenericFamily, QueryFamily, QueryStatus, SourceCache,
};
use read_fonts::model::attribute::Style;
use read_fonts::model::{Blob, Font as ModelFont};
use read_fonts::types::NameId;

use crate::Font;
use crate::library::{FallbackQuery, HanForm, is_cjk, normalized};
use crate::sfnt::{self, SharedSlice};

/// Cache file magic header; bump when the on-disk record format changes.
const CACHE_HEADER: &str = "RUPDF-FONT-INDEX-V1";
/// Maximum recursion depth when walking host font directories.
const MAX_SCAN_DEPTH: usize = 6;
/// Maximum number of font files indexed during a cold scan.
const MAX_SCAN_FILES: usize = 8_192;
/// Maximum faces inspected inside one `TrueType`/`OpenType` font collection.
const MAX_COLLECTION_FACES: u32 = 64;

/// A font file, the font in it, and the variation settings applied, with values as bits.
type LoadedKey = (u64, u32, Vec<([u8; 4], u32)>);

/// Lightweight entry describing one face discovered in a host font directory.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexedFace {
    path: PathBuf,
    index: u32,
    weight: u16,
    italic: bool,
}

/// Process-wide validated host font family index.
#[derive(Debug, Default)]
struct DiskFontIndex {
    /// Normalized family/PostScript names mapped to candidate faces on disk.
    families: HashMap<String, Vec<IndexedFace>>,
    /// `true` when at least one host font directory existed and was scanned or loaded from cache.
    scanned: bool,
}

impl DiskFontIndex {
    fn shared() -> &'static Arc<Self> {
        static INDEX: OnceLock<Arc<DiskFontIndex>> = OnceLock::new();
        INDEX.get_or_init(|| Arc::new(Self::load_or_build()))
    }

    fn load_or_build() -> Self {
        let roots = system_font_dirs();
        if roots.is_empty() {
            return Self::default();
        }
        let (stamp, dirs) = compute_dirs_stamp(&roots);
        if dirs.is_empty() {
            return Self::default();
        }
        let cache_path = cache_file_path();
        if let Some(path) = cache_path.as_deref()
            && let Some(cached) = read_cache_file(path, stamp)
        {
            return cached;
        }
        let built = scan_font_dirs(&dirs);
        if let Some(path) = cache_path.as_deref() {
            let _ = write_cache_file(path, stamp, &built);
        }
        built
    }

    fn pick(&self, names: &[&str], query: &FallbackQuery) -> Option<&IndexedFace> {
        let mut best: Option<(u32, &IndexedFace)> = None;
        for name in names {
            let key = normalized(name);
            let plain = ["psmt", "mt", "ps"]
                .iter()
                .find_map(|suffix| key.strip_suffix(suffix));
            let faces = self
                .families
                .get(&key)
                .or_else(|| self.families.get(plain?));
            let Some(faces) = faces else {
                continue;
            };
            for face in faces {
                let score = u32::from(face.weight.abs_diff(query.weight))
                    + u32::from(face.italic != query.italic) * 2000;
                if best.is_none_or(|(best_score, _)| score < best_score) {
                    best = Some((score, face));
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|(_, face)| face)
    }
}

/// Lazily initialized `fontique` state, only constructed when script/character fallback or a
/// non-standard fontconfig setup genuinely requires it.
struct FontiqueState {
    collection: Collection,
    sources: SourceCache,
    /// Family names by their letters and digits, because PDF names have no spaces.
    families: HashMap<String, String>,
    /// Fonts by origin, so that the same one is not loaded twice.
    loaded: HashMap<LoadedKey, Option<Font>>,
}

impl FontiqueState {
    fn new() -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let families = collection
            .family_names()
            .map(|name| (normalized(name), name.to_owned()))
            .collect();
        Self {
            collection,
            sources: SourceCache::default(),
            families,
            loaded: HashMap::new(),
        }
    }
}

pub(crate) struct SystemFonts {
    /// Lazily initialized `fontique` collection (never built until needed).
    fontique: Option<FontiqueState>,
    /// Fonts loaded directly from disk paths via [`DiskFontIndex`].
    loaded_files: HashMap<(PathBuf, u32), Option<Font>>,
}

impl SystemFonts {
    /// Creates a lazy handle without touching the host filesystem or `fontique`.
    pub(crate) fn new() -> Self {
        Self {
            fontique: None,
            loaded_files: HashMap::new(),
        }
    }

    fn fontique_mut(&mut self) -> &mut FontiqueState {
        self.fontique.get_or_insert_with(FontiqueState::new)
    }

    /// Returns a font of the first of these families that is installed.
    pub(crate) fn by_family(&mut self, names: &[&str], query: &FallbackQuery) -> Option<Font> {
        let index = DiskFontIndex::shared();
        if index.scanned {
            if let Some(face) = index.pick(names, query) {
                let key = (face.path.clone(), face.index);
                let font = self.loaded_files.entry(key).or_insert_with(|| {
                    let bytes = fs::read(&face.path).ok()?;
                    Font::from_bytes(Arc::from(bytes), face.index).ok()
                });
                if let Some(font) = font {
                    return Some(font.clone());
                }
            }
            if !index.families.is_empty() {
                // Validated host index already covers the standard font directories; avoid a full
                // `fontique` rescan on missing families.
                return None;
            }
        }
        let state = self.fontique_mut();
        let name = names.iter().find_map(|name| {
            let key = normalized(name);
            let plain = ["psmt", "mt", "ps"]
                .iter()
                .find_map(|suffix| key.strip_suffix(suffix));
            state
                .families
                .get(&key)
                .or_else(|| state.families.get(plain?))
        })?;
        let name = name.clone();
        self.search(&[QueryFamily::Named(&name)], None, query, None)
    }

    /// Returns a font that has a glyph for `character`.
    pub(crate) fn for_char(
        &mut self,
        character: char,
        script: Option<[u8; 4]>,
        query: &FallbackQuery,
    ) -> Option<Font> {
        let language = query.language.as_deref();
        let key = if is_cjk(character) {
            let form = HanForm::new(query.script.or(script), language);
            let script = script.unwrap_or(*b"Hani");
            FallbackKey::from((script, form.language()))
        } else {
            let primary = language.and_then(|language| language.split(['-', '_']).next());
            FallbackKey::from((script.unwrap_or(*b"Zyyy"), primary.unwrap_or("und")))
        };
        // The fallback of the script comes first, then families that cover signs and pictures.
        self.search(&[], Some(key), query, Some(character))
            .or_else(|| {
                let text = if query.monospace {
                    GenericFamily::Monospace
                } else if query.serif {
                    GenericFamily::Serif
                } else {
                    GenericFamily::SansSerif
                };
                let families = [
                    QueryFamily::Generic(text),
                    QueryFamily::Generic(GenericFamily::SystemUi),
                    QueryFamily::Named("Segoe UI Symbol"),
                    QueryFamily::Named("Apple Symbols"),
                    QueryFamily::Named("Noto Sans Symbols"),
                    QueryFamily::Named("Noto Sans Symbols 2"),
                    QueryFamily::Generic(GenericFamily::Math),
                    QueryFamily::Generic(GenericFamily::Emoji),
                ];
                self.search(&families, None, query, Some(character))
            })
    }

    fn search(
        &mut self,
        families: &[QueryFamily<'_>],
        fallback: Option<FallbackKey>,
        query: &FallbackQuery,
        character: Option<char>,
    ) -> Option<Font> {
        let style = if query.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        let state = self.fontique_mut();
        let loaded = &mut state.loaded;
        let mut search = state.collection.query(&mut state.sources);
        search.set_attributes(Attributes::new(
            FontWidth::NORMAL,
            style,
            FontWeight::new(f32::from(query.weight)),
        ));
        search.set_families(families.iter().copied());
        if let Some(key) = fallback {
            search.set_fallbacks(key);
        }
        let mut found = None;
        search.matches_with(|candidate| {
            // This check needs no copy of the file, which can be large.
            let covers = |character: char| {
                let charmap = candidate.charmap();
                charmap.is_some_and(|map| map.map(character).is_some_and(|glyph| glyph != 0))
            };
            if !character.is_none_or(covers) {
                return QueryStatus::Continue;
            }
            let settings: Vec<([u8; 4], f32)> = candidate
                .synthesis
                .variation_settings()
                .iter()
                .map(|(tag, value)| (tag.to_be_bytes(), *value))
                .collect();
            let bits = settings.iter().map(|(tag, value)| (*tag, value.to_bits()));
            let key = (candidate.blob.id(), candidate.index, bits.collect());
            let font = loaded.entry(key).or_insert_with(|| {
                // shortcut: a collection is copied once for each of its fonts that is used; share
                // the bytes by file if memory use matters.
                let bytes: Arc<[u8]> = candidate.blob.data().into();
                let font = Font::from_bytes(bytes, candidate.index).ok()?;
                Some(font.with_variations(&settings))
            });
            // Both parsers have to agree that the glyph exists.
            let usable = font.as_ref().filter(|font| {
                character.is_none_or(|character| font.glyph_for_char(character).is_some())
            });
            match usable {
                Some(font) => {
                    found = Some(font.clone());
                    QueryStatus::Stop
                }
                None => QueryStatus::Continue,
            }
        });
        found
    }
}

/// Returns standard OS font directories that exist on this machine.
#[cfg(target_arch = "wasm32")]
fn system_font_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// Returns standard OS font directories that exist on this machine.
#[cfg(not(target_arch = "wasm32"))]
fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            dirs.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(
                PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library").join("Fonts"));
        }
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            dirs.push(PathBuf::from(xdg).join("fonts"));
        } else if let Some(home) = std::env::var_os("HOME") {
            dirs.push(
                PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("fonts"),
            );
        }
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".fonts"));
        }
    }
    dirs.retain(|dir| dir.is_dir());
    dirs
}

/// Returns the user cache path for the discovered host font index.
#[cfg(target_arch = "wasm32")]
fn cache_file_path() -> Option<PathBuf> {
    None
}

/// Returns the user cache path for the discovered host font index.
#[cfg(not(target_arch = "wasm32"))]
fn cache_file_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|dir| PathBuf::from(dir).join("rupdf").join("font-index-v1.tsv"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("rupdf")
                .join("font-index-v1.tsv")
        })
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .map(|base| base.join("rupdf").join("font-index-v1.tsv"))
    }
}

/// Walks subdirectories of `roots` (without following symlinks) and hashes all directory paths
/// and modification timestamps so the disk cache invalidates when fonts are added or removed.
fn compute_dirs_stamp(roots: &[PathBuf]) -> (u64, Vec<PathBuf>) {
    let mut dirs = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().cloned().map(|p| (p, 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        dirs.push(dir.clone());
        if depth >= MAX_SCAN_DEPTH {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                stack.push((path, depth + 1));
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mix = |hash: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *hash ^= u64::from(b);
            *hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    for dir in &dirs {
        mix(&mut hash, dir.to_string_lossy().as_bytes());
        mix(&mut hash, b"\0");
        if let Ok(meta) = fs::metadata(dir)
            && let Ok(modified) = meta.modified()
            && let Ok(dur) = modified.duration_since(UNIX_EPOCH)
        {
            mix(&mut hash, &dur.as_secs().to_le_bytes());
            mix(&mut hash, &dur.subsec_nanos().to_le_bytes());
        }
    }
    (hash, dirs)
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("ttf")
                || ext.eq_ignore_ascii_case("otf")
                || ext.eq_ignore_ascii_case("ttc")
                || ext.eq_ignore_ascii_case("otc")
        })
}

fn scan_font_dirs(dirs: &[PathBuf]) -> DiskFontIndex {
    let mut families: HashMap<String, Vec<IndexedFace>> = HashMap::new();
    let mut files_seen = 0_usize;
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if files_seen >= MAX_SCAN_FILES {
                break;
            }
            let path = entry.path();
            if !is_font_file(&path) {
                continue;
            }
            files_seen += 1;
            index_font_file(&path, &mut families);
        }
    }
    DiskFontIndex {
        families,
        scanned: true,
    }
}

fn index_font_file(path: &Path, families: &mut HashMap<String, Vec<IndexedFace>>) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let count = if bytes.get(..4) == Some(b"ttcf") {
        sfnt::u32_at(&bytes, 8)
            .unwrap_or(0)
            .min(MAX_COLLECTION_FACES)
    } else {
        1
    };
    let data: Arc<[u8]> = Arc::from(bytes);
    let blob = Blob::from(SharedSlice::new(Arc::clone(&data), 0..data.len()));
    for index in 0..count {
        let Some(model) = ModelFont::new(blob.clone(), index) else {
            break;
        };
        let find_name = |id| {
            let name = model.names().get(id)?.english_or_first()?;
            let text = name.name().to_string().replace('\0', "");
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let attrs = model.default_attributes();
        let weight = attrs.weight.value().round().clamp(1.0, 1000.0) as u16;
        let italic = attrs.style != Style::Normal;
        let face = IndexedFace {
            path: path.to_path_buf(),
            index,
            weight,
            italic,
        };
        for raw_name in [
            find_name(NameId::TYPOGRAPHIC_FAMILY_NAME),
            find_name(NameId::FAMILY_NAME),
            find_name(NameId::POSTSCRIPT_NAME),
        ]
        .into_iter()
        .flatten()
        {
            let key = normalized(&raw_name);
            if key.is_empty() {
                continue;
            }
            let entry = families.entry(key).or_default();
            if !entry.contains(&face) {
                entry.push(face.clone());
            }
        }
    }
}

fn read_cache_file(path: &Path, expected_stamp: u64) -> Option<DiskFontIndex> {
    let content = fs::read_to_string(path).ok()?;
    let mut lines = content.lines();
    let header = lines.next()?;
    let expected = format!("{CACHE_HEADER}\t{expected_stamp:016x}");
    if header != expected {
        return None;
    }
    let mut families: HashMap<String, Vec<IndexedFace>> = HashMap::new();
    for line in lines {
        let mut fields = line.splitn(5, '\t');
        let key = fields.next()?;
        let weight: u16 = fields.next()?.parse().ok()?;
        let italic = fields.next()? == "1";
        let index: u32 = fields.next()?.parse().ok()?;
        let file_path = fields.next()?;
        if key.is_empty() || file_path.is_empty() {
            continue;
        }
        families
            .entry(key.to_owned())
            .or_default()
            .push(IndexedFace {
                path: PathBuf::from(file_path),
                index,
                weight,
                italic,
            });
    }
    Some(DiskFontIndex {
        families,
        scanned: true,
    })
}

fn write_cache_file(path: &Path, stamp: u64, index: &DiskFontIndex) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = format!("{CACHE_HEADER}\t{stamp:016x}\n");
    let mut keys: Vec<&String> = index.families.keys().collect();
    keys.sort();
    for key in keys {
        if let Some(faces) = index.families.get(key) {
            for face in faces {
                let path_str = face.path.to_string_lossy();
                if path_str.contains(['\t', '\n', '\r']) {
                    continue;
                }
                let italic = u8::from(face.italic);
                let _ = writeln!(
                    out,
                    "{key}\t{}\t{italic}\t{}\t{path_str}",
                    face.weight, face.index
                );
            }
        }
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, out)?;
    let _ = fs::rename(&tmp, path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_round_trips_and_rejects_mismatched_stamp() {
        let dir =
            std::env::temp_dir().join(format!("rupdf-font-cache-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let cache_path = dir.join("font-index-v1.tsv");

        let mut families = HashMap::new();
        families.insert(
            "arial".to_owned(),
            vec![
                IndexedFace {
                    path: PathBuf::from("/fonts/arial.ttf"),
                    index: 0,
                    weight: 400,
                    italic: false,
                },
                IndexedFace {
                    path: PathBuf::from("/fonts/arialbd.ttf"),
                    index: 0,
                    weight: 700,
                    italic: false,
                },
            ],
        );
        let index = DiskFontIndex {
            families,
            scanned: true,
        };
        write_cache_file(&cache_path, 0x1234_5678_9abc_def0, &index).expect("write cache");

        // Matching stamp hits the cache and picks the right weight.
        let loaded = read_cache_file(&cache_path, 0x1234_5678_9abc_def0).expect("cache hit");
        assert!(loaded.scanned);
        let bold_query = FallbackQuery {
            weight: 700,
            ..FallbackQuery::default()
        };
        let picked = loaded
            .pick(&["Arial-BoldMT", "Arial"], &bold_query)
            .expect("arial bold");
        assert_eq!(picked.weight, 700);
        assert_eq!(picked.path, PathBuf::from("/fonts/arialbd.ttf"));

        // Changed directory stamp invalidates the cache.
        assert!(read_cache_file(&cache_path, 0xdead_beef).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn system_fonts_construction_is_strictly_lazy() {
        let system = SystemFonts::new();
        assert!(system.fontique.is_none());
        assert!(system.loaded_files.is_empty());
    }
}
