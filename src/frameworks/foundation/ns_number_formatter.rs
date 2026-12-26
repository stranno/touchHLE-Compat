/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Partial NSNumberFormatter implementation. Locale-specific formatting,
//! spell-out styles and decimal arithmetic are not implemented.
//! Based on the legacy Foundation class in HyperHLE-Reborn, with explicit
//! ownership of copied symbols and autoreleased result strings.

use super::{ns_string, number_format, NSUInteger};
use crate::objc::{
    autorelease, id, msg, msg_class, nil, objc_classes, release,
    ClassExports, HostObject, NSZonePtr,
};

struct NSNumberFormatterHostObject {
    number_style: NSUInteger,
    currency_symbol: id,
    min_digits: Option<NSUInteger>,
    max_digits: Option<NSUInteger>,
    grouping: bool,
}
impl HostObject for NSNumberFormatterHostObject {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSNumberFormatter: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host = Box::new(NSNumberFormatterHostObject {
        number_style: 0,
        currency_symbol: nil,
        min_digits: None,
        max_digits: None,
        grouping: false,
    });
    env.objc.alloc_object(this, host, &mut env.mem)
}

- (id)init {
    this
}

- (())dealloc {
    let symbol = env.objc.borrow::<NSNumberFormatterHostObject>(this).currency_symbol;
    release(env, symbol);
    env.objc.dealloc_object(this, &mut env.mem)
}

- (NSUInteger)numberStyle {
    env.objc.borrow::<NSNumberFormatterHostObject>(this).number_style
}

- (())setNumberStyle:(NSUInteger)style {
    env.objc.borrow_mut::<NSNumberFormatterHostObject>(this).number_style = style;
}

- (id)currencySymbol {
    let symbol = env.objc.borrow::<NSNumberFormatterHostObject>(this).currency_symbol;
    if symbol != nil { symbol } else { ns_string::get_static_str(env, "$") }
}

- (())setCurrencySymbol:(id)symbol {
    let copied: id = if symbol == nil { nil } else { msg![env; symbol copy] };
    let previous = std::mem::replace(
        &mut env.objc.borrow_mut::<NSNumberFormatterHostObject>(this).currency_symbol, copied,
    );
    release(env, previous);
}

- (NSUInteger)maximumFractionDigits {
    let host = env.objc.borrow::<NSNumberFormatterHostObject>(this);
    host.max_digits.unwrap_or(match host.number_style { 2 => 2, 3 => 0, _ => 3 })
}

- (())setMaximumFractionDigits:(NSUInteger)digits {
    env.objc.borrow_mut::<NSNumberFormatterHostObject>(this).max_digits = Some(digits);
}

- (NSUInteger)minimumFractionDigits {
    let host = env.objc.borrow::<NSNumberFormatterHostObject>(this);
    host.min_digits.unwrap_or(if host.number_style == 2 { 2 } else { 0 })
}

- (())setMinimumFractionDigits:(NSUInteger)digits {
    env.objc.borrow_mut::<NSNumberFormatterHostObject>(this).min_digits = Some(digits);
}

- (bool)usesGroupingSeparator {
    env.objc.borrow::<NSNumberFormatterHostObject>(this).grouping
}

- (())setUsesGroupingSeparator:(bool)flag {
    env.objc.borrow_mut::<NSNumberFormatterHostObject>(this).grouping = flag;
}

- (id)stringFromNumber:(id)number {
    if number == nil { return nil; }
    let value: f64 = msg![env; number doubleValue];
    let (style, symbol, min, max, grouping) = {
        let host = env.objc.borrow::<NSNumberFormatterHostObject>(this);
        (host.number_style, host.currency_symbol, host.min_digits, host.max_digits, host.grouping)
    };
    let currency = if symbol == nil { "$".to_owned() } else {
        ns_string::to_rust_string(env, symbol).into_owned()
    };
    if crate::diagnostics::enabled() {
        crate::diagnostics::note("number-format", format_args!("style={style} min={min:?} max={max:?}"));
    }
    let formatted = number_format::format_number(value, style, min, max, &currency, grouping);
    let result = ns_string::from_rust_string(env, formatted);
    autorelease(env, result)
}

- (id)numberFromString:(id)string {
    if string == nil { return nil; }
    let (style, symbol) = {
        let host = env.objc.borrow::<NSNumberFormatterHostObject>(this);
        (host.number_style, host.currency_symbol)
    };
    let raw = ns_string::to_rust_string(env, string).into_owned();
    let currency = if symbol == nil { "$".to_owned() } else {
        ns_string::to_rust_string(env, symbol).into_owned()
    };
    let mut numeric = raw.replace(',', "");
    if style == 2 && !currency.is_empty() { numeric = numeric.replace(currency.as_str(), ""); }
    if style == 3 {
        let trimmed = numeric.trim();
        numeric = trimmed.strip_suffix('%').unwrap_or(trimmed).to_owned();
    }
    if let Ok(value) = numeric.trim().parse::<f64>() {
        let value = if style == 3 { value / 100.0 } else { value };
        msg_class![env; NSNumber numberWithDouble:value]
    } else {
        nil
    }
}

@end

};
