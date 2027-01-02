/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Table-backed view controllers and legacy cells.
use crate::frameworks::core_graphics::{CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::{ns_string::get_static_str, NSInteger};
use crate::frameworks::uikit::ui_view::{ui_scroll_view::UIScrollViewHostObject, UIViewHostObject};
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes, release,
    retain, ClassExports, HostObject, NSZonePtr, SEL,
};
use crate::Environment;

#[derive(Default)]
struct Controller {
    superclass: super::UIViewControllerHostObject,
    style: NSInteger,
}
impl_HostObject_with_superclass!(Controller);
#[derive(Default)]
struct Table {
    superclass: UIScrollViewHostObject,
    // Weak data source. The subview hierarchy owns cells and headers.
    source: id,
    // (view, section, row). Header views use row -1.
    rows: Vec<(id, NSInteger, NSInteger)>,
    separator: Option<NSInteger>,
    separator_color: id,
    lines: Vec<id>, // owned by the table's subview hierarchy
    height: f32,
    loading: bool,
    press: Option<CGPoint>,
    selected: Option<(NSInteger, NSInteger)>,
    style: NSInteger,
}
impl_HostObject_with_superclass!(Table);

#[derive(Default)]
struct Item {
    title: id,
    left: id,
    right: id,
}
impl HostObject for Item {}
#[derive(Default)]
struct Button {
    image: id,
    disabled: bool,
    custom: id,
    title: id,
    target: id,
    action: Option<SEL>,
}
impl HostObject for Button {}

#[derive(Default)]
struct Cell {
    superclass: UIViewHostObject,
    image: id,
    label: id,
    detail: id,
    extra: id,
    accessory: NSInteger,
    selection: NSInteger,
}
impl_HostObject_with_superclass!(Cell);
fn rect(x: f32, y: f32, width: f32, height: f32) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize { width, height },
    }
}
fn label(env: &mut Environment, parent: id, frame: CGRect) -> id {
    let l: id = msg_class![env; UILabel alloc];
    let l: id = msg![env; l initWithFrame:frame];
    let clear: id = msg_class![env; UIColor clearColor];
    () = msg![env; l setBackgroundColor:clear];
    () = msg![env; parent addSubview:l];
    release(env, l);
    l
}
fn cell_label(env: &mut Environment, cell: id, detail: bool) -> id {
    let host = env.objc.borrow::<Cell>(cell);
    let existing = if detail { host.detail } else { host.label };
    if existing != nil {
        return existing;
    }
    let l = label(env, cell, rect(10., 0., 265., 44.));
    if detail {
        env.objc.borrow_mut::<Cell>(cell).detail = l;
        () = msg![env; l setTextAlignment:2i32];
    } else {
        env.objc.borrow_mut::<Cell>(cell).label = l;
    }
    l
}
fn responds(env: &Environment, obj: id, name: &str) -> bool {
    obj != nil && env.objc.object_has_method_named(&env.mem, obj, name)
}
// Default separators are the existing one-point gaps. For an explicit
// color, fill only those gaps without changing the table background.
fn update_separators(env: &mut Environment, table: id) {
    let host = env.objc.borrow_mut::<Table>(table);
    let color = host.separator_color;
    let visible = host.separator != Some(0) && color != nil;
    let lines = std::mem::take(&mut host.lines);
    for line in lines {
        () = msg![env; line removeFromSuperview];
    }
    if !visible {
        return;
    }
    let rows = env.objc.borrow::<Table>(table).rows.clone();
    for (cell, _, row) in rows {
        if row < 0 {
            continue;
        }
        let frame: CGRect = msg![env; cell frame];
        let gap = rect(frame.origin.x, frame.origin.y + frame.size.height, frame.size.width, 1.);
        let line: id = msg_class![env; UIView alloc];
        let line: id = msg![env; line initWithFrame:gap];
        () = msg![env; line setBackgroundColor:color];
        () = msg![env; line setUserInteractionEnabled:false];
        () = msg![env; table addSubview:line];
        env.objc.borrow_mut::<Table>(table).lines.push(line);
        release(env, line);
    }
}

// Build all rows eagerly. This permits variable row heights and guest cell
// subclasses without recycling cells that still belong to the previous model.
fn reload(env: &mut Environment, table: id) {
    let host = env.objc.borrow_mut::<Table>(table);
    if host.loading || host.source == nil {
        return;
    }
    host.loading = true;
    let source = host.source;
    let grouped = host.style != 0;
    let delegate: id = msg![env; table delegate];
    let bg: id = msg_class![env; UIColor lightGrayColor];
    () = msg![env; table setBackgroundColor:bg];
    let old = std::mem::take(&mut env.objc.borrow_mut::<Table>(table).rows);
    for (v, _, _) in old {
        () = msg![env; v removeFromSuperview];
    }
    let sections: NSInteger = if responds(env, source, "numberOfSectionsInTableView:") {
        msg![env; source numberOfSectionsInTableView:table]
    } else {
        1
    };
    let bounds: CGRect = msg![env; table bounds];
    let margin = if grouped { 9. } else { 0. };
    let width = bounds.size.width - margin * 2.;
    let mut y = 0.;
    for section in 0..sections {
        let count: NSInteger = msg![env; source tableView:table numberOfRowsInSection:section];
        if count <= 0 {
            continue;
        }
        y += margin;
        if responds(env, source, "tableView:titleForHeaderInSection:") {
            let title: id = msg![env; source tableView:table titleForHeaderInSection:section];
            if title != nil {
                let l = label(env, table, rect(margin + 6., y, width - 12., 26.));
                () = msg![env; l setText:title];
                env.objc
                    .borrow_mut::<Table>(table)
                    .rows
                    .push((l, section, -1));
                y += 26.;
            }
        }
        for row in 0..count {
            let path: id = msg_class![env; NSIndexPath indexPathForRow:row inSection:section];
            let h: f32 = if responds(env, delegate, "tableView:heightForRowAtIndexPath:") {
                msg![env; delegate tableView:table heightForRowAtIndexPath:path]
            } else {
                msg![env; table rowHeight]
            };
            let cell: id = msg![env; source tableView:table cellForRowAtIndexPath:path];
            if cell == nil {
                continue;
            }
            let gap = if env.objc.borrow::<Table>(table).separator == Some(0) { 0. } else { 1. };
            let frame = rect(margin, y, width, h - gap);
            () = msg![env; cell setFrame:frame];
            () = msg![env; cell setUserInteractionEnabled:false];
            if responds(env, delegate, "tableView:accessoryTypeForRowWithIndexPath:") {
                let kind: NSInteger =
                    msg![env; delegate tableView:table accessoryTypeForRowWithIndexPath:path];
                () = msg![env; cell setAccessoryType:kind];
            }
            () = msg![env; table addSubview:cell];
            () = msg![env; cell layoutSubviews];
            let c = env.objc.borrow::<Cell>(cell);
            let (main, detail, kind, extra) = (c.label, c.detail, c.accessory, c.extra);
            if main != nil {
                let x = if c.image != nil { 50. } else { 10. };
                let frame = rect(
                    x,
                    0.,
                    if detail != nil {
                        width * 0.49 - x
                    } else {
                        width - x - 28.
                    },
                    h - 1.,
                );
                () = msg![env; main setFrame:frame];
            }
            if detail != nil {
                let frame = rect(width * 0.5, 0., width * 0.5 - 26., h - 1.);
                () = msg![env; detail setFrame:frame];
            }
            if extra != nil {
                let mut frame: CGRect = msg![env; extra frame];
                frame.origin.x = width - frame.size.width - 8.;
                frame.origin.y = (h - frame.size.height) / 2.;
                () = msg![env; extra setFrame:frame];
            } else if kind != 0 {
                let mark = label(env, cell, rect(width - 24., 0., 24., h - 1.));
                let text = get_static_str(env, if kind == 3 { "x" } else { ">" });
                () = msg![env; mark setText:text];
            }
            env.objc
                .borrow_mut::<Table>(table)
                .rows
                .push((cell, section, row));
            y += h;
        }
    }
    let size = CGSize {
        width: bounds.size.width,
        height: y + margin,
    };
    () = msg![env; table setContentSize:size];
    update_separators(env, table);
    env.objc.borrow_mut::<Table>(table).loading = false;
}
#[derive(Default)]
struct Toolbar {
    superclass: UIViewHostObject,
    items: id,
    buttons: Vec<id>,
}
impl_HostObject_with_superclass!(Toolbar);
#[derive(Default)]
struct Search {
    superclass: UIViewHostObject,
    field: id,
    delegate: id,
    cancel: id,
}
impl_HostObject_with_superclass!(Search);

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);
@implementation UITableViewController: UIViewController
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Controller>::default(), &mut env.mem)
}
- (id)initWithStyle:(NSInteger)style {
    env.objc.borrow_mut::<Controller>(this).style = style;
    this
}
- (())loadView {
    let screen: id = msg_class![env; UIScreen mainScreen];
    let frame: CGRect = msg![env; screen applicationFrame];
    let style = env.objc.borrow::<Controller>(this).style;
    let table: id = msg_class![env; UITableView alloc];
    let table: id = msg![env; table initWithFrame:frame style:style];
    () = msg![env; table setDelegate:this];
    () = msg![env; table setDataSource:this];
    () = msg![env; this setView:table];
    release(env, table);
}
- (id)tableView {
    msg![env; this view]
}
- (())setTableView:(id)table {
    () = msg![env; this setView:table];
}
- (())viewWillAppear:(bool)animated {
    () = msg_super![env; this viewWillAppear:animated];
    let table: id = msg![env; this tableView];
    () = msg![env; table reloadData];
}
- (NSInteger)numberOfSectionsInTableView:(id)_table {
    1
}
@end

@implementation UITableView: UIScrollView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Table>::default(), &mut env.mem)
}
- (id)initWithFrame:(CGRect)frame style:(NSInteger)style {
    let this: id = msg_super![env; this initWithFrame:frame];
    env.objc.borrow_mut::<Table>(this).style = style;
    this
}
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    let key = get_static_str(env, "UIStyle");
    let style: NSInteger = msg![env; coder decodeIntegerForKey:key];
    env.objc.borrow_mut::<Table>(this).style = style;
    let key = get_static_str(env, "UIClipsToBounds");
    let clip: bool = msg![env; coder decodeBoolForKey:key];
    () = msg![env; this setClipsToBounds:clip];
    this
}
- (())setSeparatorStyle:(NSInteger)style {
    let host = env.objc.borrow_mut::<Table>(this);
    host.separator = Some(style);
    if !host.loading { update_separators(env, this); }
}
- (id)separatorColor {
    let color = env.objc.borrow::<Table>(this).separator_color;
    if color == nil { msg_class![env; UIColor lightGrayColor] } else { color }
}
- (())setSeparatorColor:(id)color {
    retain(env, color);
    let host = env.objc.borrow_mut::<Table>(this);
    let old = std::mem::replace(&mut host.separator_color, color);
    let loading = host.loading;
    release(env, old);
    if !loading { update_separators(env, this); }
}
- (())dealloc {
    let color = env.objc.borrow::<Table>(this).separator_color;
    release(env, color);
    () = msg_super![env; this dealloc];
}
- (NSInteger)separatorStyle {
    env.objc.borrow::<Table>(this).separator.unwrap_or(1)
}
- (())setDataSource:(id)source {
    env.objc.borrow_mut::<Table>(this).source = source;
}
- (id)dataSource {
    env.objc.borrow::<Table>(this).source
}
- (NSInteger)style {
    env.objc.borrow::<Table>(this).style
}
- (id)cellForRowAtIndexPath:(id)path {
    let row: NSInteger = msg![env; path row];
    let section: NSInteger = msg![env; path section];
    env.objc
        .borrow::<Table>(this)
        .rows
        .iter()
        .find(|&&(_, s, r)| s == section && r == row)
        .map_or(nil, |a| a.0)
}
- (())setRowHeight:(f32)height {
    env.objc.borrow_mut::<Table>(this).height = height;
}
- (f32)rowHeight {
    let h = env.objc.borrow::<Table>(this).height;
    if h > 0. {
        h
    } else {
        44.
    }
}
- (())scrollToRowAtIndexPath:(id)path atScrollPosition:(NSInteger)pos animated:(bool)_animated {
    if env.objc.borrow::<Table>(this).rows.is_empty() {
        reload(env, this);
    }
    let cell: id = msg![env; this cellForRowAtIndexPath:path];
    if cell == nil {
        return;
    }
    let frame: CGRect = msg![env; cell frame];
    let bounds: CGRect = msg![env; this bounds];
    let size: CGSize = msg![env; this contentSize];
    let top = frame.origin.y;
    let bottom = top + frame.size.height - bounds.size.height;
    let offset = match pos {
        1 => top,
        2 => (top + bottom) / 2.,
        3 => bottom,
        _ => bounds.origin.y.max(bottom).min(top),
    };
    let point = CGPoint {
        x: 0.,
        y: offset.clamp(0., (size.height - bounds.size.height).max(0.)),
    };
    () = msg![env; this setContentOffset:point];
}
- (id)indexPathForRowAtPoint:(CGPoint)point {
    let rows = env.objc.borrow::<Table>(this).rows.clone();
    for (cell, section, row) in rows {
        if row < 0 {
            continue;
        }
        let frame: CGRect = msg![env; cell frame];
        if point.x >= frame.origin.x
            && point.x < frame.origin.x + frame.size.width
            && point.y >= frame.origin.y
            && point.y < frame.origin.y + frame.size.height
        {
            return msg_class![env; NSIndexPath indexPathForRow:row inSection:section];
        }
    }
    nil
}
- (id)indexPathForSelectedRow {
    if let Some((section, row)) = env.objc.borrow::<Table>(this).selected {
        msg_class![env; NSIndexPath indexPathForRow:row inSection:section]
    } else {
        nil
    }
}
- (())deselectRowAtIndexPath:(id)path animated:(bool)_animated {
    if path == nil {
        return;
    }
    let row: NSInteger = msg![env; path row];
    let section: NSInteger = msg![env; path section];
    let host = env.objc.borrow_mut::<Table>(this);
    if host.selected == Some((section, row)) {
        host.selected = None;
    }
}
- (())touchesBegan:(id)touches withEvent:(id)_event {
    let touch: id = msg![env; touches anyObject];
    let point: CGPoint = msg![env; touch locationInView:nil];
    env.objc.borrow_mut::<Table>(this).press = Some(point);
}
- (())touchesMoved:(id)touches withEvent:(id)event {
    let touch: id = msg![env; touches anyObject];
    let point: CGPoint = msg![env; touch locationInView:nil];
    let host = env.objc.borrow_mut::<Table>(this);
    if let Some(start) = host.press {
        if (point.x - start.x).hypot(point.y - start.y) < 7. {
            return;
        }
        host.press = None;
    }
    () = msg_super![env; this touchesMoved:touches withEvent:event];
}
- (())touchesEnded:(id)touches withEvent:(id)_event {
    if env.objc.borrow_mut::<Table>(this).press.take().is_none() {
        return;
    }
    let touch: id = msg![env; touches anyObject];
    let p: CGPoint = msg![env; touch locationInView:this];
    let mut path: id = msg![env; this indexPathForRowAtPoint:p];
    if path == nil {
        return;
    }
    let delegate: id = msg![env; this delegate];
    if responds(env, delegate, "tableView:willSelectRowAtIndexPath:") {
        path = msg![env; delegate tableView:this willSelectRowAtIndexPath:path];
        if path == nil {
            return;
        }
    }
    let section: NSInteger = msg![env; path section];
    let row: NSInteger = msg![env; path row];
    env.objc.borrow_mut::<Table>(this).selected = Some((section, row));
    if responds(env, delegate, "tableView:didSelectRowAtIndexPath:") {
        () = msg![env; delegate tableView:this didSelectRowAtIndexPath:path];
    }
}
- (id)dequeueReusableCellWithIdentifier:(id)_key {
    nil
}
- (())reloadData {
    reload(env, this);
}
@end
@implementation UITableViewCell: UIView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Cell>::default(), &mut env.mem)
}
- (id)initWithFrame:(CGRect)frame reuseIdentifier:(id)_key {
    let this: id = msg_super![env; this initWithFrame:frame];
    let white: id = msg_class![env; UIColor whiteColor];
    () = msg![env; this setBackgroundColor:white];
    this
}
- (id)initWithStyle:(NSInteger)_style reuseIdentifier:(id)key {
    let frame = rect(0., 0., 320., 44.);
    msg![env; this initWithFrame:frame reuseIdentifier:key]
}
- (id)imageView {
    let image = env.objc.borrow::<Cell>(this).image;
    if image != nil {
        return image;
    }
    let frame = rect(6., 4., 36., 36.);
    let image: id = msg_class![env; UIImageView alloc];
    let image: id = msg![env; image initWithFrame:frame];
    () = msg![env; this addSubview:image];
    release(env, image);
    env.objc.borrow_mut::<Cell>(this).image = image;
    image
}
- (())setImage:(id)value {
    let image: id = msg![env; this imageView];
    () = msg![env; image setImage:value];
}
- (id)contentView {
    this
}
- (id)textLabel {
    cell_label(env, this, false)
}
- (id)detailTextLabel {
    cell_label(env, this, true)
}
- (id)text {
    let label = cell_label(env, this, false);
    msg![env; label text]
}
- (())setText:(id)text {
    let label = cell_label(env, this, false);
    () = msg![env; label setText:text];
}
- (())setFont:(id)font {
    let label = cell_label(env, this, false);
    () = msg![env; label setFont:font];
}
- (())setTextColor:(id)color {
    let label = cell_label(env, this, false);
    () = msg![env; label setTextColor:color];
}
- (())setTextAlignment:(NSInteger)align {
    let label = cell_label(env, this, false);
    () = msg![env; label setTextAlignment:align];
}
- (())setSelectionStyle:(NSInteger)style {
    env.objc.borrow_mut::<Cell>(this).selection = style;
}
- (NSInteger)selectionStyle {
    env.objc.borrow::<Cell>(this).selection
}
- (())setAccessoryType:(NSInteger)kind {
    env.objc.borrow_mut::<Cell>(this).accessory = kind;
}
- (NSInteger)accessoryType {
    env.objc.borrow::<Cell>(this).accessory
}
- (())setAccessoryView:(id)view {
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Cell>(this).extra, view);
    if old == view {
        return;
    }
    if old != nil {
        () = msg![env; old removeFromSuperview];
    }
    if view != nil {
        () = msg![env; this addSubview:view];
    }
}
- (id)accessoryView {
    env.objc.borrow::<Cell>(this).extra
}
@end
@implementation UINavigationItem: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Item>::default(), &mut env.mem)
}
- (())setTitle:(id)value {
    retain(env, value);
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Item>(this).title, value);
    release(env, old);
}
- (id)title {
    env.objc.borrow::<Item>(this).title
}
- (id)rightBarButtonItem {
    env.objc.borrow::<Item>(this).right
}
- (id)leftBarButtonItem {
    env.objc.borrow::<Item>(this).left
}
- (())setRightBarButtonItem:(id)value {
    retain(env, value);
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Item>(this).right, value);
    release(env, old);
}
- (())setLeftBarButtonItem:(id)value {
    retain(env, value);
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Item>(this).left, value);
    release(env, old);
}
- (())dealloc {
    let Item { title, left, right } = *env.objc.borrow::<Item>(this);
    for obj in [title, left, right] {
        release(env, obj);
    }
    env.objc.dealloc_object(this, &mut env.mem);
}
@end

@implementation UIBarButtonItem: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Button>::default(), &mut env.mem)
}
- (id)initWithCoder:(id)coder {
    let key = get_static_str(env, "UIImage");
    let image: id = msg![env; coder decodeObjectForKey:key];
    let key = get_static_str(env, "UITitle");
    let title: id = msg![env; coder decodeObjectForKey:key];
    let key = get_static_str(env, "UIEnabled");
    let present: bool = msg![env; coder containsValueForKey:key];
    let enabled: bool = !present || msg![env; coder decodeBoolForKey:key];
    retain(env, image);
    retain(env, title);
    let b = env.objc.borrow_mut::<Button>(this);
    b.title = title;
    b.image = image;
    b.disabled = !enabled;
    this
}
- (())addTarget:(id)target action:(SEL)action forControlEvents:(u32)_mask {
    let b = env.objc.borrow_mut::<Button>(this);
    b.target = target;
    b.action = Some(action);
}
- (id)initWithBarButtonSystemItem:(NSInteger)kind target:(id)target action:(SEL)action {
    let title = get_static_str(
        env,
        match kind {
            0 => "Done",
            1 => "Cancel",
            2 => "Edit",
            3 => "Save",
            4 => "+",
            13 => "Refresh",
            14 => "Stop",
            _ => "...",
        },
    );
    msg![env; this initWithTitle:title style:0i32 target:target action:action]
}
- (id)initWithTitle:(id)title style:(NSInteger)_style target:(id)target action:(SEL)action {
    retain(env, title);
    *env.objc.borrow_mut::<Button>(this) = Button {
        image: nil,
        disabled: false,
        custom: nil,
        title,
        target,
        action: Some(action),
    };
    this
}
- (id)initWithCustomView:(id)view {
    retain(env, view);
    env.objc.borrow_mut::<Button>(this).custom = view;
    this
}
- (id)customView {
    env.objc.borrow::<Button>(this).custom
}
- (id)initWithImage:(id)_image style:(NSInteger)style target:(id)target action:(SEL)action {
    let title = get_static_str(env, "...");
    msg![env; this initWithTitle:title style:style target:target action:action]
}
- (id)title {
    env.objc.borrow::<Button>(this).title
}
- (())dealloc {
    let title = env.objc.borrow::<Button>(this).title;
    let custom = env.objc.borrow::<Button>(this).custom;
    let image = env.objc.borrow::<Button>(this).image;
    release(env, image);
    release(env, custom);
    release(env, title);
    env.objc.dealloc_object(this, &mut env.mem);
}
- (())setEnabled:(bool)value {
    env.objc.borrow_mut::<Button>(this).disabled = !value;
}
- (bool)isEnabled {
    !env.objc.borrow::<Button>(this).disabled
}
@end

@implementation UIToolbar: UIView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Toolbar>::default(), &mut env.mem)
}
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    let key = get_static_str(env, "UIItems");
    let items: id = msg![env; coder decodeObjectForKey:key];
    () = msg![env; this setItems:items];
    this
}
- (())awakeFromNib {
    () = msg![env; this layoutSubviews];
}
- (())setTintColor:(id)color {
    () = msg![env; this setBackgroundColor:color];
}
- (id)tintColor { msg![env; this backgroundColor] }
- (())setBarStyle:(NSInteger)style {
    let color: id = if style == 0 {
        msg_class![env; UIColor lightGrayColor]
    } else {
        msg_class![env; UIColor darkGrayColor]
    };
    () = msg![env; this setBackgroundColor:color];
}
- (())sizeToFit {
    let mut frame: CGRect = msg![env; this frame];
    frame.size.height = 44.;
    if frame.size.width <= 0. {
        frame.size.width = 320.;
    }
    () = msg![env; this setFrame:frame];
}
- (id)items {
    env.objc.borrow::<Toolbar>(this).items
}
- (())setItems:(id)items animated:(bool)_animated {
    () = msg![env; this setItems:items];
}
- (())setItems:(id)items {
    retain(env, items);
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Toolbar>(this).items, items);
    release(env, old);
    () = msg![env; this layoutSubviews];
}
- (())layoutSubviews {
    let toolbar = env.objc.borrow_mut::<Toolbar>(this);
    let old = std::mem::take(&mut toolbar.buttons);
    let items = toolbar.items;
    for b in old {
        () = msg![env; b removeFromSuperview];
    }
    if items == nil {
        return;
    }
    let count: u32 = msg![env; items count];
    let bounds: CGRect = msg![env; this bounds];
    let mut slots = Vec::new();
    for i in 0..count {
        let item: id = msg![env; items objectAtIndex:i];
        let b = env.objc.borrow::<Button>(item);
        if b.custom != nil || b.target != nil {
            slots.push(item);
        }
    }
    let w = bounds.size.width / slots.len().max(1) as f32;
    for (index, item) in slots.into_iter().enumerate() {
        let Button {
            title,
            target,
            action,
            disabled,
            image,
            custom,
        } = *env.objc.borrow::<Button>(item);
        if custom != nil {
            let mut frame: CGRect = msg![env; custom frame];
            frame.origin.x = w * (index as f32 + 0.5) - frame.size.width / 2.;
            frame.origin.y = (bounds.size.height - frame.size.height) / 2.;
            () = msg![env; custom setFrame:frame];
            () = msg![env; this addSubview:custom];
            env.objc.borrow_mut::<Toolbar>(this).buttons.push(custom);
            continue;
        }
        if target == nil {
            continue;
        }
        let Some(action) = action else { continue };
        let b: id = msg_class![env; UIButton buttonWithType:1i32];
        let frame = rect(w * index as f32 + 2., 5., (w - 4.).max(1.), 34.);
        () = msg![env; b setFrame:frame];
        let title = match action.as_str(&env.mem) {
            "goBack" => get_static_str(env, "<"),
            "goForward" => get_static_str(env, ">"),
            "reload" => get_static_str(env, "Reload"),
            _ => title,
        };
        if image != nil {
            () = msg![env; b setImage:image forState:0u32];
        } else {
            () = msg![env; b setTitle:title forState:0u32];
        }
        () = msg![env; b setEnabled:(!disabled)];
        () = msg![env; b addTarget:target action:action forControlEvents:64u32];
        () = msg![env; this addSubview:b];
        env.objc.borrow_mut::<Toolbar>(this).buttons.push(b);
    }
}
- (())dealloc {
    let items = env.objc.borrow::<Toolbar>(this).items;
    release(env, items);
    msg_super![env; this dealloc]
}
@end

@implementation UISearchBar: UIView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Search>::default(), &mut env.mem)
}
- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];
    let bg: id = msg_class![env; UIColor lightGrayColor];
    () = msg![env; this setBackgroundColor:bg];
    let field: id = msg_class![env; UITextField alloc];
    let field: id = msg![env; field initWithFrame:frame];
    () = msg![env; field setDelegate:this];
    let action = env
        .objc
        .register_host_selector("_touchHLE_searchChanged:".to_owned(), &mut env.mem);
    () = msg![env; field addTarget:this action:action forControlEvents:(1u32<<17)];
    let cancel: id = msg_class![env; UIButton buttonWithType:1i32];
    let title = get_static_str(env, "Cancel");
    () = msg![env; cancel setTitle:title forState:0u32];
    let action = env
        .objc
        .register_host_selector("_touchHLE_cancelSearch:".to_owned(), &mut env.mem);
    () = msg![env; cancel addTarget:this action:action forControlEvents:64u32];
    () = msg![env; cancel setHidden:true];
    () = msg![env; this addSubview:cancel];
    env.objc.borrow_mut::<Search>(this).cancel = cancel;
    let white: id = msg_class![env; UIColor whiteColor];
    () = msg![env; field setBackgroundColor:white];
    () = msg![env; this addSubview:field];
    env.objc.borrow_mut::<Search>(this).field = field;
    release(env, field);
    () = msg![env; this layoutSubviews];
    this
}
- (())sizeToFit {
    let mut frame: CGRect = msg![env; this frame];
    frame.size.height = 44.;
    if frame.size.width <= 0. {
        frame.size.width = 320.;
    }
    () = msg![env; this setFrame:frame];
    () = msg![env; this layoutSubviews];
}
- (())layoutSubviews {
    let bounds: CGRect = msg![env; this bounds];
    let field = env.objc.borrow::<Search>(this).field;
    let cancel = env.objc.borrow::<Search>(this).cancel;
    if cancel == nil {
        return;
    }
    let hidden: bool = msg![env; cancel isHidden];
    let frame = rect(bounds.size.width - 74., 5., 70., 34.);
    () = msg![env; cancel setFrame:frame];
    let width = if hidden {
        bounds.size.width - 12.
    } else {
        bounds.size.width - 84.
    };
    let frame = rect(6., 5., width.max(1.), 34.);
    () = msg![env; field setFrame:frame];
    () = msg![env; field layoutSubviews];
}
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Search>(this).delegate = value;
}
- (id)delegate {
    env.objc.borrow::<Search>(this).delegate
}
- (id)text {
    let field = env.objc.borrow::<Search>(this).field;
    msg![env; field text]
}
- (())setText:(id)value {
    let field = env.objc.borrow::<Search>(this).field;
    () = msg![env; field setText:value];
}
- (())setPlaceholder:(id)value {
    let field = env.objc.borrow::<Search>(this).field;
    () = msg![env; field setPlaceholder:value];
}
- (())setAutocapitalizationType:(NSInteger)value {
    let field = env.objc.borrow::<Search>(this).field;
    () = msg![env; field setAutocapitalizationType:value];
}
- (())setAutocorrectionType:(NSInteger)value {
    let field = env.objc.borrow::<Search>(this).field;
    () = msg![env; field setAutocorrectionType:value];
}
- (())setShowsCancelButton:(bool)value {
    let button = env.objc.borrow::<Search>(this).cancel;
    () = msg![env; button setHidden:(!value)];
    () = msg![env; this layoutSubviews];
}
- (())textFieldDidBeginEditing:(id)_field {
    let d = env.objc.borrow::<Search>(this).delegate;
    if responds(env, d, "searchBarTextDidBeginEditing:") {
        () = msg![env; d searchBarTextDidBeginEditing:this];
    }
}
- (())textFieldDidEndEditing:(id)_field {
    let d = env.objc.borrow::<Search>(this).delegate;
    if responds(env, d, "searchBarTextDidEndEditing:") {
        () = msg![env; d searchBarTextDidEndEditing:this];
    }
}
- (bool)textFieldShouldReturn:(id)_field {
    let d = env.objc.borrow::<Search>(this).delegate;
    if responds(env, d, "searchBarSearchButtonClicked:") {
        () = msg![env; d searchBarSearchButtonClicked:this];
    }
    true
}
- (())_touchHLE_searchChanged:(id)field {
    let d = env.objc.borrow::<Search>(this).delegate;
    if responds(env, d, "searchBar:textDidChange:") {
        let text: id = msg![env; field text];
        () = msg![env; d searchBar:this textDidChange:text];
    }
}
- (())_touchHLE_cancelSearch:(id)_sender {
    let d = env.objc.borrow::<Search>(this).delegate;
    if responds(env, d, "searchBarCancelButtonClicked:") {
        () = msg![env; d searchBarCancelButtonClicked:this];
    }
}
- (bool)resignFirstResponder {
    let field = env.objc.borrow::<Search>(this).field;
    msg![env; field resignFirstResponder]
}
@end

};

/// Embed the table below the controller's navigation controls.
pub(super) fn show_bar(
    env: &mut Environment,
    nav: id,
    owner: id,
    parent: id,
    view: id,
    back: bool,
) -> id {
    let bounds: CGRect = msg![env; parent bounds];
    let w = bounds.size.width;
    let previous: CGRect = msg![env; view bounds];
    let frame = rect(0., 44., w, bounds.size.height - 44.);
    () = msg![env; view setFrame:frame];
    // Account for the bar when a controller laid out its children at full height.
    let delta = frame.size.height - previous.size.height;
    if delta != 0. && !responds(env, view, "cellForRowAtIndexPath:") {
        let children: id = msg![env; view subviews];
        let count: u32 = msg![env; children count];
        for i in 0..count {
            let child: id = msg![env; children objectAtIndex:i];
            let mask: u32 = msg![env; child autoresizingMask];
            let mut f: CGRect = msg![env; child frame];
            match mask & 0x38 {
                8 => f.origin.y += delta,
                16 => f.size.height = (f.size.height + delta).max(0.),
                _ => continue,
            }
            () = msg![env; child setFrame:f];
            () = msg![env; child layoutIfNeeded];
        }
    }
    let frame = rect(0., 0., w, 44.);
    let bar: id = msg_class![env; UIView alloc];
    let bar: id = msg![env; bar initWithFrame:frame];
    let color: id = msg_class![env; UIColor darkGrayColor];
    () = msg![env; bar setBackgroundColor:color];
    let item: id = msg![env; owner navigationItem];
    let title: id = msg![env; item title];
    let inset = if back { 72. } else { 110. };
    let l = label(env, bar, rect(inset, 0., (w - inset * 2.).max(1.), 44.));
    () = msg![env; l setTextAlignment:1i32];
    () = msg![env; l setAdjustsFontSizeToFitWidth:true];
    let white: id = msg_class![env; UIColor whiteColor];
    () = msg![env; l setTextColor:white];
    if title != nil {
        () = msg![env; l setText:title];
    }
    let left: id = msg![env; item leftBarButtonItem];
    let right: id = msg![env; item rightBarButtonItem];
    for (index, button) in [left, right].into_iter().enumerate() {
        let (title, target, action) = if button != nil {
            let Button {
                title,
                target,
                action,
                ..
            } = *env.objc.borrow::<Button>(button);
            let Some(action) = action else { continue };
            (title, target, action)
        } else if index == 0 && back {
            let sel = env
                .objc
                .register_host_selector("_touchHLE_back:".to_string(), &mut env.mem);
            (get_static_str(env, "Back"), nav, sel)
        } else {
            continue;
        };
        let b: id = msg_class![env; UIButton buttonWithType:1i32];
        let frame = rect(
            if index == 0 { 3. } else { w - inset + 1. },
            5.,
            inset - 4.,
            34.,
        );
        () = msg![env; b setFrame:frame];
        () = msg![env; b setTitle:title forState:0u32];
        () = msg![env; b addTarget:target action:action forControlEvents:64u32];
        () = msg![env; bar addSubview:b];
    }
    () = msg![env; parent addSubview:bar];
    release(env, bar);
    bar
}
