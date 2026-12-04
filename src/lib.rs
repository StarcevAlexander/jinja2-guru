#![deny(missing_docs)]

//! Jinja2-style templating for Rust: variables, filters, conditionals,
//! loops with else, `set`, attribute access and a JSON value model,
//! split into a parser and a renderer. Zero dependencies.

/// The tokenizer, expression tree and evaluator.
pub mod parser;
/// The template renderer and built-in filters.
pub mod render;

pub use parser::{Expr, LiteralValue, RenderError, Token, parse_expression, tokenize};
pub use render::{ContextBuilder, Template, render};
