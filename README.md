# Astraencode

Short text in as few bits as possible, for places where every bit counts: scannable codes,
NFC tags, radio messages.

## The encoder

- About 3.3 bits a character, against 8 to 16 in UTF-8.
- 39 European languages, no need to say which one: it works that out within a few
  characters.
- Links cost next to nothing: `https://europa.eu` is 31 bits.
- Anything else still fits: any Unicode text goes in as UTF-8, at its own size plus about
  18 bits.
- Versioned: every stream starts with 2 bits that say which version wrote it, and a
  published version never changes.
- Written in Rust, specified in full, with test vectors for anyone writing their own.

## Examples

| message | bits | UTF-8 |
|---|---|---|
| `Hello!` | 32 | 48 |
| `Καλημέρα σας!` | 54 | 192 |
| `Добрий день!` | 52 | 176 |
| `https://europa.eu` | 31 | 136 |
| `https://www.youtube.com/watch?v=dQw4w9WgXcQ` | 107 | 344 |
| `Sign up at https://www.astra-europa.eu/join today.` | 144 | 400 |
| `שלום עולם` (no model for Hebrew, so UTF-8) | 165 | 136 |

## How it works

An arithmetic coder driven by built-in models:

- a **mixture of language models**, one per language, each predicting the next character
  from the two before; the language of the message takes over by itself;
- a **link model** for web addresses, with tokens for `https://`, `www.` and common
  domains, and a cheap mode for IDs like `dQw4w9WgXcQ`;
- **RAW** for anything else, as UTF-8.

## Try it

```sh
cargo run --release -- encode "Hello!"      # 01101101...
cargo run --release -- decode 01101101...   # Hello!
```

From Rust:

```rust
let bits = astraencode::encode("Grüß Gott, Herr Müller.");    // 94 bits
assert_eq!(astraencode::decode(&bits).unwrap(), "Grüß Gott, Herr Müller.");
```

To put text in a scannable code, use
[astracode-text](https://github.com/gorilskij/astracode-text).

## Versions

Every stream starts with a 2-bit version: `01` is this one, `10` will be the next, and `11`
means a longer version number follows. A decoder keeps the tables of every version it
supports, and rejects a version it does not know. Version `01` is release `v0.1.0`, and
frozen.

## Specification

[`SPEC.md`](SPEC.md) defines version 01: the stream, the coder, the probabilities in
integer arithmetic, and the layout of the tables. This crate is its reference
implementation; [`tests/vectors.txt`](tests/vectors.txt) holds texts and their streams,
which every implementation must reproduce. [`TABLES.md`](TABLES.md) describes how the
tables (`tables/01/tables.bin`, 1.75 MB) were made.

## Layout

- `src/`: the encoder and decoder (`lib.rs`), the stream as a model for the coder
  (`format.rs`), the probabilities (`model.rs`), the tables (`tables.rs`), and a command
  (`bin/astraencode.rs`)
- `tables/01/tables.bin`: the tables of version 01
- `tests/`: the test vectors
