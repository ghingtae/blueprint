//! Java 읽기. 구문 트리를 만들지 않고 낱말로 나눠 `package`, `import`, 코드에 적은 전체 이름, 빈 catch 를 찾는다.
//!
//! `package`, `import`, `catch` 는 예약어라 다른 뜻으로 나오지 않는다. 주석, 문자열, 텍스트 블록 안의 것은 낱말로 나눌 때 빠진다.

use structure_domain::{RawImport, SourceFacts, Unparseable};

use crate::text::LineIndex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'t> {
    Word(&'t str),
    Mark(char),
}

/// 낱말과 그 낱말이 시작하는 바이트 위치.
type Placed<'t> = (usize, Token<'t>);

pub(crate) fn facts(text: &str) -> Result<SourceFacts, Unparseable> {
    use Token::{Mark, Word};

    let lines = LineIndex::new(text);
    let tokens = tokens(text);
    // 따옴표 밖의 `\` 는 `\u0063om` 처럼 글자를 번호로 적은 것뿐이다. 이름을 잘못 읽고 통과시키지 않는다.
    if let Some((at, _)) = tokens.iter().find(|(_, token)| *token == Mark('\\')) {
        return Err(Unparseable {
            line: lines.line_of(*at),
            message: "이름을 유니코드 번호로 적었다. 글자로 적는다".to_owned(),
        });
    }
    let mut facts = SourceFacts::default();
    let mut rest = tokens.as_slice();
    while let [(at, token), tail @ ..] = rest {
        let line = lines.line_of(*at);
        rest = match (token, tail) {
            (Word("package"), _) => {
                let (name, tail) = dotted(tail);
                facts.package = Some(name);
                tail
            }
            (Word("import"), _) => {
                let named = match tail {
                    [(_, Word("static")), named @ ..] => named,
                    // `import module java.base;` 는 그 모듈이 내보내는 것을 모두 들여온다. 모듈도 이름으로 판정한다.
                    [(_, Word("module")), named @ ..] if matches!(named, [(_, Word(_)), ..]) => named,
                    _ => tail,
                };
                let (name, tail) = dotted(named);
                facts.imports.push(RawImport::JvmName { line, dotted: name });
                tail
            }
            (Word("catch"), _) => {
                if catches_nothing(tail) {
                    facts.empty_catches.push(line);
                }
                tail
            }
            (Word(_), _) => {
                let (mut name, tail) = dotted(rest);
                let class = name.iter().position(|word| word.starts_with(char::is_uppercase));
                name.truncate(class.map_or(name.len(), |at| at + 1));
                if name.len() > 1 {
                    facts.imports.push(RawImport::JvmMention { line, dotted: name });
                }
                tail
            }
            // 점 뒤의 이름은 앞의 값에 딸린 것이라 전체 이름이 아니다.
            (Mark('.'), [(_, Word(_)), ..]) => dotted(tail).1,
            (Mark(_), _) => tail,
        };
    }
    Ok(facts)
}

/// 점으로 이은 이름과 그 뒤의 낱말들. `*` 는 이름의 끝이다.
fn dotted<'s, 't>(mut tokens: &'s [Placed<'t>]) -> (Vec<String>, &'s [Placed<'t>]) {
    use Token::{Mark, Word};

    let mut name = Vec::new();
    while let [(_, Word(word)), tail @ ..] = tokens {
        name.push((*word).to_owned());
        tokens = match tail {
            [(_, Mark('.')), (_, Mark('*')), tail @ ..] => {
                name.push("*".to_owned());
                return (name, tail);
            }
            [(_, Mark('.')), next @ ..] if matches!(next, [(_, Word(_)), ..]) => next,
            _ => return (name, tail),
        };
    }
    (name, tokens)
}

/// `catch` 뒤의 낱말들. 괄호가 닫히고 바로 빈 블록이 오는가.
fn catches_nothing(after: &[Placed<'_>]) -> bool {
    let mut depth = 0usize;
    let closed = after.iter().position(|(_, token)| {
        match token {
            Token::Mark('(') => depth += 1,
            Token::Mark(')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0
    });
    let body = closed.and_then(|at| after.get(at + 1..)).unwrap_or_default();
    matches!(body, [(_, Token::Mark('{')), (_, Token::Mark('}')), ..])
}

fn tokens(text: &str) -> Vec<Placed<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let at = text.len() - rest.len();
        let length = if rest.starts_with("//") {
            rest.find(['\n', '\r']).unwrap_or(rest.len())
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.find("*/").map_or(rest.len(), |end| end + "/**/".len())
        } else if let Some(quote) = ["\"\"\"", "\"", "'"].into_iter().find(|quote| rest.starts_with(quote)) {
            quoted(rest, quote)
        } else if is_word(first) {
            let word = rest.split(|c| !is_word(c)).next().unwrap_or_default();
            found.push((at, Token::Word(word)));
            word.len()
        } else {
            if !first.is_whitespace() {
                found.push((at, Token::Mark(first)));
            }
            first.len_utf8()
        };
        rest = rest.get(length..).unwrap_or_default();
    }
    found
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// 여는 따옴표부터 닫는 따옴표까지의 길이. `\` 바로 뒤의 글자는 닫는 따옴표가 아니다. 닫히지 않으면 글의 끝까지다.
fn quoted(text: &str, quote: &str) -> usize {
    let inside = text.get(quote.len()..).unwrap_or_default();
    let mut escaped = false;
    for (at, c) in inside.char_indices() {
        let closes = !escaped && inside.get(at..).is_some_and(|rest| rest.starts_with(quote));
        if closes {
            return at + 2 * quote.len();
        }
        escaped = !escaped && c == '\\';
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Check = Result<(), Unparseable>;

    fn named(imports: &[RawImport], mentioned: bool) -> Vec<(u32, String)> {
        let names = imports.iter().filter_map(|import| match import {
            RawImport::JvmName { line, dotted } if !mentioned => Some((*line, dotted.join("."))),
            RawImport::JvmMention { line, dotted } if mentioned => Some((*line, dotted.join("."))),
            _ => None,
        });
        names.collect()
    }

    fn at(line: u32, name: &str) -> (u32, String) {
        (line, name.to_owned())
    }

    #[test]
    fn every_form_of_import_is_read_with_its_line() -> Check {
        let source = "/* 저작권\n import hidden.One; */\n@Deprecated // 주석\npackage com.team . shop\n  .ordering.domain;\r\nimport java.util.List; import java.util.Map;\rimport static com.team.shop.core.Ids.next;\nimport static com.team.shop.core.Ids.*;\nimport com.team.shop./* 가운데 */payment.*;\nimport module java.base;\nimport module.odd.Name;\nclass Order {}\n";
        let facts = facts(source)?;
        let package = facts.package.map(|name| name.join("."));
        assert_eq!(Some("com.team.shop.ordering.domain"), package.as_deref());
        let want = [
            at(6, "java.util.List"),
            at(6, "java.util.Map"),
            at(7, "com.team.shop.core.Ids.next"),
            at(8, "com.team.shop.core.Ids.*"),
            at(9, "com.team.shop.payment.*"),
            at(10, "java.base"),
            at(11, "module.odd.Name"),
        ];
        assert_eq!(want.as_slice(), named(&facts.imports, false).as_slice());
        Ok(())
    }

    #[test]
    fn text_that_is_not_code_is_not_read() -> Check {
        let source = r#"package a.b;
class Text {
    // import one.Hidden; \u0041
    String line = "import two.Hidden; \" // \\";
    char quote = '"', escaped = '\'', slash = '\\', number = '\u0041';
    String block = """
        import three.Hidden; \""" "" // com.team.shop.ordering.Hidden
        """;
    com.team.shop.payment.Seen seen;
}
"#;
        let imports = facts(source)?.imports;
        assert!(named(&imports, false).is_empty(), "{imports:?}");
        assert_eq!([at(9, "com.team.shop.payment.Seen")].as_slice(), named(&imports, true).as_slice());
        Ok(())
    }

    /// import 하지 않고 전체 이름을 적어도 같은 의존이다.
    #[test]
    fn a_full_name_in_the_code_is_read_up_to_the_class() -> Check {
        let source = "package a;\n@com.team.shop.core.Marked\nclass A extends com.team.shop.payment.domain.Base<com.team.shop.core.Id> {\n  int x = com.team.shop.payment.domain.Money.ZERO.amount();\n  @lombok.Getter Supplier<A> s = com.team.shop.core.@Nullable Id::new;\n  int y = made().com.team.shop.Field + this.items.size() + Order.Status.count;\n}\n";
        let want = [
            at(2, "com.team.shop.core.Marked"),
            at(3, "com.team.shop.payment.domain.Base"),
            at(3, "com.team.shop.core.Id"),
            at(4, "com.team.shop.payment.domain.Money"),
            at(5, "lombok.Getter"),
            at(5, "com.team.shop.core"),
            at(6, "this.items.size"),
        ];
        assert_eq!(want.as_slice(), named(&facts(source)?.imports, true).as_slice());
        Ok(())
    }

    #[test]
    fn a_catch_that_does_nothing_is_reported() -> Check {
        let source = "package a;\nclass A { void f() {\n try { g(); } catch (final IOException | Error e) { }\n try { g(); }\n catch (@Quiet(\"x\") Exception ignored) { /* 넘어간다 */ }\n try { g(); } catch (Exception e) { throw new Failed(e); }\n try { g(); } catch (Exception e) { ; }\n} }\n";
        assert_eq!(vec![3, 5], facts(source)?.empty_catches);
        Ok(())
    }

    #[test]
    fn a_name_written_in_numbers_is_not_guessed() {
        let failed = facts("package a;\nimport \\u0063om.team.shop.payment.domain.Money;\n").map_err(|e| e.line);
        assert_eq!(Err(2), failed);
    }

    #[test]
    fn a_broken_file_is_read_to_its_end() -> Check {
        for source in [
            "",
            "package",
            "import",
            "import static",
            "package a.b.",
            "class A { \"",
            "/* ",
            "'",
            "catch",
            "catch (",
            "import a.b.*",
            "a.b.c.",
        ] {
            facts(source)?;
        }
        assert_eq!(None, facts("class A {}")?.package);
        assert_eq!([at(1, "a.B")].as_slice(), named(&facts("import a.B")?.imports, false).as_slice());
        Ok(())
    }
}
