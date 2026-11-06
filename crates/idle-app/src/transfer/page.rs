//! The page's half of export files (spec 11 §3.4): a download from a Blob, and the browser's own file
//! picker, through `web-sys` and no new crate. Neither is drawn on the page: the anchor and the input
//! are made, clicked and dropped, so the UI stays Bevy's (ADR-0002). A picked file's text arrives in
//! `super::inbox`. Native has neither, and `super::files` never asks it to.

#[cfg(target_arch = "wasm32")]
mod imp {
    use js_sys::Array;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, HtmlInputElement, Url};

    fn shown(error: JsValue) -> String {
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    }

    /// `text` saved by the browser as `name`.
    pub fn download(name: &str, text: &str) -> Result<(), String> {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| "no document".to_owned())?;
        let parts = Array::of1(&JsValue::from_str(text));
        let options = BlobPropertyBag::new();
        options.set_type("text/plain");
        let blob = Blob::new_with_str_sequence_and_options(&parts, &options).map_err(shown)?;
        let url = Url::create_object_url_with_blob(&blob).map_err(shown)?;
        let anchor: HtmlAnchorElement = document
            .create_element("a")
            .map_err(shown)?
            .dyn_into()
            .map_err(|_| "not an anchor".to_owned())?;
        anchor.set_href(&url);
        anchor.set_download(name);
        anchor.click();
        let _ = Url::revoke_object_url(&url);
        Ok(())
    }

    /// Opens the browser's picker; the file's text goes to the inbox when the player picks one.
    pub fn pick_file() -> Result<(), String> {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| "no document".to_owned())?;
        let input: HtmlInputElement = document
            .create_element("input")
            .map_err(shown)?
            .dyn_into()
            .map_err(|_| "not an input".to_owned())?;
        input.set_type("file");
        input.set_accept(".txt,text/plain");
        let held = input.clone();
        let changed = Closure::once_into_js(move || {
            let Some(file) = held.files().and_then(|files| files.get(0)) else {
                return;
            };
            let read = file.text();
            wasm_bindgen_futures::spawn_local(async move {
                let text = wasm_bindgen_futures::JsFuture::from(read).await;
                super::super::inbox::deliver(match text {
                    Ok(text) => text
                        .as_string()
                        .ok_or_else(|| "the file is not text".to_owned()),
                    Err(error) => Err(format!("the file did not read: {}", shown(error))),
                });
            });
        });
        input.set_onchange(Some(changed.unchecked_ref()));
        input.click();
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    pub fn download(_name: &str, _text: &str) -> Result<(), String> {
        Err("no page to download from".to_owned())
    }

    pub fn pick_file() -> Result<(), String> {
        Err("no page to pick a file in".to_owned())
    }
}

pub use imp::{download, pick_file};
