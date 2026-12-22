// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Calls into web/web-hid.js, the page's hand-written JavaScript.

use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast as _, JsValue};

pub fn bridge() -> Result<Object, String> {
    let window = web_sys::window().ok_or("Browser window is unavailable")?;
    Reflect::get(&window, &"glacierHid".into())
        .map_err(|error| format!("web-hid.js is unavailable: {}", message(error)))?
        .dyn_into::<Object>()
        .map_err(|_| "web-hid.js is not loaded".to_string())
}

pub fn call(object: &Object, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let function = Reflect::get(object, &name.into())
        .map_err(|error| format!("{name} is unavailable: {}", message(error)))?
        .dyn_into::<Function>()
        .map_err(|_| format!("{name} is not a function"))?;
    let arguments: Array = args.iter().collect();
    function.apply(object, &arguments).map_err(message)
}

pub fn promise(object: &Object, name: &str, args: &[JsValue]) -> Result<Promise, String> {
    call(object, name, args)?
        .dyn_into()
        .map_err(|_| format!("{name} did not return a promise"))
}

pub async fn call_async(object: &Object, name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    wasm_bindgen_futures::JsFuture::from(promise(object, name, args)?)
        .await
        .map_err(message)
}

pub async fn fetch_text(url: &str) -> Result<String, String> {
    call_async(&bridge()?, "fetchText", &[url.into()])
        .await?
        .as_string()
        .ok_or_else(|| "The response is not text".to_string())
}

/// The readable part of a thrown JavaScript value.
pub fn message(error: JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            error
                .dyn_ref::<js_sys::Error>()
                .map(|error| String::from(error.message()))
        })
        .unwrap_or_else(|| format!("{error:?}"))
}
