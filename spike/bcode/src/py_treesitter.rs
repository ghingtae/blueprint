use tree_sitter::{Node, Parser};

use crate::probe::{Parsed, PyImport, PyImportKind};

/// tree-sitter 는 오류가 있어도 트리를 만든다. ERROR 나 MISSING 노드가 하나라도 있으면 구문 오류로 본다.
/// 대상 버전 개념이 없어 `_version` 은 쓰지 못한다.
pub fn imports(source: &str, _version: Option<(u8, u8)>) -> Parsed<Vec<PyImport>> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .expect("tree-sitter-python 문법 버전이 런타임과 맞지 않는다");
    let Some(tree) = parser.parse(source, None) else {
        return Parsed::SyntaxError {
            line: 0,
            message: "tree-sitter 가 트리를 만들지 못했다".into(),
        };
    };
    let root = tree.root_node();
    if root.has_error() {
        let line = first_error(root).map_or(0, |n| n.start_position().row as u32 + 1);
        return Parsed::SyntaxError {
            line,
            message: "ERROR 또는 MISSING 노드".into(),
        };
    }
    let mut found = Vec::new();
    collect(root, source, &mut found);
    Parsed::Ok(found)
}

fn first_error(node: Node) -> Option<Node> {
    if node.is_error() || node.is_missing() {
        return Some(node);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|c| c.has_error() || c.is_missing())
        .find_map(first_error)
}

fn dotted(node: Node, source: &str) -> String {
    let name = if node.kind() == "aliased_import" {
        node.child_by_field_name("name").unwrap_or(node)
    } else {
        node
    };
    source[name.byte_range()].split_whitespace().collect()
}

fn collect(node: Node, source: &str, found: &mut Vec<PyImport>) {
    let line = node.start_position().row as u32 + 1;
    let mut cursor = node.walk();
    match node.kind() {
        "import_statement" => {
            for name in node.children_by_field_name("name", &mut cursor) {
                found.push(PyImport {
                    line,
                    kind: PyImportKind::Import,
                    level: 0,
                    module: None,
                    name: dotted(name, source),
                });
            }
        }
        "import_from_statement" | "future_import_statement" => {
            let (level, module) = match node.child_by_field_name("module_name") {
                None => (0, Some("__future__".to_string())),
                Some(m) if m.kind() == "relative_import" => {
                    let mut inner = m.walk();
                    let mut level = 0;
                    let mut module = None;
                    for part in m.children(&mut inner) {
                        match part.kind() {
                            "import_prefix" => level = source[part.byte_range()].matches('.').count() as u32,
                            "dotted_name" => module = Some(dotted(part, source)),
                            _ => {}
                        }
                    }
                    (level, module)
                }
                Some(m) => (0, Some(dotted(m, source))),
            };
            let mut names: Vec<String> = node
                .children_by_field_name("name", &mut cursor)
                .map(|n| dotted(n, source))
                .collect();
            let mut all = node.walk();
            if node.children(&mut all).any(|c| c.kind() == "wildcard_import") {
                names.push("*".into());
            }
            for name in names {
                found.push(PyImport {
                    line,
                    kind: PyImportKind::From,
                    level,
                    module: module.clone(),
                    name,
                });
            }
        }
        _ => {
            for child in node.children(&mut cursor) {
                collect(child, source, found);
            }
        }
    }
}
