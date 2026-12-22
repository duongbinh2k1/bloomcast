//! Arrays as Excel computes them. An array formula (`{=…}`, or a dynamic
//! array Excel 365 spills) is evaluated once in array mode and its result
//! spread over its cells. In array mode a reference gives all its cells;
//! elsewhere a reference where a value is expected gives the cell in the
//! formula's own row or column (implicit intersection). Either way, an
//! array given to a function that takes a value calls the function once
//! per element (lifting), so `SUM(COUNTIF(A:A, {"x","y"}))` counts both.

use super::functions::value_params;
use super::*;

impl<B: Book> Evaluator<'_, B> {
    /// Cell `at` of the array formula `array` on `sheet`.
    pub(super) fn array_cell(
        &mut self,
        sheet: usize,
        at: (u32, u32),
        array: ArrayCell,
    ) -> Res<Value> {
        let (row, col) = array.anchor;
        let key = (sheet, row, col);
        if !self.arrays.contains_key(&key) {
            let Some(formula) = self.book.formula(sheet, row, col) else {
                return Ok(self.book.value(sheet, at.0, at.1));
            };
            let result = self.running(key, |ev| {
                ev.in_mode(true, |ev| ev.arg(formula, sheet, (row, col)))
            })?;
            self.arrays.insert(key, result);
        }
        let result = &self.arrays[&key];
        let (r, c) = (at.0.saturating_sub(row), at.1.saturating_sub(col));
        let (r, c) = (r as usize, c as usize);
        Ok(element(result, r, c))
    }

    /// Runs `f` in array mode or not, as the formula being evaluated asks.
    pub(super) fn in_mode<T>(&mut self, array: bool, f: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.array_mode, array);
        let result = f(self);
        self.array_mode = outer;
        result
    }

    /// An argument a function takes as an array (`SUMPRODUCT`, `MMULT`…),
    /// evaluated in array mode even in an ordinary formula.
    pub(super) fn array_arg(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Arg> {
        self.in_mode(true, |ev| ev.arg(expr, sheet, at))
    }

    /// An argument where a function takes a value: an array, or one value
    /// (a reference's cell in the formula's row or column, outside array
    /// mode).
    fn value_arg(&mut self, expr: &Expr, sheet: usize, at: (u32, u32)) -> Res<Arg> {
        if self.array_mode {
            return self.arg(expr, sheet, at);
        }
        Ok(match expr {
            e if is_reference(e) => Arg::Scalar(self.scalar(e, sheet, at)?),
            Expr::Neg(inner) => {
                let v = self.value_arg(inner, sheet, at)?;
                map(v, |v| number_op(v, |n| Value::Number(-n)))
            }
            Expr::Percent(inner) => {
                let v = self.value_arg(inner, sheet, at)?;
                map(v, |v| number_op(v, |n| Value::Number(n / 100.0)))
            }
            Expr::Binary(op, a, b) => {
                let a = self.value_arg(a, sheet, at)?;
                let b = self.value_arg(b, sheet, at)?;
                zip(a, b, |x, y| binary(*op, x, y))?
            }
            e => self.arg(e, sheet, at)?,
        })
    }

    /// Whether `expr` can give several values where a value is expected
    /// (checked before evaluating, so ordinary calls are evaluated once).
    fn may_be_array(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Array(values, _) => values.len() > 1,
            Expr::Ref(r) => self.array_mode && is_3d(r),
            Expr::Range(..) | Expr::Name { .. } | Expr::Intersect(..) | Expr::Table(_) => {
                self.array_mode
            }
            Expr::Union(_) => true,
            Expr::Neg(e) | Expr::Percent(e) => self.may_be_array(e),
            Expr::Binary(_, a, b) => self.may_be_array(a) || self.may_be_array(b),
            Expr::Call(name, args) => {
                functions::returns_array(name, self.array_mode)
                    || (self.array_mode && reference::returns_reference(name))
                    || value_params(name, args.len())
                        .is_some_and(|p| p.lifted(args).any(|a| self.may_be_array(a)))
            }
            Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Error(_) | Expr::Missing => {
                false
            }
        }
    }

    /// A function that takes values, called with the values of its
    /// arguments: once, or once per element when one is an array. `None`
    /// for a function never lifted, or arguments that cannot be arrays (so
    /// ordinary calls skip this). Each argument is evaluated once.
    pub(super) fn lifted(
        &mut self,
        name: &str,
        args: &[Expr],
        sheet: usize,
        at: (u32, u32),
    ) -> Res<Option<Arg>> {
        let Some(params) = value_params(name, args.len()) else {
            return Ok(None);
        };
        if !params.lifted(args).any(|a| self.may_be_array(a)) {
            return Ok(None);
        }
        // The arguments whose arrays lift the function first; the other
        // values (an `IF`'s branches) only when one is an array.
        let mut values: Vec<Option<Arg>> = vec![None; args.len()];
        for (i, a) in args.iter().enumerate() {
            if params.lifts(i) && !matches!(a, Expr::Missing) {
                values[i] = Some(self.value_arg(a, sheet, at)?);
            }
        }
        let scalar = |v: &Option<Arg>| !matches!(v, Some(Arg::Range(..)));
        if values.iter().all(scalar) {
            let one = with_values(args, &values, 0, 0);
            return Ok(Some(Arg::Scalar(self.call(name, &one, sheet, at)?)));
        }
        for (i, a) in args.iter().enumerate() {
            if values[i].is_none() && params.takes_value(i) && !matches!(a, Expr::Missing) {
                values[i] = Some(self.value_arg(a, sheet, at)?);
            }
        }
        let arrays: Vec<&Arg> = values.iter().flatten().collect();
        let (rows, cols) = spread(&arrays)?;
        let mut out = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                let one = with_values(args, &values, r, c);
                out.push(self.call(name, &one, sheet, at)?);
            }
        }
        Ok(Some(Arg::Range(out, cols)))
    }
}

/// `args` with each evaluated one replaced by its element `(r, c)`, as a
/// constant.
fn with_values(args: &[Expr], values: &[Option<Arg>], r: usize, c: usize) -> Vec<Expr> {
    args.iter()
        .zip(values)
        .map(|(a, v)| match v {
            Some(v) => Expr::Array(vec![element(v, r, c)], 1),
            None => a.clone(),
        })
        .collect()
}
