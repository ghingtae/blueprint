//! Java 읽기. 구문 트리를 만들지 않고 낱말로 나눠 `package`, `import`, 코드에 적은 전체 이름, 빈 catch 를 찾는다.
//!
//! `package`, `import`, `catch` 는 예약어라 다른 뜻으로 나오지 않는다. 주석, 문자열, 텍스트 블록 안의 것은 낱말로 나눌 때 빠진다.

use std::collections::BTreeSet;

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
    let values = values(&tokens);
    let mut facts = SourceFacts::default();
    let mut before = Mark(';');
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
                if let [first, .., last] = name.as_slice() {
                    let in_package = names_a_class(last) && (names_a_type(before, tail) || !values.contains(first.as_str()));
                    facts.imports.push(if in_package {
                        RawImport::JvmName { line, dotted: name }
                    } else {
                        RawImport::JvmMention { line, dotted: name }
                    });
                }
                tail
            }
            // 점 뒤의 이름은 앞의 값에 딸린 것이라 전체 이름이 아니다.
            (Mark('.'), [(_, Word(_)), ..]) => dotted(tail).1,
            (Mark(_), _) => tail,
        };
        before = *token;
    }
    Ok(facts)
}

/// Java 의 클래스 이름처럼 생겼는가. `MAX_SIZE` 같은 상수는 아니다.
fn names_a_class(name: &str) -> bool {
    name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase)
}

/// 이름이 타입만 올 수 있는 자리에 있는가. `new a.B()`, `@a.B`, `a.B name` 은 `a` 라는 값이 있어도 package 의 이름이다.
fn names_a_type(before: Token<'_>, after: &[Placed<'_>]) -> bool {
    use Token::{Mark, Word};

    matches!(before, Mark('@') | Word("new" | "extends" | "implements" | "throws" | "instanceof"))
        || matches!(after, [(_, Word(next)), ..] if *next != "instanceof")
}

/// 값을 가리킬 수 있는 낱말. 점 없이 홀로 나온 낱말은 모두 넣는다. `that.Count` 의 `that` 은 어딘가에 홀로 나와 선언되고, package 이름의 첫 낱말에는 늘 점이 붙는다.
/// `import static a.B.limits;` 로 들여온 `limits` 는 선언이 이 파일에 없으므로 따로 넣는다.
fn values<'t>(tokens: &[Placed<'t>]) -> BTreeSet<&'t str> {
    use Token::{Mark, Word};

    let dot = |at: Option<usize>| at.and_then(|at| tokens.get(at)).is_some_and(|(_, token)| *token == Mark('.'));
    let alone = tokens.iter().enumerate().filter_map(|(at, (_, token))| match token {
        Word(word) if !dot(at.checked_sub(1)) && !dot(Some(at + 1)) => Some(*word),
        _ => None,
    });
    let brought_in = tokens
        .split(|(_, token)| *token == Mark(';'))
        .filter_map(|statement| match statement {
            [(_, Word("import")), (_, Word("static")), .., (_, Word(name))] => Some(*name),
            _ => None,
        });
    alone.chain(brought_in).chain(["this", "super"]).collect()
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
        } else if first.is_ascii_digit() {
            // `1.E5f`, `0x1.Fp-2` 의 점과 글자는 이름이 아니다.
            found.push((at, Token::Mark(first)));
            rest.find(|c| !is_word(c) && c != '.').unwrap_or(rest.len())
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
        assert_eq!([at(9, "com.team.shop.payment.Seen")].as_slice(), named(&imports, false).as_slice());
        assert!(named(&imports, true).is_empty(), "{imports:?}");
        Ok(())
    }

    /// import 하지 않고 전체 이름을 적어도 같은 의존이다.
    #[test]
    fn a_full_name_in_the_code_is_read_up_to_the_class() -> Check {
        let source = "package a;\n@com.team.shop.core.Marked\nclass A extends com.team.shop.payment.domain.Base<com.team.shop.core.Id> {\n  int x = com.team.shop.payment.domain.Money.ZERO.amount();\n  @lombok.Getter Supplier<A> s = com.team.shop.core.@Nullable Id::new;\n  int y = made().com.team.shop.Field + this.items.size() + Order.Status.count;\n}\n";
        let imports = facts(source)?.imports;
        let classes = [
            at(2, "com.team.shop.core.Marked"),
            at(3, "com.team.shop.payment.domain.Base"),
            at(3, "com.team.shop.core.Id"),
            at(4, "com.team.shop.payment.domain.Money"),
            at(5, "lombok.Getter"),
        ];
        assert_eq!(classes.as_slice(), named(&imports, false).as_slice());
        assert_eq!(
            [at(5, "com.team.shop.core"), at(6, "this.items.size")].as_slice(),
            named(&imports, true).as_slice()
        );
        Ok(())
    }

    /// 필드와 메서드의 이름이 대문자로 시작해도 값에 딸린 이름이지 라이브러리가 아니다.
    #[test]
    fn a_member_of_a_value_is_not_a_class_in_a_package() -> Check {
        let source = "package a;\nclass Kem extends Base {\n  final int Count;\n  Kem(int Count) { this.Count = Count; super.Reset(); }\n  int sum(Kem that, List<Kem> all) {\n    if (that.Count instanceof Integer) all.forEach(one -> one.Reset());\n    return that.Count + 0x1.Fp-2 + 1.E5f + .5e3 + 1_000.5f;\n  }\n}\n";
        let imports = facts(source)?.imports;
        assert!(named(&imports, false).is_empty(), "{imports:?}");
        let members = [
            at(4, "this.Count"),
            at(4, "super.Reset"),
            at(6, "that.Count"),
            at(6, "all.forEach"),
            at(6, "one.Reset"),
            at(7, "that.Count"),
        ];
        assert_eq!(members.as_slice(), named(&imports, true).as_slice());
        Ok(())
    }

    /// static import 한 필드는 이 파일에 선언이 없어도 값이다.
    #[test]
    fn a_statically_imported_field_is_a_value() -> Check {
        let source = "package a;\nimport static a.Defaults.limits;\nimport static a.Wide.*;\nclass More {\n  int f() { return limits.Count + other.Count; }\n}\n";
        let imports = facts(source)?.imports;
        let classes = [at(2, "a.Defaults.limits"), at(3, "a.Wide.*"), at(5, "other.Count")];
        assert_eq!(classes.as_slice(), named(&imports, false).as_slice());
        assert_eq!([at(5, "limits.Count")].as_slice(), named(&imports, true).as_slice());
        Ok(())
    }

    /// `org` 라는 필드가 있어도 타입이 올 자리에 적은 `org.…` 는 package 다.
    #[test]
    fn a_type_is_a_class_even_when_a_value_has_the_same_first_word() -> Check {
        let source = "package a;\n@org.x.Marked\nclass Team extends org.x.Base implements org.x.Port {\n  String org;\n  org.x.Field field = new org.x.Made();\n  void f(Object o) throws org.x.Failed { if (o instanceof org.x.Kind) g(org.x.Hidden); }\n}\n";
        let imports = facts(source)?.imports;
        let classes = [
            at(2, "org.x.Marked"),
            at(3, "org.x.Base"),
            at(3, "org.x.Port"),
            at(5, "org.x.Field"),
            at(5, "org.x.Made"),
            at(6, "org.x.Failed"),
            at(6, "org.x.Kind"),
        ];
        assert_eq!(classes.as_slice(), named(&imports, false).as_slice());
        assert_eq!([at(6, "org.x.Hidden")].as_slice(), named(&imports, true).as_slice());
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
