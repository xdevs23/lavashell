// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use crate::listeners::{DomEvent, EventListener};
use crate::media_query::match_media_owned;
use js_sys::{Array, Function, Reflect};
use lavashell_core::geometry::{PixelSize, Size};
use lavashell_core::units::{Density, Dp};
use lavashell_error_chain::message_chain;
use lavashell_web_host::CanvasLayout;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    CssStyleDeclaration, Element, HtmlCanvasElement, MediaQueryListEvent, ResizeObserver,
    ResizeObserverBoxOptions, ResizeObserverEntry, ResizeObserverOptions, ResizeObserverSize,
    Window,
};

type LayoutReport = Rc<dyn Fn(Result<Option<CanvasLayout>, WebPlatformError>)>;

struct ObservedCanvas {
    observer: ResizeObserver,
    on_resize: Option<Closure<dyn FnMut(Array)>>,
}

impl Drop for ObservedCanvas {
    fn drop(&mut self) {
        self.observer.disconnect();
        drop(self.on_resize.take());
    }
}

struct DprWatcher {
    slot: Rc<RefCell<Option<EventListener>>>,
}

impl Drop for DprWatcher {
    fn drop(&mut self) {
        drop(self.slot.borrow_mut().take());
    }
}

pub(crate) struct CanvasLayoutWatcher {
    observed: Option<ObservedCanvas>,
    dpr_watcher: Option<DprWatcher>,
}

impl Drop for CanvasLayoutWatcher {
    fn drop(&mut self) {
        drop(self.dpr_watcher.take());
        drop(self.observed.take());
    }
}

impl CanvasLayoutWatcher {
    pub(crate) fn watch(
        window: &Window,
        canvas: &HtmlCanvasElement,
        report: impl Fn(Result<Option<CanvasLayout>, WebPlatformError>) + 'static,
    ) -> Result<(Self, Option<CanvasLayout>), WebPlatformError> {
        let initial = read_layout(window, canvas, None, None)?;
        let report: LayoutReport = Rc::new(report);
        let dpr_slot: Rc<RefCell<Option<EventListener>>> = Rc::new(RefCell::new(None));
        let last_dpr = Rc::new(Cell::new(f64::NAN));
        let last_css_box: Rc<Cell<Option<(f64, f64)>>> = Rc::new(Cell::new(None));
        let watches_dpr = Rc::new(Cell::new(false));

        let resize_window = window.clone();
        let resize_canvas = canvas.clone();
        let resize_report = Rc::clone(&report);
        let resize_slot = Rc::clone(&dpr_slot);
        let resize_last_dpr = Rc::clone(&last_dpr);
        let resize_last_css_box = Rc::clone(&last_css_box);
        let resize_watches_dpr = Rc::clone(&watches_dpr);
        let on_resize = Closure::new(move |entries: Array| {
            let vertical = is_vertical_writing_mode(&resize_window, &resize_canvas);
            let (css_box, device_pixels) = observed_boxes(&entries, vertical);
            if let Some(box_size) = css_box {
                resize_last_css_box.set(Some(box_size));
            }
            if resize_watches_dpr.get() {
                update_dpr_watcher(
                    &resize_window,
                    &resize_canvas,
                    &resize_slot,
                    &resize_last_dpr,
                    &resize_last_css_box,
                    &resize_report,
                );
            }
            resize_report(read_layout(
                &resize_window,
                &resize_canvas,
                css_box,
                device_pixels,
            ));
        });
        let resize_observer = ResizeObserver::new(on_resize.as_ref().unchecked_ref())
            .map_err(|thrown| WebPlatformError::CreateResizeObserver(JsException::from(thrown)))?;
        let canvas_observer = ObservedCanvas {
            observer: resize_observer,
            on_resize: Some(on_resize),
        };
        let dpr_watcher = if try_observe_device_pixels(&canvas_observer.observer, canvas) {
            None
        } else {
            let options = ResizeObserverOptions::new();
            options.set_box(ResizeObserverBoxOptions::ContentBox);
            canvas_observer
                .observer
                .observe_with_options(canvas, &options);
            watches_dpr.set(true);
            update_dpr_watcher(window, canvas, &dpr_slot, &last_dpr, &last_css_box, &report);
            Some(DprWatcher { slot: dpr_slot })
        };

        Ok((
            Self {
                observed: Some(canvas_observer),
                dpr_watcher,
            },
            initial,
        ))
    }
}

fn try_observe_device_pixels(observer: &ResizeObserver, canvas: &HtmlCanvasElement) -> bool {
    let Ok(observe_value) = Reflect::get(observer.as_ref(), &JsValue::from_str("observe")) else {
        return false;
    };
    let Ok(observe) = observe_value.dyn_into::<Function>() else {
        return false;
    };
    let options = ResizeObserverOptions::new();
    options.set_box(ResizeObserverBoxOptions::DevicePixelContentBox);
    let args = Array::of2(canvas.as_ref(), options.as_ref());
    Reflect::apply(&observe, observer.as_ref(), &args).is_ok()
}

fn is_vertical_writing_mode(window: &Window, canvas: &HtmlCanvasElement) -> bool {
    let element: &Element = canvas.as_ref();
    let Ok(style) = computed_style(window, element) else {
        return false;
    };
    let Ok(mode) = style.get_property_value("writing-mode") else {
        return false;
    };
    mode.starts_with("vertical-") || mode.starts_with("sideways-")
}

fn observed_boxes(entries: &Array, vertical: bool) -> (Option<(f64, f64)>, Option<PixelSize>) {
    let Ok(entry) = entries.get(0).dyn_into::<ResizeObserverEntry>() else {
        return (None, None);
    };
    let css_box = read_box_size(&entry, "contentBoxSize", vertical);
    let device_pixels =
        read_box_size(&entry, "devicePixelContentBoxSize", vertical).and_then(|(w, h)| {
            let (width, height) = Size::new(Dp::new(w), Dp::new(h))
                .buffer_size(Density::ONE)
                .ok()?;
            Some(PixelSize::new(width, height))
        });
    (css_box, device_pixels)
}

fn read_box_size(
    entry: &ResizeObserverEntry,
    property: &str,
    vertical: bool,
) -> Option<(f64, f64)> {
    let sizes = Reflect::get(entry.as_ref(), &JsValue::from_str(property))
        .ok()?
        .dyn_into::<Array>()
        .ok()?;
    let size = sizes.get(0).dyn_into::<ResizeObserverSize>().ok()?;
    if vertical {
        Some((size.block_size(), size.inline_size()))
    } else {
        Some((size.inline_size(), size.block_size()))
    }
}

pub(crate) fn content_padding(window: &Window, canvas: &HtmlCanvasElement) -> (f64, f64) {
    let element: &Element = canvas.as_ref();
    let Ok(style) = computed_style(window, element) else {
        return (0.0, 0.0);
    };
    (
        css_px(&style, "padding-left").unwrap_or(0.0),
        css_px(&style, "padding-top").unwrap_or(0.0),
    )
}

pub(crate) fn resize_canvas_backing_store(
    window: &Window,
    canvas: &HtmlCanvasElement,
    size: PixelSize,
) -> Result<(), WebPlatformError> {
    if canvas.width() == size.width && canvas.height() == size.height {
        return Ok(());
    }
    let before = measure_content_box(window, canvas).ok();
    canvas.set_width(size.width);
    canvas.set_height(size.height);
    if let Some((before_w, before_h)) = before
        && before_w > 0.0
        && before_h > 0.0
        && let Ok((after_w, after_h)) = measure_content_box(window, canvas)
        && ((after_w - before_w).abs() > 0.5 || (after_h - before_h).abs() > 0.5)
    {
        let style = canvas.style();
        style
            .set_property("width", &format!("{before_w}px"))
            .map_err(|thrown| WebPlatformError::ConfigureCanvas(JsException::from(thrown)))?;
        style
            .set_property("height", &format!("{before_h}px"))
            .map_err(|thrown| WebPlatformError::ConfigureCanvas(JsException::from(thrown)))?;
    }
    Ok(())
}

fn read_layout(
    window: &Window,
    canvas: &HtmlCanvasElement,
    css_box: Option<(f64, f64)>,
    device_pixels: Option<PixelSize>,
) -> Result<Option<CanvasLayout>, WebPlatformError> {
    let element: &Element = canvas.as_ref();
    let style = computed_style(window, element)?;
    let (css_width, css_height) = match css_box {
        Some(box_size) => box_size,
        None => content_box_from_rect(element, &style),
    };
    if !css_width.is_finite() || !css_height.is_finite() || css_width <= 0.0 || css_height <= 0.0 {
        return Ok(None);
    }
    let css_line_height = read_line_height(&style)?;
    Ok(Some(CanvasLayout {
        css_width,
        css_height,
        device_pixel_ratio: window.device_pixel_ratio(),
        device_pixels,
        css_line_height,
    }))
}

fn measure_content_box(
    window: &Window,
    canvas: &HtmlCanvasElement,
) -> Result<(f64, f64), WebPlatformError> {
    let element: &Element = canvas.as_ref();
    let style = computed_style(window, element)?;
    Ok(content_box_from_rect(element, &style))
}

fn content_box_from_rect(element: &Element, style: &CssStyleDeclaration) -> (f64, f64) {
    let rect = element.get_bounding_client_rect();
    let horizontal_chrome = css_px(style, "border-left-width").unwrap_or(0.0)
        + css_px(style, "border-right-width").unwrap_or(0.0)
        + css_px(style, "padding-left").unwrap_or(0.0)
        + css_px(style, "padding-right").unwrap_or(0.0);
    let vertical_chrome = css_px(style, "border-top-width").unwrap_or(0.0)
        + css_px(style, "border-bottom-width").unwrap_or(0.0)
        + css_px(style, "padding-top").unwrap_or(0.0)
        + css_px(style, "padding-bottom").unwrap_or(0.0);
    (
        (rect.width() - horizontal_chrome).max(0.0),
        (rect.height() - vertical_chrome).max(0.0),
    )
}

pub(crate) fn computed_style(
    window: &Window,
    element: &Element,
) -> Result<CssStyleDeclaration, WebPlatformError> {
    window
        .get_computed_style(element)
        .map_err(|thrown| WebPlatformError::ReadComputedStyle(JsException::from(thrown)))?
        .ok_or(WebPlatformError::NoComputedStyle)
}

pub(crate) fn css_px(style: &CssStyleDeclaration, property: &str) -> Option<f64> {
    let value = style.get_property_value(property).ok()?;
    let pixels = value.strip_suffix("px")?.parse::<f64>().ok()?;
    pixels.is_finite().then_some(pixels)
}

fn read_line_height(style: &CssStyleDeclaration) -> Result<f64, WebPlatformError> {
    for property in ["line-height", "font-size"] {
        if let Some(pixels) = css_px(style, property)
            && pixels > 0.0
        {
            return Ok(pixels);
        }
    }
    Err(WebPlatformError::NoLineHeight)
}

fn update_dpr_watcher(
    window: &Window,
    canvas: &HtmlCanvasElement,
    slot: &Rc<RefCell<Option<EventListener>>>,
    last_dpr: &Rc<Cell<f64>>,
    last_css_box: &Rc<Cell<Option<(f64, f64)>>>,
    report: &LayoutReport,
) {
    let dpr = window.device_pixel_ratio();
    if !dpr.is_finite() || dpr <= 0.0 || last_dpr.get().to_bits() == dpr.to_bits() {
        return;
    }
    let query = format!("(resolution: {dpr}dppx)");
    let list = match match_media_owned(window, query) {
        Ok(list) => list,
        Err(error) => {
            log::debug!(
                "cannot watch device pixel ratio changes: {}",
                message_chain(error)
            );
            return;
        }
    };
    let next_window = window.clone();
    let next_canvas = canvas.clone();
    let next_slot = Rc::clone(slot);
    let next_last_dpr = Rc::clone(last_dpr);
    let next_last_css_box = Rc::clone(last_css_box);
    let next_report = Rc::clone(report);
    let listener = EventListener::listen(&list, DomEvent::Change, move |_: MediaQueryListEvent| {
        update_dpr_watcher(
            &next_window,
            &next_canvas,
            &next_slot,
            &next_last_dpr,
            &next_last_css_box,
            &next_report,
        );
        next_report(read_layout(
            &next_window,
            &next_canvas,
            next_last_css_box.get(),
            None,
        ));
    });
    match listener {
        Ok(listener) => {
            last_dpr.set(dpr);
            *slot.borrow_mut() = Some(listener);
        }
        Err(error) => log::debug!(
            "cannot listen to device pixel ratio changes: {}",
            message_chain(error)
        ),
    }
}
