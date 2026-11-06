//! Object types and their fields (`docs/annotated-decompile.md`, "Types"). A value of an
//! object type used as the stack object, or `me` with a declared type, prints its attributes by
//! the type's field names: `channel.requires_satellite_dish` for `stack.semi_attr[0]`.
//!
//! A semi-global type's fields are its attributes (STR# `0x100`), as labelled or as declared.
//! An object type has its own attributes and those of the semi-global it names. An interface
//! has the attributes of its semi-global. A name that both an attribute and a semi-global
//! attribute have names neither, and the attribute prints by index.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simantics_asm::symbols::identifier;

use simantics_asm::symbols::{Scope, Symbols};

use crate::ast::{Arg, ArgValue, CallArgs, Dynamic, Intrinsic, Marks, Meta, Type};
use crate::library::{Declarations, FieldLayout, TypeKind};

/// Types every program has.
pub const BUILT_IN: &[&str] = &["i16", "bool", "Object", "Person", "NeighborId", "Option"];

/// What follows `me.` or `stack.` in a place, which a field name can't be.
const MEMBERS: &[&str] = &[
    "attr",
    "semi_attr",
    "data",
    "id",
    "temp",
    "motive",
    "slot",
    "person",
    "def",
    "function",
    "type_attr",
    "token",
    "array",
    "master_def",
];

/// The type name of a group named `name`, such as a semi-global by its GLOB's name: its letters
/// and digits, if it starts with a letter.
pub fn group_type_name(name: &str) -> Option<String> {
    let n: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    n.starts_with(|c: char| c.is_ascii_alphabetic()).then_some(n)
}

/// Whether `name` is a member of every object, so no field can have it.
pub fn is_member(name: &str) -> bool {
    MEMBERS.contains(&name)
}

/// Which attributes a field is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Attrs {
    /// The object's own: `attr`.
    Own,
    /// Its semi-global's: `semi_attr`.
    Semi,
}

/// An object type's fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields {
    names: BTreeMap<(Attrs, u16), String>,
    types: BTreeMap<(Attrs, u16), Type>,
}

impl Fields {
    fn set(&mut self, attrs: Attrs, labels: &[String]) {
        for (i, l) in labels.iter().enumerate() {
            if let (Some(n), Ok(i)) = (identifier(l), u16::try_from(i)) {
                self.names.insert((attrs, i), n);
            }
        }
    }

    fn declare(&mut self, attrs: Attrs, fields: &[crate::library::FieldDecl]) {
        for f in fields {
            self.names
                .retain(|&(a, i), n| !(a == attrs && (i == f.index || *n == f.name)));
            self.names.insert((attrs, f.index), f.name.clone());
            if let Some(t) = f.ty.clone().stored() {
                self.types.insert((attrs, f.index), t);
            }
        }
    }

    fn copy_semi(&mut self, base: &Fields) {
        for (&(a, i), n) in &base.names {
            if a == Attrs::Semi {
                self.names.insert((a, i), n.clone());
            }
        }
        for (&(a, i), t) in &base.types {
            if a == Attrs::Semi {
                self.types.insert((a, i), t.clone());
            }
        }
    }

    /// The name of an attribute, if no other attribute of the type has it.
    pub fn name(&self, attrs: Attrs, index: u16) -> Option<&str> {
        let n = self.names.get(&(attrs, index))?;
        (self.names.values().filter(|m| *m == n).count() == 1 && !is_member(n)).then_some(n.as_str())
    }

    /// The attribute a field name stands for.
    pub fn field(&self, name: &str) -> Option<(Attrs, u16)> {
        let mut found = self.names.iter().filter(|(_, n)| *n == name).map(|(&k, _)| k);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    /// A field's declared type; `None` is `i16`.
    pub fn ty(&self, attrs: Attrs, index: u16) -> Option<&Type> {
        self.types.get(&(attrs, index))
    }
}

/// A literal enum's variants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Enum {
    variants: Vec<(String, i16)>,
    bcon: Option<(u32, u16)>,
}

impl Enum {
    /// The first variant with `value`, or with that entry in an enum over a BCON.
    pub fn variant(&self, value: i16) -> Option<&str> {
        self.variants.iter().find(|(_, v)| *v == value).map(|(n, _)| n.as_str())
    }

    /// The value of the variant named `name`, or its entry in an enum over a BCON.
    pub fn value(&self, name: &str) -> Option<i16> {
        self.variants.iter().find(|(n, _)| n == name).map(|&(_, v)| v)
    }

    /// The BCON whose entries the variants are, by group and instance.
    pub fn bcon(&self) -> Option<(u32, u16)> {
        self.bcon
    }

    /// The position a variant indexes a table field by: its entry in an enum over a BCON,
    /// its value from 0 in a literal enum.
    pub fn position(&self, name: &str) -> Option<u16> {
        self.value(name)
            .filter(|&v| self.bcon.is_some() || v >= 0)
            .map(|v| v as u16)
    }

    /// The first variant at a position.
    pub fn at_position(&self, p: u16) -> Option<&str> {
        self.variants
            .iter()
            .find(|(_, v)| *v as u16 == p && (self.bcon.is_some() || *v >= 0))
            .map(|(n, _)| n.as_str())
    }
}

/// A table: fields over a BCON's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    bcon: (u32, u16),
    fields: Vec<FieldLayout>,
}

impl Table {
    /// The BCON it reads, by group and instance.
    pub fn bcon(&self) -> (u32, u16) {
        self.bcon
    }

    /// The field named `name`.
    pub fn field(&self, name: &str) -> Option<&FieldLayout> {
        self.fields.iter().find(|f| f.name == name)
    }
}

/// What a BCON entry is in the declarations.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Claim {
    Variant { enum_name: String, variant: String },
    Field { table: String, field: usize },
}

/// An interface's method, as calls use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method {
    pub interface: String,
    pub name: String,
    pub tree_name: String,
    pub semiglobal: bool,
    pub global: bool,
    pub me: bool,
    /// Whether calls push the tree (it may yield) instead of running it at once.
    pub yields: bool,
    /// The parameters' types; `None` is `i16`.
    pub params: Vec<Option<Type>>,
    pub results: Vec<u16>,
    /// The results' types; `None` is `i16`.
    pub types: Vec<Option<Type>>,
}

impl Method {
    /// What a call of it is: methods that agree on it call alike.
    #[allow(clippy::type_complexity)]
    fn protocol(&self) -> (&str, bool, bool, bool, bool, &[Option<Type>], &[u16], &[Option<Type>]) {
        (
            &self.tree_name,
            self.semiglobal,
            self.global,
            self.me,
            self.yields,
            &self.params,
            &self.results,
            &self.types,
        )
    }
}

/// The table of tree names Run Tree by Name reads.
const TREE_NAMES: u16 = 0x12F;

/// The object types, enums and tables a program knows, by name.
#[derive(Debug, Clone, Default)]
pub struct Types {
    objects: HashMap<String, Fields>,
    enums: HashMap<String, Enum>,
    tables: HashMap<String, Table>,
    /// BCON entries by group, instance and entry.
    claims: HashMap<(u32, u16), BTreeMap<u16, Claim>>,
    /// Interfaces' methods, in declaration order.
    methods: Vec<Method>,
}

impl Types {
    /// From the library's declarations and the semi-globals of the program by name, with
    /// `labels` giving a group's attribute labels.
    pub fn build(
        declarations: &Declarations,
        semiglobals: &[(String, u32)],
        labels: &dyn Fn(u32) -> Vec<String>,
    ) -> Self {
        let mut objects: HashMap<String, Fields> = HashMap::new();
        for (name, group) in semiglobals {
            let mut f = Fields::default();
            f.set(Attrs::Semi, &labels(*group));
            objects.insert(name.clone(), f);
        }
        let decls: Vec<_> = declarations.types().collect();
        for (t, group) in &decls {
            if t.kind == TypeKind::Semiglobal {
                let mut f = Fields::default();
                if let Some(g) = group {
                    f.set(Attrs::Semi, &labels(*g));
                }
                f.declare(Attrs::Semi, &t.fields);
                objects.insert(t.name.clone(), f);
            }
        }
        for (t, group) in &decls {
            let mut f = Fields::default();
            match t.kind {
                TypeKind::Semiglobal => continue,
                TypeKind::Object => {
                    if let Some(g) = group {
                        f.set(Attrs::Own, &labels(*g));
                    }
                    f.declare(Attrs::Own, &t.fields);
                }
                TypeKind::Interface => {}
            }
            if let Some(base) = t.base.as_ref().and_then(|b| objects.get(b)) {
                f.copy_semi(&base.clone());
            }
            objects.insert(t.name.clone(), f);
        }
        let mut claims: HashMap<(u32, u16), BTreeMap<u16, Claim>> = HashMap::new();
        let mut enums = HashMap::new();
        for e in declarations.enums() {
            objects.remove(&e.name);
            let bcon = declarations.bcon(&e.name);
            if let Some(key) = bcon {
                let map = claims.entry(key).or_default();
                for (v, entry) in &e.variants {
                    map.entry(*entry as u16).or_insert_with(|| Claim::Variant {
                        enum_name: e.name.clone(),
                        variant: v.clone(),
                    });
                }
            }
            let variants = e.variants.clone();
            enums.insert(e.name.clone(), Enum { variants, bcon });
        }
        let mut tables = HashMap::new();
        for t in declarations.tables() {
            let (Some(bcon), Some(fields)) = (declarations.bcon(&t.name), declarations.layout(&t.name)) else {
                continue;
            };
            objects.remove(&t.name);
            let map = claims.entry(bcon).or_default();
            for (k, f) in fields.iter().enumerate() {
                for e in f.start..f.start + f.len.unwrap_or(1) {
                    map.insert(
                        e,
                        Claim::Field {
                            table: t.name.clone(),
                            field: k,
                        },
                    );
                }
            }
            let fields = fields.to_vec();
            tables.insert(t.name.clone(), Table { bcon, fields });
        }
        let methods = decls
            .iter()
            .filter(|(t, _)| t.kind == TypeKind::Interface)
            .flat_map(|(t, _)| {
                t.methods.iter().map(|m| Method {
                    interface: t.name.clone(),
                    name: m.name.clone(),
                    tree_name: m.tree_name.clone(),
                    semiglobal: m.semiglobal,
                    global: m.global,
                    me: m.me.is_some(),
                    yields: m.yields,
                    params: m.params.iter().map(|p| p.ty.clone().stored()).collect(),
                    results: m.results.as_ref().map_or(Vec::new(), |r| r.temps.clone()),
                    types: m
                        .results
                        .as_ref()
                        .map_or(Vec::new(), |r| r.types.iter().map(|t| t.clone().stored()).collect()),
                })
            })
            .collect();
        Self {
            objects,
            enums,
            tables,
            claims,
            methods,
        }
    }

    /// The interfaces with a method named `name`.
    pub fn interfaces_with(&self, name: &str) -> BTreeSet<&str> {
        self.methods
            .iter()
            .filter(|m| m.name == name)
            .map(|m| m.interface.as_str())
            .collect()
    }

    /// The method calls named `name` are of, where every method so named calls alike.
    pub fn method_named(&self, name: &str) -> Option<&Method> {
        let mut found = self.methods.iter().filter(|m| m.name == name);
        let first = found.next()?;
        found.all(|m| m.protocol() == first.protocol()).then_some(first)
    }

    /// The method a Run Tree by Name of `tree_name` with this search calls, where the methods
    /// declaring it agree on its name and call alike.
    pub fn method_for(&self, tree_name: &str, semiglobal: bool, global: bool) -> Option<&Method> {
        let mut found = self
            .methods
            .iter()
            .filter(|m| m.tree_name == tree_name && m.semiglobal == semiglobal && m.global == global);
        let first = found.next()?;
        found
            .all(|m| m.name == first.name && m.protocol() == first.protocol())
            .then_some(first)
    }

    /// What a call of `m` is from a tree with `symbols`: Run Tree by Name of the tree name's
    /// entry in the first table of tree names, by scope, that has it, if that table has it
    /// once.
    pub fn dynamic(&self, m: &Method, symbols: &Symbols) -> Option<Dynamic> {
        let (scope, index) = Scope::ALL.into_iter().find_map(|s| {
            let table = symbols.strings(s, TREE_NAMES)?;
            let mut at = table.iter().enumerate().filter(|(_, t)| **t == m.tree_name);
            let (i, _) = at.next()?;
            Some((s, at.next().is_none().then_some(i)))
        })?;
        let mut args = vec![
            Arg::Named("name".to_owned(), ArgValue::Int(index? as i64)),
            Arg::Named("strings".to_owned(), ArgValue::Ident(scope.name().to_owned())),
            Arg::Named(
                "how".to_owned(),
                ArgValue::Ident(if m.yields { "push" } else { "run" }.to_owned()),
            ),
        ];
        if !m.global {
            args.push(Arg::Flag("skip_global".to_owned()));
        }
        if !m.semiglobal {
            args.push(Arg::Flag("skip_semiglobal".to_owned()));
        }
        Some(Dynamic {
            node: Intrinsic {
                marks: Marks::default(),
                name: "run_tree_by_name".to_owned(),
                out: None,
                args,
                note: Meta(None),
                refs: Meta(Vec::new()),
                at: Meta::default(),
            },
            results: m.results.clone(),
            types: m.types.clone(),
        })
    }

    /// The method a Run Tree by Name node calls, where a call of it is that node.
    pub fn method_of(&self, i: &Intrinsic, symbols: &Symbols) -> Option<(&Method, Dynamic, CallArgs)> {
        if i.name != "run_tree_by_name" || i.out.is_some() {
            return None;
        }
        let named = |n: &str| {
            i.args.iter().find_map(|a| match a {
                Arg::Named(k, v) if k == n => Some(v),
                _ => None,
            })
        };
        let (Some(ArgValue::Int(index)), Some(ArgValue::Ident(strings))) = (named("name"), named("strings")) else {
            return None;
        };
        let scope = Scope::ALL.into_iter().find(|s| s.name() == strings)?;
        let tree_name = symbols.string(scope, TREE_NAMES, usize::try_from(*index).ok()?)?;
        let flag = |f: &str| i.args.iter().any(|a| matches!(a, Arg::Flag(g) if g == f));
        let m = self.method_for(tree_name, !flag("skip_semiglobal"), !flag("skip_global"))?;
        let d = self.dynamic(m, symbols)?;
        let args = match (flag("pass_params"), named("args")) {
            (true, None) => CallArgs::Params,
            (false, Some(ArgValue::List(v))) if !v.is_empty() && v.len() <= m.params.len() => CallArgs::List(v.clone()),
            (false, None) if m.params.is_empty() => CallArgs::List(Vec::new()),
            (false, None) => CallArgs::Temps,
            _ => return None,
        };
        let base: Vec<Arg> = i
            .args
            .iter()
            .filter(|a| {
                !matches!(a, Arg::Flag(f) if f == "pass_params") && !matches!(a, Arg::Named(k, _) if k == "args")
            })
            .cloned()
            .collect();
        (d.node.args == base).then_some((m, d, args))
    }

    /// The node a call of a method is: its Run Tree by Name with the call's arguments.
    pub fn method_node(d: &Dynamic, args: &CallArgs) -> Intrinsic {
        let mut node = d.node.clone();
        match args {
            CallArgs::Params => node.args.push(Arg::Flag("pass_params".to_owned())),
            CallArgs::List(v) if !v.is_empty() => {
                node.args.push(Arg::Named("args".to_owned(), ArgValue::List(v.clone())))
            }
            _ => {}
        }
        node
    }

    /// The table named `name`.
    pub fn table_named(&self, name: &str) -> Option<&Table> {
        self.tables.get(name)
    }

    /// A BCON entry as the declarations name it: `Like::Love`, `ChannelTuning.fun_max[Like::Enjoy]`
    /// or `ChannelTuning.fun_max[3]`.
    pub fn constant(&self, group: u32, instance: u16, entry: u16) -> Option<String> {
        match self.claims.get(&(group, instance))?.get(&entry)? {
            Claim::Variant { enum_name, variant } => Some(format!("{enum_name}::{variant}")),
            Claim::Field { table, field } => {
                let f = &self.tables.get(table)?.fields[*field];
                if f.len.is_none() {
                    return Some(format!("{table}.{}", f.name));
                }
                let p = entry - f.start;
                let index = f
                    .index
                    .as_ref()
                    .and_then(|e| Some(format!("{e}::{}", self.enums.get(e)?.at_position(p)?)))
                    .unwrap_or_else(|| p.to_string());
                Some(format!("{table}.{}[{index}]", f.name))
            }
        }
    }

    /// The enum named `name`.
    pub fn enum_named(&self, name: &str) -> Option<&Enum> {
        self.enums.get(name)
    }

    /// The literal enum a type is, with its name.
    pub fn enumeration<'t>(&self, t: &'t Type) -> Option<(&'t str, &Enum)> {
        match t {
            Type::Name(n) => Some((n.as_str(), self.enums.get(n).filter(|e| e.bcon.is_none())?)),
            _ => None,
        }
    }

    /// The fields of an object type, or of the object type an `Option` holds.
    pub fn object(&self, t: &Type) -> Option<&Fields> {
        match t {
            Type::Name(n) => self.objects.get(n),
            Type::Option(inner) => self.object(inner),
            Type::Tuple(_) => None,
        }
    }

    /// Whether every name in `t` is a type: built in or an object type.
    pub fn knows(&self, t: &Type) -> bool {
        match t {
            Type::Name(n) => {
                BUILT_IN.contains(&n.as_str()) && n != "Option"
                    || self.objects.contains_key(n)
                    || self.enums.contains_key(n)
            }
            Type::Option(inner) => self.knows(inner),
            Type::Tuple(items) => items.iter().all(|t| self.knows(t)),
        }
    }
}
