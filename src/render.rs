use serde_json::Value;
use std::collections::BTreeMap;

use crate::parser::{Evaluator, Node, Statement, Token};

/// A parsed template ready to render.
pub struct Template {
    nodes: Vec<Node>,
}

impl Template {
    /// Tokenizes and parses the source into nodes.
    pub fn parse(source: &str) -> Self {
        let tokens = crate::parser::tokenize(source);
        let mut cursor = 0usize;
        let nodes = parse_nodes(&tokens, &mut cursor, &[]);
        Self { nodes }
    }

    /// Renders with the context; fails on filter or lookup errors.
    pub fn render(&self, context: &Value) -> Result<String, crate::parser::RenderError> {
        let mut evaluator = Evaluator::new(context, apply_filter);
        let mut out = String::new();
        render_nodes(&self.nodes, &mut evaluator, &mut out)?;
        Ok(out)
    }
}

fn parse_nodes(tokens: &[Token], cursor: &mut usize, stoppers: &[&str]) -> Vec<Node> {
    let mut nodes = Vec::new();
    while *cursor < tokens.len() {
        match &tokens[*cursor] {
            Token::Text(text) => {
                if !text.is_empty() {
                    nodes.push(Node::Text(text.clone()));
                }
                *cursor += 1;
            }
            Token::Variable(expr) => {
                nodes.push(Node::Output(expr.clone()));
                *cursor += 1;
            }
            Token::Statement(statement) => {
                *cursor += 1;
                match statement {
                    Statement::If(branches, _else) => {
                        let mut resolved: Vec<(crate::parser::Expr, Vec<Node>)> = Vec::new();
                        let mut resolved_else: Option<Vec<Node>> = None;
                        let mut branch_index = 0usize;
                        let mut pending_condition: Option<crate::parser::Expr> = None;
                        loop {
                            let condition = match pending_condition.take() {
                                Some(expr) => expr,
                                None if branch_index < branches.len() => {
                                    branches[branch_index].0.clone()
                                }
                                None => {
                                    let Some(Token::Boundary(source)) = tokens.get(*cursor) else {
                                        break;
                                    };
                                    let keyword = source.split(' ').next().unwrap_or("");
                                    if keyword != "elif" {
                                        break;
                                    }
                                    match crate::parser::parse_expression(
                                        source.trim_start_matches("elif"),
                                    ) {
                                        Some(expr) => expr,
                                        None => break,
                                    }
                                }
                            };
                            let body = parse_nodes(tokens, cursor, &["elif", "else", "endif"]);
                            resolved.push((condition, body));
                            branch_index += 1;
                            match boundary_keyword(tokens, cursor).as_deref() {
                                Some("elif") => {
                                    pending_condition = match &tokens[*cursor] {
                                        Token::Boundary(source) => crate::parser::parse_expression(
                                            source.trim_start_matches("elif"),
                                        ),
                                        _ => None,
                                    };
                                    *cursor += 1;
                                    continue;
                                }
                                Some("else") => {
                                    *cursor += 1;
                                    resolved_else = Some(parse_nodes(tokens, cursor, &["endif"]));
                                    *cursor += 1;
                                    break;
                                }
                                _ => {
                                    *cursor += 1;
                                    break;
                                }
                            }
                        }
                        nodes.push(Node::Statement(Statement::If(resolved, resolved_else)));
                    }
                    Statement::For {
                        var,
                        iter,
                        body: _,
                        else_body: _,
                    } => {
                        let body = parse_nodes(tokens, cursor, &["else", "endfor"]);
                        let mut else_body = Vec::new();
                        if boundary_keyword(tokens, cursor).as_deref() == Some("else") {
                            *cursor += 1;
                            else_body = parse_nodes(tokens, cursor, &["endfor"]);
                        }
                        *cursor += 1;
                        nodes.push(Node::Statement(Statement::For {
                            var: var.clone(),
                            iter: iter.clone(),
                            body,
                            else_body,
                        }));
                    }
                    Statement::Set(name, expr) => {
                        nodes.push(Node::Statement(Statement::Set(name.clone(), expr.clone())));
                    }
                }
            }
            Token::Boundary(name) => {
                let keyword = name.split(' ').next().unwrap_or(name);
                if stoppers.contains(&keyword) {
                    return nodes;
                }
                if keyword == "endif" || keyword == "endfor" {
                    *cursor += 1;
                    return nodes;
                }
                *cursor += 1;
            }
        }
    }
    nodes
}

fn boundary_keyword(tokens: &[Token], cursor: &usize) -> Option<String> {
    match tokens.get(*cursor) {
        Some(Token::Boundary(name)) => Some(name.split(' ').next().unwrap_or(name).to_string()),
        _ => None,
    }
}

fn render_nodes(
    nodes: &[Node],
    evaluator: &mut Evaluator,
    out: &mut String,
) -> Result<(), crate::parser::RenderError> {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Output(expr) => {
                let value = evaluator.eval(expr)?;
                match &value {
                    Value::Null => {}
                    Value::Bool(flag) => out.push_str(if *flag { "True" } else { "False" }),
                    Value::Array(_) => {}
                    Value::Object(_) => {}
                    other => out.push_str(&value_to_string(other)),
                }
            }
            Node::Statement(Statement::Set(name, expr)) => {
                let value = evaluator.eval(expr)?;
                evaluator.set(name, value);
            }
            Node::Statement(Statement::If(branches, else_body)) => {
                let taken = branches.iter().find_map(|(condition, body)| {
                    let value = evaluator.eval(condition).ok()?;
                    crate::parser::is_truthy(&value).then(|| body.clone())
                });
                match taken {
                    Some(body) => render_nodes(&body, evaluator, out)?,
                    None => {
                        if let Some(else_body) = else_body {
                            render_nodes(else_body, evaluator, out)?;
                        }
                    }
                }
            }
            Node::Statement(Statement::For {
                var,
                iter,
                body,
                else_body,
            }) => {
                let iterable = evaluator.eval(iter)?;
                let items = iterable_to_items(&iterable);
                if items.is_empty() {
                    render_nodes(else_body.as_slice(), evaluator, out)?;
                } else {
                    let total = items.len();
                    for (index, item) in items.into_iter().enumerate() {
                        evaluator.set(var, item);
                        evaluator.set(
                            "loop",
                            serde_json::json!({
                                "index0": index,
                                "index": index + 1,
                                "first": index == 0,
                                "last": index + 1 == total,
                                "length": total,
                            }),
                        );
                        render_nodes(body, evaluator, out)?;
                    }
                    evaluator.set("loop", Value::Null);
                }
            }
        }
    }
    Ok(())
}

fn iterable_to_items(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(list) => list.clone(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| serde_json::json!({"key": key.clone(), "value": value.clone()}))
            .collect(),
        Value::String(text) => text
            .chars()
            .map(|character| Value::String(character.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

fn value_to_string(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

/// The built-in filter dispatch: upper, lower, join, trim and more.
pub fn apply_filter(
    value: &Value,
    name: &str,
    arguments: &[Value],
) -> Result<Value, crate::parser::RenderError> {
    let argument = |index: usize| arguments.get(index).cloned().unwrap_or(Value::Null);
    let result = match name {
        "upper" => string_map(value, |text| text.to_uppercase()),
        "lower" => string_map(value, |text| text.to_lowercase()),
        "capitalize" => string_map(value, |text| {
            let mut characters = text.chars();
            match characters.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>()
                        + characters.as_str().to_lowercase().as_str()
                }
                None => String::new(),
            }
        }),
        "title" => string_map(value, |text| {
            let mut result = String::new();
            let mut at_start = true;
            for character in text.chars() {
                if character.is_whitespace() {
                    at_start = true;
                    result.push(character);
                } else if at_start {
                    result.push(character.to_uppercase().next().unwrap_or(character));
                    at_start = false;
                } else {
                    result.push(character.to_lowercase().next().unwrap_or(character));
                }
            }
            result
        }),
        "trim" => string_map(value, |text| text.trim().to_string()),
        "length" | "count" => Value::Number(serde_json::Number::from(match value {
            Value::String(text) => text.chars().count(),
            Value::Array(list) => list.len(),
            Value::Object(map) => map.len(),
            _ => 0,
        })),
        "join" => match value {
            Value::Array(list) => {
                let separator = argument(0).as_str().map(str::to_string).unwrap_or_default();
                let parts: Vec<String> = list.iter().map(value_to_string).collect();
                Value::String(parts.join(&separator))
            }
            _ => Value::Null,
        },
        "default" => {
            if arguments.is_empty() || crate::parser::is_truthy(value) {
                value.clone()
            } else {
                argument(0)
            }
        }
        "first" => match value {
            Value::Array(list) => list.first().cloned().unwrap_or(Value::Null),
            Value::String(text) => text
                .chars()
                .next()
                .map_or(Value::Null, |c| Value::String(c.to_string())),
            _ => Value::Null,
        },
        "last" => match value {
            Value::Array(list) => list.last().cloned().unwrap_or(Value::Null),
            Value::String(text) => text
                .chars()
                .last()
                .map_or(Value::Null, |c| Value::String(c.to_string())),
            _ => Value::Null,
        },
        "sum" => numbers_of(value)
            .iter()
            .copied()
            .fold(0.0, |acc, x| acc + x)
            .into_number(),
        "min" => numbers_of(value)
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            .into_number(),
        "max" => numbers_of(value)
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
            .into_number(),
        "reverse" => match value {
            Value::Array(list) => {
                let mut reversed = list.clone();
                reversed.reverse();
                Value::Array(reversed)
            }
            Value::String(text) => Value::String(text.chars().rev().collect()),
            _ => Value::Null,
        },
        "sort" => match value {
            Value::Array(list) => {
                let mut sorted = list.clone();
                sorted.sort_by(|a, b| match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => a.partial_cmp(&b).expect("finite numbers"),
                    _ => a.to_string().cmp(&b.to_string()),
                });
                Value::Array(sorted)
            }
            _ => Value::Null,
        },
        "replace" => match value {
            Value::String(text) => Value::String(text.replace(
                argument(0).as_str().unwrap_or(""),
                argument(1).as_str().unwrap_or(""),
            )),
            _ => Value::Null,
        },
        "abs" => match value.as_f64() {
            Some(number) => Value::Number(serde_json::Number::from(number.abs() as i64)),
            None => Value::Null,
        },
        "round" => match value.as_f64() {
            Some(number) => {
                let precision = argument(0).as_i64().unwrap_or(0) as i32;
                let factor = 10f64.powi(precision);
                Value::Number(serde_json::Number::from((number * factor).round() as i64))
            }
            None => Value::Null,
        },
        "int" => match value.as_f64() {
            Some(number) => Value::Number(serde_json::Number::from(number as i64)),
            None => Value::Number(serde_json::Number::from(0)),
        },
        "escape" | "e" => string_map(value, |text| {
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        }),
        _ => {
            return Err(crate::parser::RenderError {
                message: format!("unknown filter {name:?}"),
            });
        }
    };
    Ok(result)
}

trait IntoNumber {
    fn into_number(self) -> Value;
}

impl IntoNumber for f64 {
    fn into_number(self) -> Value {
        if self.fract() == 0.0 && self.abs() < 9e15 {
            Value::Number(serde_json::Number::from(self as i64))
        } else {
            serde_json::Number::from_f64(self).map_or(Value::Null, Value::Number)
        }
    }
}

fn string_map(value: &Value, op: impl Fn(String) -> String) -> Value {
    match value {
        Value::String(text) => Value::String(op(text.clone())),
        Value::Number(number) => Value::String(op(number.to_string())),
        _ => Value::Null,
    }
}

fn numbers_of(value: &Value) -> Vec<f64> {
    match value {
        Value::Array(list) => list.iter().filter_map(Value::as_f64).collect(),
        _ => vec![value.as_f64().unwrap_or(0.0)],
    }
}

/// Fluent builder for a JSON object context.
pub struct ContextBuilder(BTreeMap<String, Value>);

impl ContextBuilder {
    /// An empty context.
    pub fn new() -> Self {
        Self(BTreeMap::new())
    }

    /// Adds or replaces a variable.
    pub fn set(mut self, name: impl Into<String>, value: Value) -> Self {
        self.0.insert(name.into(), value);
        self
    }

    /// Builds the JSON object.
    pub fn build(self) -> Value {
        Value::Object(self.0.into_iter().collect())
    }
}

impl Default for ContextBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// One-shot parse and render.
pub fn render(source: &str, context: &Value) -> Result<String, crate::parser::RenderError> {
    Template::parse(source).render(context)
}
