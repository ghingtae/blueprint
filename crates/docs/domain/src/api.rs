//! OpenAPI 3 명세로 만드는 문서 셋. 엔드포인트, 타입, 오류다.

mod read;
mod schema;

use std::collections::{HashMap, HashSet};

pub use read::SpecError;
use read::{at, contains, each, entries, first, items, key, object, pairs, piece, text};

use crate::MARK;
use crate::json::{Json, Object};
use crate::text::{cell, code, is_space, table};

pub const API_FILES: [&str; 3] = ["endpoints.md", "dtos.md", "errors.md"];

const METHODS: [&str; 8] = ["get", "post", "put", "patch", "delete", "head", "options", "trace"];
const FIELD_HEAD: [&str; 5] = ["필드", "타입", "필수", "조건", "설명"];

/// [`API_FILES`] 와 같은 순서의 글. `is_word` 는 낱자와 숫자, `_` 를 가린다.
pub fn api_pages(spec: &Json, is_word: &dyn Fn(char) -> bool) -> Result<[String; 3], SpecError> {
    let root = object(spec)?;
    if !root.get("openapi").is_some_and(|version| version.shown().starts_with("3.")) {
        return Err(SpecError::NotOpenApi3);
    }
    let api = Api::new(spec, root, is_word)?;
    Ok([api.endpoints()?, api.dtos()?, api.errors()?])
}

struct Api<'s> {
    spec: &'s Json,
    root: &'s Object,
    schemas: &'s [(String, Json)],
    /// 스키마 이름과 `dtos.md` 안의 자리.
    anchors: HashMap<&'s str, String>,
}

/// 주소 하나의 메서드 하나.
struct Operation<'s> {
    name: String,
    item: &'s Object,
    op: &'s Object,
}

impl<'s> Api<'s> {
    fn new(spec: &'s Json, root: &'s Object, is_word: &dyn Fn(char) -> bool) -> Result<Self, SpecError> {
        let schemas = match root.filled("components") {
            Some(components) => entries(object(components)?, "schemas")?,
            None => &[],
        };
        let mut anchors = HashMap::new();
        let mut used = HashSet::new();
        for (name, _) in schemas {
            let slug = slug(name, is_word);
            let mut unique = slug.clone();
            let mut n = 0;
            while !used.insert(unique.clone()) {
                n += 1;
                unique = format!("{slug}-{n}");
            }
            anchors.insert(name.as_str(), unique);
        }
        Ok(Self {
            spec,
            root,
            schemas,
            anchors,
        })
    }

    /// `$ref` 를 끝까지 따라간다.
    fn resolve<'j>(&self, node: &'j Json) -> Result<&'j Json, SpecError>
    where
        's: 'j,
    {
        let mut node = node;
        let mut seen = HashSet::new();
        while contains(node, "$ref")? {
            let target = text(at(node, "$ref")?, "startswith")?;
            let Some(path) = target.strip_prefix("#/").filter(|_| seen.insert(target)) else {
                return Err(SpecError::Reference(target.to_owned()));
            };
            node = self.spec;
            for part in path.split('/') {
                node = at(node, &part.replace("~1", "/").replace("~0", "~"))?;
            }
        }
        Ok(node)
    }

    /// 명세에 적힌 순서로 엔드포인트마다 부른다. 뒤쪽의 잘못보다 앞쪽 엔드포인트의 잘못이 먼저 나온다.
    fn each_operation(&self, visit: &mut dyn FnMut(Operation<'s>) -> Result<(), SpecError>) -> Result<(), SpecError> {
        for group in ["paths", "webhooks"] {
            for (path, item) in entries(self.root, group)? {
                let item = self.resolve(item)?;
                for method in METHODS {
                    if contains(item, method)? {
                        let op = at(item, method)?;
                        visit(Operation {
                            name: format!("{} {path}", method.to_uppercase()),
                            op: object(op)?,
                            item: object(item)?,
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// 요청이나 응답의 본문. 형식과 스키마다.
    fn content<'j>(&self, body: &'j Object) -> Result<Vec<(&'j str, &'j Json)>, SpecError> {
        let schema = |(kind, media): &'j (String, Json)| Ok((kind.as_str(), object(media)?.filled("schema").unwrap_or(&Json::Null)));
        entries(body, "content")?.iter().map(schema).collect()
    }

    fn body_text(&self, body: &Object) -> Result<String, SpecError> {
        let mut out = Vec::new();
        for (kind, schema) in self.content(body)? {
            out.push(format!("{} ({})", self.type_of(schema)?, code(kind)));
        }
        Ok(or(out.join(", "), "없음"))
    }

    fn guard(&self, op: &Object) -> Result<String, SpecError> {
        let holder = if op.get("security").is_some() { op } else { self.root };
        let mut ways = Vec::new();
        for need in items(holder, "security")? {
            let mut names = Vec::new();
            for (name, scopes) in pairs(&need)? {
                let scopes = if scopes.is_filled() {
                    let scopes: Vec<String> = each(scopes)?.iter().map(|scope| code_of(scope)).collect();
                    format!("({})", scopes.join(", "))
                } else {
                    String::new()
                };
                names.push(code(name) + &scopes);
            }
            ways.push(or(names.join(" 그리고 "), "없어도 됨"));
        }
        Ok(or(ways.join(" 또는 "), "없음"))
    }

    fn title(&self, what: &str) -> Result<Vec<String>, SpecError> {
        let title = match self.root.filled("info") {
            Some(info) => object(info)?.filled("title").map(Json::shown),
            None => None,
        };
        let name = cell(title.as_deref().unwrap_or("API"));
        Ok(vec![
            MARK.to_owned(),
            String::new(),
            format!("# {name} {what}"),
            String::new(),
            "서버 코드에서 내보낸 `openapi.json` 으로 만든다.".to_owned(),
            String::new(),
        ])
    }

    fn endpoints(&self) -> Result<String, SpecError> {
        let mut out = self.title("엔드포인트")?;
        let mut groups: Vec<(Json, Vec<Operation<'s>>)> = Vec::new();
        self.each_operation(&mut |found| {
            let tag = match found.op.filled("tags") {
                Some(tags) => first(tags)?,
                None => Json::Text("기타".to_owned()),
            };
            key(&tag, "")?;
            match groups.iter_mut().find(|(name, _)| *name == tag) {
                Some((_, group)) => group.push(found),
                None => groups.push((tag, vec![found])),
            }
            Ok(())
        })?;
        for (tag, group) in groups {
            out.extend([format!("## {}", cell(&tag.shown())), String::new()]);
            for found in group {
                self.endpoint(&found, &mut out)?;
            }
        }
        Ok(ended(&out))
    }

    fn endpoint(&self, Operation { name, item, op }: &Operation<'s>, out: &mut Vec<String>) -> Result<(), SpecError> {
        out.extend([format!("### {}", code(name)), String::new()]);
        let about = ["summary", "description"].into_iter().filter_map(|key| op.filled(key));
        let mut about = about.map(|words| cell(&words.shown())).collect::<Vec<_>>().join(" ");
        if op.filled("deprecated").is_some() {
            about = format!("**쓰지 않는다.** {about}").trim_end_matches(is_space).to_owned();
        }
        if !about.is_empty() {
            out.extend([about, String::new()]);
        }
        out.push(format!("- 인증: {}", self.guard(op)?));
        let nothing = Object::default();
        let body = match op.get("requestBody") {
            Some(body) => object(self.resolve(body)?)?,
            None => &nothing,
        };
        if *body != nothing {
            let optional = if body.filled("required").is_some() { "" } else { ", 없어도 됨" };
            out.push(format!("- 요청 본문: {}{optional}", self.body_text(body)?));
        }
        let params = self.params(item, op)?;
        if !params.is_empty() {
            out.push(String::new());
            out.extend(table(["이름", "자리", "타입", "필수", "조건", "설명"], &params));
        }
        let mut replies = Vec::new();
        for (status, reply) in entries(op, "responses")? {
            replies.push((status, self.resolve(reply)?));
        }
        let mut rows = Vec::new();
        let mut holders = vec![("요청 본문".to_owned(), body)];
        for (status, reply) in replies {
            let reply = object(reply)?;
            rows.push([status.clone(), self.body_text(reply)?, description(reply)]);
            holders.push((format!("{status} 응답"), reply));
        }
        out.push(String::new());
        out.extend(table(["응답", "본문", "설명"], &rows));
        out.push(String::new());
        for (label, holder) in holders {
            for (_, schema) in self.content(holder)? {
                let rows = self.fields(schema, "")?;
                if !rows.is_empty() {
                    out.extend([format!("{label}의 필드"), String::new()]);
                    out.extend(table(FIELD_HEAD, &rows));
                    out.push(String::new());
                    break;
                }
            }
        }
        Ok(())
    }

    /// 주소에 적은 것과 메서드에 적은 것을 합친다. 자리와 이름이 같으면 메서드의 것이다.
    fn params(&self, item: &Object, op: &Object) -> Result<Vec<[String; 6]>, SpecError> {
        let mut raw = items(item, "parameters")?;
        raw.extend(items(op, "parameters")?);
        let mut params: Vec<((&Json, &Json), &Object)> = Vec::new();
        for raw in &raw {
            let param = self.resolve(raw)?;
            let (place, name) = (at(param, "in")?, at(param, "name")?);
            let place_and_name = (key(place, "tuple")?, key(name, "tuple")?);
            let param = object(param)?;
            match params.iter_mut().find(|(known, _)| *known == place_and_name) {
                Some(slot) => slot.1 = param,
                None => params.push((place_and_name, param)),
            }
        }
        let mut rows = Vec::new();
        for ((place, name), param) in params {
            let schema = match param.filled("schema") {
                Some(schema) => schema,
                None => self.content(param)?.first().map_or(&Json::Null, |(_, schema)| schema),
            };
            rows.push([
                code_of(name),
                piece(place, 1)?.to_owned(),
                self.type_of(schema)?,
                if param.filled("required").is_some() { "예" } else { "" }.to_owned(),
                self.limits(schema)?,
                description(param),
            ]);
        }
        Ok(rows)
    }

    fn dtos(&self) -> Result<String, SpecError> {
        let mut out = self.title("요청과 응답의 타입")?;
        for (name, schema) in self.schemas {
            out.extend([format!("## {}", cell(name)), String::new()]);
            let filled = |key: &str| match schema {
                Json::Object(schema) => schema.filled(key),
                _ => None,
            };
            if let Some(about) = filled("description") {
                out.extend([cell(&about.shown()), String::new()]);
            }
            let rows = self.fields(schema, "")?;
            let whole = self.type_of(schema)?;
            if whole != "객체" || rows.is_empty() || filled("oneOf").is_some() || filled("anyOf").is_some() {
                let limits = self.limits(schema)?;
                let limits = if limits.is_empty() { limits } else { format!(" ({limits})") };
                out.extend([whole + &limits, String::new()]);
            }
            if !rows.is_empty() {
                out.extend(table(FIELD_HEAD, &rows));
                out.push(String::new());
            }
        }
        Ok(ended(&out))
    }

    fn errors(&self) -> Result<String, SpecError> {
        let mut rows = Vec::new();
        let mut silent = Vec::new();
        self.each_operation(&mut |Operation { name, op, .. }| {
            let mut found = Vec::new();
            for (status, reply) in entries(op, "responses")? {
                if status.is_empty() || status.starts_with(['4', '5', 'd']) {
                    found.push((status, self.resolve(reply)?));
                }
            }
            // FastAPI 는 적지 않아도 422 를 넣는다. 그것만 있으면 적지 않은 것이다.
            let mut written = false;
            for (status, reply) in found {
                let reply = object(reply)?;
                let body = self.body_text(reply)?;
                written |= !body.contains("HTTPValidationError");
                rows.push([code(&name), status.clone(), body, description(reply)]);
            }
            if !written {
                silent.push(format!("- {}", code(&name)));
            }
            Ok(())
        })?;
        let mut out = self.title("오류")?;
        if rows.is_empty() {
            out.push("적힌 오류가 없다.".to_owned());
        } else {
            out.extend(table(["엔드포인트", "상태", "본문", "언제"], &rows));
        }
        if !silent.is_empty() {
            out.extend(["", "## 오류를 적지 않은 엔드포인트", ""].map(str::to_owned));
            out.extend(silent);
        }
        Ok(out.join("\n") + "\n")
    }
}

/// GitHub 이 제목에서 만드는 링크의 이름.
fn slug(name: &str, is_word: &dyn Fn(char) -> bool) -> String {
    let kept = name.to_lowercase();
    let kept = kept.chars().filter(|c| is_word(*c) || matches!(c, '-' | ' '));
    kept.map(|c| if c == ' ' { '-' } else { c }).collect()
}

/// 글이면 그대로, 아니면 JSON 으로 적은 코드 조각.
fn code_of(value: &Json) -> String {
    match value {
        Json::Text(text) => code(text),
        other => code(&other.dumped()),
    }
}

fn description(node: &Object) -> String {
    cell(&node.filled("description").map(Json::shown).unwrap_or_default())
}

fn or(text: String, when_empty: &str) -> String {
    if text.is_empty() { when_empty.to_owned() } else { text }
}

fn distinct(texts: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    texts.into_iter().filter(|text| seen.insert(text.clone())).collect()
}

fn ended(lines: &[String]) -> String {
    lines.join("\n").trim_end_matches(is_space).to_owned() + "\n"
}
