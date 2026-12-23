//! 문서의 칸과 코드 조각. 공백의 뜻은 Python 의 `str.isspace` 다.

/// Rust 의 `char::is_whitespace` 에는 구분 문자 U+001C~U+001F 가 없다.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// 이어진 공백을 빈칸 하나로 줄인다.
fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        let space = is_space(c);
        if !space {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = space;
    }
    out
}

/// 표의 칸에 넣는 글.
pub(crate) fn cell(text: &str) -> String {
    one_line(text)
        .trim_matches(' ')
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('<', "&lt;")
}

/// 코드 조각.
pub(crate) fn code(text: &str) -> String {
    let text = one_line(text).replace('|', "\\|");
    if text.contains('`') {
        format!("`` {text} ``")
    } else {
        format!("`{text}`")
    }
}

pub(crate) fn table<const N: usize>(head: [&str; N], rows: &[[String; N]]) -> Vec<String> {
    let line = |cells: &[&str]| format!("| {} |", cells.join(" | "));
    let mut out = vec![line(&head), line(&["---"; N])];
    out.extend(rows.iter().map(|row| line(&row.each_ref().map(String::as_str))));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_stays_on_one_line_and_inside_its_column() {
        assert_eq!("첫 줄 둘째 \\| 줄 &lt;b> \\\\", cell(" 첫 줄\r\n\u{1f}둘째 | 줄\u{a0}<b> \\\n"));
        assert_eq!("`a\\|b `", code("a|b \n"));
        assert_eq!("`` a`b ``", code("a`b"));
    }
}
