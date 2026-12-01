//! Astraencode: short text to bits and back.
//!
//! An arithmetic coder driven by built-in models: a mixture of 39 language models for
//! text, a link model for web addresses, and RAW for anything else, as UTF-8. SPEC.md
//! defines the format; this crate is its reference implementation.
//!
//! ```
//! let bits = astraencode::encode("Grüß Gott!");
//! assert_eq!(astraencode::decode(&bits).unwrap(), "Grüß Gott!");
//! ```

mod format;
mod model;
mod tables;

use std::cell::RefCell;
use std::sync::OnceLock;

use arithmetic_coding::{Decoder, Encoder};
use bitstream_io::{BigEndian, BitReader, BitRecorder, BitWrite, BitWriter};

use format::{Format, ID_CHARS, TOTAL, WEIGHT_FLOOR};
pub use tables::{TableError, Tables};

/// The version this crate writes: the first two bits of every stream.
pub const VERSION: [bool; 2] = [false, true];

static TABLES: OnceLock<Tables> = OnceLock::new();

/// The tables of version 01, built in.
pub fn tables() -> &'static Tables {
    TABLES.get_or_init(|| Tables::parse(include_bytes!("../tables/01/tables.bin"), 1).expect("built-in tables"))
}

/// Why a stream cannot be decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The stream is not of version 01.
    Version,
    /// The stream is not a valid version-01 stream.
    Invalid,
}

/// One piece of the text, as the encoder codes it.
enum Piece {
    Char(usize),
    Raw(String),
    /// A link: its symbols, and the ID string of each ID symbol.
    Link(Vec<usize>, Vec<String>),
}

/// The text as a list of bits, the version first.
pub fn encode(text: &str) -> Vec<bool> {
    encode_with(text, WEIGHT_FLOOR)
}

/// As [`encode`], with another floor for the languages' weights. For experiments only:
/// the stream is then not a version-01 stream.
pub fn encode_with(text: &str, floor: u64) -> Vec<bool> {
    let tables = tables();
    let pieces = pieces(tables, text);
    let format = Format::new(tables, floor);
    let mut recorder: BitRecorder<u64, BigEndian> = BitRecorder::new();
    {
        let mut encoder = Encoder::new(format, &mut recorder);
        let mut put = |x: usize| encoder.encode(Some(&x)).expect("a valid symbol");
        let (end, raw, link) = (tables.alphabet.len(), tables.alphabet.len() + 1, tables.alphabet.len() + 2);
        let id_symbol = tables.link_chars.len() + tables.tokens.len();
        for piece in pieces {
            match piece {
                Piece::Char(x) => put(x),
                Piece::Raw(run) => {
                    put(raw);
                    for b in run.bytes().chain([0xFF]) {
                        put(b as usize);
                    }
                }
                Piece::Link(symbols, ids) => {
                    put(link);
                    let mut ids = ids.into_iter();
                    for x in symbols.into_iter().chain([id_symbol + 1]) {
                        put(x);
                        if x == id_symbol {
                            let id = ids.next().expect("an ID for each ID symbol");
                            // The length plus one, in Elias gamma.
                            let n = id.len() as u64 + 1;
                            let width = 64 - n.leading_zeros();
                            for _ in 1..width {
                                put(0);
                            }
                            for i in (0..width).rev() {
                                put(((n >> i) & 1) as usize);
                            }
                            for c in id.bytes() {
                                put(ID_CHARS.iter().position(|&x| x == c).expect("an ID character"));
                            }
                        }
                    }
                }
            }
        }
        put(end);
        encoder.flush().expect("writing to memory");
    }
    let count = recorder.written() as usize;
    let mut writer = BitWriter::endian(Vec::new(), BigEndian);
    recorder.playback(&mut writer).expect("writing to memory");
    writer.byte_align().expect("writing to memory");
    let bytes = writer.into_writer();
    let mut out = VERSION.to_vec();
    out.extend((0..count).map(|i| bytes[i / 8] >> (7 - i % 8) & 1 == 1));
    out
}

/// The text of a list of bits.
pub fn decode(bits: &[bool]) -> Result<String, DecodeError> {
    decode_with(bits, WEIGHT_FLOOR)
}

/// As [`decode`], with another floor for the weights (see [`encode_with`]).
pub fn decode_with(bits: &[bool], floor: u64) -> Result<String, DecodeError> {
    if bits.len() < 2 || bits[..2] != VERSION {
        return Err(DecodeError::Version);
    }
    let mut bytes = vec![0u8; (bits.len() - 2).div_ceil(8)];
    for (i, &b) in bits[2..].iter().enumerate() {
        bytes[i / 8] |= u8::from(b) << (7 - i % 8);
    }
    let tables = tables();
    let format = Format::new(tables, floor);
    let output = format.output.clone();
    let mut decoder = Decoder::new(format, BitReader::endian(&bytes[..], BigEndian));
    // A valid stream ends long before this: every symbol costs at least 2^-25 of a bit,
    // and a stream of only the likeliest symbol is cut off here.
    for _ in 0..(bits.len() + 64) << 12 {
        decoder.decode().map_err(|_| DecodeError::Invalid)?.ok_or(DecodeError::Invalid)?;
        let out = output.borrow();
        if out.invalid {
            return Err(DecodeError::Invalid);
        }
        if out.done {
            return Ok(out.text.clone());
        }
    }
    Err(DecodeError::Invalid)
}

/// Splits the text into characters, RAW runs and links. A space between two runs of
/// characters outside the alphabet stays in the run (words in Hebrew, say).
fn pieces(tables: &Tables, text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("www.") {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let url = rest[..len].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '»', '”', '’']);
            if let Some((symbols, ids)) = link_coding(tables, url) {
                out.push(Piece::Link(symbols, ids));
                i += url.len();
                continue;
            }
        }
        let c = rest.chars().next().expect("not at the end");
        i += c.len_utf8();
        if let Ok(x) = tables.alphabet.binary_search(&c) {
            out.push(Piece::Char(x));
            continue;
        }
        let n = out.len();
        let after_space = n >= 2
            && matches!(out[n - 1], Piece::Char(x) if tables.alphabet[x] == ' ')
            && matches!(out[n - 2], Piece::Raw(_));
        if after_space {
            out.pop();
        }
        match out.last_mut() {
            Some(Piece::Raw(run)) => {
                if after_space {
                    run.push(' ');
                }
                run.push(c);
            }
            _ => out.push(Piece::Raw(c.to_string())),
        }
    }
    out
}

/// Spans of the link that could be IDs: runs of four or more ID characters after the host.
fn id_spans(url: &str) -> Vec<(usize, usize)> {
    let start = match url.find("//") {
        Some(i) => url[i + 2..].find('/').map(|j| i + 2 + j),
        None => url.find('/'),
    };
    let Some(start) = start else { return Vec::new() };
    let (bytes, mut out, mut i) = (url.as_bytes(), Vec::new(), start);
    while i < bytes.len() {
        if ID_CHARS.contains(&bytes[i]) {
            let j = (i..bytes.len()).find(|&j| !ID_CHARS.contains(&bytes[j])).unwrap_or(bytes.len());
            if j - i >= 4 {
                out.push((i, j));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// The link's symbols with the given spans as IDs, tokens matched longest first; None if
/// a character has no symbol.
fn link_symbols(tables: &Tables, url: &str, spans: &[(usize, usize)]) -> Option<(Vec<usize>, Vec<String>)> {
    let chars = tables.link_chars.len();
    let longest = tables.tokens.iter().map(String::len).max().unwrap_or(0);
    let (mut symbols, mut ids, mut spans) = (Vec::new(), Vec::new(), spans.iter().peekable());
    let mut i = 0;
    'next: while i < url.len() {
        if let Some(&&(a, b)) = spans.peek() {
            if a == i {
                symbols.push(chars + tables.tokens.len());
                ids.push(url[a..b].to_string());
                i = b;
                spans.next();
                continue;
            }
        }
        let limit = spans.peek().map_or(url.len(), |s| s.0);
        for k in (2..=longest.min(limit - i)).rev() {
            if let Some(t) = url.get(i..i + k).and_then(|piece| tables.tokens.iter().position(|t| t == piece)) {
                symbols.push(chars + t);
                i += k;
                continue 'next;
            }
        }
        let c = url[i..].chars().next()?;
        symbols.push(tables.link_chars.binary_search(&c).ok()?);
        i += c.len_utf8();
    }
    Some((symbols, ids))
}

/// The cheapest coding of a link, over every choice of its last six candidate IDs.
fn link_coding(tables: &Tables, url: &str) -> Option<(Vec<usize>, Vec<String>)> {
    let spans = id_spans(url);
    let spans = &spans[spans.len().saturating_sub(6)..];
    let mut best: Option<(f64, Vec<usize>, Vec<String>)> = None;
    for mask in 0..(1u32 << spans.len()) {
        let chosen: Vec<(usize, usize)> = (0..spans.len()).filter(|i| mask >> i & 1 == 1).map(|i| spans[i]).collect();
        let Some((symbols, ids)) = link_symbols(tables, url, &chosen) else { continue };
        let id_bits: f64 = ids.iter().map(|id| 2.0 * (id.len() as f64 + 1.0).log2().floor() + 1.0 + 6.0 * id.len() as f64).sum();
        let cost = link_cost(&symbols) + id_bits;
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, symbols, ids));
        }
    }
    best.map(|b| (b.1, b.2))
}

thread_local! {
    static LINK: RefCell<Option<model::Model<'static>>> = const { RefCell::new(None) };
}

/// The bits the link model spends on these symbols and on the link's END.
fn link_cost(symbols: &[usize]) -> f64 {
    let tables = tables();
    LINK.with(|cell| {
        let mut cell = cell.borrow_mut();
        let link = cell.get_or_insert_with(|| model::Model::new(&tables.link));
        let n = u64::from(tables.link.symbols);
        let start = tables.link.symbols;
        let (mut a, mut b, mut bits) = (start, start, 0.0);
        for &x in symbols.iter().chain([&(tables.link_chars.len() + tables.tokens.len() + 1)]) {
            let p = link.probs(a, b);
            let total: u64 = p.iter().map(|&q| 1 + ((q * (TOTAL - n)) >> 31)).sum();
            let f = 1 + ((p[x] * (TOTAL - n)) >> 31);
            bits += (total as f64 / f as f64).log2();
            (a, b) = (b, x as u32);
        }
        bits
    })
}
