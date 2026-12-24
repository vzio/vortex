//! Reading and writing text in the encodings of files: detecting them, decoding to a `Rope` and
//! encoding it back.

use anyhow::Error;
use vortex_core::encoding::Encoding;

use std::io;

use vortex_core::{encoding, Rope, RopeBuilder};

/// 8kB of buffer space for encoding and decoding `Rope`s.
const BUF_SIZE: usize = 8192;

enum Encoder {
    Utf16Be,
    Utf16Le,
    EncodingRs(encoding::Encoder),
}

impl Encoder {
    fn from_encoding(encoding: &'static encoding::Encoding) -> Self {
        if encoding == encoding::UTF_16BE {
            Self::Utf16Be
        } else if encoding == encoding::UTF_16LE {
            Self::Utf16Le
        } else {
            Self::EncodingRs(encoding.new_encoder())
        }
    }

    fn encode_from_utf8(
        &mut self,
        src: &str,
        dst: &mut [u8],
        is_empty: bool,
    ) -> (encoding::CoderResult, usize, usize) {
        let mut write_to_buf = |convert: fn(u16) -> [u8; 2]| {
            let to_write = src.char_indices().map(|(indice, char)| {
                let mut encoded: [u16; 2] = [0, 0];
                (
                    indice,
                    char.encode_utf16(&mut encoded)
                        .iter_mut()
                        .flat_map(|char| convert(*char))
                        .collect::<Vec<u8>>(),
                )
            });

            let mut total_written = 0usize;

            for (indice, utf16_bytes) in to_write {
                let character_size = utf16_bytes.len();

                if dst.len() <= (total_written + character_size) {
                    return (encoding::CoderResult::OutputFull, indice, total_written);
                }

                for character in utf16_bytes {
                    dst[total_written] = character;
                    total_written += 1;
                }
            }

            (encoding::CoderResult::InputEmpty, src.len(), total_written)
        };

        match self {
            Self::Utf16Be => write_to_buf(u16::to_be_bytes),
            Self::Utf16Le => write_to_buf(u16::to_le_bytes),
            Self::EncodingRs(encoder) => {
                let (code_result, read, written, ..) = encoder.encode_from_utf8(src, dst, is_empty);

                (code_result, read, written)
            }
        }
    }
}

// Apply BOM if encoding permit it, return the number of bytes written at the start of buf
fn apply_bom(encoding: &'static encoding::Encoding, buf: &mut [u8; BUF_SIZE]) -> usize {
    if encoding == encoding::UTF_8 {
        buf[0] = 0xef;
        buf[1] = 0xbb;
        buf[2] = 0xbf;
        3
    } else if encoding == encoding::UTF_16BE {
        buf[0] = 0xfe;
        buf[1] = 0xff;
        2
    } else if encoding == encoding::UTF_16LE {
        buf[0] = 0xff;
        buf[1] = 0xfe;
        2
    } else {
        0
    }
}

// The documentation and implementation of this function should be up-to-date with
// its sibling function, `to_writer()`.
//
/// Decodes a stream of bytes into UTF-8, returning a `Rope` and the
/// encoding it was decoded as with BOM information. The optional `encoding`
/// parameter can be used to override encoding auto-detection.
pub fn from_reader<R: std::io::Read + ?Sized>(
    reader: &mut R,
    encoding: Option<&'static Encoding>,
) -> Result<(Rope, &'static Encoding, bool), io::Error> {
    // These two buffers are 8192 bytes in size each and are used as
    // intermediaries during the decoding process. Text read into `buf`
    // from `reader` is decoded into `buf_out` as UTF-8. Once either
    // `buf_out` is full or the end of the reader was reached, the
    // contents are appended to `builder`.
    let mut buf = [0u8; BUF_SIZE];
    let mut buf_out = [0u8; BUF_SIZE];
    let mut builder = RopeBuilder::new();

    let (encoding, has_bom, mut decoder, read) =
        read_and_detect_encoding(reader, encoding, &mut buf)?;

    let mut slice = &buf[..read];
    let mut is_empty = read == 0;

    // `RopeBuilder::append()` expects a `&str`, so this is the "real"
    // output buffer. When decoding, the number of bytes in the output
    // buffer will often exceed the number of bytes in the input buffer.
    // The `result` returned by `decode_to_str()` will state whether or
    // not that happened. The contents of `buf_str` is appended to
    // `builder` and it is reused for the next iteration of the decoding
    // loop.
    //
    // As it is possible to read less than the buffer's maximum from `read()`
    // even when the end of the reader has yet to be reached, the end of
    // the reader is determined only when a `read()` call returns `0`.
    //
    // SAFETY: `buf_out` is a zero-initialized array, thus it will always
    // contain valid UTF-8.
    let buf_str = unsafe { std::str::from_utf8_unchecked_mut(&mut buf_out[..]) };
    let mut total_written = 0usize;
    loop {
        let mut total_read = 0usize;

        // An inner loop is necessary as it is possible that the input buffer
        // may not be completely decoded on the first `decode_to_str()` call
        // which would happen in cases where the output buffer is filled to
        // capacity.
        loop {
            let (result, read, written, ..) = decoder.decode_to_str(
                &slice[total_read..],
                &mut buf_str[total_written..],
                is_empty,
            );

            // These variables act as the read and write cursors of `buf` and `buf_str` respectively.
            // They are necessary in case the output buffer fills before decoding of the entire input
            // loop is complete. Otherwise, the loop would endlessly iterate over the same `buf` and
            // the data inside the output buffer would be overwritten.
            total_read += read;
            total_written += written;
            match result {
                encoding::CoderResult::InputEmpty => {
                    debug_assert_eq!(slice.len(), total_read);
                    break;
                }
                encoding::CoderResult::OutputFull => {
                    debug_assert!(slice.len() > total_read);
                    builder.append(&buf_str[..total_written]);
                    total_written = 0;
                }
            }
        }
        // Once the end of the stream is reached, the output buffer is
        // flushed and the loop terminates.
        if is_empty {
            debug_assert_eq!(reader.read(&mut buf)?, 0);
            builder.append(&buf_str[..total_written]);
            break;
        }

        // Once the previous input has been processed and decoded, the next set of
        // data is fetched from the reader. The end of the reader is determined to
        // be when exactly `0` bytes were read from the reader, as per the invariants
        // of the `Read` trait.
        let read = reader.read(&mut buf)?;
        slice = &buf[..read];
        is_empty = read == 0;
    }
    let rope = builder.finish();
    Ok((rope, encoding, has_bom))
}

pub fn read_to_string<R: std::io::Read + ?Sized>(
    reader: &mut R,
    encoding: Option<&'static Encoding>,
) -> Result<(String, &'static Encoding, bool), Error> {
    let mut buf = [0u8; BUF_SIZE];

    let (encoding, has_bom, mut decoder, read) =
        read_and_detect_encoding(reader, encoding, &mut buf)?;

    let mut slice = &buf[..read];
    let mut is_empty = read == 0;
    let mut buf_string = String::with_capacity(buf.len());

    loop {
        let mut total_read = 0usize;

        loop {
            let (result, read, ..) =
                decoder.decode_to_string(&slice[total_read..], &mut buf_string, is_empty);

            total_read += read;

            match result {
                encoding::CoderResult::InputEmpty => {
                    debug_assert_eq!(slice.len(), total_read);
                    break;
                }
                encoding::CoderResult::OutputFull => {
                    debug_assert!(slice.len() > total_read);
                    buf_string.reserve(buf.len())
                }
            }
        }

        if is_empty {
            debug_assert_eq!(reader.read(&mut buf)?, 0);
            break;
        }

        let read = reader.read(&mut buf)?;
        slice = &buf[..read];
        is_empty = read == 0;
    }
    Ok((buf_string, encoding, has_bom))
}

/// Reads the first chunk from a Reader into the given buffer
/// and detects the encoding.
///
/// By default, the encoding of the text is auto-detected by
/// `encoding_rs` for_bom, and if it fails, from `chardetng`
/// crate which requires sample data from the reader.
/// As a manual override to this auto-detection is possible, the
/// same data is read into `buf` to ensure symmetry in the upcoming
/// loop.
fn read_and_detect_encoding<R: std::io::Read + ?Sized>(
    reader: &mut R,
    encoding: Option<&'static Encoding>,
    buf: &mut [u8],
) -> Result<(&'static Encoding, bool, encoding::Decoder, usize), io::Error> {
    let read = reader.read(buf)?;
    let is_empty = read == 0;
    let (encoding, has_bom) = encoding
        .map(|encoding| (encoding, false))
        .or_else(|| encoding::Encoding::for_bom(buf).map(|(encoding, _bom_size)| (encoding, true)))
        .unwrap_or_else(|| {
            let mut encoding_detector =
                chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
            encoding_detector.feed(buf, is_empty);
            (
                encoding_detector.guess(None, chardetng::Utf8Detection::Allow),
                false,
            )
        });
    let decoder = encoding.new_decoder();

    Ok((encoding, has_bom, decoder, read))
}

/// A character that a file in some encoding would not give back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Lost {
    pub char: char,
    /// From 0.
    pub line: usize,
    /// What the file would have instead: a numeric reference, or another character.
    pub saved_as: String,
}

/// The first character of `rope` that `encoding` has no bytes for, or that it reads back as
/// another one (`¥` is a backslash in Shift_JIS).
pub(super) fn first_lost(encoding: &'static Encoding, rope: &Rope) -> Option<Lost> {
    // UTF-16 is written by [`Encoder`], and its `output_encoding` is UTF-8
    if encoding.output_encoding() == encoding::UTF_8 {
        return None;
    }
    let mut encoder = encoding.new_encoder();
    let mut buf = [0u8; BUF_SIZE];
    let mut chunk_start = 0;
    for chunk in rope.chunks() {
        let mut read = 0;
        while read < chunk.len() {
            let (result, more, _) =
                encoder.encode_from_utf8_without_replacement(&chunk[read..], &mut buf, false);
            read += more;
            if let encoding::EncoderResult::Unmappable(reported) = result {
                // `read` is past the character, which isn't always the one reported: for a
                // control character that ISO-2022-JP can't have that is U+FFFD
                let char = chunk[..read].chars().next_back().unwrap_or(reported);
                return Some(Lost {
                    char,
                    line: rope.byte_to_line(chunk_start + read - char.len_utf8()),
                    saved_as: format!("&#{};", u32::from(reported)),
                });
            }
        }
        chunk_start += chunk.len();
    }
    let bytes = to_bytes((encoding, false), rope);
    let (read_back, _) = encoding.decode_without_bom_handling(&bytes);
    let (at, (char, instead)) = rope
        .chars()
        .zip(read_back.chars())
        .enumerate()
        .find(|(_, (char, read))| char != read)?;
    Some(Lost {
        char,
        line: rope.char_to_line(at),
        saved_as: instead.to_string(),
    })
}

// The documentation and implementation of this function should be up-to-date with
// its sibling function, `from_reader()`.
//
/// Encodes the text inside `rope` into the given `encoding` and writes the
/// encoded output into `writer.` As a `Rope` can only contain valid UTF-8,
/// replacement characters may appear in the encoded text.
pub async fn to_writer<'a, W: tokio::io::AsyncWriteExt + Unpin + ?Sized>(
    writer: &'a mut W,
    encoding_with_bom_info: (&'static Encoding, bool),
    rope: &'a Rope,
) -> Result<(), Error> {
    // Text inside a `Rope` is stored as non-contiguous blocks of data called
    // chunks. The absolute size of each chunk is unknown, thus it is impossible
    // to predict the end of the chunk iterator ahead of time. Instead, it is
    // determined by filtering the iterator to remove all empty chunks and then
    // appending an empty chunk to it. This is valuable for detecting when all
    // chunks in the `Rope` have been iterated over in the subsequent loop.
    let (encoding, has_bom) = encoding_with_bom_info;

    let iter = rope
        .chunks()
        .filter(|c| !c.is_empty())
        .chain(std::iter::once(""));
    let mut buf = [0u8; BUF_SIZE];

    let mut total_written = if has_bom {
        apply_bom(encoding, &mut buf)
    } else {
        0
    };

    let mut encoder = Encoder::from_encoding(encoding);

    for chunk in iter {
        let is_empty = chunk.is_empty();
        let mut total_read = 0usize;

        // An inner loop is necessary as it is possible that the input buffer
        // may not be completely encoded on the first `encode_from_utf8()` call
        // which would happen in cases where the output buffer is filled to
        // capacity.
        loop {
            let (result, read, written, ..) =
                encoder.encode_from_utf8(&chunk[total_read..], &mut buf[total_written..], is_empty);

            // These variables act as the read and write cursors of `chunk` and `buf` respectively.
            // They are necessary in case the output buffer fills before encoding of the entire input
            // loop is complete. Otherwise, the loop would endlessly iterate over the same `chunk` and
            // the data inside the output buffer would be overwritten.
            total_read += read;
            total_written += written;
            match result {
                encoding::CoderResult::InputEmpty => {
                    debug_assert_eq!(chunk.len(), total_read);
                    debug_assert!(buf.len() >= total_written);
                    break;
                }
                encoding::CoderResult::OutputFull => {
                    // the end of the text may still have a sequence to write
                    debug_assert!(is_empty || chunk.len() > total_read);
                    writer.write_all(&buf[..total_written]).await?;
                    total_written = 0;
                }
            }
        }

        // Once the end of the iterator is reached, the output buffer is
        // flushed and the outer loop terminates.
        if is_empty {
            writer.write_all(&buf[..total_written]).await?;
            writer.flush().await?;
            break;
        }
    }

    Ok(())
}

/// The bytes that [`to_writer`] writes.
pub(super) fn to_bytes(encoding_with_bom_info: (&'static Encoding, bool), rope: &Rope) -> Vec<u8> {
    use futures_util::FutureExt;
    let mut bytes = Vec::with_capacity(rope.len_bytes());
    to_writer(&mut bytes, encoding_with_bom_info, rope)
        .now_or_never()
        .expect("memory is always ready")
        .expect("memory takes every write");
    bytes
}

#[cfg(test)]
mod test {
    use std::path::PathBuf;

    use super::*;

    macro_rules! decode {
        ($name:ident, $label:expr, $label_override:expr) => {
            #[test]
            fn $name() {
                let encoding = encoding::Encoding::for_label($label_override.as_bytes()).unwrap();
                let base_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/encoding");
                let path = base_path.join(format!("{}_in.txt", $label));
                let ref_path = base_path.join(format!("{}_in_ref.txt", $label));
                assert!(path.exists());
                assert!(ref_path.exists());

                let mut file = std::fs::File::open(path).unwrap();
                let text = from_reader(&mut file, Some(encoding.into()))
                    .unwrap()
                    .0
                    .to_string();
                let expectation = std::fs::read_to_string(ref_path).unwrap();
                assert_eq!(text[..], expectation[..]);
            }
        };
        ($name:ident, $label:expr) => {
            decode!($name, $label, $label);
        };
    }

    #[test]
    fn finds_the_first_character_an_encoding_lacks() {
        let find = |label: &str, text: &str| {
            let encoding = encoding::Encoding::for_label(label.as_bytes()).unwrap();
            first_lost(encoding, &Rope::from_str(text))
                .map(|lost| (lost.char, lost.line, lost.saved_as))
        };
        let lost = |char, line, saved_as: &str| Some((char, line, saved_as.to_string()));
        assert_eq!(find("windows-1252", "é\nab α β\n"), lost('α', 1, "&#945;"));
        assert_eq!(find("windows-1252", "é €\n"), None);
        // past the buffer and in another chunk of the rope
        let long = format!("{}α", "é\n".repeat(20_000));
        assert_eq!(find("windows-1252", &long), lost('α', 20_000, "&#945;"));
        assert_eq!(find("shift_jis", "日本\n"), None);
        assert_eq!(find("shift_jis", "日本\n😀"), lost('😀', 1, "&#128512;"));
        for label in ["utf-8", "utf-16le", "utf-16be", "gb18030"] {
            assert_eq!(find(label, "é α 😀\n"), None, "{label}");
        }
        // written, but read back as another character
        assert_eq!(find("shift_jis", "日本\n¥100"), lost('¥', 1, "\\"));
        assert_eq!(find("iso-2022-jp", "日本\nｱ"), lost('ｱ', 1, "ア"));
        // a control character that would start an escape sequence
        assert_eq!(find("iso-2022-jp", "\u{1b}"), lost('\u{1b}', 0, "&#65533;"));
    }

    #[test]
    fn iso_2022_jp_ends_in_ascii() {
        for text in ["日本", "日本\n", "¥", "a", ""] {
            let bytes = to_bytes((encoding::ISO_2022_JP, false), &Rope::from_str(text));
            let (expected, ..) = encoding::ISO_2022_JP.encode(text);
            assert_eq!(bytes, *expected, "{text}");
        }
        let bytes = to_bytes((encoding::ISO_2022_JP, false), &Rope::from_str("日本"));
        assert!(bytes.ends_with(b"\x1b(B"), "{bytes:?}");
    }

    /// Every encoding but `replacement`, which has no bytes of its own.
    const WRITTEN: &[&Encoding] = &[
        encoding::BIG5,
        encoding::EUC_JP,
        encoding::EUC_KR,
        encoding::GB18030,
        encoding::GBK,
        encoding::IBM866,
        encoding::ISO_2022_JP,
        encoding::ISO_8859_2,
        encoding::ISO_8859_3,
        encoding::ISO_8859_4,
        encoding::ISO_8859_5,
        encoding::ISO_8859_6,
        encoding::ISO_8859_7,
        encoding::ISO_8859_8,
        encoding::ISO_8859_8_I,
        encoding::ISO_8859_10,
        encoding::ISO_8859_13,
        encoding::ISO_8859_14,
        encoding::ISO_8859_15,
        encoding::ISO_8859_16,
        encoding::KOI8_R,
        encoding::KOI8_U,
        encoding::MACINTOSH,
        encoding::SHIFT_JIS,
        encoding::UTF_8,
        encoding::UTF_16BE,
        encoding::UTF_16LE,
        encoding::WINDOWS_874,
        encoding::WINDOWS_1250,
        encoding::WINDOWS_1251,
        encoding::WINDOWS_1252,
        encoding::WINDOWS_1253,
        encoding::WINDOWS_1254,
        encoding::WINDOWS_1255,
        encoding::WINDOWS_1256,
        encoding::WINDOWS_1257,
        encoding::WINDOWS_1258,
        encoding::X_MAC_CYRILLIC,
        encoding::X_USER_DEFINED,
    ];

    /// The characters of the first planes that `encoding` can save.
    fn savable(encoding: &'static Encoding) -> Vec<char> {
        ('\0'..='\u{2ffff}')
            // (most have no bytes in most encodings, which is quick to see)
            .filter(|char| !encoding.encode(char.encode_utf8(&mut [0; 4])).2)
            .filter(|char| first_lost(encoding, &Rope::from(char.to_string())).is_none())
            .collect()
    }

    /// Saves `text` and reads it again.
    fn round_trip(encoding: &'static Encoding, bom: bool, text: &str) -> String {
        let bytes = to_bytes((encoding, bom), &Rope::from_str(text));
        let (read, ..) = from_reader(&mut &bytes[..], Some(encoding)).unwrap();
        read.to_string()
    }

    #[test]
    fn what_is_saved_reads_back_the_same_in_every_encoding() {
        // a thread for each: the characters of an encoding take a while to find
        std::thread::scope(|scope| {
            for &encoding in WRITTEN {
                scope.spawn(|| reads_back_the_same(encoding));
            }
        });
    }

    /// Random texts of the characters that `encoding` can save.
    fn reads_back_the_same(encoding: &'static Encoding) {
        // xorshift: the same texts in each run
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        let savable = savable(encoding);
        assert!(savable.len() >= 128, "{}", encoding.name());
        let (ascii, other) = savable.split_at(savable.partition_point(char::is_ascii));
        for round in 0..40 {
            // short ones, and ones past the buffer, whose end falls anywhere
            let len = match round % 4 {
                0 => BUF_SIZE - 40 + random(80),
                _ => random(12),
            };
            // runs of one kind, as a text has them, and ending in any
            let mut text = String::new();
            while text.chars().count() < len {
                let kind = match random(2) {
                    1 if !other.is_empty() => other,
                    _ => ascii,
                };
                text.extend((0..=random(9)).map(|_| kind[random(kind.len())]));
            }
            // the reader takes these bytes for a byte order mark, whatever the encoding
            let bytes = to_bytes((encoding, false), &Rope::from_str(&text));
            if encoding::Encoding::for_bom(&bytes).is_some() {
                continue;
            }
            assert_eq!(first_lost(encoding, &Rope::from_str(&text)), None);
            assert_eq!(
                round_trip(encoding, false, &text),
                text,
                "{}, round {round}",
                encoding.name()
            );
            if [encoding::UTF_8, encoding::UTF_16BE, encoding::UTF_16LE].contains(&encoding) {
                assert_eq!(
                    round_trip(encoding, true, &text),
                    text,
                    "{}",
                    encoding.name()
                );
            }
        }
    }

    macro_rules! encode {
        ($name:ident, $label:expr, $label_override:expr) => {
            #[test]
            fn $name() {
                let encoding = encoding::Encoding::for_label($label_override.as_bytes()).unwrap();
                let base_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/encoding");
                let path = base_path.join(format!("{}_out.txt", $label));
                let ref_path = base_path.join(format!("{}_out_ref.txt", $label));
                assert!(path.exists());
                assert!(ref_path.exists());

                let text = Rope::from_str(&std::fs::read_to_string(path).unwrap());
                let mut buf: Vec<u8> = Vec::new();
                vortex_lsp::block_on(to_writer(&mut buf, (encoding, false), &text)).unwrap();

                let expectation = std::fs::read(ref_path).unwrap();
                assert_eq!(buf, expectation);
            }
        };
        ($name:ident, $label:expr) => {
            encode!($name, $label, $label);
        };
    }

    decode!(big5_decode, "big5");
    encode!(big5_encode, "big5");
    decode!(euc_kr_decode, "euc_kr", "EUC-KR");
    encode!(euc_kr_encode, "euc_kr", "EUC-KR");
    decode!(gb18030_decode, "gb18030");
    encode!(gb18030_encode, "gb18030");
    decode!(iso_2022_jp_decode, "iso_2022_jp", "ISO-2022-JP");
    encode!(iso_2022_jp_encode, "iso_2022_jp", "ISO-2022-JP");
    decode!(jis0208_decode, "jis0208", "EUC-JP");
    encode!(jis0208_encode, "jis0208", "EUC-JP");
    decode!(jis0212_decode, "jis0212", "EUC-JP");
    decode!(shift_jis_decode, "shift_jis");
    encode!(shift_jis_encode, "shift_jis");
}
