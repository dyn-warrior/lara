//! LaraShape: the modelling language of Lara's 3D engine. Parts are built by piping a primitive through operations,
//! one statement per part, Z up, metres, angles in degrees:
//!
//! ```text
//! steel = material("steel", color=(0.6, 0.65, 0.72), metallic=0.9, roughness=0.3)
//! plate = block(4, 2, 0.4).soften(all, 0.05).minus(cylinder(0.5, 1)).minus(cylinder(0.2, 1), place=[(-1.5, -0.5, 0), (1.5, 0.5, 0)]).material(steel)
//! pin = cylinder(0.15, 1.2, base_z=0.2).rest_on(plate)
//! ```
//!
//! Scalars (`n = 6`), arithmetic and maths functions, `[expr for i in range(n)]` lists, and scene settings
//! (`camera(...)`, `lights(...)`, `world(...)`, `duration(...)`, `animate(...)`) are statements too. Parts whose
//! names start with `_` are helpers: they can be used but are not part of the scene. A script compiles to a `Scene`.

use crate::math::{v3, M3, V3};
use crate::scene::{PartOpts, Pivot, Scene};
use crate::shape::{Faces, Node};
use serde_json::{json, Value as J};
use std::collections::BTreeMap;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------
// Tokens and syntax

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Id(String),
    Sym(char),
    Pow,
    Eol,
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let mut out = vec![];
    let mut depth: i32 = 0;
    for (ln, line) in src.lines().enumerate() {
        let line_no = ln + 1;
        let mut cs = line.char_indices().peekable();
        while let Some(&(i, c)) = cs.peek() {
            if c == '#' {
                break;
            }
            if c.is_whitespace() {
                cs.next();
                continue;
            }
            if c.is_ascii_digit() || (c == '.' && line[i + 1..].starts_with(|d: char| d.is_ascii_digit())) {
                let mut j = i;
                while let Some(&(k, d)) = cs.peek() {
                    if d.is_ascii_digit() || d == '.' || d == 'e' || ((d == '-' || d == '+') && line[..k].ends_with('e')) {
                        j = k + d.len_utf8();
                        cs.next();
                    } else {
                        break;
                    }
                }
                let n: f64 = line[i..j].parse().map_err(|_| format!("line {line_no}: bad number {}", &line[i..j]))?;
                out.push((Tok::Num(n), line_no));
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let mut j = i;
                while let Some(&(k, d)) = cs.peek() {
                    if d.is_alphanumeric() || d == '_' {
                        j = k + d.len_utf8();
                        cs.next();
                    } else {
                        break;
                    }
                }
                out.push((Tok::Id(line[i..j].to_string()), line_no));
                continue;
            }
            if c == '"' || c == '\'' {
                cs.next();
                let mut s = String::new();
                let mut closed = false;
                for (_, d) in cs.by_ref() {
                    if d == c {
                        closed = true;
                        break;
                    }
                    s.push(d);
                }
                if !closed {
                    return Err(format!("line {line_no}: a text in quotes is not closed."));
                }
                out.push((Tok::Str(s), line_no));
                continue;
            }
            cs.next();
            if c == '*' && cs.peek().map(|p| p.1) == Some('*') {
                cs.next();
                out.push((Tok::Pow, line_no));
                continue;
            }
            if "()[]{}".contains(c) {
                depth += if "([{".contains(c) { 1 } else { -1 };
            }
            if !"()[],=+-*/%<>:{}.".contains(c) {
                return Err(format!("line {line_no}: unexpected character '{c}'."));
            }
            out.push((Tok::Sym(c), line_no));
        }
        // A statement goes on to the next line inside brackets, or when either line has a '.' at the join.
        let ends_with_dot = out.last().map(|t| t.0 == Tok::Sym('.')).unwrap_or(false);
        let next_starts_with_dot = src.lines().skip(ln + 1).find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).map(|l| l.trim_start().starts_with('.') && !l.trim_start()[1..].starts_with(|d: char| d.is_ascii_digit())).unwrap_or(false);
        if depth <= 0 && !ends_with_dot && !next_starts_with_dot && out.last().map(|t| t.0 != Tok::Eol).unwrap_or(false) {
            out.push((Tok::Eol, line_no));
        }
    }
    if out.last().map(|t| t.0 != Tok::Eol).unwrap_or(false) {
        let ln = out.last().map(|t| t.1).unwrap_or(0);
        out.push((Tok::Eol, ln));
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Expr {
    Num(f64),
    Str(String),
    Var(String),
    Tuple(Vec<Expr>),
    List(Vec<Expr>),
    Comp(Box<Expr>, String, Box<Expr>),
    Call(String, Vec<Expr>, Vec<(String, Expr)>),
    Chain(Box<Expr>, Vec<(String, Vec<Expr>, Vec<(String, Expr)>)>),
    Bin(char, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
}

#[derive(Clone, Debug)]
enum Stmt {
    Assign(String, Expr, usize),
    Def(String, Vec<(String, Option<Expr>)>, Expr),
    Do(Expr, usize),
}

struct P {
    t: Vec<(Tok, usize)>,
    i: usize,
}

impl P {
    fn peek(&self) -> &Tok {
        &self.t[self.i.min(self.t.len() - 1)].0
    }
    fn line(&self) -> usize {
        self.t[self.i.min(self.t.len() - 1)].1
    }
    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        self.i += 1;
        t
    }
    fn eat(&mut self, c: char) -> bool {
        if *self.peek() == Tok::Sym(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn want(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("line {}: expected '{c}' but found {}.", self.line(), show(self.peek())))
        }
    }
    fn stmts(&mut self) -> Result<Vec<Stmt>, String> {
        let mut out = vec![];
        while self.i < self.t.len() {
            if *self.peek() == Tok::Eol {
                self.i += 1;
                continue;
            }
            let line = self.line();
            // def name(a, b=1) = expr
            if *self.peek() == Tok::Id("def".into()) {
                self.i += 1;
                let Tok::Id(name) = self.next() else { return Err(format!("line {line}: def needs a name.")) };
                self.want('(')?;
                let mut params = vec![];
                while !self.eat(')') {
                    let Tok::Id(p) = self.next() else { return Err(format!("line {line}: def parameters are names.")) };
                    let default = if self.eat('=') { Some(self.expr()?) } else { None };
                    params.push((p, default));
                    self.eat(',');
                }
                self.want('=')?;
                let body = self.expr()?;
                out.push(Stmt::Def(name, params, body));
            } else if matches!(self.peek(), Tok::Id(_)) && self.t.get(self.i + 1).map(|t| t.0 == Tok::Sym('=')).unwrap_or(false) {
                let Tok::Id(name) = self.next() else { unreachable!() };
                self.i += 1;
                out.push(Stmt::Assign(name, self.expr()?, line));
            } else {
                out.push(Stmt::Do(self.expr()?, line));
            }
            if *self.peek() != Tok::Eol {
                return Err(format!("line {}: unexpected {} after the statement.", self.line(), show(self.peek())));
            }
        }
        Ok(out)
    }
    fn expr(&mut self) -> Result<Expr, String> {
        let first = self.sum()?;
        let mut ops = vec![];
        while self.eat('.') {
            let line = self.line();
            let Tok::Id(name) = self.next() else { return Err(format!("line {line}: after '.' comes a step such as minus(...) or shift(...).")) };
            let (args, kw) = if *self.peek() == Tok::Sym('(') { self.args()? } else { (vec![], vec![]) };
            ops.push((name, args, kw));
        }
        Ok(if ops.is_empty() { first } else { Expr::Chain(Box::new(first), ops) })
    }
    fn sum(&mut self) -> Result<Expr, String> {
        let mut l = self.product()?;
        loop {
            let c = match self.peek() {
                Tok::Sym(c @ ('+' | '-')) => *c,
                _ => return Ok(l),
            };
            self.i += 1;
            l = Expr::Bin(c, Box::new(l), Box::new(self.product()?));
        }
    }
    fn product(&mut self) -> Result<Expr, String> {
        let mut l = self.unary()?;
        loop {
            let c = match self.peek() {
                Tok::Sym(c @ ('*' | '/' | '%')) => *c,
                Tok::Pow => '^',
                _ => return Ok(l),
            };
            self.i += 1;
            l = Expr::Bin(c, Box::new(l), Box::new(self.unary()?));
        }
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.atom()
    }
    fn args(&mut self) -> Result<(Vec<Expr>, Vec<(String, Expr)>), String> {
        self.want('(')?;
        let (mut a, mut kw) = (vec![], vec![]);
        while !self.eat(')') {
            if let (Tok::Id(k), Some(Tok::Sym('='))) = (self.peek().clone(), self.t.get(self.i + 1).map(|t| t.0.clone())) {
                self.i += 2;
                kw.push((k, self.expr()?));
            } else {
                if !kw.is_empty() {
                    return Err(format!("line {}: plain values come before name=value settings.", self.line()));
                }
                a.push(self.expr()?);
            }
            if !self.eat(',') && *self.peek() != Tok::Sym(')') {
                return Err(format!("line {}: expected ',' or ')' but found {}.", self.line(), show(self.peek())));
            }
        }
        Ok((a, kw))
    }
    fn atom(&mut self) -> Result<Expr, String> {
        let line = self.line();
        match self.next() {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Id(name) => {
                // sharp:30 - an edge selector with an angle.
                if *self.peek() == Tok::Sym(':') {
                    if let Some(Tok::Num(n)) = self.t.get(self.i + 1).map(|t| t.0.clone()) {
                        self.i += 2;
                        return Ok(Expr::Var(format!("{name}:{n}")));
                    }
                }
                if *self.peek() == Tok::Sym('(') {
                    let (a, kw) = self.args()?;
                    Ok(Expr::Call(name, a, kw))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::Sym('(') => {
                let first = self.expr()?;
                if self.eat(')') {
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.eat(',') {
                    if *self.peek() == Tok::Sym(')') {
                        break;
                    }
                    items.push(self.expr()?);
                }
                self.want(')')?;
                Ok(Expr::Tuple(items))
            }
            Tok::Sym('[') => {
                if self.eat(']') {
                    return Ok(Expr::List(vec![]));
                }
                let first = self.expr()?;
                if *self.peek() == Tok::Id("for".into()) {
                    self.i += 1;
                    let Tok::Id(var) = self.next() else { return Err(format!("line {line}: [x for NAME in ...]")) };
                    if self.next() != Tok::Id("in".into()) {
                        return Err(format!("line {line}: [x for {var} in range(n)]"));
                    }
                    let src = self.expr()?;
                    self.want(']')?;
                    return Ok(Expr::Comp(Box::new(first), var, Box::new(src)));
                }
                let mut items = vec![first];
                while self.eat(',') {
                    if *self.peek() == Tok::Sym(']') {
                        break;
                    }
                    items.push(self.expr()?);
                }
                self.want(']')?;
                Ok(Expr::List(items))
            }
            t => Err(format!("line {line}: unexpected {}.", show(&t))),
        }
    }
}

fn show(t: &Tok) -> String {
    match t {
        Tok::Num(n) => format!("the number {n}"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Id(s) => format!("'{s}'"),
        Tok::Sym(c) => format!("'{c}'"),
        Tok::Pow => "'**'".into(),
        Tok::Eol => "the end of the line".into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Values

/// A repeatable number in [0, 1) from two whole numbers (SplitMix64).
fn hash01(i: i64, seed: i64) -> f64 {
    let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed as u64).wrapping_add(0x632B_E59B_D9B4_E019);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// A shape being built: the node, and the box it fills (found by probing, for on/align/z0 and reports).
#[derive(Clone, Debug)]
pub struct Shape {
    pub node: Node,
    pub opts: PartOpts,
}

fn bare(node: Node) -> Shape {
    Shape { node, opts: PartOpts { weighted: true, ..Default::default() } }
}

#[derive(Clone, Debug)]
enum Val {
    Num(f64),
    Str(String),
    Tup(Vec<Val>),
    List(Vec<Val>),
    Shape(Shape),
    /// A material, by its index.
    Mat(usize),
    /// An edge selector word for bevel (all, vertical, top_edge...).
    Word(String),
    Func(Arc<(Vec<(String, Option<Expr>)>, Expr)>),
    None,
}

fn kind(v: &Val) -> &'static str {
    match v {
        Val::Num(_) => "a number",
        Val::Str(_) => "a text",
        Val::Tup(_) => "a tuple",
        Val::List(_) => "a list",
        Val::Shape(_) => "a shape",
        Val::Mat(_) => "a material",
        Val::Word(_) => "a word",
        Val::Func(_) => "a function",
        Val::None => "nothing",
    }
}

/// The box a node fills: probed on a grid inside its bounding sphere, then refined along each axis.
pub fn extent(n: &Node) -> (V3, V3) {
    let (c, r) = n.bounds();
    let steps = 24;
    let (mut lo, mut hi) = (V3::splat(f64::MAX), V3::splat(f64::MIN));
    for i in 0..=steps {
        for j in 0..=steps {
            for k in 0..=steps {
                let p = c + v3(i as f64, j as f64, k as f64) * (2.0 * r / steps as f64) - V3::splat(r);
                let d = n.eval(p).d;
                if d < r / steps as f64 {
                    // The surface is within one cell: the extent reaches at least p minus the distance.
                    lo = lo.min(p - V3::splat(d.max(0.0)));
                    hi = hi.max(p + V3::splat(d.max(0.0)));
                }
            }
        }
    }
    if lo.x > hi.x {
        return (c, c);
    }
    // The probe only bounds the faces from inside: open the box by a cell, then walk each face back in.
    let cell = 2.0 * r / steps as f64;
    lo = lo - V3::splat(cell);
    hi = hi + V3::splat(cell);
    // Tighten each face by walking inwards until the shape is met.
    let mut tighten = |axis: usize, max_side: bool| {
        let get = |v: V3| [v.x, v.y, v.z][axis];
        let set = |v: &mut V3, x: f64| match axis {
            0 => v.x = x,
            1 => v.y = x,
            _ => v.z = x,
        };
        let (a, b) = (lo, hi);
        let mut best = if max_side { get(a) } else { get(b) };
        let samples = 16;
        for u in 0..=samples {
            for w in 0..=samples {
                let mut p = a + (b - a).mul(v3(u as f64 / samples as f64, w as f64 / samples as f64, 0.5));
                // Fill the two other axes; walk the chosen one from the face inwards.
                let others: Vec<usize> = (0..3).filter(|x| *x != axis).collect();
                let pick = |v: &mut V3, ax: usize, t: f64| {
                    let x = [a.x, a.y, a.z][ax] + ([b.x, b.y, b.z][ax] - [a.x, a.y, a.z][ax]) * t;
                    match ax {
                        0 => v.x = x,
                        1 => v.y = x,
                        _ => v.z = x,
                    }
                };
                pick(&mut p, others[0], u as f64 / samples as f64);
                pick(&mut p, others[1], w as f64 / samples as f64);
                let mut x = if max_side { get(b) } else { get(a) };
                let end = if max_side { get(a) } else { get(b) };
                for _ in 0..64 {
                    set(&mut p, x);
                    let d = n.eval(p).d;
                    if d < 1e-5 {
                        if max_side {
                            best = best.max(x);
                        } else {
                            best = best.min(x);
                        }
                        break;
                    }
                    x += if max_side { -d } else { d };
                    if (max_side && x < end) || (!max_side && x > end) {
                        break;
                    }
                }
            }
        }
        if max_side {
            set(&mut hi, best);
        } else {
            set(&mut lo, best);
        }
    };
    for axis in 0..3 {
        tighten(axis, false);
        tighten(axis, true);
    }
    (lo, hi)
}

fn moved(n: Node, by: V3) -> Node {
    Node::Transform(Box::new(n), M3::ID, by, 1.0)
}

fn turned(n: Node, deg: V3) -> Node {
    Node::Transform(Box::new(n), M3::euler(deg).transpose(), V3::ZERO, 1.0)
}

/// Soften a shape's edges by `w` while keeping its size: rounded boxes and cylinders, smooth cuts and joins.
fn soften(n: Node, w: f64) -> Node {
    match n {
        Node::Box(h, r) => Node::Box(h, r.max(w).min(h.x.min(h.y).min(h.z))),
        Node::Cylinder(r, h, round) => Node::Cylinder(r, h, round.max(w).min(r.min(h))),
        Node::Subtract(b, cuts, k) => Node::Subtract(Box::new(soften(*b, w)), cuts, k.max(w)),
        Node::Union(parts, k) => Node::Union(parts.into_iter().map(|p| soften(p, w)).collect(), k.max(w * 0.5)),
        Node::Transform(c, m, o, s) => Node::Transform(Box::new(soften(*c, w / s)), m, o, s),
        Node::Paint(c, m) => Node::Paint(Box::new(soften(*c, w)), m),
        Node::Mirror(c, a) => Node::Mirror(Box::new(soften(*c, w)), a),
        Node::Stretch(c, s) => Node::Stretch(Box::new(soften(*c, w)), s),
        other => other,
    }
}

// ---------------------------------------------------------------------------------------------
// Evaluation


/// The result of running a script: the scene, the parts in order, and notes for the author.
#[derive(Debug)]
pub struct Built {
    pub scene: Scene,
    pub parts: Vec<String>,
    pub notes: Vec<String>,
}

/// What a script may reach on disk (for `load`).
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The folder relative `import_mesh()` paths start from.
    pub root: Option<std::path::PathBuf>,
    /// No file access at all.
    pub no_fs: bool,
    /// Other folders `import_mesh()` may read.
    pub allow: Vec<std::path::PathBuf>,
}

#[derive(Clone)]
struct Ev {
    vars: BTreeMap<String, Val>,
    parts: Vec<String>,
    materials: Vec<(String, J)>,
    camera: serde_json::Map<String, J>,
    lights: J,
    world: serde_json::Map<String, J>,
    duration: f64,
    animate: BTreeMap<String, Vec<J>>,
    notes: Vec<String>,
    last: Option<String>,
    unit: (String, f64),
    smooth: Option<f64>,
    pivot: Option<Pivot>,
    /// Groups given by group("path", ["part", ...]).
    groups: BTreeMap<String, String>,
    checkpoints: BTreeMap<String, Box<Ev>>,
    history: Vec<Box<Ev>>,
    opts: Arc<Options>,
}

const PRIMS: &[&str] = &[
    "block", "cylinder", "cone", "ball", "ring", "hollow_cylinder", "pill", "ellipsoid", "lathe", "raise_outline", "rod", "arc_rod", "letters", "gear", "join", "blend_outlines", "screw", "sweep_along", "surface", "import_mesh", "figure",
];
const OPS: &[&str] = &[
    "plus", "minus", "overlap", "shift", "turn", "resize", "mirror", "repeat", "repeat_around", "hollow", "thicken", "soften", "smooth_surface", "round", "push_faces", "recess", "warp", "slice",
    "material", "color", "rest_on", "line_up", "drop_to", "smooth", "flat", "unwrap", "tangents", "vertex_paint", "simplify", "rebuild_mesh", "group", "anchor", "label_spot",
];

/// Round or chamfer the corners of a closed outline by `w`.
fn fillet(pts: &[[f64; 2]], w: f64, chamfer: bool) -> Vec<[f64; 2]> {
    let n = pts.len();
    let mut out = vec![];
    for i in 0..n {
        let (p, v, q) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (l1, l2) = ((p[0] - v[0]).hypot(p[1] - v[1]), (q[0] - v[0]).hypot(q[1] - v[1]));
        if l1 < 1e-12 || l2 < 1e-12 {
            out.push(v);
            continue;
        }
        let e1 = [(p[0] - v[0]) / l1, (p[1] - v[1]) / l1];
        let e2 = [(q[0] - v[0]) / l2, (q[1] - v[1]) / l2];
        let theta = (e1[0] * e2[0] + e1[1] * e2[1]).clamp(-1.0, 1.0).acos();
        if theta > 179f64.to_radians() || theta < 1e-3 {
            out.push(v);
            continue;
        }
        let mut t = if chamfer { w } else { w / (theta / 2.0).tan() };
        t = t.min(0.45 * l1).min(0.45 * l2);
        let p1 = [v[0] + e1[0] * t, v[1] + e1[1] * t];
        let p2 = [v[0] + e2[0] * t, v[1] + e2[1] * t];
        if chamfer {
            out.push(p1);
            out.push(p2);
            continue;
        }
        let bis = [(e1[0] + e2[0]), (e1[1] + e2[1])];
        let bl = bis[0].hypot(bis[1]).max(1e-12);
        let dist = t / (theta / 2.0).cos();
        let c = [v[0] + bis[0] / bl * dist, v[1] + bis[1] / bl * dist];
        let a1 = (p1[1] - c[1]).atan2(p1[0] - c[0]);
        let mut a2 = (p2[1] - c[1]).atan2(p2[0] - c[0]);
        while a2 - a1 > std::f64::consts::PI {
            a2 -= std::f64::consts::TAU;
        }
        while a1 - a2 > std::f64::consts::PI {
            a2 += std::f64::consts::TAU;
        }
        let r = ((p1[0] - c[0]).hypot(p1[1] - c[1]) + (p2[0] - c[0]).hypot(p2[1] - c[1])) / 2.0;
        let steps = 8;
        for k in 0..=steps {
            let a = a1 + (a2 - a1) * k as f64 / steps as f64;
            out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    }
    out
}

fn rect(hx: f64, hy: f64) -> Vec<[f64; 2]> {
    vec![[-hx, -hy], [hx, -hy], [hx, hy], [-hx, hy]]
}

/// Round or chamfer the vertical edges (the corners seen from above).
fn bevel_vertical(n: Node, w: f64, chamfer: bool) -> Node {
    match n {
        Node::Box(h, _) => Node::Extrude(Arc::new(fillet(&rect(h.x, h.y), w, chamfer)), h.z),
        Node::ChamferBox(h, _) => Node::Extrude(Arc::new(fillet(&rect(h.x, h.y), w, chamfer)), h.z),
        Node::Extrude(pts, half) => Node::Extrude(Arc::new(fillet(&pts, w, chamfer)), half),
        Node::Transform(c, m, o, s) if m.0[2][2].abs() > 0.999 => Node::Transform(Box::new(bevel_vertical(*c, w / s, chamfer)), m, o, s),
        Node::Paint(c, m) => Node::Paint(Box::new(bevel_vertical(*c, w, chamfer)), m),
        Node::Mirror(c, a) => Node::Mirror(Box::new(bevel_vertical(*c, w, chamfer)), a),
        Node::Subtract(b, cuts, k) => Node::Subtract(Box::new(bevel_vertical(*b, w, chamfer)), cuts, k),
        Node::Union(parts, k) => Node::Union(parts.into_iter().map(|p| bevel_vertical(p, w, chamfer)).collect(), k),
        Node::Rim(c, nr, o, ww, ch) => Node::Rim(Box::new(bevel_vertical(*c, w, chamfer)), nr, o, ww, ch),
        other => other,
    }
}

fn rims(n: Node, w: f64, chamfer: bool, top: bool, bottom: bool) -> Node {
    let (lo, hi) = extent(&n);
    let mut n = n;
    if top {
        n = Node::Rim(Box::new(n), v3(0.0, 0.0, 1.0), hi.z, w, chamfer);
    }
    if bottom {
        n = Node::Rim(Box::new(n), v3(0.0, 0.0, -1.0), -lo.z, w, chamfer);
    }
    n
}

/// Every edge: exact for boxes, cylinders and outlines, rounded joins and cuts elsewhere.
fn bevel_all(n: Node, w: f64, chamfer: bool) -> Node {
    match n {
        Node::Box(h, r) => {
            let w = w.min(h.x.min(h.y).min(h.z));
            if chamfer {
                Node::ChamferBox(h, w)
            } else {
                Node::Box(h, r.max(w))
            }
        }
        Node::Cylinder(r, h, round) => {
            if chamfer {
                rims(Node::Cylinder(r, h, round), w.min(r).min(h), true, true, true)
            } else {
                Node::Cylinder(r, h, round.max(w).min(r.min(h)))
            }
        }
        Node::Extrude(pts, half) => rims(Node::Extrude(Arc::new(fillet(&pts, w, chamfer)), half), w.min(half), chamfer, true, true),
        Node::Transform(c, m, o, s) => Node::Transform(Box::new(bevel_all(*c, w / s, chamfer)), m, o, s),
        Node::Paint(c, m) => Node::Paint(Box::new(bevel_all(*c, w, chamfer)), m),
        Node::Mirror(c, a) => Node::Mirror(Box::new(bevel_all(*c, w, chamfer)), a),
        Node::Stretch(c, s) => Node::Stretch(Box::new(bevel_all(*c, w, chamfer)), s),
        Node::Subtract(b, cuts, k) => Node::Subtract(Box::new(bevel_all(*b, w, chamfer)), cuts, k.max(w)),
        Node::Union(parts, k) => Node::Union(parts.into_iter().map(|p| bevel_all(p, w, chamfer)).collect(), k.max(w * 0.5)),
        Node::Facet(c, k) => Node::Facet(Box::new(bevel_all(*c, w, chamfer)), k),
        n @ (Node::Sphere(_) | Node::Ellipsoid(_) | Node::Capsule(..) | Node::Torus(..)) => n,
        other => rims(other, w, chamfer, true, true),
    }
}

/// Fillets where parts were joined (the seams of add and union), outer edges and flush faces kept.
fn bevel_seams(n: Node, w: f64) -> Node {
    match n {
        Node::Union(parts, _) => {
            let mut it = parts.into_iter().map(|p| bevel_seams(p, w));
            let first = it.next().unwrap_or(Node::Sphere(0.0));
            it.fold(first, |acc, p| Node::Fillet(Box::new(acc), Box::new(p), w))
        }
        Node::Subtract(b, cuts, k) => Node::Subtract(Box::new(bevel_seams(*b, w)), cuts, k),
        Node::Transform(c, m, o, s) => Node::Transform(Box::new(bevel_seams(*c, w / s)), m, o, s),
        Node::Paint(c, m) => Node::Paint(Box::new(bevel_seams(*c, w)), m),
        Node::Bounded(c, _, _) => bevel_seams(*c, w),
        other => other,
    }
}

/// (axis, max side) for each face a selector names.
fn face_sides(f: Faces) -> Vec<(u8, bool)> {
    match f {
        Faces::Top => vec![(2, true)],
        Faces::Bottom => vec![(2, false)],
        Faces::Front => vec![(1, false)],
        Faces::Back => vec![(1, true)],
        Faces::Left => vec![(0, false)],
        Faces::Right => vec![(0, true)],
        Faces::Sides => vec![(0, false), (0, true), (1, false), (1, true)],
        Faces::All => vec![(0, false), (0, true), (1, false), (1, true), (2, false), (2, true)],
    }
}

fn comp(v: V3, axis: u8) -> f64 {
    [v.x, v.y, v.z][axis as usize]
}

fn axis_vec(axis: u8, s: f64) -> V3 {
    match axis {
        0 => v3(s, 0.0, 0.0),
        1 => v3(0.0, s, 0.0),
        _ => v3(0.0, 0.0, s),
    }
}

/// Push faces out by d (or in, when d is negative).
fn extrude_faces(n: Node, f: Faces, d: f64) -> Node {
    let (lo, hi) = extent(&n);
    let eps = (hi - lo).max_c() * 4e-3;
    match f {
        Faces::Sides => Node::Intersect(vec![Node::Round(Box::new(n), d), Node::Half(v3(0.0, 0.0, 1.0), hi.z), Node::Half(v3(0.0, 0.0, -1.0), -lo.z)], 0.0),
        Faces::All => Node::Round(Box::new(n), d),
        _ => {
            let mut n = n;
            for (axis, max_side) in face_sides(f) {
                let face = if max_side { comp(hi, axis) } else { comp(lo, axis) };
                let s = if max_side { 1.0 } else { -1.0 };
                if d > 0.0 {
                    let at = face - s * eps;
                    let (a, b) = if max_side { (at, face + d) } else { (face - d, at) };
                    n = Node::Union(vec![n.clone(), Node::Slab(Box::new(n), axis, at, a, b)], 0.0);
                } else {
                    // Everything beyond the face moved in by |d| goes.
                    n = Node::Intersect(vec![n, Node::Half(axis_vec(axis, s), s * (face + s * d))], 0.0);
                }
            }
            n
        }
    }
}

/// Inset a face by `amt` and push the inset part in by `depth` (out when negative).
fn inset_faces(n: Node, f: Faces, amt: f64, depth: f64) -> Node {
    let (lo, hi) = extent(&n);
    let size = (hi - lo).max_c();
    let eps = size * 1e-3;
    let mut n = n;
    for (axis, max_side) in face_sides(f) {
        let face = if max_side { comp(hi, axis) } else { comp(lo, axis) };
        let s = if max_side { 1.0 } else { -1.0 };
        // The outline is read far enough inside that distances out to `amt` from its edge are true.
        let thick = comp(hi, axis) - comp(lo, axis);
        let at = face - s * (amt * 1.5 + eps).min(thick * 0.45);
        let (a, b) = if depth >= 0.0 {
            let (x0, x1) = (face - s * depth, face + s * size * 0.02);
            (x0.min(x1), x0.max(x1))
        } else {
            let (x0, x1) = (face - s * eps, face - s * depth);
            (x0.min(x1), x0.max(x1))
        };
        // The outline at the face, shrunk by amt in its own plane.
        let piece = Node::Round(Box::new(Node::Slab(Box::new(n.clone()), axis, at, a - amt, b + amt)), -amt);
        n = if depth > 0.0 { Node::Subtract(Box::new(n), vec![piece], 0.0) } else { Node::Union(vec![n, piece], 0.0) };
    }
    n
}

impl Ev {
    fn num(&self, v: &Val, what: &str, line: usize) -> Result<f64, String> {
        match v {
            Val::Num(n) => Ok(*n),
            other => Err(format!("line {line}: {what} should be a number, not {}.", kind(other))),
        }
    }
    fn vec3(&self, v: &Val, what: &str, line: usize) -> Result<V3, String> {
        match v {
            Val::Tup(t) | Val::List(t) if t.len() == 3 => Ok(v3(self.num(&t[0], what, line)?, self.num(&t[1], what, line)?, self.num(&t[2], what, line)?)),
            Val::Tup(t) | Val::List(t) if t.len() == 2 => Ok(v3(self.num(&t[0], what, line)?, self.num(&t[1], what, line)?, 0.0)),
            Val::Num(n) => Ok(v3(*n, *n, *n)),
            other => Err(format!("line {line}: {what} should be (x, y, z), not {}.", kind(other))),
        }
    }
    fn points2(&self, v: &Val, what: &str, line: usize) -> Result<Vec<[f64; 2]>, String> {
        let items = match v {
            Val::List(t) | Val::Tup(t) => t,
            other => return Err(format!("line {line}: {what} should be a list of (x, y) points, not {}.", kind(other))),
        };
        let pts = items.iter().map(|p| self.vec3(p, what, line).map(|q| [q.x, q.y])).collect::<Result<Vec<_>, _>>()?;
        if pts.len() < 3 {
            return Err(format!("line {line}: {what} needs at least 3 points."));
        }
        Ok(pts)
    }
    fn points3(&self, v: &Val, what: &str, line: usize) -> Result<Vec<V3>, String> {
        match v {
            Val::List(t) | Val::Tup(t) => t.iter().map(|p| self.vec3(p, what, line)).collect(),
            other => Err(format!("line {line}: {what} should be a list of (x, y, z) points, not {}.", kind(other))),
        }
    }
    fn full(&self, v: Val, what: &str, line: usize) -> Result<Shape, String> {
        match v {
            Val::Shape(s) => Ok(s),
            Val::List(items) => {
                let mut opts: Option<PartOpts> = None;
                let mut nodes = vec![];
                for x in items {
                    let s = self.full(x, what, line)?;
                    match opts.as_mut() {
                        None => opts = Some(s.opts.clone()),
                        Some(o) => {
                            for t in s.opts.tags {
                                if !o.tags.contains(&t) {
                                    o.tags.push(t);
                                }
                            }
                        }
                    }
                    nodes.push(s.node);
                }
                if nodes.is_empty() {
                    return Err(format!("line {line}: {what}: the list of shapes is empty."));
                }
                Ok(Shape { node: Node::Union(nodes, 0.0), opts: opts.unwrap_or_default() })
            }
            other => Err(format!("line {line}: {what} should be a shape, not {}.", kind(&other))),
        }
    }
    fn shape(&self, v: Val, what: &str, line: usize) -> Result<Node, String> {
        self.full(v, what, line).map(|s| s.node)
    }
    /// A part given by its name, or a shape value.
    fn part(&self, v: &Val, line: usize) -> Result<(String, Node), String> {
        match v {
            Val::Str(s) | Val::Word(s) => match self.vars.get(s) {
                Some(Val::Shape(sh)) => Ok((s.clone(), sh.node.clone())),
                _ => Err(format!("line {line}: there is no part called {s}.")),
            },
            Val::Shape(sh) => {
                let name = self.parts.iter().rev().find(|p| matches!(self.vars.get(*p), Some(Val::Shape(o)) if format!("{:?}", o.node) == format!("{:?}", sh.node))).cloned();
                Ok((name.unwrap_or_else(|| "shape".into()), sh.node.clone()))
            }
            other => Err(format!("line {line}: expected a part, not {}.", kind(other))),
        }
    }
    fn word(v: Option<&Val>) -> Option<String> {
        match v {
            Some(Val::Word(w) | Val::Str(w)) => Some(w.clone()),
            _ => None,
        }
    }
    fn axis_of(v: Option<&Val>, line: usize) -> Result<u8, String> {
        match Ev::word(v).as_deref() {
            None | Some("z") => Ok(2),
            Some("x") => Ok(0),
            Some("y") => Ok(1),
            Some(o) => Err(format!("line {line}: axis is x, y or z (not {o}).")),
        }
    }
    fn faces_of(v: Option<&Val>, line: usize) -> Result<Option<Faces>, String> {
        match Ev::word(v) {
            None => Ok(None),
            Some(w) => Faces::named(&w).map(Some).ok_or_else(|| format!("line {line}: faces are top, bottom, front, back, left, right, sides or all (not {w}).")),
        }
    }
    fn snapshot(&mut self) -> Box<Ev> {
        let cps = std::mem::take(&mut self.checkpoints);
        let hist = std::mem::take(&mut self.history);
        let snap = Box::new(self.clone());
        self.checkpoints = cps;
        self.history = hist;
        snap
    }
    fn restore(&mut self, snap: Ev) {
        let cps = std::mem::take(&mut self.checkpoints);
        let hist = std::mem::take(&mut self.history);
        let notes = std::mem::take(&mut self.notes);
        *self = snap;
        self.checkpoints = cps;
        self.history = hist;
        self.notes = notes;
    }
    fn resolve(&self, path: &str, line: usize) -> Result<std::path::PathBuf, String> {
        if self.opts.no_fs {
            return Err(format!("line {line}: import_mesh() is switched off here (no file access)."));
        }
        let p = std::path::Path::new(path);
        let full = if p.is_absolute() { p.to_path_buf() } else { self.opts.root.clone().unwrap_or_default().join(p) };
        let real = full.canonicalize().map_err(|_| format!("line {line}: import_mesh(): {} was not found.", full.display()))?;
        let mut roots: Vec<std::path::PathBuf> = self.opts.allow.clone();
        if let Some(r) = &self.opts.root {
            roots.push(r.clone());
        }
        if !roots.is_empty() && !roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(&r)) {
            return Err(format!("line {line}: import_mesh(): {} is outside the folders this script may read.", real.display()));
        }
        Ok(real)
    }

    fn eval(&mut self, e: &Expr, line: usize) -> Result<Val, String> {
        Ok(match e {
            Expr::Num(n) => Val::Num(*n),
            Expr::Str(s) => Val::Str(s.clone()),
            Expr::Var(name) if self.vars.contains_key(name) => self.vars[name].clone(),
            Expr::Var(name) => match name.as_str() {
                "pi" => Val::Num(std::f64::consts::PI),
                "true" => Val::Num(1.0),
                "false" => Val::Num(0.0),
                "all" | "vertical" | "horizontal" | "top_edge" | "bottom_edge" | "outer_edge" | "sharp" | "seam" | "boundary" | "top" | "bottom" | "front" | "back" | "left" | "right" | "sides" | "x" | "y" | "z" | "min" | "max" | "center" => Val::Word(name.clone()),
                s if s.starts_with("sharp:") => Val::Word(name.clone()),
                _ => self.vars.get(name).cloned().ok_or_else(|| format!("line {line}: '{name}' is not defined yet (define a part or value before using it)."))?,
            },
            Expr::Tuple(items) => Val::Tup(items.iter().map(|x| self.eval(x, line)).collect::<Result<_, _>>()?),
            Expr::List(items) => Val::List(items.iter().map(|x| self.eval(x, line)).collect::<Result<_, _>>()?),
            Expr::Comp(body, var, src) => {
                let items = match self.eval(src, line)? {
                    Val::List(v) | Val::Tup(v) => v,
                    other => return Err(format!("line {line}: 'for {var} in' needs a list or range(n), not {}.", kind(&other))),
                };
                let saved = self.vars.get(var).cloned();
                let mut out = vec![];
                for it in items {
                    self.vars.insert(var.clone(), it);
                    out.push(self.eval(body, line)?);
                }
                match saved {
                    Some(s) => self.vars.insert(var.clone(), s),
                    None => self.vars.remove(var),
                };
                Val::List(out)
            }
            Expr::Neg(x) => match self.eval(x, line)? {
                Val::Num(n) => Val::Num(-n),
                Val::Tup(t) => Val::Tup(t.into_iter().map(|v| if let Val::Num(n) = v { Val::Num(-n) } else { v }).collect()),
                other => return Err(format!("line {line}: cannot negate {}.", kind(&other))),
            },
            Expr::Bin(op, a, b) => {
                let (a, b) = (self.eval(a, line)?, self.eval(b, line)?);
                let f = |x: f64, y: f64| -> Result<f64, String> {
                    let r = match op {
                        '+' => x + y,
                        '-' => x - y,
                        '*' => x * y,
                        '/' => {
                            if y == 0.0 {
                                return Err(format!("line {line}: division by 0."));
                            }
                            x / y
                        }
                        '%' => {
                            if y == 0.0 {
                                return Err(format!("line {line}: % by 0."));
                            }
                            x - y * (x / y).floor()
                        }
                        _ => x.powf(y),
                    };
                    if !r.is_finite() {
                        return Err(format!("line {line}: the result of '{op}' is not a finite number."));
                    }
                    Ok(if r == 0.0 { 0.0 } else { r })
                };
                match (a, b) {
                    (Val::Num(x), Val::Num(y)) => Val::Num(f(x, y)?),
                    (Val::Tup(x), Val::Tup(y)) if x.len() == y.len() => Val::Tup(x.iter().zip(&y).map(|(p, q)| Ok(Val::Num(f(self.num(p, "a value", line)?, self.num(q, "a value", line)?)?))).collect::<Result<_, String>>()?),
                    (Val::Tup(x), Val::Num(y)) => Val::Tup(x.iter().map(|p| Ok(Val::Num(f(self.num(p, "a value", line)?, y)?))).collect::<Result<_, String>>()?),
                    (Val::Num(x), Val::Tup(y)) if *op == '*' => Val::Tup(y.iter().map(|p| Ok(Val::Num(f(x, self.num(p, "a value", line)?)?))).collect::<Result<_, String>>()?),
                    (Val::Str(x), Val::Str(y)) if *op == '+' => Val::Str(x + &y),
                    (Val::List(x), Val::List(y)) if *op == '+' => Val::List(x.into_iter().chain(y).collect()),
                    (a, b) => return Err(format!("line {line}: cannot use '{op}' on {} and {}.", kind(&a), kind(&b))),
                }
            }
            Expr::Call(name, args, kw) => self.call(name, args, kw, line)?,
            Expr::Chain(first, ops) => {
                let mut v = self.eval(first, line)?;
                for (name, args, kw) in ops {
                    v = self.op(v, name, args, kw, line)?;
                }
                v
            }
        })
    }

    fn kwargs(&mut self, kw: &[(String, Expr)], line: usize) -> Result<BTreeMap<String, Val>, String> {
        kw.iter().map(|(k, e)| Ok((k.clone(), self.eval(e, line)?))).collect()
    }

    fn to_json(v: &Val) -> J {
        match v {
            Val::Num(n) => json!(n),
            Val::Str(s) | Val::Word(s) => json!(s),
            Val::Tup(t) | Val::List(t) => J::Array(t.iter().map(Ev::to_json).collect()),
            _ => J::Null,
        }
    }

    fn make_mat(&mut self, args: &[Val], k: &BTreeMap<String, Val>, line: usize) -> Result<usize, String> {
        let mname = match args.first() {
            Some(Val::Str(s)) => s.clone(),
            _ => format!("material{}", self.materials.len() + 1),
        };
        let mut spec = serde_json::Map::new();
        for (key, v) in k {
            let key = if key == "colour" { "color" } else { key.as_str() };
            if key == "faces" {
                continue;
            }
            if !["color", "roughness", "metallic", "emissive", "emissive_strength", "alpha", "opacity", "transmission", "ior", "double_sided"].contains(&key) {
                return Err(format!("line {line}: material(...) has no setting '{key}' (color, roughness, metallic, emissive, emissive_strength, alpha, transmission, ior, double_sided, faces)."));
            }
            spec.insert(key.into(), Ev::to_json(v));
        }
        if let Some(i) = self.materials.iter().position(|m| m.0 == mname) {
            if !spec.is_empty() {
                self.materials[i].1 = J::Object(spec);
            }
            return Ok(i + 1);
        }
        self.materials.push((mname, J::Object(spec)));
        Ok(self.materials.len())
    }

    fn pivot_of(&self, v: Option<&Val>, line: usize) -> Result<Pivot, String> {
        Ok(match v {
            Some(Val::Str(s) | Val::Word(s)) => match s.as_str() {
                "origin" => Pivot::Origin,
                "center" | "centre" => Pivot::Center,
                "base" => Pivot::Base,
                o => return Err(format!("line {line}: anchor is \"origin\", \"center\", \"base\" or a point (not {o}).")),
            },
            Some(p @ (Val::Tup(_) | Val::List(_))) => Pivot::At(self.vec3(p, "anchor", line)?),
            _ => Pivot::Origin,
        })
    }
}

impl Ev {
    fn call(&mut self, name: &str, args: &[Expr], kw: &[(String, Expr)], line: usize) -> Result<Val, String> {
        let a: Vec<Val> = args.iter().map(|x| self.eval(x, line)).collect::<Result<_, _>>()?;
        let k = self.kwargs(kw, line)?;
        let n = |i: usize, what: &str| -> Result<f64, String> { a.get(i).ok_or_else(|| format!("line {line}: {name}(...) needs {what}.")).and_then(|v| self.num(v, what, line)) };
        let kn = |key: &str, d: f64| -> Result<f64, String> { k.get(key).map(|v| self.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let finite = |x: f64| -> Result<Val, String> {
            if x.is_finite() {
                Ok(Val::Num(if x == 0.0 { 0.0 } else { x }))
            } else {
                Err(format!("line {line}: {name}(...) gives a number that is not finite."))
            }
        };
        let math1 = |f: fn(f64) -> f64| -> Result<Val, String> { finite(f(n(0, "a number")?)) };
        // Maths.
        match name {
            "sin" => return math1(f64::sin),
            "cos" => return math1(f64::cos),
            "tan" => return math1(f64::tan),
            "asin" => return math1(f64::asin),
            "acos" => return math1(f64::acos),
            "atan" => return math1(f64::atan),
            "sqrt" => return math1(f64::sqrt),
            "abs" => return math1(f64::abs),
            "floor" => return math1(f64::floor),
            "ceil" => return math1(f64::ceil),
            "round" if a.len() == 1 && matches!(a[0], Val::Num(_)) => return math1(f64::round),
            "radians" | "rad" => return math1(f64::to_radians),
            "degrees" | "deg" => return math1(f64::to_degrees),
            "atan2" => return finite(n(0, "y")?.atan2(n(1, "x")?)),
            "pow" => return finite(n(0, "x")?.powf(n(1, "y")?)),
            "min" | "max" => {
                let xs = a.iter().map(|v| self.num(v, "a value", line)).collect::<Result<Vec<_>, _>>()?;
                if xs.len() < 2 {
                    return Err(format!("line {line}: {name}(...) needs two numbers or more."));
                }
                return finite(if name == "min" { xs.into_iter().fold(f64::MAX, f64::min) } else { xs.into_iter().fold(f64::MIN, f64::max) });
            }
            "clamp" => {
                let (lo, hi) = (n(1, "low")?, n(2, "high")?);
                if lo > hi {
                    return Err(format!("line {line}: clamp: low is above high."));
                }
                return finite(n(0, "x")?.clamp(lo, hi));
            }
            "rand" => {
                // A repeatable number in [0, 1) from whole numbers (an index and a seed), by SplitMix64 mixing.
                let i = n(0, "an index")?;
                let seed = match (a.get(1), k.get("seed")) {
                    (Some(v), _) | (None, Some(v)) => self.num(v, "seed", line)?,
                    _ => 0.0,
                };
                let whole = |x: f64| x.fract() == 0.0 && x.abs() <= 4294967296.0;
                if !whole(i) || !whole(seed) {
                    return Err(format!("line {line}: rand(i, seed) takes whole numbers from -2^32 to 2^32."));
                }
                fn mix(mut z: u64) -> u64 {
                    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                    z ^ (z >> 31)
                }
                let bits = |x: f64| if x == 0.0 { 0u64 } else { x.to_bits() };
                let r = mix(bits(i) ^ mix(bits(seed)));
                return Ok(Val::Num((r >> 11) as f64 / (1u64 << 53) as f64));
            }
            "range" => {
                let (from, to, step) = match a.len() {
                    1 => (0.0, n(0, "n")?, 1.0),
                    2 => (n(0, "start")?, n(1, "end")?, 1.0),
                    _ => (n(0, "start")?, n(1, "end")?, n(2, "step")?),
                };
                if step == 0.0 {
                    return Err(format!("line {line}: range step cannot be 0."));
                }
                let mut out = vec![];
                let mut x = from;
                while (step > 0.0 && x < to - 1e-12) || (step < 0.0 && x > to + 1e-12) {
                    out.push(Val::Num(x));
                    x += step;
                    if out.len() > 10_000 {
                        return Err(format!("line {line}: range is too long."));
                    }
                }
                return Ok(Val::List(out));
            }
            "len" => return Ok(Val::Num(match a.first() { Some(Val::List(v) | Val::Tup(v)) => v.len() as f64, _ => 0.0 })),
            "between" => {
                let (x, y) = (Ev::word(a.first()).unwrap_or_default(), Ev::word(a.get(1)).unwrap_or_default());
                return Ok(Val::Word(format!("between:{x},{y}")));
            }
            "bezier" => {
                let ctrl = self.points3(a.first().ok_or(format!("line {line}: bezier([(x, y, z), ...], facets=24)."))?, "the control points", line)?;
                if ctrl.len() < 2 {
                    return Err(format!("line {line}: bezier needs at least 2 points."));
                }
                let segs = kn("facets", 24.0)?.clamp(2.0, 512.0) as usize;
                return Ok(Val::List(crate::fields::bezier(&ctrl, segs).into_iter().map(|p| Val::Tup(vec![Val::Num(p.x), Val::Num(p.y), Val::Num(p.z)])).collect()));
            }
            "nurbs" => {
                let ctrl = self.points3(a.first().ok_or(format!("line {line}: nurbs([(x, y, z), ...], degree=3, facets=32, weights=[...])."))?, "the control points", line)?;
                if ctrl.len() < 2 {
                    return Err(format!("line {line}: nurbs needs at least 2 points."));
                }
                let w = match k.get("weights") {
                    Some(Val::List(ws) | Val::Tup(ws)) => Some(ws.iter().map(|x| self.num(x, "a weight", line)).collect::<Result<Vec<_>, _>>()?),
                    _ => None,
                };
                if let Some(w) = &w {
                    if w.len() != ctrl.len() || w.iter().any(|x| *x <= 0.0) {
                        return Err(format!("line {line}: nurbs weights: one weight above 0 per control point."));
                    }
                }
                let pts = crate::fields::nurbs(&ctrl, kn("degree", 3.0)?.clamp(1.0, 10.0) as usize, kn("facets", 32.0)?.clamp(2.0, 512.0) as usize, w.as_deref());
                return Ok(Val::List(pts.into_iter().map(|p| Val::Tup(vec![Val::Num(p.x), Val::Num(p.y), Val::Num(p.z)])).collect()));
            }
            _ => {}
        }
        // Scene settings, state and queries.
        match name {
            "material" => return Ok(Val::Mat(self.make_mat(&a, &k, line)?)),
            "camera" | "world" => {
                let target = if name == "camera" { &mut self.camera } else { &mut self.world };
                for (key, v) in &k {
                    target.insert(key.clone(), Ev::to_json(v));
                }
                return Ok(Val::None);
            }
            "lights" => {
                self.lights = match a.first() {
                    Some(v) => Ev::to_json(v),
                    None => J::Array(vec![]),
                };
                return Ok(Val::None);
            }
            "duration" => {
                self.duration = n(0, "seconds")?;
                return Ok(Val::None);
            }
            "scatter" => return self.scatter(&a, &k, line),
            "animate" => {
                let Some(Val::Str(part)) = a.first() else { return Err(format!("line {line}: animate(\"part name\", t=seconds, move=..., rotate=..., scale=...).")) };
                let mut key = serde_json::Map::new();
                for (kk, v) in &k {
                    key.insert(kk.clone(), Ev::to_json(v));
                }
                if !key.contains_key("t") {
                    return Err(format!("line {line}: animate needs t= (seconds)."));
                }
                if let Some(p) = key.get("pose") {
                    let name = p.as_str().unwrap_or("");
                    if crate::figure::pose(name).is_none() {
                        return Err(format!("line {line}: animate: there is no pose \"{name}\" (poses: {}).", crate::figure::POSES.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")));
                    }
                    if !matches!(self.vars.get(part), Some(Val::Shape(sh)) if sh.opts.figure.is_some()) {
                        return Err(format!("line {line}: animate: pose= is only for a figure(...) part, and {part} is not one (make it first)."));
                    }
                }
                self.animate.entry(part.clone()).or_default().push(J::Object(key));
                return Ok(Val::None);
            }
            "remove" => {
                for v in &a {
                    if let Val::Str(s) = v {
                        let prefix = format!("{s}_");
                        let gone: Vec<String> = self
                            .parts
                            .iter()
                            .filter(|p| *p == s || (p.starts_with(&prefix) && matches!(self.vars.get(*p), Some(Val::Shape(sh)) if sh.opts.proto.is_some())))
                            .cloned()
                            .collect();
                        if gone.is_empty() && !self.vars.contains_key(s) {
                            return Err(format!("line {line}: del: there is no part called {s}."));
                        }
                        for g in &gone {
                            self.vars.remove(g);
                        }
                        self.vars.remove(s);
                        self.parts.retain(|p| !gone.contains(p));
                        if self.last.as_ref().map(|l| gone.contains(l)).unwrap_or(false) {
                            self.last = self.parts.last().cloned();
                        }
                    }
                }
                return Ok(Val::None);
            }
            "units" => {
                let u = Ev::word(a.first()).ok_or(format!("line {line}: units(\"mm\") (m, cm, mm, um, in, ft)."))?;
                let (sym, m) = crate::scene::unit_named(&u).ok_or(format!("line {line}: units are m, cm, mm, um, in or ft (not {u})."))?;
                self.unit = (sym.into(), m);
                return Ok(Val::None);
            }
            "smooth" => {
                self.smooth = Some(a.first().map(|v| self.num(v, "angle", line)).transpose()?.unwrap_or(kn("angle", 35.0)?).clamp(0.0, 180.0));
                return Ok(Val::None);
            }
            "flat" => {
                self.smooth = Some(0.0);
                return Ok(Val::None);
            }
            "anchor" => {
                self.pivot = Some(self.pivot_of(a.first(), line)?);
                return Ok(Val::None);
            }
            "save_point" => {
                let tag = Ev::word(a.first()).unwrap_or_else(|| "default".into());
                let snap = self.snapshot();
                self.checkpoints.insert(tag, snap);
                return Ok(Val::None);
            }
            "return_to" => {
                let tag = Ev::word(a.first()).unwrap_or_else(|| "default".into());
                let snap = self.checkpoints.get(&tag).cloned().ok_or(format!("line {line}: rollback: no checkpoint called {tag}."))?;
                self.restore(*snap);
                self.notes.push(format!("line {line}: rolled back to checkpoint {tag}."));
                return Ok(Val::None);
            }
            "group" => {
                let path = Ev::word(a.first()).ok_or(format!("line {line}: group(\"a/b\", [\"part\", ...]) or part.group(\"a/b\")."))?;
                if let Some(Val::List(names) | Val::Tup(names)) = a.get(1) {
                    for v in names {
                        let (pname, _) = self.part(v, line)?;
                        self.groups.insert(pname.clone(), path.clone());
                        if let Some(Val::Shape(sh)) = self.vars.get_mut(&pname) {
                            sh.opts.group = Some(path.clone());
                        }
                    }
                }
                return Ok(Val::Str(path));
            }
            "copies" => return self.inst(&a, &k, line),
            "gap_between" => {
                let pa = self.part(a.first().ok_or(format!("line {line}: gap_between(a, b)."))?, line)?;
                let pb = self.part(a.get(1).ok_or(format!("line {line}: gap_between(a, b)."))?, line)?;
                let d = crate::query::clearance(&pa.1.optimize(), &pb.1.optimize());
                let u = self.unit.0.clone();
                self.notes.push(if d < 0.0 { format!("gap_between({}, {}) = {d:.5} {u}: they overlap by {:.5} {u}", pa.0, pb.0, -d) } else { format!("gap_between({}, {}) = {d:.5} {u}", pa.0, pb.0) });
                return Ok(Val::Num(d));
            }
            "cross_section" => {
                let (nm, node) = self.part(a.first().ok_or(format!("line {line}: cross_section(part, z)."))?, line)?;
                let z = n(1, "z")?;
                let (loops, area) = crate::query::section(&node.optimize(), z);
                let u = self.unit.0.clone();
                self.notes.push(format!("cross_section({nm}, z={z}) = {loops} loop(s), area {area:.6} {u}2"));
                return Ok(Val::Tup(vec![Val::Num(loops as f64), Val::Num(area)]));
            }
            "shape_report" => {
                let (nm, node) = self.part(a.first().ok_or(format!("line {line}: shape_report(part)."))?, line)?;
                let f = crate::query::features(&node.optimize(), &self.unit.0);
                self.notes.push(format!("shape_report({nm}): {f}"));
                return Ok(Val::Str(f));
            }
            _ => {}
        }
        // A function the script defined.
        if let Some(Val::Func(f)) = self.vars.get(name).cloned() {
            let (params, body) = (&f.0, &f.1);
            let saved = self.vars.clone();
            for (i, (p, default)) in params.iter().enumerate() {
                let v = match (a.get(i), k.get(p), default) {
                    (Some(v), _, _) | (None, Some(v), _) => v.clone(),
                    (None, None, Some(d)) => self.eval(d, line)?,
                    _ => return Err(format!("line {line}: {name}(...) needs '{p}'.")),
                };
                self.vars.insert(p.clone(), v);
            }
            let out = self.eval(body, line);
            self.vars = saved;
            return out;
        }
        if !PRIMS.contains(&name) {
            let hint = if OPS.contains(&name) { format!(" ({name} is an operation: use it after a shape, as shape | {name}(...))") } else { String::new() };
            return Err(format!("line {line}: unknown function '{name}'{hint}."));
        }
        self.prim(name, a, k, line)
    }

    /// A posable person: figure(pose="sit", height=1.75, build=1, skin=, top=, bottom=, shoes=, hair=, color=,
    /// place=, turn=, and any joint by name, e.g. r_elbow=(90, 0, 0)).
    fn figure(&mut self, a: &[Val], k: &BTreeMap<String, Val>, line: usize) -> Result<Val, String> {
        use crate::figure::{pose, Figure, JOINTS, POSES};
        let names = || POSES.iter().map(|p| p.0).collect::<Vec<_>>().join(", ");
        let pose_name = match a.first().or(k.get("pose")) {
            None => "stand".to_string(),
            Some(Val::Str(s) | Val::Word(s)) => s.clone(),
            Some(_) => return Err(format!("line {line}: figure: pose is a name ({}).", names())),
        };
        let p = pose(&pose_name).ok_or_else(|| format!("line {line}: figure: there is no pose \"{pose_name}\" (poses: {}).", names()))?;
        let num = |key: &str, d: f64, ev: &Ev| -> Result<f64, String> { k.get(key).map(|v| ev.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let height = num("height", 1.75 / self.unit.1, self)?;
        if height <= 0.0 {
            return Err(format!("line {line}: figure: height must be above 0."));
        }
        let build = num("build", 1.0, self)?;
        let place = k.get("place").map(|v| self.vec3(v, "place", line)).transpose()?.unwrap_or(V3::ZERO);
        let turn = k.get("turn").map(|v| self.vec3(v, "turn", line)).transpose()?.unwrap_or(V3::ZERO);
        let mat = |key: &str, ev: &mut Ev| -> Result<Option<usize>, String> {
            Ok(match k.get(key) {
                None => None,
                Some(Val::Mat(i)) => Some(*i),
                Some(Val::Str(s)) if ev.materials.iter().any(|m| &m.0 == s) => Some(ev.materials.iter().position(|m| &m.0 == s).unwrap_or(0) + 1),
                Some(v) => {
                    let mut kk = BTreeMap::new();
                    kk.insert("color".to_string(), v.clone());
                    kk.insert("roughness".to_string(), Val::Num(0.7));
                    Some(ev.make_mat(&[Val::Str(format!("figure {key}"))], &kk, line)?)
                }
            })
        };
        let (skin, top, bottom, shoes, hair, default) = (mat("skin", self)?, mat("top", self)?, mat("bottom", self)?, mat("shoes", self)?, mat("hair", self)?, mat("color", self)?);
        let mut overrides = vec![];
        for (key, v) in k {
            if let Some(j) = JOINTS.iter().position(|x| x == key) {
                overrides.push((j, { let t = self.vec3(v, key, line)?; [t.x, t.y, t.z] }));
            } else if !["pose", "height", "build", "place", "turn", "skin", "top", "bottom", "shoes", "hair", "color"].contains(&key.as_str()) {
                return Err(format!("line {line}: figure: unknown setting '{key}' (pose, height, build, skin, top, bottom, shoes, hair, color, place, turn, or a joint: {}).", JOINTS.join(", ")));
            }
        }
        let fig = Figure { height, pose: p.clone(), pose_name, skin, top, bottom, shoes, hair, place, turn, build, default, overrides };
        let mut sh = bare(fig.node(&p));
        sh.opts.tags.push("figure".into());
        sh.opts.figure = Some(Box::new(fig));
        Ok(Val::Shape(sh))
    }

    /// Pieces of a set flying apart ("out") or flying in and coming together ("in"): scatter(parts, t=, duration=1,
    /// mode="out", spread=, seed=). `parts` is a part name, a list of names, a group ("office" takes every part in
    /// group office), or a name ending in * (every part starting so). Adds keys to each part.
    fn scatter(&mut self, a: &[Val], k: &BTreeMap<String, Val>, line: usize) -> Result<Val, String> {
        let usage = format!("line {line}: scatter(\"part\" | [\"part\", ...] | \"group\" | \"prefix*\", t=seconds, duration=1, mode=\"out\"|\"in\", spread=, seed=0).");
        let wanted: Vec<String> = match a.first() {
            Some(Val::Str(s)) => vec![s.clone()],
            Some(Val::List(v) | Val::Tup(v)) => v.iter().filter_map(|x| if let Val::Str(s) = x { Some(s.clone()) } else { None }).collect(),
            _ => return Err(usage),
        };
        let mut parts: Vec<String> = vec![];
        for w in &wanted {
            let found: Vec<String> = self
                .parts
                .iter()
                .filter(|p| {
                    *p == w
                        || w.strip_suffix('*').map(|pre| p.starts_with(pre)).unwrap_or(false)
                        || self.groups.get(*p).map(|g| g == w || g.starts_with(&format!("{w}/"))).unwrap_or(false)
                        || matches!(self.vars.get(*p), Some(Val::Shape(sh)) if sh.opts.group.as_ref().map(|g| g == w || g.starts_with(&format!("{w}/"))).unwrap_or(false))
                })
                .cloned()
                .collect();
            if found.is_empty() {
                return Err(format!("line {line}: scatter: no part, group or prefix matches \"{w}\"."));
            }
            for f in found {
                if !parts.contains(&f) {
                    parts.push(f);
                }
            }
        }
        let num = |key: &str, d: f64, ev: &Ev| -> Result<f64, String> { k.get(key).map(|v| ev.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let t0 = k.get("t").map(|v| self.num(v, "t", line)).transpose()?.ok_or(usage.clone())?;
        let dur = num("duration", 1.0, self)?.max(0.05);
        let seed = num("seed", 0.0, self)?.round() as i64;
        let mode_in = match k.get("mode") {
            None => false,
            Some(Val::Str(m) | Val::Word(m)) if m == "out" => false,
            Some(Val::Str(m) | Val::Word(m)) if m == "in" => true,
            _ => return Err(format!("line {line}: scatter: mode is \"out\" (fly apart) or \"in\" (come together).")),
        };
        // Where each part is, and the middle of them all.
        let centres: Vec<(String, V3, f64)> = parts
            .iter()
            .filter_map(|p| match self.vars.get(p) {
                Some(Val::Shape(sh)) => {
                    let (c, r) = sh.node.bounds();
                    Some((p.clone(), c, r))
                }
                _ => None,
            })
            .collect();
        let mid = centres.iter().fold(V3::ZERO, |acc, c| acc + c.1) / centres.len().max(1) as f64;
        let size = centres.iter().map(|c| (c.1 - mid).len() + c.2).fold(0.5, f64::max);
        let spread = num("spread", size * 1.5, self)?;
        for (i, (p, c, _)) in centres.iter().enumerate() {
            let rnd = |j: i64| -> f64 { hash01(i as i64 * 7 + j, seed) };
            let jitter = v3(rnd(1) - 0.5, rnd(2) - 0.5, rnd(3) - 0.2);
            let out = ((*c - mid) + jitter * size * 0.6).norm();
            let rot = v3((rnd(4) - 0.5) * 300.0, (rnd(5) - 0.5) * 300.0, (rnd(6) - 0.5) * 300.0);
            let s = 0.25 + rnd(7) * 0.3;
            let far = *c + out * spread * (0.6 + rnd(8) * 0.8);
            // Placement turns and scales about the origin; move so the part's own centre ends at `far`.
            let mv = far - M3::euler(rot).apply(*c * s);
            let rest = json!({ "move": [0.0, 0.0, 0.0], "rotate": [0.0, 0.0, 0.0], "scale": 1.0 });
            let gone = json!({ "move": [mv.x, mv.y, mv.z], "rotate": [rot.x, rot.y, rot.z], "scale": s });
            let delay = rnd(9) * dur * 0.35;
            let (a_t, b_t) = (t0 + delay, t0 + delay + dur * 0.65);
            let keys = self.animate.entry(p.clone()).or_default();
            let key = |t: f64, v: &J, ease: &str| {
                let mut o = v.as_object().cloned().unwrap_or_default();
                o.insert("t".into(), json!(t));
                o.insert("ease".into(), json!(ease));
                J::Object(o)
            };
            if mode_in {
                keys.push(json!({ "t": (t0 - 0.001).max(0.0), "visible": false }));
                keys.push(json!({ "t": t0, "visible": true }));
                keys.push(key(t0, &gone, "out"));
                keys.push(key(a_t, &gone, "out"));
                keys.push(key(b_t, &rest, "out"));
            } else {
                keys.push(key(a_t, &rest, "in"));
                keys.push(key(b_t, &gone, "in"));
                keys.push(json!({ "t": b_t, "visible": true }));
                keys.push(json!({ "t": b_t + 0.001, "visible": false }));
            }
        }
        self.notes.push(format!("line {line}: scatter {} {} part(s) from {t0:.2} s over {dur:.2} s.", if mode_in { "brings in" } else { "sends out" }, centres.len()));
        Ok(Val::None)
    }

    /// Instances of a part: copies sharing its shape, each placed (exported as one shared mesh).
    fn inst(&mut self, a: &[Val], k: &BTreeMap<String, Val>, line: usize) -> Result<Val, String> {
        let proto_val = a.first().cloned().ok_or(format!("line {line}: copies(part, place=[(x, y, z), ...], turn=[...], scale=..., group=..., name=...)."))?;
        let pname = self.part(&proto_val, line).map(|p| p.0).unwrap_or_else(|_| "shape".into());
        let proto = self.full(proto_val, "copies", line)?;
        let at = match k.get("place") {
            Some(Val::List(items)) if items.iter().all(|x| !matches!(x, Val::Num(_))) => self.points3(&Val::List(items.clone()), "place", line)?,
            Some(v) => vec![self.vec3(v, "place", line)?],
            None => return Err(format!("line {line}: copies needs place=[(x, y, z), ...].")),
        };
        let per = |key: &str, i: usize, me: &Ev| -> Result<Option<V3>, String> {
            match k.get(key) {
                None => Ok(None),
                Some(Val::List(items)) if items.len() == at.len() && items.iter().all(|x| !matches!(x, Val::Num(_))) => Ok(Some(me.vec3(&items[i], key, line)?)),
                Some(v) => Ok(Some(me.vec3(v, key, line)?)),
            }
        };
        let base = Ev::word(k.get("name")).unwrap_or_else(|| format!("{pname}_inst"));
        let group = Ev::word(k.get("group"));
        for (i, p) in at.iter().enumerate() {
            let rot = per("turn", i, self)?.unwrap_or(V3::ZERO);
            let sc = per("scale", i, self)?;
            let node = crate::shape::place(proto.node.clone(), sc, rot, *p).map_err(|e| format!("line {line}: copies: {e}"))?;
            let mut opts = proto.opts.clone();
            opts.proto = Some(pname.clone());
            if group.is_some() {
                opts.group = group.clone();
            }
            let nm = format!("{base}_{i}");
            if !self.parts.contains(&nm) {
                self.parts.push(nm.clone());
            }
            self.vars.insert(nm.clone(), Val::Shape(Shape { node, opts }));
            self.last = Some(nm);
        }
        Ok(Val::None)
    }
}

impl Ev {
    /// Primitives (centred on the origin unless z0 puts their bottom at a height).
    fn prim(&mut self, name: &str, a: Vec<Val>, k: BTreeMap<String, Val>, line: usize) -> Result<Val, String> {
        if name == "figure" {
            return self.figure(&a, &k, line);
        }
        let n = |i: usize, what: &str| -> Result<f64, String> { a.get(i).ok_or_else(|| format!("line {line}: {name}(...) needs {what}.")).and_then(|v| self.num(v, what, line)) };
        let kn = |key: &str, d: f64| -> Result<f64, String> { k.get(key).map(|v| self.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let pos = |x: f64, what: &str| if x > 0.0 { Ok(x) } else { Err(format!("line {line}: {name}: {what} must be above 0.")) };
        let segs = k.get("facets").map(|v| self.num(v, "facets", line)).transpose()?.map(|s| s.round().clamp(3.0, 128.0) as u32);
        let rings = k.get("rings").map(|v| self.num(v, "rings", line)).transpose()?.map(|s| s.round().clamp(3.0, 48.0) as usize);
        let facet = |n: Node| match segs {
            Some(s) => Node::Facet(Box::new(n), s),
            None => n,
        };
        let (node, height) = match name {
            "block" => {
                let s = if a.len() >= 3 { v3(n(0, "width")?, n(1, "depth")?, n(2, "height")?) } else if let Some(v) = a.first() { self.vec3(v, "size", line)? } else { return Err(format!("line {line}: block(width, depth, height).")) };
                pos(s.x.min(s.y).min(s.z), "every size")?;
                (Node::Box(s / 2.0, kn("round", 0.0)?.max(0.0).min(s.x.min(s.y).min(s.z) / 2.0)), s.z)
            }
            "cylinder" => {
                let (r, h) = (pos(n(0, "radius")?, "radius")?, pos(n(1, "height")?, "height")?);
                (facet(Node::Cylinder(r, h / 2.0, kn("round", 0.0)?.clamp(0.0, r.min(h / 2.0)))), h)
            }
            "cone" => {
                let (r0, r1, h) = (n(0, "bottom radius")?.max(0.0), n(1, "top radius")?.max(0.0), pos(n(2, "height")?, "height")?);
                (facet(Node::Cone(r0, r1, h / 2.0)), h)
            }
            "ball" => {
                let r = pos(n(0, "radius")?, "radius")?;
                if segs.is_some() || rings.is_some() {
                    let s = segs.unwrap_or(32);
                    let rg = rings.unwrap_or(((s / 2) as usize).max(12)).clamp(3, 48);
                    let mut prof = vec![[0.0, -r]];
                    for i in 1..rg {
                        let phi = (-90.0 + 180.0 * i as f64 / rg as f64).to_radians();
                        prof.push([r * phi.cos(), r * phi.sin()]);
                    }
                    prof.push([0.0, r]);
                    (Node::Facet(Box::new(Node::Revolve(Arc::new(prof))), s), 2.0 * r)
                } else {
                    (Node::Sphere(r), 2.0 * r)
                }
            }
            "ring" => {
                let (big, small) = (pos(n(0, "ring radius")?, "ring radius")?, pos(n(1, "tube radius")?, "tube radius")?);
                if segs.is_some() || rings.is_some() {
                    let s = segs.unwrap_or(32).clamp(3, 96);
                    let rg = rings.unwrap_or(((s / 2) as usize).max(12)).clamp(3, 48);
                    let prof: Vec<[f64; 2]> = (0..rg)
                        .map(|i| {
                            let t = std::f64::consts::TAU * i as f64 / rg as f64;
                            [big + small * t.cos(), small * t.sin()]
                        })
                        .collect();
                    (Node::Facet(Box::new(Node::Revolve(Arc::new(prof))), s), 2.0 * small)
                } else {
                    (Node::Torus(big, small), 2.0 * small)
                }
            }
            "hollow_cylinder" => {
                let (ro, ri, h) = (pos(n(0, "outer radius")?, "outer radius")?, n(1, "inner radius")?.max(0.0), pos(n(2, "height")?, "height")?);
                if ri >= ro {
                    return Err(format!("line {line}: hollow_cylinder: the inner radius must be smaller than the outer."));
                }
                (facet(Node::Subtract(Box::new(Node::Cylinder(ro, h / 2.0, 0.0)), vec![Node::Cylinder(ri, h, 0.0)], 0.0)), h)
            }
            "pill" => {
                let (from, to) = (self.vec3(a.first().ok_or(format!("line {line}: pill(from, to, r)."))?, "from", line)?, self.vec3(a.get(1).ok_or(format!("line {line}: pill(from, to, r)."))?, "to", line)?);
                (Node::Capsule(from, to, pos(n(2, "radius")?, "radius")?), 0.0)
            }
            "ellipsoid" => {
                let r = v3(pos(n(0, "rx")?, "rx")?, pos(n(1, "ry")?, "ry")?, pos(n(2, "rz")?, "rz")?);
                (Node::Ellipsoid(r), 2.0 * r.z)
            }
            "lathe" => {
                let items = match a.first() {
                    Some(Val::List(v) | Val::Tup(v)) => v.clone(),
                    _ => return Err(format!("line {line}: lathe([(radius, height), ...]).")),
                };
                let mut pts = items.iter().map(|p| self.vec3(p, "a profile point", line).map(|q| [q.x, q.y])).collect::<Result<Vec<_>, _>>()?;
                if pts.len() < 2 {
                    return Err(format!("line {line}: lathe needs at least 2 profile points."));
                }
                if pts.iter().any(|p| p[0] < 0.0) {
                    return Err(format!("line {line}: lathe: profile points are (radius, height) with radius 0 or more."));
                }
                // Closed down to the axis at both ends.
                if pts[0][0] > 0.0 {
                    pts.insert(0, [0.0, pts[0][1]]);
                }
                let last = pts[pts.len() - 1];
                if last[0] > 0.0 {
                    pts.push([0.0, last[1]]);
                }
                (facet(Node::Revolve(Arc::new(pts))), 0.0)
            }
            "raise_outline" => {
                let pts = self.points2(a.first().ok_or(format!("line {line}: raise_outline([(x, y), ...], z0, z1)."))?, "the outline", line)?;
                let (z0, z1) = (n(1, "base_z").unwrap_or(0.0), n(2, "z1").unwrap_or(0.1));
                if z1 <= z0 {
                    return Err(format!("line {line}: raise_outline: z1 must be above z0."));
                }
                let mut node = Node::Extrude(Arc::new(pts), (z1 - z0) / 2.0);
                if let Some(Val::List(holes)) = k.get("holes") {
                    let cuts = holes.iter().map(|h| self.points2(h, "a hole", line).map(|p| Node::Extrude(Arc::new(p), z1 - z0))).collect::<Result<Vec<_>, _>>()?;
                    node = Node::Subtract(Box::new(node), cuts, 0.0);
                }
                return self.place_prim(name, moved(node, v3(0.0, 0.0, (z0 + z1) / 2.0)), None, &k, line);
            }
            "rod" => {
                let pts = self.points3(a.first().ok_or(format!("line {line}: rod([(x, y, z), ...], r=radius)."))?, "the path", line)?;
                let r = pos(kn("r", n(1, "radius").unwrap_or(0.08))?, "r")?;
                if pts.len() < 2 {
                    return Err(format!("line {line}: rod needs at least 2 points."));
                }
                (Node::Union(pts.windows(2).map(|w| Node::Capsule(w[0], w[1], r)).collect(), 0.0), 0.0)
            }
            "arc_rod" => {
                let c = k.get("center").map(|v| self.vec3(v, "center", line)).transpose()?.unwrap_or(V3::ZERO);
                let (rx, rz) = (kn("rx", 0.2)?, kn("rz", kn("rx", 0.2)?)?);
                let (start, end) = (kn("start", -90.0)?, kn("end", 90.0)?);
                let r = pos(kn("r", 0.08)?, "r")?;
                let steps = segs.unwrap_or(32) as usize;
                let pts: Vec<V3> = (0..=steps)
                    .map(|i| {
                        let t = (start + (end - start) * i as f64 / steps as f64).to_radians();
                        c + v3(rx * t.cos(), 0.0, rz * t.sin())
                    })
                    .collect();
                let node = Node::Union(pts.windows(2).map(|w| Node::Capsule(w[0], w[1], r)).collect(), 0.0);
                return self.place_prim(name, node, None, &k, line);
            }
            "letters" => {
                let Some(Val::Str(text)) = a.first() else { return Err(format!("line {line}: letters(\"TEXT\", height=0.5, depth=0.1).")) };
                let size = kn("height", kn("size", 0.5)?)?.max(0.01);
                let depth = kn("depth", size * 0.25)?.max(0.001);
                let font = match k.get("font") {
                    Some(Val::Str(f)) => lara_render::Font::named(f).ok_or_else(|| format!("line {line}: the font {f} is not installed."))?,
                    _ => lara_render::Font::system().ok_or_else(|| format!("line {line}: no font found on this computer."))?,
                };
                let field = crate::shape::TextField::new(text, &font, size).ok_or_else(|| format!("line {line}: the font has no letters for that text."))?;
                (Node::Text(Arc::new(field), depth / 2.0), 0.0)
            }
            "gear" => {
                // An involute spur gear, tooth 0 on +X.
                let teeth = n(0, "the number of teeth")?.round().max(4.0) as usize;
                let m = pos(kn("module", kn("m", 1.0)?)?, "module")?;
                let h = pos(kn("h", 1.0)?, "h")?;
                let alpha = kn("pressure_angle", 20.0)?.clamp(10.0, 35.0).to_radians();
                let z = teeth as f64;
                let rp = m * z / 2.0;
                let rb = rp * alpha.cos();
                let (ra, rf) = (rp + m, (rp - 1.25 * m).max(m * 0.2));
                let inv = |phi: f64| phi.tan() - phi;
                let half_at = |r: f64| {
                    let r = r.max(rb);
                    let phi = (rb / r).clamp(-1.0, 1.0).acos();
                    std::f64::consts::PI / (2.0 * z) + inv(alpha) - inv(phi)
                };
                let per = std::f64::consts::TAU / z;
                let polar = |r: f64, a: f64| [r * a.cos(), r * a.sin()];
                let r_start = rf.max(rb.min(ra));
                let flank: Vec<f64> = (0..=7).map(|i| r_start + (ra - r_start) * i as f64 / 7.0).collect();
                let mut pts = vec![];
                for i in 0..teeth {
                    let c = i as f64 * per;
                    // Root, up the leading flank, across the tip, down the trailing flank.
                    pts.push(polar(rf, c - per / 2.0));
                    if rf < rb {
                        pts.push(polar(rf, c - half_at(rb)));
                    }
                    for r in &flank {
                        pts.push(polar(*r, c - half_at(*r)));
                    }
                    for r in flank.iter().rev() {
                        pts.push(polar(*r, c + half_at(*r)));
                    }
                    if rf < rb {
                        pts.push(polar(rf, c + half_at(rb)));
                    }
                }
                pts.dedup_by(|p, q| (p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12);
                let mut node = Node::Extrude(Arc::new(pts), h / 2.0);
                let bore = kn("bore", 0.0)?;
                if bore > 0.0 {
                    node = Node::Subtract(Box::new(node), vec![Node::Cylinder(bore / 2.0, h, 0.0)], 0.0);
                }
                (node, h)
            }
            "join" => {
                let nodes = a.into_iter().map(|v| self.shape(v, "join", line)).collect::<Result<Vec<_>, _>>()?;
                if nodes.is_empty() {
                    return Err(format!("line {line}: join(...) of what?"));
                }
                (Node::Union(nodes, kn("smooth", 0.0)?), 0.0)
            }
            "blend_outlines" => {
                let items = match a.first() {
                    Some(Val::List(v) | Val::Tup(v)) => v.clone(),
                    _ => return Err(format!("line {line}: blend_outlines([(z, [(x, y), ...]), ...]).")),
                };
                let mut sections = vec![];
                for it in &items {
                    match it {
                        Val::Tup(p) | Val::List(p) if p.len() == 2 => sections.push((self.num(&p[0], "a section height", line)?, self.points2(&p[1], "a section outline", line)?)),
                        _ => return Err(format!("line {line}: each blend_outlines section is (z, [(x, y), ...]).")),
                    }
                }
                if sections.len() < 2 {
                    return Err(format!("line {line}: blend_outlines needs at least 2 sections."));
                }
                let s = kn("facets", 24.0)?;
                let smooth = k.get("smooth").map(|v| self.num(v, "smooth", line)).transpose()?.map(|x| x != 0.0).unwrap_or(sections.len() > 2);
                let t = kn("t", 0.0)?;
                if !(8.0..=128.0).contains(&s) {
                    self.notes.push(format!("line {line}: blend_outlines facets held to 8..128."));
                }
                let loft = Node::Loft(Arc::new(crate::fields::Loft::new(sections, smooth, s.clamp(8.0, 128.0) as usize)));
                let node = if t > 0.0 {
                    // A wall of thickness t, open at both ends: the inside, stretched past both ends, cut away.
                    let (lo, hi) = extent(&loft);
                    let inner = Node::Round(Box::new(loft.clone()), -t);
                    let span = hi.z - lo.z;
                    Node::Subtract(Box::new(loft), vec![Node::Slab(Box::new(inner.clone()), 2, (lo.z + hi.z) / 2.0, lo.z - span, hi.z + span), inner], 0.0)
                } else {
                    loft
                };
                return self.place_prim(name, node, None, &k, line);
            }
            "screw" => {
                let (r0, r1, pitch, turns) = (pos(n(0, "minor radius")?, "minor radius")?, pos(n(1, "major radius")?, "major radius")?, pos(n(2, "pitch")?, "pitch")?, pos(n(3, "turns")?, "turns")?);
                if r1 <= r0 {
                    return Err(format!("line {line}: thread: the major radius must be above the minor."));
                }
                (Node::Thread(r0, r1, pitch, turns), pitch * turns)
            }
            "sweep_along" => {
                let prof = self.points2(a.first().ok_or(format!("line {line}: sweep_along(profile2d, path3d, scale_end=1, twist=0, closed=false)."))?, "the profile", line)?;
                let path = self.points3(a.get(1).ok_or(format!("line {line}: sweep_along needs a path."))?, "the path", line)?;
                if path.len() < 2 {
                    return Err(format!("line {line}: sweep_along: the path needs at least 2 points."));
                }
                let closed = kn("closed", 0.0)? != 0.0;
                let node = Node::Sweep(Arc::new(crate::fields::Sweep::new(prof, path, pos(kn("scale_end", 1.0)?, "scale_end")?, kn("twist", 0.0)?.to_radians(), closed)));
                return self.place_prim(name, node, None, &k, line);
            }
            "surface" => {
                let rows = match a.first() {
                    Some(Val::List(v) | Val::Tup(v)) => v.iter().map(|r| self.points3(r, "a sheet row", line)).collect::<Result<Vec<_>, _>>()?,
                    _ => return Err(format!("line {line}: surface([[(x, y, z), ...], ...], t=0.02, closed=false).")),
                };
                if rows.len() < 2 || rows.iter().any(|r| r.len() < 2) {
                    return Err(format!("line {line}: sheet needs at least 2 rows of 2 points."));
                }
                let node = Node::Sheet(Arc::new(crate::fields::Sheet::new(&rows, pos(kn("t", 0.02)?, "t")?, kn("closed", 0.0)? != 0.0)));
                return self.place_prim(name, node, None, &k, line);
            }
            "import_mesh" => {
                let Some(Val::Str(path)) = a.first() else { return Err(format!("line {line}: import_mesh(\"file.glb\" | .obj | .stl, y_up=).")) };
                let real = self.resolve(path, line)?;
                let yup = k.get("y_up").map(|v| self.num(v, "y_up", line)).transpose()?.map(|x| x != 0.0);
                let node = crate::import::load_node(&real, yup, self.unit.1).map_err(|e| format!("line {line}: import_mesh(): {e}"))?;
                return self.place_prim(name, node, None, &k, line);
            }
            _ => unreachable!(),
        };
        self.place_prim(name, node, if height > 0.0 { Some(height) } else { None }, &k, line)
    }

    /// The settings every primitive takes: axis (x, y or z), rot, z0 (put its bottom at that height) and at (one
    /// position, or a list for several copies).
    fn place_prim(&mut self, name: &str, mut node: Node, height: Option<f64>, k: &BTreeMap<String, Val>, line: usize) -> Result<Val, String> {
        let allowed = [
            "place", "turn", "base_z", "axis", "round", "facets", "rings", "height", "size", "depth", "font", "m", "module", "h", "bore", "r", "smooth", "rx", "rz", "start", "end", "center", "holes", "pressure_angle", "t", "scale_end", "twist", "closed", "y_up",
        ];
        if let Some(bad) = k.keys().find(|x| !allowed.contains(&x.as_str())) {
            return Err(format!("line {line}: {name}: unknown setting '{bad}'."));
        }
        match k.get("axis") {
            Some(Val::Word(w) | Val::Str(w)) if w == "x" => node = turned(node, v3(0.0, 90.0, 0.0)),
            Some(Val::Word(w) | Val::Str(w)) if w == "y" => node = turned(node, v3(90.0, 0.0, 0.0)),
            _ => {}
        }
        if let Some(r) = k.get("turn") {
            node = turned(node, self.vec3(r, "turn", line)?);
        }
        if let Some(z0) = k.get("base_z") {
            let z0 = self.num(z0, "base_z", line)?;
            let bottom = match height {
                Some(h) if !k.contains_key("turn") && !k.contains_key("axis") => -h / 2.0,
                _ => extent(&node).0.z,
            };
            node = moved(node, v3(0.0, 0.0, z0 - bottom));
        }
        match k.get("place") {
            None => {}
            Some(Val::List(ps)) => {
                let copies = ps.iter().map(|p| self.vec3(p, "place", line).map(|v| moved(node.clone(), v))).collect::<Result<Vec<_>, _>>()?;
                node = Node::Union(copies, 0.0);
            }
            Some(p) => node = moved(node, self.vec3(p, "place", line)?),
        }
        let mut s = bare(node);
        s.opts.tags.push(name.to_string());
        Ok(Val::Shape(s))
    }
}

impl Ev {
    fn op(&mut self, v: Val, name: &str, args: &[Expr], kw: &[(String, Expr)], line: usize) -> Result<Val, String> {
        if let Val::None = v {
            return Err(format!("line {line}: nothing before .{name}."));
        }
        let Shape { node, mut opts } = self.full(v, &format!("the shape before | {name}"), line)?;
        let a: Vec<Val> = args.iter().map(|x| self.eval(x, line)).collect::<Result<_, _>>()?;
        let k = self.kwargs(kw, line)?;
        let n = |i: usize, what: &str| -> Result<f64, String> { a.get(i).ok_or_else(|| format!("line {line}: {name}(...) needs {what}.")).and_then(|v| self.num(v, what, line)) };
        let kn = |key: &str, d: f64| -> Result<f64, String> { k.get(key).map(|v| self.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let flag = |key: &str, d: bool| -> Result<bool, String> { kn(key, if d { 1.0 } else { 0.0 }).map(|x| x != 0.0) };
        let tag = name.to_string();
        let out = match name {
            "plus" | "minus" | "overlap" => {
                let other = self.full(a.first().cloned().ok_or(format!("line {line}: {name}(shape)."))?, name, line)?;
                for t in other.opts.tags {
                    if !opts.tags.contains(&t) {
                        opts.tags.push(t);
                    }
                }
                let other = other.node;
                let other = match k.get("place") {
                    Some(Val::List(ps)) => Node::Union(ps.iter().map(|p| self.vec3(p, "place", line).map(|q| moved(other.clone(), q))).collect::<Result<_, _>>()?, 0.0),
                    Some(p) => moved(other, self.vec3(p, "place", line)?),
                    None => other,
                };
                let smooth = kn("smooth", 0.0)?.max(0.0);
                match name {
                    "plus" => Node::Union(vec![node, other], smooth),
                    "minus" => Node::Subtract(Box::new(node), vec![other], smooth),
                    _ => Node::Intersect(vec![node, other], smooth),
                }
            }
            "shift" => moved(node, if a.len() >= 3 { v3(n(0, "x")?, n(1, "y")?, n(2, "z")?) } else { self.vec3(a.first().ok_or(format!("line {line}: shift(x, y, z)."))?, "shift", line)? }),
            "turn" => turned(node, if a.len() >= 3 { v3(n(0, "rx")?, n(1, "ry")?, n(2, "rz")?) } else { self.vec3(a.first().ok_or(format!("line {line}: turn(rx, ry, rz)."))?, "turn", line)? }),
            "resize" => {
                let s = if a.len() >= 3 { v3(n(0, "sx")?, n(1, "sy")?, n(2, "sz")?) } else { self.vec3(a.first().ok_or(format!("line {line}: resize(s) or resize(sx, sy, sz)."))?, "resize", line)? };
                crate::shape::place(node, Some(s), V3::ZERO, V3::ZERO).map_err(|e| format!("line {line}: {e}"))?
            }
            "mirror" => {
                let ax = Ev::axis_of(a.first().or(Some(&Val::Word("x".into()))), line)?;
                let flip = match ax {
                    0 => v3(-1.0, 1.0, 1.0),
                    1 => v3(1.0, -1.0, 1.0),
                    _ => v3(1.0, 1.0, -1.0),
                };
                let mirrored = Node::Transform(Box::new(node.clone()), M3([[flip.x, 0.0, 0.0], [0.0, flip.y, 0.0], [0.0, 0.0, flip.z]]), V3::ZERO, 1.0);
                Node::Union(vec![node, mirrored], 0.0)
            }
            "repeat" => {
                let count = n(0, "a count")?.round().clamp(1.0, 500.0) as usize;
                let step = match (a.get(1), k.get("step")) {
                    (Some(v), _) | (None, Some(v)) => self.vec3(v, "step", line)?,
                    _ => return Err(format!("line {line}: {name}(count, (dx, dy, dz)).")),
                };
                Node::Union((0..count).map(|i| moved(node.clone(), step * i as f64)).collect(), 0.0)
            }
            "repeat_around" => {
                let count = n(0, "a count")?.round().clamp(1.0, 500.0) as usize;
                let r = kn("r", a.get(1).map(|v| self.num(v, "r", line)).transpose()?.unwrap_or(0.0))?;
                let axis = Ev::axis_of(k.get("axis"), line)?;
                Node::Union(
                    (0..count)
                        .map(|i| {
                            let ang = 360.0 * i as f64 / count as f64;
                            match axis {
                                0 => turned(moved(node.clone(), v3(0.0, r, 0.0)), v3(ang, 0.0, 0.0)),
                                1 => turned(moved(node.clone(), v3(0.0, 0.0, r)), v3(0.0, ang, 0.0)),
                                _ => turned(moved(node.clone(), v3(r, 0.0, 0.0)), v3(0.0, 0.0, ang)),
                            }
                        })
                        .collect(),
                    0.0,
                )
            }
            "hollow" | "thicken" => {
                let t = n(0, "a wall thickness")?;
                if t <= 0.0 {
                    return Err(format!("line {line}: {name} thickness must be above 0."));
                }
                let open_top = flag("open_top", name == "hollow")?;
                let off = if name == "hollow" { -1.0 } else { kn("offset", -1.0)?.clamp(-1.0, 1.0) };
                // The wall; an open top is the cavity cut again, moved up through the top, so no two faces lie
                // flush (flush faces leave a skin).
                let wall = if name == "hollow" {
                    let inset = Node::Round(Box::new(node.clone()), -t);
                    Node::Subtract(Box::new(node.clone()), vec![inset], 0.0)
                } else {
                    Node::Solidify(Box::new(node.clone()), t, off)
                };
                if open_top {
                    let cavity = Node::Round(Box::new(node), -t * (1.0 - off) / 2.0);
                    Node::Subtract(Box::new(wall), vec![moved(cavity, v3(0.0, 0.0, 3.0 * t))], 0.0)
                } else {
                    wall
                }
            }
            "soften" | "round" => {
                let (sel, w) = match (a.first(), a.get(1)) {
                    (Some(Val::Word(s) | Val::Str(s)), Some(v)) => (s.clone(), self.num(v, "the width", line)?),
                    (Some(Val::Word(s) | Val::Str(s)), None) => (s.clone(), kn("w", 0.02)?),
                    (Some(Val::Num(x)), _) => ("all".to_string(), *x),
                    _ => ("all".to_string(), kn("w", 0.02)?),
                };
                if w <= 0.0 {
                    return Err(format!("line {line}: {name} width must be above 0."));
                }
                // round() always rounds; bevel's facets=1 (the default) is a flat chamfer, 2 or more round it.
                let chamfer = name == "soften" && kn("facets", 1.0)? <= 1.0;
                match sel.as_str() {
                    "all" | "sharp" => bevel_all(node, w, chamfer),
                    s if s.starts_with("sharp:") => bevel_all(node, w, chamfer),
                    "vertical" => bevel_vertical(node, w, chamfer),
                    "top_edge" => rims(node, w, chamfer, true, false),
                    "bottom_edge" => rims(node, w, chamfer, false, true),
                    "outer_edge" | "horizontal" => rims(node, w, chamfer, true, true),
                    "seam" => bevel_seams(node, w),
                    "boundary" => {
                        self.notes.push(format!("line {line}: soften(boundary): parts here are always closed solids, so they have no open boundary edges."));
                        node
                    }
                    s if s.starts_with("between:") => {
                        let pair: Vec<&str> = s["between:".len()..].split(',').collect();
                        let has = |w: &str| pair.contains(&w);
                        if has("top") && has("bottom") {
                            self.notes.push(format!("line {line}: the top and bottom faces do not meet; nothing to soften."));
                            node
                        } else if has("top") {
                            rims(node, w, chamfer, true, false)
                        } else if has("bottom") {
                            rims(node, w, chamfer, false, true)
                        } else {
                            bevel_vertical(node, w, chamfer)
                        }
                    }
                    other => return Err(format!("line {line}: soften edges are vertical, horizontal, top_edge, bottom_edge, outer_edge, sharp, sharp:<deg>, seam, boundary, between(a, b) or all (not {other}).")),
                }
            }
            "smooth_surface" => {
                let levels = a.first().map(|v| self.num(v, "levels", line)).transpose()?.unwrap_or(kn("levels", 1.0)?).clamp(1.0, 4.0);
                let crease = flag("crease", false)?;
                let (lo, hi) = extent(&node);
                let size = (hi - lo).x.min((hi - lo).y).min((hi - lo).z);
                let r = size * 0.06 * levels;
                if crease {
                    // Sharp rims kept: only the corners seen from above soften.
                    bevel_vertical(node, r, false)
                } else {
                    soften(node, r)
                }
            }
            "push_faces" => {
                let f = Ev::faces_of(a.first(), line)?.ok_or(format!("line {line}: push_faces(faces, d) with faces top, bottom, front, back, left, right, sides or all."))?;
                extrude_faces(node, f, n(1, "a distance")?)
            }
            "recess" => {
                let f = Ev::faces_of(a.first(), line)?.ok_or(format!("line {line}: recess(faces, amount, depth=0)."))?;
                let amt = n(1, "an amount")?;
                let depth = a.get(2).map(|v| self.num(v, "depth", line)).transpose()?.unwrap_or(kn("depth", 0.0)?);
                if depth == 0.0 {
                    self.notes.push(format!("line {line}: recess with depth 0 leaves the surface as it is (give depth= to sink or raise it)."));
                    node
                } else {
                    inset_faces(node, f, amt, depth)
                }
            }
            "warp" => self.deform(node, &a, &k, line)?,
            "slice" => {
                let nrm = k.get("normal").map(|v| self.vec3(v, "normal", line)).transpose()?.unwrap_or(v3(0.0, 0.0, 1.0));
                if nrm.len() < 1e-9 {
                    return Err(format!("line {line}: slice needs a normal that is not zero."));
                }
                let nrm = nrm.norm();
                let off = kn("offset", 0.0)?;
                // The side the normal points to is removed; clear_inner removes the other side instead.
                let keep = if flag("clear_inner", false)? { Node::Half(-nrm, -off) } else { Node::Half(nrm, off) };
                Node::Intersect(vec![node, keep], 0.0)
            }
            "material" => {
                let i = match a.first() {
                    Some(Val::Mat(i)) => *i,
                    Some(Val::Str(s)) if k.keys().all(|x| x == "faces") && self.materials.iter().any(|m| &m.0 == s) => self.materials.iter().position(|m| &m.0 == s).unwrap_or(0) + 1,
                    _ => self.make_mat(&a, &k, line)?,
                };
                match Ev::faces_of(k.get("faces"), line)? {
                    Some(f) if f != Faces::All => {
                        let (lo, hi) = extent(&node);
                        Node::PaintFaces(Box::new(node), i, f, (hi - lo).max_c() * 0.01 + 1e-4)
                    }
                    _ => Node::Paint(Box::new(node), i),
                }
            }
            "color" => {
                let c = if a.len() >= 3 {
                    json!([n(0, "r")?, n(1, "g")?, n(2, "b")?])
                } else {
                    match a.first() {
                        Some(Val::Str(s)) => json!(s),
                        Some(v) => Ev::to_json(v),
                        None => return Err(format!("line {line}: color(r, g, b) or color(\"#hex\").")),
                    }
                };
                let mut spec = serde_json::Map::new();
                spec.insert("color".into(), c);
                if a.len() >= 4 {
                    spec.insert("alpha".into(), json!(n(3, "alpha")?));
                }
                if let Some(al) = k.get("alpha") {
                    spec.insert("alpha".into(), Ev::to_json(al));
                }
                self.materials.push((format!("color{}", self.materials.len() + 1), J::Object(spec)));
                Node::Paint(Box::new(node), self.materials.len())
            }
            "rest_on" => {
                let base = self.shape(a.first().cloned().ok_or(format!("line {line}: rest_on(base part)."))?, "rest_on", line)?;
                let gap = kn("gap", 0.0)?;
                let (_, bhi) = extent(&base);
                let (lo, _) = extent(&node);
                moved(node, v3(0.0, 0.0, bhi.z + gap - lo.z))
            }
            "line_up" => {
                let axis = Ev::axis_of(a.first(), line)?;
                let side = Ev::word(a.get(1)).unwrap_or_else(|| "center".into());
                let val = n(2, "a value")?;
                let (lo, hi) = extent(&node);
                let now = match side.as_str() {
                    "min" => comp(lo, axis),
                    "max" => comp(hi, axis),
                    _ => (comp(lo, axis) + comp(hi, axis)) / 2.0,
                };
                moved(node, axis_vec(axis, val - now))
            }
            "drop_to" => {
                let z = a.first().map(|v| self.num(v, "z", line)).transpose()?.unwrap_or(0.0);
                let (lo, _) = extent(&node);
                moved(node, v3(0.0, 0.0, z - lo.z))
            }
            "smooth" => {
                opts.smooth = Some(a.first().map(|v| self.num(v, "angle", line)).transpose()?.unwrap_or(kn("angle", 35.0)?).clamp(0.0, 180.0));
                opts.weighted = flag("weighted", true)?;
                node
            }
            "flat" => {
                opts.smooth = Some(0.0);
                node
            }
            "unwrap" => {
                let angle = a.first().map(|v| self.num(v, "angle", line)).transpose()?.unwrap_or(kn("angle", 45.0)?);
                opts.unwrap = Some((angle.clamp(1.0, 179.0), kn("margin", 0.01)?.clamp(0.0, 0.2)));
                opts.tangents.get_or_insert(crate::scene::Tangents::Mikk);
                node
            }
            "tangents" => {
                let mode = Ev::word(a.first()).or_else(|| Ev::word(k.get("mode"))).unwrap_or_else(|| "mikk".into());
                opts.tangents = Some(match mode.as_str() {
                    "mikk" => crate::scene::Tangents::Mikk,
                    "radial" => crate::scene::Tangents::Radial(k.get("origin").map(|v| self.vec3(v, "origin", line)).transpose()?, k.get("axis").map(|v| self.vec3(v, "axis", line)).transpose()?),
                    o => return Err(format!("line {line}: tangents mode is \"mikk\" or \"radial\" (not {o}).")),
                });
                node
            }
            "vertex_paint" => {
                let col = |key: &str| -> Result<Option<V3>, String> {
                    match k.get(key) {
                        None => Ok(None),
                        Some(v) => crate::math::colour(&Ev::to_json(v)).map(Some).ok_or(format!("line {line}: vertex_paint {key}= is a colour.")),
                    }
                };
                let axis = Ev::axis_of(k.get("axis"), line)?;
                let (lo, hi) = extent(&node);
                opts.vcolor = Some(crate::scene::VColor {
                    color: col("color")?,
                    low: col("low")?,
                    high: col("high")?,
                    axis,
                    range: (comp(lo, axis), comp(hi, axis)),
                    sun: k.get("sun").map(|v| self.vec3(v, "sun", line)).transpose()?,
                    shadow: col("shadow")?,
                    ambient: kn("ambient", 0.35)?.clamp(0.0, 1.0),
                    steps: kn("steps", 0.0)?.max(0.0) as u32,
                    ao: kn("ao", 0.0)?.clamp(0.0, 1.0),
                    faces: Ev::faces_of(k.get("faces"), line)?,
                    multiply: flag("multiply", false)?,
                });
                node
            }
            "simplify" => {
                let ratio = a.first().map(|v| self.num(v, "ratio", line)).transpose()?.unwrap_or(kn("ratio", 0.5)?);
                if ratio <= 0.0 || ratio > 1.0 {
                    return Err(format!("line {line}: simplify ratio is above 0 and at most 1."));
                }
                opts.decimate = Some((ratio, Ev::faces_of(k.get("faces"), line)?));
                node
            }
            "rebuild_mesh" => {
                opts.remesh = Some(a.first().map(|v| self.num(v, "voxel_size", line)).transpose()?.unwrap_or(kn("voxel_size", 0.0)?).max(0.0));
                node
            }
            "group" => {
                opts.group = Some(Ev::word(a.first()).ok_or(format!("line {line}: group(\"a/b\")."))?);
                node
            }
            "anchor" => {
                opts.pivot = Some(self.pivot_of(a.first(), line)?);
                node
            }
            "label_spot" => {
                let label = Ev::word(a.first()).ok_or(format!("line {line}: label_spot(\"label\", size=(w, h), place=(x, y, z), normal=, up=, mode=)."))?;
                let size = k.get("size").map(|v| self.vec3(v, "size", line)).transpose()?.unwrap_or(v3(0.1, 0.1, 0.0));
                let (lo, hi) = extent(&node);
                opts.decals.push(crate::scene::Decal {
                    label,
                    size,
                    at: k.get("place").map(|v| self.vec3(v, "place", line)).transpose()?.unwrap_or((lo + hi) / 2.0),
                    normal: k.get("normal").map(|v| self.vec3(v, "normal", line)).transpose()?.unwrap_or(v3(0.0, 0.0, 1.0)).norm(),
                    up: k.get("up").map(|v| self.vec3(v, "up", line)).transpose()?.unwrap_or(v3(0.0, 1.0, 0.0)).norm(),
                    mode: Ev::word(k.get("mode")).unwrap_or_else(|| "foil_sticker".into()),
                });
                node
            }
            other => {
                let hint = if PRIMS.contains(&other) { format!(" ({other} makes a shape: use plus({other}(...)) or minus({other}(...)))") } else { format!(" (operations: {})", OPS.join(", ")) };
                return Err(format!("line {line}: unknown operation '{other}'{hint}."));
            }
        };
        if !opts.tags.contains(&tag) {
            opts.tags.push(tag);
        }
        Ok(Val::Shape(Shape { node: out, opts }))
    }

    fn deform(&mut self, node: Node, a: &[Val], k: &BTreeMap<String, Val>, line: usize) -> Result<Node, String> {
        use crate::fields::{from_local, to_local, Warp, WarpKind};
        let kind = Ev::word(a.first()).ok_or(format!("line {line}: warp(\"bend\" | \"twist\" | \"taper\" | \"curve\" | \"lattice\", ...)."))?;
        let kn = |key: &str, d: f64| -> Result<f64, String> { k.get(key).map(|v| self.num(v, key, line)).transpose().map(|x| x.unwrap_or(d)) };
        let axis = Ev::axis_of(k.get("axis"), line)?;
        let (lo, hi) = extent(&node);
        let centre = (lo + hi) / 2.0;
        if kind == "lattice" {
            let c = match k.get("corners") {
                Some(v) => self.points3(v, "corners", line)?,
                None => return Err(format!("line {line}: warp(\"lattice\", corners=[8 points in x, y, z bit order]).")),
            };
            if c.len() != 8 {
                return Err(format!("line {line}: lattice corners are 8 points (000, 100, 010, 110, 001, 101, 011, 111)."));
            }
            // The corners say where the part's box goes, in world space.
            let corners = [c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]];
            let w = Arc::new(Warp::new(WarpKind::Lattice { corners, lo, size: (hi - lo).max(V3::splat(1e-9)) }, 2, 0.0));
            return Ok(Node::Warp(Box::new(node), w));
        }
        // Work about the part's own centre line along the axis.
        let c_ab = {
            let l = to_local(centre, axis);
            from_local(v3(l.x, l.y, 0.0), axis)
        };
        let llo = to_local(lo - c_ab, axis);
        let lhi = to_local(hi - c_ab, axis);
        let reach = llo.x.abs().max(lhi.x.abs()).hypot(llo.y.abs().max(lhi.y.abs()));
        let (ulo, len) = (llo.z, (lhi.z - llo.z).max(1e-9));
        let centred = moved(node, -c_ab);
        let warp = |kind: WarpKind, r: f64| Arc::new(Warp::new(kind, axis, r));
        let w = match kind.as_str() {
            "bend" => {
                let ang = kn("angle", 45.0)?.to_radians();
                if ang.abs() < 1e-6 {
                    return Ok(moved(centred, c_ab));
                }
                // How far the part reaches towards the side it bends to sets how much the bend squeezes it.
                warp(WarpKind::Bend { angle: ang, lo: ulo, len }, if ang > 0.0 { lhi.x.max(0.0) } else { (-llo.x).max(0.0) })
            }
            "twist" => warp(WarpKind::Twist { rate: kn("angle", 45.0)?.to_radians() / len, lo: ulo }, reach),
            "taper" => {
                let f = kn("factor", 0.5)?;
                if f >= 1.0 {
                    return Err(format!("line {line}: taper factor must be below 1 (1 would shrink the far end to nothing)."));
                }
                warp(WarpKind::Taper { factor: f, lo: ulo, len }, reach)
            }
            "curve" => {
                let path = self.points3(k.get("path").ok_or(format!("line {line}: warp(\"curve\", path=[(x, y, z), ...])."))?, "the path", line)?;
                if path.len() < 2 {
                    return Err(format!("line {line}: warp curve: the path needs at least 2 points."));
                }
                let mut cum = vec![0.0];
                for w in path.windows(2) {
                    let l = cum.last().copied().unwrap_or(0.0) + (w[1] - w[0]).len();
                    cum.push(l);
                }
                let (_, nor, bin) = crate::fields::transport_frames(&path);
                // The part's start goes to the path's start and it follows the path in world space.
                return Ok(Node::Warp(Box::new(centred), warp(WarpKind::Curve { path, cum, n: nor, b: bin, lo: ulo }, reach)));
            }
            o => return Err(format!("line {line}: warp kinds are bend, twist, taper, curve and lattice (not {o}).")),
        };
        Ok(moved(Node::Warp(Box::new(centred), w), c_ab))
    }
}

/// Run a script. Each `name = shape` statement makes (or replaces) a part.
pub fn build(src: &str) -> Result<Built, String> {
    build_with(src, &Options::default())
}

/// Run a script with file access options.
pub fn build_with(src: &str, opts: &Options) -> Result<Built, String> {
    let toks = lex(src)?;
    let stmts = P { t: toks, i: 0 }.stmts()?;
    let mut ev = Ev {
        vars: BTreeMap::new(),
        parts: vec![],
        materials: vec![],
        camera: Default::default(),
        lights: J::Null,
        world: Default::default(),
        duration: 5.0,
        animate: BTreeMap::new(),
        notes: vec![],
        last: None,
        unit: ("m".into(), 1.0),
        smooth: None,
        pivot: None,
        groups: BTreeMap::new(),
        checkpoints: BTreeMap::new(),
        history: vec![],
        opts: Arc::new(opts.clone()),
    };
    let keep_history = src.contains("undo(");
    for s in &stmts {
        if let Stmt::Do(Expr::Call(n, _, _), line) = s {
            if n == "undo" {
                match ev.history.pop() {
                    Some(snap) => {
                        ev.restore(*snap);
                        ev.notes.push(format!("line {line}: undid the statement before."));
                    }
                    None => return Err(format!("line {line}: undo(): nothing to undo.")),
                }
                continue;
            }
        }
        if keep_history {
            let snap = ev.snapshot();
            ev.history.push(snap);
            if ev.history.len() > 32 {
                ev.history.remove(0);
            }
        }
        match s {
            Stmt::Def(name, params, body) => {
                ev.vars.insert(name.clone(), Val::Func(Arc::new((params.clone(), body.clone()))));
            }
            Stmt::Assign(name, e, line) => {
                let v = ev.eval(e, *line)?;
                let is_part = matches!(v, Val::Shape(_)) || (matches!(&v, Val::List(items) if !items.is_empty() && items.iter().all(|x| matches!(x, Val::Shape(_)))));
                let v = if let Val::List(_) = &v { if is_part { Val::Shape(ev.full(v, name, *line)?) } else { v } } else { v };
                if is_part && !name.starts_with('_') {
                    if !ev.parts.contains(name) {
                        ev.parts.push(name.clone());
                    }
                    ev.last = Some(name.clone());
                }
                if !is_part {
                    ev.parts.retain(|p| p != name);
                }
                ev.vars.insert(name.clone(), v);
            }
            Stmt::Do(e, line) => {
                ev.eval(e, *line)?;
            }
        }
    }
    if ev.parts.is_empty() {
        return Err("The script makes no parts yet: write name = shape, for example cup = cylinder(0.4, 0.9).hollow(0.04).".into());
    }
    // Into a scene.
    let materials: serde_json::Map<String, J> = ev.materials.iter().map(|(n, s)| (n.clone(), s.clone())).collect();
    let mut scene = serde_json::Map::new();
    scene.insert("materials".into(), J::Object(materials));
    scene.insert("objects".into(), J::Array(ev.parts.iter().map(|p| json!({ "name": p, "shape": { "sphere": 1 } })).collect()));
    // animate("camera", t=..., azimuth=, elevation=, distance=, fov=, target=, position=) keys a camera move.
    let mut cam = ev.camera.clone();
    if let Some(keys) = ev.animate.get("camera") {
        cam.insert("animate".into(), J::Array(keys.clone()));
    }
    if !cam.is_empty() {
        scene.insert("camera".into(), J::Object(cam));
    }
    if !ev.lights.is_null() {
        scene.insert("lights".into(), ev.lights.clone());
    }
    if !ev.world.is_empty() {
        scene.insert("world".into(), J::Object(ev.world.clone()));
    }
    scene.insert("duration".into(), json!(ev.duration));
    let mut out = Scene::from_json(&J::Object(scene))?;
    // Materials in the order the script made them (shapes refer to them by that position).
    let mut ordered = vec![out.materials[0].clone()];
    for (name, _) in &ev.materials {
        if let Some(m) = out.materials.iter().find(|m| &m.name == name) {
            ordered.push(m.clone());
        }
    }
    out.materials = ordered;
    for (i, p) in ev.parts.iter().enumerate() {
        if let Some(Val::Shape(s)) = ev.vars.get(p) {
            out.objects[i].shape = s.node.clone();
            out.objects[i].opts = s.opts.clone();
            if let Some(g) = ev.groups.get(p) {
                out.objects[i].opts.group = Some(g.clone());
            }
        }
        if let Some(keys) = ev.animate.get(p) {
            let wrapped = json!({ "objects": [{ "shape": { "sphere": 1 }, "animate": keys }] });
            let tmp = Scene::from_json(&wrapped).map_err(|e| format!("animate(\"{p}\"): {e}"))?;
            out.objects[i].keys = tmp.objects[0].keys.clone();
        }
    }
    for name in ev.animate.keys() {
        if name != "camera" && !ev.parts.contains(name) {
            return Err(format!("animate(\"{name}\"): there is no part called {name}."));
        }
    }
    out.unit = ev.unit.clone();
    out.smooth = ev.smooth.unwrap_or(35.0);
    out.pivot = ev.pivot.unwrap_or(Pivot::Origin);
    out.last = ev.last.clone();
    Ok(Built { scene: out, parts: ev.parts, notes: ev.notes })
}
