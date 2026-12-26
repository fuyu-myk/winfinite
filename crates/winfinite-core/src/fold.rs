//! Case and width folding for name matching, with optional kana folding.

/// Lowercases and maps full-width ASCII and half-width katakana to their standard forms.
pub fn fold_into(name: &[u8], out: &mut Vec<u8>) {
    if name.is_ascii() {
        out.extend(name.iter().map(u8::to_ascii_lowercase));
        return;
    }
    for chunk in name.utf8_chunks() {
        let mut chars = chunk.valid().chars().peekable();
        while let Some(c) = chars.next() {
            let wide = widen(c);
            let composed = match chars.peek() {
                Some('\u{FF9E}') => voiced(wide),
                Some('\u{FF9F}') => semi_voiced(wide),
                _ => None,
            };
            if composed.is_some() {
                chars.next();
            }
            push_lower(composed.unwrap_or(wide), out);
        }
        out.extend_from_slice(chunk.invalid());
    }
}

pub fn fold(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    fold_into(name, &mut out);
    out
}

/// Maps hiragana to katakana. Expects text that has already been through [`fold_into`].
pub fn fold_kana_into(folded: &[u8], out: &mut Vec<u8>) {
    for chunk in folded.utf8_chunks() {
        for c in chunk.valid().chars() {
            push(hiragana_to_katakana(c), out);
        }
        out.extend_from_slice(chunk.invalid());
    }
}

pub fn has_kana(folded: &[u8]) -> bool {
    folded
        .utf8_chunks()
        .flat_map(|chunk| chunk.valid().chars())
        .any(|c| matches!(c, '\u{3041}'..='\u{3096}' | '\u{309D}' | '\u{309E}' | '\u{30A1}'..='\u{30F6}' | '\u{30FD}' | '\u{30FE}'))
}

fn push(c: char, out: &mut Vec<u8>) {
    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

fn push_lower(c: char, out: &mut Vec<u8>) {
    if c == 'ς' {
        push('σ', out);
        return;
    }
    for lower in c.to_lowercase() {
        push(lower, out);
    }
}

fn hiragana_to_katakana(c: char) -> char {
    match c {
        '\u{3041}'..='\u{3096}' | '\u{309D}' | '\u{309E}' => {
            char::from_u32(c as u32 + 0x60).unwrap_or(c)
        }
        _ => c,
    }
}

const HALF_WIDTH_KATAKANA: [char; 63] = [
    '。', '「', '」', '、', '・', 'ヲ', 'ァ', 'ィ', 'ゥ', 'ェ', 'ォ', 'ャ', 'ュ', 'ョ', 'ッ', 'ー',
    'ア', 'イ', 'ウ', 'エ', 'オ', 'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ',
    'チ', 'ツ', 'テ', 'ト', 'ナ', 'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ',
    'ム', 'メ', 'モ', 'ヤ', 'ユ', 'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ン', '\u{3099}',
    '\u{309A}',
];

fn widen(c: char) -> char {
    match c {
        '\u{3000}' => ' ',
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{FF61}'..='\u{FF9F}' => HALF_WIDTH_KATAKANA[c as usize - 0xFF61],
        _ => c,
    }
}

fn voiced(c: char) -> Option<char> {
    match c {
        'カ' | 'キ' | 'ク' | 'ケ' | 'コ' | 'サ' | 'シ' | 'ス' | 'セ' | 'ソ' | 'タ' | 'チ'
        | 'ツ' | 'テ' | 'ト' | 'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => {
            char::from_u32(c as u32 + 1)
        }
        'ウ' => Some('ヴ'),
        _ => None,
    }
}

fn semi_voiced(c: char) -> Option<char> {
    match c {
        'ハ' | 'ヒ' | 'フ' | 'ヘ' | 'ホ' => char::from_u32(c as u32 + 2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn folded(s: &str) -> String {
        String::from_utf8(fold(s.as_bytes())).unwrap()
    }

    fn kana(s: &str) -> String {
        let mut out = Vec::new();
        fold_kana_into(&fold(s.as_bytes()), &mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn folds_case() {
        assert_eq!(folded("Report.PDF"), "report.pdf");
        assert_eq!(folded("ÀÉÎ Straße ΣΑΣ"), "àéî straße σασ");
        assert_eq!(folded("ΟΔΟΣ"), folded("οδος"));
    }

    #[test]
    fn folds_width() {
        assert_eq!(folded("ＡＢＣ１２３　ｘ"), "abc123 x");
        assert_eq!(folded("ｶﾞｷﾞﾊﾟｳﾞｱ"), "ガギパヴア");
        assert_eq!(folded("ｱﾞ"), "ア\u{3099}");
    }

    #[test]
    fn kana_folding_is_separate() {
        assert_ne!(folded("さくら"), folded("サクラ"));
        assert_eq!(kana("さくら"), kana("ｻｸﾗ"));
        assert!(has_kana("さ".as_bytes()));
        assert!(!has_kana("桜 sakura".as_bytes()));
    }

    #[test]
    fn keeps_unpaired_surrogates() {
        assert_eq!(fold(b"A\xED\xA0\x80B"), b"a\xED\xA0\x80b");
    }

    proptest! {
        #[test]
        fn folding_is_idempotent(s in "\\PC{0,40}") {
            let once = fold(s.as_bytes());
            prop_assert_eq!(fold(&once), once);
        }

        #[test]
        fn any_bytes_are_accepted(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            fold(&bytes);
        }
    }
}
