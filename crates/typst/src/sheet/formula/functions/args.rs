//! A function call's arguments, read the way the function needs them.

use super::super::reference::Target;
use super::super::*;

/// The input of a function: an error value read from an argument is
/// returned as the function's result, as Excel does.
macro_rules! ok {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Ok(Some(e)),
        }
    };
}
pub(super) use ok;

/// A function name and its arguments, evaluated on demand.
pub(super) struct Call<'c, 'a, B: Book> {
    pub ev: &'c mut Evaluator<'a, B>,
    pub name: &'c str,
    pub args: &'c [Expr],
    pub sheet: usize,
    pub at: (u32, u32),
}

impl<'c, 'a, B: Book> Call<'c, 'a, B> {
    pub fn new(
        ev: &'c mut Evaluator<'a, B>,
        name: &'c str,
        args: &'c [Expr],
        sheet: usize,
        at: (u32, u32),
    ) -> Self {
        Self {
            ev,
            name,
            args,
            sheet,
            at,
        }
    }

    pub fn len(&self) -> usize {
        self.args.len()
    }

    /// Fails unless the call has `n` arguments.
    pub fn count(&self, n: std::ops::RangeInclusive<usize>) -> Res<()> {
        if n.contains(&self.args.len()) {
            Ok(())
        } else {
            Err(Unsupported(format!(
                "{} with {} arguments",
                self.name,
                self.args.len()
            )))
        }
    }

    /// Whether argument `i` is left out.
    pub fn missing(&self, i: usize) -> bool {
        matches!(self.args.get(i), None | Some(Expr::Missing))
    }

    pub fn scalar(&mut self, i: usize) -> Res<Value> {
        self.ev.scalar(&self.args[i], self.sheet, self.at)
    }

    pub fn arg(&mut self, i: usize) -> Res<Arg> {
        self.ev.arg(&self.args[i], self.sheet, self.at)
    }

    /// Argument `i` evaluated in array mode, as functions taking arrays
    /// (`SUMPRODUCT`, `MMULT`…) evaluate theirs.
    pub fn array(&mut self, i: usize) -> Res<Arg> {
        self.ev.array_arg(&self.args[i], self.sheet, self.at)
    }

    /// Arguments `i..` as values or arrays.
    pub fn rest(&mut self, i: usize) -> Res<Vec<Arg>> {
        self.ev.values(&self.args[i..], self.sheet, self.at)
    }

    pub fn target(&mut self, i: usize) -> Res<Target> {
        self.ev.target(&self.args[i], self.sheet, self.at)
    }

    /// Argument `i` as a number.
    pub fn num(&mut self, i: usize) -> Res<Result<f64, Value>> {
        Ok(to_number(&self.scalar(i)?))
    }

    /// Argument `i` as a number, `default` when left out.
    pub fn num_or(&mut self, i: usize, default: f64) -> Res<Result<f64, Value>> {
        if self.missing(i) {
            Ok(Ok(default))
        } else {
            self.num(i)
        }
    }

    pub fn text(&mut self, i: usize) -> Res<Result<String, Value>> {
        Ok(to_text(&self.scalar(i)?))
    }

    /// Argument `i` as TRUE or FALSE, `default` when left out.
    pub fn bool_or(&mut self, i: usize, default: bool) -> Res<Result<bool, Value>> {
        if self.missing(i) {
            Ok(Ok(default))
        } else {
            Ok(to_bool(&self.scalar(i)?))
        }
    }

    pub fn date1904(&self) -> bool {
        self.ev.book.date1904()
    }
}

/// The values of an argument, row by row, and its columns.
pub(super) fn cells(arg: Arg) -> (Vec<Value>, usize) {
    match arg {
        Arg::Scalar(v) => (vec![v], 1),
        Arg::Range(values, cols) => (values, cols),
    }
}

/// A number made a function's result, `#NUM!` when it is not finite.
pub(super) fn number(n: f64) -> Value {
    if n.is_finite() {
        Value::Number(n)
    } else {
        Value::Error("#NUM!")
    }
}
