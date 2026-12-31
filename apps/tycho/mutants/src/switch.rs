//! Every mutant written into the source, each behind a switch.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::Path;

use proc_macro2::Span;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use crate::{Fate, Mutant};

/// Numbers from here on are functions', never turned on: each says which
/// tests reach its function, for the mutants no switch can hold.
pub const PROBES: usize = 1_000_000;

/// What the switches read, appended to the crate's `lib.rs`.
const RUNTIME: &str = include_str!("runtime.txt");
const ON: &str = "crate::__mutant::on";

#[derive(Debug)]
enum Kind {
    /// The whole expression, written another way for each mutant.
    Instead(Vec<(usize, String)>),
    /// A statement at a function's start.
    First(usize, String),
    /// An arm that never matches: with a guard of its own to keep, or none.
    Arm { id: usize, guarded: bool },
    /// What a match reads, marked with its arms' mutants: a match that no
    /// longer covers its values is an error there.
    Match(Vec<usize>),
}

#[derive(Debug)]
struct Edit {
    range: Range<usize>,
    /// Between two edits of the same bytes, the outer first.
    order: u8,
    kind: Kind,
}

struct Source {
    text: String,
    edits: Vec<Edit>,
}

/// The files mutated, and `lib.rs`.
pub struct Sources {
    lib: String,
    files: BTreeMap<String, Source>,
    /// The switches still in the source.
    pub live: BTreeSet<usize>,
    /// What is known of a mutant before any test runs.
    pub fates: BTreeMap<usize, Fate>,
    /// Each file's functions: their bytes, and their number.
    functions: Vec<(String, Range<usize>, usize)>,
}

impl Sources {
    pub fn read(root: &Path, folder: &str, mutants: &[Mutant]) -> Result<Self, String> {
        let mut by_file: BTreeMap<String, Vec<&Mutant>> = BTreeMap::new();
        let lib = format!("{folder}/src/lib.rs");
        by_file.insert(lib.clone(), vec![]);
        for mutant in mutants {
            by_file.entry(mutant.file.clone()).or_default().push(mutant);
        }
        let mut sources = Self {
            lib,
            files: BTreeMap::new(),
            live: BTreeSet::new(),
            fates: BTreeMap::new(),
            functions: vec![],
        };
        for (file, mutants) in by_file {
            let text = std::fs::read_to_string(root.join(&file))
                .map_err(|error| format!("{file}: {error}"))?;
            let parsed = syn::parse_file(&text).map_err(|error| format!("{file}: {error}"))?;
            let mut finder = Finder {
                text: &text,
                mutants: HashMap::new(),
                edits: vec![],
                placed: BTreeSet::new(),
                functions: vec![],
                probes: PROBES + sources.functions.len(),
                wasm: vec![],
            };
            for mutant in &mutants {
                let key = (mutant.genre.as_str(), mutant.start);
                finder.mutants.entry(key).or_default().push(mutant);
            }
            finder.visit_file(&parsed);
            let Finder {
                mut edits,
                placed,
                functions,
                wasm,
                ..
            } = finder;
            // The outer before what it holds.
            edits.sort_by_key(|edit| {
                (
                    edit.range.start,
                    std::cmp::Reverse(edit.range.end),
                    edit.order,
                )
            });
            for mutant in &mutants {
                if wasm.iter().any(|range| range.contains(&mutant.start)) {
                    sources.fates.insert(mutant.id, Fate::Wasm);
                }
            }
            sources.live.extend(placed);
            for (range, probe) in functions {
                sources.live.insert(probe);
                sources.functions.push((file.clone(), range, probe));
            }
            sources.files.insert(file, Source { text, edits });
        }
        Ok(sources)
    }

    /// Writes the files with the live switches, and says where each is.
    pub fn write(&self, root: &Path) -> Result<HashMap<String, Vec<Mark>>, String> {
        let mut marks = HashMap::new();
        for (file, source) in &self.files {
            let mut out = String::new();
            let whole = 0..source.text.len();
            render(&source.text, whole, &source.edits, &self.live, &mut out);
            if *file == self.lib {
                out.push_str(RUNTIME);
            }
            write(root, file, &out)?;
            marks.insert(file.clone(), marks_in(&out));
        }
        Ok(marks)
    }

    /// The files as they were.
    pub fn restore(&self, root: &Path) -> Result<(), String> {
        (self.files.iter()).try_for_each(|(file, source)| write(root, file, &source.text))
    }

    /// The source with this mutant alone in it, as `cargo mutants` writes it.
    pub fn with_alone(&self, mutant: &Mutant) -> String {
        let text = &self.files[&mutant.file].text;
        format!(
            "{}{}{}",
            &text[..mutant.start],
            mutant.replacement,
            &text[mutant.end..]
        )
    }

    /// The number of the innermost function around a mutant, if it can hold
    /// one (a `const fn` can't).
    pub fn probe_of(&self, mutant: &Mutant) -> Option<usize> {
        (self.functions.iter())
            .filter(|(file, range, _)| *file == mutant.file && range.contains(&mutant.start))
            .min_by_key(|(_, range, _)| range.len())
            .map(|(_, _, probe)| *probe)
            .filter(|probe| self.live.contains(probe))
    }
}

fn write(root: &Path, file: &str, text: &str) -> Result<(), String> {
    std::fs::write(root.join(file), text).map_err(|error| format!("{file}: {error}"))
}

struct Finder<'a> {
    text: &'a str,
    /// By what they change and where it starts.
    mutants: HashMap<(&'a str, usize), Vec<&'a Mutant>>,
    edits: Vec<Edit>,
    placed: BTreeSet<usize>,
    functions: Vec<(Range<usize>, usize)>,
    probes: usize,
    /// What is built for the wasm alone.
    wasm: Vec<Range<usize>>,
}

impl<'a> Finder<'a> {
    fn at(&self, genre: &'a str, start: usize) -> Vec<&'a Mutant> {
        self.mutants
            .get(&(genre, start))
            .cloned()
            .unwrap_or_default()
    }

    fn source(&self, of: &impl Spanned) -> &'a str {
        &self.text[of.span().byte_range()]
    }

    fn instead(&mut self, span: Span, order: u8, ways: Vec<(usize, String)>) {
        if !ways.is_empty() {
            self.placed.extend(ways.iter().map(|(id, _)| *id));
            let range = span.byte_range();
            self.edits.push(Edit {
                range,
                order,
                kind: Kind::Instead(ways),
            });
        }
    }

    fn function(&mut self, whole: Span, block: &syn::Block) {
        let at = block.brace_token.span.open().byte_range().end;
        let probe = self.probes + self.functions.len();
        self.functions.push((whole.byte_range(), probe));
        let probed = Kind::First(probe, String::new());
        self.edits.push(Edit {
            range: at..at,
            order: 0,
            kind: probed,
        });
        let Some(first) = block.stmts.first() else {
            return;
        };
        for mutant in self.at("FnValue", first.span().byte_range().start) {
            // Two `return`s of two types can't stand in one function that
            // says only `impl Trait`.
            if mutant.returns.contains("impl ") || !self.placed.insert(mutant.id) {
                continue;
            }
            let kind = Kind::First(mutant.id, format!("return {};", mutant.replacement));
            self.edits.push(Edit {
                range: at..at,
                order: 1,
                kind,
            });
        }
    }

    fn only_wasm(&mut self, attributes: &[syn::Attribute], span: Span) {
        if attributes
            .iter()
            .any(|attribute| for_wasm(self.source(attribute)))
        {
            self.wasm.push(span.byte_range());
        }
    }
}

/// Whether an attribute builds what it is on for the wasm alone. One with a
/// `not` or an `any` in it is never taken as such: its code is treated as any
/// other, so what isn't built natively is reported as unreached.
fn for_wasm(attribute: &str) -> bool {
    let text: String = attribute.split_whitespace().collect();
    text.starts_with("#[cfg(")
        && text.contains("target_family=\"wasm\"")
        && !text.contains("not(")
        && !text.contains("any(")
}

/// Whether a condition binds a name, so that it can stand nowhere but where
/// it is.
fn binds(condition: &syn::Expr) -> bool {
    match condition {
        syn::Expr::Let(_) => true,
        syn::Expr::Binary(both) => binds(&both.left) || binds(&both.right),
        syn::Expr::Paren(inner) => binds(&inner.expr),
        _ => false,
    }
}

impl<'a> Visit<'a> for Finder<'a> {
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.only_wasm(&item.attrs, item.span());
        self.function(item.span(), &item.block);
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        self.only_wasm(&item.attrs, item.span());
        self.function(item.span(), &item.block);
        visit::visit_impl_item_fn(self, item);
    }

    fn visit_trait_item_fn(&mut self, item: &'a syn::TraitItemFn) {
        self.only_wasm(&item.attrs, item.span());
        if let Some(block) = &item.default {
            self.function(item.span(), block);
        }
        visit::visit_trait_item_fn(self, item);
    }

    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        self.only_wasm(&item.attrs, item.span());
        visit::visit_item_mod(self, item);
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        self.only_wasm(&item.attrs, item.span());
        visit::visit_item_impl(self, item);
    }

    /// An `if`, a `return`, or a `let` under a `cfg` of its own: its text
    /// starts with it, whichever it is.
    fn visit_stmt(&mut self, statement: &'a syn::Stmt) {
        let first = self.source(statement).split_inclusive(")]").next();
        if first.is_some_and(for_wasm) {
            self.wasm.push(statement.span().byte_range());
        }
        visit::visit_stmt(self, statement);
    }

    fn visit_expr_binary(&mut self, binary: &'a syn::ExprBinary) {
        if !binds(&binary.left) && !binds(&binary.right) {
            let (left, right) = (self.source(&binary.left), self.source(&binary.right));
            let operator = self.source(&binary.op);
            let assigns = operator.ends_with('=') && !["==", "!=", "<=", ">="].contains(&operator);
            let ways = self
                .at("BinaryOperator", binary.op.span().byte_range().start)
                .iter()
                .map(|mutant| {
                    let new = &mutant.replacement;
                    let way = if assigns {
                        format!("{left} {new} {right}")
                    } else {
                        format!("({left}) {new} ({right})")
                    };
                    (mutant.id, way)
                })
                .collect();
            self.instead(binary.span(), 2, ways);
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_unary(&mut self, unary: &'a syn::ExprUnary) {
        let inner = self.source(&unary.expr);
        let ways = self
            .at("UnaryOperator", unary.op.span().byte_range().start)
            .iter()
            .map(|mutant| (mutant.id, inner.to_owned()))
            .collect();
        self.instead(unary.span(), 2, ways);
        visit::visit_expr_unary(self, unary);
    }

    fn visit_expr_struct(&mut self, value: &'a syn::ExprStruct) {
        let whole = value.span().byte_range();
        let mut ways = vec![];
        for field in &value.fields {
            let range = field.span().byte_range();
            for mutant in self.at("StructField", range.start) {
                let rest = self.text[range.end..whole.end].trim_start();
                let rest = rest.strip_prefix(',').unwrap_or(rest);
                ways.push((
                    mutant.id,
                    format!("{}{rest}", &self.text[whole.start..range.start]),
                ));
            }
        }
        self.instead(value.span(), 2, ways);
        visit::visit_expr_struct(self, value);
    }

    fn visit_expr_match(&mut self, value: &'a syn::ExprMatch) {
        let arms: Vec<usize> = (value.arms.iter())
            .flat_map(|arm| self.at("MatchArm", arm.span().byte_range().start))
            .map(|mutant| mutant.id)
            .collect();
        if !arms.is_empty() {
            let range = value.expr.span().byte_range();
            self.edits.push(Edit {
                range,
                order: 0,
                kind: Kind::Match(arms),
            });
        }
        visit::visit_expr_match(self, value);
    }

    fn visit_arm(&mut self, arm: &'a syn::Arm) {
        let gone = self.at("MatchArm", arm.span().byte_range().start);
        let guard = arm.guard.as_ref().map(|(_, guard)| &**guard);
        if !guard.is_some_and(binds) {
            let range = match guard {
                Some(guard) => guard.span().byte_range(),
                None => {
                    let end = arm.pat.span().byte_range().end;
                    end..end
                }
            };
            for mutant in gone {
                self.placed.insert(mutant.id);
                let kind = Kind::Arm {
                    id: mutant.id,
                    guarded: guard.is_some(),
                };
                self.edits.push(Edit {
                    range: range.clone(),
                    order: 0,
                    kind,
                });
            }
            if let Some(guard) = guard {
                let ways = self
                    .at("MatchArmGuard", range.start)
                    .iter()
                    .map(|mutant| (mutant.id, mutant.replacement.clone()))
                    .collect();
                self.instead(guard.span(), 1, ways);
            }
        }
        visit::visit_arm(self, arm);
    }
}

/// `text`'s `range` with its edits, each marked (`marks_in`). A mutant's own
/// text holds no other: one is on at a time.
fn render(
    text: &str,
    range: Range<usize>,
    edits: &[Edit],
    live: &BTreeSet<usize>,
    out: &mut String,
) {
    let (mut at, mut index) = (range.start, 0);
    while let Some(edit) = edits.get(index) {
        let Range { start, end } = edit.range;
        let mut next = index + 1;
        while end > start && edits.get(next).is_some_and(|inner| inner.range.start < end) {
            next += 1;
        }
        let inner = |out: &mut String| {
            render(text, start..end, &edits[index + 1..next], live, out);
        };
        out.push_str(&text[at..start]);
        match &edit.kind {
            Kind::First(id, does) if live.contains(id) => {
                out.push_str(&format!("/*<{id}*/if {ON}({id}) {{ {does} }}/*{id}>*/"));
            }
            Kind::First(..) => {}
            Kind::Arm { id, guarded: true } if live.contains(id) => {
                out.push_str(&format!("/*<{id}*/!{ON}({id}) /*{id}>*/&& ("));
                inner(out);
                out.push(')');
            }
            Kind::Arm { id, guarded: false } if live.contains(id) => {
                out.push_str(&format!(" /*<{id}*/if !{ON}({id})/*{id}>*/"));
            }
            Kind::Arm { .. } => inner(out),
            Kind::Match(arms) => {
                let ids = joined(arms.iter().filter(|id| live.contains(id)));
                out.push_str(&format!("/*[{ids}*/"));
                inner(out);
                out.push_str(&format!("/*{ids}]*/"));
            }
            Kind::Instead(ways) => {
                let ways: Vec<_> = ways.iter().filter(|(id, _)| live.contains(id)).collect();
                if ways.is_empty() {
                    inner(out);
                } else {
                    let ids = joined(ways.iter().map(|(id, _)| id));
                    out.push_str(&format!("/*{{{ids}*/("));
                    for (id, way) in ways {
                        out.push_str(&format!("if {ON}({id}) {{/*<{id}*/{way}/*{id}>*/}} else "));
                    }
                    out.push('{');
                    inner(out);
                    out.push_str(&format!("}})/*{ids}}}*/"));
                }
            }
        }
        at = end;
        index = next;
    }
    out.push_str(&text[at..range.end]);
}

fn joined<'i>(ids: impl Iterator<Item = &'i usize>) -> String {
    ids.map(usize::to_string).collect::<Vec<_>>().join(",")
}

/// What a mark is around, the likeliest to be an error's own first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Around {
    /// One mutant's own text.
    Mutant,
    /// The switch its mutants stand in, and the original with them.
    Switch,
    /// What a match reads.
    Match,
}

/// Where a mark's text is in the file as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub ids: Vec<usize>,
    pub around: Around,
}

fn marks_in(text: &str) -> Vec<Mark> {
    let mut open: Vec<(usize, &str)> = vec![];
    let mut marks = vec![];
    let named = |ids: &&str| !ids.is_empty() && ids.chars().all(|c| c.is_ascii_digit() || c == ',');
    for (at, _) in text.match_indices("/*") {
        let Some((body, _)) = text[at + 2..].split_once("*/") else {
            continue;
        };
        if let Some(ids) = body.strip_prefix(['<', '{', '[']).filter(named) {
            open.push((at, ids));
        } else if let Some(ids) = body.strip_suffix(['>', '}', ']']).filter(named) {
            let Some(index) = open.iter().rposition(|(_, opened)| *opened == ids) else {
                continue;
            };
            marks.push(Mark {
                range: open.remove(index).0..at + body.len() + 4,
                ids: ids.split(',').filter_map(|id| id.parse().ok()).collect(),
                around: match body.as_bytes()[body.len() - 1] {
                    b'>' => Around::Mutant,
                    b'}' => Around::Switch,
                    _ => Around::Match,
                },
            });
        }
    }
    marks
}
