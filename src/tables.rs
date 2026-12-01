//! The tables of a version (SPEC.md, "Tables"): the alphabet, the language models and
//! their priors, the link model with its characters and tokens.

use std::collections::HashMap;

/// A model's counts: order 0, the order-1 contexts and the kept order-2 contexts.
#[derive(Debug)]
pub struct Table {
    /// Number of symbols the model predicts.
    pub symbols: u32,
    /// Number of context symbols (the predicted ones and START).
    pub width: u32,
    pub order0: Vec<(u32, u64)>,
    pub order1: HashMap<u32, Vec<(u32, u64)>>,
    /// Keyed by `a * width + b`: the context's total, its distinct count, its kept entries.
    pub order2: HashMap<u32, (u64, u64, Vec<(u32, u64)>)>,
}

#[derive(Debug)]
pub struct Language {
    pub name: String,
    pub prior: u64,
    pub table: Table,
}

#[derive(Debug)]
pub struct Tables {
    pub alphabet: Vec<char>,
    pub languages: Vec<Language>,
    pub link_chars: Vec<char>,
    pub tokens: Vec<String>,
    pub link: Table,
}

/// Reasons a table file cannot be read.
#[derive(Debug)]
pub enum TableError {
    Header,
    Truncated,
    Invalid(&'static str),
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<u64, TableError> {
        let byte = *self.data.get(self.at / 8).ok_or(TableError::Truncated)?;
        let bit = (byte >> (7 - self.at % 8)) & 1;
        self.at += 1;
        Ok(u64::from(bit))
    }

    /// A number >= 1 in Elias gamma.
    fn gamma(&mut self) -> Result<u64, TableError> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 63 {
                return Err(TableError::Invalid("number too long"));
            }
        }
        let mut n = 1;
        for _ in 0..zeros {
            n = 2 * n + self.bit()?;
        }
        Ok(n)
    }

    fn small(&mut self) -> Result<u32, TableError> {
        u32::try_from(self.gamma()?).map_err(|_| TableError::Invalid("number too large"))
    }

    fn string(&mut self) -> Result<String, TableError> {
        let len = self.gamma()? - 1;
        let mut bytes = Vec::new();
        for _ in 0..len {
            let mut b = 0u8;
            for _ in 0..8 {
                b = (b << 1) | self.bit()? as u8;
            }
            bytes.push(b);
        }
        String::from_utf8(bytes).map_err(|_| TableError::Invalid("string not UTF-8"))
    }

    fn code_points(&mut self) -> Result<Vec<char>, TableError> {
        let n = self.gamma()?;
        let mut prev: i64 = -1;
        let mut out = Vec::new();
        for _ in 0..n {
            prev += self.gamma()? as i64;
            let c = u32::try_from(prev).ok().and_then(char::from_u32);
            out.push(c.ok_or(TableError::Invalid("not a character"))?);
        }
        Ok(out)
    }

    fn entries(&mut self, symbols: u32) -> Result<Vec<(u32, u64)>, TableError> {
        let n = self.gamma()?;
        let mut prev: i64 = -1;
        let mut out = Vec::new();
        for _ in 0..n {
            prev += self.gamma()? as i64;
            if prev >= i64::from(symbols) {
                return Err(TableError::Invalid("symbol out of range"));
            }
            out.push((prev as u32, self.gamma()?));
        }
        Ok(out)
    }

    fn table(&mut self, symbols: u32) -> Result<Table, TableError> {
        let width = symbols + 1;
        let order0 = self.entries(symbols)?;
        let mut order1 = HashMap::new();
        let mut prev: i64 = -1;
        for _ in 0..self.gamma()? - 1 {
            prev += self.gamma()? as i64;
            order1.insert(prev as u32, self.entries(symbols)?);
        }
        let mut order2 = HashMap::new();
        let mut prev: i64 = -1;
        for _ in 0..self.gamma()? - 1 {
            prev += self.gamma()? as i64;
            if prev >= i64::from(width) * i64::from(width) {
                return Err(TableError::Invalid("context out of range"));
            }
            let n = self.gamma()?;
            let types = self.gamma()?;
            order2.insert(prev as u32, (n, types, self.entries(symbols)?));
        }
        Ok(Table { symbols, width, order0, order1, order2 })
    }
}

impl Tables {
    /// Reads a table file: "AENC", the version byte, then the bit stream.
    pub fn parse(data: &[u8], version: u8) -> Result<Tables, TableError> {
        if data.len() < 5 || &data[..4] != b"AENC" || data[4] != version {
            return Err(TableError::Header);
        }
        let mut bits = Bits { data: &data[5..], at: 0 };
        let alphabet = bits.code_points()?;
        // Text symbols: the alphabet, END, RAW.
        let text_symbols = alphabet.len() as u32 + 2;
        let mut languages = Vec::new();
        for _ in 0..bits.gamma()? {
            let name = bits.string()?;
            let prior = bits.gamma()?;
            languages.push(Language { name, prior, table: bits.table(text_symbols)? });
        }
        let link_chars = bits.code_points()?;
        let mut tokens = Vec::new();
        for _ in 0..bits.small()? {
            tokens.push(bits.string()?);
        }
        // Link symbols: the characters, the tokens, ID, END.
        let link_symbols = (link_chars.len() + tokens.len() + 2) as u32;
        let link = bits.table(link_symbols)?;
        Ok(Tables { alphabet, languages, link_chars, tokens, link })
    }
}
