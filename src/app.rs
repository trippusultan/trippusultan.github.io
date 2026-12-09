//! Browser side. The page is complete without this; it adds fresh data,
//! filtering, picking on the tree, the moving light, entrances and the glide.

use crate::{
    day, ease, esc, glide_target, parse_commits, parse_prs, safe_url, tally, tree, Activity, State,
    COMMITS_URL, PRS_URL, VIEW,
};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{
    AddEventListenerOptions, Document, Element, Event, HtmlElement,
    IntersectionObserver, IntersectionObserverEntry, KeyboardEvent, MouseEvent, PointerEvent,
    Response, ScrollBehavior, ScrollToOptions, SvgElement, WheelEvent, Window,
};

const CACHE_KEY: &str = "folio.activity.v1";
/// Reuse a fetch this recent: unauthenticated search allows ten a minute.
const CACHE_SECONDS: f64 = 180.0;
const REFRESH_MILLIS: i32 = 300_000;
const GLIDE_MILLIS: f64 = 850.0;
/// A wheel silent this long has finished its gesture.
const QUIET_MILLIS: f64 = 180.0;
/// A notch of a mouse wheel is well above this; a trackpad's tail is below.
const PUSH_PIXELS: f64 = 50.0;
/// The tree steps through contributions by itself at this pace,
const TOUR_MILLIS: i32 = 3200;
/// once the visitor has left it alone this long.
const IDLE_SECONDS: f64 = 9.0;
/// How many steps the tour takes before it stops for good.
const TOUR_STEPS: u32 = 8;

#[derive(Serialize, Deserialize, Clone)]
struct Snapshot {
    at: f64,
    activity: Activity,
}

struct Page {
    live: Option<Snapshot>,
    /// What is on screen, so a refresh with no news does not redraw.
    drawn: String,
    /// Link of the body picked out on the tree.
    picked: String,
    /// When the visitor last used the tree.
    touched: f64,
    /// Steps the idle tour has taken by itself.
    toured: u32,
    /// The last press was a finger or pen, not a mouse.
    finger: bool,
}

thread_local! {
    static PAGE: RefCell<Page> = const {
        RefCell::new(Page { live: None, drawn: String::new(), picked: String::new(), touched: 0.0, toured: 0, finger: false })
    };
}

fn window() -> Window {
    web_sys::window().expect("no window")
}

fn document() -> Document {
    window().document().expect("no document")
}

fn by_id(id: &str) -> Option<Element> {
    document().get_element_by_id(id)
}

fn all(selector: &str) -> Vec<Element> {
    let Ok(list) = document().query_selector_all(selector) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i)?.dyn_into().ok())
        .collect()
}

fn listen(target: &web_sys::EventTarget, kind: &str, handler: impl FnMut(Event) + 'static) {
    let closure = Closure::<dyn FnMut(Event)>::new(handler);
    let _ = target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
    closure.forget(); // lives as long as the page
}

fn closest(event: &Event, selector: &str) -> Option<Element> {
    let target: Element = event.target()?.dyn_into().ok()?;
    target.closest(selector).ok()?
}

fn class(el: &Element, name: &str, on: bool) {
    let _ = el.class_list().toggle_with_force(name, on);
}

fn now_seconds() -> f64 {
    js_sys::Date::now() / 1000.0
}

fn reduced_motion() -> bool {
    window()
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .is_some_and(|m| m.matches())
}

#[wasm_bindgen(start)]
pub fn start() {
    reveal();
    light();
    activity();
    sections();
    if let Some(root) = document().document_element() {
        class(&root, "ready", true);
    }
}

thread_local! {
    /// Frames from any glide but this one stop.
    static GLIDE: Cell<u32> = const { Cell::new(0) };
    static GLIDING: Cell<bool> = const { Cell::new(false) };
}

fn stop_glide() {
    GLIDE.set(GLIDE.get().wrapping_add(1));
    GLIDING.set(false);
}

fn frame(id: u32, from: f64, to: f64, started: Option<f64>) {
    let next = Closure::once_into_js(move |now: f64| {
        if GLIDE.get() != id {
            return;
        }
        let started = started.unwrap_or(now);
        let t = ((now - started) / GLIDE_MILLIS).min(1.0);
        let options = ScrollToOptions::new();
        options.set_top(from + (to - from) * ease(t));
        // The stylesheet's smooth scrolling would fight each step.
        options.set_behavior(ScrollBehavior::Instant);
        window().scroll_to_with_scroll_to_options(&options);
        if t < 1.0 {
            frame(id, from, to, Some(started));
        } else {
            GLIDING.set(false);
        }
    });
    let _ = window().request_animation_frame(next.unchecked_ref());
}

/// Scroll positions that show each matching element from its top.
fn tops(selector: &str, y: f64) -> Vec<f64> {
    all(selector)
        .iter()
        .map(|el| el.get_bounding_client_rect().top() + y)
        .collect()
}

/// Where this wheel event should take the page.
fn destination(down: bool) -> Option<(f64, f64)> {
    let y = window().scroll_y().ok()?;
    let view = window().inner_height().ok()?.as_f64()?;
    let screens = tops("main > section", y);
    let end = f64::from(document().document_element()?.scroll_height()) - view;
    let to = glide_target(&screens, y, view, down).clamp(0.0, end.max(0.0));
    ((to - y).abs() > 2.0).then_some((y, to))
}

/// Every wheel scroll glides to the next screen. Touch, keys and reduced motion
/// are left alone.
fn sections() {
    let mut held = false;
    let mut last = 0.0;
    let mut last_size = 0.0;
    let wheel = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some(wheel) = event.dyn_ref::<WheelEvent>() else {
            return;
        };
        // Zooming and sideways scrolling are left alone.
        if wheel.ctrl_key() || wheel.delta_y().abs() <= wheel.delta_x().abs() || reduced_motion() {
            return;
        }
        let now = event.time_stamp();
        let size = wheel.delta_y().abs();
        // A trackpad coasting to a stop sends ever smaller steps. A wheel still
        // being turned does not, and may glide again as soon as one lands.
        let pushing = size >= PUSH_PIXELS && size >= last_size;
        last_size = size;
        // One gesture, one glide: swallow its tail until the wheel goes quiet.
        if GLIDING.get() || (held && !pushing && now - last < QUIET_MILLIS) {
            last = now;
            event.prevent_default();
            return;
        }
        held = false;
        // A gesture the browser is already scrolling cannot be taken over.
        if !event.cancelable() {
            return;
        }
        let Some((from, to)) = destination(wheel.delta_y() > 0.0) else {
            return;
        };
        event.prevent_default();
        held = true;
        last = now;
        stop_glide();
        GLIDING.set(true);
        frame(GLIDE.get(), from, to, None);
    });
    // Window wheel listeners are passive unless asked otherwise.
    let options = AddEventListenerOptions::new();
    options.set_passive(false);
    let _ = window().add_event_listener_with_callback_and_add_event_listener_options(
        "wheel",
        wheel.as_ref().unchecked_ref(),
        &options,
    );
    wheel.forget();
    // Anything else the visitor does takes the page back at once.
    for kind in ["pointerdown", "keydown", "touchstart"] {
        listen(&window(), kind, |_| stop_glide());
    }
}

/// Elements marked `data-reveal` rise into place when first seen. They are
/// only hidden once this code is running, so a failure never hides content.
fn reveal() {
    if reduced_motion() {
        return;
    }
    let callback = Closure::<dyn FnMut(js_sys::Array, IntersectionObserver)>::new(
        |entries: js_sys::Array, observer: IntersectionObserver| {
            for entry in entries.iter() {
                let entry: IntersectionObserverEntry = entry.unchecked_into();
                let el = entry.target();
                // Also reveal anything already scrolled past (jump links).
                if entry.is_intersecting() || entry.bounding_client_rect().bottom() < 0.0 {
                    class(&el, "in", true);
                    observer.unobserve(&el);
                }
            }
        },
    );
    let Ok(observer) = IntersectionObserver::new(callback.as_ref().unchecked_ref()) else {
        return;
    };
    callback.forget();
    for (i, el) in all("[data-reveal]").iter().enumerate() {
        if let Some(h) = el.dyn_ref::<HtmlElement>() {
            let _ = h
                .style()
                .set_property("--delay", &format!("{}ms", (i % 5) * 70));
        }
        class(el, "wait", true);
        observer.observe(el);
    }
}

/// The hard edge of light on the portrait follows the pointer or finger.
fn light() {
    let Some(portrait) = all(".portrait").into_iter().next() else {
        return;
    };
    let Ok(portrait) = portrait.dyn_into::<HtmlElement>() else {
        return;
    };
    let hero = all(".hero").into_iter().next();
    let Some(hero) = hero else { return };
    for kind in ["pointermove", "pointerdown"] {
        let portrait = portrait.clone();
        listen(&hero, kind, move |event| {
            let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
                return;
            };
            let rect = portrait.get_bounding_client_rect();
            if rect.width() <= 0.0 {
                return;
            }
            let x = ((f64::from(pointer.client_x()) - rect.left()) / rect.width()).clamp(0.05, 1.0);
            class(&portrait, "held", true);
            let _ = portrait
                .style()
                .set_property("--cut", &format!("{:.1}%", x * 100.0));
        });
    }
}

fn read_cache() -> Option<Snapshot> {
    let storage = window().local_storage().ok()??;
    serde_json::from_str(&storage.get_item(CACHE_KEY).ok()??).ok()
}

fn write_cache(snapshot: &Snapshot) {
    let Ok(Some(storage)) = window().local_storage() else {
        return;
    };
    if let Ok(json) = serde_json::to_string(snapshot) {
        // A full or blocked store only costs an extra request next time.
        let _ = storage.set_item(CACHE_KEY, &json);
    }
}

async fn get(url: &str) -> Result<String, u16> {
    let response = JsFuture::from(window().fetch_with_str(url))
        .await
        .map_err(|_| 0u16)?;
    let response: Response = response.dyn_into().map_err(|_| 0u16)?;
    if !response.ok() {
        return Err(response.status());
    }
    let body = JsFuture::from(response.text().map_err(|_| 0u16)?)
        .await
        .map_err(|_| 0u16)?;
    body.as_string().ok_or(0)
}

async fn fetch_activity() -> Result<Activity, u16> {
    let (prs, pr_total) = parse_prs(&get(PRS_URL).await?).ok_or(0u16)?;
    let commits = parse_commits(&get(COMMITS_URL).await?).ok_or(0u16)?;
    Ok(Activity {
        prs,
        pr_total,
        commits,
    })
}

fn set_state(state: &str, message: &str) {
    if let Some(section) = by_id("activity") {
        let _ = section.set_attribute("data-state", state);
    }
    if let Some(status) = by_id("status") {
        status.set_text_content(Some(message));
    }
}

/// The bodies the filter lets through, newest first.
fn bodies() -> Vec<Element> {
    let show = by_id("tree")
        .and_then(|t| t.get_attribute("data-show"))
        .unwrap_or_default();
    let mut list: Vec<Element> = all("#bodies .body")
        .into_iter()
        .filter(|b| show == "all" || b.class_list().contains(&show))
        .collect();
    list.sort_by_key(|b| attr(b, "data-i").parse::<u32>().unwrap_or(0));
    list
}

fn attr(el: &Element, name: &str) -> String {
    el.get_attribute(name).unwrap_or_default()
}

/// Rings one body and writes what it is. `spoken` is false for the idle tour,
/// which must not talk over a screen reader.
fn pick(body: Option<&Element>, spoken: bool) {
    let (Some(mark), Some(readout)) = (by_id("pick"), by_id("readout")) else {
        return;
    };
    let Some(body) = body else {
        let _ = mark.set_attribute("r", "0");
        readout.set_inner_html("<p class=\"readout-meta\">Nothing of this kind yet.</p>");
        return;
    };
    let size: f64 = attr(body, "data-r").parse().unwrap_or(0.0);
    let _ = mark.set_attribute("r", &format!("{:.1}", size + 5.0));
    if let Some(mark) = mark.dyn_ref::<SvgElement>() {
        let place = format!(
            "translate({}px, {}px)",
            attr(body, "data-x"),
            attr(body, "data-y")
        );
        let _ = mark.style().set_property("transform", &place);
    }
    let url = attr(body, "href");
    PAGE.with_borrow_mut(|p| p.picked.clone_from(&url));
    let _ = readout.set_attribute("aria-live", if spoken { "polite" } else { "off" });
    readout.set_inner_html(&format!(
        "<a class=\"readout-title\" href=\"{}\" rel=\"noopener\">{}</a>\
         <p class=\"readout-meta\"><b>{} {}</b> {}</p>",
        esc(safe_url(&url)),
        esc(&attr(body, "data-title")),
        esc(&attr(body, "data-verb")),
        esc(&attr(body, "data-when")),
        esc(&attr(body, "data-repo")),
    ));
}

/// Where the picked body is in the list, and the list.
fn place() -> (Option<usize>, Vec<Element>) {
    let list = bodies();
    let picked = PAGE.with_borrow(|p| p.picked.clone());
    let at = list.iter().position(|b| attr(b, "href") == picked);
    (at, list)
}

/// Moves `by` contributions toward the older end, going round.
fn step(by: isize, spoken: bool) {
    let (at, list) = place();
    if list.is_empty() {
        return pick(None, spoken);
    }
    let len = list.len() as isize;
    let next = at.map_or(0, |i| (i as isize + by).rem_euclid(len));
    pick(list.get(next as usize), spoken);
}

/// Keeps the same body picked, or falls back to the newest.
fn repick() {
    let (at, list) = place();
    pick(list.get(at.unwrap_or(0)), false);
}

/// The body nearest a point on screen, within `reach` pixels of it.
fn nearest(event: &MouseEvent, reach: f64) -> Option<Element> {
    let svg = document().query_selector("#tree svg").ok()??;
    let rect = svg.get_bounding_client_rect();
    if rect.width() <= 0.0 {
        return None;
    }
    let scale = VIEW.0 / rect.width();
    let x = (f64::from(event.client_x()) - rect.left()) * scale;
    let y = (f64::from(event.client_y()) - rect.top()) * scale;
    let far = |b: &Element| {
        let at = |name| attr(b, name).parse::<f64>().unwrap_or(f64::MAX);
        (at("data-x") - x).hypot(at("data-y") - y)
    };
    bodies()
        .into_iter()
        .map(|b| (far(&b), b))
        .filter(|(d, _)| *d <= reach * scale)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, b)| b)
}

fn used() {
    PAGE.with_borrow_mut(|p| p.touched = now_seconds());
}

/// Puts a fetched or cached copy on the tree.
fn adopt(snapshot: Snapshot) {
    PAGE.with_borrow_mut(|p| p.live = Some(snapshot));
    draw();
}

fn draw() {
    let changed = PAGE.with_borrow_mut(|page| {
        let Some(snapshot) = &page.live else {
            return false;
        };
        let drawn = tree(&snapshot.activity);
        if drawn.bodies == page.drawn {
            return false;
        }
        page.drawn.clone_from(&drawn.bodies);
        if let Some(el) = by_id("bodies") {
            el.set_inner_html(&drawn.bodies);
        }
        if let Some(el) = by_id("labels") {
            el.set_inner_html(&drawn.labels);
        }
        if let Some(el) = by_id("tally") {
            el.set_text_content(Some(&tally(&snapshot.activity)));
        }
        let total: usize = drawn.counts.iter().sum();
        let count = |name: &str, n: usize| {
            let selector = format!("#filters [data-filter=\"{name}\"] b");
            for el in all(&selector) {
                el.set_text_content(Some(&n.to_string()));
            }
        };
        count("all", total);
        for (state, n) in State::ALL.iter().zip(drawn.counts) {
            count(state.name(), n);
        }
        true
    });
    if changed {
        repick();
    }
}

async fn refresh() {
    let cached = read_cache().filter(|s| now_seconds() - s.at < CACHE_SECONDS);
    let result = match cached {
        Some(snapshot) => Ok(snapshot),
        None => fetch_activity().await.map(|activity| {
            let snapshot = Snapshot {
                at: now_seconds(),
                activity,
            };
            write_cache(&snapshot);
            snapshot
        }),
    };
    match result {
        Ok(snapshot) => {
            let newest = snapshot.at;
            adopt(snapshot);
            let ago = ((now_seconds() - newest) / 60.0).floor() as i64;
            let when = if ago < 1 {
                "just now".to_owned()
            } else {
                format!("{ago} min ago")
            };
            set_state("live", &format!("Live from GitHub, checked {when}."));
        }
        Err(code) => {
            // An older copy from this browser still beats the one built into the page.
            if PAGE.with_borrow(|s| s.live.is_none()) {
                if let Some(old) = read_cache() {
                    adopt(old);
                }
            }
            // Keep whatever is on screen and say how old it is.
            let kept = PAGE.with_borrow(|s| s.live.as_ref().map(|s| day(s.at as i64)));
            let why = if code == 403 || code == 429 {
                "GitHub is rate limiting this network"
            } else {
                "GitHub did not answer"
            };
            let from = match kept {
                Some(d) => format!("showing the copy from {d}"),
                None => "showing the saved copy".to_owned(),
            };
            set_state("saved", &format!("{why}, so {from}."));
        }
    }
}

fn press(event: &Event) {
    if let Some(button) = closest(event, "[data-filter]") {
        let name = attr(&button, "data-filter");
        if let Some(stage) = by_id("tree") {
            let _ = stage.set_attribute("data-show", &name);
        }
        for other in all("#filters button") {
            let pressed = attr(&other, "data-filter") == name;
            let _ = other.set_attribute("aria-pressed", if pressed { "true" } else { "false" });
        }
        used();
        repick();
    } else if let Some(button) = closest(event, "[data-step]") {
        used();
        step(attr(&button, "data-step").parse().unwrap_or(1), true);
    }
}

/// Pointing, tapping and the arrow keys all pick a body out of the tree.
fn explore(stage: &Element) {
    listen(stage, "pointerdown", |event| {
        if let Some(pointer) = event.dyn_ref::<PointerEvent>() {
            let finger = pointer.pointer_type() != "mouse";
            PAGE.with_borrow_mut(|p| p.finger = finger);
        }
        used();
    });
    listen(stage, "pointermove", |event| {
        let Some(pointer) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        if pointer.pointer_type() == "mouse" {
            used();
            if let Some(body) = nearest(pointer, 18.0) {
                if attr(&body, "href") != PAGE.with_borrow(|p| p.picked.clone()) {
                    pick(Some(&body), true);
                }
            }
        }
    });
    // A finger shows a body first; the words under the tree then open it.
    listen(stage, "click", |event| {
        if !PAGE.with_borrow(|p| p.finger) {
            return;
        }
        event.prevent_default();
        if let Some(mouse) = event.dyn_ref::<MouseEvent>() {
            if let Some(body) = nearest(mouse, 32.0) {
                pick(Some(&body), true);
            }
        }
    });
    listen(stage, "keydown", |event| {
        let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
            return;
        };
        match key.key().as_str() {
            "ArrowRight" => step(1, true),
            "ArrowLeft" => step(-1, true),
            "Enter" => {
                let url = PAGE.with_borrow(|p| p.picked.clone());
                let _ = window().location().set_href(safe_url(&url));
            }
            _ => return,
        }
        used();
        event.prevent_default();
    });
}

/// Steps through the contributions while the tree is on screen and left alone.
fn tour() {
    // It shows the tree off for a short while, then stops for good: once it has
    // taken its steps, or as soon as the visitor has used the tree themselves.
    if reduced_motion() || document().hidden() || PAGE.with_borrow(|p| p.touched > 0.0 || p.toured >= TOUR_STEPS) {
        return;
    }
    let Some(section) = by_id("activity") else {
        return;
    };
    let view = window()
        .inner_height()
        .ok()
        .and_then(|h| h.as_f64())
        .unwrap_or(0.0);
    let rect = section.get_bounding_client_rect();
    let focused = document()
        .active_element()
        .is_some_and(|a| section.contains(Some(&a)));
    let idle = now_seconds() - PAGE.with_borrow(|p| p.touched) > IDLE_SECONDS;
    if idle && !focused && rect.top() < view / 2.0 && rect.bottom() > view / 2.0 {
        PAGE.with_borrow_mut(|p| p.toured += 1);
        step(1, false);
    }
}

fn every(millis: i32, run: impl FnMut() + 'static) {
    let tick = Closure::<dyn FnMut()>::new(run);
    let _ = window().set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        millis,
    );
    tick.forget();
}

fn activity() {
    let Some(section) = by_id("activity") else {
        return;
    };
    listen(&section, "click", |event| press(&event));
    if let Some(stage) = by_id("tree") {
        explore(&stage);
    }
    for button in all("#filters button") {
        let _ = button.remove_attribute("disabled");
    }
    if let Some(el) = by_id("stepper").and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        el.set_hidden(false);
    }
    repick();

    spawn_local(refresh());
    every(REFRESH_MILLIS, || {
        if !document().hidden() {
            spawn_local(refresh());
        }
    });
    every(TOUR_MILLIS, tour);
}
