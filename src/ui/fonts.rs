//! Loads the fonts of the system. Only small parts of the files are read to find out about them.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

use egui::{
    Context, FontData, FontDefinitions, FontFamily,
    epaint::text::{
        FallbackRequest, FontInsert, FontTweak, HintingTarget, SmoothHinting, VariationCoords,
    },
};

use crate::{
    platform::{self, FontFile, Hinting},
    settings::EditorFont,
};

/// Fits letters to the pixels as the profile "Sharp" of Trusty Task Man does.
fn tweak(hinting: Hinting, coords: VariationCoords) -> FontTweak {
    let slight = hinting == Hinting::Slight;
    FontTweak {
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: slight,
            // Without it, horizontal strokes are fitted harder.
            symmetric_rendering: slight,
            preserve_linear_metrics: slight,
        }),
        coords,
        ..FontTweak::default()
    }
}

fn load(file: &FontFile) -> Option<FontData> {
    let bytes = fs::read(&file.path).ok()?;
    let mut data = FontData::from_owned(bytes);
    data.index = file.index;
    Some(data)
}

fn first(candidates: &[FontFile]) -> Option<FontData> {
    candidates.iter().find_map(load)
}

/// Sets up the fonts for the user interface and the text.
pub fn install(context: &Context, font: Option<&EditorFont>, hinting: Hinting) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, family: FontFamily, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        let names = fonts.families.entry(family).or_default();
        names.insert(0, name.to_owned());
    };
    let ui = first(&platform::ui_fonts());
    if let Some(data) = ui {
        // Segoe UI Variable has all weights in one file, and a cut for text of this size. Other
        // fonts ignore what they do not have.
        let variant = |weight| VariationCoords::new([(b"wght", weight), (b"opsz", 10.5)]);
        let bold = match first(&platform::bold_ui_fonts()) {
            Some(bold) => bold.tweak(tweak(hinting, VariationCoords::default())),
            None => data.clone().tweak(tweak(hinting, variant(600.0))),
        };
        let data = data.tweak(tweak(hinting, variant(400.0)));
        add("ui", FontFamily::Proportional, data);
        add("bold", super::theme::bold(), bold);
    }
    let mono = font
        .and_then(|font| load(&font.file))
        .or_else(|| first(&platform::mono_fonts()));
    if let Some(data) = mono {
        let data = data.tweak(tweak(hinting, VariationCoords::default()));
        add("mono", FontFamily::Monospace, data);
    }
    // A family without fonts would be an error.
    for family in [FontFamily::Monospace, super::theme::bold()] {
        if !fonts.families.contains_key(&family) {
            let names = fonts.families.get(&FontFamily::Proportional).cloned();
            fonts.families.insert(family, names.unwrap_or_default());
        }
    }
    context.set_fonts(fonts);
}

/// Loads other fonts when a text has characters that need them.
pub fn install_fallback(context: &Context, hinting: Hinting) {
    context.add_font_provider(Arc::new(move |request: &FallbackRequest<'_>| {
        let char = request.cluster.chars().next()?;
        platform::fonts_for(char).into_iter().find_map(|file| {
            if !has_char(&file, char) {
                return None;
            }
            let name = format!("{}#{}", file.path.display(), file.index);
            let data = load(&file)?.tweak(tweak(hinting, VariationCoords::default()));
            Some(FontInsert::new(&name, data, Vec::new()))
        })
    }));
}

/// A part of a file in big-endian order.
struct Reader {
    file: File,
    size: u64,
}

impl Reader {
    fn open(path: &Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        Some(Self { file, size })
    }

    fn bytes(&mut self, at: u64, length: usize) -> Option<Vec<u8>> {
        if self.size < at.checked_add(length as u64)? {
            return None;
        }
        self.file.seek(SeekFrom::Start(at)).ok()?;
        let mut bytes = vec![0; length];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    let bytes = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16_at(bytes, at)? << 16 | u16_at(bytes, at + 2)?)
}

/// Where the tables of a font are: tag, position and length.
type Tables = BTreeMap<[u8; 4], (u64, usize)>;

fn starts(reader: &mut Reader) -> Option<Vec<u64>> {
    let head = reader.bytes(0, 12)?;
    if &head[..4] != b"ttcf" {
        return Some(vec![0]);
    }
    let count = u32_at(&head, 8)?.min(64);
    let list = reader.bytes(12, count * 4)?;
    (0..count)
        .map(|index| Some(u32_at(&list, index * 4)? as u64))
        .collect()
}

fn tables(reader: &mut Reader, start: u64) -> Option<Tables> {
    let head = reader.bytes(start, 12)?;
    let count = u16_at(&head, 4)?.min(100);
    let list = reader.bytes(start + 12, count * 16)?;
    list.as_chunks::<16>()
        .0
        .iter()
        .map(|entry| {
            let tag = [entry[0], entry[1], entry[2], entry[3]];
            Some((tag, (u32_at(entry, 8)? as u64, u32_at(entry, 12)?)))
        })
        .collect()
}

fn table(reader: &mut Reader, tables: &Tables, tag: &[u8; 4], most: usize) -> Option<Vec<u8>> {
    let (position, length) = *tables.get(tag)?;
    reader.bytes(position, length.min(most))
}

/// The family and the style.
fn names(table: &[u8]) -> Option<(String, String)> {
    let count = u16_at(table, 2)?;
    let storage = u16_at(table, 4)?;
    let find = |wanted: usize| {
        let mut result = None;
        for index in 0..count {
            let entry = 6 + index * 12;
            let platform = u16_at(table, entry)?;
            let language = u16_at(table, entry + 4)?;
            if platform != 3 || u16_at(table, entry + 6)? != wanted {
                continue;
            }
            let length = u16_at(table, entry + 8)?;
            let start = storage + u16_at(table, entry + 10)?;
            let units: Vec<u16> = table
                .get(start..start + length)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            const ENGLISH: usize = 0x409;
            if result.is_none() || language == ENGLISH {
                result = Some(String::from_utf16_lossy(&units));
            }
        }
        result
    };
    // The typographic names, if there are any.
    let family = find(16).or_else(|| find(1))?;
    let style = find(17).or_else(|| find(2)).unwrap_or_default();
    Some((family, style))
}

/// Whether the letters need [`super::theme::THIN_FONT_BOOST`].
pub fn is_thin(font: Option<&EditorFont>) -> bool {
    font.is_some_and(|font| platform::THIN_FONTS.contains(&font.name.as_str()))
}

/// The fonts whose characters all have the same width, in alphabetical order. Takes a moment.
pub fn monospaced() -> Vec<EditorFont> {
    let mut found = BTreeMap::new();
    let mut folders = platform::font_folders();
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let is_font = ["ttf", "otf", "ttc"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known));
            if is_font {
                inspect(&path, &mut found);
            }
        }
    }
    found.into_values().collect()
}

fn inspect(path: &Path, found: &mut BTreeMap<String, EditorFont>) -> Option<()> {
    let mut reader = Reader::open(path)?;
    for (index, start) in starts(&mut reader)?.into_iter().enumerate() {
        let Some(tables) = tables(&mut reader, start) else {
            continue;
        };
        let post = table(&mut reader, &tables, b"post", 16)?;
        let os2 = table(&mut reader, &tables, b"OS/2", 72)?;
        // Some fonts only have the one mark, some only the other.
        let is_fixed = u32_at(&post, 12)? != 0 || os2.get(32..36) == Some(&[2, 11, 6, 9]);
        let is_symbol = os2.get(32) == Some(&5);
        if !is_fixed || is_symbol {
            continue;
        }
        let (family, style) = names(&table(&mut reader, &tables, b"name", 1 << 16)?)?;
        let is_regular = ["Regular", "Normal", "Standard", "Book", "Roman", "Text"]
            .iter()
            .any(|name| style.eq_ignore_ascii_case(name));
        if is_regular && !family.starts_with('@') {
            found
                .entry(family.to_lowercase())
                .or_insert_with(|| EditorFont {
                    name: family,
                    file: FontFile {
                        path: path.to_owned(),
                        index: index as u32,
                    },
                });
        }
    }
    Some(())
}

/// Reads only the table of characters.
fn has_char(file: &FontFile, char: char) -> bool {
    let search = || -> Option<bool> {
        let mut reader = Reader::open(&file.path)?;
        let start = *starts(&mut reader)?.get(file.index as usize)?;
        let tables = tables(&mut reader, start)?;
        let map = table(&mut reader, &tables, b"cmap", 1 << 22)?;
        let count = u16_at(&map, 2)?;
        let code = char as usize;
        for index in 0..count {
            let part = map.get(u32_at(&map, 4 + index * 8 + 4)?..)?;
            let found = match u16_at(part, 0)? {
                4 if code < 0x1_0000 => segment_has(part, code),
                12 => group_has(part, code),
                _ => None,
            };
            if found == Some(true) {
                return Some(true);
            }
        }
        None
    };
    search().unwrap_or(false)
}

fn segment_has(part: &[u8], code: usize) -> Option<bool> {
    let double = u16_at(part, 6)?;
    let count = double / 2;
    let segment = (0..count).find(|i| u16_at(part, 14 + i * 2).is_none_or(|end| code <= end))?;
    let starts = 16 + double;
    let start = u16_at(part, starts + segment * 2)?;
    if code < start {
        return Some(false);
    }
    let delta = u16_at(part, starts + double + segment * 2)?;
    let place = starts + 2 * double + segment * 2;
    let offset = u16_at(part, place)?;
    let glyph = if offset == 0 {
        code + delta
    } else {
        u16_at(part, place + offset + (code - start) * 2)?
    };
    Some(glyph & 0xFFFF != 0)
}

fn group_has(part: &[u8], code: usize) -> Option<bool> {
    let count = u32_at(part, 12)?.min(part.len() / 12);
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        let group = 16 + middle * 12;
        if u32_at(part, group + 4)? < code {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Some(low < count && u32_at(part, 16 + low * 12)? <= code)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn fonts_of_the_system_are_found() {
        let fonts = monospaced();
        let consolas = fonts.iter().find(|font| font.name == "Consolas");
        let consolas = consolas.expect("part of Windows");
        assert!(consolas.file.path.ends_with("consola.ttf"));
        assert!(!fonts.iter().any(|font| font.name.starts_with("Segoe")));
        assert!(has_char(&consolas.file, 'ä'));
        assert!(!has_char(&consolas.file, '漢'));
    }

    #[test]
    fn other_scripts_have_a_font() {
        for char in ['漢', 'か', '한', 'ا', 'ש', 'ไ', 'अ', '😀', '⚙', '𝐀'] {
            let files = platform::fonts_for(char);
            assert!(files.iter().any(|file| has_char(file, char)), "{char}");
        }
    }

    #[test]
    fn damaged_files_are_no_problem() {
        let path = std::env::temp_dir().join(format!("rwrite-font-{}.ttf", std::process::id()));
        let good = fs::read(platform::font_folders()[0].join("consola.ttf")).expect("exists");
        for length in [0, 3, 12, 100, 400, 5000] {
            fs::write(&path, &good[..length]).expect("temporary folder");
            let mut found = BTreeMap::new();
            let _ = inspect(&path, &mut found);
            assert!(found.is_empty());
            let file = FontFile {
                path: path.to_owned(),
                index: 0,
            };
            assert!(!has_char(&file, 'a'));
        }
        let _ = fs::remove_file(&path);
    }
}
