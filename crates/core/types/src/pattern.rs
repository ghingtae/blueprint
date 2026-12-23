//! Python `fnmatch.fnmatchcase` 와 같은 패턴 일치. A09 와 A10 판정이 이 함수에 걸려 있어 `glob` 계열 crate 로 바꾸지 않는다.
//! `*` 가 `/` 도 넘는다는 점이 셸 glob 과 다르다.

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// `*`. 글자 0개 이상.
    Star,
    /// `?`. 글자 하나.
    Any,
    Literal(char),
    /// `[...]`.
    Class {
        negated: bool,
        singles: Vec<char>,
        ranges: Vec<(char, char)>,
    },
}

impl Token {
    fn accepts(&self, c: char) -> bool {
        match self {
            Self::Star | Self::Any => true,
            Self::Literal(want) => *want == c,
            Self::Class { negated, singles, ranges } => {
                (singles.contains(&c) || ranges.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c))) != *negated
            }
        }
    }
}

/// 경로 패턴. `**/` 로 시작하면 그 앞부분을 떼고 한 번 더 맞춰 본다(레포 최상위의 파일도 맞게).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    text: String,
    whole: Vec<Token>,
    without_prefix: Option<Vec<Token>>,
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            whole: translate(text),
            without_prefix: text.strip_prefix("**/").map(translate),
        }
    }

    /// 적힌 그대로만 맞춰 보는 패턴. `**/` 를 떼지 않는다. 떼는 일을 부르는 쪽이 직접 할 때 쓴다.
    pub fn as_written(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            whole: translate(text),
            without_prefix: None,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn matches(&self, path: &str) -> bool {
        self.matches_chars(&path.chars().collect::<Vec<char>>())
    }

    /// 한 경로를 여러 패턴과 견줄 때 쓴다. 경로를 글자로 푸는 일을 한 번만 한다.
    pub fn matches_chars(&self, path: &[char]) -> bool {
        accepts(&self.whole, path) || self.without_prefix.as_ref().is_some_and(|tokens| accepts(tokens, path))
    }
}

fn translate(pattern: &str) -> Vec<Token> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        i += 1;
        match c {
            '*' => {
                if tokens.last() != Some(&Token::Star) {
                    tokens.push(Token::Star);
                }
            }
            '?' => tokens.push(Token::Any),
            '[' => match class_end(&chars, i) {
                Some(end) => {
                    tokens.push(class(chars.get(i..end).unwrap_or_default()));
                    i = end + 1;
                }
                None => tokens.push(Token::Literal('[')),
            },
            _ => tokens.push(Token::Literal(c)),
        }
    }
    tokens
}

/// `[` 다음 위치에서 시작해 닫는 `]` 의 위치. 맨 앞(또는 `!` 다음)의 `]` 는 집합의 글자다.
fn class_end(chars: &[char], start: usize) -> Option<usize> {
    let mut j = start;
    if chars.get(j) == Some(&'!') {
        j += 1;
    }
    if chars.get(j) == Some(&']') {
        j += 1;
    }
    while chars.get(j).is_some_and(|c| *c != ']') {
        j += 1;
    }
    (j < chars.len()).then_some(j)
}

/// `[` 와 `]` 사이의 글. CPython `fnmatch.translate` 의 순서를 그대로 따른다. 맨 앞의 `!` 까지 넣어 범위를 조각내고,
/// 뒤집힌 범위를 뺀 다음에, 남은 글의 맨 앞이 `!` 인지 본다. 그래서 `[z-a!]` 는 `!` 만 남아 "아무 글자"가 된다.
fn class(stuff: &[char]) -> Token {
    let mut chunks: Vec<Vec<char>> = Vec::new();
    let mut start = 0;
    let mut k = if stuff.first() == Some(&'!') { 2 } else { 1 };
    while let Some(offset) = stuff.get(k..).and_then(|tail| tail.iter().position(|c| *c == '-')) {
        let hyphen = k + offset;
        chunks.push(stuff.get(start..hyphen).unwrap_or_default().to_vec());
        start = hyphen + 1;
        k = hyphen + 3;
    }
    let last = stuff.get(start..).unwrap_or_default();
    if last.is_empty() {
        match chunks.last_mut() {
            Some(chunk) => chunk.push('-'),
            None => chunks.push(Vec::new()),
        }
    } else {
        chunks.push(last.to_vec());
    }
    // 뒤집힌 범위(`z-a`)는 정규식에서 오류라 CPython 이 양 끝 글자를 빼고 이웃 조각을 잇는다.
    let mut k = chunks.len();
    while k > 1 {
        k -= 1;
        let cur = chunks.get(k).cloned().unwrap_or_default();
        if let Some(prev) = chunks.get_mut(k - 1)
            && let (Some(lo), Some(hi)) = (prev.last().copied(), cur.first().copied())
            && lo > hi
        {
            prev.pop();
            prev.extend(cur.iter().skip(1));
            chunks.remove(k);
        }
    }
    let negated = chunks.first().and_then(|first| first.first()) == Some(&'!');
    if negated && let Some(first) = chunks.first_mut() {
        first.remove(0);
    }
    // CPython 은 조각을 `-` 로 이어 정규식의 문자 집합으로 넘긴다. `!` 만 남은 첫 조각 뒤의 `-` 는 왼쪽 끝이 없어 범위가 아니라 글자다(`[^-z]`).
    let hyphen_is_literal = negated && chunks.len() > 1 && chunks.first().is_some_and(Vec::is_empty);
    if hyphen_is_literal {
        chunks.remove(0);
    }
    let mut singles = chunks.concat();
    singles.extend(hyphen_is_literal.then_some('-'));
    let ranges = chunks
        .iter()
        .zip(chunks.iter().skip(1))
        .filter_map(|(left, right)| Some((left.last().copied()?, right.first().copied()?)))
        .collect();
    Token::Class { negated, singles, ranges }
}

/// `*` 를 만나면 되돌아갈 자리를 하나만 기억하는 일치. 패턴 길이 × 글 길이를 넘지 않는다.
fn accepts(tokens: &[Token], text: &[char]) -> bool {
    let (mut t, mut c) = (0, 0);
    let mut retry: Option<(usize, usize)> = None;
    loop {
        match (tokens.get(t), text.get(c)) {
            (Some(Token::Star), _) => {
                retry = Some((t + 1, c));
                t += 1;
            }
            (Some(token), Some(ch)) if token.accepts(*ch) => {
                t += 1;
                c += 1;
            }
            (None, None) => return true,
            _ => match retry {
                Some((after_star, tried)) if tried < text.len() => {
                    retry = Some((after_star, tried + 1));
                    t = after_star;
                    c = tried + 1;
                }
                _ => return false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pattern;

    /// (패턴, 경로, CPython 3.15 의 `archcheck.glob_match` 결과). scripts 없이 다시 만들려면 같은 쌍을 Python 에 넣는다.
    const CASES: &[(&str, &str, bool)] = &[
        ("**/.env", ".env", true),
        ("**/.env", "a/b/.env", true),
        ("**/.env", "a/.envx", false),
        ("**/.env.*", ".env.local", true),
        ("**/.env.*", "x/.env", false),
        ("**/*.pem", "keys/server.pem", true),
        ("**/*.pem", "server.pem", true),
        ("**/*.pem", "server.pem.bak", false),
        ("**/.claude/settings.json", ".claude/settings.json", true),
        ("**/.claude/settings.json", "sub/.claude/settings.json", true),
        ("**/.claude/settings.json", "claude/settings.json", false),
        (
            "src/*/adapter/outbound/generated/**",
            "src/ordering/adapter/outbound/generated/types.ts",
            true,
        ),
        (
            "src/*/adapter/outbound/generated/**",
            "src/a/b/adapter/outbound/generated/x/y.ts",
            true,
        ),
        (
            "src/*/adapter/outbound/generated/**",
            "src/ordering/adapter/outbound/types.ts",
            false,
        ),
        ("*", "a/b", true),
        ("a?c", "abc", true),
        ("a?c", "a/c", true),
        ("a?c", "ac", false),
        ("[abc]x", "bx", true),
        ("[!abc]x", "bx", false),
        ("[!abc]x", "dx", true),
        ("[a-c]x", "bx", true),
        ("[a-c]x", "dx", false),
        ("[]]x", "]x", true),
        ("[!]]x", "]x", false),
        ("[x", "[x", true),
        ("[z-a]x", "zx", false),
        ("[z-a]x", "bx", false),
        ("[a-]x", "-x", true),
        ("[-a]x", "-x", true),
        ("[a-cx-z]", "y", true),
        ("[a-cx-z]", "d", false),
        ("a*b*c", "aXbYbZc", true),
        ("a*b*c", "aXbYbZ", false),
        ("", "", true),
        ("*.KEY", "a.key", false),
        ("한*", "한글", true),
        // 8차 리뷰 10번. CPython 은 뒤집힌 범위를 뺀 다음에 맨 앞의 `!` 를 본다. `[z-a!]` 는 `!` 만 남아 "아무 글자"가 된다.
        ("[z-a!]", "a", true),
        ("[z-a!]", "!", true),
        ("[z-a!]", "ax", false),
        ("**/[z-a!].ts", "x.ts", true),
        ("**/[z-a!].ts", "q/x.ts", true),
        ("[!z-a]", "a", true),
        ("[!z-a!]", "a", true),
        ("[!z-a!]", "!", false),
        ("[z-a!x]", "a", true),
        ("[z-a!x]", "x", false),
        ("[z-ab-c]", "c", true),
        ("[z-ab-c]", "a", false),
        ("[!z-ab-c]", "a", true),
        ("[!z-ab-c]", "b", false),
        ("[!b-ad-f]", "b", true),
        ("[!b-ad-f]", "e", false),
        ("[!z-a-c]", "a", true),
        ("[!z-a-c]", "-", false),
        ("[!-a]", "b", true),
        ("[!-a]", "-", false),
        ("[!--a]", "b", true),
        ("[!--a]", "A", false),
        ("[--a]", "A", true),
        ("[--a]", "b", false),
        ("[!a-c-e]", "d", true),
        ("[!a-c-e]", "-", false),
        ("[!!]", "a", true),
        ("[!!]", "!", false),
        ("[^a]", "^", true),
        ("[^a]", "b", false),
        ("[a\\]", "\\", true),
        ("[b-ad-c]", "b", false),
        ("[!]-a]", "b", true),
        ("[!]-a]", "^", false),
        // 9차 리뷰 10번. 뒤집힌 범위를 빼고 `!` 만 남은 조각 뒤의 `-` 는 범위를 잇지 못해 글자 `-` 다. `[z-a!-z]` 는 `[^-z]` 다.
        ("**/[z-a!-z].ts", "-.ts", false),
        ("**/[z-a!-z].ts", "z.ts", false),
        ("**/[z-a!-z].ts", "a.ts", true),
        ("**/[z-a!-z].ts", "!.ts", true),
        ("[z-a!-!].ts", "-.ts", false),
        ("[z-a!-!].ts", "!.ts", false),
        ("[z-a!-!].ts", "a.ts", true),
        ("[z-a!-ab-q].ts", "-.ts", false),
        ("[z-a!-ab-q].ts", "c.ts", false),
        ("[z-a!-ab-q].ts", "a.ts", false),
        ("[z-a!-ab-q].ts", "z.ts", true),
        ("[!!-z].ts", "-.ts", false),
        ("[!!-z].ts", "~.ts", true),
    ];

    #[test]
    fn matches_like_python_fnmatch() {
        for (pattern, path, want) in CASES {
            assert_eq!(*want, Pattern::new(pattern).matches(path), "{pattern:?} {path:?}");
        }
    }
}
