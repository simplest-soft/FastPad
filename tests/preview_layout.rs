//! Table column widths in the Markdown preview, laid out as browsers lay out automatic tables.

use lightpad::app::preview::column_widths;

#[test]
fn natural_widths_when_they_fit() {
    assert_eq!(column_widths(&[20.0, 20.0], &[50.0, 60.0], 200.0), vec![50.0, 60.0]);
}

#[test]
fn short_columns_keep_their_width_next_to_a_long_one() {
    // Two short columns and one long paragraph column.
    let w = column_widths(&[90.0, 60.0, 100.0], &[120.0, 70.0, 3000.0], 800.0);
    assert!(w[0] >= 90.0 && w[1] >= 60.0, "{w:?}");
    assert!((w.iter().sum::<f32>() - 800.0).abs() < 0.01);
}

#[test]
fn minimums_scaled_when_too_wide() {
    let w = column_widths(&[300.0, 300.0], &[600.0, 600.0], 300.0);
    assert!((w[0] - 150.0).abs() < 0.01 && (w[1] - 150.0).abs() < 0.01);
}
