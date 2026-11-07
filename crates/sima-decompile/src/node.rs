//! One node as Sima: an assignment, a comparison, a call or an intrinsic.

use plumb_resources::bhav::Bhav;
use sima::ast::*;
use simantics_asm::disasm::{prim_notes, prim_refs};
use simantics_asm::mnemonic;
use simantics_asm::operands::CallArgs as IrArgs;
use simantics_asm::owner::{DataRef, LITERAL};
use simantics_asm::prim::{Field, Kind, Prim, Value};
use simantics_asm::symbols::Scope;
use simantics_ir::{Node, Op};

use crate::Program;

/// A node's Sima form.
#[derive(Clone)]
pub enum Form {
    Assign(Assign),
    Expr(NodeExpr),
}

pub struct Nodes<'a> {
    pub bhav: &'a Bhav,
    pub env: &'a dyn Program,
    pub own_scope: Option<Scope>,
}

impl Nodes<'_> {
    /// The form of node `index`.
    pub fn form(&self, index: u32, node: &Node, marks: Marks) -> Form {
        let at = Origin::node(index as u16);
        match &node.op {
            Op::Expr(e) => {
                let a = Assign {
                    lhs: e.lhs.into(),
                    op: e.op,
                    rhs: e.rhs.into(),
                    at,
                };
                match e.op {
                    op if CmpOp::from_code(op).is_some() => Form::Expr(NodeExpr::Compare(Compare {
                        lhs: e.lhs.into(),
                        op: CmpOp::from_code(op).unwrap(),
                        rhs: e.rhs.into(),
                        at,
                    })),
                    ExprOp::HasFlag | ExprOp::IncLt | ExprOp::DecGt => Form::Expr(NodeExpr::Method(a)),
                    _ => Form::Assign(a),
                }
            }
            Op::Call { tree, args } => Form::Expr(NodeExpr::Call(Call {
                at,
                ..self.call(node, *tree, args, marks)
            })),
            Op::Prim(p) => {
                let i = Intrinsic {
                    at,
                    ..self.intrinsic(node, p, marks)
                };
                match self
                    .env
                    .types()
                    .and_then(|ts| ts.method_of(&i, self.env.context().symbols))
                {
                    Some((m, d, args)) => Form::Expr(NodeExpr::Call(Call {
                        marks,
                        callee: Callee::Method {
                            name: m.name.clone(),
                            me: m.me,
                        },
                        args,
                        note: Meta(None),
                        tree: Meta(None),
                        params: Meta(m.params.clone()),
                        dynamic: Meta(Some(std::sync::Arc::new(d))),
                        at,
                    })),
                    None => Form::Expr(NodeExpr::Intrinsic(i)),
                }
            }
            Op::Other(0x0A) => Form::Expr(NodeExpr::Intrinsic(Intrinsic {
                marks,
                name: "tutorial".to_owned(),
                out: None,
                args: Vec::new(),
                note: Meta(None),
                refs: Meta(Vec::new()),
                at,
            })),
            Op::Other(op) => {
                let len = self.bhav.layout().operand_len;
                let ops = &node.operands[..len];
                let used = ops.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                Form::Expr(NodeExpr::Intrinsic(Intrinsic {
                    marks,
                    name: "prim".to_owned(),
                    out: None,
                    args: vec![
                        Arg::Positional(ArgValue::Hex(*op as u32, 2)),
                        Arg::Bytes(ops[..used].to_vec()),
                    ],
                    note: Meta(None),
                    refs: Meta(Vec::new()),
                    at,
                }))
            }
        }
    }

    fn call(&self, node: &Node, tree: u16, args: &IrArgs, marks: Marks) -> Call {
        let callee_args = self.env.callee_args(tree);
        let args = match args {
            IrArgs::Temps => CallArgs::Temps,
            IrArgs::Params => CallArgs::Params,
            IrArgs::Values(_) => {
                // Every triple: a zero triple reads `me.attr[0]`, which the callee may read.
                let ops = &node.operands;
                let mut v: Vec<DataRef> = (0..4)
                    .map(|i| DataRef::new(ops[3 * i], u16::from_le_bytes([ops[3 * i + 1], ops[3 * i + 2]])))
                    .collect();
                while let Some(last) = v.last() {
                    let unread = callee_args.is_some_and(|n| v.len() > n as usize);
                    if (last.owner == LITERAL && last.value == 0) || (unread && *last == DataRef::default()) {
                        v.pop();
                    } else {
                        break;
                    }
                }
                CallArgs::List(v.into_iter().map(Place::Ref).collect())
            }
            IrArgs::Literals(words) => CallArgs::List(words.iter().map(|&w| DataRef::new(LITERAL, w).into()).collect()),
        };
        let (callee, note) = match self.env.callee_name(tree) {
            Some(name) => (Callee::Name(name), None),
            None => (
                Callee::Id(tree),
                self.env.context().symbols.tree(tree).map(str::to_owned),
            ),
        };
        let params = match self.env.declaration(tree) {
            Some(Ok(d)) => d.params.iter().map(|p| p.ty.clone().stored()).collect(),
            _ => Vec::new(),
        };
        Call {
            marks,
            tree: Meta(matches!(callee, Callee::Name(_)).then_some(tree)),
            callee,
            args,
            note: Meta(note),
            params: Meta(params),
            dynamic: Meta(None),
            at: Meta::default(),
        }
    }

    fn intrinsic(&self, node: &Node, p: &Prim, marks: Marks) -> Intrinsic {
        let mut args = Vec::new();
        for (f, v) in p.fields.iter().zip(&p.values) {
            if f.ignored {
                continue;
            }
            let Some(v) = v else {
                if f.implied.is_some() {
                    args.push(Arg::Named(f.name.to_owned(), ArgValue::Ident("none".to_owned())));
                }
                continue;
            };
            match v {
                Value::Flag(false) => {}
                Value::Ref(r) if f.implied == Some(*r) => {}
                Value::Num(n) if f.default == Some(*n) => {}
                Value::Flag(true) => args.push(Arg::Flag(f.name.to_owned())),
                v if f.optional && is_zero(v) => {}
                v => args.push(Arg::Named(f.name.to_owned(), arg_value(f, v))),
            }
        }
        let unknown = p.unknown_mask(node.version, &node.operands);
        let bits: Vec<(u8, u8)> = (0..16)
            .filter_map(|i| {
                let b = node.operands[i] & unknown[i];
                (b != 0).then_some((i as u8, b))
            })
            .collect();
        if !bits.is_empty() {
            args.push(Arg::Unknown(bits));
        }
        // The field that is all the primitive changes is the left side of an assignment.
        let mut out = None;
        if let Some(name) = simantics_ir::semantics::output_field(p, &node.operands)
            && let Some(k) = args
                .iter()
                .position(|a| matches!(a, Arg::Named(n, ArgValue::Place(_)) if n == name))
            && let Arg::Named(_, ArgValue::Place(place)) = args.remove(k)
        {
            out = Some(place);
        }
        let symbols = self.env.context().symbols;
        let notes = prim_notes(p, symbols, self.own_scope);
        Intrinsic {
            marks,
            name: mnemonic::name(p.opcode).unwrap_or("prim").to_owned(),
            out,
            args,
            note: Meta((!notes.is_empty()).then(|| notes.join("; "))),
            refs: Meta(prim_refs(p, symbols, self.own_scope)),
            at: Meta::default(),
        }
    }
}

fn is_zero(v: &Value) -> bool {
    match v {
        Value::Num(n) => *n == 0,
        Value::Flag(f) => !f,
        Value::Ref(r) => *r == DataRef::default(),
        Value::Refs(r) => r.is_empty(),
    }
}

fn arg_value(f: &Field, v: &Value) -> ArgValue {
    match (f.kind, v) {
        (_, Value::Ref(r)) => ArgValue::Place((*r).into()),
        (_, Value::Refs(r)) => ArgValue::List(r.iter().map(|&r| r.into()).collect()),
        (Kind::Signed(l), Value::Num(n)) => ArgValue::Int(signed(l.width(), *n)),
        (Kind::Scaled(l, den), Value::Num(n)) => ArgValue::Decimal(sima::ast::decimal(signed(l.width(), *n), den)),
        (Kind::Hex(l), Value::Num(n)) => ArgValue::Hex(*n, (l.width() as usize).div_ceil(4)),
        (Kind::Enum(_, names), Value::Num(n)) => match names.iter().find(|(v, _)| v == n) {
            Some((_, name)) => ArgValue::Ident((*name).to_owned()),
            None => ArgValue::Int(*n as i64),
        },
        (Kind::Fixed(owner, _), Value::Num(n)) => ArgValue::Place(DataRef::new(owner, *n as u16).into()),
        (Kind::Index1(_), Value::Num(0)) => ArgValue::Ident("none".to_owned()),
        (Kind::Index1(_), Value::Num(n)) => ArgValue::Int(*n as i64 - 1),
        (_, Value::Num(n)) => ArgValue::Int(*n as i64),
        (_, Value::Flag(b)) => ArgValue::Ident(b.to_string()),
    }
}

fn signed(width: u32, n: u32) -> i64 {
    let shift = 64 - width;
    ((n as i64) << shift) >> shift
}

/// Owners that are Me's data.
pub fn is_me(r: &DataRef) -> bool {
    matches!(
        r.owner,
        0x00 | 0x02 | 0x03 | 0x0E | 0x12 | 0x14 | 0x1E | 0x24 | 0x27 | 0x29 | 0x2B | 0x2D | 0x30
    )
}
