//! Turkish-aware alphabetical ordering for file and folder names.

/// Case-insensitive sort key following the Turkish alphabet:
/// `c < ç`, `g < ğ`, `h < ı < i`, `o < ö`, `s < ş`, `u < ü`.
///
/// Each character maps to `2 * base letter`, plus one for the variant that
/// comes right after that letter. Other accented Latin letters sort as their
/// base letter. Decomposed characters (`c` + combining cedilla, as macOS writes
/// file names) give the same key as precomposed ones.
pub fn sort_key(s: &str) -> Vec<u32> {
    let plain = |c: char| c as u32 * 2;
    let after = |c: char| c as u32 * 2 + 1;

    let mut key: Vec<u32> = Vec::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ı' | 'I' => key.push(plain('i')),
            'i' | 'İ' => key.push(after('i')),
            'ç' | 'Ç' => key.push(after('c')),
            'ğ' | 'Ğ' => key.push(after('g')),
            'ö' | 'Ö' => key.push(after('o')),
            'ş' | 'Ş' => key.push(after('s')),
            'ü' | 'Ü' => key.push(after('u')),
            // Combining marks modify the previous letter.
            '\u{0300}'..='\u{036f}' => {
                if let Some(last) = key.last_mut() {
                    let turkish = match c {
                        '\u{0327}' => *last == plain('c') || *last == plain('s'),
                        '\u{0306}' => *last == plain('g'),
                        '\u{0308}' => *last == plain('o') || *last == plain('u'),
                        '\u{0307}' => *last == plain('i'),
                        _ => false,
                    };
                    if turkish {
                        *last += 1;
                    }
                }
            }
            _ => key.extend(c.to_lowercase().map(|l| plain(strip_accent(l)))),
        }
    }
    key
}

fn strip_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' => 'o',
        'ù' | 'ú' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_turkish_alphabet() {
        let sorted = [
            "Ceza", "Çağla", "Duman", "Gece", "Ğ", "Hadise", "Işık", "İzel", "Kâğıt", "Kaz",
            "Orhan", "Öykü", "Sıla", "Şebnem", "Teoman", "Uzun", "Ülkü", "Vega", "Zakkum",
        ];
        let mut names = sorted;
        names.reverse();
        names.sort_by_key(|n| sort_key(n));
        assert_eq!(names, sorted);
    }

    #[test]
    fn ignores_case() {
        assert_eq!(sort_key("ÇAĞLA IŞIK İZ"), sort_key("çağla ışık iz"));
    }

    #[test]
    fn decomposed_equals_precomposed() {
        assert_eq!(
            sort_key("C\u{327}ag\u{306}la S\u{327}o\u{308}u\u{308}I\u{307}"),
            sort_key("Çağla Şöüİ")
        );
    }
}
