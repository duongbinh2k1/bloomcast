//! Calls that may give an array: functions lifted over an array argument
//! (`lift.rs`), functions returning arrays (`TRANSPOSE`, `MMULT`,
//! `MINVERSE`, an `XLOOKUP` of several columns) and, in array mode, `ROW`
//! and `COLUMN` of several cells.

use super::super::reference::Target;
use super::args::Call;
use super::*;

/// Whether a call of `name` may return several values (`ROW` and
/// `COLUMN` only in array mode).
pub(in super::super) fn returns_array(name: &str, array_mode: bool) -> bool {
    match name {
        "TRANSPOSE" | "MMULT" | "MINVERSE" | "XLOOKUP" => true,
        "ROW" | "COLUMN" => array_mode,
        _ => false,
    }
}

impl<B: Book> Evaluator<'_, B> {
    /// A call's value, or its array of values.
    pub(in super::super) fn call_arg(
        &mut self,
        name: &str,
        args: &[Expr],
        sheet: usize,
        at: (u32, u32),
    ) -> Res<Arg> {
        if let Some(arg) = self.lifted(name, args, sheet, at)? {
            return Ok(arg);
        }
        if returns_array(name, self.array_mode) {
            let mut call = Call::new(self, name, args, sheet, at);
            for kind in [matrix::call_array, lookup::call_array, positions] {
                if let Some(arg) = kind(&mut call)? {
                    return Ok(arg);
                }
            }
        }
        Ok(Arg::Scalar(self.call(name, args, sheet, at)?))
    }
}

/// `ROW(A1:A3)` and `COLUMN(A1:C1)` in array mode: every row or column.
fn positions<B: Book>(c: &mut Call<'_, '_, B>) -> Res<Option<Arg>> {
    if !matches!(c.name, "ROW" | "COLUMN") || !c.ev.array_mode || c.len() != 1 {
        return Ok(None);
    }
    let Target::Area(area) = c.target(0)? else {
        return Ok(None);
    };
    area.check_size()?;
    Ok(Some(if c.name == "ROW" {
        let rows = (area.rows.0..=area.rows.1).map(|r| Value::Number(f64::from(r) + 1.0));
        Arg::Range(rows.collect(), 1)
    } else {
        let cols = (area.cols.0..=area.cols.1).map(|c| Value::Number(f64::from(c) + 1.0));
        Arg::Range(cols.collect(), area.width() as usize)
    }))
}
