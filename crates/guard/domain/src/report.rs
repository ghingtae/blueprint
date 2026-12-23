//! 리뷰 보고서의 꼴과 글 보고서의 판정. `scripts/evidence.sh` 의 passed() 를 옮긴 것이다.
//! 공백은 ASCII 의 `[:space:]` 다(C 로케일의 tr 과 grep). 로케일에 따라 판정이 달라지지 않는다.

/// Codex 는 JSON 으로, 에이전트는 마지막 줄로 판정을 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// 첫 글자가 `{` 다. 판정은 JSON 을 읽는 쪽이 한다.
    Json,
    Text {
        passed: bool,
    },
}

const PASS: &str = "머지해도된다";

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

impl Report {
    pub fn read(bytes: &[u8]) -> Self {
        // NUL 이 든 파일을 grep 은 글로 읽지 않는다.
        if bytes.contains(&0) {
            return Self::Text { passed: false };
        }
        if bytes.iter().find(|byte| !is_space(**byte)) == Some(&b'{') {
            return Self::Json;
        }
        let last = bytes
            .split(|byte| *byte == b'\n')
            .rfind(|line| !line.iter().all(|byte| is_space(*byte)));
        let passed = last.is_some_and(|line| {
            line.iter()
                .copied()
                .filter(|byte| !is_space(*byte) && !matches!(byte, b'*' | b'.'))
                .eq(PASS.bytes())
        });
        Self::Text { passed }
    }
}
