"""Astraencode, version 01: short text to bits and back.

A stream is the version (2 bits, 01) and one arithmetic-coded sequence of symbols:

  a character of the alphabet, or END, predicted by a mixture of language models: each
      model predicts the next character from the two before; the character is coded with
      the models' weighted average, and each model's weight is then multiplied by the
      probability it gave, so the language of the text takes over within a few characters;
  RAW, then a run of characters outside the alphabet as UTF-8 bytes, then the byte FF
      (never part of UTF-8);
  LINK, then a link coded by the link model until its END: its symbols are characters,
      tokens (https://, www., common domains and path pieces) and ID, after which come an
      ID's length (Elias gamma) and its characters (A-Z a-z 0-9 _ -, 6 bits each).

RAW always has the probability RAW_SHARE; LINK has LINK_SHARE at the start of the text,
after a space, and elsewhere; the alphabet and END share the rest in the mixture's
proportions. RAW and LINK leave the mixture's weights as they were. A link model starts
afresh for every link.

The tables are in tables/01 (see TABLES.md). The coder works on integers (frequencies
summing to at most 2^24, a 48-bit range), so encoder and decoder agree exactly; the
probabilities are floats here, which the specification will replace by fixed point.

  from astraencode import Codec
  codec = Codec()
  bits = codec.encode('Hello!')        # [0, 1, ...]
  codec.decode(bits)                   # 'Hello!'
"""

import gzip
import itertools
import json
import math
import re
from pathlib import Path

import numpy as np

TABLES = Path(__file__).resolve().parents[2] / 'tables'
VERSION = '01'
START, END, RAW = '\x02', '\x03', '\x05'
RAW_SHARE = 1 / 1024
LINK_SHARE = {'start': 1 / 4, 'space': 1 / 250, 'else': 1 / 1024}
TOTAL = 1 << 24
PRECISION = 48
ID_CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-'
ID, MARK = chr(0xEFFFF), '\x07'
LINK_PATTERN = re.compile(r'(?:https?://|www\.)\S+')
LINK_TRAILING = '.,;:!?)]}\'"»”’'
ID_SEGMENT = re.compile(r'[A-Za-z0-9_-]{4,}')


class Encoder:
    def __init__(self):
        self.low, self.high, self.pending, self.bits = 0, (1 << PRECISION) - 1, 0, []

    def emit(self, bit):
        self.bits.append(bit)
        self.bits += [1 - bit] * self.pending
        self.pending = 0

    def code(self, start, end, total):
        span = self.high - self.low + 1
        self.high = self.low + span * end // total - 1
        self.low = self.low + span * start // total
        half, quarter = 1 << (PRECISION - 1), 1 << (PRECISION - 2)
        while True:
            if self.high < half:
                self.emit(0)
            elif self.low >= half:
                self.emit(1)
                self.low -= half
                self.high -= half
            elif self.low >= quarter and self.high < 3 * quarter:
                self.pending += 1
                self.low -= quarter
                self.high -= quarter
            else:
                break
            self.low, self.high = 2 * self.low, 2 * self.high + 1

    def finish(self):
        self.pending += 1
        self.emit(0 if self.low < 1 << (PRECISION - 2) else 1)
        return self.bits


class Decoder:
    def __init__(self, bits):
        self.bits, self.at = bits, 0
        self.low, self.high, self.value = 0, (1 << PRECISION) - 1, 0
        for _ in range(PRECISION):
            self.value = 2 * self.value + self.next()

    def next(self):
        self.at += 1
        return self.bits[self.at - 1] if self.at <= len(self.bits) else 0

    def target(self, total):
        span = self.high - self.low + 1
        return ((self.value - self.low + 1) * total - 1) // span

    def consume(self, start, end, total):
        span = self.high - self.low + 1
        self.high = self.low + span * end // total - 1
        self.low = self.low + span * start // total
        half, quarter = 1 << (PRECISION - 1), 1 << (PRECISION - 2)
        while True:
            if self.high < half:
                pass
            elif self.low >= half:
                self.low -= half
                self.high -= half
                self.value -= half
            elif self.low >= quarter and self.high < 3 * quarter:
                self.low -= quarter
                self.high -= quarter
                self.value -= quarter
            else:
                break
            self.low, self.high = 2 * self.low, 2 * self.high + 1
            self.value = 2 * self.value + self.next()


def frequencies(p):
    """Integer frequencies for a probability vector: every symbol at least 1."""
    f = np.floor(p * (TOTAL - len(p))).astype(np.int64) + 1
    cum = np.concatenate([[0], np.cumsum(f)])
    return cum, int(cum[-1])


def put(enc, p, i):
    cum, total = frequencies(p)
    enc.code(int(cum[i]), int(cum[i + 1]), total)


def get(dec, p):
    cum, total = frequencies(p)
    i = int(np.searchsorted(cum, dec.target(total), side='right')) - 1
    dec.consume(int(cum[i]), int(cum[i + 1]), total)
    return i


def put_uniform(enc, value, n):
    enc.code(value, value + 1, n)


def get_uniform(dec, n):
    v = dec.target(n)
    dec.consume(v, v + 1, n)
    return v




class Model:
    """A language or link model's probability vector over a symbol list, per context of two
    symbols: Witten-Bell interpolation of orders 0 and 1, and the kept order-2 entries, a
    character without one in a kept context getting its order-1 probability scaled so the
    context sums to one."""

    def __init__(self, path, symbols):
        t = json.loads(gzip.decompress(path.read_bytes()))
        self.size, self.order1_counts, self.order2 = t['size'], t['order1'], t['order2']
        self.symbols = symbols
        self.index = {c: i for i, c in enumerate(symbols)}
        n0, t0, counts = t['order0']['']
        p0 = np.full(len(symbols), t0 / self.size)
        for c, n in counts.items():
            if c in self.index:
                p0[self.index[c]] += n
        self.p0 = p0 / (n0 + t0)
        self.p1, self.cache = {}, {}

    def order1(self, b):
        v = self.p1.get(b)
        if v is None:
            entry = self.order1_counts.get(b)
            if entry is None:
                v = self.p0
            else:
                n, types, counts = entry
                v = types * self.p0
                for c, k in counts.items():
                    if c in self.index:
                        v[self.index[c]] += k
                v = v / (n + types)
            self.p1[b] = v
        return v

    def __call__(self, ctx):
        v = self.cache.get(ctx)
        if v is None:
            p1 = self.order1(ctx[-1])
            entry = self.order2.get(ctx)
            if entry is None:
                v = p1
            else:
                n, types, counts = entry
                kept = {self.index[c]: (k + types * p1[self.index[c]]) / (n + types)
                        for c, k in counts.items() if c in self.index}
                alpha = (1 - sum(kept.values())) / (1 - sum(p1[i] for i in kept))
                v = alpha * p1
                for i, p in kept.items():
                    v[i] = p
            self.cache[ctx] = v
        return v


def gamma_bits(n):
    return 2 * int(math.log2(n + 1)) + 1


class Codec:
    def __init__(self, version=VERSION, tables=TABLES):
        root = tables / version
        meta = json.loads((root / 'languages.json').read_text(encoding='utf-8'))
        self.names = list(meta)
        prior = np.array([meta[n]['prior'] for n in self.names])
        self.log_prior = np.log(prior / prior.sum())
        self.letters = list((root / 'alphabet.txt').read_text(encoding='utf-8')) + [END]
        self.index = {c: i for i, c in enumerate(self.letters)}
        # Language models also know RAW (a run outside the alphabet), as a context.
        symbols = self.letters + [RAW]
        self.models = [Model(root / 'models' / f'{n}.json.gz', symbols) for n in self.names]
        tokens = (root / 'link_tokens.txt').read_text(encoding='utf-8').splitlines()
        self.table = {t: chr(0xF0000 + i) for i, t in enumerate(tokens)}
        self.untoken = {v: k for k, v in self.table.items()}
        link = json.loads(gzip.decompress((root / 'link.json.gz').read_bytes()))
        self.link_symbols = sorted(set(link['order0'][''][2]) | set(self.table.values()) | {ID, END})
        self.link = Model(root / 'link.json.gz', self.link_symbols)
        self.longest = max(map(len, self.table))

    # The top level: the alphabet and END by the mixture, RAW and LINK by fixed shares.
    def top(self, logw, ctx, where):
        w = np.exp(logw - np.logaddexp.reduce(logw))
        matrix = np.stack([m(ctx)[:-1] for m in self.models])
        matrix /= matrix.sum(axis=1, keepdims=True)
        mix = w @ matrix
        link = LINK_SHARE[where]
        return np.concatenate([(1 - RAW_SHARE - link) * mix, [RAW_SHARE, link]]), matrix

    def pieces(self, text):
        """The text as ('char', c), ('raw', run) and ('link', (url, symbols, ids)) pieces."""
        out, i = [], 0
        for m in LINK_PATTERN.finditer(text):
            url = m.group().rstrip(LINK_TRAILING)
            coding = self.link_coding(url)
            if coding is None:
                continue
            out += self.plain(text[i:m.start()])
            out.append(('link', (url, *coding)))
            i = m.start() + len(url)
        return out + self.plain(text[i:])

    def plain(self, text):
        """Characters, and runs of characters outside the alphabet; spaces between two such
        runs (words in Hebrew, say) stay in the run."""
        out = []
        for c in text:
            if c in self.index and c != END:
                out.append(('char', c))
            elif out and out[-1][0] == 'raw':
                out[-1] = ('raw', out[-1][1] + c)
            elif len(out) >= 2 and out[-1] == ('char', ' ') and out[-2][0] == 'raw':
                out[-2:] = [('raw', out[-2][1] + ' ' + c)]
            else:
                out.append(('raw', c))
        return out

    # Links.
    def tokenize(self, url):
        out, i = [], 0
        while i < len(url):
            for k in range(min(self.longest, len(url) - i), 1, -1):
                t = self.table.get(url[i:i + k])
                if t:
                    out.append(t)
                    i += k
                    break
            else:
                out.append(ID if url[i] == MARK else url[i])
                i += 1
        return ''.join(out)

    @staticmethod
    def segments(url):
        """Spans that could be coded as IDs: runs of ID characters after the host."""
        start = url.find('/', url.find('//') + 2) if '//' in url else url.find('/')
        return [] if start < 0 else [m.span() for m in ID_SEGMENT.finditer(url, start)]

    def link_cost(self, symbols):
        s = START * 2 + symbols + END
        return -sum(math.log2(self.link(s[i - 2:i])[self.link.index[s[i]]]) for i in range(2, len(s)))

    def link_coding(self, url):
        """The link's cheapest coding: its symbols and the IDs among them; None if the link
        model cannot code it."""
        spans = self.segments(url)[-6:]
        best = None
        for k in range(len(spans) + 1):
            for chosen in itertools.combinations(spans, k):
                marked, last = [], 0
                for a, b in chosen:
                    marked += [url[last:a], MARK]
                    last = b
                s = self.tokenize(''.join(marked + [url[last:]]))
                if not all(c in self.link.index for c in s):
                    continue
                cost = self.link_cost(s) + sum(gamma_bits(b - a) + 6 * (b - a) for a, b in chosen)
                if best is None or cost < best[0]:
                    best = (cost, s, [url[a:b] for a, b in chosen])
        return None if best is None else best[1:]

    def context(self, ctx, text):
        return ''.join(c if c in self.index else RAW for c in (ctx + text)[-2:])

    def encode(self, text):
        """The text as a list of bits."""
        enc = Encoder()
        logw, ctx, where = self.log_prior.copy(), START * 2, 'start'
        for kind, value in self.pieces(text):
            p, matrix = self.top(logw, ctx, where)
            if kind == 'char':
                i = self.index[value]
                put(enc, p, i)
                logw += np.log(matrix[:, i])
                logw -= np.logaddexp.reduce(logw)
                ctx = ctx[1:] + value
            elif kind == 'raw':
                put(enc, p, len(self.letters))
                for b in value.encode() + b'\xff':
                    put_uniform(enc, b, 256)
                ctx = ctx[1:] + RAW
            else:
                url, symbols, ids = value
                put(enc, p, len(self.letters) + 1)
                ids = iter(ids)
                s = START * 2
                for c in symbols + END:
                    put(enc, self.link(s[-2:]), self.link.index[c])
                    s += c
                    if c == ID:
                        ident = next(ids)
                        bits = bin(len(ident) + 1)[2:]
                        for b in '0' * (len(bits) - 1) + bits:
                            put_uniform(enc, int(b), 2)
                        for ch in ident:
                            put_uniform(enc, ID_CHARS.index(ch), 64)
                ctx = self.context(ctx, url)
            where = 'space' if kind == 'char' and value == ' ' else 'else'
        p, _ = self.top(logw, ctx, where)
        put(enc, p, self.index[END])
        return [int(b) for b in VERSION] + enc.finish()

    def decode(self, bits):
        """The text of a list of bits."""
        if ''.join(map(str, bits[:2])) != VERSION:
            raise ValueError(f'not an astraencode {VERSION} stream')
        dec = Decoder(bits[2:])
        out = []
        logw, ctx, where = self.log_prior.copy(), START * 2, 'start'
        while True:
            p, matrix = self.top(logw, ctx, where)
            i = get(dec, p)
            if i < len(self.letters):
                c = self.letters[i]
                if c == END:
                    return ''.join(out)
                out.append(c)
                logw += np.log(matrix[:, i])
                logw -= np.logaddexp.reduce(logw)
                ctx = ctx[1:] + c
                where = 'space' if c == ' ' else 'else'
            elif i == len(self.letters):
                raw = bytearray()
                while (b := get_uniform(dec, 256)) != 0xFF:
                    raw.append(b)
                out.append(raw.decode())
                ctx = ctx[1:] + RAW
                where = 'else'
            else:
                s, url = START * 2, []
                while (c := self.link_symbols[get(dec, self.link(s[-2:]))]) != END:
                    s += c
                    if c == ID:
                        zeros = 0
                        while get_uniform(dec, 2) == 0:
                            zeros += 1
                        n = 1
                        for _ in range(zeros):
                            n = 2 * n + get_uniform(dec, 2)
                        url.append(''.join(ID_CHARS[get_uniform(dec, 64)] for _ in range(n - 1)))
                    else:
                        url.append(self.untoken.get(c, c))
                url = ''.join(url)
                out.append(url)
                ctx = self.context(ctx, url)
                where = 'else'
