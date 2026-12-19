//! Where a long table's pages break, planned before Typst lays it out, so
//! each page can be laid out on its own (see `parts`). Only for rows of
//! known heights: Typst then puts exactly these rows on each page.

use super::Area;

/// Rows cut into pages of at most `body` points, title rows repeated at the
/// top of each page but the one that holds them. A page never ends inside
/// a merged range (of any column); `None` when one is taller than a page.
pub(super) fn plan(
    rows: &[u32],
    titles: &[u32],
    height: impl Fn(u32) -> f64,
    body: f64,
    merges: &[Area],
) -> Option<Vec<Vec<u32>>> {
    let title_height: f64 = titles.iter().map(|r| height(*r)).sum();
    // Typst fits a row that ends on the page's edge.
    let room = body + 1e-6;
    let crosses =
        |above: u32, below: u32| merges.iter().any(|m| m.top <= above && m.bottom >= below);
    let mut pages: Vec<Vec<u32>> = Vec::new();
    let mut page: Vec<u32> = Vec::new();
    let mut used = 0.0;
    // The title rows are on the page as rows: they are not repeated on it.
    let mut holds_titles = false;
    for &row in rows {
        let row_height = height(row);
        holds_titles |= titles.contains(&row);
        let repeated = if holds_titles { 0.0 } else { title_height };
        if !page.is_empty() && used + row_height + repeated > room {
            // Back up to a row no merged range runs past.
            let next = |split: usize| page.get(split).copied().unwrap_or(row);
            let mut split = page.len();
            while split > 1 && crosses(page[split - 1], next(split)) {
                split -= 1;
            }
            if crosses(page[split - 1], next(split)) {
                return None;
            }
            let rest = page.split_off(split);
            pages.push(std::mem::replace(&mut page, rest));
            used = page.iter().map(|r| height(*r)).sum();
            holds_titles = page.iter().chain([&row]).any(|r| titles.contains(r));
        }
        page.push(row);
        used += row_height;
    }
    if !page.is_empty() {
        pages.push(page);
    }
    Some(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(top: u32, bottom: u32) -> Area {
        Area {
            top,
            left: 0,
            bottom,
            right: 0,
        }
    }

    #[test]
    fn rows_fill_each_page_to_its_edge() {
        let rows: Vec<u32> = (0..10).collect();
        let pages = plan(&rows, &[], |_| 10.0, 30.0, &[]).unwrap();
        assert_eq!(
            pages,
            vec![vec![0, 1, 2], vec![3, 4, 5], vec![6, 7, 8], vec![9]]
        );
    }

    #[test]
    fn title_rows_take_room_on_later_pages() {
        let rows: Vec<u32> = (0..8).collect();
        // Rows 0–1 are the titles: on the first page as rows, then repeated.
        let pages = plan(&rows, &[0, 1], |_| 10.0, 40.0, &[]).unwrap();
        assert_eq!(pages, vec![vec![0, 1, 2, 3], vec![4, 5], vec![6, 7]]);
    }

    #[test]
    fn pages_do_not_end_inside_a_merged_range() {
        let rows: Vec<u32> = (0..6).collect();
        let pages = plan(&rows, &[], |_| 10.0, 30.0, &[merge(2, 3)]).unwrap();
        assert_eq!(pages, vec![vec![0, 1], vec![2, 3, 4], vec![5]]);
        assert!(plan(&rows, &[], |_| 10.0, 30.0, &[merge(0, 4)]).is_none());
    }
}
