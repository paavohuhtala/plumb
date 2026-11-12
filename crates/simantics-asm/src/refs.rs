//! What a BHAV's nodes refer to: the trees they call, the constant and string tables they read
//! and the objects they name by GUID, each with the scope its group is found in. The numbers
//! are the ones the disassembler names from context ([`crate::disasm`]); a reference says where
//! to look, and the group it lands in depends on which object runs the tree.

use plumb_resources::bhav::Bhav;

use crate::operands::{CallArgs, Form};
use crate::owner::{DataRef, LITERAL};
use crate::prim::{Prim, Value};
use crate::symbols::Scope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// A BHAV; its scope follows from the instance range.
    Tree { instance: u16 },
    /// A BCON and the entry read, unless a temp holds it. `scope: None` is the unscoped code.
    Constants {
        scope: Option<Scope>,
        instance: u16,
        entry: Option<u16>,
    },
    /// A STR# and the 0-based entry. `scope: None` is the tree's own group.
    Strings {
        scope: Option<Scope>,
        instance: u16,
        index: Option<u16>,
    },
    /// An object by GUID.
    Object { guid: u32 },
    /// The STR# `instance` read by primitive 0x7E, in `scope`: the 0-based entry's description
    /// is Lua source run inline, or with `objlua` its string names an objLua script.
    Lua {
        scope: Scope,
        instance: u16,
        index: Option<u16>,
        objlua: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reference {
    pub node: u16,
    pub target: Target,
}

/// Every reference of `bhav`'s nodes, in node order, without repeats within a node.
pub fn references(bhav: &Bhav) -> Vec<Reference> {
    let mut out = Vec::new();
    for (i, node) in bhav.nodes.iter().enumerate() {
        let mut targets = Vec::new();
        let mut data = |r: &DataRef| {
            if let Some((scope, instance, entry)) = r.constant() {
                targets.push(Target::Constants { scope, instance, entry });
            }
        };
        match Form::decode(node, bhav.format) {
            Form::Expr(e, _) => {
                data(&e.lhs);
                data(&e.rhs);
            }
            Form::Call(args, _) => {
                if let CallArgs::Values(values) = &args {
                    values.iter().for_each(&mut data);
                }
            }
            Form::Prim(p, _) => {
                for v in p.values.iter().flatten() {
                    match v {
                        Value::Ref(r) => data(r),
                        Value::Refs(rs) => rs.iter().for_each(&mut data),
                        _ => {}
                    }
                }
                targets.extend(prim_targets(&p));
            }
            Form::Raw(_) => {}
        }
        if node.opcode >= 0x100 {
            targets.insert(0, Target::Tree { instance: node.opcode });
        }
        let mut seen = Vec::new();
        for target in targets {
            if !seen.contains(&target) {
                seen.push(target);
                out.push(Reference { node: i as u16, target });
            }
        }
    }
    out
}

/// The tables, trees and objects a primitive's numbers refer to; the same rules the
/// disassembler's notes follow.
fn prim_targets(p: &Prim) -> Vec<Target> {
    let num = |name| match p.value(name) {
        Some(Value::Num(n)) => Some(*n),
        Some(Value::Ref(r)) if r.owner == LITERAL => Some(r.value as u32),
        _ => None,
    };
    let flag = |name| matches!(p.value(name), Some(Value::Flag(true)));
    let strings = |scope, instance, index: Option<u32>| Target::Strings {
        scope,
        instance,
        index: index.and_then(|i| u16::try_from(i).ok()),
    };
    // A 1-based index; 0 is none.
    let one_based = |name| num(name).filter(|&n| n > 0).map(|n| n - 1);
    let mut out = Vec::new();
    match p.opcode {
        // Animations: STR# `table` in the tree's group; 0x80 is the global adult table.
        0x6A..=0x6C => {
            if let Some(table) = num("table") {
                out.push(match table {
                    0x80 => strings(Some(Scope::Global), 0x81, num("anim")),
                    t => strings(None, t as u16, num("anim")),
                });
            }
        }
        // Object animations: STR# 0x86 in the object's group.
        0x69 => out.push(strings(Some(Scope::Private), 0x86, num("anim"))),
        // Run Tree by Name: STR# 0x12F, entry `name`.
        0x1C => {
            let scope = match num("strings") {
                Some(1) => Scope::Global,
                Some(2) => Scope::Semiglobal,
                _ => Scope::Private,
            };
            out.push(strings(Some(scope), 0x12F, one_based("name")));
        }
        // Dialog: title, message and buttons in STR# 0x12D.
        0x24 => {
            let scope = if flag("global_strings") {
                Scope::Global
            } else if flag("semiglobal_strings") {
                Scope::Semiglobal
            } else {
                Scope::Private
            };
            let mut fields = vec!["title", "button1", "button2", "button3"];
            if !flag("message_from_temp") {
                fields.insert(1, "message");
            }
            for f in fields {
                if let Some(i) = one_based(f) {
                    out.push(strings(Some(scope), 0x12D, Some(i)));
                }
            }
        }
        // Lua: STR# `table`, entry `script`, in the group the flags name.
        0x7E => {
            if let Some(table) = num("table").and_then(|t| u16::try_from(t).ok()) {
                let scope = if flag("private_strings") {
                    Scope::Private
                } else if flag("semiglobal_strings") {
                    Scope::Semiglobal
                } else {
                    Scope::Global
                };
                out.push(Target::Lua {
                    scope,
                    instance: table,
                    index: one_based("script").and_then(|i| u16::try_from(i).ok()),
                    objlua: flag("in_objlua"),
                });
            }
        }
        _ => {}
    }
    if let Some(t) = num("event_tree").filter(|&t| t >= 0x100) {
        out.push(Target::Tree { instance: t as u16 });
    }
    if let Some(guid) = num("guid").filter(|&g| g != 0) {
        out.push(Target::Object { guid });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemble;

    fn bhav(source: &str) -> Bhav {
        assemble(source).unwrap().remove(0).bhav
    }

    #[test]
    fn finds_calls_constants_and_objects() {
        let b = bhav(
            r#"bhav 0x1001 "Test" {
    call global 0x0105 ()
    temp[0] = bcon(private 0x1005, 3)
    temp[1] = bcon(semiglobal 0x2001, temp[2]) -> true
}"#,
        );
        let refs = references(&b);
        assert_eq!(
            refs,
            [
                Reference {
                    node: 0,
                    target: Target::Tree { instance: 0x0105 }
                },
                Reference {
                    node: 1,
                    target: Target::Constants {
                        scope: Some(Scope::Private),
                        instance: 0x1005,
                        entry: Some(3)
                    }
                },
                Reference {
                    node: 2,
                    target: Target::Constants {
                        scope: Some(Scope::Semiglobal),
                        instance: 0x2001,
                        entry: None
                    }
                },
            ]
        );
    }

    #[test]
    fn finds_the_strings_lua_reads() {
        let b = bhav(
            r#"bhav 0x1001 "Test" {
    lua(script: 2, table: 0x130, in_objlua, private_strings)
    lua(script: 0, table: 0x130, semiglobal_strings)
    lua(script: none, table: 0x130) -> true
}"#,
        );
        let lua = |scope, index, objlua| Target::Lua {
            scope,
            instance: 0x130,
            index,
            objlua,
        };
        let targets: Vec<Target> = references(&b).into_iter().map(|r| r.target).collect();
        assert_eq!(
            targets,
            [
                lua(Scope::Private, Some(2), true),
                lua(Scope::Semiglobal, Some(0), false),
                lua(Scope::Global, None, false),
            ]
        );
    }
}
