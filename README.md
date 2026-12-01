# Astraencode

Short text to bits and back, for places where every bit counts: scannable codes, NFC
tags, radio messages. A message costs about 3.3 bits a character in any of 39 European
languages, against 8 to 16 in UTF-8; a link like `https://europa.eu` costs 31 bits.

It is an arithmetic coder driven by built-in models:

- a **mixture of language models**, one per language, each predicting the next character
  from the two before; the language of the message takes over within a few characters,
  so nobody has to say which language it is in;
- a **link model** for web addresses, with tokens for `https://`, `www.` and common
  domains, and a cheap mode for IDs like `dQw4w9WgXcQ`;
- **RAW** for anything else: any Unicode text, as UTF-8, at its own size plus about 18
  bits.

Every stream starts with a 2-bit version: `01` is this one, `10` will be the next, and
`11` means a longer version number follows. A decoder keeps the tables of every version
it supports, and rejects a version it does not know.

```rust
let bits = astraencode::encode("Grüß Gott, Herr Müller.");    // 94 bits
assert_eq!(astraencode::decode(&bits).unwrap(), "Grüß Gott, Herr Müller.");
```

```sh
cargo run --release -- encode "Hello!"      # 01101101...
cargo run --release -- decode 01101101...   # Hello!
```

| message | bits | UTF-8 |
|---|---|---|
| `Hello!` | 32 | 48 |
| `Καλημέρα σας!` | 54 | 192 |
| `Добрий день!` | 52 | 176 |
| `https://europa.eu` | 31 | 136 |
| `https://www.youtube.com/watch?v=dQw4w9WgXcQ` | 107 | 344 |
| `Sign up at https://www.astra-europa.eu/join today.` | 144 | 400 |
| `שלום עולם` (RAW) | 165 | 136 |

## Specification

`SPEC.md` defines version 01: the stream, the coder, the probabilities in integer
arithmetic, and the layout of the tables. This crate is its reference implementation;
`tests/vectors.txt` holds texts and their streams, which every implementation must
reproduce. `TABLES.md` describes how the tables (`tables/01/tables.bin`, 1.75 MB) were
made.

## Layout

- `src/`: the encoder and decoder (`lib.rs`), the stream as a model for the coder
  (`format.rs`), the probabilities (`model.rs`), the tables (`tables.rs`), and a command
  (`bin/astraencode.rs`)
- `tables/01/tables.bin`: the tables of version 01
- `tests/`: the test vectors
