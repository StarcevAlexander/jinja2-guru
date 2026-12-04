use serde_json::Value;
use std::collections::BTreeMap;

/// Lexical piece of a template source.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// Literal text between tags.
    /// Literal text.
    Text(String),
    /// A double-brace output expression.
    Variable(Expr),
    /// A statement-percent block.
    /// A control statement.
    Statement(Statement),
    /// A closing end-tag.
    Boundary(String),
}

/// An expression tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A literal constant.
    Literal(LiteralValue),
    /// A name looked up in the context.
    Variable(String),
    /// An attribute or index access.
    Attribute(Box<Expr>, String),
    /// A filter application with arguments.
    Filter(Box<Expr>, String, Vec<Expr>),
    /// A binary operation.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// Logical negation.
    UnaryNot(Box<Expr>),
    /// Arithmetic negation.
    Negate(Box<Expr>),
}

/// Binary operators.
#[derive(Debug, Clone, PartialEq)]
pub enum BinOp {
    /// Addition or concatenation.
    Add,
    /// Subtraction.
    Sub,
    /// Multiplication.
    Mul,
    /// Division.
    Div,
    /// Equality.
    Eq,
    /// Inequality.
    NotEq,
    /// Greater than.
    Gt,
    /// Less than.
    Lt,
    /// Greater or equal.
    Ge,
    /// Less or equal.
    Le,
    /// Logical and, short-circuit.
    And,
    /// Logical or, short-circuit.
    Or,
}

/// Literal constants.
#[derive(Debug, Clone, PartialEq)]
pub enum LiteralValue {
    /// A quoted string.
    Str(String),
    /// An integer.
    Int(i64),
    /// A float.
    Float(f64),
    /// True or false.
    Bool(bool),
    /// The none literal.
    None,
}

/// Control-flow statements.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// Branches of conditions with an optional else body.
    If(Vec<(Expr, Vec<Node>)>, Option<Vec<Node>>),
    /// Iteration over an expression.
    For {
        /// The loop variable name.
        var: String,
        /// The iterable expression.
        iter: Expr,
        /// The loop body.
        body: Vec<Node>,
        /// Rendered when the iterable is empty.
        else_body: Vec<Node>,
    },
    /// Assigns an expression to a name.
    Set(String, Expr),
}

/// A node of the parsed template tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Literal text.
    Text(String),
    /// An interpolated expression.
    Output(Expr),
    /// A control statement.
    Statement(Statement),
}

/// Splits template source into tokens.
pub fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut rest = source.to_string();
    while let Some(open) = {
        let variable = rest.find("{{");
        let statement = rest.find("{%");
        match (variable, statement) {
            (Some(v), Some(s)) => Some(v.min(s)),
            (Some(v), None) => Some(v),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        }
    } {
        let is_statement = rest[open..].starts_with("{%");
        let (trim_left, after_open) = if rest[open + 2..].starts_with('-') {
            (true, open + 3)
        } else {
            (false, open + 2)
        };
        let mut chunk = rest[..open].to_string();
        if trim_left {
            chunk = chunk.trim_end().to_string();
        }
        tokens.push(Token::Text(chunk));
        let Some(close_offset) = rest[after_open..].find(if is_statement { "%}" } else { "}}" })
        else {
            break;
        };
        let close = after_open + close_offset;
        let close_trim = &rest[close - 1..close] == "-" && is_statement;
        let expression = rest[after_open..close].trim();
        if is_statement {
            let trimmed = expression.trim();
            let boundary = ["else", "endif", "endfor", "elif"]
                .iter()
                .any(|keyword| *keyword == trimmed || trimmed.starts_with(&format!("{keyword} ")));
            if boundary {
                tokens.push(Token::Boundary(trimmed.to_string()));
            } else if let Some(statement) = parse_statement(expression) {
                tokens.push(Token::Statement(statement));
            }
        } else if let Some(expr) = parse_expression(expression) {
            tokens.push(Token::Variable(expr));
        }
        let tail = if close_trim && rest.get(close + 2..close + 3) == Some("-") {
            let mut remainder = rest[close + 3..].to_string();
            remainder = remainder.trim_start().to_string();
            remainder
        } else {
            rest[close + 2..].to_string()
        };
        rest = tail;
    }
    if !rest.is_empty() {
        tokens.push(Token::Text(rest));
    }
    tokens
}

fn parse_statement(source: &str) -> Option<Statement> {
    let trimmed = source.trim();
    if let Some(rest) = trimmed.strip_prefix("if ") {
        let condition = parse_expression(rest.trim())?;
        return Some(Statement::If(
            vec![(condition, Vec::new())],
            Some(Vec::new()),
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("for ") {
        let (var, iter_source) = rest.trim().split_once(" in ")?;
        let iter = parse_expression(iter_source.trim())?;
        return Some(Statement::For {
            var: var.trim().to_string(),
            iter,
            body: Vec::new(),
            else_body: Vec::new(),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("set ") {
        let (name, expr_source) = rest.trim().split_once('=')?;
        let expr = parse_expression(expr_source.trim())?;
        return Some(Statement::Set(name.trim().to_string(), expr));
    }
    None
}

/// Parses a standalone expression string.
pub fn parse_expression(source: &str) -> Option<Expr> {
    parse_or(source.trim())
}

fn parse_or(source: &str) -> Option<Expr> {
    if let Some(at) = find_top_level(source, " or ") {
        let left = parse_and(&source[..at])?;
        let right = parse_and(&source[at + 4..])?;
        return Some(Expr::Binary(BinOp::Or, Box::new(left), Box::new(right)));
    }
    parse_and(source)
}

fn parse_and(source: &str) -> Option<Expr> {
    if let Some(at) = find_top_level(source, " and ") {
        let left = parse_comparison(&source[..at])?;
        let right = parse_comparison(&source[at + 5..])?;
        return Some(Expr::Binary(BinOp::And, Box::new(left), Box::new(right)));
    }
    parse_comparison(source)
}

fn parse_comparison(source: &str) -> Option<Expr> {
    let operators: [(&str, BinOp); 6] = [
        ("==", BinOp::Eq),
        ("!=", BinOp::NotEq),
        (">=", BinOp::Ge),
        ("<=", BinOp::Le),
        (">", BinOp::Gt),
        ("<", BinOp::Lt),
    ];
    for (needle, op) in operators {
        if let Some(at) = find_top_level(source, needle) {
            let left = parse_additive(&source[..at])?;
            let right = parse_additive(&source[at + needle.len()..])?;
            return Some(Expr::Binary(op, Box::new(left), Box::new(right)));
        }
    }
    parse_additive(source)
}

fn parse_additive(source: &str) -> Option<Expr> {
    for (needle, op) in [(" + ", BinOp::Add), (" - ", BinOp::Sub)] {
        if let Some(at) = find_top_level(source, needle) {
            let left = parse_multiplicative(&source[..at])?;
            let right = parse_multiplicative(&source[at + needle.len()..])?;
            return Some(Expr::Binary(op, Box::new(left), Box::new(right)));
        }
    }
    parse_multiplicative(source)
}

fn parse_multiplicative(source: &str) -> Option<Expr> {
    for (needle, op) in [(" * ", BinOp::Mul), (" / ", BinOp::Div)] {
        if let Some(at) = find_top_level(source, needle) {
            let left = parse_unary(&source[..at])?;
            let right = parse_unary(&source[at + needle.len()..])?;
            return Some(Expr::Binary(op, Box::new(left), Box::new(right)));
        }
    }
    parse_unary(source)
}

fn parse_unary(source: &str) -> Option<Expr> {
    let trimmed = source.trim();
    if let Some(rest) = trimmed.strip_prefix("not ") {
        return Some(Expr::UnaryNot(Box::new(parse_unary(rest)?)));
    }
    if let Some(rest) = trimmed.strip_prefix('-') {
        return Some(Expr::Negate(Box::new(parse_unary(rest)?)));
    }
    parse_primary(trimmed)
}

fn parse_primary(source: &str) -> Option<Expr> {
    let base = match source.chars().next() {
        Some('\'') | Some('"') => {
            let quote = source.chars().next().expect("checked above");
            let end = source[1..].find(quote)? + 1;
            Some((
                Expr::Literal(LiteralValue::Str(source[1..end].to_string())),
                end + 1,
            ))
        }
        Some('0'..='9') => {
            let end = source
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(source.len());
            let number = &source[..end];
            let literal = if number.contains('.') {
                LiteralValue::Float(number.parse().ok()?)
            } else {
                LiteralValue::Int(number.parse().ok()?)
            };
            Some((Expr::Literal(literal), end))
        }
        _ => {
            let (name, length) = take_name(source)?;
            let literal = match name.as_str() {
                "true" | "True" => Some(LiteralValue::Bool(true)),
                "false" | "False" => Some(LiteralValue::Bool(false)),
                "none" | "None" => Some(LiteralValue::None),
                _ => None,
            };
            match literal {
                Some(literal) => Some((Expr::Literal(literal), length)),
                None => {
                    let mut expr = Expr::Variable(name.clone());
                    let mut consumed = length;
                    let mut rest = &source[length..];
                    while let Some(rest_dotted) = rest.strip_prefix('.') {
                        let Some((attribute, attribute_length)) = take_name(rest_dotted) else {
                            break;
                        };
                        expr = Expr::Attribute(Box::new(expr), attribute);
                        consumed += 1 + attribute_length;
                        rest = &source[consumed..];
                    }
                    Some((expr, consumed))
                }
            }
        }
    }?;
    let mut expr = base.0;
    let mut cursor = base.1;
    loop {
        let mut rest = &source[cursor..];
        while rest.starts_with(' ') {
            rest = &rest[1..];
            cursor += 1;
        }
        if let Some(rest) = rest.strip_prefix('.') {
            let (name, length) = take_name(rest)?;
            expr = Expr::Attribute(Box::new(expr), name);
            cursor += 1 + length;
            continue;
        }
        if let Some(rest) = rest.strip_prefix('[') {
            let rest = rest.trim_start();
            if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                let end = rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len());
                let index = rest[..end].parse::<usize>().ok()?;
                expr = Expr::Attribute(Box::new(expr), index.to_string());
                cursor += 1 + end + 1;
                continue;
            }
            let quote = rest.chars().next()?;
            if quote != '\'' && quote != '"' {
                break;
            }
            let end = rest[1..].find(quote)?;
            let key = rest[1..1 + end].to_string();
            expr = Expr::Attribute(Box::new(expr), key);
            cursor += 1 + 1 + end + 2;
            continue;
        }
        if let Some(stripped) = rest.strip_prefix('|') {
            let skipped = stripped.len() - stripped.trim_start().len();
            cursor += skipped;
            let rest = stripped.trim_start();
            let (name, length) = take_name(rest)?;
            let mut arguments = Vec::new();
            if let Some(paren) = rest[length..].strip_prefix('(') {
                let close = paren.find(')')?;
                let inside = &paren[..close];
                if !inside.trim().is_empty() {
                    for argument in split_arguments(inside) {
                        arguments.push(parse_expression(argument.trim())?);
                    }
                }
                cursor += length + 1 + close + 2;
                expr = Expr::Filter(Box::new(expr), name, arguments);
                continue;
            }
            expr = Expr::Filter(Box::new(expr), name, arguments);
            cursor += length + 1;
            continue;
        }
        break;
    }
    Some(expr)
}

fn take_name(source: &str) -> Option<(String, usize)> {
    let length = source
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .count();
    if length == 0 {
        return None;
    }
    Some((source[..length].to_string(), length))
}

fn find_top_level(source: &str, needle: &str) -> Option<usize> {
    let mut depth = 0i32;
    let bytes = source.as_bytes();
    let needle_bytes = needle.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' => {
                let quote = bytes[index];
                index += 1;
                while index < bytes.len() && bytes[index] != quote {
                    index += 1;
                }
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {
                if depth == 0 && source[index..].starts_with(needle) {
                    return Some(index);
                }
            }
        }
        index += 1;
    }
    let _ = needle_bytes;
    None
}

fn split_arguments(source: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    for character in source.chars() {
        match in_string {
            Some(quote) => {
                current.push(character);
                if character == quote {
                    in_string = None;
                }
            }
            None => match character {
                '\'' | '"' => {
                    in_string = Some(character);
                    current.push(character);
                }
                '(' => {
                    depth += 1;
                    current.push(character);
                }
                ')' => {
                    depth -= 1;
                    current.push(character);
                }
                ',' if depth == 0 => parts.push(std::mem::take(&mut current)),
                other => current.push(other),
            },
        }
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }
    parts
}

/// Signature of a filter: input value, filter name, evaluated arguments.
pub type FilterFn = fn(&Value, &str, &[Value]) -> Result<Value, RenderError>;

/// Expression evaluator with scopes over a JSON context.
pub struct Evaluator<'a> {
    scopes: Vec<BTreeMap<String, Value>>,
    context: &'a Value,
    filter: FilterFn,
}

/// Why rendering failed.
#[derive(Debug, Clone)]
pub struct RenderError {
    /// Human-readable description.
    pub message: String,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RenderError {}

impl<'a> Evaluator<'a> {
    /// Evaluator over the context with the given filter hook.
    pub fn new(context: &'a Value, filter: FilterFn) -> Self {
        Self {
            scopes: vec![BTreeMap::new()],
            context,
            filter,
        }
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        for scope in self.scopes.iter().rev() {
            if let Some(value) = scope.get(name) {
                return Some(value.clone());
            }
        }
        self.context.get(name).cloned()
    }

    /// Binds a name in the innermost scope.
    pub fn set(&mut self, name: &str, value: Value) {
        self.scopes
            .last_mut()
            .expect("scope is never empty")
            .insert(name.to_string(), value);
    }

    /// Evaluates an expression to a value.
    pub fn eval(&mut self, expr: &Expr) -> Result<Value, RenderError> {
        match expr {
            Expr::Literal(literal) => Ok(literal_to_value(literal)),
            Expr::Variable(name) => Ok(self.lookup(name).unwrap_or(Value::Null)),
            Expr::Attribute(object, name) => {
                let object_value = self.eval(object)?;
                if let Ok(index) = name.parse::<usize>()
                    && let Some(value) = object_value.get(index)
                {
                    return Ok(value.clone());
                }
                Ok(object_value.get(name).cloned().unwrap_or(Value::Null))
            }
            Expr::Filter(inner, name, arguments) => {
                let value = self.eval(inner)?;
                let mut evaluated = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    evaluated.push(self.eval(argument)?);
                }
                (self.filter)(&value, name, &evaluated)
            }
            Expr::Binary(op, left, right) => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let left_value = self.eval(left)?;
                    let truthy = is_truthy(&left_value);
                    if *op == BinOp::And && !truthy {
                        return Ok(Value::Bool(false));
                    }
                    if *op == BinOp::Or && truthy {
                        return Ok(left_value);
                    }
                    return self.eval(right);
                }
                let left = self.eval(left)?;
                let right = self.eval(right)?;
                Ok(apply_binary(op, &left, &right))
            }
            Expr::UnaryNot(inner) => {
                let value = self.eval(inner)?;
                Ok(Value::Bool(!is_truthy(&value)))
            }
            Expr::Negate(inner) => {
                let value = self.eval(inner)?;
                match value {
                    Value::Number(number) => {
                        if let Some(int) = number.as_i64() {
                            Ok(Value::Number(serde_json::Number::from(-int)))
                        } else {
                            let float = -number.as_f64().unwrap_or(0.0);
                            Ok(serde_json::Number::from_f64(float)
                                .map_or(Value::Null, Value::Number))
                        }
                    }
                    _ => Ok(Value::Null),
                }
            }
        }
    }
}

fn literal_to_value(literal: &LiteralValue) -> Value {
    match literal {
        LiteralValue::Str(text) => Value::String(text.clone()),
        LiteralValue::Int(value) => Value::Number(serde_json::Number::from(*value)),
        LiteralValue::Float(value) => {
            serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number)
        }
        LiteralValue::Bool(value) => Value::Bool(*value),
        LiteralValue::None => Value::Null,
    }
}

/// Jinja truthiness: null and false are falsy, as are zero and empty strings.
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().map(|float| float != 0.0).unwrap_or(true),
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn apply_binary(op: &BinOp, left: &Value, right: &Value) -> Value {
    match op {
        BinOp::Eq => Value::Bool(values_equal(left, right)),
        BinOp::NotEq => Value::Bool(!values_equal(left, right)),
        BinOp::Gt | BinOp::Lt | BinOp::Ge | BinOp::Le => {
            let Some((a, b)) = as_numbers(left, right) else {
                return Value::Bool(false);
            };
            let result = match op {
                BinOp::Gt => a > b,
                BinOp::Lt => a < b,
                BinOp::Ge => a >= b,
                _ => a <= b,
            };
            Value::Bool(result)
        }
        BinOp::Add => match (left, right) {
            (Value::Number(a), Value::Number(b)) => number_op(a.as_f64(), b.as_f64(), |x, y| x + y),
            (Value::String(a), Value::String(b)) => Value::String(format!("{a}{b}")),
            (Value::Array(a), Value::Array(b)) => {
                let mut merged = a.clone();
                merged.extend(b.clone());
                Value::Array(merged)
            }
            _ => Value::Null,
        },
        BinOp::Sub | BinOp::Mul | BinOp::Div => {
            let Some((a, b)) = as_numbers(left, right) else {
                return Value::Null;
            };
            match op {
                BinOp::Sub => number_op(Some(a), Some(b), |x, y| x - y),
                BinOp::Mul => number_op(Some(a), Some(b), |x, y| x * y),
                _ => number_op(
                    Some(a),
                    Some(b),
                    |x, y| if y != 0.0 { x / y } else { f64::NAN },
                ),
            }
        }
        BinOp::And | BinOp::Or => Value::Bool(is_truthy(left) || is_truthy(right)),
    }
}

fn values_equal(left: &Value, right: &Value) -> bool {
    if left.is_number() && right.is_number() {
        return left.as_f64() == right.as_f64();
    }
    left == right
}

fn as_numbers(left: &Value, right: &Value) -> Option<(f64, f64)> {
    Some((left.as_f64()?, right.as_f64()?))
}

fn number_op(a: Option<f64>, b: Option<f64>, op: impl Fn(f64, f64) -> f64) -> Value {
    let result = op(a.unwrap_or(0.0), b.unwrap_or(0.0));
    if result.fract() == 0.0 && result.abs() < 9e15 {
        Value::Number(serde_json::Number::from(result as i64))
    } else {
        serde_json::Number::from_f64(result).map_or(Value::Null, Value::Number)
    }
}
