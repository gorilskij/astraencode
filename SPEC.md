# Astraencode, version 01

This document defines version 01 of the Astraencode stream: what a decoder must do with
the bits to get the text back. An encoder may make any choice that decodes to its text;
the choices this implementation makes are described where they arise, marked
*Encoder*.

All numbers are unsigned integers. `a / b` rounds down, `a >> k` is `a / 2^k`, and no
intermediate value in this document exceeds 2^64.

## 1. Stream

A stream is a sequence of bits. Its first two bits are the version, `0 1`. Version `1 0`
will be the next; `1 1` means a longer version number follows (defined by a later
version); `0 0` is reserved. A decoder rejects a version it does not know.

The rest is an arithmetic-coded sequence of symbols (section 2). Which symbols come, and
the frequencies each is coded with, follow from the symbols before, as sections 3 to 7
describe. When the coder needs bits after the end of the stream, they are 0.

## 2. Coder

The coder of Witten, Neal and Cleary (*Arithmetic coding for data compression*, 1987),
with precision `P = 39` bits: `HALF = 2^38`, `QUARTER = 2^37`.

A symbol is coded with a range `[s, e)` of a frequency total `t`, where
`0 <= s < e <= t <= MAX_TOTAL = 2^25 - 1`.

**Encoder.** State: `low = 0`, `high = 2^39 - 1`, `pending = 0`. To code `[s, e)` of `t`:

```
range = high - low + 1
high  = low + range * e / t - 1
low   = low + range * s / t
loop:
    if high < HALF:                        emit 0
    else if low >= HALF:                   emit 1;  low -= HALF; high -= HALF
    else if low >= QUARTER and high < 3 * QUARTER:
                                           pending += 1; low -= QUARTER; high -= QUARTER
    else: stop
    low = 2 * low; high = 2 * high + 1
```

where `emit b` writes `b`, then `pending` copies of `1 - b`, and sets `pending = 0`.
After the last symbol: `pending += 1`, then `emit 0` if `low <= QUARTER`, else `emit 1`.

**Decoder.** State: `low`, `high` as above, and `x`: the first 39 bits, the first one
most significant. To decode with total `t`: `v = ((x - low + 1) * t - 1) / (high - low + 1)`;
the symbol is the one whose range `[s, e)` holds `v`. Then it updates `low` and `high` as
the encoder does, and in each step of the loop, after the encoder's subtractions (also
subtracting `HALF` or `QUARTER` from `x`), doubles `x` and adds the next bit.

The crate `arithmetic-coding` 0.5.0 implements exactly this coder when its model's
largest total is `2^25 - 1`.

## 3. Symbols and contexts

**Text.** The alphabet is the list of characters in the tables (section 8), in code-point
order; `A` is its length. Text symbols are numbered:

| number | symbol |
|---|---|
| `0 .. A - 1` | the characters of the alphabet |
| `A` | END: the text ends |
| `A + 1` | RAW: a run of other characters follows (section 5) |
| `A + 2` | LINK: a link follows (section 6) |

The language models predict the `A + 2` symbols `0 .. A + 1` (characters, END, and RAW,
which they know as a context). A context is the two symbols before, from `0 .. A + 2`,
where `A + 2` is START here: before the first symbol, the context is (START, START).

After a character `c`, the context `(a, b)` becomes `(b, c)`; after a RAW run, `(b, A + 1)`;
after a link, it takes in the link's last two characters in turn, each as its alphabet
number, or `A + 1` if it is not in the alphabet.

**Links.** The link model's symbols are its characters (in code-point order), then its
tokens (in table order), then ID, then END: `L = characters + tokens + 2` symbols. Its
contexts are its symbols and START (`L`); every link starts at (START, START).

## 4. Text

Each text symbol is coded with frequencies made from the language models' probabilities
(section 7) and the weights of the languages.

**Weights.** With priors `r_m` (section 8) and `ONE = 2^31`, each language starts at
`w_m = r_m * ONE / sum(r)`.

**Frequencies.** With `TOTAL = 2^24`:

- RAW: `TOTAL / 1024`
- LINK: `TOTAL / 4` before the first text symbol; `TOTAL / 250` right after the
  character U+0020 (space); `TOTAL / 1024` otherwise
- each of the `A + 1` symbols `x` in `0 .. A` (the characters and END):
  `1 + (mix(x) * R >> 31)`, where `R = TOTAL - RAW - LINK - (A + 1)` and
  `mix(x) = (sum over m of w_m * p_m(x)) >> 31`, `p_m` being language `m`'s
  probabilities in the current context

The symbols' ranges follow each other in the order of their numbers: the characters,
END, RAW, LINK. The total is the sum of the frequencies.

**Update.** After a character or END `x`, each weight becomes
`u_m = (w_m * p_m(x)) >> 31`, and then, if `U = sum(u) > 0`,
`w_m = max(FLOOR, (u_m << 31) / U)` with `FLOOR = 2^15`: a language never falls below
a weight of 1/65,536, so it can come back for a name or a quotation. RAW and LINK leave the weights
as they are.

After END, the stream is complete: the text is what was decoded.

## 5. RAW

After RAW come bytes, each coded with frequency 1 of a total 256, up to and including the
byte `FF`. The bytes before `FF` are UTF-8 (a decoder rejects a stream where they are
not), and their characters are part of the text.

*Encoder.* A character outside the alphabet starts a run, and the characters after it
outside the alphabet join it; so does a space between two of them (so a phrase in Hebrew
is one run).

## 6. Links

After LINK come link symbols, each coded with frequencies from the link model's
probabilities `p` (section 7) in the current link context: `1 + (p(x) * (TOTAL - L) >> 31)`
for each `x`, in the order of the symbols. A character or token adds its text to the link;
ID adds an ID (below); END ends the link, and its text is part of the text.

**IDs.** After ID come the ID's length plus one, `n`, in Elias gamma (as many 0s as `n`
has bits after its first, then `n` in binary, most significant first), each bit coded
with frequency 1 of a total 2; then `n - 1` characters, each with frequency 1 of a total
64: the character's position in `A-Z a-z 0-9 _ -`. The link context takes in ID, not the
characters.

*Encoder.* A link starts at `https://`, `http://` or `www.` and runs to the next white
space, without trailing `. , ; : ! ? ) ] } ' " » ” ’`. Tokens are matched longest first.
Candidate IDs are runs of 4 or more ID characters after the host; of the last six, the
encoder codes as IDs the choice that costs the fewest bits. A link the link model cannot
code (a character it does not have) is coded as text.

## 7. Probabilities

A model (each language's, and the link model) gives a probability for each of its `V`
symbols in each context `(a, b)`, as an integer over `ONE = 2^31`, from its counts
(section 8):

- **Order 0.** With counts `c0(x)`, `N0 = sum(c0)`, `T0` the number of symbols with a
  count: `p0(x) = (c0(x) * V + T0) * ONE / (V * (N0 + T0))`.
- **Order 1.** If the model has counts for context `b`, `c1(x)`, with `N1 = sum(c1)`,
  `T1` the number of them: `p1(x) = (c1(x) * ONE + T1 * p0(x)) / (N1 + T1)`. Otherwise
  `p1 = p0`.
- **Order 2.** If the model has counts for context `(a, b)`: they are some of the
  symbols, `E`, with counts `c2(x)`, and the context's total `N2` and number of symbols
  `T2` stored with them. For `x` in `E`: `p(x) = (c2(x) * ONE + T2 * p1(x)) / (N2 + T2)`.
  For the others, `p(x) = p1(x) * F / G` with `F = ONE - sum of p(x) over E` and
  `G = ONE - sum of p1(x) over E` (0 where either sum exceeds `ONE`, or `G` is 0).
  Otherwise `p = p1`.

(This is Witten-Bell interpolation, with Katz back-off for the order-2 entries the
tables leave out.)

## 8. Tables

The tables are the file `tables/01/tables.bin`: the bytes `41 45 4E 43` ("AENC"), the
version byte `01`, then a bit stream, most significant bit of each byte first, ending in
0s to a whole byte.

In the bit stream, every number is a number `n >= 1` in Elias gamma (as in section 6);
`count` and `gap` below are such numbers. A *list of code points* is a count, then for
each code point its gap from the one before (the first from -1). A *string* is its
length in bytes plus one, then its UTF-8 bytes, 8 bits each.

```
alphabet          list of code points
languages         count, then for each:
    name          string (ISO 639-3, or a name like hbs_Latn)
    prior         number (in halves: 2 is 1)
    model         (below, V = A + 2)
link characters   list of code points
tokens            count, then each as a string
link model        (below, V = L)
```

A *model*:

```
order 0           entries
order 1           count + 1, then for each context b: its gap from the one before
                  (the first from -1), then entries
order 2           count + 1, then for each context (a, b), as the number a * (V + 1) + b:
                  its gap from the one before (the first from -1), N2, T2, then entries
entries           count, then for each symbol with a count: its gap from the one before
                  (the first from -1), then its count
```

Contexts and symbols come in increasing order. All counts are below 2^12, so no value
in section 7 exceeds 2^64.

## 9. Test vectors

`tests/vectors.txt` holds texts and their streams. An implementation of version 01
must produce from each stream its text; this one also produces each stream from its text.
