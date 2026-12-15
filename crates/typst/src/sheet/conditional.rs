//! Conditional formats a cell meets: `cellIs` and `expression` rules,
//! applied by priority, their differential formats merged (the first rule
//! to set a property wins, as in Excel).

use super::Workbook;
use super::formula::{self, Evaluator, Expr, Value};
use super::style::Dxf;
use super::{Rule, RuleKind};

/// The merged formats of the rules `(row, col)` of sheet `index` meets;
/// `Err` when a rule's formula cannot be computed.
pub fn formats(
    book: &Workbook,
    evaluator: &mut Evaluator<'_, Workbook>,
    index: usize,
    row: u32,
    col: u32,
) -> Result<Option<Dxf>, formula::Unsupported> {
    let sheet = &book.sheets[index];
    let mut rules: Vec<(&Rule, (u32, u32))> = Vec::new();
    for conditional in &sheet.conditionals {
        if !conditional.areas.iter().any(|a| a.contains(row, col)) {
            continue;
        }
        // Formulas are written for the top-left cell of the first range.
        let origin = conditional
            .areas
            .first()
            .map_or((row, col), |a| (a.top, a.left));
        rules.extend(conditional.rules.iter().map(|r| (r, origin)));
    }
    if rules.is_empty() {
        return Ok(None);
    }
    rules.sort_by_key(|(r, _)| r.priority);
    let shift = |origin: (u32, u32)| {
        (
            i64::from(row) - i64::from(origin.0),
            i64::from(col) - i64::from(origin.1),
        )
    };
    let value = evaluator.cell(index, row, col)?;
    let mut merged: Option<Dxf> = None;
    for (rule, origin) in rules {
        let met = match &rule.kind {
            RuleKind::CellIs { operator, formulas } => {
                let mut bounds = Vec::new();
                for text in formulas {
                    let expr: Expr = formula::parse(text, shift(origin))?;
                    bounds.push(evaluator.eval(&expr, index, (row, col))?);
                }
                cell_is(operator, &value, &bounds)?
            }
            RuleKind::Expression(text) => {
                let expr = formula::parse(text, shift(origin))?;
                match evaluator.eval(&expr, index, (row, col))? {
                    Value::Bool(b) => b,
                    Value::Number(n) => n != 0.0,
                    _ => false,
                }
            }
        };
        if !met {
            continue;
        }
        if let Some(dxf) = rule.dxf.and_then(|i| book.styles.dxfs.get(i)) {
            let m = merged.get_or_insert_with(Dxf::default);
            m.bold = m.bold.or(dxf.bold);
            m.italic = m.italic.or(dxf.italic);
            m.strike = m.strike.or(dxf.strike);
            m.underline = m.underline.or(dxf.underline);
            m.colour = m.colour.or(dxf.colour);
            m.fill = m.fill.or(dxf.fill);
            m.number = m.number.clone().or_else(|| dxf.number.clone());
            m.border |= dxf.border;
        }
        if rule.stop {
            break;
        }
    }
    Ok(merged)
}

fn cell_is(operator: &str, value: &Value, bounds: &[Value]) -> Result<bool, formula::Unsupported> {
    use std::cmp::Ordering::*;
    let order = |b: &Value| compare(value, b);
    let first = bounds
        .first()
        .ok_or_else(|| formula::Unsupported("cellIs".into()))?;
    Ok(match operator {
        "equal" => order(first) == Equal,
        "notEqual" => order(first) != Equal,
        "greaterThan" => order(first) == Greater,
        "greaterThanOrEqual" => order(first) != Less,
        "lessThan" => order(first) == Less,
        "lessThanOrEqual" => order(first) != Greater,
        "between" | "notBetween" => {
            let second = bounds
                .get(1)
                .ok_or_else(|| formula::Unsupported("between".into()))?;
            let (lo, hi) = if compare(first, second) == Greater {
                (second, first)
            } else {
                (first, second)
            };
            let inside = order(lo) != Less && order(hi) != Greater;
            inside == (operator == "between")
        }
        other => return Err(formula::Unsupported(format!("cellIs {other}"))),
    })
}

/// Empty cells count as 0 (or ""), as Excel compares them.
fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    let is_true = |v| formula::compare_values(a, b, v);
    if is_true(formula::Op::Lt) {
        std::cmp::Ordering::Less
    } else if is_true(formula::Op::Gt) {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}
