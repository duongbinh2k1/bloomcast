//! The data a template expects, inferred from its tags (`docs/en/guide/templates.md`
//! §10): written out as JSON Schema (`json`) and used to check data before
//! rendering (`validate`).
//!
//! Each tag says what it does with a value, and the value must suit every
//! tag that uses it: printed (`{{x}}`), formatted as a number or a date,
//! tested (`{{#if x}}`), looped over (`{{#each x}}`), shown as an image
//! (`{{%x}}`), or walked into (`{{x.y}}`). A field is required when a tag
//! that is always rendered would report it missing (W101); fields used only
//! under a condition, with a fallback (`??`, `| default`), or only in a test
//! are optional.

mod json;
mod validate;

use std::collections::BTreeMap;

use crate::ir::Node;
use crate::syntax::{Expr, Filter, Path, PathRoot, Segment};

/// What a value may be, from the tags that use it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Shape {
    pub uses: Uses,
    /// Fields read from it (`x.y`): it is an object.
    pub fields: BTreeMap<String, Field>,
    /// Its items, when it is looped over or indexed: it is a list.
    pub items: Option<Box<Shape>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Field {
    pub shape: Shape,
    pub required: bool,
}

/// The ways a value is used, each narrowing what it may be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Uses {
    /// Printed as text: a string, number, boolean or null.
    pub printed: bool,
    /// Read as a number by `money`, `number` or `words`: a number or text
    /// holding one.
    pub number: bool,
    /// Read as a date by `date`: ISO text.
    pub date: bool,
    /// Looped over: a list (or null).
    pub list: bool,
    /// Shown as an image: `{"data": …}` or `{"ref": …}` (or null).
    pub image: bool,
    /// An item of it is read by position where a missing one is reported
    /// (`{{list[0].name}}`): it cannot be null.
    pub indexed: bool,
}

impl Shape {
    fn field(&mut self, name: &str) -> &mut Field {
        self.fields.entry(name.to_string()).or_default()
    }

    fn item(&mut self) -> &mut Shape {
        self.items.get_or_insert_with(Box::default)
    }
}

/// An open `#each`: where its item's shape lives, its aliases, and whether
/// a condition was entered since it began.
struct Frame {
    /// Route from the root shape to the item shape.
    route: Vec<Step>,
    alias: Option<String>,
    index_alias: Option<String>,
    conditional: bool,
}

#[derive(Clone)]
enum Step {
    Field(String),
    Item,
}

/// Walks the IR, recording each use of a value in the root shape.
struct Infer {
    root: Shape,
    /// `frames[0]` is the root data; the others are open loops.
    frames: Vec<Frame>,
}

/// Infers the shape of the data from the nodes of every part. Headers and
/// footers are rendered with the root data like the body.
pub(crate) fn infer<'a>(parts: impl IntoIterator<Item = &'a [Node]>) -> Shape {
    let mut infer = Infer {
        root: Shape::default(),
        frames: vec![Frame {
            route: Vec::new(),
            alias: None,
            index_alias: None,
            conditional: false,
        }],
    };
    for nodes in parts {
        infer.nodes(nodes);
    }
    infer.root
}

/// How a path is used.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// Only read (a test, a fallback, an argument): no constraint, optional.
    Read,
    Print,
    Number,
    Date,
    List,
    Image,
}

impl Infer {
    fn nodes(&mut self, nodes: &[Node]) {
        nodes.iter().for_each(|node| self.node(node));
    }

    fn node(&mut self, node: &Node) {
        match node {
            Node::Static(_) => {}
            Node::Output { expr, filters } => self.output(expr, filters),
            Node::Each {
                list,
                item,
                index,
                body,
                empty,
                ..
            } => {
                let route = match list {
                    Expr::Path(path) => self.record(path, Use::List, true),
                    other => {
                        self.read(other);
                        None
                    }
                };
                if let Some(mut route) = route {
                    route.push(Step::Item);
                    self.frames.push(Frame {
                        route,
                        alias: item.clone(),
                        index_alias: index.clone(),
                        conditional: false,
                    });
                    self.nodes(body);
                    self.frames.pop();
                } else {
                    // A list built from an expression: its items are unknown.
                    self.conditionally(|this| this.nodes(body));
                }
                self.conditionally(|this| this.nodes(empty));
            }
            Node::If {
                branches,
                otherwise,
                ..
            } => {
                for branch in branches {
                    self.read(&branch.cond);
                }
                self.conditionally(|this| {
                    branches.iter().for_each(|b| this.nodes(&b.body));
                    this.nodes(otherwise);
                });
            }
            Node::Image {
                path, code: None, ..
            } => {
                self.record(path, Use::Image, true);
            }
            Node::Image { path, .. } => {
                self.record(path, Use::Print, true);
            }
            Node::RichText { path, .. } => {
                self.record(path, Use::Print, true);
            }
        }
    }

    fn conditionally(&mut self, f: impl FnOnce(&mut Self)) {
        let frame = self
            .frames
            .last_mut()
            .expect("the root frame is never popped");
        let was = std::mem::replace(&mut frame.conditional, true);
        f(self);
        if let Some(frame) = self.frames.last_mut() {
            frame.conditional = was;
        }
    }

    /// `{{expr | filters}}`: a bare path is printed (or formatted) and
    /// reported when missing, unless `default` stands in for it.
    fn output(&mut self, expr: &Expr, filters: &[Filter]) {
        for filter in filters {
            filter.args.iter().for_each(|arg| self.read(arg));
        }
        if matches!(expr, Expr::Arith(..) | Expr::Aggregate { .. }) {
            return self.computed(expr);
        }
        let Expr::Path(path) = expr else {
            return self.read(expr);
        };
        let defaulted = filters.iter().any(|f| f.name == "default");
        // The first formatter decides what the value must be; later ones
        // get its text.
        let usage = match filters.first().map(|f| f.name.as_str()) {
            Some("money" | "number" | "words") => Use::Number,
            Some("date") => Use::Date,
            Some("checkbox" | "default") => Use::Read,
            Some(_) | None => Use::Print,
        };
        self.record(path, usage, !defaulted);
    }

    /// Records every path in an expression as read: tests and fallbacks
    /// accept anything and never report a missing field.
    fn read(&mut self, expr: &Expr) {
        match expr {
            Expr::Literal(_) => {}
            Expr::Path(path) => {
                self.record(path, Use::Read, false);
            }
            Expr::Not(inner) => self.read(inner),
            Expr::Coalesce(l, r)
            | Expr::Compare(l, _, r)
            | Expr::And(l, r)
            | Expr::Or(l, r)
            | Expr::Arith(l, _, r) => {
                self.read(l);
                self.read(r);
            }
            Expr::Aggregate { list, .. } => self.read(list),
        }
    }

    /// A printed computation: its operands must be numbers and are reported
    /// when missing; an aggregate's list is a list whose items' field (if
    /// any) is a number, optional per item.
    fn computed(&mut self, expr: &Expr) {
        match expr {
            Expr::Arith(l, _, r) => {
                self.computed(l);
                self.computed(r);
            }
            Expr::Path(path) => {
                self.record(path, Use::Number, true);
            }
            Expr::Aggregate { func, list, field } => {
                let Expr::Path(path) = list.as_ref() else {
                    return self.read(list);
                };
                let Some(mut route) = self.record(path, Use::List, true) else {
                    return;
                };
                route.push(Step::Item);
                let mut shape = walk_mut(&mut self.root, &route);
                if let Some(field) = field {
                    for name in field.split('.') {
                        shape = &mut shape.field(name).shape;
                    }
                }
                if *func != crate::syntax::Aggregate::Count {
                    shape.uses.number = true;
                }
            }
            other => self.read(other),
        }
    }

    /// Records one use of a path and returns the route to its shape, or
    /// `None` for loop variables (`@index`, an index alias).
    fn record(&mut self, path: &Path, usage: Use, reported: bool) -> Option<Vec<Step>> {
        let (base, segments) = self.base(path)?;
        let last = self.frames.len() - 1;
        // Missing is reported only for tags always rendered when the value's
        // own object is: no condition since its loop began, and no inner
        // loop that may be empty.
        let mut required =
            reported && usage != Use::Read && base == last && !self.frames[base].conditional;
        let mut route = self.frames[base].route.clone();
        let mut shape = walk_mut(&mut self.root, &route);
        for segment in segments {
            let next = match segment {
                Segment::Field(name) => {
                    route.push(Step::Field(name.clone()));
                    let field = shape.field(name);
                    field.required |= required;
                    &mut field.shape
                }
                Segment::Index(_) => {
                    // An item picked by position: not every item has it.
                    route.push(Step::Item);
                    shape.uses.indexed |= required;
                    required = false;
                    shape.item()
                }
            };
            shape = next;
        }
        match usage {
            Use::Read => {}
            Use::Print => shape.uses.printed = true,
            Use::Number => shape.uses.number = true,
            Use::Date => shape.uses.date = true,
            Use::List => {
                shape.item();
                shape.uses.list = true;
            }
            Use::Image => shape.uses.image = true,
        }
        Some(route)
    }

    /// The frame a path starts from and the segments to follow from there.
    fn base<'p>(&self, path: &'p Path) -> Option<(usize, &'p [Segment])> {
        let last = self.frames.len() - 1;
        match &path.root {
            PathRoot::Root => Some((0, &path.segments)),
            PathRoot::Parent(levels) => Some((last.checked_sub(*levels)?, &path.segments)),
            PathRoot::Special(_) => None,
            PathRoot::Current => {
                if let Some(Segment::Field(name)) = path.segments.first() {
                    for (i, frame) in self.frames.iter().enumerate().rev() {
                        if frame.alias.as_deref() == Some(name.as_str()) {
                            return Some((i, &path.segments[1..]));
                        }
                        if frame.index_alias.as_deref() == Some(name.as_str()) {
                            return None;
                        }
                    }
                }
                Some((last, &path.segments))
            }
        }
    }
}

fn walk_mut<'s>(mut shape: &'s mut Shape, route: &[Step]) -> &'s mut Shape {
    for step in route {
        shape = match step {
            Step::Field(name) => &mut shape.field(name).shape,
            Step::Item => shape.item(),
        };
    }
    shape
}

pub(crate) use json::to_json_schema;
pub(crate) use validate::validate;
