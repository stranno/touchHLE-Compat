/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `NSDateFormatter`.
//!
//! Resources:
//! - Apple's [Introduction to Data Formatting Programming Guide For Cocoa](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/DataFormatting/DataFormatting.html)
//! - [Unicode Technical Standard #35](https://unicode.org/reports/tr35/tr35-10.html#Date_Format_Patterns)

use crate::frameworks::core_foundation::time::CFAbsoluteTimeGetGregorianDate;
use crate::frameworks::foundation::{ns_string, NSTimeInterval};
use crate::objc::{
    autorelease, id, msg, nil, objc_classes, todo_objc_setter, ClassExports, HostObject, NSZonePtr,
};

struct NSDateFormatterHostObject {
    date_format: Option<String>,
    date_style: u32,
    time_style: u32,
}
impl HostObject for NSDateFormatterHostObject {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSDateFormatter: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::new(NSDateFormatterHostObject {
        date_format: None,
        date_style: 0,
        time_style: 0,
    });
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

- (())setDateFormat:(id)format { // NSString *
    let date_format = ns_string::to_rust_string(env, format).to_string();
    env.objc.borrow_mut::<NSDateFormatterHostObject>(this).date_format = Some(date_format);
}

- (())setDateStyle:(u32)style {
    let host = env.objc.borrow_mut::<NSDateFormatterHostObject>(this);
    host.date_style = style;
    host.date_format = None;
}

- (())setTimeStyle:(u32)style {
    let host = env.objc.borrow_mut::<NSDateFormatterHostObject>(this);
    host.time_style = style;
    host.date_format = None;
}

- (())setTimeZone:(id)time_zone {
    todo_objc_setter!(this, time_zone);
}

- (id)stringFromDate:(id)date {
    let ti: NSTimeInterval = msg![env; date timeIntervalSinceReferenceDate];
    let greg_date = CFAbsoluteTimeGetGregorianDate(env, ti, nil);
    let year = greg_date.year;
    let month = greg_date.month;
    let day = greg_date.day;
    let hour = greg_date.hours;
    let minute = greg_date.minutes;
    let second = greg_date.seconds;

    let host = env.objc.borrow::<NSDateFormatterHostObject>(this);
    let Some(mut format) = host.date_format.clone() else {
        // English fallback until locale-specific patterns and time zones are available.
        let date = match host.date_style {
            0 => String::new(),
            1 => format!("{month}/{day}/{:02}", year.rem_euclid(100)),
            style => {
                let name = ["January", "February", "March", "April", "May", "June",
                            "July", "August", "September", "October", "November", "December"][month as usize - 1];
                let name = if style == 2 { &name[..3] } else { name };
                format!("{name} {day}, {year}")
            }
        };
        let suffix = if hour < 12 { "AM" } else { "PM" };
        let hour = (hour + 11) % 12 + 1;
        let time = match host.time_style {
            0 => String::new(),
            1 => format!("{hour}:{minute:02} {suffix}"),
            _ => format!("{hour}:{minute:02}:{:02} {suffix}", second as i32),
        };
        let text = if date.is_empty() { time } else if time.is_empty() { date } else { format!("{date}, {time}") };
        let res = ns_string::from_rust_string(env, text);
        return autorelease(env, res);
    };

    format = format.replace("yyyy", format!("{year:04}").as_str());
    format = format.replace("YYYY", format!("{year:04}").as_str());
    format = format.replace("MM", format!("{month:02}").as_str());
    format = format.replace("dd", format!("{day:02}").as_str());
    format = format.replace("HH", format!("{hour:02}").as_str());
    format = format.replace("mm", format!("{minute:02}").as_str());
    format = format.replace("ss", format!("{second:02}").as_str());

    for c in format.chars() {
        if let pattern @ ('A'..='Z' | 'a'..='z') = c {
            unimplemented!("date string contains unsubstituted format pattern: {pattern}");
        }
    }
    log_dbg!("date_format after: {:?}", format);

    let res = ns_string::from_rust_string(env, format);
    autorelease(env, res)
}

@end

};
