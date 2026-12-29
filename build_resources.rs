//! Writes the icon and the version information of the executable as a Windows resource
//! file, which linkers accept directly. This needs no resource compiler.

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
const ENGLISH_US: u16 = 0x0409;
const UNICODE: u16 = 1200;

/// `icon` is an .ico file, `strings` are the fields that Explorer shows.
pub fn resource_file(
    icon: &[u8],
    manifest: &[u8],
    version: [u16; 4],
    strings: &[(&str, &str)],
) -> Vec<u8> {
    let mut file = Vec::new();
    // An empty entry marks the file as a 32-bit resource file.
    add_entry(&mut file, 0, 0, 0, &[]);

    // An .ico file is a directory of images. In a resource, the images are entries of their
    // own, and the directory has their numbers instead of their positions.
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut directory = icon[..6].to_vec();
    for (number, image) in (1..=count).zip(icon[6..].as_chunks::<16>().0) {
        let field = |at: usize| u32::from_le_bytes(image[at..at + 4].try_into().expect("4 bytes"));
        let (size, position) = (field(8) as usize, field(12) as usize);
        add_entry(
            &mut file,
            ICON,
            number,
            ENGLISH_US,
            &icon[position..position + size],
        );
        directory.extend(&image[..12]);
        directory.extend(number.to_le_bytes());
    }
    // Windows shows the group with the lowest number.
    add_entry(&mut file, GROUP_ICON, 1, ENGLISH_US, &directory);
    add_entry(
        &mut file,
        VERSION,
        1,
        ENGLISH_US,
        &version_information(version, strings),
    );
    add_entry(&mut file, MANIFEST, 1, ENGLISH_US, manifest);
    file
}

fn add_entry(file: &mut Vec<u8>, kind: u16, number: u16, language: u16, data: &[u8]) {
    const HEADER_SIZE: u32 = 32;
    /// Says that a number follows instead of a name.
    const NUMBER: u16 = 0xFFFF;
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(HEADER_SIZE.to_le_bytes());
    for value in [NUMBER, kind, NUMBER, number] {
        file.extend(value.to_le_bytes());
    }
    file.extend([0; 4]); // Version of the data
    file.extend([0; 2]); // Memory flags, unused since Windows 3
    file.extend(language.to_le_bytes());
    file.extend([0; 8]); // Version and characteristics, free to use
    file.extend(data);
    pad(file);
}

fn pad(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// <https://learn.microsoft.com/windows/win32/menurc/vs-versioninfo>
fn version_information(version: [u16; 4], strings: &[(&str, &str)]) -> Vec<u8> {
    let [major, minor, patch, build] = version.map(u32::from);
    let number = [major << 16 | minor, patch << 16 | build];
    let fixed: Vec<u8> = [
        0xFEEF_04BD, // Signature
        0x0001_0000, // Version of this structure
        number[0],
        number[1], // File
        number[0],
        number[1], // Product
        0x3F,
        0,           // No flags
        0x0004_0004, // Windows
        1,           // Application
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();

    let strings: Vec<Vec<u8>> = strings
        .iter()
        .map(|(key, value)| {
            let text = utf16(value);
            let length = (text.len() / 2) as u16;
            node(key, &text, length, true, &[])
        })
        .collect();
    let table = node(
        &format!("{ENGLISH_US:04x}{UNICODE:04x}"),
        &[],
        0,
        true,
        &strings,
    );
    let translation: Vec<u8> = [ENGLISH_US, UNICODE]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let translation = node("Translation", &translation, 4, false, &[]);
    let children = [
        node("StringFileInfo", &[], 0, true, &[table]),
        node("VarFileInfo", &[], 0, true, &[translation]),
    ];
    node(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &children,
    )
}

/// `length` is in characters for text and in bytes otherwise.
fn node(key: &str, value: &[u8], length: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0; 2];
    bytes.extend(length.to_le_bytes());
    bytes.extend(u16::from(text).to_le_bytes());
    bytes.extend(utf16(key));
    pad(&mut bytes);
    bytes.extend(value);
    for child in children {
        pad(&mut bytes);
        bytes.extend(child);
    }
    let size = bytes.len() as u16;
    bytes[..2].copy_from_slice(&size.to_le_bytes());
    bytes
}

/// With the zero at the end.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
