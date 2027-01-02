/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `NSDate`.

use super::ns_string::{from_rust_ordering, from_rust_string};
use super::{NSComparisonResult, NSTimeInterval};
use crate::frameworks::core_foundation::time::{
    apple_epoch, CFAbsoluteTimeGetGregorianDate, SECS_FROM_UNIX_TO_APPLE_EPOCHS,
};
use crate::objc::{
    autorelease, id, msg, msg_class, nil, objc_classes, release, retain, ClassExports, HostObject,
    NSZonePtr,
};

use crate::frameworks::foundation::ns_keyed_unarchiver::decode_current_date;
use std::ops::{Add, Sub};
use std::time::{Duration, SystemTime};

#[derive(Default)]
pub(super) struct NSDateHostObject {
    pub(super) time_interval: NSTimeInterval,
}
impl HostObject for NSDateHostObject {}

pub const CONSTANTS: crate::dyld::ConstantExports = &[(
    "_NSGregorianCalendar",
    crate::dyld::HostConstant::NSString("gregorian"),
)];

#[derive(Default)]
struct Components {
    year: i32,
    month: i32,
    day: i32,
}
impl HostObject for Components {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSCalendar: NSObject
- (id)initWithCalendarIdentifier:(id)identifier {
    if identifier == nil || super::ns_string::to_rust_string(env, identifier) != "gregorian" {
        release(env, this);
        return nil;
    }
    this
}
- (id)components:(u32)units fromDate:(id)date {
    let time: NSTimeInterval = msg![env; date timeIntervalSince1970];
    let d = crate::libc::time::timestamp_to_calendar_date(time.floor() as i32);
    let result: id = msg_class![env; NSDateComponents new];
    *env.objc.borrow_mut::<Components>(result) = Components {
        year: if units & 4 != 0 { d.tm_year + 1900 } else { i32::MAX },
        month: if units & 8 != 0 { d.tm_mon + 1 } else { i32::MAX },
        day: if units & 16 != 0 { d.tm_mday } else { i32::MAX },
    };
    autorelease(env, result)
}
@end

@implementation NSDateComponents: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<Components>::default(), &mut env.mem)
}
- (i32)year { env.objc.borrow::<Components>(this).year }
- (i32)month { env.objc.borrow::<Components>(this).month }
- (i32)day { env.objc.borrow::<Components>(this).day }
@end

@implementation NSDate: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::<NSDateHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

+ (NSTimeInterval)timeIntervalSinceReferenceDate {
    SystemTime::now()
        .duration_since(apple_epoch())
        .unwrap()
        .as_secs_f64()
}

+ (id)date {
    let new: id = msg![env; this alloc];
    let new: id = msg![env; new init];
    log_dbg!("[NSDate date] => {:?} ({:?}s)", new, env.objc.borrow::<NSDateHostObject>(this).time_interval);
    autorelease(env, new)
}

+ (id)distantFuture {
    // As of 2024, this approximately corresponds to 20 years into the future.
    // While `distantFuture` docs are talking in terms of centuries,
    // this should be OK to use for our purposes.
    let time_interval = SystemTime::now()
        .duration_since(apple_epoch())
        .unwrap()
        .as_secs_f64() * 2.0;
    let host_object = Box::new(NSDateHostObject {
        time_interval
    });
    let new = env.objc.alloc_object(this, host_object, &mut env.mem);

    log_dbg!("[(NSDate*){:?} distantFuture]: date {:?} (time_interval: {})", this, new, time_interval);

    autorelease(env, new)
}

+ (id)distantPast {
    // This corresponds to the Unix epoch from Apple's reference date.
    // While `distantPast` docs are talking in terms of centuries,
    // for our purposes it is OK to use the Unix epoch as a distant past.
    let time_interval = -(SECS_FROM_UNIX_TO_APPLE_EPOCHS as f64);
    let host_object = Box::new(NSDateHostObject {
        time_interval
    });
    let new = env.objc.alloc_object(this, host_object, &mut env.mem);

    log_dbg!("[(NSDate*){:?} distantPast]: date {:?} (time_interval: {})", this, new, time_interval);

    autorelease(env, new)
}

+ (id)dateWithTimeIntervalSinceNow:(NSTimeInterval)secs {
    let now: id = msg_class![env; NSDate date];
    msg![env; now addTimeInterval:secs]
}

+ (id)dateWithTimeIntervalSince1970:(NSTimeInterval)secs {
    let new: id = msg![env; this alloc];
    let new: id = msg![env; new initWithTimeIntervalSince1970:secs];
    autorelease(env, new)
}

+ (id)dateWithTimeInterval:(NSTimeInterval)secs
                 sinceDate:(id)date { // NSDate *
    let new: id = msg![env; this alloc];
    let new: id = msg![env; new initWithTimeInterval:secs sinceDate:date];
    autorelease(env, new)
}

+ (id)dateWithTimeIntervalSinceReferenceDate:(NSTimeInterval)secs {
    let new: id = msg![env; this alloc];
    let new: id = msg![env; new initWithTimeIntervalSinceReferenceDate:secs];
    autorelease(env, new)
}

- (id)init {
    // "Date objects are immutable, representing an invariant time interval
    // relative to an absolute reference date (00:00:00 UTC on 1 January 2001)."
    let time_interval = SystemTime::now()
        .duration_since(apple_epoch())
        .unwrap()
        .as_secs_f64();
    env.objc.borrow_mut::<NSDateHostObject>(this).time_interval = time_interval;
    this
}

- (id)initWithTimeInterval:(NSTimeInterval)secs
                 sinceDate:(id)date { // NSDate *
    let time_interval = env.objc.borrow_mut::<NSDateHostObject>(date).time_interval + secs;
    env.objc.borrow_mut::<NSDateHostObject>(this).time_interval = time_interval;
    this
}

- (id)initWithTimeIntervalSinceNow:(NSTimeInterval)secs {
    let time_interval = SystemTime::now()
        .duration_since(apple_epoch())
        .unwrap()
        .as_secs_f64();
    env.objc.borrow_mut::<NSDateHostObject>(this).time_interval = time_interval + secs;
    this
}

- (id)initWithTimeIntervalSinceReferenceDate:(NSTimeInterval)secs {
    env.objc.borrow_mut::<NSDateHostObject>(this).time_interval = secs;
    this
}

- (id)initWithTimeIntervalSince1970:(NSTimeInterval)secs {
    let time_interval = -(SECS_FROM_UNIX_TO_APPLE_EPOCHS as f64) + secs;
    env.objc.borrow_mut::<NSDateHostObject>(this).time_interval = time_interval;
    this
}

// NSCoding implementation
- (())encodeWithCoder:(id)coder {
    let time = env.objc.borrow::<NSDateHostObject>(this).time_interval;
    let scope = super::ns_keyed_archiver::get_value_to_encode_for_current_key(env, coder);
    scope.insert("NS.time".into(), plist::Value::Real(time));
}
- (id)initWithCoder:(id)coder {
    release(env, this);
    // Note: Assuming NSKeyedUnarchiver as coder here
    decode_current_date(env, coder)
}

- (NSTimeInterval)timeIntervalSinceDate:(id)anotherDate {
    assert!(!anotherDate.is_null());
    let host_object = env.objc.borrow::<NSDateHostObject>(this);
    let another_date_host_object = env.objc.borrow::<NSDateHostObject>(anotherDate);
    let result =  host_object.time_interval-another_date_host_object.time_interval;
    log_dbg!("[(NSDate*){:?} ({:?}s) timeIntervalSinceDate:{:?} ({:?}s)] => {}", this, host_object.time_interval, anotherDate, another_date_host_object.time_interval, result);
    result
}

- (NSTimeInterval)timeIntervalSinceReferenceDate {
    env.objc.borrow::<NSDateHostObject>(this).time_interval
}

- (NSTimeInterval)timeIntervalSinceNow {
    let host_object = env.objc.borrow::<NSDateHostObject>(this);
    let time_interval = SystemTime::now()
        .duration_since(apple_epoch())
        .unwrap()
        .as_secs_f64();
    host_object.time_interval - time_interval
}

- (NSTimeInterval)timeIntervalSince1970 {
    let time_interval = env.objc.borrow::<NSDateHostObject>(this).time_interval;
    let new_time = if time_interval >= 0.0 {
        apple_epoch().add(Duration::from_secs_f64(time_interval))
    } else {
        apple_epoch().sub(Duration::from_secs_f64(-time_interval))
    };
    new_time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

- (id)addTimeInterval:(NSTimeInterval)seconds {
    let interval = env.objc.borrow::<NSDateHostObject>(this).time_interval + seconds;
    let date = msg_class![env; NSDate date];
    env.objc.borrow_mut::<NSDateHostObject>(date).time_interval = interval;
    date
}

- (NSComparisonResult)compare:(id)anotherDate { // NSDate *
    let host_object = env.objc.borrow::<NSDateHostObject>(this);
    let another_date_host_object = env.objc.borrow::<NSDateHostObject>(anotherDate);
    from_rust_ordering(host_object.time_interval.total_cmp(&another_date_host_object.time_interval))
}

// NSCopying implementation
- (id)copyWithZone:(NSZonePtr)_zone {
    retain(env, this)
}

- (id)description {
    let time_interval = env.objc.borrow::<NSDateHostObject>(this).time_interval;
    let greg_date = CFAbsoluteTimeGetGregorianDate(env, time_interval, nil);
    // Format similar to NSDate description: "YYYY-MM-DD HH:MM:SS +0000"
    let year = greg_date.year;
    let month = greg_date.month;
    let day = greg_date.day;
    let hours = greg_date.hours;
    let minutes = greg_date.minutes;
    let seconds = greg_date.seconds;
    let secs_int = seconds as i32;
    // TODO: Use actual timezone instead of +0000
    let desc = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} +0000",
        year, month, day, hours, minutes, secs_int
    );
    let desc_string = from_rust_string(env, desc);
    autorelease(env, desc_string)
}

@end

};
