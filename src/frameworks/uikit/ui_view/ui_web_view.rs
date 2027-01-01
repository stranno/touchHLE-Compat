/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UIWebView`.
use crate::frameworks::core_graphics::{CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::{
    ns_string::{from_rust_string, to_rust_string},
    ns_url::try_local_guest_path,
};
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes, release,
    retain, ClassExports, NSZonePtr,
};
use crate::Environment;

#[derive(Default)]
struct Web {
    superclass: super::UIViewHostObject,
    delegate: id,
    history: Vec<id>,
    index: usize,
    links: Vec<String>,
    reader: id,
    title: id,
}
impl_HostObject_with_superclass!(Web);

fn render(env: &mut Environment, view: id, html: &str) {
    let frame: CGRect = msg![env; view bounds];
    let reader: id = msg_class![env; UIScrollView alloc];
    let reader: id = msg![env; reader initWithFrame:frame];
    let white: id = msg_class![env; UIColor whiteColor];
    () = msg![env; reader setBackgroundColor:white];
    let old = std::mem::replace(&mut env.objc.borrow_mut::<Web>(view).reader, reader);
    if old != nil {
        () = msg![env; old removeFromSuperview];
    }
    () = msg![env; view addSubview:reader];
    release(env, reader);
    let width = (frame.size.width - 20.).max(1.);
    let mut y = 8.;
    env.objc.borrow_mut::<Web>(view).links.clear();
    for (heading, contents, link) in blocks(html) {
        if let Some(file) = link {
            let web = env.objc.borrow_mut::<Web>(view);
            let tag = web.links.len() as i32;
            web.links.push(file);
            let button: id = msg_class![env; UIButton buttonWithType:1i32];
            let row = CGRect {
                origin: CGPoint { x: 10., y },
                size: CGSize { width, height: 38. },
            };
            () = msg![env; button setFrame:row];
            let text = from_rust_string(env, contents);
            () = msg![env; button setTitle:text forState:0u32];
            release(env, text);
            () = msg![env; button setTag:tag];
            let action = env
                .objc
                .register_host_selector("_touchHLE_followLink:".to_owned(), &mut env.mem);
            () = msg![env; button addTarget:view action:action forControlEvents:64u32];
            () = msg![env; reader addSubview:button];
            y += 43.;
            continue;
        }
        let font: id = if heading {
            msg_class![env; UIFont boldSystemFontOfSize:18.0f32]
        } else {
            msg_class![env; UIFont systemFontOfSize:15.0f32]
        };
        let text = from_rust_string(env, contents);
        let limit = CGSize {
            width,
            height: 8192.,
        };
        let size: CGSize = msg![env; text sizeWithFont:font constrainedToSize:limit];
        let h = size.height.ceil().min(8192.) + 2.;
        let row = CGRect {
            origin: CGPoint { x: 10., y },
            size: CGSize { width, height: h },
        };
        let label: id = msg_class![env; UILabel alloc];
        let label: id = msg![env; label initWithFrame:row];
        () = msg![env; label setFont:font];
        () = msg![env; label setNumberOfLines:0i32];
        () = msg![env; label setLineBreakMode:0i32];
        () = msg![env; label setText:text];
        () = msg![env; label setUserInteractionEnabled:false];
        () = msg![env; reader addSubview:label];
        release(env, label);
        release(env, text);
        y += h + 8.;
    }
    let size = CGSize {
        width: frame.size.width,
        height: y,
    };
    () = msg![env; reader setContentSize:size];
}
pub const CLASSES: ClassExports = objc_classes! {
(env,this,_cmd);
@implementation UIWebView: UIView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Web>::default(), &mut env.mem)
}
- (())dealloc {
    let web = env.objc.borrow::<Web>(this);
    let title = web.title;
    let history = std::mem::take(&mut env.objc.borrow_mut::<Web>(this).history);
    for req in history {
        release(env, req);
    }
    release(env, title);
    msg_super![env; this dealloc]
}
- (())layoutSubviews {
    let reader = env.objc.borrow::<Web>(this).reader;
    if reader != nil {
        let frame: CGRect = msg![env; this bounds];
        () = msg![env; reader setFrame:frame];
    }
}
- (())setScalesPageToFit:(bool)_scales {}
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Web>(this).delegate = value;
}
- (id)delegate {
    env.objc.borrow::<Web>(this).delegate
}
- (id)request {
    {
        let w = env.objc.borrow::<Web>(this);
        w.history.get(w.index).copied().unwrap_or(nil)
    }
}
- (bool)canGoBack {
    env.objc.borrow::<Web>(this).index > 0
}
- (bool)canGoForward {
    let web = env.objc.borrow::<Web>(this);
    web.index + 1 < web.history.len()
}
- (())goBack {
    navigate(env, this, -1);
}
- (())goForward {
    navigate(env, this, 1);
}
- (())reload {
    navigate(env, this, 0);
}
- (())_touchHLE_followLink:(id)button {
    let tag: i32 = msg![env; button tag];
    let web = env.objc.borrow::<Web>(this);
    let Some(file) = web.links.get(tag as usize).cloned() else {
        return;
    };
    let req = web.history[web.index];
    let url: id = msg![env; req URL];
    let Some(path) = try_local_guest_path(env, url) else {
        return;
    };
    let Some(dir) = path.parent() else { return };
    let path = from_rust_string(env, dir.join(file).as_str().to_owned());
    let url: id = msg_class![env; NSURL fileURLWithPath:path];
    release(env, path);
    let request: id = msg_class![env; NSURLRequest requestWithURL:url];
    () = msg![env; this loadRequest:request];
}

- (bool)isLoading {
    false
}
- (())stopLoading {}
- (id)stringByEvaluatingJavaScriptFromString:(id)script {
    if script != nil && to_rust_string(env, script) == "document.title" {
        env.objc.borrow::<Web>(this).title
    } else {
        nil
    }
}
- (())loadRequest:(id)request {
    if request == nil {
        return;
    }
    display(env, this, request, true);
}
@end
};

fn navigate(env: &mut Environment, view: id, delta: isize) {
    let web = env.objc.borrow_mut::<Web>(view);
    let Some(index) = web.index.checked_add_signed(delta) else {
        return;
    };
    let Some(&request) = web.history.get(index) else {
        return;
    };
    web.index = index;
    display(env, view, request, false);
}

fn display(env: &mut Environment, this: id, request: id, push: bool) {
    let url: id = msg![env; request URL];
    let Some(path) = try_local_guest_path(env, url) else {
        log!("Unsupported remote UIWebView request");
        return;
    };
    log_dbg!("Opening local document {:?}", path);
    let Ok(bytes) = env.fs.read(path) else { return };
    let Ok(html) = std::str::from_utf8(&bytes) else {
        return;
    };
    let title = html
        .split_once("<title>")
        .and_then(|(_, s)| s.split_once("</title>"))
        .map(|(s, _)| from_rust_string(env, s.to_owned()))
        .unwrap_or(nil);
    let web = env.objc.borrow_mut::<Web>(this);
    let delegate = web.delegate;
    let mut old = Vec::new();
    if push {
        old.extend(web.history.drain((web.index + 1).min(web.history.len())..));
        web.history.push(request);
        web.index = web.history.len() - 1;
    }
    let old_title = std::mem::replace(&mut web.title, title);
    if push {
        retain(env, request);
    }
    for item in old {
        release(env, item);
    }
    release(env, old_title);
    if delegate != nil
        && env
            .objc
            .object_has_method_named(&env.mem, delegate, "webViewDidStartLoad:")
    {
        () = msg![env; delegate webViewDidStartLoad:this];
    }
    render(env, this, html);
    if delegate != nil
        && env
            .objc
            .object_has_method_named(&env.mem, delegate, "webViewDidFinishLoad:")
    {
        () = msg![env; delegate webViewDidFinishLoad:this];
    }
}
// A small reader for bundled help pages. Preserve block
// boundaries without executing scripts or loading linked resources.
fn blocks(html: &str) -> Vec<(bool, String, Option<String>)> {
    let mut result = Vec::new();
    let mut text = html.split('<').next().unwrap_or("").to_owned();
    let mut link = None;
    let mut heading = false;
    let mut skip = None;
    for part in html.split('<').skip(1).chain(std::iter::once("/body>")) {
        let Some((tag, content)) = part.split_once('>') else {
            continue;
        };
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if let Some(end) = skip {
            if name != end {
                continue;
            }
            skip = None;
        }
        match name.as_str() {
            "a" => {
                // Only sibling HTML files in the same guest directory.
                link = tag
                    .split_once("href=\"")
                    .and_then(|(_, v)| v.split_once('"'))
                    .map(|(file, _)| file)
                    .filter(|file| {
                        (file.ends_with(".htm") || file.ends_with(".html"))
                            && file
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                    })
                    .map(str::to_owned);
            }
            "head" => {
                skip = Some("/head");
                continue;
            }
            "script" => {
                skip = Some("/script");
                continue;
            }
            "style" => {
                skip = Some("/style");
                continue;
            }
            "p" | "/p" | "br" | "/br" | "li" | "/li" | "h1" | "h2" | "h3" | "/h1" | "/h2"
            | "/h3" | "div" | "/div" | "/body" => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");

                if !line.is_empty() && line != "•" {
                    result.push((heading, line, link.take()));
                }
                text.clear();
                heading = matches!(name.as_str(), "h1" | "h2" | "h3");
                if name == "li" {
                    text.push_str("• ");
                }
            }
            _ => {}
        }
        text.push_str(
            &content
                .replace("&nbsp;", " ")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&"),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::blocks;

    #[test]
    fn bundled_help_keeps_text_and_local_links() {
        let doc = r#"<head><title>Hidden</title></head><body>
        <h2><a href="Game_Controls.htm">Controls</a></h2>
        <p>Drag <b>one</b> finger &amp; tap.</p><script>hidden</script></body>"#;
        assert_eq!(
            blocks(doc),
            vec![
                (true, "Controls".into(), Some("Game_Controls.htm".into())),
                (false, "Drag one finger & tap.".into(), None)
            ]
        );
    }

    #[test]
    fn only_sibling_documents_are_navigable() {
        for href in [
            "../secret.htm",
            "/absolute.htm",
            "https://example.org/a.htm",
            "file:/a.htm",
            "other.txt",
        ] {
            let html = format!(r#"<p><a href="{href}">Details</a></p>"#);
            assert_eq!(blocks(&html), vec![(false, "Details".into(), None)]);
        }
    }
}
