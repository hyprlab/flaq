//! A language's plural rule, from its catalog's Plural-Forms header: the
//! C expression that picks which form a count takes, such as
//! `plural=(n != 1);` for English or a three-form rule for Polish.

#[derive(Debug)]
enum Expr {
    N,
    Num(u64),
    Not(Box<Expr>),
    Op(char, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}

pub struct Rule {
    forms: usize,
    expr: Expr,
}

impl Rule {
    pub fn english() -> Self {
        Self { forms: 2, expr: Expr::Op('≠', Box::new(Expr::N), Box::new(Expr::Num(1))) }
    }

    /// `nplurals=N; plural=EXPR;`
    pub fn parse(header: &str) -> Option<Self> {
        let mut forms = None;
        let mut expr = None;
        for part in header.split(';') {
            let Some((key, value)) = part.split_once('=') else { continue };
            match key.trim() {
                "nplurals" => forms = value.trim().parse().ok(),
                "plural" => {
                    let tokens = tokenize(value)?;
                    let mut parser = Parser { tokens, at: 0 };
                    let parsed = parser.ternary()?;
                    expr = (parser.at == parser.tokens.len()).then_some(parsed);
                }
                _ => {}
            }
            if forms.is_some() && expr.is_some() {
                break;
            }
        }
        Some(Self { forms: forms?, expr: expr? })
    }

    /// Which form `n` takes: 0 for the first.
    pub fn form(&self, n: u64) -> usize {
        (eval(&self.expr, n) as usize).min(self.forms.saturating_sub(1))
    }
}

fn eval(e: &Expr, n: u64) -> u64 {
    let b = |v: bool| v as u64;
    match e {
        Expr::N => n,
        Expr::Num(v) => *v,
        Expr::Not(a) => b(eval(a, n) == 0),
        Expr::If(c, a, z) => eval(if eval(c, n) != 0 { a } else { z }, n),
        Expr::Op(op, a, z) => {
            let (x, y) = (eval(a, n), eval(z, n));
            match op {
                '|' => b(x != 0 || y != 0),
                '&' => b(x != 0 && y != 0),
                '=' => b(x == y),
                '≠' => b(x != y),
                '<' => b(x < y),
                '>' => b(x > y),
                '≤' => b(x <= y),
                '≥' => b(x >= y),
                '+' => x.wrapping_add(y),
                '-' => x.wrapping_sub(y),
                '*' => x.wrapping_mul(y),
                '/' => x.checked_div(y).unwrap_or(0),
                '%' => x.checked_rem(y).unwrap_or(0),
                _ => 0,
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Token {
    N,
    Num(u64),
    Op(char),
}

/// Two-character operators become one character: || && == != <= >=.
fn tokenize(text: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let pair: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        let two = match pair.as_str() {
            "||" => Some('|'),
            "&&" => Some('&'),
            "==" => Some('='),
            "!=" => Some('≠'),
            "<=" => Some('≤'),
            ">=" => Some('≥'),
            _ => None,
        };
        if let Some(op) = two {
            out.push(Token::Op(op));
            i += 2;
        } else if chars[i] == 'n' {
            out.push(Token::N);
            i += 1;
        } else if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            out.push(Token::Num(chars[start..i].iter().collect::<String>().parse().ok()?));
        } else if "?:<>+-*/%!()".contains(chars[i]) {
            out.push(Token::Op(chars[i]));
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

/// Each level of C's precedence, loosest first, below the ternary.
const LEVELS: &[&[char]] = &[&['|'], &['&'], &['=', '≠'], &['<', '>', '≤', '≥'], &['+', '-'], &['*', '/', '%']];

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn eat(&mut self, op: char) -> bool {
        let found = self.peek() == Some(&Token::Op(op));
        self.at += found as usize;
        found
    }

    fn ternary(&mut self) -> Option<Expr> {
        let cond = self.binary(0)?;
        if !self.eat('?') {
            return Some(cond);
        }
        let then = self.ternary()?;
        self.eat(':').then_some(())?;
        let otherwise = self.ternary()?;
        Some(Expr::If(Box::new(cond), Box::new(then), Box::new(otherwise)))
    }

    fn binary(&mut self, level: usize) -> Option<Expr> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        while let Some(&op) = LEVELS[level].iter().find(|op| self.peek() == Some(&Token::Op(**op))) {
            self.at += 1;
            left = Expr::Op(op, Box::new(left), Box::new(self.binary(level + 1)?));
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Expr> {
        if self.eat('!') {
            return Some(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat('(') {
            let inner = self.ternary()?;
            return self.eat(')').then_some(inner);
        }
        let token = self.peek()?.clone();
        self.at += 1;
        match token {
            Token::N => Some(Expr::N),
            Token::Num(v) => Some(Expr::Num(v)),
            Token::Op(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms(rule: &str, ns: &[u64]) -> Vec<usize> {
        let rule = Rule::parse(rule).unwrap();
        ns.iter().map(|n| rule.form(*n)).collect()
    }

    #[test]
    fn rules_pick_the_form_each_language_uses() {
        assert_eq!(forms("nplurals=2; plural=(n != 1);", &[0, 1, 2]), [1, 0, 1]);
        assert_eq!(forms("nplurals=2; plural=(n > 1);", &[0, 1, 2]), [0, 0, 1], "French");
        assert_eq!(forms("nplurals=1; plural=0;", &[1, 5]), [0, 0], "Japanese");
        let russian =
            "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);";
        assert_eq!(forms(russian, &[1, 2, 5, 11, 21, 22, 25, 111]), [0, 1, 2, 2, 0, 1, 2, 2]);
        let arabic =
            "nplurals=6; plural=n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5;";
        assert_eq!(forms(arabic, &[0, 1, 2, 3, 11, 100]), [0, 1, 2, 3, 4, 5]);
        assert!(Rule::parse("nplurals=2; plural=n ! 1;").is_none(), "not an expression");
        assert!(Rule::parse("nplurals=2; plural=(n != 1;").is_none(), "unbalanced");
    }
}
