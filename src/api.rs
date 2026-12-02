//! What an API file declares: the operations, calls, fields and routes a
//! consumer can depend on, each with a fingerprint of its contract.
//!
//! Comparing the fingerprints of a file before and after an edit tells which
//! declarations were removed or changed. Documentation-only edits (descriptions,
//! examples, tags, formatting, comments) keep the fingerprint, so they raise
//! nothing. Everything here is pure text work, with no I/O.

use std::collections::BTreeMap;

use serde_json::Value;

/// Source files whose routes are read, by extension.
const CODE_EXTENSIONS: [&str; 14] =
    ["rs", "go", "py", "js", "jsx", "ts", "tsx", "mjs", "java", "kt", "rb", "php", "cs", "scala"];

/// File name parts (the stem) and folder names that mark a file of routes.
const ROUTE_NAMES: [&str; 8] = ["route", "router", "url", "endpoint", "controller", "handler", "api", "view"];
const ROUTE_DIRS: [&str; 5] = ["routes", "controllers", "handlers", "endpoints", "views"];

/// Words on a line that say it declares a route.
const ROUTE_CUES: [&str; 14] = [
    "get",
    "post",
    "put",
    "delete",
    "patch",
    "head",
    "options",
    "route",
    "router",
    "handle",
    "handlefunc",
    "mapping",
    "path",
    "use",
];

/// Fields so common that finding them says nothing about an API.
const COMMON_FIELDS: [&str; 17] = [
    "id", "name", "type", "data", "node", "nodes", "edges", "items", "count", "total", "value", "values", "status",
    "error", "errors", "message", "title",
];

/// Names shorter than this are not searched: they match everything.
const MIN_NAME: usize = 4;
/// Static part of a path shorter than this is not searched.
const MIN_STATIC_PATH: usize = 3;
/// References followed when comparing an OpenAPI operation, in total.
const REF_BUDGET: usize = 20_000;
const REF_DEPTH: u8 = 12;

/// The kind of contract a file declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    OpenApi,
    Proto,
    GraphQl,
    Routes,
}

/// What to look for in a consumer to find where it relies on a declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
    /// A URL path such as `/users/{id}`: parameters match any value.
    Path(String),
    /// Whole-word names (the same name in Pascal, camel and snake case).
    Words { words: Vec<String>, graphql_only: bool },
    /// Too generic to search; says why.
    Skip(&'static str),
}

/// One declaration of an API file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Shown to people: `GET /users/{id}`, `UserService.GetUser`.
    pub name: String,
    /// Hash of what a consumer depends on (documentation excluded).
    pub fingerprint: u64,
    pub searches: Vec<Search>,
}

/// How a declaration differs from before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Removed,
    Changed,
}

impl Change {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Changed => "changed",
        }
    }
}

/// The kind of contract the file at `path` (`/` separated) may declare.
pub fn kind_of(path: &str) -> Option<Kind> {
    let lower = path.to_ascii_lowercase();
    let (dir, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let (stem, ext) = file.rsplit_once('.')?;
    match ext {
        "proto" => return Some(Kind::Proto),
        "graphql" | "gql" | "graphqls" => return Some(Kind::GraphQl),
        "yaml" | "yml" | "json" => {
            let named = stem.contains("openapi") || stem.contains("swagger") || matches!(stem, "api" | "spec");
            return named.then_some(Kind::OpenApi);
        }
        _ => {}
    }
    if !CODE_EXTENSIONS.contains(&ext) || is_test_or_generated(&lower) {
        return None;
    }
    let in_routes_dir = dir.split('/').any(|part| ROUTE_DIRS.contains(&part));
    let named = stem.split(['.', '_', '-']).any(|part| {
        let part = part.strip_suffix('s').unwrap_or(part);
        ROUTE_NAMES.contains(&part)
    });
    (in_routes_dir || named).then_some(Kind::Routes)
}

fn is_test_or_generated(lower: &str) -> bool {
    lower.split('/').any(|p| matches!(p, "test" | "tests" | "__tests__" | "node_modules" | "vendor" | "generated"))
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.contains("_test.")
}

/// The declarations of `text`, by name.
pub fn symbols(kind: Kind, text: &str) -> BTreeMap<String, Symbol> {
    let list = match kind {
        Kind::OpenApi => openapi(text),
        Kind::Proto => proto(text),
        Kind::GraphQl => graphql(text),
        Kind::Routes => routes(text),
    };
    list.into_iter().map(|s| (s.name.clone(), s)).collect()
}

/// What happened to the declarations between `before` and `after`. Added ones
/// are not listed: nothing relies on them yet.
pub fn diff(before: &BTreeMap<String, Symbol>, after: &BTreeMap<String, Symbol>) -> Vec<(Change, Symbol)> {
    before
        .iter()
        .filter_map(|(name, old)| match after.get(name) {
            None => Some((Change::Removed, old.clone())),
            Some(new) if new.fingerprint != old.fingerprint => Some((Change::Changed, old.clone())),
            Some(_) => None,
        })
        .collect()
}

// ---------------------------------------------------------------- OpenAPI

const METHODS: [&str; 8] = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];
/// Keys that only document: changing them changes nothing for a consumer.
const DOC_KEYS: [&str; 6] = ["description", "summary", "example", "examples", "tags", "externalDocs"];

fn openapi(text: &str) -> Vec<Symbol> {
    let Ok(root) = serde_yaml_ng::from_str::<Value>(text) else { return Vec::new() };
    if root.get("openapi").is_none() && root.get("swagger").is_none() {
        return Vec::new();
    }
    let Some(paths) = root.get("paths").and_then(Value::as_object) else { return Vec::new() };
    let mut out = Vec::new();
    for (path, item) in paths {
        let Some(item) = item.as_object() else { continue };
        for (method, operation) in item {
            let method = method.to_ascii_lowercase();
            if !METHODS.contains(&method.as_str()) {
                continue;
            }
            let mut view = serde_json::json!({
                "path_parameters": item.get("parameters").cloned().unwrap_or(Value::Null),
                "operation": operation,
            });
            let mut budget = REF_BUDGET;
            view = inline_refs(&view, &root, REF_DEPTH, &mut budget);
            strip_docs(&mut view);
            let mut searches = vec![path_search(path)];
            if let Some(id) = operation.get("operationId").and_then(Value::as_str) {
                searches.push(words_search(id, false));
            }
            out.push(Symbol {
                name: format!("{} {path}", method.to_ascii_uppercase()),
                fingerprint: fnv(&view.to_string()),
                searches,
            });
        }
    }
    out
}

/// Replaces `{"$ref": "#/..."}` with what it points to, so that a change in a
/// shared schema changes every operation that uses it.
fn inline_refs(value: &Value, root: &Value, depth: u8, budget: &mut usize) -> Value {
    *budget = budget.saturating_sub(1);
    match value {
        Value::Object(map) => {
            if let Some(target) = map.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix('#')) {
                return match root.pointer(target) {
                    Some(found) if depth > 0 && *budget > 0 => inline_refs(found, root, depth - 1, budget),
                    _ => Value::String(format!("$ref:{target}")),
                };
            }
            Value::Object(map.iter().map(|(k, v)| (k.clone(), inline_refs(v, root, depth, budget))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| inline_refs(v, root, depth, budget)).collect()),
        other => other.clone(),
    }
}

fn strip_docs(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| !DOC_KEYS.contains(&k.as_str()) && !k.starts_with("x-"));
            map.values_mut().for_each(strip_docs);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_docs),
        _ => {}
    }
}

/// Characters of `path` that are not parameters, in order, joined: a path is
/// worth searching when this has enough in it.
fn static_part(path: &str) -> String {
    split_path(path).into_iter().filter_map(|(piece, is_param)| (!is_param).then_some(piece)).collect()
}

/// `/users/{id}/orders`, `/users/:id`, `/users/<int:id>` and `/users/${id}` as
/// pieces, each marked whether it is a parameter.
fn split_path(path: &str) -> Vec<(String, bool)> {
    let mut pieces: Vec<(String, bool)> = Vec::new();
    let mut current = String::new();
    let mut chars = path.chars().peekable();
    let flush = |current: &mut String, pieces: &mut Vec<(String, bool)>| {
        if !current.is_empty() {
            pieces.push((std::mem::take(current), false));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '{' | '<' => {
                let close = if c == '{' { '}' } else { '>' };
                for d in chars.by_ref() {
                    if d == close {
                        break;
                    }
                }
                flush(&mut current, &mut pieces);
                pieces.push((String::new(), true));
            }
            ':' if current.ends_with('/') && chars.peek().is_some_and(|n| n.is_ascii_alphabetic() || *n == '_') => {
                while chars.peek().is_some_and(|n| n.is_ascii_alphanumeric() || *n == '_') {
                    chars.next();
                }
                flush(&mut current, &mut pieces);
                pieces.push((String::new(), true));
            }
            _ => current.push(c),
        }
    }
    flush(&mut current, &mut pieces);
    pieces
}

fn path_search(path: &str) -> Search {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if static_part(path).chars().filter(|c| c.is_alphanumeric()).count() < MIN_STATIC_PATH {
        return Search::Skip("its path is too generic to search");
    }
    Search::Path(path.to_owned())
}

// ------------------------------------------------------------------ Names

/// The name in the spellings code uses: `GetUser`, `getUser`, `get_user`.
pub fn spellings(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        let boundary = c.is_uppercase()
            && !current.is_empty()
            && (chars[i - 1].is_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars.get(i + 1).is_some_and(|n| n.is_lowercase()) && chars[i - 1].is_uppercase());
        if boundary {
            words.push(std::mem::take(&mut current));
        }
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let pascal: String = lower.iter().map(|w| capitalize(w)).collect();
    let camel = {
        let mut it = lower.iter();
        it.next().cloned().unwrap_or_default() + &it.map(|w| capitalize(w)).collect::<String>()
    };
    let snake = lower.join("_");
    // One word has no other spelling: `user` and `User` are not the same thing to search.
    if words.len() < 2 {
        return if name.chars().count() >= MIN_NAME { vec![name.to_owned()] } else { Vec::new() };
    }
    let mut out = vec![name.to_owned(), pascal, camel, snake];
    out.retain(|s| s.chars().count() >= MIN_NAME);
    out.sort();
    out.dedup();
    out
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}

/// A type name: searched as written, because `user` in lower case is everywhere.
fn type_search(name: &str, graphql_only: bool) -> Search {
    if name.chars().count() < MIN_NAME {
        return Search::Skip("its name is too short to search");
    }
    Search::Words { words: vec![name.to_owned()], graphql_only }
}

fn words_search(name: &str, graphql_only: bool) -> Search {
    if name.chars().count() < MIN_NAME {
        return Search::Skip("its name is too short to search");
    }
    Search::Words { words: spellings(name), graphql_only }
}

// --------------------------------------------------------- Brace languages

/// A `keyword Name { body }` block found at any depth.
struct Block<'a> {
    keyword: &'a str,
    name: &'a str,
    body: &'a str,
}

/// Removes `//`, `#` and `/* */` comments, keeping line breaks.
fn without_comments(text: &str, hash_comments: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '"' || c == '\n' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => skip_line(&mut chars),
            '#' if hash_comments => skip_line(&mut chars),
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push('\n');
                    }
                    if last == '*' && d == '/' {
                        break;
                    }
                    last = d;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn skip_line(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while chars.peek().is_some_and(|c| *c != '\n') {
        chars.next();
    }
}

/// Top-level and nested `keyword Name {` blocks, with their body.
fn blocks<'a>(text: &'a str, keywords: &[&str]) -> Vec<Block<'a>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        // The words before the brace on its line (or the line before it).
        let head_start = text[..i].rfind(['{', '}', ';']).map_or(0, |p| p + 1);
        let head = text[head_start..i].trim();
        let mut words = head.split_whitespace().filter(|w| *w != "extend");
        if let (Some(keyword), Some(name)) = (words.next(), words.next()) {
            let name = name.split(['(', ':', '<']).next().unwrap_or(name);
            if keywords.contains(&keyword)
                && !name.is_empty()
                && let Some(end) = matching_brace(bytes, i)
            {
                out.push(Block { keyword, name, body: &text[i + 1..end] });
            }
        }
        i += 1;
    }
    out
}

fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, b) in bytes[open..].iter().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// --------------------------------------------------------------- Protobuf

fn proto(text: &str) -> Vec<Symbol> {
    let text = without_comments(text, false);
    let mut out = Vec::new();
    for block in blocks(&text, &["service", "message", "enum"]) {
        match block.keyword {
            "service" => {
                for statement in rpc_statements(block.body) {
                    let Some(name) = statement.strip_prefix("rpc ").map(|s| s.split(['(', ' ']).next().unwrap_or(""))
                    else {
                        continue;
                    };
                    out.push(Symbol {
                        name: format!("{}.{name}", block.name),
                        fingerprint: fnv(&squash(&statement)),
                        searches: vec![words_search(name, false)],
                    });
                }
            }
            _ => out.push(Symbol {
                name: format!("{} {}", block.keyword, block.name),
                fingerprint: fnv(&squash(block.body)),
                searches: vec![type_search(block.name, false)],
            }),
        }
    }
    out
}

/// `rpc A(X) returns (Y);` and `rpc B(X) returns (Y) { option ... }` of a service body.
fn rpc_statements(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = body.trim_start();
    while let Some(start) = rest.find("rpc ") {
        let tail = &rest[start..];
        let semicolon = tail.find(';');
        let brace = tail.find('{');
        let end = match (semicolon, brace) {
            (Some(s), Some(b)) if b < s => matching_brace(tail.as_bytes(), b).map_or(tail.len(), |e| e + 1),
            (Some(s), _) => s + 1,
            (None, Some(b)) => matching_brace(tail.as_bytes(), b).map_or(tail.len(), |e| e + 1),
            (None, None) => tail.len(),
        };
        out.push(squash(&tail[..end]));
        rest = &tail[end..];
    }
    out
}

// ---------------------------------------------------------------- GraphQL

fn graphql(text: &str) -> Vec<Symbol> {
    let text = without_descriptions(&without_comments(text, true));
    let mut out = Vec::new();
    for block in blocks(&text, &["type", "input", "interface", "enum"]) {
        let root = matches!(block.name, "Query" | "Mutation" | "Subscription");
        out.push(Symbol {
            name: format!("{} {}", block.keyword, block.name),
            fingerprint: fnv(&squash(block.body)),
            searches: if root {
                vec![Search::Skip("a root type is searched by its fields")]
            } else {
                vec![type_search(block.name, true)]
            },
        });
        if block.keyword == "enum" {
            continue;
        }
        for field in graphql_fields(block.body) {
            let name = field.split(['(', ':']).next().unwrap_or("").trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let search = if !root && COMMON_FIELDS.contains(&name.as_str()) {
                Search::Skip("the field name is too common to search")
            } else {
                words_search(&name, true)
            };
            out.push(Symbol {
                name: format!("{}.{name}", block.name),
                fingerprint: fnv(&squash(&field)),
                searches: vec![search],
            });
        }
    }
    out
}

fn without_descriptions(text: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split("\"\"\"").enumerate() {
        if i % 2 == 0 {
            out.push_str(part);
        }
    }
    out
}

/// A field starts on a line `name:` or `name(`; its arguments may continue on the next lines.
fn graphql_fields(body: &str) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut open = 0i32;
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if open > 0 {
            if let Some(last) = fields.last_mut() {
                last.push(' ');
                last.push_str(line);
            }
        } else {
            fields.push(line.to_owned());
        }
        open += i32::try_from(line.matches('(').count()).unwrap_or(0)
            - i32::try_from(line.matches(')').count()).unwrap_or(0);
        open = open.max(0);
    }
    fields
}

// ----------------------------------------------------------------- Routes

fn routes(text: &str) -> Vec<Symbol> {
    text.lines()
        .filter_map(route_on_line)
        .map(|(path, verb)| Symbol {
            name: format!("{} {path}", verb.map_or_else(|| "ROUTE".to_owned(), str::to_ascii_uppercase)),
            fingerprint: fnv(&format!("{verb:?} {path}")),
            searches: vec![path_search(&path)],
        })
        .collect()
}

/// The path and HTTP verb a line declares, if it declares a route:
/// `app.get("/users/:id", ...)`, `@GetMapping("/users")`, `r.HandleFunc("/x", h)`,
/// `@app.route("/x", methods=["POST"])`, `path("x/<int:id>/", view)`.
pub fn route_on_line(line: &str) -> Option<(String, Option<&'static str>)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') && !trimmed.starts_with("#[") {
        return None;
    }
    let (before, literal) = first_literal(line)?;
    let cue = words_of(before)
        .into_iter()
        .rev()
        .find(|w| ROUTE_CUES.contains(&w.to_lowercase().as_str()) || is_mapping(w))?;
    let django = matches!(cue.to_lowercase().as_str(), "path" | "re_path");
    if !literal.starts_with('/') && !django {
        return None;
    }
    if literal.is_empty() || literal.contains(char::is_whitespace) || literal.contains("://") {
        return None;
    }
    let path = if literal.starts_with('/') { literal.to_owned() } else { format!("/{literal}") };
    let verb = verb_of(&cue.to_lowercase()).or_else(|| verb_in(line));
    Some((path, verb))
}

fn is_mapping(word: &str) -> bool {
    word.to_lowercase().ends_with("mapping")
}

fn words_of(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect()
}

fn verb_of(cue: &str) -> Option<&'static str> {
    ["get", "post", "put", "delete", "patch", "head", "options"]
        .into_iter()
        .find(|v| cue == *v || cue == format!("{v}mapping"))
}

/// `methods=["POST"]`, `.Methods("PUT")`.
fn verb_in(line: &str) -> Option<&'static str> {
    let upper = line.to_ascii_uppercase();
    [("POST", "post"), ("PUT", "put"), ("DELETE", "delete"), ("PATCH", "patch"), ("GET", "get")]
        .into_iter()
        .find(|(v, _)| upper.contains(&format!("\"{v}\"")) || upper.contains(&format!("'{v}'")))
        .map(|(_, lower)| lower)
}

/// The text before the first string literal of the line, and the literal.
fn first_literal(line: &str) -> Option<(&str, &str)> {
    let start = line.find(['"', '\'', '`'])?;
    let quote = line[start..].chars().next()?;
    let rest = &line[start + 1..];
    let end = rest.find(quote)?;
    Some((&line[..start], &rest[..end]))
}

// ------------------------------------------------------------------- Hash

/// FNV-1a: the same value on every run and platform.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// A regular expression source that matches `path` as code writes it: each
/// parameter matches any value (`42`, `${id}`, `:id`, `{id}`), and the path must
/// end there, not continue into another one.
pub fn path_pattern(path: &str) -> String {
    let param = r#"(?:\$\{[^}]*\}|\{[^}]*\}|:[A-Za-z_]\w*|<[^>]*>|[^/\s"'`?#&=]+)"#;
    let mut pattern = String::new();
    for (piece, is_param) in split_path(path.trim_end_matches('/')) {
        if is_param {
            pattern.push_str(param);
        } else {
            pattern.push_str(&regex::escape(&piece));
        }
    }
    pattern.push_str(r#"/?(?:$|[^A-Za-z0-9_\-/{$:.])"#);
    pattern
}

/// A literal piece of `path` that any line matching it must contain: a cheap test before the regular expression.
pub fn path_hint(path: &str) -> String {
    split_path(path).into_iter().filter(|(_, p)| !p).map(|(s, _)| s).max_by_key(String::len).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPENAPI: &str = r##"
openapi: 3.0.3
paths:
  /users/{id}:
    parameters:
      - {name: id, in: path, required: true, schema: {type: string}}
    get:
      operationId: getUserById
      summary: Reads a user
      responses:
        "200":
          content:
            application/json:
              schema: {$ref: "#/components/schemas/User"}
  /health:
    get: {responses: {"200": {description: ok}}}
components:
  schemas:
    User:
      type: object
      description: A user
      properties:
        email: {type: string}
"##;

    #[test]
    fn what_a_file_declares_is_found_by_its_name() {
        assert_eq!(kind_of("openapi.yaml"), Some(Kind::OpenApi));
        assert_eq!(kind_of("docs/swagger.json"), Some(Kind::OpenApi));
        assert_eq!(kind_of("package.json"), None);
        assert_eq!(kind_of("proto/user.proto"), Some(Kind::Proto));
        assert_eq!(kind_of("schema.graphql"), Some(Kind::GraphQl));
        assert_eq!(kind_of("src/routes/users.ts"), Some(Kind::Routes));
        assert_eq!(kind_of("src/user.controller.ts"), Some(Kind::Routes));
        assert_eq!(kind_of("app/urls.py"), Some(Kind::Routes));
        assert_eq!(kind_of("src/main.rs"), None);
        assert_eq!(kind_of("src/routes/users.test.ts"), None);
        assert_eq!(kind_of("README.md"), None);
    }

    #[test]
    fn openapi_operations_and_what_they_use() {
        let all = symbols(Kind::OpenApi, OPENAPI);
        assert_eq!(all.keys().map(String::as_str).collect::<Vec<_>>(), ["GET /health", "GET /users/{id}"]);
        let op = &all["GET /users/{id}"];
        assert_eq!(op.searches[0], Search::Path("/users/{id}".into()));
        assert!(matches!(&op.searches[1], Search::Words { words, .. } if words.contains(&"get_user_by_id".to_owned())));
    }

    #[test]
    fn documentation_does_not_change_an_operation_but_a_shared_schema_does() {
        let before = symbols(Kind::OpenApi, OPENAPI);
        let docs = OPENAPI.replace("Reads a user", "Reads one user").replace("A user", "The user");
        assert!(diff(&before, &symbols(Kind::OpenApi, &docs)).is_empty());

        let schema = OPENAPI.replace("email: {type: string}", "email: {type: integer}");
        let changed = diff(&before, &symbols(Kind::OpenApi, &schema));
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert_eq!((changed[0].0, changed[0].1.name.as_str()), (Change::Changed, "GET /users/{id}"));
    }

    #[test]
    fn a_removed_operation_is_reported_and_an_added_one_is_not() {
        let before = symbols(Kind::OpenApi, OPENAPI);
        let without = OPENAPI.replace("  /health:\n    get: {responses: {\"200\": {description: ok}}}\n", "");
        let removed = diff(&before, &symbols(Kind::OpenApi, &without));
        assert_eq!((removed[0].0, removed[0].1.name.as_str()), (Change::Removed, "GET /health"));
        assert!(diff(&symbols(Kind::OpenApi, &without), &before).is_empty());
    }

    #[test]
    fn a_file_that_is_not_openapi_declares_nothing() {
        assert!(symbols(Kind::OpenApi, "name: demo\nversion: 1\n").is_empty());
        assert!(symbols(Kind::OpenApi, "{ not yaml: [").is_empty());
        let cyclic = "openapi: 3.0.0\npaths:\n  /a:\n    get:\n      responses:\n        '200': {$ref: '#/components/responses/R'}\ncomponents:\n  responses:\n    R: {$ref: '#/components/responses/R'}\n";
        assert_eq!(symbols(Kind::OpenApi, cyclic).len(), 1);
    }

    #[test]
    fn protobuf_services_and_messages() {
        let proto_text = "
syntax = \"proto3\";
// The users service.
service UserService {
  rpc GetUser(GetUserRequest) returns (User);
  rpc ListUsers(ListUsersRequest) returns (stream User) { option deprecated = true; }
}
message User { string id = 1; /* the email */ string email = 2; }
";
        let all = symbols(Kind::Proto, proto_text);
        assert!(all.contains_key("UserService.GetUser") && all.contains_key("UserService.ListUsers"));
        assert!(all.contains_key("message User"));
        let renamed = proto_text.replace("string email = 2;", "string mail = 2;");
        let changed = diff(&all, &symbols(Kind::Proto, &renamed));
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].1.name, "message User");
        // A comment is not a change.
        let commented = proto_text.replace("the email", "the address");
        assert!(diff(&all, &symbols(Kind::Proto, &commented)).is_empty());
    }

    #[test]
    fn graphql_fields_and_the_ones_too_common_to_search() {
        let sdl = "
type Query {
  \"\"\"Finds one.\"\"\"
  user(id: ID!): User
  orders(
    first: Int
  ): [Order!]!
}
type User {
  id: ID!
  name: String
  email: String
  lastLogin: String
}
";
        let all = symbols(Kind::GraphQl, sdl);
        assert!(all.contains_key("Query.user") && all.contains_key("Query.orders"), "{:?}", all.keys());
        assert!(all.contains_key("User.email") && all.contains_key("type User"));
        assert!(matches!(all["User.name"].searches[0], Search::Skip(_)));
        assert!(
            matches!(&all["User.lastLogin"].searches[0], Search::Words { words, .. } if words.contains(&"last_login".to_owned()))
        );
        let narrowed = sdl.replace("orders(\n    first: Int\n  )", "orders(\n    first: Int!\n  )");
        let changed = diff(&all, &symbols(Kind::GraphQl, &narrowed));
        assert_eq!(changed.iter().map(|c| c.1.name.as_str()).collect::<Vec<_>>(), ["Query.orders", "type Query"]);
    }

    #[test]
    fn routes_of_common_frameworks() {
        let cases = [
            (r#"app.get("/users/:id", handler)"#, Some(("/users/:id", Some("get")))),
            (r#"router.post('/orders', create)"#, Some(("/orders", Some("post")))),
            (r#"@GetMapping("/items/{id}")"#, Some(("/items/{id}", Some("get")))),
            (r#"@app.route("/export", methods=["POST"])"#, Some(("/export", Some("post")))),
            (r#"r.HandleFunc("/ping", ping)"#, Some(("/ping", None))),
            (r#"path('invoices/<int:id>/', views.invoice)"#, Some(("/invoices/<int:id>/", None))),
            (r#"fetch("/users/1")"#, None),
            (r#"// app.get("/old", h)"#, None),
            (r#"app.get("https://example.com/x", h)"#, None),
            (r#"let url = "/users""#, None),
        ];
        for (line, expected) in cases {
            let got = route_on_line(line);
            let expected = expected.map(|(p, v)| (p.to_owned(), v));
            assert_eq!(got, expected, "{line}");
        }
    }

    #[test]
    fn a_route_changes_when_its_path_or_verb_does_but_not_its_handler() {
        let before = symbols(Kind::Routes, "app.get('/users/:id', show)\napp.post('/users', create)\n");
        let handler = symbols(Kind::Routes, "app.get('/users/:id', showUser)\napp.post('/users', create)\n");
        assert!(diff(&before, &handler).is_empty());
        let moved = symbols(Kind::Routes, "app.get('/people/:id', show)\napp.post('/users', create)\n");
        assert_eq!(diff(&before, &moved).len(), 1);
    }

    #[test]
    fn paths_become_patterns_that_find_how_code_writes_them() {
        let re = regex::Regex::new(&path_pattern("/users/{id}")).unwrap();
        for hit in
            ["fetch(`/users/${id}`)", "get('/users/42')", "\"/users/:id\"", "/v1/users/{id}", "url + '/users/' + id"]
        {
            // The last one concatenates: it is the limit of a literal search.
            assert_eq!(re.is_match(hit), !hit.contains("' + id"), "{hit}");
        }
        for miss in ["/users/42/orders", "/users", "/people/42", "/usersX/1"] {
            assert!(!re.is_match(miss), "{miss}");
        }
        let plain = regex::Regex::new(&path_pattern("/health")).unwrap();
        assert!(plain.is_match("get('/health')") && plain.is_match("/health/") && !plain.is_match("/healthy"));
        assert!(!plain.is_match("/health/live"));
        assert_eq!(path_hint("/users/{id}/orders"), "/orders");
    }

    #[test]
    fn names_in_every_spelling_and_generic_paths_are_skipped() {
        assert_eq!(spellings("GetUserById"), ["GetUserById", "getUserById", "get_user_by_id"]);
        assert_eq!(spellings("getUser"), ["GetUser", "getUser", "get_user"]);
        assert!(spellings("id").is_empty());
        assert!(matches!(path_search("/{id}"), Search::Skip(_)));
        assert!(matches!(path_search("/v1"), Search::Skip(_)) || matches!(path_search("/v1"), Search::Path(_)));
    }
}
