# How the version 01 tables were made

The tables in `tables/01/tables.bin` are character statistics of 39 European languages
and of web links. This is how they were made. The tooling that made them is kept separately; with
it, the tables can be rebuilt exactly from the same sources.

## Languages

The official languages of the EU, Ukrainian, Turkish, Icelandic, Norwegian (Bokmål and
Nynorsk), Serbian, Albanian, Macedonian, Bosnian, Catalan, Basque, Welsh, Russian,
Belarusian, Georgian and Armenian. Croatian, Bosnian and Serbian in Latin script share one
model: each one's model fit the others' text to within 2%. Serbian in Cyrillic has its
own. That makes 39 models. Luxembourgish was left out: there is
almost no everyday text in it.

## Sources

| source | what | licence |
|---|---|---|
| [Tatoeba](https://tatoeba.org) | short everyday sentences | CC BY 2.0 FR |
| [Common Voice](https://github.com/common-voice/common-voice) | sentences written to be read aloud | CC0 |
| [OpenSubtitles 2018](https://opus.nlpl.eu/OpenSubtitles/corpus/version/OpenSubtitles), via [OPUS](https://opus.nlpl.eu) | film subtitle lines | per OpenSubtitles.org |
| [Wikipedia](https://huggingface.co/datasets/wikimedia/wikipedia), dump of 2023-11-01 | paragraphs | CC BY-SA 4.0 |
| [FineWeb-2](https://huggingface.co/datasets/HuggingFaceFW/fineweb-2), [FineWeb](https://huggingface.co/datasets/HuggingFaceFW/fineweb) | paragraphs of web pages, and page URLs | ODC-By 1.0 |

Per language, at most 10 million characters a source. The first three are everyday
language, the register closest to what people put in a code; Wikipedia and the web give
volume. The tables hold only counts of characters after one or two others, from which
no text can be recovered.

OpenSubtitles: P. Lison and J. Tiedemann, 2016, *OpenSubtitles2016: Extracting Large
Parallel Corpora from Movie and TV Subtitles*, LREC 2016. OPUS: J. Tiedemann, 2012,
*Parallel Data, Tools and Interfaces in OPUS*, LREC 2012.

## Cleaning

Every line was repaired or dropped by shared rules and rules per language, then checked
by reading samples of every file, language by language. In short:

- Text decoded with the wrong code page or a font hack was put right (`èujem` for
  `čujem`); text whose damage could not be undone was dropped.
- Text with its diacritics stripped was dropped (it can be made from clean text, not the
  other way round), as were look-alike letters from another script, which were put
  in the word's own script where it was clear.
- Bot-written text (Wikipedia stubs, dictation drills), lists posing as sentences, holes
  left by removed templates, subtitle debris, spam, and site boilerplate were dropped.
- Lines in another language were dropped by a character-trigram check against every
  language, with word markers for close relatives.
- A line repeated in two sources of a language was kept once.

## Training

One line in twenty was held out by a hash of its text, and test messages of about 20,
50, 150 and 500 characters were cut from the held-out lines at word boundaries. Each
model was trained on all its remaining everyday text and on Wikipedia and web text up to
2.5 times as much (at least 4 million characters).

- **Alphabet**: every character that occurs at least once per million
  characters in some language's training text, 591 characters. Capitals are characters of
  their own (a shift symbol instead cost 0.025 bits a character). The letters of DIN 91379
  were checked against it; those it lacks (Vietnamese, Sami, transliteration letters, and
  letters with combining marks) go through RAW.
- **Models**: counts of each character after the one and the two before it, with
  Witten-Bell interpolation. Each language keeps its 10,000 most informative order-2
  entries, ranked by how far they move a character's probability from order 1, either way,
  per million characters; that keeps 0.53 of the 0.55 bits a character order 2 gains over
  order 1, for 820,000 stored entries in all instead of 3.5 million.
- **Priors**: every language 1, English 4, Russian 0.5. A message in a language pays at
  most -log2(its prior share) bits for not being known in advance: 5.4 bits for most.
- **Link model**: trained the same way on 820,000
  page URLs from FineWeb and FineWeb-2 (all the languages), with each URL's origin and
  first path segment added, as codes more often hold those. Tokens: schemes, `www.`,
  domains common in codes (`youtu.be/`, `bit.ly/`, …), the commonest domains, top-level
  domains and path pieces. IDs (`dQw4w9WgXcQ`) are coded at 6 bits a character.

- **Counts** are scaled per context so that the largest is below 2^12 (each at least 1).
  That keeps the file small (1.75 MB) and every computation of SPEC.md within 64 bits, and
  it costs nothing measurable; the scaled counts are the model.
- **Weight floor**: a language's weight never falls below 1/65,536 (SPEC.md, section 4),
  the best of the floors measured, so a language can come back for a name or a quotation.

## Results

On 31,200 held-out test messages, 200 of each length in each language, all decoded back
exactly (bits per character, the version and the end included):

| length | astraencode 01 | UTF-8 |
|---|---|---|
| 20 | 3.95 | 10.0 |
| 50 | 3.32 | 10.0 |
| 150 | 3.34 | 9.9 |
| 500 | 3.25 | 9.9 |

UTF-8 is near 10 bits a character because a third of the languages use Greek, Cyrillic,
Armenian or Georgian letters, 2 or 3 bytes each. Links: `https://europa.eu` takes 31
bits (136 in UTF-8), `https://www.youtube.com/watch?v=dQw4w9WgXcQ` 107 (344).
