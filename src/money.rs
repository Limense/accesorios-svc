//! Money is always stored and computed as integer cents (`i64`), never `f64`.
//! This module only formats cents for display.

/// Formats cents using the symbol from the store config, e.g. `S/ 13.00`.
pub fn format_money(cents: i64, symbol: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}{symbol} {}.{:02}", abs / 100, abs % 100)
}

#[cfg(test)]
mod tests {
    use super::format_money;

    #[test]
    fn formats_whole_and_fractional_amounts() {
        assert_eq!(format_money(1300, "S/"), "S/ 13.00");
        assert_eq!(format_money(1005, "S/"), "S/ 10.05");
        assert_eq!(format_money(7, "S/"), "S/ 0.07");
        assert_eq!(format_money(0, "$"), "$ 0.00");
    }
}
