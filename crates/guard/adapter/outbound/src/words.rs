use std::sync::LazyLock;

use guard_application::port::WordPort;
use regex::Regex;

/// Python 의 `str.isalnum` 은 유니코드의 글자(L)와 숫자(N)다. `char::is_alphanumeric` 은 결합 부호 일부도 글자라고 한다.
static LETTER_OR_NUMBER: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}]$").ok());

pub struct UnicodeWords;

impl WordPort for UnicodeWords {
    fn is_word(&self, c: char) -> bool {
        if c.is_ascii() {
            return c.is_ascii_alphanumeric() || c == '_';
        }
        match &*LETTER_OR_NUMBER {
            Some(pattern) => pattern.is_match(c.encode_utf8(&mut [0; 4])),
            None => c.is_alphanumeric(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_what_python_calls_word_characters() {
        for c in ['a', '7', '_', '한', 'é', '½', '²'] {
            assert!(UnicodeWords.is_word(c), "{c:?}");
        }
        // 결합 부호와 동그라미 글자는 `\w` 가 아니다.
        for c in ['-', ' ', '\u{93e}', '\u{345}', 'Ⓐ', '\u{e000}'] {
            assert!(!UnicodeWords.is_word(c), "{c:?}");
        }
    }
}
