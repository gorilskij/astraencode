//! The stream as one model for the arithmetic coder (SPEC.md, "Stream"): it gives the
//! frequencies of the next symbol and moves on after each one, whether it is in the text,
//! in a RAW run, in a link or in an ID.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use crate::model::{Model, ONE};
use crate::tables::Tables;

/// Frequencies sum to about this (SPEC.md, "Frequencies").
pub const TOTAL: u64 = 1 << 24;
/// The largest a sum of frequencies can be; it sets the coder's precision (64 - 25 = 39).
pub const MAX_TOTAL: u64 = (1 << 25) - 1;
pub const RAW_FREQUENCY: u64 = TOTAL / 1024;
/// LINK's frequency at the start of the text, after a space, and elsewhere.
pub const LINK_START: u64 = TOTAL / 4;
pub const LINK_SPACE: u64 = TOTAL / 250;
pub const LINK_ELSE: u64 = TOTAL / 1024;
/// The least a language's weight can fall to, so it can always come back.
pub const WEIGHT_FLOOR: u64 = 1 << 15;
pub const ID_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    Raw,
    Link,
    /// The leading zeros of an ID's length (Elias gamma), counted so far.
    IdZeros(u32),
    /// The rest of the length: bits still to read, and the value so far.
    IdBits(u32, u64),
    /// ID characters still to read.
    IdChars(u64),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Start,
    Space,
    Else,
}

/// An invalid symbol for the current mode.
#[derive(Debug)]
pub struct Invalid;

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("symbol not valid here")
    }
}

impl std::error::Error for Invalid {}

/// The text decoded so far, shared with the decoder's caller.
#[derive(Debug, Default)]
pub struct Output {
    pub text: String,
    raw: Vec<u8>,
    pub done: bool,
    /// A RAW run that is not UTF-8.
    pub invalid: bool,
}

pub struct Format<'t> {
    pub output: Rc<RefCell<Output>>,
    pub tables: &'t Tables,
    languages: Vec<Model<'t>>,
    link: Model<'t>,
    weights: Vec<u64>,
    floor: u64,
    /// The two context symbols of the text and of the link being coded.
    text_ctx: (u32, u32),
    link_ctx: (u32, u32),
    place: Place,
    mode: Mode,
    /// Text of the current link so far (for the context after it).
    link_text: String,
    /// Cumulative frequencies of the text or link symbols, and the language
    /// probabilities they were made from (text only).
    cumulative: Vec<u64>,
    probs: Vec<Rc<Vec<u64>>>,
}

impl std::fmt::Debug for Format<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Format").field("mode", &self.mode).finish()
    }
}

impl<'t> Format<'t> {
    pub fn new(tables: &'t Tables, floor: u64) -> Self {
        let total: u64 = tables.languages.iter().map(|l| l.prior).sum();
        let weights = tables.languages.iter().map(|l| l.prior * ONE / total).collect();
        let start = tables.alphabet.len() as u32 + 2;
        let link_start = tables.link.symbols;
        let mut f = Format {
            output: Rc::new(RefCell::new(Output::default())),
            tables,
            languages: tables.languages.iter().map(|l| Model::new(&l.table)).collect(),
            link: Model::new(&tables.link),
            weights,
            floor,
            text_ctx: (start, start),
            link_ctx: (link_start, link_start),
            place: Place::Start,
            mode: Mode::Text,
            link_text: String::new(),
            cumulative: Vec::new(),
            probs: Vec::new(),
        };
        f.prepare();
        f
    }

    pub fn alphabet_len(&self) -> usize {
        self.tables.alphabet.len()
    }
    /// Text symbol numbers: the alphabet, then END, RAW, LINK.
    pub fn end(&self) -> usize {
        self.alphabet_len()
    }
    pub fn raw(&self) -> usize {
        self.alphabet_len() + 1
    }
    /// Link symbol numbers: the characters, the tokens, then ID and END.
    pub fn link_id(&self) -> usize {
        self.tables.link_chars.len() + self.tables.tokens.len()
    }
    pub fn link_end(&self) -> usize {
        self.link_id() + 1
    }

    /// The frequencies of the next symbol, for the text or a link.
    fn prepare(&mut self) {
        match self.mode {
            Mode::Text => {
                let (a, b) = self.text_ctx;
                self.probs = self.languages.iter_mut().map(|m| m.probs(a, b)).collect();
                let n = self.alphabet_len() + 1; // the alphabet and END
                let link = match self.place {
                    Place::Start => LINK_START,
                    Place::Space => LINK_SPACE,
                    Place::Else => LINK_ELSE,
                };
                let rest = TOTAL - RAW_FREQUENCY - link - n as u64;
                let mut cumulative = Vec::with_capacity(n + 3);
                let mut sum = 0;
                cumulative.push(0);
                for x in 0..n {
                    let mixed: u64 = self.probs.iter().zip(&self.weights).map(|(p, w)| w * p[x]).sum::<u64>() >> 31;
                    sum += 1 + ((mixed * rest) >> 31);
                    cumulative.push(sum);
                }
                sum += RAW_FREQUENCY;
                cumulative.push(sum);
                sum += link;
                cumulative.push(sum);
                self.cumulative = cumulative;
            }
            Mode::Link => {
                let (a, b) = self.link_ctx;
                let p = self.link.probs(a, b);
                let n = p.len() as u64;
                let mut cumulative = Vec::with_capacity(p.len() + 1);
                let mut sum = 0;
                cumulative.push(0);
                for &q in p.iter() {
                    sum += 1 + ((q * (TOTAL - n)) >> 31);
                    cumulative.push(sum);
                }
                self.cumulative = cumulative;
            }
            _ => {}
        }
    }

    /// Number of equally likely values in the uniform modes.
    fn uniform(&self) -> Option<u64> {
        match self.mode {
            Mode::Raw => Some(256),
            Mode::IdZeros(_) | Mode::IdBits(..) => Some(2),
            Mode::IdChars(_) => Some(64),
            _ => None,
        }
    }

    fn push_text(&mut self, s: u32) {
        self.text_ctx = (self.text_ctx.1, s);
    }

    fn advance(&mut self, x: usize) {
        let output = self.output.clone();
        let mut out = output.borrow_mut();
        match self.mode {
            Mode::Text => {
                if x <= self.end() {
                    // A character or END: the weights follow how well each language
                    // predicted it.
                    let u: Vec<u64> = self.weights.iter().zip(&self.probs).map(|(w, p)| (w * p[x]) >> 31).collect();
                    let total: u64 = u.iter().sum();
                    if total > 0 {
                        self.weights = u.iter().map(|&u| ((u << 31) / total).max(self.floor)).collect();
                    }
                    if x == self.end() {
                        self.mode = Mode::Done;
                        out.done = true;
                    } else {
                        out.text.push(self.tables.alphabet[x]);
                        self.push_text(x as u32);
                        self.place = if self.tables.alphabet[x] == ' ' { Place::Space } else { Place::Else };
                    }
                } else if x == self.raw() {
                    self.mode = Mode::Raw;
                } else {
                    self.mode = Mode::Link;
                    let start = self.tables.link.symbols;
                    self.link_ctx = (start, start);
                    self.link_text.clear();
                }
            }
            Mode::Raw => {
                if x != 0xFF {
                    out.raw.push(x as u8);
                } else {
                    let raw = std::mem::take(&mut out.raw);
                    match String::from_utf8(raw) {
                        Ok(run) => out.text.push_str(&run),
                        Err(_) => out.invalid = true,
                    }
                    self.push_text(self.raw() as u32);
                    self.place = Place::Else;
                    self.mode = Mode::Text;
                }
            }
            Mode::Link => {
                self.link_ctx = (self.link_ctx.1, x as u32);
                let chars = self.tables.link_chars.len();
                if x == self.link_end() {
                    out.text.push_str(&self.link_text);
                    // Back to the text, after the link's last two characters.
                    let last: Vec<char> = self.link_text.chars().rev().take(2).collect();
                    for c in last.into_iter().rev() {
                        let s = match self.tables.alphabet.binary_search(&c) {
                            Ok(i) => i as u32,
                            Err(_) => self.raw() as u32,
                        };
                        self.push_text(s);
                    }
                    self.place = Place::Else;
                    self.mode = Mode::Text;
                } else if x == self.link_id() {
                    self.mode = Mode::IdZeros(0);
                } else if x < chars {
                    self.link_text.push(self.tables.link_chars[x]);
                } else {
                    self.link_text.push_str(&self.tables.tokens[x - chars]);
                }
            }
            Mode::IdZeros(z) => {
                self.mode = match (x, z) {
                    (0, _) => Mode::IdZeros(z + 1),
                    (_, 0) => Mode::Link, // length 1: an empty ID
                    _ => Mode::IdBits(z, 1),
                };
            }
            Mode::IdBits(left, n) => {
                let n = 2 * n + x as u64;
                self.mode = match (left - 1, n - 1) {
                    (0, 0) => Mode::Link,
                    (0, len) => Mode::IdChars(len),
                    (left, _) => Mode::IdBits(left, n),
                };
            }
            Mode::IdChars(left) => {
                self.link_text.push(ID_CHARS[x] as char);
                self.mode = if left == 1 { Mode::Link } else { Mode::IdChars(left - 1) };
            }
            Mode::Done => {}
        }
        drop(out);
        self.prepare();
    }
}

impl arithmetic_coding::Model for Format<'_> {
    type Symbol = usize;
    type ValueError = Invalid;
    type B = u64;

    fn probability(&self, symbol: Option<&usize>) -> Result<Range<u64>, Invalid> {
        let x = *symbol.ok_or(Invalid)? as u64;
        match self.uniform() {
            Some(n) if x < n => Ok(x..x + 1),
            Some(_) => Err(Invalid),
            None if (x as usize) + 1 < self.cumulative.len() => {
                Ok(self.cumulative[x as usize]..self.cumulative[x as usize + 1])
            }
            None => Err(Invalid),
        }
    }

    fn denominator(&self) -> u64 {
        self.uniform().unwrap_or_else(|| *self.cumulative.last().unwrap())
    }

    fn max_denominator(&self) -> u64 {
        MAX_TOTAL
    }

    fn symbol(&self, value: u64) -> Option<usize> {
        match self.uniform() {
            Some(_) => Some(value as usize),
            None => Some(self.cumulative.partition_point(|&c| c <= value) - 1),
        }
    }

    fn update(&mut self, symbol: Option<&usize>) {
        if let Some(&x) = symbol {
            self.advance(x);
        }
    }
}
