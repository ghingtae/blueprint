//! 정규식 한 조각씩을 "여기까지 맞은 자리의 집합"으로 옮기는 작은 도구. domain 은 정규식 crate 를 쓸 수 없다(A08).
//! 조각 하나가 글을 한 번만 지나가므로 긴 명령에서도 시간이 글 길이에 비례한다.

/// `at[p]` 는 앞 조각들이 `p` 번째 글자 앞에서 끝날 수 있다는 뜻이다. 길이는 글자 수 + 1.
pub(crate) type Ends = Vec<bool>;

pub(crate) struct Text {
    chars: Vec<char>,
}

impl Text {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            chars: text.chars().collect(),
        }
    }

    /// 글의 처음이거나 `before` 인 글자의 바로 뒤.
    pub(crate) fn after(&self, before: impl Fn(char) -> bool) -> Ends {
        std::iter::once(true).chain(self.chars.iter().map(|c| before(*c))).collect()
    }

    fn none(&self) -> Ends {
        vec![false; self.chars.len() + 1]
    }

    /// 글자 하나.
    pub(crate) fn one(&self, from: &[bool], wanted: impl Fn(char) -> bool) -> Ends {
        std::iter::once(false)
            .chain(from.iter().zip(&self.chars).map(|(here, c)| *here && wanted(*c)))
            .collect()
    }

    /// `wanted` 글자가 0개 이상.
    pub(crate) fn many(&self, from: &[bool], wanted: impl Fn(char) -> bool) -> Ends {
        let mut reached = false;
        let before = std::iter::once(None).chain(self.chars.iter().map(Some));
        from.iter()
            .zip(before)
            .map(|(here, c)| {
                reached = *here || (reached && c.is_some_and(|c| wanted(*c)));
                reached
            })
            .collect()
    }

    pub(crate) fn some(&self, from: &[bool], wanted: impl Fn(char) -> bool + Copy) -> Ends {
        self.many(&self.one(from, wanted), wanted)
    }

    pub(crate) fn lit(&self, from: &[bool], word: &str) -> Ends {
        word.chars().fold(from.to_vec(), |at, wanted| self.one(&at, |c| c == wanted))
    }

    /// `words` 가운데 하나.
    pub(crate) fn any_of(&self, from: &[bool], words: &[&str]) -> Ends {
        words.iter().fold(self.none(), |at, word| either(at, &self.lit(from, word)))
    }

    /// 있어도 되고 없어도 되는 `words` 가운데 하나.
    pub(crate) fn optional(&self, from: Ends, words: &[&str]) -> Ends {
        let taken = self.any_of(&from, words);
        either(from, &taken)
    }

    /// 맞은 자리 가운데 뒤가 글의 끝이거나 `next` 인 글자인 것이 있는가.
    pub(crate) fn followed(&self, from: &[bool], next: impl Fn(char) -> bool) -> bool {
        from.iter()
            .enumerate()
            .any(|(at, here)| *here && self.chars.get(at).is_none_or(|c| next(*c)))
    }

    /// 자리마다 상태를 들고 글을 한 번 지나가는 자동자. 여러 글자로 된 묶음의 반복(`(...)*`)에 쓴다.
    /// `from` 의 자리에서 `entered` 를 켜고, `accepts` 인 상태가 있는 자리가 결과다.
    pub(crate) fn run(&self, from: &[bool], entered: u8, step: impl Fn(u8, char) -> u8, accepts: u8) -> Ends {
        let mut state = 0;
        let before = std::iter::once(None).chain(self.chars.iter().map(Some));
        from.iter()
            .zip(before)
            .map(|(here, c)| {
                state = c.map_or(0, |c| step(state, *c)) | if *here { entered } else { 0 };
                state & accepts != 0
            })
            .collect()
    }
}

pub(crate) fn either(mut one: Ends, other: &[bool]) -> Ends {
    for (a, b) in one.iter_mut().zip(other) {
        *a |= *b;
    }
    one
}

pub(crate) fn found(at: &[bool]) -> bool {
    at.contains(&true)
}
