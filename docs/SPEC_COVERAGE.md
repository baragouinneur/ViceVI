# ViceVI Format Specification Coverage Matrix

ViceVI enforces a strict **verified-only** parsing policy: undocumented fields are never guessed. Anything outside `VERIFIED` degrades transparently to `UnverifiedRaw` (metadata + hex view + raw extract/replace) and blocks unsafe structured repacking.

| Format | Direction | Grade | Reference & Notes |
|---|---|---|---|
| `RPF9` (`9FPR`) 64B header | Read / Write | `VERIFIED` | Public `FORMAT.md`; `+0x0C` written as `0`, `+0x28` preserved (or computed for sort mask) |
| `RPF9` TOC columnar layout (A/B/C/D/E + trailer) | Read / Write | `VERIFIED` | Public `FORMAT.md`; refuses archives with unknown out-of-line columns on rebuild |
| `RPF9` AES-256-CBC table cipher (alg `0x10`) | Read / Write | `VERIFIED` | Two-stage TOC CBC + trailer CBC; keys read at runtime from user exe or `tables.bin`/`keys.bin` |
| `RPF9` AES-256-CTR striped file cipher (alg `0x11`) | Read | `VERIFIED` | `head`, `enc`/`skip` stripes, `tail`; 128-bit BE counter from byte offset |
| `RPF9` RSA-2048 double-SHA-256 signature (chunk 6) | Verify | `VERIFIED` | Over decrypted stream 1 + on-disk stream 2 + trailer, excluding `[0x10..0x18)` & 256B sig |
| `RPF9` chunk formats 2, 3, 4 | Read / Write | `VERIFIED` | Bit-exact decode/encode; zlib (`3`) and stored (`0`) |
| `RPF9` 4 storage forms + 16B resource lead | Read / Write | `VERIFIED` | Resource 16 zero lead bytes strictly validated and emitted |
| `RSC8` loose resource header | Read / Write | `VERIFIED` | 16-byte loose resource wrapper for `stream/` overrides |
| `RPF9` trailing block (chunk 5, key `0x10000003`) | Skip | `UNVERIFIED` | Key absent from retail executable; dropped on rebuild, `+0x0C = 0` |
| `RPF9` digest column (`0xB6F5BDB2C66DA2E9`) | Read / Recompute | `VERIFIED` | MurmurHash3-x64-128 seed `0x7FFFFFFF` with `len & 0xFF` finalization |
| `TTPF` (`RDS5` + `ETPF`) texture stores | Read / Replace | `VERIFIED` | `bcpack-rs/src/ttpf.rs` spec; Gfx10 4 KiB / 64 KiB detile + retile; BCPack BC1–BC7 via `fast-bcpack` |
| `.ztd` texture dictionary (type 5) | Read / Replace | `VERIFIED` | `FORMAT.md`; root/header offsets, DXGI format byte `+0x3F`, tile mode 5 (Gfx10 4 KiB) |
| BCn DDS export/import & PNG export | Read / Write | `VERIFIED` | Lossless DX10 DDS; BC1/BC3/BC4/BC5/BC7/BC6H decode; PNG→BC1/BC3/BC4/BC5/uncompressed encode |
| `PSIN` (PSO v122) binary XML | Read (DOM → XML/JSON) | `PARTIAL` | `docs/psin_format.md`; `LSCH`, `LENM`, `root_document` DOM verified. `LSNS`, `LGID`, `LRSC`, `CHKS` unverified — structured binary re-encode refused |
| `RBF0` binary UI/config XML | Read / Write | `VERIFIED` | `FORMAT.md`; round-trips elements, attributes, typed scalars, text/bytes to XML |
| `0DRP` Text Table (`.zmt` / `GXT`) | Read / Write | `VERIFIED` | `FORMAT.md`; regions `0x10`, `0xA8478889`, `0x0101`, `0x99331089` → JSON & inline edit |
| UTF-8 XML / `.meta` / JSON / text | Read / Write | `VERIFIED` | Direct text preview, line diff, lossless edit & structural patching |
| `.zdr` / `.zdd` RAGE 9 Drawables → glTF 2.0 / GLB | Read / Export | `PARTIAL` | `docs/drawable_format.md`; LOD0 format-66 & format-99 positions, octahedral normals, snorm16 UVs, clustered indices. Read-only in v1 |
| `AWC` (`ADAT`) codec `0x00` (16-bit LE PCM) | Read / Write | `VERIFIED` | `FORMAT.md`; WAV export & replacement |
| `AWC` (`ADAT`) codec `0x0B` (Opus 2 KiB pages) | Read / Write | `VERIFIED` | `FORMAT.md`; lossless Ogg Opus remux (pre-skip 312) & WAV→Opus encode |
| `AWC` (`ADAT`) codec `0x02` (Fourier IR) | Read / Export | `VERIFIED` | `FORMAT.md`; 32-bit float WAV export (read-only) |
| `AWC` (`ADAT`) codec `0x05` (XMA2) | Extract | `PARTIAL` | `FORMAT.md`; RIFF XMA (`0x0166`) extraction (no built-in decode/re-encode) |
| Bink 2 (`.bk2`), Scripts (`zscript`), Shaders (`SGD5`), World Map | Raw fallback | `UNVERIFIED` | Deferred from v1; shown in `UnverifiedRaw` inspector with hex view |
