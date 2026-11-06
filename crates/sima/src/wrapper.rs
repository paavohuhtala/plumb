//! `#[inline]` wrappers: library functions whose calls expand to their bodies
//! ([sima-design.md](../../../docs/sima-design.md#primitives-and-the-standard-library)).
//!
//! A parameter stands for the place a call passes, read wherever the body reads it, or for the
//! number it passes where a primitive takes a number. The decompiler recognises a wrapper whose
//! body is one node.

use simantics_asm::mnemonic;
use simantics_asm::owner::{DataRef, LITERAL, PARAM};
use simantics_asm::prim::{Field, Kind};
use simantics_asm::prims;

use crate::ast::*;
use crate::library::Location;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapper {
    pub name: String,
    pub params: Vec<String>,
    /// One per parameter; `None` is `i16`.
    pub param_types: Vec<Option<Type>>,
    /// `-> bool`: the body's tail is a condition, and a call is one. Otherwise a call is a
    /// statement.
    pub returns: bool,
    pub body: Block,
    pub doc: Option<String>,
    pub at: Location,
}

/// The data owners whose index is read from a parameter (`stack.attr[param[0]]`).
const PARAM_INDEXED: [u8; 2] = [0x16, 0x32];

impl Wrapper {
    /// A wrapper from its function, read by [`crate::parse::wrapper`], or what is wrong with it.
    pub fn new(f: Function, returns: bool, doc: Option<String>, at: Location) -> Result<Self, String> {
        if f.header.id.is_some() || f.header.name.is_some() {
            return Err("a wrapper is no tree, so it takes no `#[bhav(…)]`".to_owned());
        }
        if f.me {
            return Err("a wrapper's body reads `me` as it is; it takes no `me`".to_owned());
        }
        if f.results.is_some() {
            return Err("a wrapper returns nothing or `bool`".to_owned());
        }
        if !f.vars.is_empty() {
            return Err("a wrapper declares no variables".to_owned());
        }
        let params = f
            .params
            .iter()
            .map(|p| {
                p.clone()
                    .ok_or_else(|| "every parameter of a wrapper has a name".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        match (returns, &f.body.tail) {
            (true, None) => return Err("a wrapper returning `bool` ends in a condition".to_owned()),
            (false, Some(_)) => return Err("a wrapper without `-> bool` ends in a statement".to_owned()),
            _ => {}
        }
        if f.body.stmts.is_empty() && f.body.tail.is_none() {
            return Err("a wrapper's body is empty".to_owned());
        }
        check(&f.body)?;
        let mut body = f.body;
        let mut indexed = false;
        body.visit_places(&mut |_, p| {
            indexed |= matches!(p, Place::Ref(r) if PARAM_INDEXED.contains(&r.owner));
        });
        if indexed {
            return Err("a wrapper's parameter stands for a place, so it can't index one".to_owned());
        }
        Ok(Self {
            name: f.name,
            params,
            param_types: f.param_types,
            returns,
            body,
            doc,
            at,
        })
    }

    /// The body with the call's arguments in place of the parameters.
    pub fn expand(&self, args: &[Place]) -> Result<Block, String> {
        if args.len() != self.params.len() {
            return Err(format!(
                "`{}` takes {} arguments, and the call passes {}",
                self.name,
                self.params.len(),
                args.len()
            ));
        }
        let mut body = self.body.clone();
        let mut problem = None;
        for_each_node(&mut body, &mut |e| {
            if let NodeExpr::Intrinsic(i) = e
                && let Err(why) = numbers(i, args)
            {
                problem.get_or_insert(why);
            }
        });
        if let Some(why) = problem {
            return Err(why);
        }
        body.visit_places(&mut |_, p| {
            if let Place::Ref(r) = p
                && r.owner == PARAM
                && let Some(a) = args.get(r.value as usize)
            {
                *p = *a;
            }
        });
        Ok(body)
    }

    /// The one node a call stands for, when the body is one node: what the decompiler matches.
    pub fn node(&self) -> Option<WrapperNode<'_>> {
        match (&self.body.stmts[..], &self.body.tail) {
            ([s], None) if s.label.is_none() => match &s.kind {
                StmtKind::Assign(a) => Some(WrapperNode::Assign(a)),
                StmtKind::Eval(e, on_false) => Some(WrapperNode::Node(e, *on_false)),
                _ => None,
            },
            ([], Some(Cond::Node(e))) => Some(WrapperNode::Node(e, OnFalse::Error)),
            _ => None,
        }
    }
}

/// A wrapper's body that is one node.
#[derive(Debug, Clone, Copy)]
pub enum WrapperNode<'w> {
    Assign(&'w Assign),
    /// A node expression, and what the body does on its false exit.
    Node(&'w NodeExpr, OnFalse),
}

/// What a call's false exit does, given the body's last node's: a body that ignores its false
/// exit is called plainly.
pub fn on_false(body: OnFalse, call: OnFalse) -> Result<OnFalse, String> {
    match (body, call) {
        (OnFalse::Ignore, OnFalse::Error) => Ok(OnFalse::Ignore),
        (OnFalse::Ignore, _) => Err("the wrapper ignores its false exit already".to_owned()),
        (_, call) => Ok(call),
    }
}

/// The statements a wrapper's body may hold: assignments, primitives and calls, `assert`s,
/// `error()`, and `if`s of those. A wrapper leaves at its end.
fn check(b: &Block) -> Result<(), String> {
    for s in &b.stmts {
        if s.label.is_some() {
            return Err("a wrapper's body has no labels".to_owned());
        }
        match &s.kind {
            StmtKind::Assign(_) | StmtKind::Assert(_) | StmtKind::Error => {}
            StmtKind::Eval(_, OnFalse::Return) => {
                return Err("a wrapper's body doesn't return; `?` would return from the caller".to_owned());
            }
            StmtKind::Eval(..) => {}
            StmtKind::If(_, a, b) => {
                for b in std::iter::once(a).chain(b) {
                    if b.tail.is_some() {
                        return Err("a wrapper's `if` holds statements".to_owned());
                    }
                    check(b)?;
                }
            }
            _ => return Err("a wrapper's body holds assignments, primitives, calls and `if`s".to_owned()),
        }
    }
    Ok(())
}

/// Calls `f` on every node expression of a wrapper's body.
fn for_each_node(b: &mut Block, f: &mut dyn FnMut(&mut NodeExpr)) {
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Eval(e, _) => f(e),
            StmtKind::Assert(c) => cond_nodes(c, f),
            StmtKind::If(c, a, b) => {
                cond_nodes(c, f);
                for_each_node(a, f);
                if let Some(b) = b {
                    for_each_node(b, f);
                }
            }
            _ => {}
        }
    }
    if let Some(c) = &mut b.tail {
        cond_nodes(c, f);
    }
}

fn cond_nodes(c: &mut Cond, f: &mut dyn FnMut(&mut NodeExpr)) {
    match c {
        Cond::Node(e) => f(e),
        Cond::Not(c) => cond_nodes(c, f),
        Cond::And(v) | Cond::Or(v) => v.iter_mut().for_each(|c| cond_nodes(c, f)),
        _ => {}
    }
}

/// The fields of a primitive as the parser reads them.
pub fn fields(name: &str) -> Option<&'static [Field]> {
    let op = mnemonic::opcode(name)?;
    let spec = prims::spec(op)?;
    let version = simantics_asm::upgrade::newest(op as u16).max(spec.variants.last().map_or(0, |v| v.0));
    Some(spec.fields(version))
}

/// Whether a field takes a number rather than a place.
pub fn numeric(f: &Field) -> bool {
    !matches!(
        f.kind,
        Kind::Owner(..) | Kind::Mode(..) | Kind::Fixed(..) | Kind::Choice(..) | Kind::Args(_) | Kind::Flag(..)
    )
}

/// Replaces the parameters standing for numbers in `i` with the numbers `args` pass.
fn numbers(i: &mut Intrinsic, args: &[Place]) -> Result<(), String> {
    let Some(fields) = fields(&i.name) else { return Ok(()) };
    for a in &mut i.args {
        let Arg::Named(name, value) = a else { continue };
        let ArgValue::Place(Place::Ref(r)) = value else {
            continue;
        };
        let Some(f) = fields.iter().find(|f| f.name == name) else {
            continue;
        };
        if r.owner != PARAM || !numeric(f) {
            continue;
        }
        let Some(arg) = args.get(r.value as usize) else {
            continue;
        };
        *value = number(f, arg).ok_or_else(|| format!("`{name}` takes a number"))?;
    }
    Ok(())
}

/// A literal as the value of a numeric field.
pub fn number(f: &Field, p: &Place) -> Option<ArgValue> {
    let Place::Ref(DataRef { owner: LITERAL, value }) = *p else {
        return None;
    };
    let signed = i64::from(value as i16);
    Some(match f.kind {
        Kind::Hex(l) => ArgValue::Hex(u32::from(value), (l.width() as usize).div_ceil(4)),
        Kind::Scaled(..) => ArgValue::Decimal(signed.to_string()),
        Kind::Num(_) | Kind::Enum(..) => ArgValue::Int(i64::from(value)),
        _ => ArgValue::Int(signed),
    })
}
