//! Which arguments of a function take a value (rather than a reference
//! or an array): given an array there, the function is lifted, called
//! once per element (`array.rs`).

use super::super::Expr;

/// How a function's arguments take values.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// Every argument.
    All,
    /// These arguments.
    Only(&'static [usize]),
    /// Criteria of `…IFS` functions: every other argument from `first`.
    Criteria { first: usize },
    /// `IF`, `IFERROR`, `IFNA`: every argument, but only an array in the
    /// first lifts them (the branches are left unevaluated otherwise).
    Branches,
}

/// The value arguments of a call to one function.
#[derive(Debug, Clone, Copy)]
pub(in super::super) struct Params(Kind);

impl Params {
    /// Whether argument `i` takes a value.
    pub fn takes_value(&self, i: usize) -> bool {
        match self.0 {
            Kind::All | Kind::Branches => true,
            Kind::Only(list) => list.contains(&i),
            Kind::Criteria { first } => i >= first && (i - first).is_multiple_of(2),
        }
    }

    /// Whether an array in argument `i` lifts the function.
    pub fn lifts(&self, i: usize) -> bool {
        match self.0 {
            Kind::Branches => i == 0,
            _ => self.takes_value(i),
        }
    }

    /// The arguments an array in which lifts the function.
    pub fn lifted<'e>(&self, args: &'e [Expr]) -> impl Iterator<Item = &'e Expr> {
        let params = *self;
        args.iter()
            .enumerate()
            .filter_map(move |(i, a)| params.lifts(i).then_some(a))
    }
}

/// Functions all of whose arguments are values.
const ALL_VALUES: &[&str] = &[
    // Maths.
    "ABS",
    "SIGN",
    "SQRT",
    "INT",
    "TRUNC",
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "POWER",
    "MOD",
    "CEILING",
    "FLOOR",
    "MROUND",
    "SIN",
    "COS",
    "TAN",
    "ASIN",
    "ACOS",
    "ATAN",
    "SINH",
    "COSH",
    "TANH",
    "ASINH",
    "ACOSH",
    "ATANH",
    "RADIANS",
    "DEGREES",
    "EXP",
    "LN",
    "LOG",
    "LOG10",
    "FACT",
    "EVEN",
    "ODD",
    "ATAN2",
    "COMBIN",
    "QUOTIENT",
    "ISEVEN",
    "ISODD",
    "DELTA",
    // Text.
    "LEN",
    "UPPER",
    "LOWER",
    "PROPER",
    "TRIM",
    "LEFT",
    "RIGHT",
    "MID",
    "REPT",
    "TEXT",
    "VALUE",
    "CHAR",
    "CODE",
    "UNICODE",
    "UNICHAR",
    "CLEAN",
    "EXACT",
    "FIND",
    "SEARCH",
    "REPLACE",
    "SUBSTITUTE",
    "CONCATENATE",
    // Information and logic.
    "ISBLANK",
    "ISNUMBER",
    "ISTEXT",
    "ISNONTEXT",
    "ISERROR",
    "ISNA",
    "ISLOGICAL",
    "NOT",
    // Dates.
    "DATE",
    "YEAR",
    "MONTH",
    "DAY",
    "WEEKDAY",
    "HOUR",
    "MINUTE",
    "SECOND",
    "TIME",
    "EDATE",
    "EOMONTH",
    "DAYS",
    "DAYS360",
    "DATEDIF",
    "WEEKNUM",
];

/// Which arguments of `name` (called with `count` arguments) take values;
/// `None` for a function that is never lifted.
pub(in super::super) fn value_params(name: &str, count: usize) -> Option<Params> {
    let kind = match name {
        "IF" | "IFERROR" | "IFNA" => Kind::Branches,
        "SUMIF" | "COUNTIF" | "AVERAGEIF" => Kind::Only(&[1]),
        "COUNTIFS" => Kind::Criteria { first: 1 },
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => Kind::Criteria { first: 2 },
        "XLOOKUP" => Kind::Only(&[0, 3, 4, 5]),
        "XMATCH" => Kind::Only(&[0, 2, 3]),
        "VLOOKUP" | "HLOOKUP" => Kind::Only(&[0, 2, 3]),
        "MATCH" => Kind::Only(&[0, 2]),
        _ if ALL_VALUES.contains(&name) => Kind::All,
        _ => return None,
    };
    (count > 0).then_some(Params(kind))
}
