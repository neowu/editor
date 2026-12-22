//! Classifies file contents as text or binary and decodes them. Text is UTF-8: anything else shows replacement
//! characters until [`convert_to_utf8`] detects its encoding.

use std::borrow::Cow;
use std::io;
use std::io::Read;
use std::ptr;

use exception::Exception;
use exception::exception;
use objc2::rc::Retained;
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_foundation::NSData;
use objc2_foundation::NSDictionary;
use objc2_foundation::NSNumber;
use objc2_foundation::NSString;
use objc2_foundation::NSStringEncodingDetectionAllowLossyKey;

/// Number of leading bytes that [`analyze_byte_content`] inspects.
const FILE_ANALYSIS_BYTES: usize = 1024;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

pub fn read_byte_header(reader: &mut dyn Read) -> io::Result<(Vec<u8>, bool)> {
    let mut header = vec![0; FILE_ANALYSIS_BYTES];
    let mut length = 0;
    while length < header.len() {
        let read = match reader.read(&mut header[length..]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if read == 0 {
            header.truncate(length);
            return Ok((header, true));
        }
        length += read;
    }
    Ok((header, false))
}

#[derive(Debug, PartialEq, Eq)]
pub struct DecodedText {
    pub text: String,
    /// The bytes are not UTF-8, so writing `text` back would lose content.
    pub is_lossy: bool,
}

/// Decodes a whole file as UTF-8, without its BOM.
/// Fails when the bytes are classified as [`ByteContent::Binary`].
pub fn decode_text(bytes: Vec<u8>) -> Result<DecodedText, Exception> {
    let content = analyze_byte_content(&bytes);
    if content == ByteContent::Binary {
        return Err(exception!("Binary files cannot be decoded into text"));
    }
    if bytes.starts_with(UTF8_BOM) {
        let text = decode_utf8(strip_utf8_bom(&bytes));
        return Ok(DecodedText { is_lossy: matches!(text, Cow::Owned(_)), text: text.into_owned() });
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => DecodedText { text, is_lossy: content.is_utf16() },
        Err(error) => DecodedText { text: String::from_utf8_lossy(error.as_bytes()).into_owned(), is_lossy: true },
    })
}

/// Owned only if `bytes` are not UTF-8.
pub fn decode_utf8(bytes: &[u8]) -> Cow<'_, str> {
    // Much faster than `from_utf8_lossy` on valid text.
    str::from_utf8(bytes).map_or_else(|_| String::from_utf8_lossy(bytes), Cow::Borrowed)
}

pub fn strip_utf8_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes)
}

/// Length of the character at the end of `bytes` that needs more bytes to be complete.
pub fn incomplete_utf8_suffix_len(bytes: &[u8]) -> usize {
    (1..=bytes.len().min(3))
        .find(|len| str::from_utf8(&bytes[bytes.len() - len..]).is_err_and(|error| error.error_len().is_none()))
        .unwrap_or(0)
}

/// Decodes text of any encoding, which macOS guesses. Damaged UTF-8 keeps its replacement characters.
pub fn convert_to_utf8(bytes: &[u8]) -> String {
    match analyze_byte_content(bytes) {
        ByteContent::Utf16Le => decode_utf16(bytes, true),
        ByteContent::Utf16Be => decode_utf16(bytes, false),
        ByteContent::Binary | ByteContent::Unknown => {
            let detected = if is_mostly_utf8(bytes) { None } else { decode_detected_encoding(bytes) };
            detected.unwrap_or_else(|| decode_utf8(strip_utf8_bom(bytes)).into_owned())
        }
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units = (0..).step_by(2).map_while(|offset| read_u16(bytes, offset, little_endian)).collect::<Vec<_>>();
    let text = String::from_utf16_lossy(&units);
    text.strip_prefix('\u{FEFF}').map(str::to_owned).unwrap_or(text)
}

/// Legacy encodings hardly ever form valid multi-byte UTF-8, so a few bad bytes among it are damage.
fn is_mostly_utf8(bytes: &[u8]) -> bool {
    let mut valid = 0_usize;
    let mut invalid = 0_usize;
    for chunk in bytes.utf8_chunks() {
        valid += chunk.valid().chars().filter(|character| !character.is_ascii()).count();
        invalid += usize::from(!chunk.invalid().is_empty());
    }
    valid > invalid
}

fn decode_detected_encoding(bytes: &[u8]) -> Option<String> {
    autoreleasepool(|_| {
        let data = NSData::with_bytes(bytes);
        let allow_lossy = NSNumber::new_bool(false);
        let mut text: Option<Retained<NSString>> = None;
        // SAFETY: the option's value is the `NSNumber` its key asks for, and a null out-pointer is allowed.
        unsafe {
            let options = NSDictionary::<NSString, AnyObject>::from_slices(
                &[NSStringEncodingDetectionAllowLossyKey],
                &[allow_lossy.as_ref()],
            );
            NSString::stringEncodingForData_encodingOptions_convertedString_usedLossyConversion(
                &data,
                Some(&options),
                Some(&mut text),
                ptr::null_mut(),
            );
        }
        text.map(|text| text.to_string())
    })
}

/// Verdict of [`analyze_byte_content`] on a file prefix.
#[derive(Debug, PartialEq, Eq)]
pub enum ByteContent {
    /// UTF-16 little-endian text.
    Utf16Le,
    /// UTF-16 big-endian text.
    Utf16Be,
    /// Not text; the file must not be decoded or searched.
    Binary,
    /// Text in UTF-8 or some yet unknown encoding.
    Unknown,
}

impl ByteContent {
    pub const fn is_utf16(&self) -> bool {
        matches!(self, Self::Utf16Le | Self::Utf16Be)
    }
}

/// Classifies a file by its start. Without a BOM, prefers UTF-16 when many bytes are NUL, otherwise uses a
/// text-likeness heuristic.
pub fn analyze_byte_content(bytes: &[u8]) -> ByteContent {
    if bytes.len() < 2 || bytes.starts_with(UTF8_BOM) {
        return ByteContent::Unknown;
    }
    if bytes.starts_with(b"\xFF\xFE") {
        return ByteContent::Utf16Le;
    }
    if bytes.starts_with(b"\xFE\xFF") {
        return ByteContent::Utf16Be;
    }

    if has_binary_header(bytes, KNOWN_BINARY_HEADERS) {
        return ByteContent::Binary;
    }

    let limit = bytes.len().min(FILE_ANALYSIS_BYTES);
    let mut even_null_count = 0_usize;
    let mut odd_null_count = 0_usize;
    let mut non_text_like_count = 0_usize;

    for (i, &byte) in bytes[..limit].iter().enumerate() {
        if byte == 0 {
            if i % 2 == 0 {
                even_null_count += 1;
            } else {
                odd_null_count += 1;
            }
            non_text_like_count += 1;
            continue;
        }

        let is_text_like = matches!(byte, b'\t' | b'\n' | b'\r' | 0x0C | 0x20..=0x7E | 0x80..=0xBF | 0xC2..=0xF4);

        if !is_text_like {
            non_text_like_count += 1;
        }
    }

    let total_null_count = even_null_count + odd_null_count;
    let has_significant_nulls = total_null_count > 0 && total_null_count >= limit / 16;
    let nulls_skew_to_even = even_null_count > odd_null_count * 4;
    let nulls_skew_to_odd = odd_null_count > even_null_count * 4;

    if has_significant_nulls {
        let sample = &bytes[..limit];

        // UTF-16BE ASCII: [0x00, char] — nulls at even positions (high byte first)
        // UTF-16LE ASCII: [char, 0x00] — nulls at odd positions (low byte first)

        if nulls_skew_to_even && is_plausible_utf16_text(sample, false) {
            return ByteContent::Utf16Be;
        }

        if nulls_skew_to_odd && is_plausible_utf16_text(sample, true) {
            return ByteContent::Utf16Le;
        }

        return ByteContent::Binary;
    }

    if has_binary_header(bytes, ADDITIONAL_BINARY_HEADERS)
        || is_bitmap_header(bytes)
        || is_gguf_header(bytes)
        || is_safetensors_header(bytes)
    {
        return ByteContent::Binary;
    }

    if total_null_count == 0 || non_text_like_count * 100 < limit * 8 {
        ByteContent::Unknown
    } else {
        ByteContent::Binary
    }
}

const KNOWN_BINARY_HEADERS: &[&[u8]] = &[
    b"%PDF-",             // PDF
    b"GIF87a",            // GIF87a
    b"GIF89a",            // GIF89a
    b"ID3",               // MP3 with ID3v2 tag
    b"IWAD",              // Doom IWAD archive
    b"OggS",              // OGG (Vorbis, Opus, FLAC)
    b"PK\x03\x04",        // ZIP local header
    b"PK\x05\x06",        // ZIP end of central directory
    b"PK\x07\x08",        // ZIP spanning/splitting
    b"PWAD",              // Doom PWAD archive
    b"RIFF",              // WAV, AVI, WebP
    b"fLaC",              // FLAC
    b"\x89PNG\r\n\x1a\n", // PNG
    b"\xFF\xD8\xFF",      // JPEG
    b"\xFF\xF2",          // MP3 frame sync (MPEG2 Layer3)
    b"\xFF\xF3",          // MP3 frame sync (MPEG2 Layer3)
    b"\xFF\xFA",          // MP3 frame sync (MPEG1 Layer3)
    b"\xFF\xFB",          // MP3 frame sync (MPEG1 Layer3)
];

const ADDITIONAL_BINARY_HEADERS: &[&[u8]] = &[
    b"\x00\x00\x00\x0CJXL \r\n\x87\n", // JPEG XL container
    b"\x00\x00\x00\x0CjP  ",           // JPEG 2000
    b"\x00\x00\x01\x00",               // Windows ICO
    b"\x00\x00\x02\x00",               // Windows CUR
    b"\x00\x01\x00\x00\x00",           // TrueType font
    b"\x00asm",                        // WebAssembly
    b"\x04\x22\x4D\x18",               // LZ4 frame
    b"\x1A\x45\xDF\xA3",               // Matroska, WebM
    b"\x1F\x8B\x08",                   // gzip
    b"7z\xBC\xAF\x27\x1C",             // 7-Zip
    b"8BPS\x00",                       // Photoshop PSD
    b"DDS |\x00\x00\x00",              // DirectDraw Surface
    b"II*\x00",                        // TIFF little-endian
    b"Kaydara FBX Binary  \x00",       // FBX binary
    b"MM\x00*",                        // TIFF big-endian
    b"MSCF\x00\x00\x00\x00",           // Microsoft Cabinet
    b"OTTO\x00",                       // OpenType font with CFF outlines
    b"Rar!\x1A\x07",                   // RAR
    b"SQLite format 3\x00",            // SQLite database
    b"glTF\x01\x00\x00\x00",           // Binary glTF 1
    b"glTF\x02\x00\x00\x00",           // Binary glTF 2
    b"\x7FELF",                        // ELF
    b"\x89HDF\r\n\x1a\n",              // HDF5
    b"\x93NUMPY\x01\x00",              // NumPy array
    b"\x93NUMPY\x02\x00",
    b"\x93NUMPY\x03\x00",
    b"\x95\x04\x12\xDE",                 // gettext MO big-endian
    b"\xA1\xB2\xC3\xD4\x00\x02\x00\x04", // pcap big-endian
    b"\xABKTX 11\xBB\r\n\x1A\n",         // KTX texture
    b"\xABKTX 20\xBB\r\n\x1A\n",
    b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1", // OLE2 compound file (legacy MS Office)
    b"\xD4\xC3\xB2\xA1\x02\x00\x04\x00", // pcap little-endian
    b"\xDE\x12\x04\x95",                 // gettext MO little-endian
    b"\xFD7zXZ\x00",                     // xz
];

fn has_binary_header(bytes: &[u8], headers: &[&[u8]]) -> bool {
    let index = headers.partition_point(|header| *header <= bytes);
    headers[..index].last().is_some_and(|header| bytes.starts_with(header))
}

fn is_gguf_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GGUF") && bytes.get(5..8) == Some(&[0, 0, 0])
}

fn is_bitmap_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"BM") && bytes.get(6..10) == Some(&[0, 0, 0, 0])
}

fn is_safetensors_header(bytes: &[u8]) -> bool {
    bytes.get(3..8) == Some(&[0, 0, 0, 0, 0]) && bytes.get(8) == Some(&b'{')
}

// NUL skew alone also matches binary with small 16-bit values (e.g. PCM audio), so reject
// decodes with many control-range code units or unpaired surrogates, which real text lacks.
fn is_plausible_utf16_text(bytes: &[u8], little_endian: bool) -> bool {
    let mut suspicious_count = 0_usize;
    let mut word_like_count = 0_usize;
    let mut total = 0_usize;

    let mut i = 0;
    while let Some(code_unit) = read_u16(bytes, i, little_endian) {
        total += 1;

        match code_unit {
            0x0009 | 0x000A | 0x000C | 0x000D => {}
            0x0020 | 0x0030..=0x0039 | 0x0041..=0x005A | 0x0061..=0x007A => {
                word_like_count += 1;
            }
            // C0/C1 control characters, non-characters, and low surrogates without a preceding high surrogate
            0x0000..=0x001F | 0x007F..=0x009F | 0xFFFE | 0xFFFF | 0xDC00..=0xDFFF => suspicious_count += 1,
            0xD800..=0xDBFF => {
                let next_offset = i + 2;
                let has_low_surrogate =
                    read_u16(bytes, next_offset, little_endian).is_some_and(|next| (0xDC00..=0xDFFF).contains(&next));
                if has_low_surrogate {
                    total += 1;
                    word_like_count += 2;
                    i += 2;
                } else {
                    suspicious_count += 1;
                }
            }
            0x0100.. => word_like_count += 1,
            _ => {}
        }

        i += 2;
    }

    if total == 0 {
        return false;
    }

    // Real UTF-16 text has near-zero control characters; binary data with
    // small 16-bit values typically exceeds 5%. 2% provides a safe margin.
    let low_control_ratio = suspicious_count * 100 < total * 2;

    // Binary interleaving ASCII fragments with tag bytes dodges the control check but has few word chars;
    // code units above Latin-1 count as word-like so non-ASCII scripts still pass.
    let enough_word_chars = word_like_count * 100 >= total * 30;

    low_control_ratio && enough_word_chars
}

fn read_u16(bytes: &[u8], offset: usize, little_endian: bool) -> Option<u16> {
    let pair = [*bytes.get(offset)?, *bytes.get(offset + 1)?];
    if little_endian {
        return Some(u16::from_le_bytes(pair));
    }
    Some(u16::from_be_bytes(pair))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHINESE: &str = "// 这是一个中文注释\n";
    /// [`CHINESE`] in GBK.
    const CHINESE_GBK: &[u8] = b"// \xD5\xE2\xCA\xC7\xD2\xBB\xB8\xF6\xD6\xD0\xCE\xC4\xD7\xA2\xCA\xCD\n";

    fn utf16(text: &str, to_bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(to_bytes).collect()
    }

    fn decode(bytes: &[u8]) -> (String, bool) {
        let DecodedText { text, is_lossy } = decode_text(bytes.to_vec()).unwrap();
        (text, is_lossy)
    }

    #[test]
    fn decode_text_keeps_utf8() {
        assert_eq!(decode(CHINESE.as_bytes()), (CHINESE.to_owned(), false));
        assert_eq!(decode(b"\xEF\xBB\xBFa"), ("a".to_owned(), false));
        assert_eq!(decode("a \u{FFFD}".as_bytes()), ("a \u{FFFD}".to_owned(), false));
        let log = "\x1b[32mINFO\x1b[0m é";
        assert_eq!(decode(log.as_bytes()), (log.to_owned(), false));
    }

    #[test]
    fn decode_text_replaces_only_bad_bytes() {
        assert_eq!(decode(b"\xC3\xA9 \xFF b"), ("é \u{FFFD} b".to_owned(), true));
        assert_eq!(decode(b"\xEF\xBB\xBFa\xFF"), ("a\u{FFFD}".to_owned(), true));
    }

    #[test]
    fn decode_text_marks_utf16_lossy() {
        // Without a BOM, ASCII in UTF-16 is valid UTF-8.
        assert!(decode(&utf16("hello world", u16::to_le_bytes)).1);
        assert!(decode(&utf16("\u{FEFF}hello", u16::to_be_bytes)).1);
    }

    #[test]
    fn decode_text_rejects_binary() {
        decode_text(b"%PDF-1.7".to_vec()).unwrap_err();
    }

    #[test]
    fn decode_utf8_borrows_valid_text() {
        assert!(matches!(decode_utf8("é".as_bytes()), Cow::Borrowed("é")));
        assert_eq!(decode_utf8(b"a\xFF"), "a\u{FFFD}");
    }

    #[test]
    fn strip_utf8_bom_only_strips_the_start() {
        assert_eq!(strip_utf8_bom(b"\xEF\xBB\xBFa"), b"a");
        assert_eq!(strip_utf8_bom(b"a\xEF\xBB\xBF"), b"a\xEF\xBB\xBF");
    }

    #[test]
    fn incomplete_utf8_suffix_len_finds_cut_characters() {
        let crab = "a🦀".as_bytes();
        assert_eq!([1, 2, 3, 4, 5].map(|len| incomplete_utf8_suffix_len(&crab[..len])), [0, 1, 2, 3, 0]);
        assert_eq!(incomplete_utf8_suffix_len(b""), 0);
        // Bad bytes no further byte can complete.
        assert_eq!(incomplete_utf8_suffix_len(b"a\xFF"), 0);
        assert_eq!(incomplete_utf8_suffix_len(b"a\x80\x80\x80"), 0);
    }

    #[test]
    fn convert_to_utf8_detects_encodings() {
        assert_eq!(convert_to_utf8(CHINESE_GBK), CHINESE);
        let latin1 = b"// caf\xE9 au lait, d\xE9j\xE0 vu, na\xEFve fa\xE7ade\n";
        assert_eq!(convert_to_utf8(latin1), "// café au lait, déjà vu, naïve façade\n");
        let shift_jis = b"// \x93\xFA\x96{\x8C\xEA\x82\xCC\x83R\x83\x81\x83\x93\x83g\n";
        assert_eq!(convert_to_utf8(shift_jis), "// 日本語のコメント\n");
    }

    #[test]
    fn convert_to_utf8_decodes_utf16() {
        for to_bytes in [u16::to_le_bytes, u16::to_be_bytes] {
            assert_eq!(convert_to_utf8(&utf16("hello wörld 🦀", to_bytes)), "hello wörld 🦀");
            assert_eq!(convert_to_utf8(&utf16("\u{FEFF}中文", to_bytes)), "中文");
        }
    }

    #[test]
    fn convert_to_utf8_keeps_damaged_utf8() {
        let damaged = [CHINESE.as_bytes(), b"\xFF\n"].concat();
        assert_eq!(convert_to_utf8(&damaged), format!("{CHINESE}\u{FFFD}\n"));
        assert_eq!(convert_to_utf8(CHINESE.as_bytes()), CHINESE);
    }

    #[test]
    fn is_mostly_utf8_tells_damage_from_other_encodings() {
        assert!(is_mostly_utf8("é è \u{FFFD}".as_bytes()));
        assert!(!is_mostly_utf8(CHINESE_GBK));
        assert!(!is_mostly_utf8(b"ascii \xFF"));
    }
}
