//! TeX-subset math: parse, measure and paint formulas.
//!
//! The Markdown source stays in the buffer; a formula is drawn over its hidden
//! source by [`super::view`]. The subset covers what the embedded fonts can
//! show: symbols and Greek letters, superscripts and subscripts, fractions and
//! square roots. Whatever the parser cannot read leaves the source visible.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, TextureHandle, Ui, Vec2, pos2, vec2,
};

use crate::tex::service::{FormulaLookup, TexService};

/// A parsed formula.
#[derive(Debug, Clone, PartialEq)]
enum MathNode {
    Row(Vec<MathNode>),
    /// A run of glyphs; identifiers are italic, numbers and operators upright.
    Symbol {
        text: String,
        style: GlyphStyle,
        /// A binary operator: the row puts space around it.
        spaced: bool,
    },
    /// A named operator such as `\sin`; spaced as a thin-space operator.
    Operator(String),
    Fraction(Box<MathNode>, Box<MathNode>),
    Sqrt(Box<MathNode>),
    SqrtIndex {
        arg: Box<MathNode>,
        index: Box<MathNode>,
    },
    Script {
        base: Box<MathNode>,
        sup: Option<Box<MathNode>>,
        sub: Option<Box<MathNode>>,
    },
    Overline {
        body: Box<MathNode>,
        under: bool,
    },
    Accent {
        body: Box<MathNode>,
        glyph: &'static str,
    },
    Binom {
        top: Box<MathNode>,
        bottom: Box<MathNode>,
    },
    /// `\overset`, `\underset` and `\stackrel`: an annotation placed above or
    /// below a base.
    Stack {
        base: Box<MathNode>,
        annotation: Box<MathNode>,
        above: bool,
    },
    /// `\phantom`, `\hphantom` and `\vphantom`: reserve some or all of the
    /// body's box without painting it.
    Phantom {
        body: Box<MathNode>,
        keep_width: bool,
        keep_height: bool,
    },
    /// `\smash` (optionally `[t]`/`[b]`): paint the body without letting the
    /// selected sides contribute to the surrounding line box.
    Smash {
        body: Box<MathNode>,
        keep_ascent: bool,
        keep_descent: bool,
    },
    Environment {
        kind: EnvKind,
        rows: Vec<Vec<MathNode>>,
        /// Extra row spacing (in em) attached to each `\\`, indexed by row.
        row_gaps: Vec<f32>,
    },
    /// Space in em.
    Space(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct GlyphStyle {
    italic: bool,
    bold: bool,
    mono: bool,
}

impl GlyphStyle {
    const UPRIGHT: Self = Self {
        italic: false,
        bold: false,
        mono: false,
    };
    const ITALIC: Self = Self {
        italic: true,
        bold: false,
        mono: false,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum EnvKind {
    Matrix {
        left: Option<&'static str>,
        right: Option<&'static str>,
        small: bool,
    },
    Cases,
    Aligned,
    Gathered,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ColumnAlign {
    Left,
    Center,
    Right,
}

/// One thing a formula paints, in formula-local coordinates: `y = 0` is the
/// formula's baseline.
#[derive(Clone)]
pub enum MathItem {
    Text {
        pos: Pos2,
        galley: Arc<Galley>,
    },
    Rule {
        rect: Rect,
    },
    /// A pre-rendered TeX Live formula texture, already colored for the theme.
    Image {
        texture: TextureHandle,
        rect: Rect,
    },
}

/// A formula's measured size and what to paint for it.
#[derive(Clone, Default)]
pub struct MathLayout {
    pub size: Vec2,
    /// The distance from the top of the box to the formula's baseline.
    pub baseline: f32,
    pub items: Vec<MathItem>,
}

/// Parses `tex` and measures it at `size` points.
///
/// Returns `None` when the formula cannot be read or has no visible width; the
/// caller then leaves the source text visible.
pub fn layout(ui: &Ui, tex: &str, size: f32, color: Color32) -> Option<MathLayout> {
    let node = parse(tex)?;
    let measured = measure(ui, &node, size, color);
    if measured.width <= 0.0 || measured.height() <= 0.0 {
        return None;
    }
    Some(MathLayout {
        size: vec2(measured.width, measured.height()),
        baseline: measured.ascent,
        items: measured.items,
    })
}

/// Paints `layout` with its top-left corner at `origin`.
pub fn paint(painter: &Painter, origin: Pos2, layout: &MathLayout, color: Color32) {
    // Items are baseline-relative; the box's origin is its top-left corner.
    let origin = origin + vec2(0.0, layout.baseline);
    for item in &layout.items {
        match item {
            MathItem::Text { pos, galley } => {
                painter.galley(origin + pos.to_vec2(), galley.clone(), color);
            }
            MathItem::Rule { rect } => {
                painter.rect_filled(rect.translate(origin.to_vec2()), 0.0, color);
            }
            MathItem::Image { texture, rect } => {
                painter.image(
                    texture.id(),
                    rect.translate(origin.to_vec2()),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    }
}

/// Builds a layout for a ready TeX Live formula asset at `size` points.
pub fn formula_layout(
    texture: TextureHandle,
    metrics: crate::tex::formula::FormulaMetrics,
    size: f32,
) -> MathLayout {
    let (width, height) = metrics.size_at(size);
    MathLayout {
        size: vec2(width, height),
        baseline: (metrics.height_em - metrics.depth_em) * size,
        items: vec![MathItem::Image {
            texture,
            rect: Rect::from_min_size(Pos2::ZERO, vec2(width, height)),
        }],
    }
}

/// Prefers a ready TeX Live asset, falling back to the built-in subset while
/// loading, when TeX Live is missing, or after a TeX error.
pub fn layout_preferring_tex(
    ui: &Ui,
    tex_service: &mut TexService,
    tex: &str,
    display: bool,
    size: f32,
    color: Color32,
) -> Option<MathLayout> {
    if let FormulaLookup::Ready(asset) = tex_service.resolve(ui.ctx(), tex, display, color) {
        return Some(formula_layout(asset.texture, asset.metrics, size));
    }
    layout(ui, tex, size, color)
}

/// Parses a formula's TeX source.
fn parse(tex: &str) -> Option<MathNode> {
    parse_fragment(tex, Rc::new(RefCell::new(MacroEnv::default())), 0)
}

fn parse_fragment(tex: &str, env: Rc<RefCell<MacroEnv>>, depth: usize) -> Option<MathNode> {
    let mut parser = Parser {
        chars: tex.chars().collect(),
        at: 0,
        env,
        depth,
    };
    let node = parser.row(None)?;
    (parser.at == parser.chars.len()).then_some(node)
}

const MAX_NESTING: usize = 128;
const MAX_MACRO_DEPTH: usize = 32;
const MAX_MACRO_EXPANSIONS: usize = 256;
const MAX_EXPANDED_CHARS: usize = 32_768;

#[derive(Debug, Clone, Default)]
struct MacroEnv {
    macros: HashMap<String, MacroDef>,
    depth: usize,
    expansions: usize,
    expanded_chars: usize,
}

#[derive(Debug, Clone)]
struct MacroDef {
    params: u8,
    default: Option<String>,
    body: String,
}

struct EnvCapture {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    row_gaps: Vec<f32>,
    cell_start: usize,
    brace_depth: usize,
    nested: Vec<String>,
}

impl EnvCapture {
    fn new(cell_start: usize) -> Self {
        Self {
            rows: Vec::new(),
            row: Vec::new(),
            row_gaps: Vec::new(),
            cell_start,
            brace_depth: 0,
            nested: Vec::new(),
        }
    }

    fn push_cell(&mut self, chars: &[char], end: usize) {
        self.row.push(chars[self.cell_start..end].iter().collect());
    }

    fn finish_row(&mut self) {
        self.rows.push(std::mem::take(&mut self.row));
    }

    fn finish_last_cell(&mut self, chars: &[char], end: usize) {
        let cell: String = chars[self.cell_start..end].iter().collect();
        if !(cell.trim().is_empty() && self.row.is_empty() && !self.rows.is_empty()) {
            self.row.push(cell);
            self.finish_row();
        }
    }
}

enum EnvironmentStep {
    Continue,
    Done(Vec<Vec<String>>, Vec<f32>),
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    env: Rc<RefCell<MacroEnv>>,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    /// Reads atoms until `stop` (not consumed) or the end.
    fn row(&mut self, stop: Option<char>) -> Option<MathNode> {
        if self.depth >= MAX_NESTING {
            return None;
        }
        self.depth += 1;
        let result = self.row_inner(stop);
        self.depth -= 1;
        result
    }

    fn row_inner(&mut self, stop: Option<char>) -> Option<MathNode> {
        let mut nodes: Vec<MathNode> = Vec::new();
        while let Some(c) = self.peek() {
            if Some(c) == stop {
                break;
            }
            match c {
                '}' => return None,
                '^' | '_' => {
                    self.at += 1;
                    let arg = self.group()?;
                    let base = nodes.pop().unwrap_or(MathNode::Row(Vec::new()));
                    nodes.push(script(base, c == '^', arg));
                }
                '\\' => {
                    let (name, after) = command_at(&self.chars, self.at);
                    if matches!(name.as_str(), "newcommand" | "renewcommand" | "def") {
                        self.at = after;
                        self.macro_definition(&name)?;
                        continue;
                    }
                    nodes.push(self.token()?);
                }
                _ => nodes.push(self.token()?),
            }
        }
        while matches!(nodes.first(), Some(MathNode::Space(_))) {
            nodes.remove(0);
        }
        while matches!(nodes.last(), Some(MathNode::Space(_))) {
            nodes.pop();
        }
        Some(match nodes.len() {
            1 => nodes.pop().expect("one node"),
            _ => MathNode::Row(nodes),
        })
    }

    /// One atom: a group, a command, or an ordinary character.
    fn token(&mut self) -> Option<MathNode> {
        let c = self.next()?;
        Some(match c {
            '{' => {
                let inner = self.row(Some('}'))?;
                if self.next() != Some('}') {
                    return None;
                }
                inner
            }
            '\\' => {
                let name = self.command_name();
                self.command(&name)?
            }
            '^' | '_' | '}' => return None,
            _ => self.ordinary(c),
        })
    }

    /// A command's argument: a braced row, or the single atom after it.
    fn group(&mut self) -> Option<MathNode> {
        self.skip_spaces();
        if self.peek() == Some('{') {
            self.at += 1;
            let inner = self.row(Some('}'))?;
            if self.next() != Some('}') {
                return None;
            }
            Some(inner)
        } else {
            self.token()
        }
    }

    /// The name after a backslash: letters, or the single punctuation char.
    fn command_name(&mut self) -> String {
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphabetic() {
                name.push(c);
                self.at += 1;
            } else {
                break;
            }
        }
        if name.is_empty()
            && let Some(c) = self.next()
        {
            name.push(c);
        }
        name
    }

    /// Builds the node of the command `name`; its arguments are read here.
    fn command(&mut self, name: &str) -> Option<MathNode> {
        if self.depth >= MAX_NESTING {
            return None;
        }
        self.depth += 1;
        let result = self.command_inner(name);
        self.depth -= 1;
        result
    }

    fn command_inner(&mut self, name: &str) -> Option<MathNode> {
        let definition = self.env.borrow().macros.get(name).cloned();
        if let Some(def) = definition {
            return self.expand_macro(&def);
        }
        Some(match name {
            "frac" | "dfrac" => self.command_fraction()?,
            "overset" | "underset" | "stackrel" => self.command_stack(name)?,
            "phantom" | "hphantom" | "vphantom" => self.command_phantom(name)?,
            "smash" => self.command_smash()?,
            "substack" => self.command_substack()?,
            "binom" | "dbinom" | "tbinom" => self.command_binom()?,
            "sqrt" => self.command_sqrt()?,
            "overline" | "underline" => self.command_overline(name)?,
            "begin" => self.command_begin()?,
            "end" => return None,
            "left" | "right" => self.command_left_right(),
            _ if let Some(glyph) = accent_glyph(name) => self.accent(glyph)?,
            _ if let Some(transform) = font_transform(name) => restyle(self.group()?, transform),
            _ if let Some(space) = spacing_command(name) => MathNode::Space(space),
            _ if is_operator(name) => MathNode::Operator(name.to_owned()),
            _ => command_symbol(name),
        })
    }

    fn command_fraction(&mut self) -> Option<MathNode> {
        let numerator = self.group()?;
        let denominator = self.group()?;
        Some(MathNode::Fraction(
            Box::new(numerator),
            Box::new(denominator),
        ))
    }

    fn command_stack(&mut self, name: &str) -> Option<MathNode> {
        let annotation = self.group()?;
        let base = self.group()?;
        Some(MathNode::Stack {
            base: Box::new(base),
            annotation: Box::new(annotation),
            above: name != "underset",
        })
    }

    fn command_phantom(&mut self, name: &str) -> Option<MathNode> {
        let body = self.group()?;
        Some(MathNode::Phantom {
            body: Box::new(body),
            keep_width: name != "vphantom",
            keep_height: name != "hphantom",
        })
    }

    fn command_smash(&mut self) -> Option<MathNode> {
        let save = self.at;
        self.skip_spaces();
        let (keep_ascent, keep_descent) = if self.peek() == Some('[') {
            let raw = self.take_raw_delimited('[', ']')?;
            match raw.trim() {
                "t" => (true, false),
                "b" => (false, true),
                _ => return None,
            }
        } else {
            self.at = save;
            (false, false)
        };
        Some(MathNode::Smash {
            body: Box::new(self.group()?),
            keep_ascent,
            keep_descent,
        })
    }

    fn command_substack(&mut self) -> Option<MathNode> {
        let raw = self.read_raw_group()?;
        let rows = split_rows(&raw)?
            .into_iter()
            .map(|row| {
                parse_fragment(&row, Rc::clone(&self.env), self.depth).map(|node| vec![node])
            })
            .collect::<Option<Vec<_>>>()?;
        Some(MathNode::Environment {
            kind: EnvKind::Gathered,
            rows,
            row_gaps: Vec::new(),
        })
    }

    fn command_binom(&mut self) -> Option<MathNode> {
        let top = self.group()?;
        let bottom = self.group()?;
        Some(MathNode::Binom {
            top: Box::new(top),
            bottom: Box::new(bottom),
        })
    }

    fn command_sqrt(&mut self) -> Option<MathNode> {
        let save = self.at;
        self.skip_spaces();
        if self.peek() == Some('[') {
            let raw = self.take_raw_delimited('[', ']')?;
            let index = parse_fragment(&raw, Rc::clone(&self.env), self.depth)?;
            let arg = self.group()?;
            Some(MathNode::SqrtIndex {
                arg: Box::new(arg),
                index: Box::new(index),
            })
        } else {
            self.at = save;
            Some(MathNode::Sqrt(Box::new(self.group()?)))
        }
    }

    fn command_overline(&mut self, name: &str) -> Option<MathNode> {
        let body = self.group()?;
        Some(MathNode::Overline {
            body: Box::new(body),
            under: name == "underline",
        })
    }

    fn command_begin(&mut self) -> Option<MathNode> {
        let raw = self.read_raw_group()?;
        let env_name = raw.trim();
        let kind = environment_kind(env_name)?;
        if matches!(env_name, "alignedat" | "alignat" | "alignat*") {
            let columns: usize = self.read_raw_group()?.trim().parse().ok()?;
            if !(1..=9).contains(&columns) {
                return None;
            }
        }
        self.parse_environment(env_name, kind)
    }

    fn command_left_right(&mut self) -> MathNode {
        let save = self.at;
        self.skip_spaces();
        if self.peek() == Some('.') {
            self.at += 1;
        } else {
            self.at = save;
        }
        MathNode::Space(0.0)
    }

    fn accent(&mut self, glyph: &'static str) -> Option<MathNode> {
        Some(MathNode::Accent {
            body: Box::new(self.group()?),
            glyph,
        })
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    /// Reads a balanced, raw group including the surrounding delimiters.
    fn take_raw_delimited(&mut self, open: char, close: char) -> Option<String> {
        if self.peek() != Some(open) {
            return None;
        }
        self.at += 1;
        let mut depth = 1usize;
        let mut out = String::new();
        while let Some(c) = self.next() {
            if c == '\\' {
                out.push(c);
                if let Some(next) = self.next() {
                    out.push(next);
                }
                continue;
            }
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(out);
                }
            }
            out.push(c);
        }
        None
    }

    fn read_raw_group(&mut self) -> Option<String> {
        self.skip_spaces();
        self.take_raw_delimited('{', '}')
    }

    /// Reads one undelimited macro argument as raw TeX.
    fn read_macro_argument(&mut self) -> Option<String> {
        self.skip_spaces();
        match self.peek()? {
            '{' => self.take_raw_delimited('{', '}'),
            '}' => None,
            '\\' => {
                let (name, after) = command_at(&self.chars, self.at);
                if name.is_empty() {
                    return None;
                }
                self.at = after;
                Some(format!("\\{name}"))
            }
            c => {
                self.at += 1;
                Some(c.to_string())
            }
        }
    }

    /// Reads `\newcommand`, `\renewcommand` or `\def`; the command name has
    /// already been consumed.
    fn macro_definition(&mut self, command: &str) -> Option<()> {
        let (name, def) = if command == "def" {
            self.def_macro_definition()?
        } else {
            self.newcommand_macro_definition()?
        };
        validate_macro_body(&def.body, def.params)?;
        self.env.borrow_mut().macros.insert(name, def);
        Some(())
    }

    fn def_macro_definition(&mut self) -> Option<(String, MacroDef)> {
        self.skip_spaces();
        if self.next() != Some('\\') {
            return None;
        }
        let name = self.command_name();
        if name.is_empty() {
            return None;
        }
        let mut params = 0u8;
        let mut expected = 1u8;
        loop {
            match self.peek()? {
                '{' => break,
                c if c.is_whitespace() => self.at += 1,
                '#' => {
                    self.at += 1;
                    let digit = self.next()?.to_digit(10)? as u8;
                    if digit != expected || digit > 9 {
                        return None;
                    }
                    params = digit;
                    expected += 1;
                }
                _ => return None,
            }
        }
        let body = self.read_raw_group()?;
        Some((
            name,
            MacroDef {
                params,
                default: None,
                body,
            },
        ))
    }

    fn newcommand_macro_definition(&mut self) -> Option<(String, MacroDef)> {
        self.skip_spaces();
        if self.peek() == Some('*') {
            self.at += 1;
            self.skip_spaces();
        }
        let name = self.newcommand_name()?;
        let (params, default) = self.newcommand_options()?;
        let body = self.read_raw_group()?;
        Some((
            name,
            MacroDef {
                params,
                default,
                body,
            },
        ))
    }

    fn newcommand_name(&mut self) -> Option<String> {
        if self.peek() == Some('{') {
            let raw = self.take_raw_delimited('{', '}')?;
            let rest = raw.trim().strip_prefix('\\')?;
            let mut chars = rest.chars();
            let mut name = String::new();
            for c in chars.by_ref() {
                if c.is_alphabetic() {
                    name.push(c);
                } else if name.is_empty() {
                    name.push(c);
                    break;
                } else {
                    return None;
                }
            }
            if name.is_empty() || chars.next().is_some() {
                return None;
            }
            Some(name)
        } else if self.peek() == Some('\\') {
            self.at += 1;
            let name = self.command_name();
            (!name.is_empty()).then_some(name)
        } else {
            None
        }
    }

    fn newcommand_options(&mut self) -> Option<(u8, Option<String>)> {
        let mut params = 0u8;
        let mut default = None;
        self.skip_spaces();
        if self.peek() == Some('[') {
            let count = self.take_raw_delimited('[', ']')?;
            params = count.trim().parse().ok()?;
            if params > 9 {
                return None;
            }
            self.skip_spaces();
            if self.peek() == Some('[') {
                if params == 0 {
                    return None;
                }
                default = Some(self.take_raw_delimited('[', ']')?);
            }
        }
        Some((params, default))
    }

    /// Expands a macro into a parsed node, sharing the recursion and size
    /// budgets of the defining parser.
    fn expand_macro(&mut self, def: &MacroDef) -> Option<MathNode> {
        let mut args: Vec<String> = Vec::with_capacity(def.params as usize);
        if def.params > 0 {
            self.skip_spaces();
            if self.peek() == Some('[') && def.default.is_some() {
                args.push(self.take_raw_delimited('[', ']')?);
            } else if let Some(default) = &def.default {
                args.push(default.clone());
            }
        }
        while args.len() < def.params as usize {
            args.push(self.read_macro_argument()?);
        }
        let budget = {
            let state = self.env.borrow();
            if state.depth >= MAX_MACRO_DEPTH || state.expansions >= MAX_MACRO_EXPANSIONS {
                return None;
            }
            MAX_EXPANDED_CHARS.checked_sub(state.expanded_chars)?
        };
        let expanded = expand_macro_body(&def.body, &args, budget)?;
        let expanded_chars = expanded.chars().count();
        let env = Rc::clone(&self.env);
        {
            let mut state = env.borrow_mut();
            if state.depth >= MAX_MACRO_DEPTH
                || state.expansions >= MAX_MACRO_EXPANSIONS
                || state.expanded_chars + expanded_chars > MAX_EXPANDED_CHARS
            {
                return None;
            }
            state.depth += 1;
            state.expansions += 1;
            state.expanded_chars += expanded_chars;
        }
        let mut parser = Parser {
            chars: expanded.chars().collect(),
            at: 0,
            env: Rc::clone(&env),
            depth: self.depth,
        };
        let node = parser.row(None);
        let result = match node {
            Some(node) if parser.at == parser.chars.len() => Some(node),
            _ => None,
        };
        env.borrow_mut().depth -= 1;
        result
    }

    /// Parses the body of an environment after `\begin{name}`; the closing
    /// `\end{name}` is consumed here.
    fn parse_environment(&mut self, name: &str, kind: EnvKind) -> Option<MathNode> {
        let (raw_rows, mut row_gaps) = self.collect_environment(name)?;
        let mut rows = Vec::with_capacity(raw_rows.len());
        for raw_row in raw_rows {
            let mut row = Vec::with_capacity(raw_row.len());
            for cell in raw_row {
                row.push(parse_fragment(&cell, Rc::clone(&self.env), self.depth)?);
            }
            rows.push(row);
        }
        row_gaps.truncate(rows.len().saturating_sub(1));
        Some(MathNode::Environment {
            kind,
            rows,
            row_gaps,
        })
    }

    /// Splits an environment body at top-level `&` and `\\`, leaving nested
    /// environments and brace groups alone.
    fn collect_environment(&mut self, name: &str) -> Option<(Vec<Vec<String>>, Vec<f32>)> {
        let mut state = EnvCapture::new(self.at);
        loop {
            let pos = self.at;
            let c = *self.chars.get(pos)?;
            match c {
                '\\' => {
                    let (command, after) = command_at(&self.chars, pos);
                    match self.environment_control(&mut state, &command, pos, after, name)? {
                        EnvironmentStep::Continue => continue,
                        EnvironmentStep::Done(rows, row_gaps) => return Some((rows, row_gaps)),
                    }
                }
                '{' => {
                    state.brace_depth += 1;
                    self.at += 1;
                }
                '}' => {
                    state.brace_depth = state.brace_depth.checked_sub(1)?;
                    self.at += 1;
                }
                '&' if state.brace_depth == 0 && state.nested.is_empty() => {
                    state.push_cell(&self.chars, pos);
                    self.at += 1;
                    state.cell_start = self.at;
                }
                _ => self.at += 1,
            }
        }
    }

    fn environment_control(
        &mut self,
        state: &mut EnvCapture,
        command: &str,
        pos: usize,
        after: usize,
        name: &str,
    ) -> Option<EnvironmentStep> {
        if command == "begin" || command == "end" {
            return self.environment_boundary(state, command, pos, after, name);
        }
        if command == "\\" && state.brace_depth == 0 && state.nested.is_empty() {
            self.environment_row_break(state, pos, after)?;
        } else {
            self.at = after;
        }
        Some(EnvironmentStep::Continue)
    }

    fn environment_boundary(
        &mut self,
        state: &mut EnvCapture,
        command: &str,
        pos: usize,
        after: usize,
        name: &str,
    ) -> Option<EnvironmentStep> {
        self.at = after;
        let raw = self.read_raw_group()?;
        let nested_name = raw.trim().to_owned();
        if command == "begin" {
            state.nested.push(nested_name);
            return Some(EnvironmentStep::Continue);
        }
        match state.nested.pop() {
            Some(open) if open == nested_name => Some(EnvironmentStep::Continue),
            Some(_) => None,
            None => {
                if nested_name != name || state.brace_depth != 0 {
                    return None;
                }
                state.finish_last_cell(&self.chars, pos);
                Some(EnvironmentStep::Done(
                    std::mem::take(&mut state.rows),
                    std::mem::take(&mut state.row_gaps),
                ))
            }
        }
    }

    fn environment_row_break(
        &mut self,
        state: &mut EnvCapture,
        pos: usize,
        after: usize,
    ) -> Option<()> {
        state.push_cell(&self.chars, pos);
        state.finish_row();
        self.at = after;
        self.skip_spaces();
        if self.peek() == Some('*') {
            self.at += 1;
            self.skip_spaces();
        }
        let mut extra = 0.0;
        if self.peek() == Some('[') {
            let raw = self.take_raw_delimited('[', ']')?;
            extra = parse_row_gap(&raw)?;
        }
        state.row_gaps.push(extra);
        state.cell_start = self.at;
        Some(())
    }

    /// A character outside a command: digits join, letters are identifiers.
    fn ordinary(&mut self, c: char) -> MathNode {
        if c.is_ascii_digit() {
            let mut text = String::from(c);
            while let Some(next) = self.peek() {
                let decimal = next == '.'
                    && self
                        .chars
                        .get(self.at + 1)
                        .is_some_and(|after| after.is_ascii_digit());
                if !next.is_ascii_digit() && !decimal {
                    break;
                }
                text.push(next);
                self.at += 1;
            }
            return MathNode::Symbol {
                text,
                style: GlyphStyle::UPRIGHT,
                spaced: false,
            };
        }
        match c {
            ' ' | '\t' | '\n' | '\r' => MathNode::Space(0.2),
            '~' => MathNode::Space(0.3),
            '+' | '-' | '=' | '<' | '>' => MathNode::Symbol {
                text: c.to_string(),
                style: GlyphStyle::UPRIGHT,
                spaced: true,
            },
            _ => MathNode::Symbol {
                text: c.to_string(),
                style: if c.is_ascii_alphabetic() {
                    GlyphStyle::ITALIC
                } else {
                    GlyphStyle::UPRIGHT
                },
                spaced: false,
            },
        }
    }
}

/// The accent glyph for a TeX accent command.
fn accent_glyph(name: &str) -> Option<&'static str> {
    Some(match name {
        "hat" | "widehat" => "ˆ",
        "bar" => "¯",
        "vec" => "→",
        "tilde" | "widetilde" => "˜",
        "dot" => "˙",
        "ddot" => "¨",
        "check" => "ˇ",
        "breve" => "˘",
        "acute" => "´",
        "grave" => "`",
        _ => return None,
    })
}

/// The glyph-style transform for a TeX font command.
fn font_transform(name: &str) -> Option<fn(GlyphStyle) -> GlyphStyle> {
    Some(match name {
        "text" | "mathrm" | "operatorname" | "mathsf" | "textrm" | "textnormal" => upright_style,
        "mathbf" | "textbf" => bold_upright_style,
        "mathbb" => blackboard_style,
        "mathcal" => script_style,
        "mathit" | "textit" => italic_style,
        "boldsymbol" => bold_style,
        "mathtt" | "texttt" => mono_style,
        _ => return None,
    })
}

/// The fixed width in em of a TeX spacing command.
fn spacing_command(name: &str) -> Option<f32> {
    Some(match name {
        "," | ";" | ":" | " " => 0.2,
        "quad" => 1.0,
        "qquad" => 2.0,
        "!" => -0.1,
        "\\" => 0.5,
        _ => return None,
    })
}

/// A symbol node for a TeX symbol command; an unknown command keeps its name
/// so the formula stays readable instead of falling back to raw TeX.
fn command_symbol(name: &str) -> MathNode {
    match symbol(name) {
        Some((text, italic)) => MathNode::Symbol {
            text: text.to_owned(),
            style: if italic {
                GlyphStyle::ITALIC
            } else {
                GlyphStyle::UPRIGHT
            },
            spaced: false,
        },
        None => MathNode::Symbol {
            text: name.to_owned(),
            style: GlyphStyle::UPRIGHT,
            spaced: false,
        },
    }
}

/// Attaches a superscript or subscript to `base`.
fn script(base: MathNode, superscript: bool, arg: MathNode) -> MathNode {
    match base {
        MathNode::Script { base, sup, sub } => {
            if superscript {
                MathNode::Script {
                    base,
                    sup: Some(Box::new(arg)),
                    sub,
                }
            } else {
                MathNode::Script {
                    base,
                    sup,
                    sub: Some(Box::new(arg)),
                }
            }
        }
        other if superscript => MathNode::Script {
            base: Box::new(other),
            sup: Some(Box::new(arg)),
            sub: None,
        },
        other => MathNode::Script {
            base: Box::new(other),
            sup: None,
            sub: Some(Box::new(arg)),
        },
    }
}

fn upright_style(style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: false,
        ..style
    }
}

fn bold_upright_style(style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: false,
        bold: true,
        ..style
    }
}

fn bold_style(style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        bold: true,
        ..style
    }
}

fn italic_style(style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: true,
        ..style
    }
}

fn mono_style(style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: false,
        mono: true,
        ..style
    }
}

fn script_style(_style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: true,
        bold: false,
        mono: false,
    }
}

/// The embedded fonts have no blackboard-bold glyphs; upright bold is the
/// closest available approximation.
fn blackboard_style(_style: GlyphStyle) -> GlyphStyle {
    GlyphStyle {
        italic: false,
        bold: true,
        mono: false,
    }
}

/// Applies a text-style transform to every symbol, including nested nodes.
fn restyle(node: MathNode, transform: fn(GlyphStyle) -> GlyphStyle) -> MathNode {
    match node {
        MathNode::Row(children) => MathNode::Row(restyle_children(children, transform)),
        MathNode::Symbol {
            text,
            style,
            spaced,
        } => MathNode::Symbol {
            text,
            style: transform(style),
            spaced,
        },
        MathNode::Fraction(numerator, denominator) => MathNode::Fraction(
            restyle_box(*numerator, transform),
            restyle_box(*denominator, transform),
        ),
        MathNode::Sqrt(arg) => MathNode::Sqrt(restyle_box(*arg, transform)),
        MathNode::SqrtIndex { arg, index } => MathNode::SqrtIndex {
            arg: restyle_box(*arg, transform),
            index: restyle_box(*index, transform),
        },
        MathNode::Script { base, sup, sub } => restyle_script(*base, sup, sub, transform),
        MathNode::Overline { body, under } => MathNode::Overline {
            body: restyle_box(*body, transform),
            under,
        },
        MathNode::Accent { body, glyph } => MathNode::Accent {
            body: restyle_box(*body, transform),
            glyph,
        },
        MathNode::Binom { top, bottom } => MathNode::Binom {
            top: restyle_box(*top, transform),
            bottom: restyle_box(*bottom, transform),
        },
        MathNode::Stack {
            base,
            annotation,
            above,
        } => restyle_stack(*base, *annotation, above, transform),
        MathNode::Phantom {
            body,
            keep_width,
            keep_height,
        } => MathNode::Phantom {
            body: restyle_box(*body, transform),
            keep_width,
            keep_height,
        },
        MathNode::Smash {
            body,
            keep_ascent,
            keep_descent,
        } => MathNode::Smash {
            body: restyle_box(*body, transform),
            keep_ascent,
            keep_descent,
        },
        MathNode::Environment {
            kind,
            rows,
            row_gaps,
        } => MathNode::Environment {
            kind,
            rows: restyle_rows(rows, transform),
            row_gaps,
        },
        MathNode::Space(em) => MathNode::Space(em),
        MathNode::Operator(name) => MathNode::Operator(name),
    }
}

fn restyle_children(
    children: Vec<MathNode>,
    transform: fn(GlyphStyle) -> GlyphStyle,
) -> Vec<MathNode> {
    children
        .into_iter()
        .map(|child| restyle(child, transform))
        .collect()
}

fn restyle_rows(
    rows: Vec<Vec<MathNode>>,
    transform: fn(GlyphStyle) -> GlyphStyle,
) -> Vec<Vec<MathNode>> {
    rows.into_iter()
        .map(|row| restyle_children(row, transform))
        .collect()
}

fn restyle_box(node: MathNode, transform: fn(GlyphStyle) -> GlyphStyle) -> Box<MathNode> {
    Box::new(restyle(node, transform))
}

fn restyle_optional(
    node: Option<Box<MathNode>>,
    transform: fn(GlyphStyle) -> GlyphStyle,
) -> Option<Box<MathNode>> {
    node.map(|node| restyle_box(*node, transform))
}

fn restyle_script(
    base: MathNode,
    sup: Option<Box<MathNode>>,
    sub: Option<Box<MathNode>>,
    transform: fn(GlyphStyle) -> GlyphStyle,
) -> MathNode {
    MathNode::Script {
        base: restyle_box(base, transform),
        sup: restyle_optional(sup, transform),
        sub: restyle_optional(sub, transform),
    }
}

fn restyle_stack(
    base: MathNode,
    annotation: MathNode,
    above: bool,
    transform: fn(GlyphStyle) -> GlyphStyle,
) -> MathNode {
    MathNode::Stack {
        base: restyle_box(base, transform),
        annotation: restyle_box(annotation, transform),
        above,
    }
}

fn command_at(chars: &[char], at: usize) -> (String, usize) {
    let mut i = at.saturating_add(1);
    let mut name = String::new();
    while let Some(&c) = chars.get(i) {
        if c.is_alphabetic() {
            name.push(c);
            i += 1;
        } else {
            break;
        }
    }
    if name.is_empty()
        && let Some(&c) = chars.get(i)
    {
        name.push(c);
        i += 1;
    }
    (name, i.min(chars.len()))
}

/// Splits a `\substack` body at top-level `\\` commands, leaving nested
/// braces and environments together.
fn split_rows(raw: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = raw.chars().collect();
    let mut rows = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    let mut braces = 0usize;
    let mut environments = 0usize;
    while index < chars.len() {
        match chars[index] {
            '{' => {
                braces += 1;
                index += 1;
            }
            '}' => {
                braces = braces.checked_sub(1)?;
                index += 1;
            }
            '\\' => {
                let (command, after) = command_at(&chars, index);
                if command == "\\" && braces == 0 && environments == 0 {
                    rows.push(chars[start..index].iter().collect());
                    index = after;
                    if chars.get(index) == Some(&'*') {
                        index += 1;
                    }
                    start = index;
                } else if command == "begin" {
                    environments += 1;
                    index = after;
                } else if command == "end" {
                    environments = environments.checked_sub(1)?;
                    index = after;
                } else {
                    index = after;
                }
            }
            _ => index += 1,
        }
    }
    if braces != 0 || environments != 0 {
        return None;
    }
    rows.push(chars[start..].iter().collect());
    Some(rows)
}

fn validate_macro_body(body: &str, params: u8) -> Option<()> {
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '#' {
            continue;
        }
        match chars.next()? {
            '#' => {}
            digit => {
                let digit = digit.to_digit(10)?;
                if digit == 0 || digit > params as u32 {
                    return None;
                }
            }
        }
    }
    Some(())
}

fn expand_macro_body(body: &str, args: &[String], budget: usize) -> Option<String> {
    let mut out = String::new();
    let mut written = 0usize;
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '#' {
            if written >= budget {
                return None;
            }
            out.push(c);
            written += 1;
            continue;
        }
        let next = chars.next()?;
        let text = if next == '#' {
            "#"
        } else {
            let index = next.to_digit(10)? as usize;
            if index == 0 || index > args.len() {
                return None;
            }
            args[index - 1].as_str()
        };
        let length = text.chars().count();
        if length > budget.saturating_sub(written) {
            return None;
        }
        out.push_str(text);
        written += length;
    }
    Some(out)
}

const MAX_ROW_GAP_EM: f32 = 100.0;

fn parse_row_gap(raw: &str) -> Option<f32> {
    let text = raw.trim();
    let split = text.find(char::is_alphabetic).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f32 = number.trim().parse().ok()?;
    let factor = match unit.trim() {
        "em" | "" => 1.0,
        "ex" => 0.5,
        "pt" => 0.1,
        "px" => 0.075,
        "pc" => 1.2,
        "in" => 7.2,
        "cm" => 2.83,
        "mm" => 0.283,
        _ => return None,
    };
    let gap = value * factor;
    (gap.is_finite() && gap.abs() <= MAX_ROW_GAP_EM).then_some(gap)
}

fn environment_kind(name: &str) -> Option<EnvKind> {
    Some(match name {
        "matrix" => EnvKind::Matrix {
            left: None,
            right: None,
            small: false,
        },
        "smallmatrix" => EnvKind::Matrix {
            left: None,
            right: None,
            small: true,
        },
        "pmatrix" => EnvKind::Matrix {
            left: Some("("),
            right: Some(")"),
            small: false,
        },
        "bmatrix" => EnvKind::Matrix {
            left: Some("["),
            right: Some("]"),
            small: false,
        },
        "Bmatrix" => EnvKind::Matrix {
            left: Some("{"),
            right: Some("}"),
            small: false,
        },
        "vmatrix" => EnvKind::Matrix {
            left: Some("|"),
            right: Some("|"),
            small: false,
        },
        "Vmatrix" => EnvKind::Matrix {
            left: Some("‖"),
            right: Some("‖"),
            small: false,
        },
        "cases" => EnvKind::Cases,
        "aligned" | "align" | "align*" | "alignedat" | "alignat" | "alignat*" | "split"
        | "flalign" | "flalign*" => EnvKind::Aligned,
        "gathered" | "gather" | "gather*" => EnvKind::Gathered,
        _ => return None,
    })
}

fn is_operator(name: &str) -> bool {
    matches!(
        name,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "arcsin"
            | "arccos"
            | "arctan"
            | "sinh"
            | "cosh"
            | "tanh"
            | "coth"
            | "log"
            | "ln"
            | "lg"
            | "exp"
            | "lim"
            | "limsup"
            | "liminf"
            | "max"
            | "min"
            | "sup"
            | "inf"
            | "det"
            | "dim"
            | "gcd"
            | "hom"
            | "ker"
            | "Pr"
            | "arg"
            | "deg"
            | "mod"
            | "bmod"
    )
}

/// The glyphs and whether they are italic for a TeX command name.
///
/// Lowercase Greek is italic in TeX math; uppercase is upright. The table is
/// sorted by command name so [`symbol`] can binary-search it.
fn symbol(name: &str) -> Option<(&'static str, bool)> {
    SYMBOLS
        .binary_search_by_key(&name, |&(command, _, _)| command)
        .ok()
        .map(|index| {
            let (_, glyph, italic) = SYMBOLS[index];
            (glyph, italic)
        })
}

const SYMBOLS: &[(&str, &str, bool)] = &[
    ("#", "#", false),
    ("$", "$", false),
    ("%", "%", false),
    ("&", "&", false),
    ("Delta", "Δ", false),
    ("Gamma", "Γ", false),
    ("Im", "ℑ", false),
    ("Lambda", "Λ", false),
    ("Leftarrow", "⇐", false),
    ("Omega", "Ω", false),
    ("Phi", "Φ", false),
    ("Pi", "Π", false),
    ("Psi", "Ψ", false),
    ("Re", "ℜ", false),
    ("Rightarrow", "⇒", false),
    ("Sigma", "Σ", false),
    ("Theta", "Θ", false),
    ("Upsilon", "Υ", false),
    ("Xi", "Ξ", false),
    ("_", "_", false),
    ("aleph", "ℵ", false),
    ("alpha", "α", true),
    ("angle", "∠", false),
    ("approx", "≈", false),
    ("ast", "∗", false),
    ("beta", "β", true),
    ("bullet", "•", false),
    ("cap", "∩", false),
    ("cdot", "·", false),
    ("cdots", "⋯", false),
    ("chi", "χ", true),
    ("circ", "∘", false),
    ("colon", ":", false),
    ("cup", "∪", false),
    ("degree", "°", false),
    ("delta", "δ", true),
    ("div", "÷", false),
    ("dots", "…", false),
    ("ell", "ℓ", false),
    ("emptyset", "∅", false),
    ("epsilon", "ε", true),
    ("equiv", "≡", false),
    ("eta", "η", true),
    ("exists", "∃", false),
    ("forall", "∀", false),
    ("gamma", "γ", true),
    ("ge", "≥", false),
    ("geq", "≥", false),
    ("gets", "←", false),
    ("hbar", "ℏ", false),
    ("in", "∈", false),
    ("infty", "∞", false),
    ("int", "∫", false),
    ("iota", "ι", true),
    ("kappa", "κ", true),
    ("lVert", "‖", false),
    ("lambda", "λ", true),
    ("land", "∧", false),
    ("langle", "⟨", false),
    ("lbrace", "{", false),
    ("lceil", "⌈", false),
    ("ldots", "…", false),
    ("le", "≤", false),
    ("leftarrow", "←", false),
    ("leftrightarrow", "↔", false),
    ("leq", "≤", false),
    ("lfloor", "⌊", false),
    ("lnot", "¬", false),
    ("lor", "∨", false),
    ("lvert", "|", false),
    ("mapsto", "↦", false),
    ("mid", "|", false),
    ("mp", "∓", false),
    ("mu", "μ", true),
    ("nabla", "∇", false),
    ("ne", "≠", false),
    ("neg", "¬", false),
    ("neq", "≠", false),
    ("ni", "∋", false),
    ("notin", "∉", false),
    ("nu", "ν", true),
    ("oint", "∮", false),
    ("omega", "ω", true),
    ("oplus", "⊕", false),
    ("otimes", "⊗", false),
    ("parallel", "∥", false),
    ("partial", "∂", false),
    ("perp", "⊥", false),
    ("phi", "φ", true),
    ("pi", "π", true),
    ("pm", "±", false),
    ("prime", "′", false),
    ("prod", "∏", false),
    ("propto", "∝", false),
    ("psi", "ψ", true),
    ("rVert", "‖", false),
    ("rangle", "⟩", false),
    ("rbrace", "}", false),
    ("rceil", "⌉", false),
    ("rfloor", "⌋", false),
    ("rho", "ρ", true),
    ("rightarrow", "→", false),
    ("rvert", "|", false),
    ("setminus", "∖", false),
    ("sigma", "σ", true),
    ("sim", "∼", false),
    ("star", "⋆", false),
    ("subset", "⊂", false),
    ("subseteq", "⊆", false),
    ("sum", "∑", false),
    ("supset", "⊃", false),
    ("supseteq", "⊇", false),
    ("tau", "τ", true),
    ("theta", "θ", true),
    ("times", "×", false),
    ("to", "→", false),
    ("upsilon", "υ", true),
    ("varepsilon", "ε", true),
    ("varphi", "φ", true),
    ("vartheta", "ϑ", true),
    ("vert", "|", false),
    ("xi", "ξ", true),
    ("zeta", "ζ", true),
    ("{", "{", false),
    ("|", "|", false),
    ("}", "}", false),
];

/// A measured piece of a formula, in local coordinates around its baseline.
#[derive(Clone)]
struct Measured {
    width: f32,
    ascent: f32,
    descent: f32,
    items: Vec<MathItem>,
}

impl Measured {
    fn height(&self) -> f32 {
        self.ascent + self.descent
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        for item in &mut self.items {
            match item {
                MathItem::Text { pos, .. } => *pos += vec2(dx, dy),
                MathItem::Rule { rect } | MathItem::Image { rect, .. } => {
                    *rect = rect.translate(vec2(dx, dy));
                }
            }
        }
    }
}

fn measure_row(ui: &Ui, children: &[MathNode], size: f32, color: Color32) -> Measured {
    let mut width = 0.0f32;
    let mut ascent = 0.0f32;
    let mut descent = 0.0f32;
    let mut items = Vec::new();
    for (index, child) in children.iter().enumerate() {
        if let MathNode::Space(em) = child {
            width = (width + em * size).max(0.0);
            continue;
        }
        let mut part = measure(ui, child, size, color);
        let (left_pad, right_pad) = match child {
            MathNode::Symbol { spaced: true, .. } => (0.16, 0.16),
            MathNode::Operator(_) => (0.1, 0.1),
            _ => (0.0, 0.0),
        };
        let left_pad = if index == 0 || matches!(children[index - 1], MathNode::Space(_)) {
            0.0
        } else {
            left_pad * size
        };
        let right_pad =
            if index + 1 == children.len() || matches!(children[index + 1], MathNode::Space(_)) {
                0.0
            } else {
                right_pad * size
            };
        part.translate(width + left_pad, 0.0);
        width += left_pad + part.width + right_pad;
        ascent = ascent.max(part.ascent);
        descent = descent.max(part.descent);
        items.extend(part.items);
    }
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

fn measure_text(ui: &Ui, text: &str, style: GlyphStyle, size: f32, color: Color32) -> Measured {
    let galley = text_galley(ui, text, size, color, style);
    let (ascent, descent) = metrics(&galley);
    Measured {
        width: galley.size().x,
        ascent,
        descent,
        items: vec![MathItem::Text {
            pos: pos2(0.0, -ascent),
            galley,
        }],
    }
}

fn measure_fraction(
    ui: &Ui,
    numerator: &MathNode,
    denominator: &MathNode,
    size: f32,
    color: Color32,
) -> Measured {
    let axis = size * 0.28;
    let gap = size * 0.1;
    let rule = (size * 0.05).max(1.0);
    let mut numerator = measure(ui, numerator, size * 0.92, color);
    let mut denominator = measure(ui, denominator, size * 0.92, color);
    let width = numerator.width.max(denominator.width) + size * 0.25;
    numerator.translate(
        (width - numerator.width) / 2.0,
        -(axis + gap + numerator.descent),
    );
    denominator.translate(
        (width - denominator.width) / 2.0,
        -axis + gap + denominator.ascent,
    );
    let ascent = axis + gap + numerator.ascent + numerator.descent;
    let descent = -axis + gap + denominator.ascent + denominator.descent;
    let mut items = numerator.items;
    items.extend(denominator.items);
    items.push(MathItem::Rule {
        rect: Rect::from_min_size(
            pos2(size * 0.05, -axis - rule / 2.0),
            vec2(width - size * 0.1, rule),
        ),
    });
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

fn measure_radical(ui: &Ui, arg: &MathNode, size: f32, color: Color32) -> Measured {
    let mut inner = measure(ui, arg, size, color);
    let pad = size * 0.12;
    let target = inner.height() + pad;
    // The radical glyph is scaled so it spans the radicand.
    let probe = text_galley(ui, "√", size, color, GlyphStyle::UPRIGHT);
    let (probe_ascent, probe_descent) = metrics(&probe);
    let ratio = ((probe_ascent + probe_descent) / size).max(0.01);
    let radical_size = (target / ratio).clamp(size * 0.8, size * 4.0);
    let radical = text_galley(ui, "√", radical_size, color, GlyphStyle::UPRIGHT);
    let (_, radical_descent) = metrics(&radical);
    let glyph_width = radical.size().x * 0.8;
    inner.translate(glyph_width, 0.0);
    let width = glyph_width + inner.width;
    let ascent = inner.ascent + pad;
    let descent = inner.descent.max(radical_descent);
    let mut items = vec![MathItem::Text {
        pos: pos2(0.0, inner.descent - radical_descent),
        galley: radical,
    }];
    items.extend(inner.items);
    items.push(MathItem::Rule {
        rect: Rect::from_min_size(
            pos2(glyph_width * 0.8, -ascent),
            vec2(width - glyph_width * 0.8, (size * 0.05).max(1.0)),
        ),
    });
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

fn measure_sqrt_index(
    ui: &Ui,
    arg: &MathNode,
    index: &MathNode,
    size: f32,
    color: Color32,
) -> Measured {
    let base = measure_radical(ui, arg, size, color);
    let mut index = measure(ui, index, size * 0.6, color);
    let extra = (index.ascent * 0.65).max(size * 0.12);
    let ascent = base.ascent + extra;
    let descent = base.descent + extra;
    let index_x = index.width * 0.65;
    let index_baseline = -ascent + size * 0.02 + index.ascent;
    index.translate(0.0, index_baseline);
    let mut base = base;
    base.translate(index_x, extra);
    let mut items = base.items;
    items.extend(index.items);
    Measured {
        width: index_x + base.width,
        ascent,
        descent,
        items,
    }
}

fn measure_overline(ui: &Ui, body: &MathNode, under: bool, size: f32, color: Color32) -> Measured {
    let inner = measure(ui, body, size, color);
    let gap = size * 0.1;
    let rule = (size * 0.05).max(1.0);
    let width = inner.width;
    let ascent = inner.ascent + if under { 0.0 } else { gap + rule };
    let descent = inner.descent + if under { gap + rule } else { 0.0 };
    let mut items = inner.items;
    if under {
        items.push(MathItem::Rule {
            rect: Rect::from_min_size(pos2(0.0, inner.descent + gap), vec2(width, rule)),
        });
    } else {
        items.push(MathItem::Rule {
            rect: Rect::from_min_size(pos2(0.0, -(inner.ascent + gap + rule)), vec2(width, rule)),
        });
    }
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

fn measure_accent(ui: &Ui, body: &MathNode, glyph: &str, size: f32, color: Color32) -> Measured {
    let inner = measure(ui, body, size, color);
    let accent_size = size * 0.8;
    let accent = text_galley(ui, glyph, accent_size, color, GlyphStyle::UPRIGHT);
    let (accent_ascent, accent_descent) = metrics(&accent);
    let accent_width = accent.size().x;
    let gap = size * 0.05;
    let x = (inner.width - accent_width) / 2.0;
    let mut items = inner.items;
    items.push(MathItem::Text {
        pos: pos2(x, -(inner.ascent + gap + accent_ascent + accent_descent)),
        galley: accent,
    });
    Measured {
        width: inner.width.max(accent_width),
        ascent: inner.ascent + gap + accent_ascent + accent_descent,
        descent: inner.descent,
        items,
    }
}

fn measure_binom(
    ui: &Ui,
    top: &MathNode,
    bottom: &MathNode,
    size: f32,
    color: Color32,
) -> Measured {
    let inner_size = size * 0.92;
    let gap = size * 0.08;
    let mut top = measure(ui, top, inner_size, color);
    let mut bottom = measure(ui, bottom, inner_size, color);
    let width = top.width.max(bottom.width) + size * 0.15;
    let content_height = top.height() + gap + bottom.height();
    let axis = size * 0.28;
    let ascent = content_height / 2.0 + axis;
    let descent = (content_height - ascent).max(0.0);
    top.translate((width - top.width) / 2.0, -ascent + top.ascent);
    let bottom_top = -ascent + top.height() + gap;
    bottom.translate((width - bottom.width) / 2.0, bottom_top + bottom.ascent);
    let mut items = top.items;
    items.extend(bottom.items);
    let content = Measured {
        width,
        ascent,
        descent,
        items,
    };
    wrap_delimiters(ui, content, Some("("), Some(")"), size, color)
}

fn measure_stack(
    ui: &Ui,
    base: &MathNode,
    annotation: &MathNode,
    above: bool,
    size: f32,
    color: Color32,
) -> Measured {
    let mut base = measure(ui, base, size, color);
    let mut annotation = measure(ui, annotation, size * 0.7, color);
    let gap = size * 0.1;
    let width = base.width.max(annotation.width);
    let (base_ascent, base_descent) = (base.ascent, base.descent);
    let annotation_ascent = annotation.ascent;
    let annotation_descent = annotation.descent;
    let (ascent, descent, annotation_y) = if above {
        (
            base_ascent + gap + annotation_ascent + annotation_descent,
            base_descent,
            -(base_ascent + gap + annotation_descent),
        )
    } else {
        (
            base_ascent,
            base_descent + gap + annotation_ascent + annotation_descent,
            base_descent + gap + annotation_ascent,
        )
    };
    base.translate((width - base.width) / 2.0, 0.0);
    annotation.translate((width - annotation.width) / 2.0, annotation_y);
    let mut items = base.items;
    items.extend(annotation.items);
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

fn measure_script(
    ui: &Ui,
    base: &MathNode,
    sup: Option<&MathNode>,
    sub: Option<&MathNode>,
    size: f32,
    color: Color32,
) -> Measured {
    let base = measure(ui, base, size, color);
    let (base_width, base_ascent, base_descent) = (base.width, base.ascent, base.descent);
    let script_size = size * 0.7;
    let sup = sup.map(|node| measure(ui, node, script_size, color));
    let sub = sub.map(|node| measure(ui, node, script_size, color));
    let script_width = sup
        .as_ref()
        .map_or(0.0, |sup| sup.width)
        .max(sub.as_ref().map_or(0.0, |sub| sub.width));
    let gap = size * 0.05;
    let mut ascent = base_ascent;
    let mut descent = base_descent;
    let mut items = base.items;
    if let Some(mut sup) = sup {
        let dy = -(base_ascent * 0.5).max(size * 0.4) - sup.descent;
        sup.translate(base_width + gap, dy);
        ascent = ascent.max(sup.ascent - dy);
        items.extend(sup.items);
    }
    if let Some(mut sub) = sub {
        let dy = (base_descent * 0.5).max(size * 0.1) + sub.ascent;
        sub.translate(base_width + gap, dy);
        descent = descent.max(sub.descent + dy);
        items.extend(sub.items);
    }
    Measured {
        width: base_width + script_width + gap,
        ascent,
        descent,
        items,
    }
}

fn measure(ui: &Ui, node: &MathNode, size: f32, color: Color32) -> Measured {
    match node {
        MathNode::Row(children) => measure_row(ui, children, size, color),
        MathNode::Space(em) => Measured {
            width: (em * size).max(0.0),
            ascent: 0.0,
            descent: 0.0,
            items: Vec::new(),
        },
        MathNode::Operator(name) => measure_text(ui, name, GlyphStyle::UPRIGHT, size, color),
        MathNode::Symbol { text, style, .. } => measure_text(ui, text, *style, size, color),
        MathNode::Fraction(numerator, denominator) => {
            measure_fraction(ui, numerator, denominator, size, color)
        }
        MathNode::Sqrt(arg) => measure_radical(ui, arg, size, color),
        MathNode::SqrtIndex { arg, index } => measure_sqrt_index(ui, arg, index, size, color),
        MathNode::Overline { body, under } => measure_overline(ui, body, *under, size, color),
        MathNode::Accent { body, glyph } => measure_accent(ui, body, glyph, size, color),
        MathNode::Binom { top, bottom } => measure_binom(ui, top, bottom, size, color),
        MathNode::Stack {
            base,
            annotation,
            above,
        } => measure_stack(ui, base, annotation, *above, size, color),
        MathNode::Phantom {
            body,
            keep_width,
            keep_height,
        } => {
            let inner = measure(ui, body, size, color);
            Measured {
                width: if *keep_width { inner.width } else { 0.0 },
                ascent: if *keep_height { inner.ascent } else { 0.0 },
                descent: if *keep_height { inner.descent } else { 0.0 },
                items: Vec::new(),
            }
        }
        MathNode::Smash {
            body,
            keep_ascent,
            keep_descent,
        } => {
            let mut inner = measure(ui, body, size, color);
            if !keep_ascent {
                inner.ascent = 0.0;
            }
            if !keep_descent {
                inner.descent = 0.0;
            }
            inner
        }
        MathNode::Environment {
            kind,
            rows,
            row_gaps,
        } => measure_environment(ui, *kind, rows, row_gaps, size, color),
        MathNode::Script { base, sup, sub } => {
            measure_script(ui, base, sup.as_deref(), sub.as_deref(), size, color)
        }
    }
}

fn column_align(kind: EnvKind, column: usize) -> ColumnAlign {
    match kind {
        EnvKind::Matrix { .. } | EnvKind::Gathered => ColumnAlign::Center,
        EnvKind::Cases => ColumnAlign::Left,
        EnvKind::Aligned => {
            if column.is_multiple_of(2) {
                ColumnAlign::Right
            } else {
                ColumnAlign::Left
            }
        }
    }
}

struct EnvironmentGeometry {
    unit: f32,
    column_gap: f32,
    row_gap: f32,
    left: Option<&'static str>,
    right: Option<&'static str>,
}

fn environment_geometry(kind: EnvKind, size: f32) -> EnvironmentGeometry {
    let (unit, left, right) = match kind {
        EnvKind::Matrix { left, right, small } => {
            (if small { size * 0.78 } else { size }, left, right)
        }
        EnvKind::Cases => (size, Some("{"), None),
        EnvKind::Aligned | EnvKind::Gathered => (size, None, None),
    };
    let column_gap = match kind {
        EnvKind::Gathered => unit * 0.8,
        _ => unit * 0.7,
    };
    let row_gap = match kind {
        EnvKind::Aligned => unit * 0.25,
        _ => unit * 0.35,
    };
    EnvironmentGeometry {
        unit,
        column_gap,
        row_gap,
        left,
        right,
    }
}

fn measure_environment_cells(
    ui: &Ui,
    rows: &[Vec<MathNode>],
    unit: f32,
    color: Color32,
) -> Vec<Vec<Measured>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|node| measure(ui, node, unit, color))
                .collect()
        })
        .collect()
}

fn environment_column_widths(cells: &[Vec<Measured>]) -> Vec<f32> {
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0.0f32; columns];
    for row in cells {
        for (column, cell) in row.iter().enumerate() {
            widths[column] = widths[column].max(cell.width);
        }
    }
    widths
}

struct EnvironmentRows {
    ascents: Vec<f32>,
    tops: Vec<f32>,
    height: f32,
}

fn environment_rows(
    cells: &[Vec<Measured>],
    row_gaps: &[f32],
    geometry: &EnvironmentGeometry,
) -> EnvironmentRows {
    let mut ascents = Vec::with_capacity(cells.len());
    let mut descents = Vec::with_capacity(cells.len());
    for row in cells {
        let mut ascent = row.iter().map(|cell| cell.ascent).fold(0.0f32, f32::max);
        let mut descent = row.iter().map(|cell| cell.descent).fold(0.0f32, f32::max);
        if ascent + descent <= 0.0 {
            ascent = geometry.unit * 0.75;
            descent = geometry.unit * 0.25;
        }
        ascents.push(ascent);
        descents.push(descent);
    }
    let mut tops = Vec::with_capacity(cells.len());
    let mut top = 0.0f32;
    for index in 0..cells.len() {
        tops.push(top);
        top += ascents[index] + descents[index];
        if index + 1 < cells.len() {
            let extra = row_gaps.get(index).copied().unwrap_or(0.0);
            top += (geometry.row_gap + extra * geometry.unit).max(0.0);
        }
    }
    EnvironmentRows {
        ascents,
        tops,
        height: top,
    }
}

fn environment_items(
    cells: &[Vec<Measured>],
    geometry: &EnvironmentGeometry,
    widths: &[f32],
    rows: &EnvironmentRows,
    ascent: f32,
    kind: EnvKind,
) -> Vec<MathItem> {
    let mut items = Vec::new();
    for (row_index, row) in cells.iter().enumerate() {
        let mut x = 0.0f32;
        let baseline = -ascent + rows.tops[row_index] + rows.ascents[row_index];
        for (column, mut cell) in row.iter().cloned().enumerate() {
            let width = widths[column];
            let offset = match column_align(kind, column) {
                ColumnAlign::Left => 0.0,
                ColumnAlign::Center => (width - cell.width) / 2.0,
                ColumnAlign::Right => width - cell.width,
            };
            cell.translate(x + offset, baseline);
            items.extend(cell.items);
            x += width + geometry.column_gap;
        }
    }
    items
}

fn measure_environment(
    ui: &Ui,
    kind: EnvKind,
    rows: &[Vec<MathNode>],
    row_gaps: &[f32],
    size: f32,
    color: Color32,
) -> Measured {
    let geometry = environment_geometry(kind, size);
    let cells = measure_environment_cells(ui, rows, geometry.unit, color);
    let widths = environment_column_widths(&cells);
    let row_layout = environment_rows(&cells, row_gaps, &geometry);
    let content_width = if widths.is_empty() {
        0.0
    } else {
        widths.iter().sum::<f32>() + geometry.column_gap * (widths.len() - 1) as f32
    };
    let axis = geometry.unit * 0.28;
    let ascent = row_layout.height / 2.0 + axis;
    let descent = (row_layout.height - ascent).max(0.0);
    let items = environment_items(&cells, &geometry, &widths, &row_layout, ascent, kind);
    let content = Measured {
        width: content_width,
        ascent,
        descent,
        items,
    };
    wrap_delimiters(
        ui,
        content,
        geometry.left,
        geometry.right,
        geometry.unit,
        color,
    )
}

fn measure_delimiter(
    ui: &Ui,
    glyph: &str,
    target_height: f32,
    size: f32,
    color: Color32,
) -> Measured {
    let probe = text_galley(ui, glyph, size, color, GlyphStyle::UPRIGHT);
    let (probe_ascent, probe_descent) = metrics(&probe);
    let ratio = ((probe_ascent + probe_descent) / size).max(0.01);
    let glyph_size = (target_height / ratio).clamp(size * 0.8, size * 8.0);
    let galley = text_galley(ui, glyph, glyph_size, color, GlyphStyle::UPRIGHT);
    let (ascent, descent) = metrics(&galley);
    Measured {
        width: galley.size().x,
        ascent,
        descent,
        items: vec![MathItem::Text {
            pos: pos2(0.0, -ascent),
            galley,
        }],
    }
}

fn wrap_delimiters(
    ui: &Ui,
    content: Measured,
    left: Option<&str>,
    right: Option<&str>,
    size: f32,
    color: Color32,
) -> Measured {
    if left.is_none() && right.is_none() {
        return content;
    }
    let target_height = content.height() + size * 0.1;
    let gap = size * 0.08;
    let left_delimiter = left.map(|glyph| measure_delimiter(ui, glyph, target_height, size, color));
    let right_delimiter =
        right.map(|glyph| measure_delimiter(ui, glyph, target_height, size, color));
    let left_space = left_delimiter
        .as_ref()
        .map_or(0.0, |delimiter| delimiter.width + gap);
    let right_space = right_delimiter
        .as_ref()
        .map_or(0.0, |delimiter| delimiter.width + gap);
    let width = left_space + content.width + right_space;
    let axis = size * 0.28;
    let mut ascent = content.ascent;
    let mut descent = content.descent;
    let mut items = Vec::new();
    let mut content = content;
    content.translate(left_space, 0.0);
    if let Some(mut delimiter) = left_delimiter {
        let dy = -axis - (delimiter.descent - delimiter.ascent) / 2.0;
        delimiter.translate(0.0, dy);
        ascent = ascent.max(delimiter.ascent - dy);
        descent = descent.max(delimiter.descent + dy);
        items.extend(delimiter.items);
    }
    items.extend(content.items);
    if let Some(mut delimiter) = right_delimiter {
        let dy = -axis - (delimiter.descent - delimiter.ascent) / 2.0;
        let dx = width - delimiter.width;
        delimiter.translate(dx, dy);
        ascent = ascent.max(delimiter.ascent - dy);
        descent = descent.max(delimiter.descent + dy);
        items.extend(delimiter.items);
    }
    Measured {
        width,
        ascent,
        descent,
        items,
    }
}

/// A one-line galley of `text` in the chosen UI font family.
fn text_galley(ui: &Ui, text: &str, size: f32, color: Color32, style: GlyphStyle) -> Arc<Galley> {
    let family = if style.mono {
        FontFamily::Monospace
    } else if style.bold {
        FontFamily::Name(crate::fonts::BOLD.into())
    } else {
        FontFamily::Proportional
    };
    let format = TextFormat {
        font_id: FontId::new(size, family),
        color,
        italics: style.italic,
        ..Default::default()
    };
    ui.fonts(|fonts| fonts.layout_job(LayoutJob::single_section(text.to_owned(), format)))
}

/// The ascent and descent of a single-line galley.
fn metrics(galley: &Galley) -> (f32, f32) {
    let height = galley.size().y;
    let ascent = galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first())
        .map_or(height * 0.8, |glyph| glyph.font_ascent)
        .min(height);
    (ascent, (height - ascent).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::{
        ColumnAlign, EnvKind, GlyphStyle, MAX_EXPANDED_CHARS, MAX_ROW_GAP_EM, MathItem, MathNode,
        column_align, expand_macro_body, parse, parse_row_gap,
    };
    use eframe::egui::{self, Color32};

    #[test]
    fn parses_fraction_and_scripts() {
        assert!(matches!(
            parse(r"\frac{a}{b}"),
            Some(MathNode::Fraction(..))
        ));
        assert!(matches!(
            parse("x^2"),
            Some(MathNode::Script { sup: Some(_), .. })
        ));
        assert!(matches!(
            parse("x_i^2"),
            Some(MathNode::Script {
                sup: Some(_),
                sub: Some(_),
                ..
            })
        ));
        assert!(matches!(parse(r"\sqrt{x}"), Some(MathNode::Sqrt(_))));
    }

    #[test]
    fn greek_commands_become_symbols() {
        let Some(MathNode::Row(nodes)) = parse(r"\alpha + \beta") else {
            panic!("expected a row");
        };
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, MathNode::Symbol { text, .. } if text == "α")),
            "{nodes:?}"
        );
    }

    #[test]
    fn text_commands_are_upright() {
        let Some(MathNode::Row(nodes)) = parse(r"\text{if}") else {
            panic!("expected a row");
        };
        assert!(
            nodes
                .iter()
                .all(|node| matches!(node, MathNode::Symbol { style, .. } if !style.italic)),
            "{nodes:?}"
        );
    }

    #[test]
    fn unknown_commands_keep_their_name() {
        assert_eq!(
            parse(r"\foo"),
            Some(MathNode::Symbol {
                text: "foo".to_owned(),
                style: GlyphStyle::UPRIGHT,
                spaced: false,
            })
        );
    }

    #[test]
    fn unbalanced_groups_do_not_parse() {
        assert_eq!(parse(r"\frac{a}{b"), None);
        assert_eq!(parse("a}"), None);
        assert_eq!(parse("x^"), None);
    }

    #[test]
    fn matrix_environments_parse_rows_columns_and_delimiters() {
        let Some(MathNode::Environment {
            kind,
            rows,
            row_gaps,
        }) = parse(r"\begin{pmatrix}1 & 2 \\ 3 & 4 \\[4pt] 5 & 6\end{pmatrix}")
        else {
            panic!("expected a pmatrix environment");
        };
        assert_eq!(
            kind,
            EnvKind::Matrix {
                left: Some("("),
                right: Some(")"),
                small: false,
            }
        );
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.len() == 2));
        assert_eq!(row_gaps.len(), 2);
        assert!((row_gaps[1] - 0.4).abs() < 1e-5);

        let kinds = [
            ("matrix", None, None, false),
            ("smallmatrix", None, None, true),
            ("pmatrix", Some("("), Some(")"), false),
            ("bmatrix", Some("["), Some("]"), false),
            ("Bmatrix", Some("{"), Some("}"), false),
            ("vmatrix", Some("|"), Some("|"), false),
            ("Vmatrix", Some("‖"), Some("‖"), false),
        ];
        for (name, left, right, small) in kinds {
            let tex = format!(r"\begin{{{name}}}a & b \\ c & d\end{{{name}}}");
            let Some(MathNode::Environment { kind, rows, .. }) = parse(&tex) else {
                panic!("{tex} did not parse");
            };
            assert_eq!(kind, EnvKind::Matrix { left, right, small });
            assert_eq!(rows.len(), 2, "{tex}");
            assert!(rows.iter().all(|row| row.len() == 2), "{tex}");
        }
    }

    #[test]
    fn cases_aligned_and_gathered_parse() {
        let Some(MathNode::Environment { kind, rows, .. }) =
            parse(r"\begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}")
        else {
            panic!("expected cases");
        };
        assert_eq!(kind, EnvKind::Cases);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.len() == 2));

        let Some(MathNode::Environment { kind, rows, .. }) =
            parse(r"\begin{aligned} a &= b & c &= d \\ e &= f \end{aligned}")
        else {
            panic!("expected aligned");
        };
        assert_eq!(kind, EnvKind::Aligned);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].len(), 4);

        let Some(MathNode::Environment { kind, rows, .. }) =
            parse(r"\begin{gathered} a+b \\ c+d \end{gathered}")
        else {
            panic!("expected gathered");
        };
        assert_eq!(kind, EnvKind::Gathered);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.len() == 1));

        assert!(matches!(
            parse(r"\begin{alignedat}{2} a &= b & c &= d \\ e &= f & g &= h \end{alignedat}"),
            Some(MathNode::Environment {
                kind: EnvKind::Aligned,
                ..
            })
        ));
        assert!(parse(r"\begin{align*}a&=b\end{align*}").is_some());
        assert!(parse(r"\begin{gather}a\\b\end{gather}").is_some());
        assert_eq!(column_align(EnvKind::Aligned, 0), ColumnAlign::Right);
        assert_eq!(column_align(EnvKind::Aligned, 1), ColumnAlign::Left);
        assert_eq!(column_align(EnvKind::Cases, 0), ColumnAlign::Left);
        assert_eq!(column_align(EnvKind::Gathered, 0), ColumnAlign::Center);
    }

    #[test]
    fn multiline_and_nested_environments_parse() {
        let tex = "\\begin{pmatrix}\r\n a & b \\\\\r\n c & d\r\n\\end{pmatrix}";
        let Some(MathNode::Environment { rows, .. }) = parse(tex) else {
            panic!("multiline/CRLF environment should parse");
        };
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.len() == 2));

        let Some(MathNode::Environment { rows, .. }) =
            parse(r"\begin{pmatrix}\begin{matrix}a&b\end{matrix} & c \\ d & e\end{pmatrix}")
        else {
            panic!("nested environment should parse");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].len(), 2);
        assert!(matches!(
            rows[0][0],
            MathNode::Environment {
                kind: EnvKind::Matrix { .. },
                ..
            }
        ));
    }

    #[test]
    fn unknown_or_broken_environments_are_rejected() {
        for tex in [
            r"\begin{foo}a\end{foo}",
            r"\begin{matrix}a\end{pmatrix}",
            r"\begin{matrix}a",
            r"\end{matrix}",
            r"\begin{matrix}a}{b\end{matrix}",
            r"\begin{matrix}\frac{a}{b\end{matrix}",
            r"\begin{matrix}\begin{foo}a\end{foo}\end{matrix}",
            r"\begin{alignedat}{0}a\end{alignedat}",
            r"\begin{alignedat}{10}a\end{alignedat}",
            r"\begin{matrix}a\\[1zz]b\end{matrix}",
        ] {
            assert_eq!(parse(tex), None, "{tex}");
        }
        assert!(parse_row_gap("4pt").is_some());
        assert!(parse_row_gap("bad").is_none());
    }

    #[test]
    fn sqrt_index_parses() {
        let Some(MathNode::SqrtIndex { arg, index }) = parse(r"\sqrt[3]{x}") else {
            panic!("expected an indexed root");
        };
        assert!(matches!(arg.as_ref(), MathNode::Symbol { text, .. } if text == "x"));
        assert!(matches!(index.as_ref(), MathNode::Symbol { text, .. } if text == "3"));
        assert!(matches!(parse(r"\sqrt{x}"), Some(MathNode::Sqrt(_))));
        assert_eq!(parse(r"\sqrt[3]"), None);
    }

    #[test]
    fn carriage_returns_are_whitespace() {
        let Some(MathNode::Row(nodes)) = parse("a\r\nb") else {
            panic!("expected a row");
        };
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, MathNode::Symbol { text, .. } if text == "a"))
        );
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, MathNode::Symbol { text, .. } if text == "b"))
        );
        assert!(
            nodes
                .iter()
                .all(|node| !matches!(node, MathNode::Symbol { text, .. } if text.contains('\r'))),
            "{nodes:?}"
        );
    }

    #[test]
    fn left_and_right_commands_are_invisible() {
        let Some(MathNode::Row(nodes)) = parse(r"\left( \frac{a}{b} \right)") else {
            panic!("expected a row");
        };
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, MathNode::Symbol { text, .. } if text == "("))
        );
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node, MathNode::Symbol { text, .. } if text == ")"))
        );
        assert!(
            nodes.iter().all(
                |node| !matches!(node, MathNode::Symbol { text, .. } if text == "left" || text == "right")
            ),
            "{nodes:?}"
        );
    }

    fn layout_in(tex: &str) -> Option<super::MathLayout> {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let mut layout = None;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                layout = Some(super::layout(ui, tex, 16.0, Color32::BLACK));
            });
        });
        layout.expect("layout ran")
    }

    #[test]
    fn font_commands_assign_styles() {
        let cases = [
            (r"\mathbf{x}", "x", true, false, false),
            (r"\mathbb{R}", "R", true, false, false),
            (r"\mathcal{F}", "F", false, true, false),
            (r"\mathit{d}", "d", false, true, false),
            (r"\mathrm{d}", "d", false, false, false),
            (r"\mathtt{q}", "q", false, false, true),
            (r"\boldsymbol{\alpha}", "α", true, true, false),
        ];
        for (tex, expected_text, bold, italic, mono) in cases {
            let Some(MathNode::Symbol { text, style, .. }) = parse(tex) else {
                panic!("{tex}: expected one symbol");
            };
            assert_eq!(text, expected_text, "{tex}");
            assert_eq!(style.bold, bold, "{tex}");
            assert_eq!(style.italic, italic, "{tex}");
            assert_eq!(style.mono, mono, "{tex}");
        }

        for tex in [r"\text{hi}", r"\operatorname{rank}", r"\mathrm{diff}"] {
            let Some(MathNode::Row(nodes)) = parse(tex) else {
                panic!("{tex}: expected a row");
            };
            assert!(
                nodes
                    .iter()
                    .all(|node| matches!(node, MathNode::Symbol { style, .. } if !style.italic)),
                "{tex}: {nodes:?}"
            );
        }

        let Some(MathNode::Script { base, sup, .. }) = parse(r"\mathbf{x^2}") else {
            panic!("expected a script");
        };
        assert!(
            matches!(base.as_ref(), MathNode::Symbol { style, .. } if style.bold && !style.italic)
        );
        assert!(
            matches!(sup.as_deref(), Some(MathNode::Symbol { style, .. }) if style.bold && !style.italic)
        );
    }

    #[test]
    fn accents_overline_binom_and_roots_parse() {
        for command in [
            "hat",
            "widehat",
            "bar",
            "vec",
            "tilde",
            "widetilde",
            "dot",
            "ddot",
            "check",
            "breve",
            "acute",
            "grave",
        ] {
            let tex = format!(r"\{command}{{x}}");
            assert!(
                matches!(
                    parse(&tex),
                    Some(MathNode::Accent { glyph, .. }) if !glyph.is_empty()
                ),
                "{tex}"
            );
        }
        assert!(matches!(
            parse(r"\overline{x}"),
            Some(MathNode::Overline { under: false, .. })
        ));
        assert!(matches!(
            parse(r"\underline{x}"),
            Some(MathNode::Overline { under: true, .. })
        ));
        for command in ["binom", "dbinom", "tbinom"] {
            let tex = format!(r"\{command}{{n}}{{k}}");
            let Some(MathNode::Binom { top, bottom }) = parse(&tex) else {
                panic!("{tex}: expected a binomial");
            };
            assert!(matches!(top.as_ref(), MathNode::Symbol { text, .. } if text == "n"));
            assert!(matches!(bottom.as_ref(), MathNode::Symbol { text, .. } if text == "k"));
        }
    }

    #[test]
    fn operator_names_are_upright_and_recognized() {
        let Some(MathNode::Row(nodes)) = parse(r"\sin x + \cos x") else {
            panic!("expected a row");
        };
        let operators: Vec<&str> = nodes
            .iter()
            .filter_map(|node| match node {
                MathNode::Operator(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(operators, ["sin", "cos"]);

        for name in [
            "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh",
            "tanh", "coth", "log", "ln", "lg", "exp", "lim", "limsup", "liminf", "max", "min",
            "sup", "inf", "det", "dim", "gcd", "hom", "ker", "Pr", "arg", "deg",
        ] {
            let tex = format!(r"\{name} x");
            let Some(MathNode::Row(nodes)) = parse(&tex) else {
                panic!("{tex}");
            };
            assert!(
                matches!(nodes.first(), Some(MathNode::Operator(found)) if found == name),
                "{tex}: {nodes:?}"
            );
        }

        let Some(MathNode::Row(nodes)) = parse(r"\lim_{n\to\infty} a_n") else {
            panic!("expected a row");
        };
        assert!(matches!(
            nodes.first(),
            Some(MathNode::Script { base, .. })
                if matches!(base.as_ref(), MathNode::Operator(name) if name == "lim")
        ));
    }

    #[test]
    fn newcommand_renewcommand_and_def_expand_arguments() {
        let Some(MathNode::Script { base, sup, .. }) = parse(r"\newcommand{\sq}[1]{#1^2}\sq{x}")
        else {
            panic!("expected expanded square");
        };
        assert!(matches!(base.as_ref(), MathNode::Symbol { text, .. } if text == "x"));
        assert!(matches!(sup.as_deref(), Some(MathNode::Symbol { text, .. }) if text == "2"));

        let Some(MathNode::Fraction(..)) = parse(r"\def\myfrac#1#2{\frac{#1}{#2}}\myfrac{a}{b}")
        else {
            panic!("expected expanded fraction");
        };
        let Some(MathNode::Fraction(..)) = parse(r"\newcommand{\wrap}[1]{\frac{#1}{2}}\wrap{a+b}")
        else {
            panic!("expected expanded braced fraction");
        };

        let Some(MathNode::Symbol { text, style, .. }) =
            parse(r"\newcommand{\R}{\mathbb{R}}\renewcommand{\R}{\mathcal{R}}\R")
        else {
            panic!("expected renewed macro");
        };
        assert_eq!(text, "R");
        assert!(style.italic && !style.bold);

        let Some(MathNode::Script { base, sup, .. }) =
            parse(r"\newcommand{\pow}[2][2]{#1^{#2}}\pow{x}")
        else {
            panic!("expected default argument");
        };
        assert!(matches!(base.as_ref(), MathNode::Symbol { text, .. } if text == "2"));
        assert!(matches!(sup.as_deref(), Some(MathNode::Symbol { text, .. }) if text == "x"));
        assert!(parse(r"\newcommand{\pow}[2][2]{#1^{#2}}\pow[3]{x}").is_some());

        let Some(MathNode::Environment { rows, .. }) = parse(
            r"\newcommand{\sq}[1]{#1^2}\begin{pmatrix}\sq{a}&\sq{b}\\\sq{c}&\sq{d}\end{pmatrix}",
        ) else {
            panic!("expected macro expansion inside a matrix");
        };
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| {
            row.iter()
                .all(|cell| matches!(cell, MathNode::Script { .. }))
        }));
    }

    #[test]
    fn invalid_macros_and_recursion_are_rejected() {
        for tex in [
            r"\def\loop{\loop}\loop",
            r"\def\a{\b\b}\def\b{\a\a}\a",
            r"\newcommand{\x}[1]{#1}\x",
            r"\newcommand{\x}{#1}",
            r"\newcommand{\x}[1]{#2}\x{a}",
            r"\def\bad#1#3{#1}",
            r"\newcommand{\x}[2][a]{#1#2}\x",
            r"\newcommand{\x}",
            r"\def\x",
        ] {
            assert_eq!(parse(tex), None, "{tex}");
        }
    }

    #[test]
    fn environment_layout_measures_rows_delimiters_and_rules() {
        let compact = layout_in(r"\begin{matrix}a\end{matrix}").expect("matrix layout");
        let spaced =
            layout_in(r"\begin{matrix}a\\[1em]b\end{matrix}").expect("spaced matrix layout");
        assert!(
            spaced.size.y > compact.size.y * 2.0,
            "compact={:?} spaced={:?}",
            compact.size,
            spaced.size
        );

        let matrix = layout_in(r"\begin{matrix}a&b\\c&d\end{matrix}").expect("matrix layout");
        let pmatrix = layout_in(r"\begin{pmatrix}a&b\\c&d\end{pmatrix}").expect("pmatrix layout");
        assert!(
            pmatrix.size.x > matrix.size.x + 4.0,
            "matrix={:?} pmatrix={:?}",
            matrix.size,
            pmatrix.size
        );
        assert!(
            pmatrix.size.y > matrix.size.y,
            "{:?} {:?}",
            pmatrix.size,
            matrix.size
        );
        assert!(pmatrix.baseline.is_finite());
        assert!(
            pmatrix
                .items
                .iter()
                .filter(|item| matches!(item, MathItem::Text { .. }))
                .count()
                > matrix
                    .items
                    .iter()
                    .filter(|item| matches!(item, MathItem::Text { .. }))
                    .count()
        );

        let fraction =
            layout_in(r"\begin{pmatrix}\frac{a}{b}&c\end{pmatrix}").expect("fraction cell");
        assert!(
            fraction
                .items
                .iter()
                .any(|item| matches!(item, MathItem::Rule { .. }))
        );
    }

    #[test]
    fn multiline_environments_layout_and_bad_input_returns_none() {
        for tex in [
            "\\begin{pmatrix}\na & b \\\\\nc & d\n\\end{pmatrix}",
            "\\begin{pmatrix}\r\na & b \\\\\r\nc & d\r\n\\end{pmatrix}",
            "\\begin{cases}\r\nx & x \\ge 0 \\\\\r\n-x & x < 0\r\n\\end{cases}",
            r"\begin{cases}x & x \ge 0 \\ -x & x < 0\end{cases}",
            r"\begin{aligned}a &= b & c &= d \\ e &= f\end{aligned}",
            r"\begin{gathered}a+b\\c+d\end{gathered}",
            "a\nb",
            "a\r\nb",
            "a \\\\ b",
            r"\sqrt[3]{x} + \overline{x} + \hat{x} + \binom{n}{k} + \sin x",
        ] {
            let rendered = layout_in(tex);
            let Some(rendered) = rendered else {
                panic!("{tex:?} did not layout");
            };
            assert!(rendered.size.x > 0.0 && rendered.size.y > 0.0, "{tex:?}");
            assert!(!rendered.items.is_empty(), "{tex:?}");
            assert!(rendered.size.x.is_finite() && rendered.size.y.is_finite());
        }

        for tex in ["", r"\begin{foo}x\end{foo}", r"\begin{matrix}x"] {
            assert!(layout_in(tex).is_none(), "{tex:?}");
        }
    }

    #[test]
    fn spaces_before_command_arguments_are_skipped() {
        let Some(MathNode::Fraction(numerator, denominator)) = parse(r"\frac {1} {2}") else {
            panic!("expected a fraction");
        };
        assert!(matches!(numerator.as_ref(), MathNode::Symbol { text, .. } if text == "1"));
        assert!(matches!(denominator.as_ref(), MathNode::Symbol { text, .. } if text == "2"));

        let Some(MathNode::Sqrt(arg)) = parse(r"\sqrt {x}") else {
            panic!("expected a square root");
        };
        assert!(matches!(arg.as_ref(), MathNode::Symbol { text, .. } if text == "x"));

        let Some(MathNode::SqrtIndex { arg, index }) = parse(r"\sqrt[3] {x}") else {
            panic!("expected an indexed root");
        };
        assert!(matches!(arg.as_ref(), MathNode::Symbol { text, .. } if text == "x"));
        assert!(matches!(index.as_ref(), MathNode::Symbol { text, .. } if text == "3"));

        let Some(MathNode::Row(nodes)) = parse(r"\text {if}") else {
            panic!("expected an upright row");
        };
        assert!(
            nodes
                .iter()
                .all(|node| matches!(node, MathNode::Symbol { style, .. } if !style.italic)),
            "{nodes:?}"
        );

        let Some(MathNode::Accent { body, .. }) = parse(r"\hat x") else {
            panic!("expected an accent");
        };
        assert!(matches!(body.as_ref(), MathNode::Symbol { text, .. } if text == "x"));

        let Some(MathNode::Row(nodes)) = parse(r"\text{a b}") else {
            panic!("expected a row with an internal space");
        };
        assert!(
            nodes.iter().any(|node| matches!(node, MathNode::Space(_))),
            "{nodes:?}"
        );
    }

    #[test]
    fn macro_expansion_checks_budget_before_allocating() {
        assert_eq!(expand_macro_body("ab#1", &["cd".to_owned()], 3), None);
        assert_eq!(
            expand_macro_body("ab#1", &["cd".to_owned()], 4),
            Some("abcd".to_owned())
        );
        assert_eq!(expand_macro_body("##", &[], 1), Some("#".to_owned()));
        assert_eq!(expand_macro_body("##", &[], 0), None);
        assert_eq!(
            expand_macro_body("#1#1", &["中".to_owned()], 2),
            Some("中中".to_owned())
        );
        assert_eq!(expand_macro_body("#1#1", &["中".to_owned()], 1), None);

        let make = |len: usize| format!("\\newcommand{{\\id}}[1]{{#1}}\\id{{{}}}", "x".repeat(len));
        assert!(parse(&make(MAX_EXPANDED_CHARS)).is_some());
        assert_eq!(parse(&make(MAX_EXPANDED_CHARS + 1)), None);

        let body = "#1".repeat(5_000);
        let arg = "x".repeat(1_000);
        assert_eq!(expand_macro_body(&body, &[arg], MAX_EXPANDED_CHARS), None);
        let long_literal = "x".repeat(MAX_EXPANDED_CHARS + 1);
        assert_eq!(
            expand_macro_body(&long_literal, &[], MAX_EXPANDED_CHARS),
            None
        );
    }

    #[test]
    fn deep_nesting_is_rejected_without_stack_overflow() {
        let braces = format!("{}x{}", "{".repeat(5_000), "}".repeat(5_000));
        assert_eq!(parse(&braces), None);

        let frac = format!("{}x{}", "\\frac{".repeat(4_000), "}{1}".repeat(4_000));
        assert_eq!(parse(&frac), None);

        let sqrt = format!("{}x{}", "\\sqrt{".repeat(4_000), "}".repeat(4_000));
        assert_eq!(parse(&sqrt), None);

        let env = format!(
            "{}x{}",
            "\\begin{matrix}".repeat(4_000),
            "\\end{matrix}".repeat(4_000)
        );
        assert_eq!(parse(&env), None);

        let unbraced = "\\frac ".repeat(5_000);
        assert_eq!(parse(&unbraced), None);

        let healthy = format!("{}x{}", "\\frac{".repeat(30), "}{1}".repeat(30));
        assert!(parse(&healthy).is_some());
    }

    #[test]
    fn row_gaps_are_bounded() {
        assert_eq!(parse_row_gap("100em"), Some(MAX_ROW_GAP_EM));
        assert_eq!(parse_row_gap("-100em"), Some(-MAX_ROW_GAP_EM));
        assert_eq!(parse_row_gap("101em"), None);
        assert_eq!(parse_row_gap("-101em"), None);
        assert_eq!(parse_row_gap("99999999em"), None);
        assert_eq!(parse(r"\begin{matrix}a\\[99999999em]b\end{matrix}"), None);
        let bounded = layout_in(r"\begin{matrix}a\\[100em]b\end{matrix}").expect("bounded gap");
        assert!(bounded.size.y.is_finite() && bounded.size.y < 4_000.0);
        assert!(layout_in(r"\begin{matrix}a\\[101em]b\end{matrix}").is_none());
    }
    #[test]
    fn stack_phantom_smash_and_substack_parse_and_layout() {
        for (tex, above) in [
            (r"\overset{a}{b}", true),
            (r"\underset{a}{b}", false),
            (r"\stackrel{!}{=}", true),
        ] {
            match parse(tex) {
                Some(MathNode::Stack { above: got, .. }) => assert_eq!(got, above, "{tex}"),
                other => panic!("{tex}: expected a Stack node, got {other:?}"),
            }
            let layout = layout_in(tex).expect("stack layout");
            assert!(layout.size.x > 0.0 && layout.size.y > 0.0, "{tex}");
        }
        let base = layout_in("b").expect("base layout");
        let over = layout_in(r"\overset{a}{b}").expect("overset layout");
        let under = layout_in(r"\underset{a}{b}").expect("underset layout");
        assert!(over.size.y > base.size.y);
        assert!(under.size.y > base.size.y);
        assert!(over.items.len() > base.items.len());
        assert!(under.items.len() > base.items.len());

        let phantom = layout_in(r"\phantom{xyz}").expect("phantom layout");
        assert!(phantom.size.x > 0.0 && phantom.size.y > 0.0);
        assert!(phantom.items.is_empty());
        let y = layout_in("y").expect("y layout");
        let h = layout_in(r"\hphantom{xyz}y").expect("hphantom layout");
        assert!(h.size.x > y.size.x);
        assert!((h.size.y - y.size.y).abs() < 0.5);
        let v = layout_in(r"\vphantom{\frac{1}{x}}y").expect("vphantom layout");
        assert!(v.size.y > y.size.y);
        assert!((v.size.x - y.size.x).abs() < 0.5);

        assert!(matches!(
            parse(r"\smash{\frac{1}{2}}"),
            Some(MathNode::Smash {
                keep_ascent: false,
                keep_descent: false,
                ..
            })
        ));
        assert!(matches!(
            parse(r"\smash[t]{\frac{1}{2}}"),
            Some(MathNode::Smash {
                keep_ascent: true,
                keep_descent: false,
                ..
            })
        ));
        assert!(matches!(
            parse(r"\smash[b]{\frac{1}{2}}"),
            Some(MathNode::Smash {
                keep_ascent: false,
                keep_descent: true,
                ..
            })
        ));
        assert_eq!(parse(r"\smash[z]{x}"), None);
        let tall = layout_in(r"\frac{1}{\frac{1}{x}}").expect("tall fraction");
        let smashed = layout_in(r"\smash{\frac{1}{\frac{1}{x}}}y").expect("smashed row");
        assert!(smashed.size.y < tall.size.y + y.size.y);

        let Some(MathNode::Environment {
            kind: EnvKind::Gathered,
            rows,
            ..
        }) = parse(r"\substack{a\\b}")
        else {
            panic!("expected a gathered substack");
        };
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.len() == 1));
        assert!(parse(r"\substack{a\\\begin{pmatrix}1&2\\3&4\end{pmatrix}}").is_some());
        assert!(layout_in(r"x_{\substack{a\\b}}").is_some());
        assert_eq!(parse(r"\substack{a\\b"), None);
        assert_eq!(parse(r"\substack{a\end{b}}"), None);
    }

    #[test]
    fn extended_aliases_and_environment_alignments_parse() {
        for (tex, expected) in [
            (r"\dots", "…"),
            (r"\lnot", "¬"),
            (r"\gets", "←"),
            (r"\mid", "|"),
            (r"\colon", ":"),
        ] {
            let Some(MathNode::Symbol { text, .. }) = parse(tex) else {
                panic!("{tex}: expected a symbol");
            };
            assert_eq!(text, expected, "{tex}");
        }
        assert!(matches!(
            parse(r"\dfrac{a}{b}"),
            Some(MathNode::Fraction(..))
        ));
        for (command, bold, italic, mono) in [
            ("textrm", false, false, false),
            ("textnormal", false, false, false),
            ("textbf", true, false, false),
            ("textit", false, true, false),
            ("texttt", false, false, true),
        ] {
            let tex = format!(r"\{command}{{x}}");
            let Some(MathNode::Symbol { style, .. }) = parse(&tex) else {
                panic!("{tex}: expected a symbol");
            };
            assert_eq!(style.bold, bold, "{tex}");
            assert_eq!(style.italic, italic, "{tex}");
            assert_eq!(style.mono, mono, "{tex}");
        }
        for name in ["split", "flalign", "flalign*"] {
            let tex = format!(r"\begin{{{name}}}a&=b\\c&=d\end{{{name}}}");
            let Some(MathNode::Environment {
                kind: EnvKind::Aligned,
                rows,
                ..
            }) = parse(&tex)
            else {
                panic!("{tex}: expected aligned");
            };
            assert_eq!(rows.len(), 2, "{tex}");
            assert!(rows.iter().all(|row| row.len() == 2), "{tex}");
        }
        assert!(layout_in(r"\begin{split}a&=b\\c&=d\end{split}").is_some());
    }
}
