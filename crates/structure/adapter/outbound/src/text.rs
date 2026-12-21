//! 글을 줄로 세는 일. 언어마다 줄 끝 글자가 다르다.

/// 어떤 글자를 줄 끝으로 세는가.
#[derive(Clone, Copy)]
pub(crate) enum Newlines {
    /// CPython 토크나이저: `\n`, `\r\n`, 홀로 선 `\r`.
    Python,
    /// ECMAScript LineTerminator: 위 셋과 U+2028, U+2029.
    EcmaScript,
}

/// 줄이 시작하는 바이트 위치의 표. 파일마다 한 번 만들고 위치마다 이분 탐색한다.
pub(crate) struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub(crate) fn new(source: &str, newlines: Newlines) -> Self {
        let bytes = source.as_bytes();
        let mut starts = Vec::new();
        let mut i = 0;
        while let Some(&byte) = bytes.get(i) {
            let width = match byte {
                b'\n' => 1,
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
                b'\r' => 1,
                0xE2 if matches!(newlines, Newlines::EcmaScript)
                    && bytes.get(i + 1) == Some(&0x80)
                    && matches!(bytes.get(i + 2), Some(0xA8 | 0xA9)) =>
                {
                    3
                }
                _ => 0,
            };
            if width > 0 {
                starts.push(i + width);
            }
            i += width.max(1);
        }
        Self { starts }
    }

    /// 1부터 세는 줄 번호. 줄 끝 글자 자체는 그 글자가 끝내는 줄에 속한다.
    pub(crate) fn line_of(&self, offset: usize) -> u32 {
        u32::try_from(self.starts.partition_point(|start| *start <= offset) + 1).unwrap_or(u32::MAX)
    }
}

/// `\r\n` 과 홀로 선 `\r` 을 `\n` 으로 바꾼다. Python 이 글 파일을 읽을 때 하는 일이고, Kotlin 과 Swift 의 줄 기반 판정이 여기에 기댄다.
pub(crate) fn universal_newlines(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

/// `\n` 만 세는 줄 번호. 줄 끝을 `\n` 으로 바꾼 Kotlin, Swift 의 글에 쓴다.
pub(crate) fn line_by_newlines(text: &str, offset: usize) -> u32 {
    let before = text.as_bytes().get(..offset).unwrap_or_default();
    u32::try_from(before.iter().filter(|b| **b == b'\n').count() + 1).unwrap_or(u32::MAX)
}

/// Python 의 `str.splitlines()`. `\n` 말고도 여러 글자를 줄 끝으로 본다.
pub(crate) fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let is_break = matches!(
            c,
            '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if !is_break {
            continue;
        }
        lines.push(text.get(start..at).unwrap_or_default());
        let mut end = at + c.len_utf8();
        if c == '\r' && chars.next_if(|(_, next)| *next == '\n').is_some() {
            end += 1;
        }
        start = end;
    }
    if start < text.len() {
        lines.push(text.get(start..).unwrap_or_default());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_counted_by_each_language_s_own_line_ends() {
        let source = "a\r\nb\rc\u{2028}d\ne";
        let at = |needle: &str| source.find(needle).unwrap_or_default();
        let python = LineIndex::new(source, Newlines::Python);
        let ecma = LineIndex::new(source, Newlines::EcmaScript);
        assert_eq!([1, 2, 3, 3, 4], ["a", "b", "c", "d", "e"].map(|n| python.line_of(at(n))));
        assert_eq!([1, 2, 3, 4, 5], ["a", "b", "c", "d", "e"].map(|n| ecma.line_of(at(n))));
        assert_eq!(3, line_by_newlines(source, at("e")));
    }

    #[test]
    fn splitlines_follows_python() {
        assert_eq!(vec!["a", "b", "", "c", "d"], splitlines("a\r\nb\n\nc\u{2028}d\n"));
        assert!(splitlines("").is_empty());
    }
}
