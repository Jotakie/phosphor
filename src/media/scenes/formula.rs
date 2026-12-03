//! Formula wallpapers: type a math expression, get a live wallpaper.
//!
//! The text is parsed once into a tiny stack-machine program (constants
//! folded), then run for every pixel of a small image. One value is
//! brightness; three comma-separated values are red, green and blue.

use super::*;

pub const DEFAULT: &str = "0.5 + 0.5*sin(r*10 - t*2 + sin(a*3 + t))";

/// (name, formula) examples offered in the settings app.
pub const FORMULA_EXAMPLES: &[(&str, &str)] = &[
    ("Ripples", "0.5 + 0.5*sin(r*14 - t*3)"),
    ("Twister", "0.5 + 0.5*sin(r*10 - t*2 + sin(a*3 + t))"),
    ("Galaxy", "pow(max(0, sin(a*2 + ln(r)*4 - t)), 3) * exp(-r*1.2) * 2.5"),
    (
        "Interference",
        "0.5 + 0.25*sin(hypot(x - 0.7, y)*16 - t*2) + 0.25*sin(hypot(x + 0.7, y)*16 - t*2)",
    ),
    ("Spiral", "fract(a/tau*4 + r*2 - t*0.25) * smoothstep(1.6, 0.1, r)"),
    (
        "Warped grid",
        "step(0.88, max(fract(x*5 + sin(y*3 + t)*0.3), fract(y*5 + cos(x*3 + t)*0.3)))",
    ),
    ("Clouds", "fbm(x*2 + t*0.15, y*2 - t*0.05)"),
    ("Mouse lens", "0.5 + 0.5*sin(x*24 + 8*exp(-md*md*5)) * cos(y*24 - t)"),
    ("Spotlight", "fbm(x*3, y*3 + t*0.2) * (0.25 + exp(-md*md*3))"),
    (
        "RGB plasma",
        "0.5 + 0.5*sin(x*3 + t), 0.5 + 0.5*sin(y*4 - t*1.3), 0.5 + 0.5*sin((x + y)*2 + t*0.7)",
    ),
];

pub const FORMULA_HELP: &str = "\
Variables: x, y (center is 0, y = ±1 at the top/bottom), r (distance from center), a (angle), \
t (seconds), u, v (0..1 across the screen), mx, my (mouse), md (distance to the mouse).
Functions: sin cos tan asin acos atan atan2 sinh cosh tanh abs sqrt exp ln log2 log10 pow \
floor ceil round fract sign min max mod clamp mix step smoothstep hypot noise fbm rand if.
Constants: pi, tau, e. Operators: + - * / % ^ and < > <= >= == != (give 1 or 0).
One value = brightness (0 dark, 1 bright). Three values separated by commas = red, green, blue.
Use `name = expression;` to define your own variables first.";

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f32),
    Name(String),
    Sym(&'static str),
    End,
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let at = i + 1;
        if c == '\n' {
            out.push((Tok::Sym(";"), at));
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                if i < chars.len() && chars[i].is_ascii_digit() {
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = save; // it was the constant `e` after a number, like `2e`
                }
            }
            let text: String = chars[start..i].iter().collect();
            let v: f32 = text
                .parse()
                .map_err(|_| format!("`{text}` isn't a number (character {at})"))?;
            out.push((Tok::Num(v), at));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push((Tok::Name(chars[start..i].iter().collect::<String>().to_lowercase()), at));
        } else {
            let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
            let sym = match two.as_str() {
                "<=" | ">=" | "==" | "!=" | "**" => {
                    i += 2;
                    match two.as_str() {
                        "<=" => "<=",
                        ">=" => ">=",
                        "==" => "==",
                        "!=" => "!=",
                        _ => "^",
                    }
                }
                _ => {
                    i += 1;
                    match c {
                        '+' => "+",
                        '-' | '\u{2212}' => "-",
                        '*' | '×' | '·' => "*",
                        '/' | '÷' => "/",
                        '%' => "%",
                        '^' => "^",
                        '(' | '[' => "(",
                        ')' | ']' => ")",
                        ',' => ",",
                        ';' => ";",
                        '=' => "=",
                        '<' => "<",
                        '>' => ">",
                        _ => return Err(format!("I don't know the symbol `{c}` (character {at})")),
                    }
                }
            };
            out.push((Tok::Sym(sym), at));
        }
    }
    out.push((Tok::End, chars.len() + 1));
    Ok(out)
}

// ---------------------------------------------------------------- syntax tree

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Abs,
    Sqrt,
    Exp,
    Ln,
    Log2,
    Log10,
    Floor,
    Ceil,
    Round,
    Fract,
    Sign,
    Sat,
    Atan2,
    Min,
    Max,
    Pow,
    Mod,
    Step,
    Hypot,
    Noise,
    Fbm,
    Rand,
    Clamp,
    Mix,
    Smoothstep,
    If,
}

const FUNCS: &[(&str, Func, usize)] = &[
    ("sin", Func::Sin, 1),
    ("cos", Func::Cos, 1),
    ("tan", Func::Tan, 1),
    ("asin", Func::Asin, 1),
    ("acos", Func::Acos, 1),
    ("atan", Func::Atan, 1),
    ("sinh", Func::Sinh, 1),
    ("cosh", Func::Cosh, 1),
    ("tanh", Func::Tanh, 1),
    ("abs", Func::Abs, 1),
    ("sqrt", Func::Sqrt, 1),
    ("exp", Func::Exp, 1),
    ("ln", Func::Ln, 1),
    ("log", Func::Ln, 1),
    ("log2", Func::Log2, 1),
    ("log10", Func::Log10, 1),
    ("floor", Func::Floor, 1),
    ("ceil", Func::Ceil, 1),
    ("round", Func::Round, 1),
    ("fract", Func::Fract, 1),
    ("sign", Func::Sign, 1),
    ("sat", Func::Sat, 1),
    ("atan2", Func::Atan2, 2),
    ("min", Func::Min, 2),
    ("max", Func::Max, 2),
    ("pow", Func::Pow, 2),
    ("mod", Func::Mod, 2),
    ("step", Func::Step, 2),
    ("hypot", Func::Hypot, 2),
    ("noise", Func::Noise, 2),
    ("fbm", Func::Fbm, 2),
    ("rand", Func::Rand, 2),
    ("clamp", Func::Clamp, 3),
    ("mix", Func::Mix, 3),
    ("lerp", Func::Mix, 3),
    ("smoothstep", Func::Smoothstep, 3),
    ("if", Func::If, 3),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Bin {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug)]
enum Node {
    Num(f32),
    Var(u8),
    Neg(Box<Node>),
    Bin(Bin, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

/// Built-in per-pixel / per-frame variables, in slot order.
const BUILTINS: &[&str] = &["x", "y", "r", "a", "t", "u", "v", "mx", "my", "md"];
const S_X: usize = 0;
const S_Y: usize = 1;
const S_R: usize = 2;
const S_A: usize = 3;
const S_T: usize = 4;
const S_U: usize = 5;
const S_V: usize = 6;
const S_MX: usize = 7;
const S_MY: usize = 8;
const S_MD: usize = 9;
const MAX_SLOTS: usize = 48;
const MAX_STACK: usize = 48;

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    names: Vec<String>,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].0
    }
    fn at(&self) -> usize {
        self.toks[self.pos].1
    }
    fn next(&mut self) -> Tok {
        let t = self.toks[self.pos].0.clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if *self.peek()
            == Tok::Sym(match s {
                "(" => "(",
                ")" => ")",
                "," => ",",
                ";" => ";",
                "=" => "=",
                _ => return false,
            })
        {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn describe(t: &Tok) -> String {
        match t {
            Tok::Num(v) => format!("`{v}`"),
            Tok::Name(n) => format!("`{n}`"),
            Tok::Sym(s) => format!("`{s}`"),
            Tok::End => "the end".into(),
        }
    }

    fn compare(&mut self) -> Result<Node, String> {
        let mut l = self.sum()?;
        loop {
            let op = match self.peek() {
                Tok::Sym("<") => Bin::Lt,
                Tok::Sym(">") => Bin::Gt,
                Tok::Sym("<=") => Bin::Le,
                Tok::Sym(">=") => Bin::Ge,
                Tok::Sym("==") => Bin::Eq,
                Tok::Sym("!=") => Bin::Ne,
                _ => return Ok(l),
            };
            self.next();
            let r = self.sum()?;
            l = Node::Bin(op, Box::new(l), Box::new(r));
        }
    }

    fn sum(&mut self) -> Result<Node, String> {
        let mut l = self.product()?;
        loop {
            let op = match self.peek() {
                Tok::Sym("+") => Bin::Add,
                Tok::Sym("-") => Bin::Sub,
                _ => return Ok(l),
            };
            self.next();
            let r = self.product()?;
            l = Node::Bin(op, Box::new(l), Box::new(r));
        }
    }

    fn product(&mut self) -> Result<Node, String> {
        let mut l = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Sym("*") => Bin::Mul,
                Tok::Sym("/") => Bin::Div,
                Tok::Sym("%") => Bin::Rem,
                // Implicit multiplication: `2x`, `3(x+1)`, `2 pi`.
                Tok::Num(_) | Tok::Name(_) | Tok::Sym("(") => {
                    let r = self.unary()?;
                    l = Node::Bin(Bin::Mul, Box::new(l), Box::new(r));
                    continue;
                }
                _ => return Ok(l),
            };
            self.next();
            let r = self.unary()?;
            l = Node::Bin(op, Box::new(l), Box::new(r));
        }
    }

    fn unary(&mut self) -> Result<Node, String> {
        match self.peek() {
            Tok::Sym("-") => {
                self.next();
                Ok(Node::Neg(Box::new(self.unary()?)))
            }
            Tok::Sym("+") => {
                self.next();
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Node, String> {
        let base = self.primary()?;
        if *self.peek() == Tok::Sym("^") {
            self.next();
            let exp = self.unary()?; // right-associative, allows 2^-x
            return Ok(Node::Bin(Bin::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Node, String> {
        let at = self.at();
        match self.next() {
            Tok::Num(v) => Ok(Node::Num(v)),
            Tok::Sym("(") => {
                let e = self.compare()?;
                if !self.eat(")") {
                    return Err(format!("A `)` is missing (character {})", self.at()));
                }
                Ok(e)
            }
            Tok::Name(n) => {
                if *self.peek() == Tok::Sym("(") {
                    self.next();
                    let Some(&(_, f, arity)) = FUNCS.iter().find(|(name, _, _)| *name == n) else {
                        return Err(format!("There's no function called `{n}` (character {at})"));
                    };
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.compare()?);
                            if self.eat(",") {
                                continue;
                            }
                            if self.eat(")") {
                                break;
                            }
                            return Err(format!(
                                "Expected `,` or `)` in {n}(…) but found {} (character {})",
                                Self::describe(self.peek()),
                                self.at()
                            ));
                        }
                    }
                    if args.len() != arity {
                        let s = if arity == 1 { "" } else { "s" };
                        return Err(format!(
                            "`{n}` takes {arity} value{s}, not {} (character {at})",
                            args.len()
                        ));
                    }
                    return Ok(Node::Call(f, args));
                }
                match n.as_str() {
                    "pi" => return Ok(Node::Num(std::f32::consts::PI)),
                    "tau" => return Ok(Node::Num(std::f32::consts::TAU)),
                    "e" => return Ok(Node::Num(std::f32::consts::E)),
                    "time" => return Ok(Node::Var(S_T as u8)),
                    _ => {}
                }
                match self.names.iter().position(|v| *v == n) {
                    Some(slot) => Ok(Node::Var(slot as u8)),
                    None if FUNCS.iter().any(|(name, _, _)| *name == n) => {
                        Err(format!("`{n}` is a function: write {n}(…) (character {at})"))
                    }
                    None => Err(format!(
                        "I don't know `{n}` (character {at}). Variables are x, y, r, a, t, u, v, mx, my, md."
                    )),
                }
            }
            Tok::End => Err("The formula ends too early".into()),
            t => Err(format!("Didn't expect {} here (character {at})", Self::describe(&t))),
        }
    }
}

// ---------------------------------------------------------------- program

#[derive(Clone, Copy, Debug)]
enum Op {
    Num(f32),
    Load(u8),
    Store(u8),
    Neg,
    Bin(Bin),
    F(Func, u8),
}

#[derive(Debug)]
struct Program {
    ops: Vec<Op>,
    outputs: usize,
}

fn fold(n: Node) -> Node {
    match n {
        Node::Neg(a) => match fold(*a) {
            Node::Num(v) => Node::Num(-v),
            a => Node::Neg(Box::new(a)),
        },
        Node::Bin(op, a, b) => match (fold(*a), fold(*b)) {
            (Node::Num(x), Node::Num(y)) => Node::Num(bin(op, x, y)),
            (a, b) => Node::Bin(op, Box::new(a), Box::new(b)),
        },
        Node::Call(f, args) => {
            let args: Vec<Node> = args.into_iter().map(fold).collect();
            // Noise needs the scene's helpers but is deterministic, so it folds too.
            if args.iter().all(|a| matches!(a, Node::Num(_))) {
                let v: Vec<f32> = args
                    .iter()
                    .map(|a| if let Node::Num(x) = a { *x } else { 0.0 })
                    .collect();
                return Node::Num(call(f, &v, None));
            }
            Node::Call(f, args)
        }
        n => n,
    }
}

fn emit(n: &Node, ops: &mut Vec<Op>, depth: &mut usize, max: &mut usize) {
    match n {
        Node::Num(v) => {
            ops.push(Op::Num(*v));
            *depth += 1;
        }
        Node::Var(s) => {
            ops.push(Op::Load(*s));
            *depth += 1;
        }
        Node::Neg(a) => {
            emit(a, ops, depth, max);
            ops.push(Op::Neg);
        }
        Node::Bin(op, a, b) => {
            emit(a, ops, depth, max);
            emit(b, ops, depth, max);
            ops.push(Op::Bin(*op));
            *depth -= 1;
        }
        Node::Call(f, args) => {
            for a in args {
                emit(a, ops, depth, max);
            }
            ops.push(Op::F(*f, args.len() as u8));
            *depth -= args.len() - 1;
        }
    }
    *max = (*max).max(*depth);
}

fn compile(src: &str) -> Result<Program, String> {
    let toks = lex(src)?;
    let mut p = Parser {
        toks,
        pos: 0,
        names: BUILTINS.iter().map(|s| s.to_string()).collect(),
    };
    let mut ops = Vec::new();
    let mut outputs = Vec::new();
    let (mut depth, mut max) = (0usize, 0usize);
    loop {
        while p.eat(";") {}
        if *p.peek() == Tok::End {
            break;
        }
        if !outputs.is_empty() {
            return Err(format!(
                "Only the last line can be the result; put `;` between definitions (character {})",
                p.at()
            ));
        }
        // `name = expression` defines a variable.
        if let (Tok::Name(n), Tok::Sym("=")) = (p.peek().clone(), p.toks[p.pos + 1].0.clone()) {
            if BUILTINS.contains(&n.as_str()) || ["pi", "tau", "e", "time"].contains(&n.as_str()) {
                return Err(format!("`{n}` is built in; pick another name (character {})", p.at()));
            }
            p.next();
            p.next();
            let e = fold(p.compare()?);
            let slot = match p.names.iter().position(|v| *v == n) {
                Some(s) => s,
                None => {
                    if p.names.len() >= MAX_SLOTS {
                        return Err("Too many variables".into());
                    }
                    p.names.push(n);
                    p.names.len() - 1
                }
            };
            emit(&e, &mut ops, &mut depth, &mut max);
            ops.push(Op::Store(slot as u8));
            depth -= 1;
            if !matches!(p.peek(), Tok::Sym(";") | Tok::End) {
                return Err(format!(
                    "Expected `;` after the definition but found {} (character {})",
                    Parser::describe(p.peek()),
                    p.at()
                ));
            }
            continue;
        }
        loop {
            outputs.push(fold(p.compare()?));
            if !p.eat(",") {
                break;
            }
        }
        if !matches!(p.peek(), Tok::Sym(";") | Tok::End) {
            return Err(format!(
                "Didn't expect {} here (character {}). Is an operator missing?",
                Parser::describe(p.peek()),
                p.at()
            ));
        }
    }
    match outputs.len() {
        0 => return Err("Type a formula, like 0.5 + 0.5*sin(x*10 + t)".into()),
        1 | 3 => {}
        n => {
            return Err(format!(
                "A formula gives 1 value (brightness) or 3 values (red, green, blue). This one gives {n}."
            ))
        }
    }
    for o in &outputs {
        emit(o, &mut ops, &mut depth, &mut max);
    }
    if max > MAX_STACK {
        return Err("This formula is nested too deeply".into());
    }
    Ok(Program {
        outputs: outputs.len(),
        ops,
    })
}

#[inline]
fn bin(op: Bin, a: f32, b: f32) -> f32 {
    let t = |c: bool| if c { 1.0 } else { 0.0 };
    match op {
        Bin::Add => a + b,
        Bin::Sub => a - b,
        Bin::Mul => a * b,
        Bin::Div => a / b,
        Bin::Rem => a.rem_euclid(b),
        Bin::Pow => pow(a, b),
        Bin::Lt => t(a < b),
        Bin::Gt => t(a > b),
        Bin::Le => t(a <= b),
        Bin::Ge => t(a >= b),
        Bin::Eq => t((a - b).abs() < 1e-6),
        Bin::Ne => t((a - b).abs() >= 1e-6),
    }
}

#[inline]
fn pow(a: f32, b: f32) -> f32 {
    if b == 2.0 {
        a * a
    } else if b == 3.0 {
        a * a * a
    } else if a < 0.0 && b.fract() == 0.0 {
        a.powi(b as i32)
    } else {
        a.powf(b)
    }
}

#[inline]
fn call(f: Func, v: &[f32], trig: Option<&Trig>) -> f32 {
    let sin = |x: f32| trig.map_or(x.sin(), |t| t.sin(x));
    let cos = |x: f32| trig.map_or(x.cos(), |t| t.cos(x));
    match f {
        Func::Sin => sin(v[0]),
        Func::Cos => cos(v[0]),
        Func::Tan => v[0].tan(),
        Func::Asin => v[0].clamp(-1.0, 1.0).asin(),
        Func::Acos => v[0].clamp(-1.0, 1.0).acos(),
        Func::Atan => v[0].atan(),
        Func::Sinh => v[0].sinh(),
        Func::Cosh => v[0].cosh(),
        Func::Tanh => v[0].tanh(),
        Func::Abs => v[0].abs(),
        Func::Sqrt => v[0].max(0.0).sqrt(),
        Func::Exp => v[0].min(80.0).exp(),
        Func::Ln => v[0].ln(),
        Func::Log2 => v[0].log2(),
        Func::Log10 => v[0].log10(),
        Func::Floor => v[0].floor(),
        Func::Ceil => v[0].ceil(),
        Func::Round => v[0].round(),
        Func::Fract => v[0] - v[0].floor(),
        Func::Sign => {
            if v[0] > 0.0 {
                1.0
            } else if v[0] < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        Func::Sat => v[0].clamp(0.0, 1.0),
        Func::Atan2 => atan2(v[0], v[1]),
        Func::Min => v[0].min(v[1]),
        Func::Max => v[0].max(v[1]),
        Func::Pow => pow(v[0], v[1]),
        Func::Mod => v[0].rem_euclid(v[1]),
        Func::Step => {
            if v[1] >= v[0] {
                1.0
            } else {
                0.0
            }
        }
        Func::Hypot => (v[0] * v[0] + v[1] * v[1]).sqrt(),
        Func::Noise => noise(v[0], v[1], 7),
        Func::Fbm => fbm(v[0], v[1], 4, 7),
        Func::Rand => hash(v[0].floor() as i32, v[1].floor() as i32, 9),
        Func::Clamp => v[0].max(v[1]).min(v[2]),
        Func::Mix => v[0] + (v[1] - v[0]) * v[2],
        Func::Smoothstep => smoothstep(v[0], v[1], v[2]),
        Func::If => {
            if v[0] > 0.0 {
                v[1]
            } else {
                v[2]
            }
        }
    }
}

impl Program {
    #[inline]
    fn run(&self, vars: &mut [f32; MAX_SLOTS], stack: &mut [f32; MAX_STACK], trig: &Trig) {
        let mut sp = 0usize;
        for op in &self.ops {
            match *op {
                Op::Num(v) => {
                    stack[sp] = v;
                    sp += 1;
                }
                Op::Load(s) => {
                    stack[sp] = vars[s as usize];
                    sp += 1;
                }
                Op::Store(s) => {
                    sp -= 1;
                    vars[s as usize] = stack[sp];
                }
                Op::Neg => stack[sp - 1] = -stack[sp - 1],
                Op::Bin(b) => {
                    sp -= 1;
                    stack[sp - 1] = bin(b, stack[sp - 1], stack[sp]);
                }
                Op::F(f, n) => {
                    let n = n as usize;
                    sp -= n - 1;
                    stack[sp - 1] = match n {
                        1 => call(f, &[stack[sp - 1]], Some(trig)),
                        2 => call(f, &[stack[sp - 1], stack[sp]], Some(trig)),
                        _ => call(f, &[stack[sp - 1], stack[sp], stack[sp + 1]], Some(trig)),
                    };
                }
            }
        }
    }

    fn uses(&self, slot: usize) -> bool {
        self.ops.iter().any(|o| matches!(o, Op::Load(s) if *s as usize == slot))
    }
}

// ---------------------------------------------------------------- source

pub struct Formula {
    prog: Program,
    img: Img,
    trig: Trig,
    pointer: Option<(f32, f32)>,
    uses_t: bool,
    uses_mouse: bool,
    uses_polar: bool,
    uses_md: bool,
    drawn_mouse: (f32, f32),
    first: bool,
}

impl Formula {
    pub fn new(src: &str, aspect: f32, detail: usize) -> Result<Formula, String> {
        let prog = compile(src).map_err(|e| format!("Formula: {e}"))?;
        let (w, h) = size(aspect, detail, 110, 170);
        let uses_md = prog.uses(S_MD);
        Ok(Formula {
            uses_t: prog.uses(S_T),
            uses_mouse: prog.uses(S_MX) || prog.uses(S_MY) || uses_md,
            uses_polar: prog.uses(S_R) || prog.uses(S_A),
            uses_md,
            prog,
            img: Img::new(w, h),
            trig: Trig::new(),
            pointer: None,
            drawn_mouse: (f32::NAN, f32::NAN),
            first: true,
        })
    }
}

impl Source for Formula {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        let half = hf * 0.5;
        let (pu, pv) = self.pointer.unwrap_or_else(|| drift_point(t));
        let (mx, my) = ((pu * wf - wf * 0.5) / half, -(pv * hf - half) / half);
        let mouse_moved = (mx - self.drawn_mouse.0).abs() > 1e-4 || (my - self.drawn_mouse.1).abs() > 1e-4;
        if !self.first && !self.uses_t && !(self.uses_mouse && mouse_moved) {
            return Ok(false);
        }
        self.first = false;
        self.drawn_mouse = (mx, my);
        let mut vars = [0.0f32; MAX_SLOTS];
        let mut stack = [0.0f32; MAX_STACK];
        vars[S_T] = t;
        vars[S_MX] = mx;
        vars[S_MY] = my;
        let n = self.prog.outputs;
        for py in 0..h {
            let y = -(py as f32 + 0.5 - half) / half;
            let v = 1.0 - (py as f32 + 0.5) / hf;
            for px in 0..w {
                let x = (px as f32 + 0.5 - wf * 0.5) / half;
                vars[S_X] = x;
                vars[S_Y] = y;
                vars[S_U] = (px as f32 + 0.5) / wf;
                vars[S_V] = v;
                if self.uses_polar {
                    vars[S_R] = (x * x + y * y).sqrt();
                    vars[S_A] = atan2(y, x);
                }
                if self.uses_md {
                    vars[S_MD] = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
                }
                self.prog.run(&mut vars, &mut stack, &self.trig);
                let i = (py * w + px) * 3;
                if n == 1 {
                    let b = (stack[0].clamp(0.0, 1.0) * 255.0) as u8;
                    self.img.rgb[i..i + 3].copy_from_slice(&[b, b, b]);
                } else {
                    for (o, v) in self.img.rgb[i..i + 3].iter_mut().zip(&stack) {
                        *o = (v.clamp(0.0, 1.0) * 255.0) as u8;
                    }
                }
            }
        }
        Ok(true)
    }
    fn image(&self) -> &Img {
        &self.img
    }
    fn next_due(&self) -> Option<f64> {
        None
    }
    fn animated(&self) -> bool {
        self.uses_t || self.uses_mouse
    }
    fn describe(&self) -> String {
        "Built-in · Formula".into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        self.uses_mouse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(src: &str, x: f32, y: f32, t: f32) -> Vec<f32> {
        let p = compile(src).unwrap();
        let mut vars = [0.0; MAX_SLOTS];
        let mut stack = [0.0; MAX_STACK];
        vars[S_X] = x;
        vars[S_Y] = y;
        vars[S_T] = t;
        vars[S_R] = (x * x + y * y).sqrt();
        p.run(&mut vars, &mut stack, &Trig::new());
        stack[..p.outputs].to_vec()
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert!((eval("1 + 2*3", 0.0, 0.0, 0.0)[0] - 7.0).abs() < 1e-6);
        assert!((eval("-2^2", 0.0, 0.0, 0.0)[0] + 4.0).abs() < 1e-6);
        assert!((eval("2^3^2", 0.0, 0.0, 0.0)[0] - 512.0).abs() < 1e-3);
        assert!((eval("2x + 1", 3.0, 0.0, 0.0)[0] - 7.0).abs() < 1e-6);
        assert!((eval("(x < 1) + (y >= 2)", 0.5, 2.0, 0.0)[0] - 2.0).abs() < 1e-6);
        assert!((eval("k = x*2; k + 1", 1.5, 0.0, 0.0)[0] - 4.0).abs() < 1e-6);
        assert_eq!(eval("x, y, t", 1.0, 2.0, 3.0), vec![1.0, 2.0, 3.0]);
        assert!((eval("sin(pi/2)", 0.0, 0.0, 0.0)[0] - 1.0).abs() < 1e-4);
        assert!((eval("mix(0, 10, 0.25)", 0.0, 0.0, 0.0)[0] - 2.5).abs() < 1e-6);
    }

    #[test]
    fn friendly_errors() {
        assert!(compile("sin(x").unwrap_err().contains(")"));
        assert!(compile("foo(x)").unwrap_err().contains("foo"));
        assert!(compile("x, y").unwrap_err().contains("1 value"));
        assert!(compile("q + 1").unwrap_err().contains("`q`"));
        assert!(compile("x = 2; x").unwrap_err().contains("built in"));
        assert!(compile("").is_err());
        for (_, f) in FORMULA_EXAMPLES {
            compile(f).unwrap();
        }
    }
}
