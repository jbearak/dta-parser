//! Text encodings. Release 118 and later store UTF-8. Older releases
//! store whatever single-byte code page the writer's system used; we
//! read their data as Windows-1252 unless told otherwise (see ADR 0004).
//! Labels are read with [`Encoding::Auto`], which works out each word's
//! encoding from its bytes (ADR 0048).

/// How to decode text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    Windows1252,
    Latin1,
    Utf8,
    /// Each word (a run of bytes between ASCII spaces and punctuation)
    /// on its own:
    /// UTF-8 if its bytes are valid UTF-8, with text encoded as UTF-8
    /// more than once undone; otherwise Windows-1252 or DOS code page
    /// 850, whichever reads more like words (Windows-1252 on a tie).
    Auto,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Windows1252 => "windows-1252",
            Encoding::Latin1 => "latin1",
            Encoding::Utf8 => "utf-8",
            Encoding::Auto => "auto",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "windows-1252" | "cp1252" => Some(Encoding::Windows1252),
            "latin1" | "latin-1" | "iso-8859-1" => Some(Encoding::Latin1),
            "utf-8" | "utf8" => Some(Encoding::Utf8),
            "auto" => Some(Encoding::Auto),
            _ => None,
        }
    }

    /// Append `bytes`, decoded, to `out` as UTF-8.
    pub(crate) fn decode_into(self, bytes: &[u8], out: &mut Vec<u8>) {
        if bytes.is_ascii() {
            out.extend_from_slice(bytes);
            return;
        }
        match self {
            Encoding::Utf8 => out.extend_from_slice(String::from_utf8_lossy(bytes).as_bytes()),
            Encoding::Auto => auto_into(bytes, out),
            Encoding::Latin1 | Encoding::Windows1252 => {
                let mut tmp = [0u8; 4];
                for &b in bytes {
                    let c = match (self, b) {
                        (Encoding::Windows1252, 0x80..=0x9f) => WINDOWS_1252[(b - 0x80) as usize],
                        _ => b as char,
                    };
                    out.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
                }
            }
        }
    }

    /// The length `decode_into` gives `bytes` in a single-byte
    /// encoding (UTF-8 text is its own length when valid); for `Auto`,
    /// the most it can be.
    pub(crate) fn decoded_len(self, bytes: &[u8]) -> usize {
        match self {
            Encoding::Utf8 => bytes.len(),
            Encoding::Auto => bytes.len().saturating_mul(3),
            Encoding::Latin1 | Encoding::Windows1252 => bytes
                .iter()
                .map(|&b| match (self, b) {
                    (_, 0..=0x7f) => 1,
                    (Encoding::Windows1252, 0x80..=0x9f) => WINDOWS_1252[(b - 0x80) as usize].len_utf8(),
                    _ => 2,
                })
                .sum(),
        }
    }

    pub(crate) fn decode(self, bytes: &[u8]) -> String {
        let mut out = Vec::with_capacity(bytes.len());
        self.decode_into(bytes, &mut out);
        // decode_into only appends valid UTF-8.
        String::from_utf8(out).unwrap_or_default()
    }
}

/// Windows-1252 bytes 0x80 to 0x9f. The five bytes the code page leaves
/// undefined map to the C1 control of the same number, as Latin-1 does.
const WINDOWS_1252: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
];

/// DOS code page 850 bytes 0x80 to 0xff, which DOS-era programs
/// (and the files made from their data) used for Western European text.
const CP850: [char; 128] = [
    '\u{c7}', '\u{fc}', '\u{e9}', '\u{e2}', '\u{e4}', '\u{e0}', '\u{e5}', '\u{e7}',
    '\u{ea}', '\u{eb}', '\u{e8}', '\u{ef}', '\u{ee}', '\u{ec}', '\u{c4}', '\u{c5}',
    '\u{c9}', '\u{e6}', '\u{c6}', '\u{f4}', '\u{f6}', '\u{f2}', '\u{fb}', '\u{f9}',
    '\u{ff}', '\u{d6}', '\u{dc}', '\u{f8}', '\u{a3}', '\u{d8}', '\u{d7}', '\u{192}',
    '\u{e1}', '\u{ed}', '\u{f3}', '\u{fa}', '\u{f1}', '\u{d1}', '\u{aa}', '\u{ba}',
    '\u{bf}', '\u{ae}', '\u{ac}', '\u{bd}', '\u{bc}', '\u{a1}', '\u{ab}', '\u{bb}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{c1}', '\u{c2}', '\u{c0}',
    '\u{a9}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255d}', '\u{a2}', '\u{a5}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252c}', '\u{251c}', '\u{2500}', '\u{253c}', '\u{e3}', '\u{c3}',
    '\u{255a}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256c}', '\u{a4}',
    '\u{f0}', '\u{d0}', '\u{ca}', '\u{cb}', '\u{c8}', '\u{131}', '\u{cd}', '\u{ce}',
    '\u{cf}', '\u{2518}', '\u{250c}', '\u{2588}', '\u{2584}', '\u{a6}', '\u{cc}', '\u{2580}',
    '\u{d3}', '\u{df}', '\u{d4}', '\u{d2}', '\u{f5}', '\u{d5}', '\u{b5}', '\u{fe}',
    '\u{de}', '\u{da}', '\u{db}', '\u{d9}', '\u{fd}', '\u{dd}', '\u{af}', '\u{b4}',
    '\u{ad}', '\u{b1}', '\u{2017}', '\u{be}', '\u{b6}', '\u{a7}', '\u{f7}', '\u{b8}',
    '\u{b0}', '\u{a8}', '\u{b7}', '\u{b9}', '\u{b3}', '\u{b2}', '\u{25a0}', '\u{a0}',
];

fn windows_1252(b: u8) -> char {
    match b {
        0x80..=0x9f => WINDOWS_1252[(b - 0x80) as usize],
        _ => b as char,
    }
}

fn cp850(b: u8) -> char {
    if b < 0x80 {
        b as char
    } else {
        CP850[(b - 0x80) as usize]
    }
}

/// The byte that decodes to `c` in Windows-1252, or in Latin-1 for
/// the C1 controls, if any.
fn windows_1252_byte(c: char) -> Option<u8> {
    match c as u32 {
        0..=0xff => Some(c as u8),
        _ => WINDOWS_1252.iter().position(|&w| w == c).map(|i| 0x80 + i as u8),
    }
}

/// `Encoding::Auto`: ASCII as it is, and each word (a run of bytes
/// between ASCII bytes other than letters and digits, which no UTF-8
/// character holds) decoded on its own.
fn auto_into(bytes: &[u8], out: &mut Vec<u8>) {
    let gap = |b: &u8| b.is_ascii() && !b.is_ascii_alphanumeric();
    let closers = Closers { bang: bytes.contains(&b'!'), question: bytes.contains(&b'?') };
    for word in bytes.split_inclusive(gap) {
        let (body, space) = match word.last() {
            Some(b) if gap(b) => word.split_at(word.len() - 1),
            _ => (word, &[][..]),
        };
        if body.is_ascii() {
            out.extend_from_slice(body);
        } else if let Ok(text) = std::str::from_utf8(body) {
            out.extend_from_slice(undo_double_utf8(text).as_bytes());
        } else {
            let mut tmp = [0u8; 4];
            let pick: fn(u8) -> char =
                if word_score(body, cp850, closers) > word_score(body, windows_1252, closers) { cp850 } else { windows_1252 };
            for &b in body {
                out.extend_from_slice(pick(b).encode_utf8(&mut tmp).as_bytes());
            }
        }
        out.extend_from_slice(space);
    }
}

/// `text` with UTF-8 that was read as Windows-1252 or Latin-1 and
/// encoded again (`Ã©` for `é`) undone, as many times as it was done (at
/// most four); then C1 controls, which are Windows-1252 text read as
/// Latin-1, as the Windows-1252 characters.
fn undo_double_utf8(text: &str) -> String {
    let mut text = text.to_string();
    for _ in 0..4 {
        let Some(bytes) = text.chars().map(windows_1252_byte).collect::<Option<Vec<u8>>>() else { break };
        match String::from_utf8(bytes) {
            Ok(inner) if !inner.is_ascii() && inner != text => text = inner,
            _ => break,
        }
    }
    if text.chars().any(|c| ('\u{80}'..='\u{9f}').contains(&c)) {
        text = text.chars().map(|c| if ('\u{80}'..='\u{9f}').contains(&c) { windows_1252(c as u8) } else { c }).collect();
    }
    text
}

/// Whether the text a word is in holds `!` and `?`.
#[derive(Clone, Copy)]
struct Closers {
    bang: bool,
    question: bool,
}

/// How much `word` decoded by `decode` reads like a word. For it: a
/// non-ASCII letter next to a letter, unless a rare one (`ı`, `ƒ`, `ð`,
/// `þ`); a quotation mark with a letter or
/// digit on one side only, an apostrophe between letters, or an inverted
/// `¡` or `¿` that opens it when the text has a `!` or `?` to close it
/// (and `¡` a capital after it, as code page 850 `í` starts `índice`); and, more,
/// a no-break space that starts it. Against it: a control character, a box-drawing
/// character, a symbol between two letters, an uppercase letter from
/// outside Latin-1 after a lowercase one (`problŠme`), and a lowercase
/// letter between uppercase ones (`ACCIàN`); and, less, an uppercase
/// Latin-1 letter between lowercase ones (`amÚliorÚ`), less because
/// text whose ASCII alone was lowercased has them (`profissÕes`).
fn word_score(word: &[u8], decode: fn(u8) -> char, closers: Closers) -> i32 {
    let chars: Vec<char> = word.iter().map(|&b| decode(b)).collect();
    let mut score = 0;
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii() {
            continue;
        }
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 1).copied();
        let prev = before.filter(|p| p.is_alphabetic());
        let next = after.filter(|n| n.is_alphabetic());
        let quote = matches!(c, '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}' | '\u{ab}' | '\u{bb}');
        if c.is_control() || ('\u{2500}'..='\u{25ff}').contains(&c) || c == '\u{2017}' {
            score -= 2;
        } else if c.is_alphabetic() {
            let rare = matches!(c, '\u{131}' | '\u{192}' | '\u{d0}' | '\u{f0}' | '\u{de}' | '\u{fe}');
            if !rare && (prev.is_some() || next.is_some()) {
                score += 1;
            }
            let upper_after_lower = c > '\u{ff}' && c.is_uppercase() && prev.is_some_and(char::is_lowercase);
            let lower_in_upper = c.is_lowercase() && prev.is_some_and(char::is_uppercase) && next.is_some_and(char::is_uppercase);
            if upper_after_lower || lower_in_upper {
                score -= 2;
            } else if c.is_uppercase() && prev.is_some_and(char::is_lowercase) && next.is_some_and(char::is_lowercase) {
                score -= 1;
            }
        } else if (quote && before.is_some_and(char::is_alphanumeric) != after.is_some_and(char::is_alphanumeric))
            || (c == '\u{2019}' && prev.is_some() && next.is_some())
            || (((c == '\u{a1}' && closers.bang && after.is_some_and(char::is_uppercase))
                || (c == '\u{bf}' && closers.question && after.is_some_and(char::is_alphanumeric)))
                && !before.is_some_and(char::is_alphanumeric))
        {
            score += 1;
        } else if c == '\u{a0}' && before.is_none() && after.is_some() {
            // Padding, outweighing a letter that starts a word.
            score += 2;
        } else if prev.is_some() && next.is_some() {
            score -= 1;
        }
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_code_pages() {
        let bytes = [b'a', 0xe9, 0x80];
        assert_eq!(Encoding::Windows1252.decode(&bytes), "aé€");
        assert_eq!(Encoding::Latin1.decode(&bytes), "aé\u{80}");
        assert_eq!(Encoding::Utf8.decode("é".as_bytes()), "é");
        assert_eq!(Encoding::Utf8.decode(&[0xff]), "\u{fffd}");
    }

    fn auto(bytes: &[u8]) -> String {
        Encoding::Auto.decode(bytes)
    }

    #[test]
    fn auto_reads_windows_1252() {
        assert_eq!(auto(b"atl\xe1ntico bogot\xe1"), "atlántico bogotá");
        assert_eq!(auto(b"body\x92s processes"), "body’s processes");
        assert_eq!(auto(b"caf\xe9 m\xe1s \xe0 NI\xd1O ACCI\xd3N M\xe9rida"), "café más à NIÑO ACCIÓN Mérida");
        assert_eq!(auto(b"\xabcase de sant\xe9\xbb \x96 20\x80 n\xba"), "«case de santé» – 20€ nº");
        assert_eq!(auto(b"\x93i\x94, \xa0piped krati\xc9 profiss\xd5es"), "“i”, \u{a0}piped kratiÉ profissÕes");
        assert_eq!(auto(b"am\xe9lior\xe9\xa0"), "amélioré\u{a0}");
        assert_eq!(auto(b"\xa1Hola! \xbfS\xed?"), "¡Hola! ¿Sí?");
    }

    #[test]
    fn auto_reads_code_page_850() {
        assert_eq!(auto(b"cant\xa2n ni\xa4ez p\xa3blico s\x82gou fianc\x82"), "cantón niñez público ségou fiancé");
        assert_eq!(auto(b"n\xa7 1\xa7primario \xa8Cu\xa0ntos? NI\xa5O"), "nº 1ºprimario ¿Cuántos? NIÑO");
        assert_eq!(auto(b"probl\x8ame est\xa0 h\x93pital"), "problème está hôpital");
        assert_eq!(auto(b"\x83ge"), "âge");
        assert_eq!(auto(b"\xffpublic"), "\u{a0}public");
        assert_eq!(auto(b"\xadHola! \xa8Cu\xa0l? potos\xa1"), "¡Hola! ¿Cuál? potosí");
        assert_eq!(auto(b"\xa1ndice"), "índice");
        assert_eq!(auto(b"\xadMira el \xa1ndice!"), "¡Mira el índice!");
    }

    #[test]
    fn auto_decides_word_by_word() {
        assert_eq!(auto(b"f\xedsicas, matem\xa0ticas e ingenier\xa1a"), "físicas, matemáticas e ingeniería");
        assert_eq!(auto(b"qu\xedmicas,matem\xa0ticas"), "químicas,matemáticas");
        assert_eq!(auto("body’s ".as_bytes().iter().chain(b"compr\xe9s").copied().collect::<Vec<_>>().as_slice()), "body’s comprés");
    }

    #[test]
    fn auto_undoes_double_utf8() {
        assert_eq!(auto("cafÃ©".as_bytes()), "café");
        assert_eq!(auto("bodyÃ¢â‚¬â„¢s".as_bytes()), "body’s");
        assert_eq!(auto("é ’ ñ".as_bytes()), "é ’ ñ");
        // Through Latin-1 rather than Windows-1252.
        assert_eq!(auto("bodyÃ¢Â\u{80}Â\u{99}s".as_bytes()), "body’s");
        assert_eq!(auto("body\u{92}s".as_bytes()), "body’s");
    }
}
