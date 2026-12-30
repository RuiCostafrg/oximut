//! AST-based single-edit mutation generation. Inactive instrumentation is identity.
use std::{borrow::Cow, collections::BTreeSet, path::Path, sync::Arc};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};
use oxc_syntax::{
    operator::{
        AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator, UpdateOperator,
    },
    scope::ScopeFlags,
};
use oximut_core::{Location, Mutant, Position};
use sha2::{Digest, Sha256};

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Generated {
    pub mutants: Vec<Mutant>,
    pub diagnostics: Vec<String>,
}

impl Generated {
    /// Make mutants whose module and source map are equal share one allocation each.
    ///
    /// Generation shares them already; a deserialized value (a cache hit) holds a copy per
    /// mutant, and a file can have hundreds of mutants.
    pub fn share_modules(&mut self) {
        let mut previous: Option<(Arc<str>, Arc<serde_json::Value>)> = None;
        for mutant in &mut self.mutants {
            if let Some((code, map)) = &previous {
                if *mutant.code == **code {
                    mutant.code = Arc::clone(code);
                }
                if *mutant.map == **map {
                    mutant.map = Arc::clone(map);
                }
            }
            previous = Some((Arc::clone(&mutant.code), Arc::clone(&mutant.map)));
        }
    }
}

/// The mutator families a run selects; empty selects every family.
pub type Families = BTreeSet<String>;

pub const ARITHMETIC: &str = "arithmetic";
pub const ARRAY: &str = "array-declaration";
pub const ARROW: &str = "arrow-function";
pub const ASSIGNMENT: &str = "assignment-operator";
pub const BLOCK: &str = "block-statement";
pub const BOOLEAN: &str = "boolean-literal";
pub const COMPARISON: &str = "comparison-boundary";
pub const CONDITIONAL: &str = "conditional-expression";
pub const EQUALITY: &str = "equality-operator";
pub const LOGICAL: &str = "logical-operator";
pub const METHOD: &str = "method-expression";
pub const OBJECT: &str = "object-literal";
pub const OPTIONAL: &str = "optional-chaining";
pub const REGEX: &str = "regex";
pub const STRING: &str = "string-literal";
pub const UNARY: &str = "unary-operator";
pub const UPDATE: &str = "update-operator";

/// What replaces an empty string (StrykerJS: `"Stryker was here!"`) and an empty
/// array (`["Stryker was here"]`), so that "the value is still empty" is a mutant.
const EMPTY_STRING: &str = "\"Oximut was here!\"";
const EMPTY_TEMPLATE: &str = "`Oximut was here!`";
const EMPTY_ARRAY: &str = "[\"Oximut was here\"]";

/// One weapon-regex level-1 rewrite: the byte range of the pattern it replaces
/// and the text that goes there.
struct RegexMutation {
    start: usize,
    end: usize,
    replacement: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Brace {
    NotQuantifier,
    Invalid,
    Valid(usize),
}

/// The weapon-regex mutations StrykerJS selects (`mutationLevels: [1]`): `^` and
/// `$` removal, character-class and predefined-class negation, Unicode property
/// negation, quantifier removal and lookaround negation.
///
/// This is a small JS-regex parser rather than a regex engine: it validates the
/// pattern and records those token rewrites. A pattern it cannot parse produces
/// no mutants, which is what StrykerJS does when weapon-regex throws.
struct RegexParser<'a> {
    pattern: &'a str,
    pos: usize,
    unicode: bool,
    mutations: Vec<RegexMutation>,
}

impl<'a> RegexParser<'a> {
    fn new(pattern: &'a str, flags: &str) -> Self {
        RegexParser {
            pattern,
            pos: 0,
            unicode: flags.contains('u') || flags.contains('v'),
            mutations: vec![],
        }
    }

    fn parse(mut self) -> Option<Vec<RegexMutation>> {
        self.disjunction()?;
        if self.pos != self.pattern.len() {
            return None;
        }
        if self.pattern == "^" || self.pattern == "$" {
            // The anchor is the tree root, and weapon-regex only removes
            // anchors below a node.
            self.mutations.clear();
        }
        Some(self.mutations)
    }

    fn peek(&self) -> Option<char> {
        self.pattern[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn push(&mut self, start: usize, end: usize, replacement: impl Into<String>) {
        self.mutations.push(RegexMutation {
            start,
            end,
            replacement: replacement.into(),
        });
    }

    fn disjunction(&mut self) -> Option<()> {
        let mut preceding_pipe = None;
        loop {
            let start = self.pos;
            let lone_anchor = self.alternative()?;
            let end = self.pos;
            let pipe = self.pos;
            if self.eat('|') {
                if let Some(index) = lone_anchor {
                    // A lone anchor leaves an empty alternative. The printer
                    // drops that alternative together with one `|`; prefer the
                    // preceding one so the following alternative keeps its
                    // separator, as in `a|^|b` -> `a|b`.
                    if let Some(preceding) = preceding_pipe {
                        self.mutations[index].start = preceding;
                        self.mutations[index].end = end;
                    } else {
                        self.mutations[index].start = start;
                        self.mutations[index].end = self.pos;
                    }
                }
                preceding_pipe = Some(pipe);
            } else {
                if let (Some(index), Some(preceding)) = (lone_anchor, preceding_pipe) {
                    self.mutations[index].start = preceding;
                    self.mutations[index].end = end;
                }
                return Some(());
            }
        }
    }

    /// Returns the anchor-removal mutation that empties this alternative, if
    /// the alternative is exactly one bare `^` or `$`.
    fn alternative(&mut self) -> Option<Option<usize>> {
        let mut lone_anchor = None;
        let mut terms = 0;
        while !matches!(self.peek(), None | Some('|' | ')')) {
            let first = self.mutations.len();
            let anchor = self.term()?;
            terms += 1;
            if anchor {
                lone_anchor = Some(first);
            }
        }
        Some(if terms == 1 { lone_anchor } else { None })
    }

    /// Returns true for a bare `^` or `$`, which the printer may treat as an
    /// empty alternative when it is the only term.
    fn term(&mut self) -> Option<bool> {
        match self.peek()? {
            '^' | '$' => {
                let start = self.pos;
                self.bump();
                self.push(start, self.pos, "");
                let before_quantifier = self.pos;
                self.quantifier()?;
                Some(self.pos == before_quantifier)
            }
            '(' => {
                self.group()?;
                self.quantifier()?;
                Some(false)
            }
            '[' => {
                self.class()?;
                self.quantifier()?;
                Some(false)
            }
            '\\' => {
                self.escape(false)?;
                self.quantifier()?;
                Some(false)
            }
            '.' => {
                self.bump();
                self.quantifier()?;
                Some(false)
            }
            '*' | '+' | '?' => None,
            '{' => match self.brace() {
                // `{2}` with nothing to repeat is an error; a `{` that does not
                // look like a quantifier is a literal atom (as in JS Annex B).
                Brace::NotQuantifier => {
                    self.bump();
                    self.quantifier()?;
                    Some(false)
                }
                Brace::Invalid | Brace::Valid(_) => None,
            },
            _ => {
                self.bump();
                self.quantifier()?;
                Some(false)
            }
        }
    }

    fn group(&mut self) -> Option<()> {
        let start = self.pos;
        self.bump(); // `(`
        if self.eat('?') {
            if self.eat('=') {
                self.push(start, start + 3, "(?!");
                self.disjunction()?;
            } else if self.eat('!') {
                self.push(start, start + 3, "(?=");
                self.disjunction()?;
            } else if self.eat('<') {
                if self.eat('=') {
                    self.push(start, start + 4, "(?<!");
                    self.disjunction()?;
                } else if self.eat('!') {
                    self.push(start, start + 4, "(?<=");
                    self.disjunction()?;
                } else {
                    let name_start = self.pos;
                    while !matches!(self.peek(), None | Some('>' | ')')) {
                        self.bump();
                    }
                    if self.pos == name_start || !self.eat('>') {
                        return None;
                    }
                    self.disjunction()?;
                }
            } else if self.eat(':') {
                self.disjunction()?;
            } else {
                return None;
            }
        } else {
            self.disjunction()?;
        }
        self.eat(')').then_some(())
    }

    fn class(&mut self) -> Option<()> {
        let start = self.pos;
        self.bump(); // `[`
        let negated = self.eat('^');
        if negated {
            self.push(start, start + 2, "[");
        } else {
            self.push(start, start + 1, "[^");
        }
        loop {
            match self.peek() {
                None => return None,
                Some(']') => {
                    self.bump();
                    return Some(());
                }
                Some('\\') => self.escape(true)?,
                Some(_) => {
                    self.bump();
                }
            }
        }
    }

    /// Consume one escape and record a predefined or Unicode class negation.
    /// `in_class` follows weapon-regex, which accepts any identity escape in a
    /// class but only syntax escapes under `u`/`v` outside one.
    fn escape(&mut self, in_class: bool) -> Option<()> {
        let start = self.pos;
        self.bump(); // `\`
        let escaped = self.bump()?;
        match escaped {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' | 'v' => {
                let negated = match escaped {
                    'd' => 'D',
                    'D' => 'd',
                    'w' => 'W',
                    'W' => 'w',
                    's' => 'S',
                    'S' => 's',
                    _ => 'V',
                };
                self.push(start, self.pos, format!("\\{negated}"));
            }
            'p' | 'P' => {
                if self.unicode {
                    if !self.eat('{') {
                        return None;
                    }
                    let body = self.pos;
                    while !matches!(self.peek(), None | Some('}')) {
                        self.bump();
                    }
                    if self.pos == body || !self.eat('}') {
                        return None;
                    }
                    let kind = if escaped == 'p' { 'P' } else { 'p' };
                    self.push(
                        start,
                        self.pos,
                        format!("\\{kind}{}", &self.pattern[body - 1..self.pos]),
                    );
                }
            }
            'b' | 'B' => {}
            'k' => {
                if self.eat('<') {
                    let name = self.pos;
                    while !matches!(self.peek(), None | Some('>' | ')')) {
                        self.bump();
                    }
                    if self.pos == name || !self.eat('>') {
                        return None;
                    }
                } else if self.unicode && !in_class {
                    return None;
                }
            }
            'x' => {
                if self.unicode && !in_class {
                    for _ in 0..2 {
                        if !self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                            return None;
                        }
                        self.bump();
                    }
                }
            }
            'u' => {
                if self.unicode && !in_class {
                    if self.eat('{') {
                        let digits = self.pos;
                        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                            self.bump();
                        }
                        let count = self.pos - digits;
                        if count == 0 || count > 6 || !self.eat('}') {
                            return None;
                        }
                        let value =
                            u32::from_str_radix(&self.pattern[digits..self.pos - 1], 16).ok()?;
                        if value > 0x10FFFF {
                            return None;
                        }
                    } else {
                        for _ in 0..4 {
                            if !self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                                return None;
                            }
                            self.bump();
                        }
                    }
                }
            }
            'c' => {
                if self.unicode && !in_class {
                    if !self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        return None;
                    }
                    self.bump();
                } else if self.peek().is_some_and(|c| c != ']') {
                    self.bump();
                }
            }
            '0'..='9' => {}
            // Control escapes, valid with every flag.
            'f' | 'n' | 'r' | 't' => {}
            _ => {
                if self.unicode
                    && !in_class
                    && !matches!(
                        escaped,
                        '^' | '$'
                            | '\\'
                            | '.'
                            | '*'
                            | '+'
                            | '?'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                            | '|'
                            | '/'
                    )
                {
                    return None;
                }
            }
        }
        Some(())
    }

    fn quantifier(&mut self) -> Option<()> {
        let start = self.pos;
        match self.peek() {
            Some('*' | '+' | '?') => {
                self.bump();
            }
            Some('{') => match self.brace() {
                Brace::Valid(end) => self.pos = end,
                Brace::Invalid => return None,
                Brace::NotQuantifier => return Some(()),
            },
            _ => return Some(()),
        }
        if matches!(self.peek(), Some('?' | '+')) {
            self.bump();
        }
        self.push(start, self.pos, "");
        if self.at_quantifier() { None } else { Some(()) }
    }

    fn at_quantifier(&self) -> bool {
        matches!(self.peek(), Some('*' | '+' | '?'))
            || (self.peek() == Some('{') && self.brace() != Brace::NotQuantifier)
    }

    fn brace(&self) -> Brace {
        let bytes = self.pattern.as_bytes();
        let mut i = self.pos;
        if bytes.get(i) != Some(&b'{') {
            return Brace::NotQuantifier;
        }
        i += 1;
        let min_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == min_start {
            return Brace::NotQuantifier;
        }
        let Ok(min) = self.pattern[min_start..i].parse::<u32>() else {
            return Brace::Invalid;
        };
        if min > i32::MAX as u32 {
            return Brace::Invalid;
        }
        if bytes.get(i) == Some(&b'}') {
            return Brace::Valid(i + 1);
        }
        if bytes.get(i) != Some(&b',') {
            return Brace::NotQuantifier;
        }
        i += 1;
        if bytes.get(i) == Some(&b'}') {
            return Brace::Valid(i + 1);
        }
        let max_start = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == max_start || bytes.get(i) != Some(&b'}') {
            return Brace::NotQuantifier;
        }
        let Ok(max) = self.pattern[max_start..i].parse::<u32>() else {
            return Brace::Invalid;
        };
        if max > i32::MAX as u32 {
            return Brace::Invalid;
        }
        if min > max {
            Brace::Invalid
        } else {
            Brace::Valid(i + 1)
        }
    }
}

fn regex_mutations(pattern: &str, flags: &str) -> Option<Vec<RegexMutation>> {
    RegexParser::new(pattern, flags).parse()
}

/// Whether `/pattern/flags` is a regex literal the engine accepts. The module parser
/// leaves the pattern alone, and one bad literal stops the whole file from loading.
fn is_regex_literal(pattern: &str, flags: &str) -> bool {
    let options = oxc_regular_expression::Options::default();
    let allocator = Allocator::default();
    oxc_regular_expression::LiteralParser::new(&allocator, pattern, Some(flags), options)
        .parse()
        .is_ok()
}

fn mutated_pattern(pattern: &str, mutation: &RegexMutation) -> String {
    let mut mutated = String::with_capacity(pattern.len() + mutation.replacement.len());
    mutated.push_str(&pattern[..mutation.start]);
    mutated.push_str(&mutation.replacement);
    mutated.push_str(&pattern[mutation.end..]);
    mutated
}

/// Babel's `types.stringLiteral` printing, which is what StrykerJS yields for a
/// `new RegExp("...")` pattern: double quotes and the same escapes.
fn js_string_literal(value: &str) -> String {
    let mut literal = String::with_capacity(value.len() + 2);
    literal.push('"');
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => literal.push_str("\\\\"),
            '"' => literal.push_str("\\\""),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\t' => literal.push_str("\\t"),
            '\u{0008}' => literal.push_str("\\b"),
            '\u{000c}' => literal.push_str("\\f"),
            '\u{2028}' => literal.push_str("\\u2028"),
            '\u{2029}' => literal.push_str("\\u2029"),
            '\0' => {
                if chars.peek().is_some_and(char::is_ascii_digit) {
                    literal.push('\0');
                } else {
                    literal.push_str("\\0");
                }
            }
            _ => literal.push(c),
        }
    }
    literal.push('"');
    literal
}

/// StrykerJS's MethodExpression table: a method call is replaced by its opposite
/// (`Some`) or removed, leaving the receiver (`None`).
const METHOD_RULES: &[(&str, Option<&str>)] = &[
    ("charAt", None),
    ("endsWith", Some("startsWith")),
    ("every", Some("some")),
    ("filter", None),
    ("max", Some("min")),
    ("min", Some("max")),
    ("reverse", None),
    ("setDate", Some("setTime")),
    ("setFullYear", Some("setMonth")),
    ("setHours", Some("setMinutes")),
    ("setMilliseconds", Some("setSeconds")),
    ("setMinutes", Some("setHours")),
    ("setMonth", Some("setFullYear")),
    ("setSeconds", Some("setMilliseconds")),
    ("setTime", Some("setDate")),
    ("setUTCDate", Some("setTime")),
    ("setUTCFullYear", Some("setUTCMonth")),
    ("setUTCHours", Some("setUTCMinutes")),
    ("setUTCMilliseconds", Some("setUTCSeconds")),
    ("setUTCMinutes", Some("setUTCHours")),
    ("setUTCMonth", Some("setUTCFullYear")),
    ("setUTCSeconds", Some("setUTCMilliseconds")),
    ("slice", None),
    ("some", Some("every")),
    ("sort", None),
    ("startsWith", Some("endsWith")),
    ("substr", None),
    ("substring", None),
    ("toLocaleLowerCase", Some("toLocaleUpperCase")),
    ("toLocaleUpperCase", Some("toLocaleLowerCase")),
    ("toLowerCase", Some("toUpperCase")),
    ("toUpperCase", Some("toLowerCase")),
    ("trim", None),
    ("trimEnd", Some("trimStart")),
    ("trimStart", Some("trimEnd")),
];

/// One token-level rewrite: the family it belongs to, the token the AST says is
/// there, and its replacement. An operator may carry several rules (`<` has a
/// boundary and an equality rewrite); each becomes its own mutant.
///
/// Adding a family means adding rules here (and its name to
/// `oximut_core::MUTATOR_FAMILIES`) plus, for a new node type, one `visit_*`
/// method that calls `Collector::token`.
type Rule = (&'static str, &'static str, &'static str);

fn binary_rules(operator: BinaryOperator) -> &'static [Rule] {
    use BinaryOperator::*;
    match operator {
        LessThan => &[(COMPARISON, "<", "<="), (EQUALITY, "<", ">=")],
        LessEqualThan => &[(COMPARISON, "<=", "<"), (EQUALITY, "<=", ">")],
        GreaterThan => &[(COMPARISON, ">", ">="), (EQUALITY, ">", "<=")],
        GreaterEqualThan => &[(COMPARISON, ">=", ">"), (EQUALITY, ">=", "<")],
        StrictEquality => &[(EQUALITY, "===", "!==")],
        StrictInequality => &[(EQUALITY, "!==", "===")],
        Equality => &[(EQUALITY, "==", "!=")],
        Inequality => &[(EQUALITY, "!=", "==")],
        Addition => &[(ARITHMETIC, "+", "-")],
        Subtraction => &[(ARITHMETIC, "-", "+")],
        Multiplication => &[(ARITHMETIC, "*", "/")],
        Division => &[(ARITHMETIC, "/", "*")],
        _ => &[],
    }
}

fn logical_rules(operator: LogicalOperator) -> &'static [Rule] {
    match operator {
        LogicalOperator::And => &[(LOGICAL, "&&", "||")],
        LogicalOperator::Or => &[(LOGICAL, "||", "&&")],
        LogicalOperator::Coalesce => &[(LOGICAL, "??", "&&")],
    }
}

fn unary_rules(operator: UnaryOperator) -> &'static [Rule] {
    match operator {
        UnaryOperator::UnaryPlus => &[(UNARY, "+", "-")],
        UnaryOperator::UnaryNegation => &[(UNARY, "-", "+")],
        UnaryOperator::BitwiseNot => &[(UNARY, "~", "")],
        // Negation removal is StrykerJS's BooleanLiteral mutation of `!x`; it is
        // grouped here, with the other prefix operators, so `boolean-literal`
        // keeps generating exactly what it always did.
        UnaryOperator::LogicalNot => &[(UNARY, "!", "")],
        _ => &[],
    }
}

fn update_rules(operator: UpdateOperator) -> &'static [Rule] {
    match operator {
        UpdateOperator::Increment => &[(UPDATE, "++", "--")],
        UpdateOperator::Decrement => &[(UPDATE, "--", "++")],
    }
}

fn assignment_rules(operator: AssignmentOperator) -> &'static [Rule] {
    use AssignmentOperator::*;
    match operator {
        Addition => &[(ASSIGNMENT, "+=", "-=")],
        Subtraction => &[(ASSIGNMENT, "-=", "+=")],
        Multiplication => &[(ASSIGNMENT, "*=", "/=")],
        Division => &[(ASSIGNMENT, "/=", "*=")],
        Remainder => &[(ASSIGNMENT, "%=", "*=")],
        ShiftLeft => &[(ASSIGNMENT, "<<=", ">>=")],
        ShiftRight => &[(ASSIGNMENT, ">>=", "<<=")],
        BitwiseAnd => &[(ASSIGNMENT, "&=", "|=")],
        BitwiseOR => &[(ASSIGNMENT, "|=", "&=")],
        LogicalAnd => &[(ASSIGNMENT, "&&=", "||=")],
        LogicalOr => &[(ASSIGNMENT, "||=", "&&=")],
        LogicalNullish => &[(ASSIGNMENT, "??=", "&&=")],
        _ => &[],
    }
}

/// What an edit replaces, which decides how a shared module switches it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A statement list (`span == expression`): the switch runs it or skips it
    /// (`if (active) {} else { .. }`), since a statement cannot sit in a ternary.
    Statements,
    /// Text inside an expression, which the switch wraps as a whole.
    Expression,
}

struct Edit {
    span: Span,
    expression: Span,
    kind: Kind,
    operator: &'static str,
    replacement: Cow<'static, str>,
    load_time: bool,
    /// Spans the static (single-mutant) code parenthesizes so the replaced
    /// token swaps one operator and nothing else: `a && b && c` with its first
    /// `&&` turned into `||` is `(a || b) && c`, not `a || b && c`. Switched
    /// code already wraps every edited expression, so it needs none.
    wrap: Vec<Span>,
}

/// Where a logical expression sits among other logical expressions, which is
/// all that decides whether swapping its operator regroups its neighbours.
struct Grouping {
    /// The operator of an unparenthesized logical expression this one is a direct operand of.
    parent: Option<LogicalOperator>,
    /// Unparenthesized logical operands of this expression.
    operands: Vec<(Span, LogicalOperator)>,
}

/// `&&` binds tighter than `||` and `??`; the latter two do not mix with the
/// former or each other without parentheses.
fn logical_precedence(operator: LogicalOperator) -> u8 {
    match operator {
        LogicalOperator::And => 2,
        LogicalOperator::Or | LogicalOperator::Coalesce => 1,
    }
}

impl Grouping {
    fn wraps(&self, expression: Span, replacement: &str) -> Vec<Span> {
        let replaced = if replacement == "&&" { 2 } else { 1 };
        let mut spans: Vec<Span> = self
            .operands
            .iter()
            .filter(|(_, operator)| logical_precedence(*operator) < replaced)
            .map(|(span, _)| *span)
            .collect();
        if let Some(parent) = self.parent
            && (replaced < logical_precedence(parent) || parent == LogicalOperator::Coalesce)
        {
            spans.push(expression);
        }
        spans
    }
}

impl Edit {
    /// Edits of the first eight families come first among edits of one span, so a
    /// newer family never takes the place of an older mutant that yields the
    /// same file.
    fn rank(&self) -> u8 {
        u8::from(!matches!(
            self.operator,
            ARITHMETIC | ASSIGNMENT | BOOLEAN | COMPARISON | EQUALITY | LOGICAL | UNARY | UPDATE
        ))
    }

    /// Whether `inner` lies in the text this edit replaces: it is gone from the
    /// mutated program, so the mutated branch of a switch must not carry it.
    fn covers(&self, inner: &Edit) -> bool {
        self.span.start <= inner.expression.start && inner.expression.end <= self.span.end
    }

    /// The edit a generated mutant came from. A mutant id hashes exactly these
    /// four fields, so they are unique per edit (two edits may share a span).
    fn produced(&self, mutant: &Mutant) -> bool {
        self.span.start == mutant.location.start.offset
            && self.span.end == mutant.location.end.offset
            && self.operator == mutant.operator
            && self.replacement.as_ref() == mutant.replacement.as_str()
    }
}

struct Collector<'s> {
    source: &'s str,
    families: &'s Families,
    edits: Vec<Edit>,
    diagnostics: Vec<String>,
    /// Function-like bodies currently being walked that run only when called.
    deferred: usize,
    /// Spans of function expressions and arrows whose creation is the whole
    /// effect of the surrounding construct (`const f = () => ..`): their bodies
    /// run when called, not when the module loads.
    deferred_bodies: std::collections::HashSet<(u32, u32)>,
    /// Enclosing logical expressions: operator and the spans of both operands.
    logical_frames: Vec<(LogicalOperator, Span, Span)>,
    /// Start offsets of string and template literals that are not values to
    /// mutate: module specifiers, `require` arguments, tagged templates, ..
    skip_strings: std::collections::HashSet<u32>,
    /// Start offsets of function bodies whose statements must stay.
    skip_blocks: std::collections::HashSet<u32>,
    /// Start offsets of expression statements after a statement without a `;`.
    /// Text inserted there starts with `(`, which would continue that statement.
    open_starts: std::collections::HashSet<u32>,
    /// Spans of expressions a switch must not wrap in parentheses because the
    /// surrounding syntax reads them as references: the operand of `delete` and
    /// the callee of a call (`(a?.b)()` keeps `this`).
    no_wrap: std::collections::HashSet<(u32, u32)>,
    /// Every element of an optional chain, by span, and the whole chain it
    /// belongs to. A chain short-circuits as one unit, so edits to any of its
    /// elements are switched around the chain, never around one element.
    chain_spines: std::collections::HashMap<(u32, u32), Span>,
    /// Spans of expressions that are the test of an `if` or a loop.
    test_spans: std::collections::HashSet<(u32, u32)>,
    /// The operator of the logical expression an expression is a direct operand of.
    logical_parents: std::collections::HashMap<(u32, u32), LogicalOperator>,
}

/// Look through parentheses and TypeScript-only wrappers to the expression that
/// decides what a value is at run time.
fn unwrapped<'e, 'a>(mut expression: &'e Expression<'a>) -> &'e Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

fn function_span(expression: &Expression<'_>) -> Option<(u32, u32)> {
    match unwrapped(expression) {
        Expression::FunctionExpression(function) => Some((function.span.start, function.span.end)),
        Expression::ArrowFunctionExpression(arrow) => Some((arrow.span.start, arrow.span.end)),
        _ => None,
    }
}

impl<'s> Collector<'s> {
    fn new(source: &'s str, families: &'s Families) -> Self {
        Collector {
            source,
            families,
            edits: vec![],
            diagnostics: vec![],
            deferred: 0,
            deferred_bodies: Default::default(),
            logical_frames: vec![],
            skip_strings: Default::default(),
            skip_blocks: Default::default(),
            open_starts: Default::default(),
            no_wrap: Default::default(),
            chain_spines: Default::default(),
            test_spans: Default::default(),
            logical_parents: Default::default(),
        }
    }
}

/// Whether a body declares a top-level function whose name a `var` or another
/// function of the body also declares. That is legal for a function body, but a
/// block, which a switch would make of it, may not redeclare a function.
fn redeclares_function(body: &FunctionBody<'_>) -> bool {
    struct Vars<'n, 'a> {
        functions: &'n std::collections::HashSet<&'a str>,
        found: bool,
    }
    impl<'a> Visit<'a> for Vars<'_, '_> {
        fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
            if it.kind == VariableDeclarationKind::Var {
                self.found |= it.declarations.iter().any(|declarator| {
                    declarator
                        .id
                        .get_binding_identifiers()
                        .iter()
                        .any(|name| self.functions.contains(name.name.as_str()))
                });
            }
            walk::walk_variable_declaration(self, it);
        }
        // A nested function or class has its own `var` scope.
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
        fn visit_class(&mut self, _: &Class<'a>) {}
    }
    let mut functions = std::collections::HashSet::new();
    for statement in &body.statements {
        if let Statement::FunctionDeclaration(function) = statement
            && function.body.is_some()
            && let Some(id) = &function.id
            && !functions.insert(id.name.as_str())
        {
            return true;
        }
    }
    let mut vars = Vars {
        functions: &functions,
        found: false,
    };
    if !functions.is_empty() {
        vars.visit_function_body(body);
    }
    vars.found
}

/// Calls whose arguments Vite reads from the source text, so they must stay
/// literals: `import.meta.glob(..)` and `import.meta.hot.accept(..)`.
fn reads_literal_arguments(callee: &Expression<'_>) -> bool {
    let Expression::StaticMemberExpression(member) = unwrapped(callee) else {
        return false;
    };
    match (member.property.name.as_str(), unwrapped(&member.object)) {
        ("glob", Expression::ImportMeta(_)) => true,
        ("accept", Expression::StaticMemberExpression(hot)) => {
            hot.property.name == "hot"
                && matches!(unwrapped(&hot.object), Expression::ImportMeta(_))
        }
        _ => false,
    }
}

fn is_identifier_part(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '$')
}

impl Collector<'_> {
    /// Note an expression statement that only a line break separates from what
    /// precedes it (`previous` ends without a `;`).
    fn note_open_start(&mut self, previous: Span, statement: &Statement<'_>) {
        if matches!(statement, Statement::ExpressionStatement(_))
            && self.source.as_bytes().get(previous.end as usize - 1) != Some(&b';')
        {
            self.open_starts.insert(statement.span().start);
        }
    }

    /// The first statement follows the directives, if there are any.
    fn note_after_directives(&mut self, directives: &[Directive<'_>], body: &[Statement<'_>]) {
        if let (Some(last), Some(first)) = (directives.last(), body.first()) {
            self.note_open_start(last.span, first);
        }
    }

    /// Record that this value, when it is a function expression or arrow, is
    /// only created here and called later.
    fn defer_body(&mut self, value: &Expression<'_>) {
        if let Some(span) = function_span(value) {
            self.deferred_bodies.insert(span);
        }
    }

    fn exclude(&mut self, span: Span, reason: &str) {
        self.diagnostics.push(format!(
            "excluded bytes {}..{}: {reason}",
            span.start, span.end
        ));
    }

    fn selects(&self, family: &str) -> bool {
        self.families.is_empty() || self.families.contains(family)
    }

    /// An edit that swaps `span` for `replacement` inside `expression`, which a
    /// shared module wraps as a whole.
    fn replace(
        &mut self,
        family: &'static str,
        span: Span,
        expression: Span,
        replacement: impl Into<Cow<'static, str>>,
    ) {
        if !self.selects(family) {
            return;
        }
        self.edits.push(Edit {
            span,
            expression,
            kind: Kind::Expression,
            operator: family,
            replacement: replacement.into(),
            load_time: self.deferred == 0,
            wrap: vec![],
        });
    }

    /// An edit that removes a run of statements.
    fn remove_statements(&mut self, family: &'static str, statements: &[Statement<'_>]) {
        let (Some(first), Some(last)) = (statements.first(), statements.last()) else {
            return;
        };
        if !self.selects(family) {
            return;
        }
        let span = Span::new(first.span().start, last.span().end);
        self.edits.push(Edit {
            span,
            expression: span,
            kind: Kind::Statements,
            operator: family,
            replacement: "".into(),
            load_time: self.deferred == 0,
            wrap: vec![],
        });
    }

    /// The span a switch wraps for an edit to `element`: the whole optional
    /// chain when the element belongs to one. `None` when the syntax around it
    /// cannot take parentheses.
    fn wrapped(&mut self, element: Span, edit: Span) -> Option<Span> {
        let expression = self
            .chain_spines
            .get(&(element.start, element.end))
            .copied()
            .unwrap_or(element);
        if self.no_wrap.contains(&(expression.start, expression.end)) {
            self.exclude(edit, "syntax around it reads the expression as a reference");
            return None;
        }
        Some(expression)
    }

    /// Keep this operand a reference when it is an optional chain:
    /// `delete (a?.b)` and `(a?.b)()` mean something else once a switch makes the
    /// chain the value of a conditional expression. Erased TypeScript wrappers
    /// (`(a?.b as F)()`, `(a?.b)!()`) leave it a reference.
    fn keep_reference(&mut self, operand: &Expression<'_>) {
        if let Expression::ChainExpression(chain) = unwrapped(operand) {
            self.no_wrap.insert((chain.span.start, chain.span.end));
        }
    }

    /// Edit one element of an optional chain: drop the `?.` after `object_end`.
    fn optional_chain(
        &mut self,
        element: Span,
        object_end: u32,
        next: u32,
        replacement: impl Into<Cow<'static, str>>,
    ) {
        if !self.selects(OPTIONAL) {
            return;
        }
        let Some(offset) = self
            .source
            .get(object_end as usize..next as usize)
            .and_then(leading_token_offset)
        else {
            self.exclude(
                element,
                "optional chaining token could not be located safely",
            );
            return;
        };
        let at = object_end + offset as u32;
        let Some(expression) = self.wrapped(element, element) else {
            return;
        };
        self.replace(OPTIONAL, Span::new(at, at + 2), expression, replacement);
    }

    /// The test of an `if` or a loop becomes a constant, as in StrykerJS: an `if`
    /// test both ways, a loop test only `false`.
    fn condition(&mut self, test: &Expression<'_>, loop_test: bool) {
        let inner = test.without_parentheses();
        let span = inner.span();
        self.test_spans.insert((span.start, span.end));
        let constant = match inner {
            Expression::BooleanLiteral(literal) => Some(literal.value),
            _ => None,
        };
        let outcomes: &[(&'static str, bool)] = if loop_test {
            &[("false", false)]
        } else {
            &[("true", true), ("false", false)]
        };
        for &(text, value) in outcomes {
            if constant != Some(value)
                && let Some(expression) = self.wrapped(span, span)
            {
                self.replace(CONDITIONAL, span, expression, text);
            }
        }
    }

    /// StrykerJS replaces every comparison and `&&`/`||` with a constant, apart
    /// from the constant that would repeat what its logical parent already does.
    fn boolean_expression(&mut self, span: Span) {
        if self.test_spans.contains(&(span.start, span.end)) {
            return;
        }
        let outcomes: &[&'static str] = match self.logical_parents.get(&(span.start, span.end)) {
            Some(LogicalOperator::Or) => &["false"],
            Some(LogicalOperator::And) => &["true"],
            _ => &["true", "false"],
        };
        for &text in outcomes {
            self.replace(CONDITIONAL, span, span, text);
        }
    }

    /// `Array(a, b)` loses its arguments, `Array()` gains an empty array.
    fn array_constructor(
        &mut self,
        call: Span,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
    ) {
        if !self.selects(ARRAY) || !matches!(callee, Expression::Identifier(c) if c.name == "Array")
        {
            return;
        }
        let close = call.end.saturating_sub(1);
        if self.source.as_bytes().get(close as usize) != Some(&b')') {
            return;
        }
        let Some(expression) = self.wrapped(call, call) else {
            return;
        };
        match arguments.first() {
            Some(first) => {
                let span = Span::new(first.span().start, close);
                self.replace(ARRAY, span, expression, "");
            }
            None => self.replace(ARRAY, Span::new(close, close), expression, "[]"),
        }
    }

    /// StrykerJS's Regex mutator on `new RegExp("...")`: weapon-regex mutates
    /// the string's value, and the whole string literal is the mutant's edit.
    fn regexp_constructor(&mut self, it: &NewExpression<'_>) {
        if !self.selects(REGEX) {
            return;
        }
        let Expression::Identifier(callee) = &it.callee else {
            return;
        };
        if callee.name != "RegExp" {
            return;
        }
        let Some(Argument::StringLiteral(pattern)) = it.arguments.first() else {
            return;
        };
        // `value` holds an encoded form of a lone surrogate, not the string itself.
        if pattern.lone_surrogates {
            self.exclude(
                pattern.span,
                "a RegExp string with a lone surrogate is not mutated",
            );
            return;
        }
        let (flags, known) = match it.arguments.get(1) {
            Some(Argument::StringLiteral(flags)) => (flags.value.as_str(), true),
            None => ("", true),
            Some(_) => ("", false),
        };
        let Some(mutations) = regex_mutations(&pattern.value, flags) else {
            return;
        };
        // Judged only against a pattern that is valid itself: with flags this cannot read,
        // or a pattern the check refuses, nothing is known about the mutant.
        let checked = known && is_regex_literal(&pattern.value, flags);
        for mutation in mutations {
            let mutated = mutated_pattern(&pattern.value, &mutation);
            // It would throw wherever it is evaluated and count as killed, such as `\V`
            // under `u`. An empty pattern is a valid string, unlike an empty literal.
            if checked && !mutated.is_empty() && !is_regex_literal(&mutated, flags) {
                self.diagnostics.push(format!(
                    "excluded new RegExp({}) with flags \"{flags}\": it is not valid syntax",
                    js_string_literal(&mutated)
                ));
                continue;
            }
            self.replace(
                REGEX,
                pattern.span,
                pattern.span,
                js_string_literal(&mutated),
            );
        }
    }

    /// StrykerJS's MethodExpression: `s.toLowerCase()` calls the opposite
    /// method, `s.trim()` is just `s`.
    fn method_expression(&mut self, call: &CallExpression<'_>) {
        if !self.selects(METHOD) {
            return;
        }
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return;
        };
        let name = member.property.name.as_str();
        let Some((_, rule)) = METHOD_RULES
            .iter()
            .find(|(candidate, _)| *candidate == name)
        else {
            return;
        };
        let Some(expression) = self.wrapped(call.span, call.span) else {
            return;
        };
        match rule {
            Some(opposite) => {
                // An identifier with escapes would not read as the method name.
                if self
                    .source
                    .get(member.property.span.start as usize..member.property.span.end as usize)
                    != Some(name)
                {
                    self.exclude(call.span, "method name is not written plainly");
                    return;
                }
                self.replace(METHOD, member.property.span, expression, *opposite);
            }
            None => {
                let span = Span::new(member.object.span().end, call.span.end);
                self.replace(METHOD, span, expression, "");
            }
        }
    }

    /// Mark a literal that must not be mutated.
    fn keep_literal(&mut self, expression: &Expression<'_>) {
        if matches!(
            expression,
            Expression::StringLiteral(_) | Expression::TemplateLiteral(_)
        ) {
            self.skip_strings.insert(expression.span().start);
        }
    }

    /// Apply every selected rule whose token the AST says sits in `gap` (the
    /// source between two operands, or between an operand and the end of its
    /// expression). Only that token is located, never text inside comments.
    fn token(
        &mut self,
        rules: &[Rule],
        gap: (u32, u32),
        expression: Span,
        grouping: Option<&Grouping>,
    ) {
        for &(family, original, replacement) in rules {
            if !self.selects(family) {
                continue;
            }
            let (start, end) = (gap.0 as usize, gap.1 as usize);
            let Some(offset) = self.source.get(start..end).and_then(|between| {
                // An assignment or update target's span stops inside its
                // own parentheses; every other operand's includes them.
                operator_offset(between, original, matches!(family, ASSIGNMENT | UPDATE))
            }) else {
                self.exclude(expression, "operator token could not be located safely");
                continue;
            };
            let at = start + offset;
            // Binary-position replacements always have an operand before them.
            // Prefix tokens do not, so they must not fuse with what precedes.
            if matches!(family, UNARY | UPDATE) && !token_is_isolated(self.source, at, replacement)
            {
                self.exclude(
                    expression,
                    "replacement would fuse with the preceding token",
                );
                continue;
            }
            self.edits.push(Edit {
                span: Span::new(at as u32, (at + original.len()) as u32),
                expression,
                kind: Kind::Expression,
                operator: family,
                replacement: replacement.into(),
                load_time: self.deferred == 0,
                wrap: grouping.map_or(vec![], |grouping| grouping.wraps(expression, replacement)),
            });
        }
    }
}

/// Whether swapping the token at `at` for `replacement` keeps its neighbours as
/// separate tokens: `a-+b` must not become `a--b`, and removing the `!` of
/// `typeof!x` must not glue `typeof` to `x`.
fn token_is_isolated(source: &str, at: usize, replacement: &str) -> bool {
    let Some(previous) = source[..at].chars().next_back() else {
        return true;
    };
    match replacement.chars().next() {
        Some(first @ ('+' | '-')) => previous != first,
        Some(_) => true,
        None => !is_identifier_part(previous),
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_boolean_literal(&mut self, it: &BooleanLiteral) {
        if !self.selects(BOOLEAN) {
            return;
        }
        self.replace(
            BOOLEAN,
            it.span,
            it.span,
            if it.value { "false" } else { "true" },
        );
    }

    fn visit_binary_expression(&mut self, it: &BinaryExpression<'a>) {
        let gap = (it.left.span().end, it.right.span().start);
        self.token(binary_rules(it.operator), gap, it.span, None);
        if matches!(
            it.operator,
            BinaryOperator::Equality
                | BinaryOperator::Inequality
                | BinaryOperator::StrictEquality
                | BinaryOperator::StrictInequality
                | BinaryOperator::LessThan
                | BinaryOperator::LessEqualThan
                | BinaryOperator::GreaterThan
                | BinaryOperator::GreaterEqualThan
        ) {
            self.boolean_expression(it.span);
        }
        walk::walk_binary_expression(self, it);
    }

    fn visit_logical_expression(&mut self, it: &LogicalExpression<'a>) {
        let gap = (it.left.span().end, it.right.span().start);
        let direct =
            |frame: &&(LogicalOperator, Span, Span)| it.span == frame.1 || it.span == frame.2;
        let grouping = Grouping {
            parent: self
                .logical_frames
                .last()
                .filter(direct)
                .map(|frame| frame.0),
            operands: [&it.left, &it.right]
                .into_iter()
                .filter_map(|operand| match operand {
                    Expression::LogicalExpression(inner) => Some((inner.span, inner.operator)),
                    _ => None,
                })
                .collect(),
        };
        self.token(logical_rules(it.operator), gap, it.span, Some(&grouping));
        if it.operator != LogicalOperator::Coalesce {
            self.boolean_expression(it.span);
        }
        for operand in [&it.left, &it.right] {
            let span = operand.without_parentheses().span();
            self.logical_parents
                .insert((span.start, span.end), it.operator);
        }
        self.logical_frames
            .push((it.operator, it.left.span(), it.right.span()));
        walk::walk_logical_expression(self, it);
        self.logical_frames.pop();
    }

    fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
        let gap = (it.span.start, it.argument.span().start);
        self.token(unary_rules(it.operator), gap, it.span, None);
        if it.operator == UnaryOperator::Delete {
            self.keep_reference(&it.argument);
        }
        walk::walk_unary_expression(self, it);
    }

    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        // `++x` has its token before the operand, `x++` after it.
        let gap = if it.prefix {
            (it.span.start, it.argument.span().start)
        } else {
            (it.argument.span().end, it.span.end)
        };
        self.token(update_rules(it.operator), gap, it.span, None);
        walk::walk_update_expression(self, it);
    }

    fn visit_reg_exp_literal(&mut self, it: &RegExpLiteral<'a>) {
        if !self.selects(REGEX) {
            return;
        }
        let Some(raw) = it.raw.as_ref().map(|raw| raw.as_str()) else {
            return;
        };
        let Some(body) = raw.strip_prefix('/') else {
            return;
        };
        let Some(end) = body.rfind('/') else {
            return;
        };
        let (pattern, flags) = (&body[..end], &body[end + 1..]);
        let Some(mutations) = regex_mutations(pattern, flags) else {
            return;
        };
        for mutation in mutations {
            let mut mutated = mutated_pattern(pattern, &mutation);
            if mutated.is_empty() {
                // `//` would start a comment.
                mutated.push_str("(?:)");
            }
            let literal = format!("/{mutated}/{flags}");
            // Such as `\V` or a negated property of strings, under `u` or `v`.
            if !is_regex_literal(&mutated, flags) {
                self.diagnostics.push(format!(
                    "excluded the regex {literal}: it is not valid syntax"
                ));
                continue;
            }
            self.replace(REGEX, it.span, it.span, literal);
        }
    }

    fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
        if !self.skip_strings.contains(&it.span.start) {
            let replacement = if it.value.is_empty() {
                EMPTY_STRING
            } else {
                "\"\""
            };
            self.replace(STRING, it.span, it.span, replacement);
        }
    }

    fn visit_template_literal(&mut self, it: &TemplateLiteral<'a>) {
        if !self.skip_strings.contains(&it.span.start) {
            let empty = it.quasis.len() == 1 && it.quasis[0].value.raw.is_empty();
            self.replace(
                STRING,
                it.span,
                it.span,
                if empty { EMPTY_TEMPLATE } else { "``" },
            );
        }
        walk::walk_template_literal(self, it);
    }

    // A tag receives the template's parts, not a string: parenthesizing the
    // template in a switch would call the tag with a plain value instead.
    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        self.skip_strings.insert(it.quasi.span.start);
        self.keep_reference(&it.tag);
        walk::walk_tagged_template_expression(self, it);
    }

    // Quoted keys name properties; they are not values.
    fn visit_property_key(&mut self, it: &PropertyKey<'a>) {
        if !matches!(
            it,
            PropertyKey::StringLiteral(_) | PropertyKey::TemplateLiteral(_)
        ) {
            walk::walk_property_key(self, it);
        }
    }

    // `"use strict"` and its kin are not values either.
    fn visit_directive(&mut self, _: &Directive<'a>) {}

    fn visit_expression_statement(&mut self, it: &ExpressionStatement<'a>) {
        if let Expression::StringLiteral(literal) = &it.expression {
            self.skip_strings.insert(literal.span.start);
        }
        walk::walk_expression_statement(self, it);
    }

    // Module specifiers and the names they bind carry no mutable values.
    fn visit_import_declaration(&mut self, _: &ImportDeclaration<'a>) {}

    fn visit_export_all_declaration(&mut self, _: &ExportAllDeclaration<'a>) {}

    fn visit_export_named_declaration(&mut self, _: &ExportNamedDeclaration<'a>) {}

    fn visit_export_from_declaration(&mut self, _: &ExportFromDeclaration<'a>) {}

    fn visit_ts_import_equals_declaration(&mut self, _: &TSImportEqualsDeclaration<'a>) {}

    fn visit_program(&mut self, it: &Program<'a>) {
        self.note_after_directives(&it.directives, &it.body);
        walk::walk_program(self, it);
    }

    fn visit_statements(&mut self, it: &oxc_allocator::ArenaVec<'a, Statement<'a>>) {
        for pair in it.windows(2) {
            self.note_open_start(pair[0].span(), &pair[1]);
        }
        walk::walk_statements(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.keep_literal(&it.source);
        walk::walk_import_expression(self, it);
    }

    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'a>) {
        if let Some(JSXAttributeValue::StringLiteral(literal)) = &it.value {
            self.skip_strings.insert(literal.span.start);
        }
        walk::walk_jsx_attribute(self, it);
    }

    fn visit_array_expression(&mut self, it: &ArrayExpression<'a>) {
        let replacement = if it.elements.is_empty() {
            EMPTY_ARRAY
        } else {
            "[]"
        };
        self.replace(ARRAY, it.span, it.span, replacement);
        walk::walk_array_expression(self, it);
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        if !it.properties.is_empty() {
            self.replace(OBJECT, it.span, it.span, "{}");
        }
        walk::walk_object_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &NewExpression<'a>) {
        self.keep_reference(&it.callee);
        self.array_constructor(it.span, &it.callee, &it.arguments);
        self.regexp_constructor(it);
        walk::walk_new_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if reads_literal_arguments(&it.callee) {
            self.exclude(it.span, "Vite reads these arguments from the source text");
            return;
        }
        if matches!(&it.callee, Expression::Identifier(c) if matches!(c.name.as_str(), "require" | "Symbol"))
        {
            for argument in &it.arguments {
                if let Some(expression) = argument.as_expression() {
                    self.keep_literal(expression);
                }
            }
        }
        self.keep_reference(&it.callee);
        if it.optional {
            let next = it
                .type_arguments
                .as_ref()
                .map(|arguments| arguments.span.start)
                .or_else(|| it.arguments.first().map(|argument| argument.span().start))
                .unwrap_or(it.span.end);
            self.optional_chain(it.span, it.callee.span().end, next, "");
        } else {
            self.array_constructor(it.span, &it.callee, &it.arguments);
        }
        self.method_expression(it);
        walk::walk_call_expression(self, it);
    }

    fn visit_chain_expression(&mut self, it: &ChainExpression<'a>) {
        let (span, mut next) = match &it.expression {
            ChainElement::CallExpression(call) => (call.span, Some(&call.callee)),
            ChainElement::TSNonNullExpression(inner) => (inner.span, Some(&inner.expression)),
            ChainElement::StaticMemberExpression(member) => (member.span, Some(&member.object)),
            ChainElement::ComputedMemberExpression(member) => (member.span, Some(&member.object)),
            ChainElement::PrivateFieldExpression(member) => (member.span, Some(&member.object)),
        };
        self.chain_spines.insert((span.start, span.end), it.span);
        while let Some(expression) = next.take() {
            next = match expression {
                Expression::CallExpression(call) => Some(&call.callee),
                Expression::TSNonNullExpression(inner) => Some(&inner.expression),
                Expression::StaticMemberExpression(member) => Some(&member.object),
                Expression::ComputedMemberExpression(member) => Some(&member.object),
                Expression::PrivateFieldExpression(member) => Some(&member.object),
                _ => None,
            };
            if next.is_some() {
                let span = expression.span();
                self.chain_spines.insert((span.start, span.end), it.span);
            }
        }
        walk::walk_chain_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if it.optional {
            let (end, next) = (it.object.span().end, it.property.span.start);
            self.optional_chain(it.span, end, next, ".");
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_private_field_expression(&mut self, it: &PrivateFieldExpression<'a>) {
        if it.optional {
            let (end, next) = (it.object.span().end, it.field.span.start);
            self.optional_chain(it.span, end, next, ".");
        }
        walk::walk_private_field_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if it.optional {
            let (end, next) = (it.object.span().end, it.expression.span().start);
            self.optional_chain(it.span, end, next, "");
        }
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        self.condition(&it.test, false);
        walk::walk_if_statement(self, it);
    }

    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.condition(&it.test, true);
        walk::walk_while_statement(self, it);
    }

    fn visit_do_while_statement(&mut self, it: &DoWhileStatement<'a>) {
        self.condition(&it.test, true);
        walk::walk_do_while_statement(self, it);
    }

    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        if let Some(test) = &it.test {
            self.condition(test, true);
        }
        walk::walk_for_statement(self, it);
    }

    // A case that does something falls through instead. Declarations stay: they
    // are scoped to the whole `switch`, and a switch cannot keep them in a block.
    fn visit_switch_case(&mut self, it: &SwitchCase<'a>) {
        let declares = it.consequent.iter().any(|statement| match statement {
            Statement::VariableDeclaration(declaration) => {
                declaration.kind != VariableDeclarationKind::Var
            }
            Statement::FunctionDeclaration(_) | Statement::ClassDeclaration(_) => true,
            _ => false,
        });
        if declares {
            self.exclude(it.span, "case declares names for the whole switch");
        } else {
            self.remove_statements(CONDITIONAL, &it.consequent);
        }
        walk::walk_switch_case(self, it);
    }

    fn visit_block_statement(&mut self, it: &BlockStatement<'a>) {
        self.remove_statements(BLOCK, &it.body);
        walk::walk_block_statement(self, it);
    }

    fn visit_function_body(&mut self, it: &FunctionBody<'a>) {
        self.note_after_directives(&it.directives, &it.statements);
        if self.selects(BLOCK) && redeclares_function(it) {
            self.exclude(it.span, "a block cannot redeclare the body's functions");
        } else if !self.skip_blocks.contains(&it.span.start) {
            self.remove_statements(BLOCK, &it.statements);
        }
        walk::walk_function_body(self, it);
    }

    // Literal booleans in type positions are not runtime expressions.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_alias_declaration(&mut self, _: &TSTypeAliasDeclaration<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'a>) {
        if it.declare {
            self.exclude(it.span, "ambient declaration");
        } else {
            walk::walk_variable_declaration(self, it);
        }
    }

    fn visit_function(&mut self, it: &Function<'a>, flags: ScopeFlags) {
        if it.declare || it.body.is_none() {
            self.exclude(it.span, "ambient declaration or overload");
        } else {
            let deferred =
                it.is_declaration() || self.deferred_bodies.contains(&(it.span.start, it.span.end));
            self.deferred += usize::from(deferred);
            walk::walk_function(self, it, flags);
            self.deferred -= usize::from(deferred);
        }
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        let deferred = self.deferred_bodies.contains(&(it.span.start, it.span.end));
        self.deferred += usize::from(deferred);
        // `() => x` returns nothing instead (StrykerJS replaces the whole arrow;
        // keeping the parameters leaves their defaults and patterns running).
        if let Some(body) = it.body.as_expression()
            && !matches!(body.without_parentheses(), Expression::Identifier(id) if id.name == "undefined")
        {
            self.replace(ARROW, body.span(), body.span(), "undefined");
        }
        walk::walk_arrow_function_expression(self, it);
        self.deferred -= usize::from(deferred);
    }

    // Anything not listed here (call arguments, array elements, operands, an
    // immediately invoked function) may run its function body while the module
    // loads, so its mutants count as load time.
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
        if let Some(init) = &it.init {
            self.defer_body(init);
        }
        walk::walk_variable_declarator(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        let gap = (it.left.span().end, it.right.span().start);
        self.token(assignment_rules(it.operator), gap, it.span, None);
        self.defer_body(&it.right);
        walk::walk_assignment_expression(self, it);
    }

    fn visit_object_property(&mut self, it: &ObjectProperty<'a>) {
        self.defer_body(&it.value);
        walk::walk_object_property(self, it);
    }

    fn visit_export_default_declaration(&mut self, it: &ExportDefaultDeclaration<'a>) {
        if let Some(expression) = it.declaration.as_expression() {
            self.keep_literal(expression);
            self.defer_body(expression);
        }
        walk::walk_export_default_declaration(self, it);
    }

    fn visit_class(&mut self, it: &Class<'a>) {
        if it.declare {
            self.exclude(it.span, "ambient declaration");
        } else {
            walk::walk_class(self, it);
        }
    }

    fn visit_property_definition(&mut self, it: &PropertyDefinition<'a>) {
        if it.declare || it.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition {
            self.exclude(it.span, "ambient or abstract property");
        } else {
            // A field initializer runs when the class is defined or constructed:
            // load time. A function value's body still runs only when called.
            if let Some(value) = &it.value {
                self.defer_body(value);
            }
            walk::walk_property_definition(self, it);
        }
    }

    fn visit_ts_enum_declaration(&mut self, it: &TSEnumDeclaration<'a>) {
        self.exclude(it.span, "TypeScript enums are unsupported in M1");
    }

    fn visit_method_definition(&mut self, it: &MethodDefinition<'a>) {
        if it.r#type == MethodDefinitionType::TSAbstractMethodDefinition || it.value.body.is_none()
        {
            self.exclude(it.span, "abstract method or overload");
        } else {
            // Methods, accessors and constructors run when called or constructed.
            self.deferred_bodies
                .insert((it.value.span.start, it.value.span.end));
            // A derived constructor without its `super()` call throws when built.
            if it.kind == MethodDefinitionKind::Constructor
                && let Some(body) = &it.value.body
                && calls_super(body)
            {
                self.skip_blocks.insert(body.span.start);
            }
            walk::walk_method_definition(self, it);
        }
    }

    fn visit_accessor_property(&mut self, it: &AccessorProperty<'a>) {
        if it.r#type == AccessorPropertyType::TSAbstractAccessorProperty {
            self.exclude(it.span, "abstract accessor");
        } else {
            walk::walk_accessor_property(self, it);
        }
    }

    fn visit_ts_namespace_declaration(&mut self, it: &TSNamespaceDeclaration<'a>) {
        self.exclude(it.span, "TypeScript namespaces are unsupported in M1");
    }

    fn visit_ts_external_module_declaration(&mut self, it: &TSExternalModuleDeclaration<'a>) {
        self.exclude(it.span, "ambient module");
    }

    fn visit_ts_global_declaration(&mut self, it: &TSGlobalDeclaration<'a>) {
        self.exclude(it.span, "ambient global declaration");
    }

    fn visit_decorator(&mut self, it: &Decorator<'a>) {
        self.exclude(it.span, "decorator expressions are unsupported in M1");
    }
}

/// Whether a function body contains a `super(..)` call.
fn calls_super(body: &FunctionBody<'_>) -> bool {
    struct Super(bool);
    impl<'a> Visit<'a> for Super {
        fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
            self.0 |= matches!(it.callee, Expression::Super(_));
            walk::walk_call_expression(self, it);
        }
    }
    let mut found = Super(false);
    found.visit_function_body(body);
    found.0
}

/// Offset of the `?.` that opens `gap`, after comments and whitespace; what
/// follows it (`[`, `(`, a name) is not looked at.
fn leading_token_offset(gap: &str) -> Option<usize> {
    let mut offset = 0;
    while offset < gap.len() {
        let rest = &gap[offset..];
        if rest.starts_with("/*") {
            offset += rest.find("*/")? + 2;
        } else if rest.starts_with("//") {
            offset += rest.find(['\n', '\r', '\u{2028}', '\u{2029}'])?;
        } else if let Some(ch) = rest.chars().next().filter(|ch| ch.is_whitespace()) {
            offset += ch.len_utf8();
        } else {
            return rest.starts_with("?.").then_some(offset);
        }
    }
    None
}

/// Offset of `token` in the source between two operands, skipping comments and
/// whitespace and, when `parens`, parentheses wrapping an operand whose span
/// does not include them. Anything else before the token means it is not the
/// AST's operator, and nothing but trivia may follow it.
fn operator_offset(gap: &str, token: &str, parens: bool) -> Option<usize> {
    let mut offset = 0;
    while offset < gap.len() {
        let rest = &gap[offset..];
        if rest.starts_with("/*") {
            offset += rest.find("*/")? + 2;
        } else if rest.starts_with("//") {
            offset += rest.find(['\n', '\r', '\u{2028}', '\u{2029}'])?;
        } else if let Some(ch) = rest.chars().next().filter(|ch| ch.is_whitespace()) {
            offset += ch.len_utf8();
        } else if parens && rest.starts_with(')') {
            offset += 1;
        } else if let Some(trailing) = rest.strip_prefix(token) {
            // A trailing comment is legal, but additional tokens are not.
            return only_trivia(trailing, parens).then_some(offset);
        } else {
            return None;
        }
    }
    None
}

fn only_trivia(mut source: &str, parens: bool) -> bool {
    loop {
        source = source.trim_start();
        if parens && let Some(rest) = source.strip_prefix(['(', ')']) {
            source = rest;
            continue;
        }
        if source.is_empty() {
            return true;
        }
        if source.starts_with("/*") {
            let Some(end) = source.find("*/") else {
                return false;
            };
            source = &source[end + 2..];
        } else if source.starts_with("//") {
            let Some(end) = source.find(['\n', '\r', '\u{2028}', '\u{2029}']) else {
                return true;
            };
            source = &source[end..];
        } else {
            return false;
        }
    }
}

/// Every mutant of `source` in the selected families (empty selects all).
pub fn generate(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
) -> Result<Generated, String> {
    generate_with(identity, path, source, families, true)
}

/// `generate`, optionally without each mutant's edited module and source map: the edit is
/// still rendered, reparsed and deduplicated, then dropped, and the mutant carries an empty
/// module. For callers that replace every mutant's module (a switched file shares one) or
/// only need identities and locations. The per-character source map is the expensive part:
/// about five bytes of map per byte of code, for every mutant of the file.
fn generate_with(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
    materialize: bool,
) -> Result<Generated, String> {
    if source.len() > u32::MAX as usize {
        return Err("source exceeds Oxc span size".into());
    }
    let source_type = SourceType::from_path(path).map_err(|e| e.to_string())?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return Err(format!(
            "parse error in {}: {:?}",
            path.display(),
            parsed.diagnostics
        ));
    }
    if source_type.is_typescript_definition() {
        return Ok(Generated {
            mutants: vec![],
            diagnostics: vec!["excluded declaration file".into()],
        });
    }
    let mut collector = Collector::new(source, families);
    collector.visit_program(&parsed.program);
    collector
        .edits
        .sort_by_key(|edit| (edit.span.start, edit.span.end, edit.rank()));
    let file = path.to_string_lossy().into_owned();
    let normalized_identity = identity.replace('\\', "/");
    let mut mutants = vec![];
    let mut distinct = BTreeSet::new();
    let mut seen = std::collections::HashMap::new();
    let no_code: Arc<str> = Arc::from("");
    let no_map = Arc::new(serde_json::Value::Null);
    let mut scratch = Allocator::default();
    let mut previous_start = position(source, 0);
    let mut map_positions = None;
    fn add_id_field(hash: &mut Sha256, item: &str) {
        hash.update((item.len() as u64).to_le_bytes());
        hash.update(item.as_bytes());
    }
    // Every edit has the same length-prefixed identity and source.
    let mut id_prefix = Sha256::new();
    if !collector.edits.is_empty() {
        add_id_field(&mut id_prefix, &normalized_identity);
        add_id_field(&mut id_prefix, source);
    }
    for edit in collector.edits {
        let start = edit.span.start as usize;
        let end = edit.span.end as usize;
        let mut hash = id_prefix.clone();
        let key = (start, end, edit.operator, edit.replacement.to_string());
        add_id_field(&mut hash, &start.to_string());
        add_id_field(&mut hash, &end.to_string());
        add_id_field(&mut hash, edit.operator);
        add_id_field(&mut hash, edit.replacement.as_ref());
        // Regex edits all span the whole literal, so `/^^/` yields the same edit twice.
        // Only a repeat is numbered: every other ID stays what it was.
        let repeats = seen.entry(key).or_insert(0usize);
        if *repeats > 0 {
            add_id_field(&mut hash, &repeats.to_string());
        }
        *repeats += 1;
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let id = hash
            .finalize()
            .iter()
            .flat_map(|byte| {
                [
                    HEX[(byte >> 4) as usize] as char,
                    HEX[(byte & 15) as usize] as char,
                ]
            })
            .collect::<String>();
        let (code, origins) = edited_code(source, &edit, materialize);
        if code == source {
            collector.diagnostics.push(format!(
                "excluded {id}: the replacement leaves the file unchanged"
            ));
            continue;
        }
        // Reparse replacements: grammar-invalid transformations never reach Vitest.
        // Each validation tree is needed only until we check its diagnostics.
        scratch.reset();
        let transformed = Parser::new(&scratch, &code, source_type).parse();
        if transformed.fatal_error || !transformed.diagnostics.is_empty() {
            collector
                .diagnostics
                .push(format!("excluded {id}: replacement is not valid syntax"));
            continue;
        }
        // Different edits can yield the very same file (`!!x` loses either `!`).
        // Keep the first, except where Stryker reports one mutant per edit even
        // when the edited files match (`^^` loses either anchor).
        let first_of_its_kind = distinct.insert(Sha256::digest(code.as_bytes()).to_vec());
        if !first_of_its_kind && !matches!(edit.operator, ARITHMETIC | BOOLEAN | COMPARISON | REGEX)
        {
            collector.diagnostics.push(format!(
                "excluded {id}: the edited file is identical to an earlier mutant's"
            ));
            continue;
        }
        // Starts are sorted, but nested edits can end before the preceding edit.
        previous_start = position_from(source, &previous_start, start);
        mutants.push(Mutant {
            id,
            file: file.clone(),
            operator: edit.operator.into(),
            original: source[start..end].into(),
            replacement: edit.replacement.into_owned(),
            location: Location {
                start: previous_start.clone(),
                end: position_from(source, &previous_start, end),
            },
            map: if materialize {
                // Only fresh mutants need individual maps. Their original coordinates agree.
                let positions = map_positions.get_or_insert_with(|| source_positions(source));
                Arc::new(mapped_code_with_positions(
                    &file, source, &code, &origins, positions,
                ))
            } else {
                Arc::clone(&no_map)
            },
            code: if materialize {
                Arc::from(code)
            } else {
                Arc::clone(&no_code)
            },
            load_time: edit.load_time,
        });
    }
    Ok(Generated {
        mutants,
        diagnostics: collector.diagnostics,
    })
}

/// The resident module of a file none of whose mutants is selected: the source
/// itself, so the instrumented baseline still validates that the file loads
/// through the transform, as it does for every other `--source` file.
pub fn identity_module(path: &Path, source: &str) -> oximut_core::Mutation {
    let file = path.to_string_lossy().into_owned();
    let origins: Vec<usize> = (0..source.len()).collect();
    oximut_core::Mutation {
        id: "__oximut_resident__".into(),
        map: mapped_code(&file, source, source, &origins).into(),
        file,
        code: source.into(),
    }
}

/// Generate a shared Node-only module containing inline mutation switches.
/// Branches remain in their original lexical context, including await and yield.
/// Files that can interfere with the selector fall back to static mutants.
pub fn generate_switched(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
) -> Result<Generated, String> {
    Ok(switch(identity, path, source, families, false)?.0)
}

/// Switched module whose inactive branches also carry coverage probes. One
/// inactive run of this exact code validates switching and observes coverage;
/// mutant runs then execute the validated code, where absent probes are no-ops.
/// Returns the coverage transform: the shared code itself when probes are
/// embedded, the separate probe-only module for static fallbacks, or the reason
/// probes could not be embedded (coverage is then incomplete).
pub fn generate_switched_probed(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
) -> Result<(Generated, Result<oximut_core::Mutation, String>), String> {
    let (generated, switched) = switch(identity, path, source, families, true)?;
    let coverage = match switched {
        Switch::Probed(coverage) => Ok(coverage),
        Switch::Unprobed(reason) => Err(reason),
        Switch::Static => generate_probes(identity, path, source, families),
    };
    Ok((generated, coverage))
}

enum Switch {
    /// Static mutants (or no mutants): each mutant carries its own module.
    Static,
    /// Shared switched module without probes, and why probes are absent.
    Unprobed(String),
    /// Shared switched module with embedded probes, as a coverage transform.
    Probed(oximut_core::Mutation),
}

fn switch(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
    probes: bool,
) -> Result<(Generated, Switch), String> {
    let (mut generated, switched) = switch_shared(identity, path, source, families, probes)?;
    if matches!(switched, Switch::Static) && !generated.mutants.is_empty() {
        // Static mutants each carry their own module, which the shared pass did not render.
        generated.mutants = generate(identity, path, source, families)?.mutants;
    }
    Ok((generated, switched))
}

/// The most conditionals a switched module nests around one expression. V8 stops
/// parsing with a stack overflow between 600 and 800 of them, and a worker may have
/// used some of its stack already.
const MAX_SWITCH_NESTING: usize = 256;

/// The largest switched module, encoded with its source map: the CLI's budget for
/// what one 8 MiB adapter request carries (`request_budget` in crates/cli).
const MAX_SWITCHED_MODULE: usize = 7 * 1024 * 1024;

/// The length of `value` as JSON, without building it.
fn encoded_len(value: &(impl serde::Serialize + ?Sized)) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).map_or(usize::MAX, |()| count.0)
}

/// `switch` with static mutants left without their modules (see `generate_with`).
fn switch_shared(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
    probes: bool,
) -> Result<(Generated, Switch), String> {
    let mut generated = generate_with(identity, path, source, families, false)?;
    if generated.mutants.is_empty() {
        return Ok((generated, Switch::Static));
    }
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).map_err(|e| e.to_string())?;
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if process_conflict(&parsed.program)
        || injected_global_conflict(&parsed.program, Some(ACTIVE_MUTANT_SLOT))
        || source.contains(ACTIVE_MUTANT_SLOT)
        || source.contains(ACTIVE_MUTANT_VARIABLE)
        || [SWITCH, PROBE, IDS]
            .iter()
            .any(|name| source.contains(name))
    {
        generated.diagnostics.push("mutation switching fallback: a rewritten process or process.env, a shadowed or rewritten globalThis, a reserved selector name or variable, or a with statement may interfere with the Node selector; using fresh static mutants".into());
        return Ok((generated, Switch::Static));
    }
    let global_conflict = (probes && source.contains(PROBE_HOOK)).then_some("probe-reserved-name");
    let mut collector = Collector::new(source, families);
    collector.visit_program(&parsed.program);
    // The M1 generator may reject a replacement; retain exactly its candidates,
    // in the order the mutants are listed (the order `generate_probes` uses).
    let edits: Vec<_> = generated
        .mutants
        .iter()
        .filter_map(|mutant| {
            collector
                .edits
                .iter()
                .find(|edit| edit.produced(mutant))
                .map(|edit| (edit, mutant.id.as_str()))
        })
        .collect();
    // Branch duplication is exponential in nesting depth. Bound it before rendering.
    // An edit that replaces everything inside it leaves one copy of what it
    // encloses; only edits of a token (or other part) of their expression
    // duplicate that expression's operands, once per alternative.
    // Independently of that, every alternative of an expression, and every edit
    // around it, is one more conditional its original sits inside.
    let (mut depth, mut nesting) = (0, 0);
    for (edit, _) in &edits {
        let (mut copies, mut around) = (0, 0);
        for (outer, _) in &edits {
            if outer.expression.start <= edit.expression.start
                && outer.expression.end >= edit.expression.end
            {
                around += 1;
                copies += usize::from(std::ptr::eq(*outer, *edit) || !outer.covers(edit));
            }
        }
        depth = depth.max(copies);
        nesting = nesting.max(around);
    }
    if nesting > MAX_SWITCH_NESTING {
        generated.diagnostics.push(format!("mutation switching fallback: {nesting} nested switches exceed the limit of {MAX_SWITCH_NESTING}; using fresh static mutants"));
        return Ok((generated, Switch::Static));
    }
    // A replacement is usually a few characters, but a regex mutant holds a whole
    // copy of its pattern.
    let inserted = edits.iter().fold(0usize, |total, (edit, _)| {
        total.saturating_add(edit.replacement.len().max(256))
    });
    if source
        .len()
        .saturating_add(inserted)
        .saturating_mul(1usize.checked_shl(depth as u32).unwrap_or(usize::MAX))
        > 8 * 1024 * 1024
    {
        generated.diagnostics.push("mutation switching fallback: nested expression expansion exceeds size budget; using fresh static mutants".into());
        return Ok((generated, Switch::Static));
    }
    struct Output {
        code: String,
        origins: Vec<usize>,
    }
    impl Output {
        fn insert(&mut self, text: &str, origin: usize) {
            self.code.push_str(text);
            self.origins.extend(std::iter::repeat_n(origin, text.len()));
        }
        fn original(&mut self, source: &str, start: usize, end: usize) {
            self.code.push_str(&source[start..end]);
            self.origins.extend(start..end);
        }
    }
    /// What a branch of a switch leaves out: the edits already switched around it
    /// and whatever text its replacement removes.
    #[derive(Clone, Copy)]
    enum Skip {
        Edit(usize),
        Within(Span),
    }
    fn skipped(skip: &[Skip], index: usize, edit: &Edit) -> bool {
        skip.iter().any(|skip| match skip {
            Skip::Edit(skipped) => *skipped == index,
            Skip::Within(span) => {
                span.start <= edit.expression.start && edit.expression.end <= span.end
            }
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn render(
        source: &str,
        start: usize,
        end: usize,
        edits: &[(&Edit, &str)],
        skip: &[Skip],
        replacement: Option<&Edit>,
        probes: bool,
        open_starts: &std::collections::HashSet<u32>,
        output: &mut Output,
    ) {
        let mut cursor = start;
        while cursor < end {
            let next = edits
                .iter()
                .enumerate()
                .filter(|(index, (edit, _))| {
                    !skipped(skip, *index, edit)
                        && edit.expression.start as usize >= cursor
                        && edit.expression.end as usize <= end
                })
                .min_by_key(|(_, (edit, _))| {
                    (
                        edit.expression.start,
                        std::cmp::Reverse(edit.expression.end),
                        edit.kind,
                    )
                });
            let stop = next.map_or(end, |(_, (edit, _))| edit.expression.start as usize);
            if let Some(edit) = replacement.filter(|edit| {
                edit.span.start as usize >= cursor && (edit.span.end as usize) <= stop
            }) {
                output.original(source, cursor, edit.span.start as usize);
                output.insert(&edit.replacement, edit.span.start as usize);
                output.original(source, edit.span.end as usize, stop);
            } else {
                output.original(source, cursor, stop);
            }
            let Some((first, (leader, _))) = next else {
                break;
            };
            let a = leader.expression.start as usize;
            let b = leader.expression.end as usize;
            // Edits sharing one expression (`<` has a boundary and an equality
            // rewrite) are alternatives of it: one switch chain, original last.
            let group: Vec<usize> = edits
                .iter()
                .enumerate()
                .filter(|(index, (edit, _))| {
                    !skipped(skip, *index, edit)
                        && edit.expression.start == leader.expression.start
                        && edit.expression.end == leader.expression.end
                        && edit.kind == leader.kind
                })
                .map(|(index, _)| index)
                .collect();
            debug_assert!(group.contains(&first));
            let nested: Vec<Skip> = skip
                .iter()
                .copied()
                .chain(group.iter().map(|index| Skip::Edit(*index)))
                .collect();
            if leader.kind == Kind::Statements {
                // A run of statements cannot sit in a ternary: guard it with an
                // `if` instead. The mutated branch is the empty one.
                for &index in &group {
                    output.insert(&format!("if ({SWITCH}({index})) {{}} else "), a);
                }
                output.insert("{ ", a);
                if probes {
                    for &index in &group {
                        output.insert(&format!("{PROBE}({index}); "), a);
                    }
                }
                render(
                    source,
                    a,
                    b,
                    edits,
                    &nested,
                    None,
                    probes,
                    open_starts,
                    output,
                );
                output.insert(" }", b);
                cursor = b;
                continue;
            }
            // Only the outermost switch at this offset starts the statement.
            let inside_another = skip.iter().any(|skip| {
                matches!(skip, Skip::Edit(outer) if edits[*outer].0.kind == Kind::Expression
                    && edits[*outer].0.expression.start == leader.expression.start)
            });
            if open_starts.contains(&leader.expression.start) && !inside_another {
                output.insert(";", a);
            }
            for &index in &group {
                let edit = edits[index].0;
                // What this alternative replaces is not in its program.
                let mut gone = nested.clone();
                gone.push(Skip::Within(edit.span));
                output.insert(&format!("({SWITCH}({index}) ? ("), a);
                render(
                    source,
                    a,
                    b,
                    edits,
                    &gone,
                    Some(edit),
                    probes,
                    open_starts,
                    output,
                );
                output.insert(") : (", a);
            }
            // The probes precede the original operands, exactly as in
            // `generate_probes`, and only run while every mutant is inactive.
            if probes {
                for &index in &group {
                    output.insert(&format!("{PROBE}({index}), "), a);
                }
                output.insert("(", a);
            }
            render(
                source,
                a,
                b,
                edits,
                &nested,
                None,
                probes,
                open_starts,
                output,
            );
            if probes {
                output.insert(")", b);
            }
            output.insert(&"))".repeat(group.len()), b);
            cursor = b;
        }
    }
    let rendered = |probes: bool| {
        let mut output = Output {
            code: String::new(),
            origins: vec![],
        };
        render(
            source,
            0,
            source.len(),
            &edits,
            &[],
            None,
            probes,
            &collector.open_starts,
            &mut output,
        );
        output.insert(&helpers(&edits, probes), source.len());
        let transformed = Parser::new(&allocator, &output.code, source_type).parse();
        (!transformed.fatal_error && transformed.diagnostics.is_empty()).then_some(output)
    };
    let mut probed = probes && global_conflict.is_none();
    let mut output = if probed { rendered(true) } else { None };
    let mut unprobed = global_conflict.unwrap_or("probes-not-requested");
    if probed && output.is_none() {
        probed = false;
        unprobed = "unsupported-probe-syntax";
    }
    if output.is_none() {
        output = rendered(false);
    }
    let Some(output) = output else {
        generated.diagnostics.push("mutation switching fallback: shared transform is not valid syntax; using fresh static mutants".into());
        return Ok((generated, Switch::Static));
    };
    let file = path.to_string_lossy().into_owned();
    let map = Arc::new(mapped_code(&file, source, &output.code, &output.origins));
    // The estimate above leaves out the source map. Every mutant of the file travels
    // with this module, so one that no request can carry would lose them all.
    if encoded_len(&output.code).saturating_add(encoded_len(&*map)) > MAX_SWITCHED_MODULE {
        generated.diagnostics.push("mutation switching fallback: the shared module and its source map exceed the request budget; using fresh static mutants".into());
        return Ok((generated, Switch::Static));
    }
    let code: Arc<str> = output.code.into();
    for mutant in &mut generated.mutants {
        mutant.code = Arc::clone(&code);
        mutant.map = Arc::clone(&map);
    }
    let switched = if probed {
        Switch::Probed(oximut_core::Mutation {
            id: "__oximut_probes__".into(),
            file,
            code,
            map,
        })
    } else {
        Switch::Unprobed(unprobed.into())
    };
    Ok((generated, switched))
}

/// Why a file cannot carry probes, if it cannot. Probes are free references to
/// `globalThis` calling the reserved `__oximut_m3_hit__` hook, so a file is only
/// refused when such a reference could resolve to something other than the real
/// global or when the file addresses the hook itself. Merely *reading* the
/// global (`typeof globalThis`, `globalThis.Buffer`, `globalThis.x = 1`) is safe:
/// the injected reference resolves exactly as the file's own does.
fn probe_conflict(program: &Program<'_>, source: &str) -> Option<&'static str> {
    if source.contains(PROBE_HOOK) {
        return Some("probe-reserved-name");
    }
    injected_global_conflict(program, None).then_some("probe-globalThis-conflict")
}

fn injected_global_conflict(program: &Program<'_>, reserved: Option<&str>) -> bool {
    struct Conflict<'r> {
        found: bool,
        reserved: Option<&'r str>,
    }
    fn global_property(member: &MemberExpression<'_>) -> bool {
        member
            .object()
            .without_parentheses()
            .is_specific_id("globalThis")
            && member
                .static_property_name()
                .is_none_or(|name| name == "globalThis")
    }

    impl<'a> Visit<'a> for Conflict<'_> {
        fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
            self.found |= it.name == "globalThis";
        }
        fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
            self.found |= self.reserved == Some(it.name.as_str());
        }
        fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
            self.found |= self.reserved == Some(it.value.as_str());
        }
        fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
            if let Some(name) = it.static_property_name() {
                self.found |= self.reserved == Some(name.as_str());
            }
            walk::walk_computed_member_expression(self, it);
        }
        fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
            self.found = true;
            walk::walk_with_statement(self, it);
        }
        // Writing the binding itself (`globalThis = x`, `globalThis++`,
        // `for (globalThis of xs)`, `({ globalThis } = o)`) could redirect it.
        fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
            if let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = it {
                self.found |= target.name == "globalThis";
            }
            self.found |= it.as_member_expression().is_some_and(global_property);
            walk::walk_simple_assignment_target(self, it);
        }
        fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
            self.found |= it.operator == UnaryOperator::Delete
                && it.argument.get_member_expr().is_some_and(global_property);
            walk::walk_unary_expression(self, it);
        }
        fn visit_assignment_target_property_identifier(
            &mut self,
            it: &AssignmentTargetPropertyIdentifier<'a>,
        ) {
            self.found |= it.binding.name == "globalThis";
            walk::walk_assignment_target_property_identifier(self, it);
        }
    }
    let mut conflict = Conflict {
        found: false,
        reserved,
    };
    conflict.visit_program(program);
    conflict.found
}

const PROBE_HOOK: &str = "__oximut_m3_hit__";
const ACTIVE_MUTANT_SLOT: &str = "__oximut_active__";

/// Called each time a switch takes its mutated branch, so that a lane can stop a mutant
/// that runs far more often than its original did (the hit limit, see docs/deadlines.md).
/// It returns the function the module's other switches call from then on, which counts
/// evaluations: a mutant can fire once and leave a loop in unmutated code without an end.
/// It is only defined in a worker that was given a limit, and the name contains
/// [`ACTIVE_MUTANT_SLOT`], so a source that mentions it gets no switches at all.
const COUNT_HIT: &str = "globalThis.__oximut_active__hit?.()";

/// The functions every switched module ends with (see [`helpers`]). A source that contains
/// one of these names gets no switches.
const SWITCH: &str = "__oxs";
const PROBE: &str = "__oxp";
const IDS: &str = "__oxn";

/// The module's own helpers. A switch is `__oxs(n)` and a probe `__oxp(n)`, where `n` is the
/// mutant's place in the one list of ids, so an id and the selector appear once per module
/// and not once per switch: the transformed module, its map and the processes that hold
/// them stay small, and every switch can count its hits for the hit limit.
///
/// They are function declarations, which are hoisted, so a module in an import cycle can run a
/// switch before its own body has run; for the same reason the ids are split on first use.
/// The active mutant's number is kept until the active id changes (a worker forked from a
/// template changes it), because a loop evaluates a switch on every iteration and comparing
/// two 64-character strings there costs more than the rest of the call. `t` is what counts
/// the evaluations once the mutant has fired; until then a switch only finds it undefined.
/// They come last, on a line of their own, so no line of the source moves.
fn helpers(edits: &[(&Edit, &str)], probes: bool) -> String {
    let ids: Vec<&str> = edits.iter().map(|(_, id)| *id).collect();
    let mut code = format!(
        "\nfunction {IDS}() {{ return {IDS}.ids ??= \"{}\".split(\" \"); }} \
         function {SWITCH}(n) {{ const id = {ACTIVE_MUTANT}; \
         if (id !== {SWITCH}.id) {{ {SWITCH}.n = {IDS}().indexOf({SWITCH}.id = id); {SWITCH}.t = undefined; }} \
         if ({SWITCH}.n === n) {{ {SWITCH}.t = {COUNT_HIT}; return true; }} \
         return {SWITCH}.t !== undefined && {SWITCH}.t(); }}",
        ids.join(" ")
    );
    if probes {
        code.push_str(&format!(
            " function {PROBE}(n) {{ globalThis.{PROBE_HOOK}?.({IDS}()[n]); }}"
        ));
    }
    code.push('\n');
    code
}

/// The active mutant, as a switch reads it. Reading `process.env` costs about 190 ns
/// (3 ns for a global), and a loop evaluates a switched expression on every
/// iteration, so the switch reads a global that is filled from the environment the
/// first time it is read. Whatever changes the environment of a process whose
/// modules have already run (a worker forked from a precollected template) must
/// set `globalThis.__oximut_active__` too: see `zygote/worker.cjs`.
///
/// It reads `globalThis.process`, never the free identifier `process`: a module that
/// binds its own `process` (`import process from "node:process"`, a parameter, std-env's
/// `import { process } from "./env"`) cannot capture it, and `globalThis` itself is
/// guarded by [`injected_global_conflict`].
const ACTIVE_MUTANT: &str =
    "(globalThis.__oximut_active__ ??= globalThis.process.env.OXIMUT_ACTIVE_MUTANT ?? \"\")";

/// The environment variable the adapter names the active mutant with.
const ACTIVE_MUTANT_VARIABLE: &str = "OXIMUT_ACTIVE_MUTANT";

/// Whether what the selector reads, `globalThis.process.env`, could be something other
/// than the global process's environment when the selector first reads it. The
/// selector names `globalThis.process`, so a *binding* named `process` (parameter,
/// declaration, import) cannot capture it, and reading `process` never changes it
/// (es-toolkit, pathe and most Node libraries do). What stays conservative, without
/// scope analysis: writing the identifier `process` (`process = x`, `process++`,
/// `for (process of xs)`, `({ process } = o)`, `[process] = xs`), which in sloppy code
/// can assign the global; replacing or deleting the global process
/// (`globalThis.process = x`); replacing or deleting `env` on `process` or on
/// `globalThis.process` (a write to any other property is harmless, a computed one is
/// not known), whether that `process` is the global or a local; passing `process`,
/// `globalThis.process` or `globalThis` to a reflective writer (`Object.assign`,
/// `Object.defineProperty`, `Reflect.set`, ...), which can do the same; naming the
/// environment variable [`ACTIVE_MUTANT_VARIABLE`] anywhere, which could set it before
/// the first read; and a sloppy-mode `with` scope, which can supply a same-named
/// property without naming it. Aliases (`const g = globalThis; g.process = x`) are not
/// tracked, as for `globalThis` itself.
fn process_conflict(program: &Program<'_>) -> bool {
    struct Conflict(bool);
    /// `globalThis.process`, or a computed property of `globalThis` that might be it.
    fn global_process(member: &MemberExpression<'_>) -> bool {
        member
            .object()
            .without_parentheses()
            .is_specific_id("globalThis")
            && member
                .static_property_name()
                .is_none_or(|name| name == "process")
    }
    /// `env` (or an unknown computed property) of `process` or of `globalThis.process`.
    fn process_env(member: &MemberExpression<'_>) -> bool {
        let object = member.object().without_parentheses();
        (object.is_specific_id("process")
            || object.as_member_expression().is_some_and(global_process))
            && member
                .static_property_name()
                .is_none_or(|name| name == "env")
    }
    /// A member whose replacement or deletion could change what the selector reads.
    fn redirects(member: &MemberExpression<'_>) -> bool {
        process_env(member) || global_process(member)
    }
    /// `Object.assign(target, ...)` and the other built-ins that write their first
    /// argument's properties, when that target holds what the selector reads.
    fn reflective_write(call: &CallExpression<'_>) -> bool {
        let Some(callee) = call.callee.without_parentheses().as_member_expression() else {
            return false;
        };
        let writer = match callee.object().without_parentheses() {
            object if object.is_specific_id("Object") => {
                callee.static_property_name().is_some_and(|name| {
                    matches!(
                        name,
                        "assign" | "defineProperty" | "defineProperties" | "setPrototypeOf"
                    )
                })
            }
            object if object.is_specific_id("Reflect") => {
                callee.static_property_name().is_some_and(|name| {
                    matches!(
                        name,
                        "set" | "defineProperty" | "deleteProperty" | "setPrototypeOf"
                    )
                })
            }
            _ => false,
        };
        writer
            && call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .map(Expression::without_parentheses)
                .is_some_and(|target| {
                    target.is_specific_id("process")
                        || target.is_specific_id("globalThis")
                        || target.as_member_expression().is_some_and(global_process)
                })
    }
    impl<'a> Visit<'a> for Conflict {
        fn visit_with_statement(&mut self, it: &WithStatement<'a>) {
            self.0 = true;
            walk::walk_with_statement(self, it);
        }
        fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
            self.0 |= reflective_write(it);
            walk::walk_call_expression(self, it);
        }
        fn visit_identifier_name(&mut self, it: &IdentifierName<'a>) {
            self.0 |= it.name == ACTIVE_MUTANT_VARIABLE;
        }
        fn visit_string_literal(&mut self, it: &StringLiteral<'a>) {
            self.0 |= it.value == ACTIVE_MUTANT_VARIABLE;
        }
        fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
            if let Some(name) = it.static_property_name() {
                self.0 |= name == ACTIVE_MUTANT_VARIABLE;
            }
            walk::walk_computed_member_expression(self, it);
        }
        fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
            if let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = it {
                self.0 |= target.name == "process";
            }
            self.0 |= it.as_member_expression().is_some_and(redirects);
            walk::walk_simple_assignment_target(self, it);
        }
        fn visit_unary_expression(&mut self, it: &UnaryExpression<'a>) {
            self.0 |= it.operator == UnaryOperator::Delete
                && it.argument.get_member_expr().is_some_and(redirects);
            walk::walk_unary_expression(self, it);
        }
        fn visit_assignment_target_property_identifier(
            &mut self,
            it: &AssignmentTargetPropertyIdentifier<'a>,
        ) {
            self.0 |= it.binding.name == "process";
            walk::walk_assignment_target_property_identifier(self, it);
        }
    }
    let mut conflict = Conflict(false);
    conflict.visit_program(program);
    conflict.0
}

/// Probe expression evaluation without changing values, operand order, or the
/// lexical context of await/yield. The collector is installed before imports.
pub fn generate_probes(
    identity: &str,
    path: &Path,
    source: &str,
    families: &Families,
) -> Result<oximut_core::Mutation, String> {
    // Only the identities and locations are used: no module is rendered per mutant.
    let generated = generate_with(identity, path, source, families, false)?;
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).map_err(|e| e.to_string())?;
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(reason) = probe_conflict(&parsed.program, source) {
        return Err(reason.into());
    }
    let mut collector = Collector::new(source, families);
    collector.visit_program(&parsed.program);
    let mut opens = std::collections::BTreeMap::<usize, Vec<(usize, String)>>::new();
    let mut closes = std::collections::BTreeMap::<usize, usize>::new();
    let mut statements = std::collections::BTreeMap::<usize, Vec<String>>::new();
    for mutant in &generated.mutants {
        let edit = collector
            .edits
            .iter()
            .find(|edit| edit.produced(mutant))
            .ok_or("missing probe expression")?;
        if edit.kind == Kind::Statements {
            statements
                .entry(edit.span.start as usize)
                .or_default()
                .push(mutant.id.clone());
            continue;
        }
        opens
            .entry(edit.expression.start as usize)
            .or_default()
            .push((edit.expression.end as usize, mutant.id.clone()));
    }
    for entries in opens.values_mut() {
        entries.sort_by_key(|(end, _)| std::cmp::Reverse(*end));
        for expression in entries.chunk_by(|a, b| a.0 == b.0) {
            *closes.entry(expression[0].0).or_default() += 1;
        }
    }
    let mut bytes = Vec::new();
    let mut origins = vec![];
    for offset in 0..=source.len() {
        let mut insert = |text: &str| {
            bytes.extend_from_slice(text.as_bytes());
            origins.extend(std::iter::repeat_n(offset, text.len()));
        };
        if let Some(count) = closes.get(&offset) {
            insert(&"))".repeat(*count));
        }
        for id in statements.get(&offset).into_iter().flatten() {
            insert(&format!("globalThis.__oximut_m3_hit__?.(\"{id}\"); "));
        }
        if let Some(entries) = opens.get(&offset) {
            if collector.open_starts.contains(&(offset as u32)) {
                insert(";");
            }
            // One pair of parentheses holds all probes of an expression: a long regex has
            // hundreds, and a parser's stack ends before that many nested pairs do.
            for expression in entries.chunk_by(|a, b| a.0 == b.0) {
                insert("(");
                for (_, id) in expression {
                    insert(&format!("globalThis.__oximut_m3_hit__?.(\"{id}\"), "));
                }
                insert("(");
            }
        }
        if let Some(byte) = source.as_bytes().get(offset) {
            bytes.push(*byte);
            origins.push(offset);
        }
    }
    let code = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let transformed = Parser::new(&allocator, &code, source_type).parse();
    if transformed.fatal_error || !transformed.diagnostics.is_empty() {
        return Err("unsupported-probe-syntax".into());
    }
    Ok(oximut_core::Mutation {
        id: "__oximut_probes__".into(),
        file: path.to_string_lossy().into_owned(),
        map: mapped_code(&path.to_string_lossy(), source, &code, &origins).into(),
        code: code.into(),
    })
}

pub fn position(source: &str, offset: usize) -> Position {
    position_from(
        source,
        &Position {
            offset: 0,
            line: 1,
            column: 1,
        },
        offset,
    )
}

fn position_from(source: &str, from: &Position, offset: usize) -> Position {
    let start = from.offset as usize;
    if offset < start {
        return position(source, offset);
    }
    let mut line = from.line;
    let mut column = from.column;
    // A checkpoint can split a CRLF pair.
    let mut previous_cr = source[..start].ends_with('\r');
    for ch in source[start..offset].chars() {
        if ch == '\n' && previous_cr {
            previous_cr = false;
            continue;
        }
        if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            line += 1;
            column = 1;
        } else {
            column += ch.len_utf16() as u32;
        }
        previous_cr = ch == '\r';
    }
    Position {
        offset: offset as u32,
        line,
        column,
    }
}

fn vlq(value: i64, output: &mut String) {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut value = if value < 0 {
        ((-value) as u64) * 2 + 1
    } else {
        value as u64 * 2
    };
    loop {
        let mut digit = (value & 31) as usize;
        value >>= 5;
        if value != 0 {
            digit |= 32;
        }
        output.push(ALPHABET[digit] as char);
        if value == 0 {
            break;
        }
    }
}

/// High-resolution version 3 map. All untouched characters map to their exact
/// original UTF-16 position; replacement characters map to the replaced token.
/// The source with `edit` applied, and the source offset every byte of it came
/// from (the replacement and inserted parentheses map to the token they edit).
fn edited_code(source: &str, edit: &Edit, record_origins: bool) -> (String, Vec<usize>) {
    let (start, end) = (edit.span.start as usize, edit.span.end as usize);
    let mut parens: Vec<(usize, &str)> = edit
        .wrap
        .iter()
        .flat_map(|span| [(span.start as usize, "("), (span.end as usize, ")")])
        .collect();
    parens.sort_by_key(|(offset, _)| *offset);
    let mut code = String::with_capacity(source.len() + edit.replacement.len() + parens.len());
    // Switched generation builds its own map after selecting edits.
    let mut origins = Vec::with_capacity(if record_origins { code.capacity() } else { 0 });
    let mut cursor = 0;
    let mut push = |text: &str, from: usize, origin: Option<usize>| {
        code.push_str(text);
        if !record_origins {
            return;
        }
        match origin {
            Some(origin) => origins.extend(std::iter::repeat_n(origin, text.len())),
            None => origins.extend(from..from + text.len()),
        }
    };
    // Parentheses at or before the token (`(a)&&b` ends one exactly at it) precede
    // the replacement; those at or after its end follow it.
    let (before, after): (Vec<_>, Vec<_>) =
        parens.into_iter().partition(|(offset, _)| *offset <= start);
    for (offset, text) in before {
        push(&source[cursor..offset], cursor, None);
        push(text, offset, Some(offset));
        cursor = offset;
    }
    push(&source[cursor..start], cursor, None);
    // `return!a&&b` needs a space before `true`: `returntrue` is a name.
    let word = |text: &str| text.starts_with(is_identifier_part);
    if word(&edit.replacement) && source[..start].ends_with(is_identifier_part) {
        push(" ", start, Some(start));
    }
    push(&edit.replacement, start, Some(start));
    if edit.replacement.ends_with(is_identifier_part) && word(&source[end..]) {
        push(" ", start, Some(start));
    }
    cursor = end;
    for (offset, text) in after {
        push(&source[cursor..offset], cursor, None);
        push(text, offset, Some(offset));
        cursor = offset;
    }
    push(&source[cursor..], cursor, None);
    (code, origins)
}

fn mapped_code(file: &str, source: &str, code: &str, origins: &[usize]) -> serde_json::Value {
    mapped_code_with_positions(file, source, code, origins, &source_positions(source))
}

fn source_positions(source: &str) -> Vec<(i64, i64)> {
    let mut positions = vec![(0i64, 0i64); source.len() + 1];
    let (mut line, mut column, mut previous_cr) = (0, 0, false);
    for (byte, ch) in source.char_indices() {
        positions[byte] = (line, column);
        if ch == '\n' && previous_cr {
            previous_cr = false;
            continue;
        }
        if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            line += 1;
            column = 0;
        } else {
            column += ch.len_utf16() as i64;
        }
        previous_cr = ch == '\r';
    }
    positions[source.len()] = (line, column);
    positions
}

fn mapped_code_with_positions(
    file: &str,
    source: &str,
    code: &str,
    origins: &[usize],
    positions: &[(i64, i64)],
) -> serde_json::Value {
    let mut mappings = String::new();
    let mut generated_column = 0i64;
    let mut previous_generated_column = 0i64;
    let mut previous_line = 0i64;
    let mut previous_column = 0i64;
    let mut first_segment = true;
    let mut previous_origin = None;
    let mut prior_cr = false;
    for (byte, ch) in code.char_indices() {
        if ch == '\n' && prior_cr {
            prior_cr = false;
            continue;
        }
        if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            mappings.push(';');
            generated_column = 0;
            previous_generated_column = 0;
            first_segment = true;
        } else if !first_segment && previous_origin == Some(origins[byte]) {
            // Inserted text: a position belongs to the last segment before it, so one
            // segment maps the whole run.
            generated_column += ch.len_utf16() as i64;
        } else {
            let original_byte = origins[byte];
            previous_origin = Some(original_byte);
            let (original_line, original_column) = positions[original_byte];
            if !first_segment {
                mappings.push(',');
            }
            first_segment = false;
            vlq(generated_column - previous_generated_column, &mut mappings);
            vlq(0, &mut mappings);
            vlq(original_line - previous_line, &mut mappings);
            vlq(original_column - previous_column, &mut mappings);
            previous_generated_column = generated_column;
            previous_line = original_line;
            previous_column = original_column;
            generated_column += ch.len_utf16() as i64;
        }
        prior_cr = ch == '\r';
    }
    serde_json::json!({"version":3,"file":file,"sources":[file],"sourcesContent":[source],"names":[],"mappings":mappings})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The families that existed before the operator families: the older tests
    /// pin their exact counts and codes, which is also what keeps them honest
    /// about those families staying unchanged.
    fn legacy() -> Families {
        [ARITHMETIC, BOOLEAN, COMPARISON].map(String::from).into()
    }
    fn select(families: &[&str]) -> Families {
        families.iter().map(|family| family.to_string()).collect()
    }
    fn generate(identity: &str, path: &Path, source: &str) -> Result<Generated, String> {
        super::generate(identity, path, source, &legacy())
    }
    fn generate_switched(identity: &str, path: &Path, source: &str) -> Result<Generated, String> {
        super::generate_switched(identity, path, source, &legacy())
    }
    fn generate_switched_probed(
        identity: &str,
        path: &Path,
        source: &str,
    ) -> Result<(Generated, Result<oximut_core::Mutation, String>), String> {
        super::generate_switched_probed(identity, path, source, &legacy())
    }
    fn generate_probes(
        identity: &str,
        path: &Path,
        source: &str,
    ) -> Result<oximut_core::Mutation, String> {
        super::generate_probes(identity, path, source, &legacy())
    }

    fn mutations(source: &str) -> Generated {
        generate("src/a.ts", Path::new("/project/src/a.ts"), source).unwrap()
    }

    /// `load_time` of every mutant, in source order.
    fn load_time(source: &str) -> Vec<bool> {
        mutations(source)
            .mutants
            .iter()
            .map(|mutant| mutant.load_time)
            .collect()
    }

    #[test]
    fn top_level_code_is_load_time() {
        assert_eq!(
            load_time("const a = 1 + 2; if (a > 2) { const b = true; }"),
            [true, true, true]
        );
        assert_eq!(
            load_time("for (let i = 0; i < 3; i++) { 1 * 2; }"),
            [true, true]
        );
    }

    #[test]
    fn function_bodies_run_later() {
        assert_eq!(load_time("function f() { return 1 + 2; }"), [false]);
        assert_eq!(
            load_time("export default function () { return true; }"),
            [false]
        );
        assert_eq!(
            load_time("const f = function () { return 1 + 2; };"),
            [false]
        );
        assert_eq!(load_time("const f = (a) => a + 1;"), [false]);
        assert_eq!(load_time("let f; f = () => 1 * 2;"), [false]);
        assert_eq!(load_time("export default () => 1 - 2;"), [false]);
        // Parentheses and TypeScript wrappers do not change what a value is.
        assert_eq!(
            load_time("const f = ((a: number) => a + 1) as Fn;"),
            [false]
        );
        // Parameter defaults run per call; a load-time default does not.
        assert_eq!(
            load_time("function f(a = 1 + 2) { return a; } const g = (b = 3 * 4) => b;"),
            [false, false]
        );
        // The outer function is deferred, so everything nested in it is too.
        assert_eq!(
            load_time("function f() { const g = () => 1 + 2; return (() => 3 * 4)(); }"),
            [false, false]
        );
    }

    #[test]
    fn immediately_invoked_functions_and_callbacks_are_load_time() {
        assert_eq!(load_time("(function () { return 1 + 2; })();"), [true]);
        assert_eq!(load_time("(() => 1 + 2)();"), [true]);
        assert_eq!(load_time("!function () { return true; }();"), [true]);
        assert_eq!(
            load_time("new (function () { this.x = 1 + 2; })();"),
            [true]
        );
        assert_eq!(load_time("(function (a = 1 + 2) {})();"), [true]);
        // A callback may be invoked synchronously by the call that receives it.
        assert_eq!(load_time("const xs = [1, 2].map((x) => x + 1);"), [true]);
        assert_eq!(
            load_time("register(function () { return 1 * 2; });"),
            [true]
        );
        assert_eq!(
            load_time("const o = new Map([[1, 2]]).forEach(() => true);"),
            [true]
        );
        // Not a recognised position for a deferred function: unknown is load time.
        assert_eq!(load_time("const f = cond ? () => 1 + 2 : null;"), [true]);
        assert_eq!(load_time("const fns = [() => 1 + 2];"), [true]);
        assert_eq!(
            load_time("(function () { return function () { return 1 + 2; }; })();"),
            [true]
        );
        // Inside a deferred function, even an IIFE only runs when called.
        assert_eq!(
            load_time("function f() { return (() => 1 + 2)(); } const x = [1].map((y) => y * 2);"),
            [false, true]
        );
    }

    #[test]
    fn class_members_follow_when_they_run() {
        assert_eq!(
            load_time(
                "class A { m() { return 1 + 2; } get g() { return true; } constructor() { 3 * 4; } }"
            ),
            [false, false, false]
        );
        assert_eq!(
            load_time(
                "class A { static m() { return 1 + 2; } static async n() { return 3 - 4; } }"
            ),
            [false, false]
        );
        // Field initializers, static blocks and computed keys run with the class.
        assert_eq!(
            load_time("class A { x = 1 + 2; static y = true; static { 3 * 4; } ['k' + 'l']() {} }"),
            [true, true, true, true]
        );
        // A function-valued field still runs its body only when called.
        assert_eq!(
            load_time("class A { h = () => 1 + 2; static s = () => 3 * 4; }"),
            [false, false]
        );
        // A class declared inside a function is built when the function runs.
        assert_eq!(
            load_time("function f() { return class { x = 1 + 2; static { 3 * 4; } }; }"),
            [false, false]
        );
        assert_eq!(
            load_time("class A extends mix(1 + 2) { m() { return true; } }"),
            [true, false]
        );
    }

    #[test]
    fn object_members_follow_when_they_run() {
        assert_eq!(
            load_time(
                "const o = { m() { return 1 + 2; }, a: () => 3 * 4, get g() { return true; }, v: 5 - 6, [7 + 8]: 1 };"
            ),
            [false, false, false, true, true]
        );
    }

    #[test]
    fn deserialized_mutants_without_a_classification_are_load_time() {
        let mutant = mutations("function f() { return 1 + 2; }")
            .mutants
            .remove(0);
        assert!(!mutant.load_time);
        let mut json = serde_json::to_value(&mutant).unwrap();
        assert_eq!(json["loadTime"], false);
        json.as_object_mut().unwrap().remove("loadTime");
        let restored: Mutant = serde_json::from_value(json).unwrap();
        assert!(restored.load_time);
    }

    #[test]
    fn produces_supported_operators_only_and_preserves_comments() {
        let source = "const a = true; const b = x /* < true */ < /* false */ y; const c = 1+2-3*4/5; // false";
        let result = mutations(source);
        assert_eq!(result.mutants.len(), 6);
        assert_eq!(
            result.mutants[0].code.as_ref(),
            source.replacen("true", "false", 1)
        );
        assert!(
            result.mutants[1]
                .code
                .contains("/* < true */ <= /* false */")
        );
        assert_eq!(
            mutations("const a = 1 === 2; const b = 3 % 2;")
                .mutants
                .len(),
            0
        );
    }

    #[test]
    fn excludes_types_ambient_enum_namespace_and_decorators() {
        let result = mutations(
            "type A = true; interface B { x: false }; declare const c: true; enum E { X = 1 + 2 }; namespace N { const t = false }; const real: true = true;",
        );
        assert_eq!(result.mutants.len(), 1);
        assert!(
            result.mutants[0]
                .code
                .ends_with("const real: true = false;")
        );
        assert!(result.diagnostics.iter().any(|d| d.contains("enum")));
        assert!(
            generate("a.d.ts", Path::new("a.d.ts"), "declare const x: true;")
                .unwrap()
                .mutants
                .is_empty()
        );
    }

    #[test]
    fn excludes_computed_keys_in_erased_types_and_abstract_members() {
        let result = mutations(
            "interface A { [x + y]: true }; abstract class B { abstract [x + y](): true; abstract [x - y]: false; }; const runtime = false;",
        );
        assert_eq!(result.mutants.len(), 1);
        assert!(result.mutants[0].code.ends_with("const runtime = true;"));
    }

    #[test]
    fn identities_are_stable_and_source_identity_and_content_sensitive() {
        let first = mutations("const x = true;");
        assert_eq!(
            first.mutants[0].id,
            mutations("const x = true;").mutants[0].id
        );
        assert_ne!(
            first.mutants[0].id,
            mutations("const x = true; ").mutants[0].id
        );
        assert_ne!(
            first.mutants[0].id,
            generate("other.ts", Path::new("a.ts"), "const x = true;")
                .unwrap()
                .mutants[0]
                .id
        );
    }

    #[test]
    fn resumed_positions_match_full_scans_at_every_char_boundary() {
        let source = "é漢😀\r\nα\rβ\n\u{2028}😀\u{2029}\r\r\n";
        let offsets = source.char_indices().map(|(i, _)| i).chain([source.len()]);
        for start in offsets.clone() {
            let from = position(source, start);
            for end in offsets.clone() {
                let actual = position_from(source, &from, end);
                let expected = position(source, end);
                assert_eq!(
                    (actual.offset, actual.line, actual.column),
                    (expected.offset, expected.line, expected.column),
                    "from {start} to {end}"
                );
            }
        }
    }

    #[test]
    fn nested_mutant_locations_match_full_scans() {
        let source = "/*😀*/ if (a &&\r\n true && b) {\u{2028}returnValue(false);\u{2029}}";
        let generated = super::generate(
            "a.js",
            Path::new("a.js"),
            source,
            &select(&[CONDITIONAL, COMPARISON, BOOLEAN]),
        )
        .unwrap();
        assert!(
            generated
                .mutants
                .windows(2)
                .any(|pair| pair[0].location.end.offset > pair[1].location.end.offset)
        );
        for mutant in generated.mutants {
            let location = mutant.location;
            assert_eq!(
                &source[location.start.offset as usize..location.end.offset as usize],
                mutant.original
            );
            for actual in [location.start, location.end] {
                let expected = position(source, actual.offset as usize);
                assert_eq!(
                    (actual.line, actual.column),
                    (expected.line, expected.column)
                );
            }
        }
    }

    #[test]
    fn unicode_locations_and_source_maps_use_utf16_columns() {
        let source = "// 😀\r\nconst s = '😀'; const x = true;\n";
        let mutant = &mutations(source).mutants[0];
        assert_eq!(mutant.location.start.line, 2);
        assert_eq!(mutant.location.start.column, 27);
        assert_eq!(
            mutant.location.start.offset as usize,
            source.find("true").unwrap()
        );
        assert_eq!(mutant.map["version"], 3);
        assert_eq!(mutant.map["sourcesContent"][0], source);
        assert_eq!(
            mutant.map["mappings"]
                .as_str()
                .unwrap()
                .matches(';')
                .count(),
            2
        );
    }

    #[test]
    fn fresh_maps_keep_original_coordinates_across_edits() {
        let source = "'😀';\r\ntrue;\u{2028}!a;\u{2029}false;";
        let generated = super::generate(
            "a.js",
            Path::new("a.js"),
            source,
            &select(&[BOOLEAN, UNARY]),
        )
        .unwrap();
        // Expansion, deletion, then contraction, all relative to the same input.
        let expected = [
            (
                9,
                2,
                "AAAA,CAAC,EAAE,CAAC;AACJ,KAAI;AACJ,CAAC,CAAC;AACF,CAAC,CAAC,CAAC,CAAC,CAAC",
            ),
            (
                17,
                3,
                "AAAA,CAAC,EAAE,CAAC;AACJ,CAAC,CAAC,CAAC,CAAC;AACH,CAAC;AACF,CAAC,CAAC,CAAC,CAAC,CAAC",
            ),
            (
                23,
                4,
                "AAAA,CAAC,EAAE,CAAC;AACJ,CAAC,CAAC,CAAC,CAAC;AACJ,CAAC,CAAC;AACF,IAAK",
            ),
        ];
        assert_eq!(generated.mutants.len(), expected.len());
        for (mutant, (offset, line, mappings)) in generated.mutants.iter().zip(expected) {
            let start = &mutant.location.start;
            assert_eq!((start.offset, start.line, start.column), (offset, line, 1));
            assert_eq!(mutant.map["mappings"], mappings);
        }
    }

    #[test]
    fn fresh_maps_preserve_large_column_deltas() {
        let source = format!("{}true;\nfalse;", " ".repeat(65_536));
        let generated = only(&source, BOOLEAN);
        assert_eq!(generated.mutants[0].location.start.column, 65_537);
        let prefix = format!("AAAA{}", ",CAAC".repeat(65_536));
        assert_eq!(
            generated.mutants[0].map["mappings"],
            format!("{prefix},KAAI;AACpggE,CAAC,CAAC,CAAC,CAAC,CAAC")
        );
        assert_eq!(
            generated.mutants[1].map["mappings"],
            format!("{prefix},CAAC,CAAC,CAAC,CAAC;AACpggE,IAAK")
        );
    }

    #[test]
    fn rejects_parse_errors_without_generating_mutants() {
        assert!(
            generate("a.ts", Path::new("a.ts"), "const = true")
                .unwrap_err()
                .contains("parse error")
        );
    }
    fn execute(code: &str, active: &str) -> String {
        let result = std::process::Command::new("node")
            .args(["--input-type=module", "--eval", code])
            .env("OXIMUT_ACTIVE_MUTANT", active)
            .output()
            .expect("Node is required for switching semantics tests");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }

    #[test]
    fn switching_matches_static_mutants_with_nested_side_effects_await_and_yield() {
        let source = r#"
let calls = [];
const value = n => { calls.push(n); return n; };
const object = n => ({ valueOf() { calls.push(`coerce${n}`); return n; } });
async function run() {
  const a = (await Promise.resolve(value(8))) + value(3) * value(2);
  const b = object(4) + object(2) / object(1);
  function* sequence() { return (yield value(9)) - value(2); }
  const iterator = sequence();
  const first = iterator.next();
  const last = iterator.next(7);
  console.log(JSON.stringify([a,b,first,last,true, value(2) < value(3), calls]));
}
await run();
"#;
        let fresh = mutations(source);
        let shared = generate_switched("src/a.ts", Path::new("/project/src/a.ts"), source).unwrap();
        assert_eq!(fresh.mutants.len(), shared.mutants.len());
        assert_eq!(execute(source, ""), execute(&shared.mutants[0].code, ""));
        for (static_mutant, switched) in fresh.mutants.iter().zip(&shared.mutants) {
            assert_eq!(static_mutant.id, switched.id);
            assert_eq!(
                serde_json::to_value(&static_mutant.location).unwrap(),
                serde_json::to_value(&switched.location).unwrap()
            );
            assert_eq!(switched.code, shared.mutants[0].code);
            assert_eq!(switched.map, shared.mutants[0].map);
            assert_eq!(
                execute(&static_mutant.code, ""),
                execute(&switched.code, &switched.id)
            );
        }
        assert_eq!(shared.mutants[0].map["sourcesContent"][0], source);
    }

    #[test]
    fn a_switch_reads_a_global_that_a_forked_worker_can_set() {
        let source = "export const f = (a, b) => a + b;";
        let shared = generate_switched("a.ts", Path::new("/p/a.ts"), source).unwrap();
        let (code, id) = (&shared.mutants[0].code, &shared.mutants[0].id);
        // The global is filled from the environment on the first read...
        let script = format!("{code}\nconsole.log(f(5, 2), globalThis.__oximut_active__);");
        assert_eq!(execute(&script, ""), "7 \n");
        assert_eq!(execute(&script, id), format!("3 {id}\n"));
        // ...and then it, not the environment, decides: a worker forked from a template
        // that already ran the module sets it (zygote/worker.cjs) and the mutant is active.
        let forked = format!(
            "{code}\nconst first = f(5, 2); globalThis.__oximut_active__ = '{id}'; console.log(first, f(5, 2));"
        );
        assert_eq!(execute(&forked, ""), "7 3\n");
    }

    #[test]
    fn mutants_of_a_switched_file_share_one_module_and_one_map() {
        let source = "export const f = (a, b) => a + b * 2 - (a < b ? 1 : 0);";
        let path = Path::new("/project/src/a.ts");
        let (generated, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
        assert!(generated.mutants.len() > 2);
        let first = &generated.mutants[0];
        assert!(!first.code.is_empty() && first.map["mappings"].as_str().is_some());
        for mutant in &generated.mutants {
            assert!(Arc::ptr_eq(&mutant.code, &first.code), "{}", mutant.id);
            assert!(Arc::ptr_eq(&mutant.map, &first.map), "{}", mutant.id);
        }
        // The probe transform of a probed file is that very module.
        let coverage = coverage.unwrap();
        assert!(Arc::ptr_eq(&coverage.code, &first.code));
        // Static mutants (a replaced `process.env` forces the fallback) each carry their own edited file.
        let (fallback, _) = generate_switched_probed(
            "src/a.ts",
            path,
            "process.env = {}; export const f = () => 1 + 2 + 3;",
        )
        .unwrap();
        assert!(fallback.mutants.len() > 1);
        assert_ne!(fallback.mutants[0].code, fallback.mutants[1].code);
        assert!(fallback.mutants.iter().all(|m| !m.map.is_null()));
    }

    #[test]
    fn a_deserialized_file_regains_its_sharing() {
        let source = "export const f = (a, b) => a + b * 2;";
        let generated = generate_switched("src/a.ts", Path::new("/p/a.ts"), source).unwrap();
        let mut restored: Generated =
            serde_json::from_slice(&serde_json::to_vec(&generated).unwrap()).unwrap();
        let (first, second) = (&restored.mutants[0], &restored.mutants[1]);
        assert!(!Arc::ptr_eq(&first.code, &second.code));
        restored.share_modules();
        let (first, second) = (&restored.mutants[0], &restored.mutants[1]);
        assert!(Arc::ptr_eq(&first.code, &second.code));
        assert!(Arc::ptr_eq(&first.map, &second.map));
        assert_eq!(restored.mutants[0].code, generated.mutants[0].code);
    }

    #[test]
    fn switching_falls_back_for_a_rewritten_process_and_large_expansion() {
        let source = "process = {}; function f() { return true; }";
        let result = generate_switched("a.ts", Path::new("a.ts"), source).unwrap();
        assert_eq!(
            result.mutants[0].code.as_ref(),
            source.replace("true", "false")
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.contains("switching fallback"))
        );
        let source = format!(
            "const n = {};",
            std::iter::repeat_n("1", 25).collect::<Vec<_>>().join(" + ")
        );
        let result = generate_switched("a.ts", Path::new("a.ts"), &source).unwrap();
        assert_eq!(result.mutants.len(), 24);
        assert!(result.diagnostics.iter().any(|d| d.contains("size budget")));
    }
    #[test]
    fn probes_preserve_nested_evaluation_coercion_short_circuit_await_and_yield() {
        let source = r#"
let calls = [];
const value = n => { calls.push(n); return n; };
const object = n => ({ valueOf() { calls.push(`coerce${n}`); return n; } });
const a = (await Promise.resolve(value(8))) + value(3) * value(2);
const b = object(4) + object(2) / object(1);
const c = false && value(99) < value(100);
function* sequence() { return (yield value(9)) - value(2); }
const iterator = sequence();
console.log(JSON.stringify([a, b, c, iterator.next(), iterator.next(7), calls]));
"#;
        let probe = generate_probes("src/a.ts", Path::new("/project/src/a.ts"), source).unwrap();
        let original = execute(source, "");
        assert_eq!(execute(&probe.code, ""), original);
        let instrumented = format!(
            "globalThis.__oximut_m3_hit__ = id => {{ if (id.length !== 64) throw Error('bad id'); }};{}",
            probe.code
        );
        assert_eq!(execute(&instrumented, ""), original);
        for mutant in mutations(source).mutants {
            assert_eq!(probe.code.matches(&mutant.id).count(), 1);
        }
        assert_eq!(probe.map["sourcesContent"][0], source);
    }

    #[test]
    fn probed_switching_validates_and_observes_the_code_mutants_execute() {
        let source = r#"
let calls = [];
const value = n => { calls.push(n); return n; };
const object = n => ({ valueOf() { calls.push(`coerce${n}`); return n; } });
const a = (await Promise.resolve(value(8))) + value(3) * value(2);
const b = object(4) + object(2) / object(1);
const c = false && value(99) < value(100);
function* sequence() { return (yield value(9)) - value(2); }
const iterator = sequence();
console.log(JSON.stringify([a, b, c, iterator.next(), iterator.next(7), true, calls]));
"#;
        let path = Path::new("/project/src/a.ts");
        let (shared, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
        let coverage = coverage.unwrap();
        let fresh = mutations(source);
        assert_eq!(fresh.mutants.len(), shared.mutants.len());
        // The coverage transform is exactly the shared module mutants execute.
        for mutant in &shared.mutants {
            assert_eq!(mutant.code, coverage.code);
            assert_eq!(mutant.map, coverage.map);
        }
        assert_eq!(coverage.id, "__oximut_probes__");
        assert_eq!(coverage.file, path.to_string_lossy());
        let original = execute(source, "");
        // Inactive: identity, with and without an installed collector.
        assert_eq!(execute(&coverage.code, ""), original);
        let record = |code: &str| {
            execute(
                &format!(
                    "const hits = []; globalThis.__oximut_m3_hit__ = id => {{ hits.push(id); }}; {code}\nprocess.on('exit', () => console.log(JSON.stringify(hits)));"
                ),
                "",
            )
        };
        let probe_only = generate_probes("src/a.ts", path, source).unwrap();
        // Same output and the same ordered hit sequence as probe-only coverage.
        assert_eq!(record(&coverage.code), record(&probe_only.code));
        assert!(record(&coverage.code).starts_with(&original));
        // Active: each mutant behaves like its static module.
        for (static_mutant, switched) in fresh.mutants.iter().zip(&shared.mutants) {
            assert_eq!(static_mutant.id, switched.id);
            assert_eq!(
                execute(&static_mutant.code, ""),
                execute(&switched.code, &switched.id)
            );
            assert_eq!(coverage.code.matches(&switched.id).count(), 1);
        }
        // Without probes requested, the shared module carries no probes.
        let plain = generate_switched("src/a.ts", path, source).unwrap();
        assert!(!plain.mutants[0].code.contains("__oximut_m3_hit__"));
        assert_eq!(execute(&plain.mutants[0].code, ""), original);
    }

    #[test]
    fn probed_switching_reports_unprobed_and_static_fallbacks() {
        let path = Path::new("/project/src/a.ts");
        // A shadowed globalThis cannot carry either injected hook.
        let source = "function f(globalThis) { return 1; } export const x = 1 + 2;";
        let (generated, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
        assert_eq!(coverage.unwrap_err(), "probe-globalThis-conflict");
        assert_eq!(
            generated.mutants[0].code,
            generate("src/a.ts", path, source).unwrap().mutants[0].code
        );
        assert!(!generated.mutants[0].code.contains("__oximut_m3_hit__"));
        // A rewritten process.env: static mutants keep the separate probe-only module.
        let source = "process.env = {}; export const x = process.argv.length + 2;";
        let (generated, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
        assert!(
            generated
                .diagnostics
                .iter()
                .any(|d| d.contains("switching fallback"))
        );
        assert_eq!(generated.mutants[0].code.as_ref(), source.replace('+', "-"));
        assert_eq!(
            coverage.unwrap().code,
            generate_probes("src/a.ts", path, source).unwrap().code
        );
        // No mutants: the probe-only module is the unchanged source.
        let (generated, coverage) =
            generate_switched_probed("src/a.ts", path, "export const x = 1;").unwrap();
        assert!(generated.mutants.is_empty());
        assert_eq!(coverage.unwrap().code.as_ref(), "export const x = 1;");
    }

    #[test]
    fn static_fallback_applies_mutations_when_the_global_selector_is_unavailable() {
        let path = Path::new("/project/a.js");
        for source in [
            "function value(globalThis) { return 5 + 2; } console.log(value(null));",
            "globalThis.__oximut_active__ = ''; console.log(5 + 2);",
            r"globalThis.__oximut_act\u0069ve__ = ''; console.log(5 + 2);",
            r"globalThis['__oximut_act\u0069ve__'] = ''; console.log(5 + 2);",
            r"globalThis[`__oximut_act\u0069ve__`] = ''; console.log(5 + 2);",
            "globalThis.globalThis = null; console.log(5 + 2);",
            "globalThis['globalThis'] = null; console.log(5 + 2);",
            "delete globalThis.globalThis; console.log(5 + 2);",
            "delete globalThis?.globalThis; console.log(5 + 2);",
            "const key = ['__oximut', 'active__'].join('_'); globalThis[key] = ''; console.log(5 + 2);",
        ] {
            let static_mutant = &generate("a.js", path, source).unwrap().mutants[0];
            let switched = generate_switched("a.js", path, source).unwrap();
            assert_eq!(switched.mutants[0].id, static_mutant.id);
            assert_eq!(switched.mutants[0].code, static_mutant.code);
            assert_eq!(execute(source, ""), "7\n");
            assert_eq!(execute(&switched.mutants[0].code, ""), "3\n");
        }
    }

    #[test]
    fn files_that_only_read_process_are_switched() {
        // Real Node code reads `process` all the time (pathe's resolve loop calls
        // `process.cwd()`); a read cannot change what the injected selector reads.
        let path = Path::new("/project/src/a.js");
        for source in [
            "console.log(process.argv.length > 0 ? 5 + 2 : 0);",
            "process.env.OTHER = 'x'; console.log(5 + 2);",
            "const cwd = process.cwd; console.log(typeof cwd === 'function' ? 5 + 2 : 0);",
            "process.cwd = () => '/'; console.log(5 + 2 + process.cwd().length);",
            "Object.assign(process.env, { OTHER: 'x' }); console.log(5 + 2);",
        ] {
            let shared = generate_switched("src/a.js", path, source).unwrap();
            assert!(
                !shared
                    .diagnostics
                    .iter()
                    .any(|d| d.contains("switching fallback")),
                "{source}"
            );
            let subtraction = shared.mutants.iter().find(|m| m.original == "+").unwrap();
            // The shared module runs its original code with no active mutant and the
            // mutant with its id, exactly like the static mutant.
            let fresh = generate("src/a.js", path, source).unwrap();
            let static_mutant = fresh
                .mutants
                .iter()
                .find(|m| m.id == subtraction.id)
                .unwrap();
            assert_eq!(
                execute(&subtraction.code, ""),
                execute(source, ""),
                "{source}"
            );
            assert_eq!(
                execute(&subtraction.code, &subtraction.id),
                execute(&static_mutant.code, ""),
                "{source}"
            );
            assert_ne!(
                execute(&subtraction.code, &subtraction.id),
                execute(source, "")
            );
        }
    }

    /// `execute` with more environment variables.
    fn execute_with(code: &str, environment: &[(&str, &str)]) -> String {
        let result = std::process::Command::new("node")
            .args(["--input-type=module", "--eval", code])
            .env_remove("OXIMUT_ACTIVE_MUTANT")
            .envs(environment.iter().copied())
            .output()
            .expect("Node is required for switching semantics tests");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }

    #[test]
    fn a_local_process_binding_cannot_redirect_the_selector() {
        // The selector reads `globalThis.process`, so a module's own `process` (a
        // parameter, a declaration, an import, or std-env's `import { env, process }`
        // of a plain object) is switched. Each local object below carries its own
        // `env.OXIMUT_ACTIVE_MUTANT`, taken from OXIMUT_DECOY, which a free `process`
        // read would have seen. The sources build that name, since naming it falls back.
        let path = Path::new("/project/src/a.js");
        let decoy =
            "{ env: { ['OXIMUT_' + 'ACTIVE_MUTANT']: globalThis.process.env.OXIMUT_DECOY } }";
        for source in [
            format!(
                "function f(process) {{ return [5 + 2, process.env['OXIMUT_' + 'ACTIVE_MUTANT']]; }} console.log(f({decoy}));"
            ),
            format!(
                "var process = {decoy}; console.log(5 + 2, process.env['OXIMUT_' + 'ACTIVE_MUTANT']);"
            ),
            format!(
                "let process = {decoy}; {{ const process = {decoy}; console.log(5 + 2, process.env['OXIMUT_' + 'ACTIVE_MUTANT']); }}"
            ),
            "import process from 'node:process'; console.log(5 + 2, process.argv.length > 0);"
                .into(),
            "import * as process from 'node:process'; console.log(5 + 2, typeof process.cwd);"
                .into(),
            format!(
                "const {{ env }} = {decoy}; const process = {{ env }}; export {{ env, process }}; \
                 const agent = () => process.env['OXIMUT_' + 'ACTIVE_MUTANT'] ? 5 + 2 : 0; console.log(agent(), process.env['OXIMUT_' + 'ACTIVE_MUTANT']);"
            ),
            format!(
                "const process = {decoy}; process.env.OTHER = 'x'; process.cwd = () => '/'; console.log(5 + 2);"
            ),
        ] {
            let shared = generate_switched("src/a.js", path, &source).unwrap();
            assert!(
                !shared
                    .diagnostics
                    .iter()
                    .any(|d| d.contains("switching fallback")),
                "{source}"
            );
            let fresh = generate("src/a.js", path, &source).unwrap();
            assert_eq!(shared.mutants.len(), fresh.mutants.len(), "{source}");
            let other = &fresh.mutants[0].id;
            // Nothing active: the original, even when the local `process` names a mutant.
            for mutant in &shared.mutants {
                let decoy = [("OXIMUT_DECOY", mutant.id.as_str())];
                assert_eq!(
                    execute_with(&mutant.code, &decoy),
                    execute_with(&source, &decoy),
                    "{source}"
                );
            }
            for (static_mutant, switched) in fresh.mutants.iter().zip(&shared.mutants) {
                assert_eq!(static_mutant.id, switched.id, "{source}");
                // Active: exactly its static mutant, whatever the local `process` says.
                for local in ["", other.as_str(), switched.id.as_str()] {
                    assert_eq!(
                        execute_with(
                            &switched.code,
                            &[
                                ("OXIMUT_ACTIVE_MUTANT", switched.id.as_str()),
                                ("OXIMUT_DECOY", local)
                            ]
                        ),
                        execute_with(&static_mutant.code, &[("OXIMUT_DECOY", local)]),
                        "{source}"
                    );
                }
            }
            let plus = source.find("5 + 2").unwrap() + 2;
            let subtraction = shared
                .mutants
                .iter()
                .find(|m| m.original == "+" && m.location.start.offset as usize == plus)
                .unwrap();
            assert_ne!(
                execute_with(
                    &subtraction.code,
                    &[
                        ("OXIMUT_ACTIVE_MUTANT", &subtraction.id),
                        ("OXIMUT_DECOY", "x")
                    ]
                ),
                execute_with(&source, &[("OXIMUT_DECOY", "x")]),
                "{source}"
            );
        }
    }

    #[test]
    fn what_could_redirect_the_selectors_process_falls_back_to_static_mutants() {
        let path = Path::new("/project/src/a.js");
        for source in [
            "process = {}; console.log(5 + 2);",
            "process += 1; console.log(5 + 2);",
            "process++; console.log(5 + 2);",
            "for (process of []) {} console.log(5 + 2);",
            "({ process } = {}); console.log(5 + 2);",
            "[process] = [{}]; console.log(5 + 2);",
            "process.env = {}; console.log(5 + 2);",
            "(process).env = {}; console.log(5 + 2);",
            "process['env'] = {}; console.log(5 + 2);",
            "process[key] = {}; console.log(5 + 2);",
            "delete process.env; console.log(5 + 2);",
            "const process = {}; process.env = {}; console.log(5 + 2);",
            "globalThis.process = {}; console.log(5 + 2);",
            "globalThis['process'] = {}; console.log(5 + 2);",
            "(globalThis).process = {}; console.log(5 + 2);",
            "delete globalThis.process; console.log(5 + 2);",
            "globalThis.process.env = {}; console.log(5 + 2);",
            "globalThis.process['env'] = {}; console.log(5 + 2);",
            "delete globalThis.process.env; console.log(5 + 2);",
            "process.env.OXIMUT_ACTIVE_MUTANT = 'x'; console.log(5 + 2);",
            "globalThis.process.env['OXIMUT_ACTIVE_MUTANT'] = 'x'; console.log(5 + 2);",
            r"process.env.OXIMUT_ACTIVE_MUT\u0041NT = 'x'; console.log(5 + 2);",
            r"process.env[`OXIMUT_ACTIVE_MUT\u0041NT`] = 'x'; console.log(5 + 2);",
            "import process from 'node:process'; Object.assign(process, { env: {} }); console.log(5 + 2);",
            "Object.defineProperty(process, 'env', { value: {} }); console.log(5 + 2);",
            "Reflect.set(globalThis.process, 'env', {}); console.log(5 + 2);",
            "Reflect.deleteProperty((process), 'env'); console.log(5 + 2);",
            "Object.assign(globalThis, { process: {} }); console.log(5 + 2);",
            "Object.setPrototypeOf(globalThis['process'], null); console.log(5 + 2);",
            "var scope = {}; with (scope) { console.log(5 + 2); }",
        ] {
            let result = generate_switched("src/a.js", path, source).unwrap();
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.contains("switching fallback")),
                "{source}"
            );
            // Each mutant carries its own module, with only its own edit.
            let fresh = generate("src/a.js", path, source).unwrap();
            assert_eq!(result.mutants.len(), fresh.mutants.len(), "{source}");
            for (fallback, fresh) in result.mutants.iter().zip(&fresh.mutants) {
                assert_eq!(fallback.code, fresh.code, "{source}");
                assert!(!fallback.code.contains("__oximut_active__"), "{source}");
            }
        }
    }

    #[test]
    fn with_scopes_fall_back_for_switching_and_probes() {
        // Sloppy scripts only: a with object can supply `process`/`globalThis`.
        let path = Path::new("/project/src/a.js");
        let source = "var scope = {}; with (scope) { var x = 1 + 2; }";
        let (generated, coverage) = generate_switched_probed("src/a.js", path, source).unwrap();
        assert!(
            generated
                .diagnostics
                .iter()
                .any(|d| d.contains("switching fallback") && d.contains("with statement"))
        );
        assert_eq!(
            generated.mutants[0].code.as_ref(),
            source.replacen('+', "-", 1)
        );
        assert_eq!(coverage.unwrap_err(), "probe-globalThis-conflict");
        assert_eq!(
            generate_probes("src/a.js", path, source).unwrap_err(),
            "probe-globalThis-conflict"
        );
    }

    #[test]
    fn probes_refuse_only_shadowed_or_rewritten_global_this() {
        for source in [
            "function f(globalThis) { return true; }",
            "var globalThis = {}; export const x = 1 + 2;",
            "import { globalThis } from './g.js'; export const x = 1 + 2;",
            "globalThis = {}; export const x = 1 + 2;",
            "globalThis += 1; export const x = 1 + 2;",
            "globalThis++; export const x = 1 + 2;",
            "for (globalThis of []) {} export const x = 1 + 2;",
            "({ globalThis } = {}); export const x = 1 + 2;",
            "[globalThis] = [{}]; export const x = 1 + 2;",
        ] {
            assert_eq!(
                generate_probes("a.ts", Path::new("a.ts"), source).unwrap_err(),
                "probe-globalThis-conflict",
                "{source}"
            );
        }
        for source in [
            "globalThis.__oximut_m3_hit__ = () => {}; export const x = 1 + 2;",
            "export const x = 1 + 2; delete globalThis['__oximut_m3_hit__'];",
        ] {
            assert_eq!(
                generate_probes("a.ts", Path::new("a.ts"), source).unwrap_err(),
                "probe-reserved-name",
                "{source}"
            );
        }
    }

    #[test]
    fn probes_allow_files_that_read_or_extend_global_this() {
        // Patterns from real libraries (es-toolkit's isBuffer / isPlainObject):
        // reading the global never changes what the injected probe resolves to.
        let path = Path::new("/project/src/a.ts");
        for source in [
            "export function isBuffer(x: unknown) { return typeof globalThis !== 'undefined' && typeof (globalThis as any).Buffer !== 'undefined' && (globalThis as any).Buffer.isBuffer(x) && 1 + 1 === 2; }",
            "globalThis.y = 1; export const x = 1 + 2;",
            "const g = globalThis; export const x = g.y ?? 1 + 2;",
            "export const has = (k) => k in globalThis && 1 + 1 === 2;",
        ] {
            let probe = generate_probes("src/a.ts", path, source).unwrap();
            let (generated, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
            let coverage = coverage.unwrap();
            assert!(!generated.mutants.is_empty(), "{source}");
            for mutant in &generated.mutants {
                assert_eq!(probe.code.matches(&mutant.id).count(), 1, "{source}");
                assert_eq!(mutant.code, coverage.code);
            }
        }
        // The probes still observe every mutant of a file that uses globalThis.
        let source = "globalThis.seen = (globalThis.seen ?? 0) + 1; export const x = 1 + 2;";
        let (generated, coverage) = generate_switched_probed("src/a.ts", path, source).unwrap();
        let coverage = coverage.unwrap();
        let record = format!(
            "const hits = []; globalThis.__oximut_m3_hit__ = id => {{ hits.push(id); }}; {}\nprocess.on('exit', () => console.log(JSON.stringify(hits)));",
            coverage.code
        );
        let hits: Vec<String> = serde_json::from_str(execute(&record, "").trim()).unwrap();
        for mutant in &generated.mutants {
            assert!(hits.contains(&mutant.id), "{}", mutant.id);
        }
    }
    // ---- operator families -------------------------------------------------

    const ALL_FAMILIES: [&str; 17] = [
        ARITHMETIC,
        ARRAY,
        ARROW,
        ASSIGNMENT,
        BLOCK,
        BOOLEAN,
        COMPARISON,
        CONDITIONAL,
        EQUALITY,
        LOGICAL,
        METHOD,
        OBJECT,
        OPTIONAL,
        REGEX,
        STRING,
        UNARY,
        UPDATE,
    ];

    fn only(source: &str, family: &str) -> Generated {
        super::generate(
            "src/a.ts",
            Path::new("/project/src/a.ts"),
            source,
            &select(&[family]),
        )
        .unwrap()
    }

    /// (original, replacement) of every mutant, in source order.
    fn rewrites(source: &str, family: &str) -> Vec<(String, String)> {
        let result = only(source, family);
        assert!(result.mutants.iter().all(|m| m.operator == family));
        result
            .mutants
            .into_iter()
            .map(|m| (m.original, m.replacement))
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn codes(source: &str, family: &str) -> Vec<String> {
        only(source, family)
            .mutants
            .into_iter()
            .map(|m| m.code.to_string())
            .collect()
    }

    #[test]
    fn regex_matches_stryker_level_one() {
        // Expectations generated from weapon-regex 2.0.6 through
        // @stryker-mutator/instrumenter 10.1.1 with `mutationLevels: [1]`.
        let cases: &[(&str, &str, &[&str])] = &[
            (
                r#"const r = /^abc$/;"#,
                r#"/^abc$/"#,
                &[r#"/^abc/"#, r#"/abc$/"#],
            ),
            (r#"const r = /\d+/;"#, r#"/\d+/"#, &[r#"/\D+/"#, r#"/\d/"#]),
            (
                r#"const r = /[a-z]+/;"#,
                r#"/[a-z]+/"#,
                &[r#"/[^a-z]+/"#, r#"/[a-z]/"#],
            ),
            (r#"const r = /[^abc]/;"#, r#"/[^abc]/"#, &[r#"/[abc]/"#]),
            (r#"const r = /a*?/;"#, r#"/a*?/"#, &[r#"/a/"#]),
            (
                r#"const r = /(?=a)(?!b)/;"#,
                r#"/(?=a)(?!b)/"#,
                &[r#"/(?!a)(?!b)/"#, r#"/(?=a)(?=b)/"#],
            ),
            (
                r#"const r = /(?<=a)b(?<!c)/;"#,
                r#"/(?<=a)b(?<!c)/"#,
                &[r#"/(?<!a)b(?<!c)/"#, r#"/(?<=a)b(?<=c)/"#],
            ),
            (
                r#"const r = /\w+\s*/;"#,
                r#"/\w+\s*/"#,
                &[r#"/\W+\s*/"#, r#"/\w+\S*/"#, r#"/\w+\s/"#, r#"/\w\s*/"#],
            ),
            (
                r#"const r = /[a\d]+/;"#,
                r#"/[a\d]+/"#,
                &[r#"/[^a\d]+/"#, r#"/[a\D]+/"#, r#"/[a\d]/"#],
            ),
            (
                r#"const r = /\p{L}+/u;"#,
                r#"/\p{L}+/u"#,
                &[r#"/\P{L}+/u"#, r#"/\p{L}/u"#],
            ),
            (
                r#"const r = /[^\p{L}]+/u;"#,
                r#"/[^\p{L}]+/u"#,
                &[r#"/[\p{L}]+/u"#, r#"/[^\P{L}]+/u"#, r#"/[^\p{L}]/u"#],
            ),
            (
                r#"const r = /\D\W\S/;"#,
                r#"/\D\W\S/"#,
                &[r#"/\D\W\s/"#, r#"/\D\w\S/"#, r#"/\d\W\S/"#],
            ),
            (r#"const r = /a{2,4}?/;"#, r#"/a{2,4}?/"#, &[r#"/a/"#]),
            (
                r#"const r = /^(?:a|b)+$/i;"#,
                r#"/^(?:a|b)+$/i"#,
                &[r#"/(?:a|b)+$/i"#, r#"/^(?:a|b)$/i"#, r#"/^(?:a|b)+/i"#],
            ),
            (
                r#"const r = new RegExp("\\d+");"#,
                r#""\\d+""#,
                &[r#""\\D+""#, r#""\\d""#],
            ),
            (
                r#"const r = new RegExp("^a$", "g");"#,
                r#""^a$""#,
                &[r#""^a""#, r#""a$""#],
            ),
            (
                r#"const r = new RegExp("\\p{L}+", "u");"#,
                r#""\\p{L}+""#,
                &[r#""\\P{L}+""#, r#""\\p{L}""#],
            ),
            (
                r#"const r = new RegExp("(?<=a)b");"#,
                r#""(?<=a)b""#,
                &[r#""(?<!a)b""#],
            ),
            (r#"const r = /\v/;"#, r#"/\v/"#, &[r#"/\V/"#]),
            (r#"const r = /\v+/;"#, r#"/\v+/"#, &[r#"/\v/"#, r#"/\V+/"#]),
            // Control escapes parse under `u` and `v` as they do without a flag.
            (r#"const r = /\r?\n/u;"#, r#"/\r?\n/u"#, &[r#"/\r\n/u"#]),
            (
                r#"const r = /^\t+$/v;"#,
                r#"/^\t+$/v"#,
                &[r#"/\t+$/v"#, r#"/^\t+/v"#, r#"/^\t$/v"#],
            ),
            (
                r#"const r = /x(?=\f)/u;"#,
                r#"/x(?=\f)/u"#,
                &[r#"/x(?!\f)/u"#],
            ),
            (
                r#"const r = new RegExp("^a\\n", "u");"#,
                r#""^a\\n""#,
                &[r#""a\\n""#],
            ),
            (r#"const r = /^/;"#, r#"/^/"#, &[]),
            (r#"const r = /$/;"#, r#"/$/"#, &[]),
            (r#"const r = /^|a/;"#, r#"/^|a/"#, &[r#"/a/"#]),
            (r#"const r = /a|^/;"#, r#"/a|^/"#, &[r#"/a/"#]),
            (r#"const r = /(^|a)/;"#, r#"/(^|a)/"#, &[r#"/(a)/"#]),
            (r#"const r = /(a|^)/;"#, r#"/(a|^)/"#, &[r#"/(a)/"#]),
            (r#"const r = /^||a/;"#, r#"/^||a/"#, &[r#"/|a/"#]),
            (r#"const r = /a||^/;"#, r#"/a||^/"#, &[r#"/a|/"#]),
            (r#"const r = /^^/;"#, r#"/^^/"#, &[r#"/^/"#, r#"/^/"#]),
            (
                r#"const r = /^|^|a/;"#,
                r#"/^|^|a/"#,
                &[r#"/^|a/"#, r#"/^|a/"#],
            ),
            (r#"const r = /(a|^|b)/;"#, r#"/(a|^|b)/"#, &[r#"/(a|b)/"#]),
            (
                r#"const r = /(^|a|^)/;"#,
                r#"/(^|a|^)/"#,
                &[r#"/(a|^)/"#, r#"/(^|a)/"#],
            ),
            (r#"const r = /(^|)/;"#, r#"/(^|)/"#, &[r#"/()/"#]),
            (r#"const r = /(^|a|)/;"#, r#"/(^|a|)/"#, &[r#"/(a|)/"#]),
            (r#"const r = /[\c]/;"#, r#"/[\c]/"#, &[r#"/[^\c]/"#]),
            (r#"const r = new RegExp("^", "");"#, r#""^""#, &[]),
            (
                r#"const r = new RegExp("a{2147483648}");"#,
                r#""a{2147483648}""#,
                &[],
            ),
            (
                r#"const r = /a{2147483647}/;"#,
                r#"/a{2147483647}/"#,
                &[r#"/a/"#],
            ),
            (
                r#"const r = /(?<name>a)\k<name>/;"#,
                r#"/(?<name>a)\k<name>/"#,
                &[],
            ),
            (r#"const r = new RegExp("a{2,1}");"#, r#""a{2,1}""#, &[]),
            (r#"const r = new RegExp("(?i:a)");"#, r#""(?i:a)""#, &[]),
            (r#"const r = /[^]]/;"#, r#"/[^]]/"#, &[r#"/[]]/"#]),
            (r#"const r = /[]]/;"#, r#"/[]]/"#, &[r#"/[^]]/"#]),
            (r#"const r = /(?:)/;"#, r#"/(?:)/"#, &[]),
            (
                r#"const r = /[[a][b]]/v;"#,
                r#"/[[a][b]]/v"#,
                &[r#"/[[a][^b]]/v"#, r#"/[^[a][b]]/v"#],
            ),
            (r#"const r = /a{2,3/;"#, r#"/a{2,3/"#, &[]),
        ];
        for &(source, original, replacements) in cases {
            let mut expected: Vec<(String, String)> = replacements
                .iter()
                .map(|replacement| (original.to_string(), replacement.to_string()))
                .collect();
            expected.sort();
            let mut actual = rewrites(source, REGEX);
            actual.sort();
            assert_eq!(actual, expected, "{source}");
        }
    }

    #[test]
    fn a_regex_mutant_is_always_a_valid_literal() {
        let replacements = |source: &str| -> Vec<String> {
            let mut found: Vec<_> = rewrites(source, REGEX).into_iter().map(|r| r.1).collect();
            found.sort();
            found
        };
        // Each is an early error, which would stop the whole file from loading.
        assert!(replacements(r"const r = /\v/u;").is_empty());
        assert!(replacements(r"const r = /\p{RGI_Emoji}/v;").is_empty());
        assert!(replacements(r"const r = /[\p{RGI_Emoji}]/v;").is_empty());
        let excluded = only(r"const r = /\v/u;", REGEX).diagnostics;
        assert!(
            excluded.iter().any(|d| d.contains(r"/\V/u")),
            "{excluded:?}"
        );
        // The same edits stay where they are valid.
        assert_eq!(replacements(r"const r = /\v/;"), [r"/\V/"]);
        assert_eq!(
            replacements(r"const r = /\p{Letter}/v;"),
            [r"/\P{Letter}/v"]
        );
        // An empty literal would be a comment.
        for source in ["f(/^|/);", "f(/|^/);", "f(/$|/);", "f(/|$/);"] {
            assert_eq!(replacements(source), ["/(?:)/"], "{source}");
        }
    }

    #[test]
    fn a_regexp_constructor_mutant_never_throws_for_its_syntax() {
        let replacements = |source: &str| -> Vec<String> {
            let mut found: Vec<_> = rewrites(source, REGEX).into_iter().map(|r| r.1).collect();
            found.sort();
            found
        };
        let source = r#"new RegExp("^\\v\\n", "u");"#;
        assert_eq!(replacements(source), [r#""\\v\\n""#]);
        let excluded = only(source, REGEX).diagnostics;
        assert!(
            excluded
                .iter()
                .any(|d| d.contains(r#"new RegExp("^\\V\\n") with flags "u""#)),
            "{excluded:?}"
        );
        assert!(replacements(r#"new RegExp("\\p{RGI_Emoji}", "v");"#).is_empty());
        // Valid without the flag, and not judged when the flags are unknown.
        assert_eq!(replacements(r#"new RegExp("\\v");"#), [r#""\\V""#]);
        assert_eq!(replacements(r#"new RegExp("\\v", flags);"#), [r#""\\V""#]);
        // A string may hold what a literal cannot, and may become empty.
        assert_eq!(replacements(r#"new RegExp("/+");"#), [r#""/""#]);
        assert_eq!(replacements(r#"new RegExp("\n+");"#), [r#""\n""#]);
        assert_eq!(replacements(r#"new RegExp("^|");"#), [r#""""#]);
    }

    #[test]
    fn a_regexp_string_with_a_lone_surrogate_is_left_alone() {
        assert!(rewrites(r#"new RegExp("\ud800+");"#, REGEX).is_empty());
        let excluded = only(r#"new RegExp("\ud800+");"#, REGEX).diagnostics;
        assert!(excluded.iter().any(|d| d.contains("lone surrogate")));
        assert!(!rewrites(r#"new RegExp("\ud83d\ude00+");"#, REGEX).is_empty());
    }

    #[test]
    fn repeated_regex_edits_have_their_own_ids() {
        let source = "export const r = /^^/;";
        let generated = only(source, REGEX);
        let ids: Vec<_> = generated.mutants.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        // Both can be switched on.
        let switched =
            super::generate_switched("a.ts", Path::new("a.ts"), source, &select(&[REGEX])).unwrap();
        for mutant in &switched.mutants {
            assert!(mutant.code.contains(&mutant.id), "{}", mutant.code);
        }
    }

    #[test]
    fn every_family_is_known_to_core_and_generates_something() {
        assert_eq!(
            oximut_core::MUTATOR_FAMILIES.to_vec(),
            ALL_FAMILIES.to_vec()
        );
        let source = "let a = 1; a += 1; a++; const b = -a + 1; const c = true && a === b < a; const s = 'x', l = [1], o = { k: 1 }, u = o?.k, m = s.trim(), f = () => 1, r = /^a/; if (a) { a = 2; }";
        let all = super::generate("a.ts", Path::new("a.ts"), source, &Families::new()).unwrap();
        for family in ALL_FAMILIES {
            assert!(
                all.mutants.iter().any(|m| m.operator == family),
                "{family} produced nothing"
            );
        }
        assert!(
            all.mutants
                .iter()
                .all(|m| oximut_core::MUTATOR_FAMILIES.contains(&m.operator.as_str()))
        );
    }

    #[test]
    fn selecting_families_generates_exactly_their_mutants() {
        let source = "let a = 1; a += 1; a++; const b = -a; const c = true && !a === b < a;";
        let everything = super::generate(
            "src/a.ts",
            Path::new("/project/src/a.ts"),
            source,
            &Families::new(),
        )
        .unwrap()
        .mutants;
        let mut union = 0;
        for family in ALL_FAMILIES {
            let chosen = only(source, family).mutants;
            let expected: Vec<_> = everything.iter().filter(|m| m.operator == family).collect();
            assert_eq!(
                chosen.iter().map(|m| &m.id).collect::<Vec<_>>(),
                expected.iter().map(|m| &m.id).collect::<Vec<_>>(),
                "{family}"
            );
            union += chosen.len();
        }
        assert_eq!(union, everything.len());
        let two =
            super::generate("a.ts", Path::new("a.ts"), source, &select(&[UPDATE, UNARY])).unwrap();
        assert_eq!(
            two.mutants
                .iter()
                .map(|m| m.operator.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            [UNARY, UPDATE].into()
        );
    }

    #[test]
    fn equality_operator_flips_equality_and_adds_the_other_half_of_each_comparison() {
        assert_eq!(
            rewrites(
                "a === b; a !== b; a == b; a != b; a < b; a <= b; a > b; a >= b;",
                EQUALITY
            ),
            pairs(&[
                ("===", "!=="),
                ("!==", "==="),
                ("==", "!="),
                ("!=", "=="),
                ("<", ">="),
                ("<=", ">"),
                (">", "<="),
                (">=", "<"),
            ])
        );
        assert_eq!(
            codes("const x = a === b;", EQUALITY),
            ["const x = a !== b;"]
        );
        // Not equality: relational and arithmetic operators outside the table.
        assert!(
            rewrites(
                "a in b; a instanceof B; a % b; a ** b; a | b; a << b;",
                EQUALITY
            )
            .is_empty()
        );
    }

    #[test]
    fn comparisons_split_between_boundary_and_equality_without_overlap() {
        let source = "a < b; a <= b; a > b; a >= b;";
        let both = super::generate(
            "a.ts",
            Path::new("a.ts"),
            source,
            &select(&[COMPARISON, EQUALITY]),
        )
        .unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for m in &both.mutants {
            assert!(
                seen.insert((m.location.start.offset, m.replacement.clone())),
                "duplicate edit {} -> {}",
                m.original,
                m.replacement
            );
            assert_ne!(m.code.as_ref(), source);
        }
        assert_eq!(both.mutants.len(), 8);
        let ids: std::collections::BTreeSet<_> = both.mutants.iter().map(|m| &m.id).collect();
        assert_eq!(ids.len(), 8);
        let codes: std::collections::BTreeSet<_> = both.mutants.iter().map(|m| &m.code).collect();
        assert_eq!(codes.len(), 8);
    }

    #[test]
    fn logical_operator_swaps_and_or_and_turns_coalescing_into_and() {
        assert_eq!(
            rewrites("a && b; a || b; a ?? b;", LOGICAL),
            pairs(&[("&&", "||"), ("||", "&&"), ("??", "&&")])
        );
        assert_eq!(
            codes("x = (a ?? b) || c && d;", LOGICAL),
            [
                "x = (a && b) || c && d;",
                "x = (a ?? b) && c && d;",
                "x = (a ?? b) || c || d;"
            ]
        );
    }

    #[test]
    fn a_swapped_logical_operator_regroups_nothing_around_it() {
        // Swapping one `&&` of a chain must not turn `a && b && c` into the
        // differently grouped `a || b && c`: that is another program.
        assert_eq!(
            codes("x = a && b && c;", LOGICAL),
            ["x = (a || b) && c;", "x = a && b || c;"]
        );
        assert_eq!(
            codes("x = a || b || c;", LOGICAL),
            ["x = a && b || c;", "x = (a || b) && c;"]
        );
        assert_eq!(
            codes("x = a ?? b ?? c;", LOGICAL),
            ["x = (a && b) ?? c;", "x = (a ?? b) && c;"]
        );
        // The deepest operand of a longer chain, without spaces to hide behind.
        assert_eq!(
            codes("x = a&&b&&c&&d;", LOGICAL),
            ["x = (a||b)&&c&&d;", "x = (a&&b||c)&&d;", "x = a&&b&&c||d;"]
        );
        // Mixed levels: only the operand the new operator out-binds is wrapped.
        assert_eq!(
            codes("x = a || b && c;", LOGICAL),
            ["x = a && b && c;", "x = a || b || c;"]
        );
    }

    #[test]
    fn a_wrapped_logical_mutant_keeps_a_source_map_for_every_byte() {
        let source = "x = a && b && c;";
        let mutant = &only(source, LOGICAL).mutants[0];
        assert_eq!(mutant.code.as_ref(), "x = (a || b) && c;");
        let mappings = mutant.map["mappings"].as_str().unwrap();
        assert_eq!(
            mappings,
            "AAAA,CAAC,CAAC,CAAC,CAAC,EAAC,CAAC,EAAE,CAAC,CAAC,EAAC,CAAC,CAAC,CAAC,CAAC"
        );
    }

    #[test]
    fn unary_operator_flips_signs_and_removes_bitwise_and_logical_not() {
        assert_eq!(
            rewrites("-a; +a; ~a; !a; typeof a; void a; delete o.a;", UNARY),
            pairs(&[("-", "+"), ("+", "-"), ("~", ""), ("!", "")])
        );
        assert_eq!(
            codes("if (!ready && -x < 0) {}", UNARY),
            ["if (ready && -x < 0) {}", "if (!ready && +x < 0) {}"]
        );
        // Negative literals are unary expressions too.
        assert_eq!(codes("const n = -1;", UNARY), ["const n = +1;"]);
        // Negation removal belongs to unary-operator, not boolean-literal.
        assert!(rewrites("const c = !a;", BOOLEAN).is_empty());
    }

    #[test]
    fn update_operator_swaps_increment_and_decrement_in_both_positions() {
        assert_eq!(
            rewrites("a++; a--; ++a; --a; o.n++; arr[i]--;", UPDATE),
            pairs(&[
                ("++", "--"),
                ("--", "++"),
                ("++", "--"),
                ("--", "++"),
                ("++", "--"),
                ("--", "++"),
            ])
        );
        assert_eq!(
            codes("for (let i = 0; i < n; i++) {}", UPDATE),
            ["for (let i = 0; i < n; i--) {}"]
        );
        assert_eq!(codes("++count;", UPDATE), ["--count;"]);
    }

    #[test]
    fn assignment_operator_follows_the_strykerjs_table() {
        let table = [
            ("+=", "-="),
            ("-=", "+="),
            ("*=", "/="),
            ("/=", "*="),
            ("%=", "*="),
            ("<<=", ">>="),
            (">>=", "<<="),
            ("&=", "|="),
            ("|=", "&="),
            ("&&=", "||="),
            ("||=", "&&="),
            ("??=", "&&="),
        ];
        let source: String = table.iter().map(|(op, _)| format!("a {op} b; ")).collect();
        assert_eq!(rewrites(&source, ASSIGNMENT), pairs(&table));
        // Plain assignment and the operators StrykerJS leaves alone.
        assert!(rewrites("a = b; a **= b; a >>>= b; a ^= b; let c = 1;", ASSIGNMENT).is_empty());
        assert_eq!(
            codes("total += item.price;", ASSIGNMENT),
            ["total -= item.price;"]
        );
    }

    #[test]
    fn operator_tokens_are_located_between_operands_not_in_comments() {
        let cases = [
            (
                EQUALITY,
                "a /* === */ === /* !== */ b; // ===",
                "a /* === */ !== /* !== */ b; // ===",
            ),
            (
                LOGICAL,
                "a /* || */ && /* ?? */ b;",
                "a /* || */ || /* ?? */ b;",
            ),
            (UNARY, "- /* + */ a;", "+ /* + */ a;"),
            (UNARY, "! /* ! */ a;", " /* ! */ a;"),
            (UNARY, "~/* ~ */a;", "/* ~ */a;"),
            (UPDATE, "a /* -- */ ++;", "a /* -- */ --;"),
            (UPDATE, "++ /* ++ */ a;", "-- /* ++ */ a;"),
            (
                ASSIGNMENT,
                "a /* -= */ += /* += */ b;",
                "a /* -= */ -= /* += */ b;",
            ),
            (ASSIGNMENT, "a // +=\n += b;", "a // +=\n -= b;"),
        ];
        for (family, source, expected) in cases {
            assert_eq!(codes(source, family), [expected], "{source}");
        }
        // Operator-looking text only in comments: nothing to find, nothing to mutate.
        assert!(only("a /* && */ ;", LOGICAL).mutants.is_empty());
    }

    #[test]
    fn parenthesized_operands_and_typescript_wrappers_are_handled() {
        assert_eq!(codes("(a)++;", UPDATE), ["(a)--;"]);
        assert_eq!(codes("(a as number)++;", UPDATE), ["(a as number)--;"]);
        assert_eq!(codes("a!++;", UPDATE), ["a!--;"]);
        assert_eq!(
            codes("(a as T) === (b satisfies U);", EQUALITY),
            ["(a as T) !== (b satisfies U);"]
        );
        assert_eq!(codes("o!.n ??= 1;", ASSIGNMENT), ["o!.n &&= 1;"]);
        assert_eq!(codes("(a) += (1);", ASSIGNMENT), ["(a) -= (1);"]);
        assert_eq!(codes("++(a);", UPDATE), ["--(a);"]);
        assert_eq!(codes("((a))++;", UPDATE), ["((a))--;"]);
    }

    #[test]
    fn edits_that_yield_the_same_file_produce_one_mutant() {
        // Removing either `!` of `!!x` (or `~` of `~~x`) leaves the same program.
        let result = only("if (!!ready) {} const m = ~~n;", UNARY);
        assert_eq!(
            result
                .mutants
                .iter()
                .map(|m| m.code.as_ref())
                .collect::<Vec<_>>(),
            [
                "if (!ready) {} const m = ~~n;",
                "if (!!ready) {} const m = ~n;"
            ]
        );
        assert!(result.diagnostics.iter().any(|d| d.contains("identical")));
        // Distinct edits of nested signs stay distinct.
        assert_eq!(codes("x = - -y;", UNARY), ["x = + -y;", "x = - +y;"]);
        // Mutants of the older families are never merged.
        let both = super::generate("a.ts", Path::new("a.ts"), "a + b; a + b;", &legacy()).unwrap();
        assert_eq!(both.mutants.len(), 2);
    }

    #[test]
    fn prefix_replacements_never_fuse_with_the_preceding_token() {
        for (family, source) in [
            (UNARY, "x = a-+b;"),
            (UNARY, "x = a+-b;"),
            (UNARY, "x = typeof!a;"),
            (UNARY, "x = typeof~a;"),
            (UPDATE, "x = a-++b;"),
            (UPDATE, "x = a+--b;"),
        ] {
            let result = only(source, family);
            assert!(result.mutants.is_empty(), "{source}");
            assert!(
                result.diagnostics.iter().any(|d| d.contains("fuse")),
                "{source}: {:?}",
                result.diagnostics
            );
        }
        assert_eq!(codes("x = a - +b;", UNARY), ["x = a - -b;"]);
        assert_eq!(codes("x = typeof !a;", UNARY), ["x = typeof a;"]);
        assert_eq!(codes("x = a - ++b;", UPDATE), ["x = a - --b;"]);
        // A replacement that is not a valid program never reaches a test run.
        let result = only("!function () { return 1; }();", UNARY);
        assert!(result.mutants.is_empty());
        assert!(
            result
                .diagnostics
                .iter()
                .any(|d| d.contains("not valid syntax"))
        );
    }

    #[test]
    fn operator_families_skip_types_ambient_code_enums_and_decorators() {
        let source = "type A = -1 | typeof x; interface I { a: -1; [k: string]: 1 }; \
            declare const d: -1; declare let u: number; declare function f(a: -1): void; \
            enum E { X = -1, Y = !1 ? 1 : 2, Z = 1 === 1 ? 1 : 2 }; \
            namespace N { export const n = -1; export let m = 0; m++; } \
            abstract class B { abstract [x === y](): void; abstract p: number; declare q: number; } \
            @dec(a && b) class C { @dec(-a) m() {} } \
            const real: -1 = -1;";
        for family in [UNARY, UPDATE, EQUALITY, LOGICAL, ASSIGNMENT] {
            let result = only(source, family);
            let expected = usize::from(family == UNARY);
            assert_eq!(
                result.mutants.len(),
                expected,
                "{family}: {:?}",
                result.mutants.iter().map(|m| &m.code).collect::<Vec<_>>()
            );
            if family == UNARY {
                assert!(result.mutants[0].code.ends_with("const real: -1 = +1;"));
            }
        }
        // Declaration files hold only types.
        assert!(
            super::generate(
                "a.d.ts",
                Path::new("a.d.ts"),
                "declare const x: -1;",
                &Families::new()
            )
            .unwrap()
            .mutants
            .is_empty()
        );
    }

    #[test]
    fn operator_families_classify_load_time_like_the_older_ones() {
        let load = |source: &str, family: &str| -> Vec<bool> {
            only(source, family)
                .mutants
                .iter()
                .map(|m| m.load_time)
                .collect()
        };
        assert_eq!(
            load(
                "let n = 0; n++; function f() { n++; } const g = () => n--;",
                UPDATE
            ),
            [true, false, false]
        );
        assert_eq!(
            load(
                "let n = 0; n += 1; const f = function () { n *= 2; }; class K { m() { n -= 1; } x = n ||= 1; }",
                ASSIGNMENT
            ),
            [true, false, false, true]
        );
        assert_eq!(
            load(
                "const a = x && y; function f() { return x ?? y; } [1].map(() => x || y);",
                LOGICAL
            ),
            [true, false, true]
        );
        assert_eq!(
            load(
                "const a = -x; const f = () => !x; (function () { return +x; })();",
                UNARY
            ),
            [true, false, true]
        );
        assert_eq!(
            load(
                "if (a === b) {} function f(p = a != b) { return a < b; }",
                EQUALITY
            ),
            [true, false, false]
        );
    }

    #[test]
    fn identities_of_the_first_three_families_do_not_depend_on_the_newer_ones() {
        let source = "export function f(a: number, b: number) {\n  let n = 0;\n  n += a;\n  n++;\n  if (!(a < b) && a === b || a >= b) { return -a + b * 2; }\n  return true;\n}\n";
        let path = Path::new("/project/src/a.ts");
        let legacy_only = super::generate("src/a.ts", path, source, &legacy()).unwrap();
        let everything = super::generate("src/a.ts", path, source, &Families::new()).unwrap();
        let in_all: Vec<_> = everything
            .mutants
            .iter()
            .filter(|m| legacy().contains(&m.operator))
            .collect();
        assert_eq!(legacy_only.mutants.len(), in_all.len());
        assert!(legacy_only.mutants.len() >= 5);
        for (alone, within) in legacy_only.mutants.iter().zip(in_all) {
            assert_eq!(alone.id, within.id);
            assert_eq!(alone.code, within.code);
            assert_eq!(alone.location.start.offset, within.location.start.offset);
        }
        assert!(everything.mutants.len() > legacy_only.mutants.len());
        // Identities recorded from the generator before the operator families
        // existed (`oximut --list` of 1.0.0-rc.3): reports, caches and the parity
        // corpus key on them, so they must never move.
        let recorded = [
            (
                "a06a34022ad0b5792692dbfd55308a04dad43b259550df17f8bf1f59efa1e2f5",
                COMPARISON,
                "<",
                "<=",
            ),
            (
                "e992f85d3dda554d624479074b08dbc7ac7cdc1556f963de06f49b534ce39212",
                COMPARISON,
                ">=",
                ">",
            ),
            (
                "b5bf3893b55f74fa705ac0c877f4b6769d5cb48d8e14faf0d71540a5d8d33d03",
                ARITHMETIC,
                "+",
                "-",
            ),
            (
                "7c0af8a5b501731a1f46e6a0e191789f5b7a558e00ba59e4a4452d6ecd67b47d",
                ARITHMETIC,
                "*",
                "/",
            ),
            (
                "7a009c772371bf0c78325715054d30aa0fe0556863b70cf23685abc56557384b",
                BOOLEAN,
                "true",
                "false",
            ),
            (
                "b53db46e5b288b7fb91f4f835a713a97364150476b7425814ea3f2915ff3b618",
                ASSIGNMENT,
                "+=",
                "-=",
            ),
            (
                "4429d3aced5825a2b5e7d1a6498903dc66d91d556534301dabcbf63dacc561b1",
                UPDATE,
                "++",
                "--",
            ),
            (
                "52bc52ab5fcd8cfe2bf8afa4be2097d926fcfe44516470cd240f47aef365e7e2",
                UNARY,
                "!",
                "",
            ),
            (
                "7b33b8c106b0775b4515a9db0709b47d7a9a3b94eeef0bf79813e8cfecf9a342",
                EQUALITY,
                "<",
                ">=",
            ),
            (
                "2e3d282f115e42476580f4ac1d512fddfccd7ef05f18375a60db5b4862d1e241",
                LOGICAL,
                "&&",
                "||",
            ),
            (
                "d0b4fa848ee36213fa57af69131e79084341fae21819a2684ebf2acf26866e65",
                EQUALITY,
                "===",
                "!==",
            ),
            (
                "458004120d1545636c2f5246660eba592f7ae0dd533816f197914b74810e0fd3",
                LOGICAL,
                "||",
                "&&",
            ),
            (
                "156ff40bfbe25be2dc992be66f919dc06ab4fe64674e4a8d9f956ad4476c1b4e",
                EQUALITY,
                ">=",
                "<",
            ),
            (
                "1216081ba559fa29b859943d4ae40311ebc44087fa8e8198f2ba4f1a5e384087",
                UNARY,
                "-",
                "+",
            ),
        ];
        let operators = select(&[ASSIGNMENT, EQUALITY, LOGICAL, UNARY, UPDATE]);
        for selection in [legacy(), operators, Families::new()] {
            let generated = super::generate("src/a.ts", path, source, &selection).unwrap();
            for (id, family, original, replacement) in recorded {
                if !selection.is_empty() && !selection.contains(family) {
                    continue;
                }
                let found = generated.mutants.iter().find(|m| m.id == id);
                let found = found.unwrap_or_else(|| panic!("{family} {original} lost its id"));
                assert_eq!(
                    (
                        found.operator.as_str(),
                        found.original.as_str(),
                        found.replacement.as_str()
                    ),
                    (family, original, replacement)
                );
            }
        }
    }

    #[test]
    fn same_span_alternatives_switch_and_probe_like_their_static_mutants() {
        // `<` has a boundary and an equality rewrite on one token; `a < b ? x : y`
        // nests more of them, `n++`/`!n` sit inside other expressions.
        let source = r#"
let calls = [];
const value = n => { calls.push(n); return n; };
let n = value(1);
const a = value(2) < value(3) ? value(4) >= value(4) : value(5) !== value(6);
let m = 5; m += value(2); m++; --m;
const b = (!n && value(7)) || (value(0) ?? value(8));
const c = -value(9) + +value(3), t = true;
console.log(JSON.stringify([a, b, c, t, m, n, calls]));
"#;
        let path = Path::new("/project/src/a.ts");
        let all = Families::new();
        let fresh = super::generate("src/a.ts", path, source, &all).unwrap();
        let shared = super::generate_switched("src/a.ts", path, source, &all).unwrap();
        assert_eq!(fresh.mutants.len(), shared.mutants.len());
        assert!(fresh.mutants.len() >= 15, "{}", fresh.mutants.len());
        for family in [
            ARITHMETIC, ASSIGNMENT, BOOLEAN, COMPARISON, EQUALITY, LOGICAL, UNARY, UPDATE,
        ] {
            assert!(
                fresh.mutants.iter().any(|m| m.operator == family),
                "{family}"
            );
        }
        assert_eq!(execute(source, ""), execute(&shared.mutants[0].code, ""));
        for (static_mutant, switched) in fresh.mutants.iter().zip(&shared.mutants) {
            assert_eq!(static_mutant.id, switched.id);
            assert_eq!(
                execute(&static_mutant.code, ""),
                execute(&switched.code, &switched.id),
                "{} {} -> {}",
                static_mutant.operator,
                static_mutant.original,
                static_mutant.replacement
            );
        }
        // Probes observe every mutant exactly once per module, in the same order
        // whether embedded in the switched module or generated on their own.
        let (generated, coverage) =
            super::generate_switched_probed("src/a.ts", path, source, &all).unwrap();
        let coverage = coverage.unwrap();
        let probe_only = super::generate_probes("src/a.ts", path, source, &all).unwrap();
        for mutant in &generated.mutants {
            assert_eq!(probe_only.code.matches(&mutant.id).count(), 1);
            assert_eq!(coverage.code.matches(&mutant.id).count(), 1);
        }
        assert_eq!(execute(&coverage.code, ""), execute(source, ""));
        let record = |code: &str| {
            execute(
                &format!(
                    "const hits = []; globalThis.__oximut_m3_hit__ = id => {{ hits.push(id); }}; {code}\nprocess.on('exit', () => console.log(JSON.stringify(hits)));"
                ),
                "",
            )
        };
        assert_eq!(record(&coverage.code), record(&probe_only.code));
        for (static_mutant, switched) in fresh.mutants.iter().zip(&generated.mutants) {
            assert_eq!(
                execute(&static_mutant.code, ""),
                execute(&switched.code, &switched.id)
            );
        }
    }

    #[test]
    fn every_switch_counts_the_hits_of_the_active_mutant_only() {
        let source = "const f = n => n < 3 ? n + 1 : f(n - 1);\nconsole.log(f(1), f(5));";
        let path = Path::new("/project/src/a.js");
        let shared = super::generate_switched("src/a.js", path, source, &Families::new()).unwrap();
        let code = shared.mutants[0].code.to_string();
        let count = |id: &str| {
            let output = execute(
                &format!(
                    "let hits = 0; globalThis.__oximut_active__hit = () => {{ hits++; }}; {code}\nconsole.log(hits);"
                ),
                id,
            );
            output
                .trim()
                .lines()
                .last()
                .unwrap()
                .parse::<usize>()
                .unwrap()
        };
        assert_eq!(count(""), 0);
        // `n + 1` is evaluated once per call from outside, outside any loop.
        let sum = shared.mutants.iter().find(|m| m.original == "+").unwrap();
        assert_eq!(count(&sum.id), 2);
    }

    #[test]
    fn a_switch_works_before_its_module_body_has_run() {
        // An import cycle calls into a module whose body has not run: only hoisted
        // functions exist then.
        let source = "globalThis.early?.(f);\nexport function f() { return 5 + 2; }\nexport const last = 1 // no newline";
        let shared = generate_switched("a.js", Path::new("/p/a.js"), source).unwrap();
        let early = "globalThis.early = f => console.log(f());\n";
        let code = format!("{early}{}", shared.mutants[0].code);
        assert_eq!(execute(&code, ""), "7\n");
        assert_eq!(execute(&code, &shared.mutants[0].id), "3\n");
        // No line of the source moves.
        for (number, line) in source.lines().enumerate() {
            let switched = shared.mutants[0].code.lines().nth(number).unwrap();
            assert_eq!(&switched[..6], &line[..6]);
        }
    }

    #[test]
    fn a_source_that_names_a_helper_is_not_switched() {
        for name in [SWITCH, PROBE, IDS] {
            let source = format!("export const {name} = 1 + 2;");
            let result = generate_switched("a.js", Path::new("/p/a.js"), &source).unwrap();
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.contains("switching fallback"))
            );
            assert_eq!(result.mutants[0].code.as_ref(), source.replace('+', "-"));
        }
    }

    #[test]
    fn a_file_without_selected_mutants_has_an_identity_resident_module() {
        let source = "export const f = (a: number) => (a < 1 ? 1 : 2);\n// é\n";
        let path = Path::new("/project/src/a.ts");
        let module = identity_module(path, source);
        assert_eq!(module.id, "__oximut_resident__");
        assert_eq!(module.code.as_ref(), source);
        assert_eq!(module.file, path.to_string_lossy());
        assert_eq!(module.map["sourcesContent"][0], source);
        assert_eq!(module.map["version"], 3);
        assert!(
            super::generate("a.ts", path, source, &select(&[ARITHMETIC]))
                .unwrap()
                .mutants
                .is_empty()
        );
    }

    #[test]
    fn a_selection_shapes_the_shared_module() {
        let source = "export const f = (a: number, b: number) => (a < b ? -a : !b);";
        let path = Path::new("/project/src/a.ts");
        let all = super::generate_switched("a.ts", path, source, &Families::new()).unwrap();
        let comparison =
            super::generate_switched("a.ts", path, source, &select(&[COMPARISON])).unwrap();
        assert_eq!(comparison.mutants.len(), 1);
        assert!(all.mutants.len() > 1);
        // The unselected families leave no switch behind.
        assert_eq!(comparison.mutants[0].code.matches("(__oxs(").count(), 1);
        // A switch inside another's branch is repeated, so there can be more than mutants.
        assert!(all.mutants[0].code.matches("(__oxs(").count() >= all.mutants.len());
    }

    // ---- structural families (wave B) ----

    fn diagnostics(source: &str, family: &str) -> Vec<String> {
        only(source, family).diagnostics
    }

    fn typed(source: &str, family: &str) -> Generated {
        super::generate(
            "src/a.ts",
            Path::new("/project/src/a.ts"),
            source,
            &select(&[family]),
        )
        .unwrap()
    }

    #[test]
    fn string_literal_empties_strings_and_templates_and_leaves_names_alone() {
        let source = r#""use strict";
import a from "m"; import type { T } from "t"; export * from "n"; export { a as "b" };
const o = { "k": "v", ["c"]: 1, [`d`]: 2, m() { "inner"; } };
f("x", ''); require("r"); import("i"); import(`j`); Symbol("s");
const t = `a${"b"}`, e = ``, u = tag`q${"w"}`;
class C { "m"() {} p = "pv"; static { "block"; } }
export default "d";
"#;
        assert_eq!(
            rewrites(source, STRING),
            pairs(&[
                ("\"v\"", "\"\""),
                ("\"x\"", "\"\""),
                ("''", "\"Oximut was here!\""),
                ("`a${\"b\"}`", "``"),
                ("\"b\"", "\"\""),
                ("``", "`Oximut was here!`"),
                ("\"w\"", "\"\""),
                ("\"pv\"", "\"\""),
            ])
        );
        let first = &typed(source, STRING).mutants[0];
        assert!(first.code.contains(r#"{ "k": "", ["c"]: 1"#));
        assert!(first.load_time);
        // Types and ambient code carry no values.
        assert_eq!(
            rewrites(
                "type A = 'a'; interface I { k: 'b' } declare const c: 'c'; let d: 'x' | 'y' = 'x'; enum E { X = 'e' } namespace N { const n = 'n' }",
                STRING
            ),
            pairs(&[("'x'", "\"\"")])
        );
        // JSX attributes are not values, expressions in them are.
        assert_eq!(
            super::generate(
                "a.tsx",
                Path::new("/p/a.tsx"),
                "const x = <a b=\"c\" d={\"e\"}>f</a>;",
                &select(&[STRING])
            )
            .unwrap()
            .mutants
            .iter()
            .map(|m| m.original.as_str())
            .collect::<Vec<_>>(),
            ["\"e\""]
        );
    }

    #[test]
    fn array_declaration_empties_arrays_and_array_constructor_calls() {
        assert_eq!(
            rewrites(
                "const a = [1, 2], b = [], c = new Array(x, y), d = Array(), e = new Array(), f = new Array(z,), g = Array(/* c */);",
                ARRAY
            ),
            pairs(&[
                ("[1, 2]", "[]"),
                ("[]", "[\"Oximut was here\"]"),
                ("x, y", ""),
                ("", "[]"),
                ("", "[]"),
                ("z,", ""),
                ("", "[]"),
            ])
        );
        assert_eq!(
            codes("d = Array(); e = new Array(a, b);", ARRAY),
            [
                "d = Array([]); e = new Array(a, b);",
                "d = Array(); e = new Array();"
            ]
        );
        // Patterns, other callees, optional calls and bare `new Array` are not arrays to empty.
        assert!(
            only(
                "const [x] = y; [a, b] = c; foo.Array(1); Array?.(1); new Array; for (const [k] of m) {} class A { static x = Array.from(y); }",
                ARRAY
            )
            .mutants
            .is_empty()
        );
    }

    #[test]
    fn object_literal_empties_non_empty_objects_only() {
        assert_eq!(
            rewrites("x = { a: 1, ...b }; y = {}; z = [{ q: 1 }];", OBJECT),
            pairs(&[("{ a: 1, ...b }", "{}"), ("{ q: 1 }", "{}")])
        );
        assert_eq!(codes("f(() => ({ a }));", OBJECT), ["f(() => ({}));"]);
        // Patterns are not literals.
        assert!(
            only("const { a } = b; ({ c } = d); for ({ e } of f) {}", OBJECT)
                .mutants
                .is_empty()
        );
    }

    #[test]
    fn conditional_expression_follows_the_strykerjs_rules() {
        // `if` tests both ways, loop tests `false`, nothing else for a plain value.
        assert_eq!(
            rewrites(
                "if (a) {} while (b) {} do {} while (c); for (;d;) {}",
                CONDITIONAL
            ),
            pairs(&[
                ("a", "true"),
                ("a", "false"),
                ("b", "false"),
                ("c", "false"),
                ("d", "false"),
            ])
        );
        // A constant test is not rewritten to itself.
        assert_eq!(
            rewrites(
                "if (true) {} if (false) {} while (false) {} while (true) {}",
                CONDITIONAL
            ),
            pairs(&[("true", "false"), ("false", "true"), ("true", "false")])
        );
        // A test that is a comparison is one edit pair, not two.
        assert_eq!(
            rewrites("if (a > b) {} while (c === d) {}", CONDITIONAL),
            pairs(&[("a > b", "true"), ("a > b", "false"), ("c === d", "false")])
        );
        // Comparisons and logical expressions anywhere are constants too, but a
        // logical parent already makes one of the two outcomes.
        assert_eq!(
            rewrites(
                "x = a > b; y = a < b || c <= d; z = (e != f) && g;",
                CONDITIONAL
            ),
            pairs(&[
                ("a > b", "true"),
                ("a > b", "false"),
                ("a < b", "false"),
                ("a < b || c <= d", "true"),
                ("a < b || c <= d", "false"),
                ("c <= d", "false"),
                ("(e != f) && g", "true"),
                ("(e != f) && g", "false"),
                ("e != f", "true"),
            ])
        );
        // `??`, `in` and `instanceof` are not boolean operators; a ternary test only
        // is when it is a comparison, like StrykerJS.
        assert_eq!(
            rewrites(
                "x = a ?? b; y = a in b; z = a instanceof b; w = c ? 1 : 2;",
                CONDITIONAL
            ),
            vec![]
        );
        assert_eq!(
            rewrites("w = a >= 1 ? 1 : 2;", CONDITIONAL),
            pairs(&[("a >= 1", "true"), ("a >= 1", "false")])
        );
        assert_eq!(
            codes("if ((a > b)) {}", CONDITIONAL),
            ["if ((true)) {}", "if ((false)) {}"]
        );
    }

    #[test]
    fn conditional_expression_clears_switch_cases_that_do_something() {
        let source = "switch (x) { case 1: a(); break; case 2: case 3: b(); default: c(); }";
        assert_eq!(
            rewrites(source, CONDITIONAL),
            pairs(&[("a(); break;", ""), ("b();", ""), ("c();", "")])
        );
        assert_eq!(
            codes(source, CONDITIONAL)[0],
            "switch (x) { case 1:  case 2: case 3: b(); default: c(); }"
        );
        // Names a case declares belong to the whole switch; a block cannot keep them.
        let declares = "switch (x) { case 1: let y = 1; use(y); break; case 2: function g() {} }";
        assert!(only(declares, CONDITIONAL).mutants.is_empty());
        assert_eq!(
            diagnostics(declares, CONDITIONAL)
                .iter()
                .filter(|d| d.contains("declares names"))
                .count(),
            2
        );
    }

    #[test]
    fn block_statement_removes_statements_and_keeps_code_valid() {
        assert_eq!(
            rewrites(
                "function f() { a(); b(); } const g = () => { c(); }; const h = { m() { d(); } };",
                BLOCK
            ),
            pairs(&[("a(); b();", ""), ("c();", ""), ("d();", "")])
        );
        // Empty blocks, directive-only bodies, static blocks and expression arrows have none.
        assert!(
            only(
                "function f() {} function g() { 'use strict'; } const h = () => 1; class A { static { x(); } }",
                BLOCK
            )
            .mutants
            .is_empty()
        );
        // Directives stay, everything nested is its own mutant.
        assert_eq!(
            codes("function f() { 'use strict'; a(); }", BLOCK),
            ["function f() { 'use strict';  }"]
        );
        assert_eq!(
            rewrites("if (x) { if (y) { a(); } } else { b(); }", BLOCK),
            pairs(&[("if (y) { a(); }", ""), ("a();", ""), ("b();", "")])
        );
        assert_eq!(
            rewrites("try { a(); } catch (e) { b(); } finally { c(); }", BLOCK),
            pairs(&[("a();", ""), ("b();", ""), ("c();", "")])
        );
        // A derived constructor loses its `super()` call and would only throw.
        let derived = "class A extends B { constructor() { super(); a(); } m() { b(); } } class C { constructor() { d(); } }";
        assert_eq!(
            rewrites(derived, BLOCK),
            pairs(&[("b();", ""), ("d();", "")])
        );
        let nested = "class A extends B { constructor() { const f = () => { x(); }; super(); } }";
        assert_eq!(rewrites(nested, BLOCK), pairs(&[("x();", "")]));
    }

    #[test]
    fn optional_chaining_drops_each_question_dot() {
        assert_eq!(
            codes("a?.b; a?.[0]; a?.(); a?.b.c?.d(1);", OPTIONAL),
            [
                "a.b; a?.[0]; a?.(); a?.b.c?.d(1);",
                "a?.b; a[0]; a?.(); a?.b.c?.d(1);",
                "a?.b; a?.[0]; a(); a?.b.c?.d(1);",
                "a?.b; a?.[0]; a?.(); a.b.c?.d(1);",
                "a?.b; a?.[0]; a?.(); a?.b.c.d(1);",
            ]
        );
        assert_eq!(
            codes("class A { #x = 1; m(o) { return o?.#x; } }", OPTIONAL),
            ["class A { #x = 1; m(o) { return o.#x; } }"]
        );
        // Comments and breaks around the token are kept; a comment is not a token.
        assert_eq!(
            codes("a /* ?. */\n  ?. /* x */ b; (a)?.b;", OPTIONAL)[0],
            "a /* ?. */\n  . /* x */ b; (a)?.b;"
        );
        assert_eq!(
            codes("a /* ?. */\n  ?. /* x */ b; (a)?.b;", OPTIONAL).len(),
            2
        );
        // Where a switch would turn the reference into a value, there is no mutant.
        let source = "delete a?.b; (a?.b)(); (a?.b)`t`; new (a?.b)(); (a?.b).c;";
        assert_eq!(rewrites(source, OPTIONAL), pairs(&[("?.", ".")]));
        assert_eq!(
            diagnostics(source, OPTIONAL)
                .iter()
                .filter(|d| d.contains("reads the expression as a reference"))
                .count(),
            4
        );
    }

    #[test]
    fn method_expression_follows_the_strykerjs_table() {
        for &(name, rule) in METHOD_RULES {
            let source = format!("x.{name}(1);");
            let expected = match rule {
                Some(opposite) => (name.to_string(), opposite.to_string()),
                None => (format!(".{name}(1)"), String::new()),
            };
            assert_eq!(rewrites(&source, METHOD), [expected], "{name}");
        }
        assert_eq!(METHOD_RULES.len(), 35);
        assert_eq!(
            codes(
                "a = s.trim(); b = s?.toLowerCase(); c = a.filter(f).map(g); d = Math.min(1, 2);",
                METHOD
            ),
            [
                "a = s; b = s?.toLowerCase(); c = a.filter(f).map(g); d = Math.min(1, 2);",
                "a = s.trim(); b = s?.toUpperCase(); c = a.filter(f).map(g); d = Math.min(1, 2);",
                "a = s.trim(); b = s?.toLowerCase(); c = a.map(g); d = Math.min(1, 2);",
                "a = s.trim(); b = s?.toLowerCase(); c = a.filter(f).map(g); d = Math.max(1, 2);",
            ]
        );
        // Only plain method calls: not computed, not bare functions, not other names.
        assert!(
            only(
                "s['trim'](); trim(); s.trim; s.concat(a); s[trim]();",
                METHOD
            )
            .mutants
            .is_empty()
        );
        // Removing a method of a chain keeps the rest of the chain.
        assert_eq!(codes("a = b?.trim().length;", METHOD), ["a = b.length;"]);
    }

    #[test]
    fn arrow_function_returns_undefined_instead() {
        assert_eq!(
            rewrites(
                "f(() => 1); g(async (x) => await x); h(() => ({ a }));",
                ARROW
            ),
            pairs(&[
                ("1", "undefined"),
                ("await x", "undefined"),
                ("({ a })", "undefined")
            ])
        );
        assert_eq!(
            codes("const f = (a, b = 2) => a + b;", ARROW),
            ["const f = (a, b = 2) => undefined;"]
        );
        assert!(
            only(
                "f(() => undefined); g(() => (undefined)); h(() => { return 1; });",
                ARROW
            )
            .mutants
            .is_empty()
        );
    }

    #[test]
    fn structural_edits_classify_load_time_like_the_older_ones() {
        let flags = |source: &str, family: &str| {
            only(source, family)
                .mutants
                .iter()
                .map(|m| m.load_time)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            flags("const a = 'x'; function f() { return 'y'; }", STRING),
            [true, false]
        );
        assert_eq!(
            flags("const f = () => 1; register(() => 2);", ARROW),
            [false, true]
        );
        assert_eq!(
            flags(
                "{ a(); } function f() { b(); } class A { m() { c(); } }",
                BLOCK
            ),
            [true, false, false]
        );
        assert_eq!(
            flags("if (a) {} function f() { if (b) {} }", CONDITIONAL),
            [true, true, false, false]
        );
    }

    /// Terminates under every mutant: loops are bounded by `globalThis.guard`, which
    /// `run` defines outside the mutated code and which throws after 40 calls.
    const STRUCTURAL: &str = r#"
const log = [];
const g = globalThis.guard;
const note = (v) => { log.push(v); return v; };
const tagged = (s, ...v) => s.raw.join("|") + v.join(",");
export function f(a, b) {
  const o = { "k-1": 1, v: [1, 2, "s"], t: `tpl${a > 1 ? "x" : "y"}`, n: { deep: [{ q: "z" }] } };
  if (a > 1 && b?.length) { note("big"); } else { note("small"); }
  let i = 0;
  while (g() && i < 3) { i++; if (i > 5) break; }
  for (let j = 0; g() && j < 2; j++) { note(j); }
  do { i--; } while (g() && i > 1);
  switch (a) { case 1: note("one"); break; case 2: case 3: note("23"); default: note("d"); }
  const s = (b ?? "  Hi ").trim().toLowerCase();
  const arr = new Array(a).concat(Array(), [], [3, 2, 1].slice(1).reverse());
  const t = [1, 2, 3].every((x) => x > 0) && ["a", "b"].some((x) => x === "b");
  let m = a * 2;
  m += 2;
  m++;
  const flags = [m === 6, -m, !m, true, m >= 7 || m / 2 < 1, m - 1];
  return [o, s, arr, t, note(`${s}!`), Math.min(a, 2), b?.["length"], b?.length.toFixed?.(1), flags];
}
class A {
  constructor(v) { this.v = v; note("A"); }
  get g() { return this.v?.w; }
  m() { return () => this.v; }
}
class B extends A { constructor(v) { super(v); this.k = "k"; } }
const h = (x) => x?.y?.[0]?.(1);
const re = /^\d+$/;
const results = [
  f(1, "ab"), f(2, undefined), f(3, ""), new A({ w: 5 }).g, new B(1).k, new A(2).m()(),
  h({ y: [(n) => n + 1] }), h(null), tagged`x${1}y`, `${"plain"}`, delete log[100], re.test("12"),
];
const date = new Date(0); date.setUTCHours(5); results.push(date.toISOString());
console.log(JSON.stringify([results, log]));
"#;

    #[test]
    fn structural_switching_matches_static_mutants() {
        let path = Path::new("/project/src/a.js");
        let all = Families::new();
        let fresh = super::generate("src/a.js", path, STRUCTURAL, &all).unwrap();
        let shared = super::generate_switched("src/a.js", path, STRUCTURAL, &all).unwrap();
        assert!(fresh.diagnostics.is_empty(), "{:?}", fresh.diagnostics);
        assert!(shared.diagnostics.is_empty(), "{:?}", shared.diagnostics);
        assert_eq!(fresh.mutants.len(), shared.mutants.len());
        assert!(fresh.mutants.len() > 100, "{}", fresh.mutants.len());
        for family in ALL_FAMILIES {
            assert!(
                fresh.mutants.iter().any(|m| m.operator == family),
                "{family}"
            );
        }
        let baseline = run(STRUCTURAL, "");
        assert!(baseline.starts_with("[["), "{baseline}");
        assert_eq!(baseline, run(&shared.mutants[0].code, ""));
        let mut changed = 0;
        for (static_mutant, switched) in fresh.mutants.iter().zip(&shared.mutants) {
            assert_eq!(static_mutant.id, switched.id);
            let expected = run(&static_mutant.code, "");
            changed += usize::from(expected != baseline);
            assert_eq!(
                expected,
                run(&switched.code, &switched.id),
                "{} {:?} -> {:?} at line {}",
                static_mutant.operator,
                static_mutant.original,
                static_mutant.replacement,
                static_mutant.location.start.line
            );
        }
        assert!(changed > fresh.mutants.len() / 2, "{changed}");
        // Probes observe each mutant once, embedded or alone, and change nothing.
        let (generated, coverage) =
            super::generate_switched_probed("src/a.js", path, STRUCTURAL, &all).unwrap();
        let coverage = coverage.unwrap();
        let probe_only = super::generate_probes("src/a.js", path, STRUCTURAL, &all).unwrap();
        assert_eq!(run(&coverage.code, ""), baseline);
        assert_eq!(run(&probe_only.code, ""), baseline);
        for mutant in &generated.mutants {
            assert_eq!(probe_only.code.matches(&mutant.id).count(), 1);
            assert_eq!(coverage.code.matches(&mutant.id).count(), 1);
        }
        let record = |code: &str| {
            run(
                &format!(
                    "const hits = []; globalThis.__oximut_m3_hit__ = id => {{ hits.push(id); }}; {code}\nprocess.on('exit', () => console.log(JSON.stringify([...new Set(hits)].sort())));"
                ),
                "",
            )
        };
        let (embedded, alone) = (record(&coverage.code), record(&probe_only.code));
        assert_eq!(embedded.lines().last(), alone.lines().last());
        // Most of the program runs, so most mutants are observed.
        let hits: Vec<String> = serde_json::from_str(embedded.lines().last().unwrap()).unwrap();
        assert!(hits.len() > generated.mutants.len() / 2, "{}", hits.len());
    }

    /// `execute` that reports a runaway or failing program instead of panicking:
    /// a mutant may legitimately throw, and static and switched must agree on it.
    fn run(code: &str, active: &str) -> String {
        let prelude = "globalThis.guard = (n => () => { if (++n > 40) throw new Error('runaway'); return true; })(0);\n";
        let code = format!("{prelude}{code}");
        // Stopped after 10 s by killing the child (`timeout(1)` is not on macOS).
        use std::io::Read;
        let mut child = std::process::Command::new("node")
            .args(["--input-type=module", "--eval", &code])
            .env("OXIMUT_ACTIVE_MUTANT", active)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("Node is required for switching semantics tests");
        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let out = std::thread::spawn(move || {
            let mut bytes = vec![];
            let _ = stdout.read_to_end(&mut bytes);
            bytes
        });
        let err = std::thread::spawn(move || {
            let mut bytes = vec![];
            let _ = stderr.read_to_end(&mut bytes);
            bytes
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                break child.wait().unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let result = std::process::Output {
            status,
            stdout: out.join().unwrap(),
            stderr: err.join().unwrap(),
        };
        match result.status.code() {
            Some(0) => String::from_utf8(result.stdout).unwrap(),
            _ => format!(
                "failed: {}",
                String::from_utf8_lossy(&result.stderr)
                    .lines()
                    .find(|line| {
                        line.split(':')
                            .next()
                            .is_some_and(|name| name.ends_with("Error") && !name.contains(' '))
                    })
                    .unwrap_or("killed")
            ),
        }
    }

    #[test]
    fn nested_replacements_do_not_multiply_the_switched_module() {
        // Each level of an array or object literal replaces all of its contents, so
        // the module holds one copy of what it contains however deep it nests: its
        // size grows with the number of edits, not exponentially.
        let size = |depth: usize| {
            let source = format!(
                "export const x = {}\"leaf\"{};",
                "[{ k: ".repeat(depth),
                " }]".repeat(depth)
            );
            let path = Path::new("/project/src/a.ts");
            let all = Families::new();
            let shared = super::generate_switched("a.ts", path, &source, &all).unwrap();
            assert!(shared.diagnostics.is_empty(), "{:?}", shared.diagnostics);
            assert_eq!(shared.mutants.len(), 2 * depth + 1);
            assert!(
                super::generate_switched_probed("a.ts", path, &source, &all)
                    .unwrap()
                    .1
                    .is_ok()
            );
            shared.mutants[0].code.len()
        };
        let (shallow, deep) = (size(6), size(12));
        assert!(deep < shallow * 3, "{shallow} -> {deep}");
    }

    /// `count` character classes, each with a quantifier: two mutants per class.
    fn long_regex(count: usize, filler: &str) -> String {
        let pattern: String = (0..count).map(|_| format!("[ab]+{filler}")).collect();
        format!("export const r = /{pattern}/;\nexport const add = (a, b) => a + b;")
    }

    #[test]
    fn a_long_regex_gets_static_mutants_instead_of_a_module_too_large_to_run() {
        let path = Path::new("/project/src/a.ts");
        let families = Families::from([REGEX.to_string()]);
        for (source, mutants, reason) in [
            // Small, but V8 cannot parse hundreds of nested alternatives.
            (long_regex(300, ""), 600, "nested switches exceed the limit"),
            // Few alternatives, each with its own copy of a pattern of 350 KB.
            (
                long_regex(6, &"x".repeat(60_000)),
                12,
                "exceeds size budget",
            ),
        ] {
            let (shared, coverage) =
                super::generate_switched_probed("a.ts", path, &source, &families).unwrap();
            assert!(
                shared.diagnostics.iter().any(|d| d.contains(reason)),
                "{:?}",
                shared.diagnostics
            );
            assert!(coverage.is_ok(), "{coverage:?}");
            assert!(shared.mutants.len() >= mutants, "{}", shared.mutants.len());
            // Each module holds one changed copy of the pattern, not all of them.
            for mutant in &shared.mutants {
                assert!(mutant.code.len() < source.len() + 256);
            }
        }
    }

    #[test]
    fn a_regex_of_ordinary_length_keeps_its_shared_module() {
        let source = long_regex(100, "x");
        let families = Families::from([REGEX.to_string()]);
        let shared =
            super::generate_switched("a.ts", Path::new("/p/a.ts"), &source, &families).unwrap();
        assert!(shared.diagnostics.is_empty(), "{:?}", shared.diagnostics);
        assert!(shared.mutants.len() >= 200);
        assert!(
            shared
                .mutants
                .iter()
                .all(|m| m.code == shared.mutants[0].code)
        );
    }

    #[test]
    fn a_shared_module_no_request_can_carry_gets_static_mutants() {
        // Every alternative repeats the long operand, and original text needs a source
        // map segment per character, so the map is several times the module's size.
        let source = format!(
            "export const total = [{}].length + 1 + 2;",
            "1,".repeat(200_000)
        );
        let families = Families::from(["arithmetic".to_string()]);
        let path = Path::new("/p/a.ts");
        let shared = super::generate_switched("a.ts", path, &source, &families).unwrap();
        assert!(
            shared
                .diagnostics
                .iter()
                .any(|d| d.contains("exceed the request budget")),
            "{:?}",
            shared.diagnostics
        );
        assert_eq!(shared.mutants.len(), 2);
        for mutant in &shared.mutants {
            assert_eq!(mutant.code.len(), source.len());
            let size = super::encoded_len(&*mutant.code) + super::encoded_len(&*mutant.map);
            assert!(size <= super::MAX_SWITCHED_MODULE, "{size}");
        }
    }

    #[test]
    fn identities_of_the_structural_families_are_recorded() {
        // Recorded from this generator when the structural families were added:
        // like the older identities, these key reports and caches and must not move
        // when a family is added or a selection changes.
        let source = "export const f = (items: string[], key?: { name: string }) => {\n  const label = key?.name ?? \"none\";\n  if (items.length > 0 && label !== \"\") { return items.map((item) => item.trim().toLowerCase()); }\n  return [{ label }];\n};\n";
        let path = Path::new("/project/src/b.ts");
        let recorded = [
            (
                "902d4107a4087fd375ba863add11cc6bbb7a5b402e28d61d6bef1f17ec01961e",
                OPTIONAL,
                "?.",
                ".",
            ),
            (
                "c1d79399ab5c789e0734647c8c8c9f2f6e53598a0d636786a2cc5d7768002b8c",
                LOGICAL,
                "??",
                "&&",
            ),
            (
                "37c4603cbbfe144180ea88ed0164048c66c4d87c11ef99cbe5fa999551c07795",
                STRING,
                "\"none\"",
                "\"\"",
            ),
            (
                "baaf022d0851ef83fa0de8d0537fe83a03ea8d9970b4316540cd357f7cd9ae1d",
                CONDITIONAL,
                "items.length > 0",
                "true",
            ),
            (
                "510b68f16d167fa76a529f6b5779b483c6139db6853b84b041d60d32333cf0e9",
                CONDITIONAL,
                "items.length > 0 && label !== \"\"",
                "true",
            ),
            (
                "ee2b0c5bb0546e764662cd5d215810475bec6652f82b50d5bd13bc0c24a595e5",
                CONDITIONAL,
                "items.length > 0 && label !== \"\"",
                "false",
            ),
            (
                "0c73d1839327be9b4aaeda9517fd270cfd5f4e9bfa197dab495b33c8f8af52b7",
                COMPARISON,
                ">",
                ">=",
            ),
            (
                "ed95a7974c1972a0a1adf7b7abdfcc35ec4dc821f2d1964fa04912149de0bdae",
                EQUALITY,
                ">",
                "<=",
            ),
            (
                "ee77c3c877b238d6f27db7f26b5210305b278c95a5422259c88ffd0f7ee1a0c9",
                LOGICAL,
                "&&",
                "||",
            ),
            (
                "591c54b8369da56366bb552691dbb407bf3fe9163a53ec4007ce07287743dcaf",
                CONDITIONAL,
                "label !== \"\"",
                "true",
            ),
            (
                "168e258026337d4c3cec6cc4b3c6f37dfc2826f245b5ba671fd576e02e44f5c9",
                EQUALITY,
                "!==",
                "===",
            ),
            (
                "c6f6aa3fa444f64a1e7a300c59d57d598a05008e5620e8b4f6e24cf0ec753df0",
                STRING,
                "\"\"",
                "\"Oximut was here!\"",
            ),
            (
                "226aed080fa69eda56e3da518de907e5124783a44457967a7a6243f196ac7823",
                ARROW,
                "item.trim().toLowerCase()",
                "undefined",
            ),
            (
                "99888dbd63b8fbb46723f4dd3aefa152295b62201728a3a9bf2a238c53e95583",
                METHOD,
                ".trim()",
                "",
            ),
            (
                "e74b254efc51e813b2773bcb9cf0eecd1172b58f16160e22d43f18d05fe9e242",
                METHOD,
                "toLowerCase",
                "toUpperCase",
            ),
            (
                "0fc689e2b4431c06ddf7576af2f0e538fb0d9671b64e6719ff3c4881ddf62cfe",
                ARRAY,
                "[{ label }]",
                "[]",
            ),
            (
                "de8cc7a564e90f381e99de2b128c6aa92350fcfdda286c2802d74c5f80722e4d",
                OBJECT,
                "{ label }",
                "{}",
            ),
        ];
        for selection in [Families::new(), select(&ALL_FAMILIES)] {
            let generated = super::generate("src/b.ts", path, source, &selection).unwrap();
            for (id, family, original, replacement) in recorded {
                let found = generated
                    .mutants
                    .iter()
                    .find(|m| m.id == id)
                    .unwrap_or_else(|| panic!("{family} {original} lost its id"));
                assert_eq!(
                    (
                        found.operator.as_str(),
                        found.original.as_str(),
                        found.replacement.as_str()
                    ),
                    (family, original, replacement)
                );
            }
            assert!(
                generated.diagnostics.is_empty(),
                "{:?}",
                generated.diagnostics
            );
        }
        // Each family alone yields the same ids it has among all of them.
        let everything = super::generate("src/b.ts", path, source, &Families::new()).unwrap();
        for family in ALL_FAMILIES {
            let alone = super::generate("src/b.ts", path, source, &select(&[family])).unwrap();
            let among: Vec<_> = everything
                .mutants
                .iter()
                .filter(|m| m.operator == family)
                .map(|m| &m.id)
                .collect();
            assert_eq!(
                alone.mutants.iter().map(|m| &m.id).collect::<Vec<_>>(),
                among,
                "{family}"
            );
        }
    }

    /// Every family, inactive: both the switched module and the separate probe
    /// module must print what the source prints.
    fn assert_inactive_matches(extension: &str, source: &str, expected: &str) -> Generated {
        let path = format!("/project/src/a.{extension}");
        let path = Path::new(&path);
        let all = Families::new();
        let input = if extension == "ts" {
            "module-typescript"
        } else {
            "module"
        };
        let run = |code: &str| {
            let result = std::process::Command::new("node")
                .args([&format!("--input-type={input}"), "--eval", code])
                .env("OXIMUT_ACTIVE_MUTANT", "")
                .output()
                .expect("Node is required for switching semantics tests");
            let error = String::from_utf8_lossy(&result.stderr).into_owned();
            assert!(result.status.success(), "{code}\n{error}");
            String::from_utf8(result.stdout).unwrap()
        };
        assert_eq!(run(source), expected);
        let (shared, _) = super::generate_switched_probed("a", path, source, &all).unwrap();
        assert!(!shared.mutants.is_empty());
        // One shared module, so the file did not fall back to static mutants.
        assert!(
            shared
                .mutants
                .iter()
                .all(|m| m.code == shared.mutants[0].code)
        );
        assert_eq!(run(&shared.mutants[0].code), expected);
        let probes = super::generate_probes("a", path, source, &all).unwrap();
        assert_eq!(run(&probes.code), expected);
        shared
    }

    #[test]
    fn switches_do_not_continue_a_statement_that_has_no_semicolon() {
        let source = r#"const log = []
const cb = () => log.push('cb')
const xs = ['b', 'a']
xs.sort()
let i = 0
i++
cb?.()
if (i) xs.trim?.()
else
  cb?.()
do cb?.()
while (i > 1)
cb?.()
function strict() {
  'use strict'
  cb?.()
  i++
  switch (i) {
    case 2:
      log.push('two')
      cb?.()
  }
}
strict()
i > 1 && xs.sort().reverse()
console.log(xs.join(), i, log.join())
"#;
        assert_inactive_matches("js", source, "b,a 2 cb,cb,cb,cb,two,cb\n");
        // A directive without a semicolon is followed by a call, not called.
        assert_inactive_matches("js", "'use strict'\nconsole?.log(1 + 1)\n", "2\n");
        // Code with semicolons is left as it was.
        let path = Path::new("/project/src/a.js");
        let source = "let i = 0; i++; if (i) i++;";
        let shared = super::generate_switched("a", path, source, &select(&[UPDATE])).unwrap();
        assert!(!shared.mutants[0].code.contains(";("));
    }

    #[test]
    fn a_chain_behind_a_typescript_wrapper_stays_a_reference() {
        let source = "type F = () => number; const o: any = { n: 7, f() { return this.n; }, d: 1 }; \
            console.log((o?.f as F)(), (o?.f)!(), (o?.f satisfies F)(), delete (o?.d as any), o.d);";
        assert_inactive_matches("ts", source, "7 7 7 true undefined\n");
    }

    #[test]
    fn arguments_that_vite_reads_from_the_source_stay_literals() {
        let path = Path::new("/project/src/a.ts");
        for call in [
            "import.meta.glob('./pages/*.ts', { eager: true, query: ['a'][0] })",
            "import.meta.glob<Page>(['./a/*.ts', '!./b.ts'])",
            "import.meta.hot.accept(['./a.ts'], () => true)",
            "import.meta.hot?.accept('./a.ts', () => true)",
        ] {
            let source = format!("export const pages = {call}; export const n = 1 + 2;");
            let (shared, coverage) =
                super::generate_switched_probed("a", path, &source, &Families::new()).unwrap();
            assert_eq!(shared.mutants.len(), 1, "{call}");
            assert!(shared.mutants[0].code.contains(call), "{call}");
            assert!(coverage.unwrap().code.contains(call), "{call}");
            assert!(shared.diagnostics.iter().any(|d| d.contains("Vite reads")));
        }
        // Another object's `glob` is an ordinary call.
        let source = "export const pages = fs.glob('./pages/*.ts');";
        let ordinary = super::generate("a", path, source, &Families::new()).unwrap();
        assert_eq!(ordinary.mutants.len(), 1);
    }

    #[test]
    fn a_static_constant_does_not_fuse_with_the_keyword_before_it() {
        let source = "function f(a,b){return!a&&b}console.log(f(1,2));";
        let path = Path::new("/project/src/a.js");
        let families = select(&[CONDITIONAL]);
        let fresh = super::generate("a", path, source, &families).unwrap();
        let shared = super::generate_switched("a", path, source, &families).unwrap();
        assert_eq!(fresh.mutants.len(), 2);
        for (fresh, switched) in fresh.mutants.iter().zip(&shared.mutants) {
            assert_eq!(execute(&fresh.code, ""), format!("{}\n", fresh.replacement));
            assert_eq!(
                execute(&switched.code, &switched.id),
                format!("{}\n", fresh.replacement)
            );
        }
    }

    #[test]
    fn a_body_that_redeclares_a_function_is_not_moved_into_a_block() {
        let source = "function f() { var g; function g() { return 1; } return g(); }\n\
            function h() { function k() { return 1; } function k() { return 2; } return k(); }\n\
            function n(x) { if (x) { var m = 3; } function m() {} return m; }\n\
            console.log(f(), h(), n(1));";
        let shared = assert_inactive_matches("js", source, "1 2 3\n");
        let skipped = |d: &&String| d.contains("cannot redeclare");
        assert_eq!(shared.diagnostics.iter().filter(skipped).count(), 3);
        // A run without block mutants has nothing to report.
        let path = Path::new("/project/src/a.js");
        let other = super::generate("a", path, source, &select(&[UPDATE, ARITHMETIC])).unwrap();
        assert!(!other.diagnostics.iter().any(|d| d.contains("redeclare")));
        // A nested function has its own names.
        let source =
            "function f() { function g() { var g = 1; return g; } return g(); }\nconsole.log(f());";
        let shared = assert_inactive_matches("js", source, "1\n");
        assert_eq!(shared.diagnostics.iter().filter(skipped).count(), 0);
    }
}
