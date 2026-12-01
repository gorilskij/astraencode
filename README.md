# Astraencode

Short text to bits and back, for places where every bit counts: scannable codes, NFC
tags, radio messages. A message costs about 3.3 bits a character in any of 39 European
languages, against 8 to 16 in UTF-8; a link like `https://europa.eu` costs 32 bits.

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

## Status

Version 01 is defined by the reference implementation in `python/astraencode/codec.py`
and the tables in `tables/01/`, made as `TABLES.md` describes. It is not yet a frozen
specification: the probabilities are computed in floating point, which will be replaced
by fixed-point arithmetic so that every implementation agrees bit for bit.

```python
import sys; sys.path.insert(0, 'python')
from astraencode import Codec

codec = Codec()
bits = codec.encode('Grüß Gott, Herr Müller.')   # 94 bits
codec.decode(bits)                                 # 'Grüß Gott, Herr Müller.'
```

Needs Python 3.11 and numpy.

| message | bits | UTF-8 |
|---|---|---|
| `Hello!` | 31 | 48 |
| `Καλημέρα σας!` | 53 | 192 |
| `Добрий день!` | 52 | 176 |
| `https://europa.eu` | 32 | 136 |
| `Sign up at https://www.astra-europa.eu/join today.` | 147 | 400 |
| `שלום עולם` (RAW) | 165 | 136 |

## Layout

- `python/astraencode/`: the reference encoder and decoder
- `tables/01/`: the tables of version 01 (`alphabet.txt`, `languages.json`,
  `models/*.json.gz`, `link.json.gz`, `link_tokens.txt`)
- `TABLES.md`: how the tables were made, from which sources
