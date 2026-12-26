/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Basic invariant-locale formatting for legacy clients.

pub(super) fn format_number(
    value: f64,
    style: u32,
    min_digits: Option<u32>,
    max_digits: Option<u32>,
    currency: &str,
    grouping: bool,
) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if style == 4 {
        return format!("{value:e}");
    }
    let value = if style == 3 { value * 100.0 } else { value };
    let default_max = match style { 2 => 2, 3 => 0, _ => 3 };
    let max = max_digits.unwrap_or(default_max).min(32) as usize;
    let min = min_digits.unwrap_or(if style == 2 { 2 } else { 0 }).min(max as u32) as usize;
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let mut digits = format!("{:.max$}", value.abs());
    if let Some(dot) = digits.find('.') {
        while digits.len() > dot + 1 + min && digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') { digits.pop(); }
    }
    if grouping {
        let split = digits.find('.').unwrap_or(digits.len());
        let mut grouped = String::new();
        for (i, c) in digits[..split].chars().enumerate() {
            if i != 0 && (split - i) % 3 == 0 { grouped.push(','); }
            grouped.push(c);
        }
        grouped.push_str(&digits[split..]);
        digits = grouped;
    }
    match style {
        2 => format!("{sign}{currency}{digits}"),
        3 => format!("{sign}{digits}%"),
        _ => format!("{sign}{digits}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn currency_formatting_and_digits() {
        assert_eq!(format_number(1234.5, 2, None, None, "$", false), "$1234.50");
        assert_eq!(format_number(-12.125, 2, Some(1), Some(1), "EUR ", false), "-EUR 12.1");
        assert_eq!(format_number(1234.9, 2, None, Some(0), "$", true), "$1,235");
        assert_eq!(format_number(0.0, 2, None, None, "", false), "0.00");
    }
    #[test]
    fn decimal_percent_and_grouping() {
        assert_eq!(format_number(12345.25, 1, None, Some(3), "$", true), "12,345.25");
        assert_eq!(format_number(0.25, 3, None, None, "$", false), "25%");
        assert_eq!(format_number(1.5, 1, Some(3), Some(3), "$", false), "1.500");
    }
}
