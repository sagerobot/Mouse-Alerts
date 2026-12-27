//! Right-clicking a field pastes into it (`paste.ts`), but on a misspelled word the usual menu comes, with what it could be.
//! Only WebView2 knows which words those are: it selects the one that was clicked before it asks for the menu.

use tauri::{Emitter, WebviewWindow};
use webview2_com::ContextMenuRequestedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2_11};
use windows_core::{Interface, BOOL};

/// Where this fails, a field has the usual menu everywhere, with "Paste" in it.
pub fn watch(win: &WebviewWindow) {
    let page = win.clone();
    let done = win.with_webview(move |view| {
        let asked = move |args: &ICoreWebView2ContextMenuRequestedEventArgs| {
            let (mut is_field, mut has_selection) = (BOOL(0), BOOL(0));
            // SAFETY: out-params, on the thread of the page.
            unsafe {
                let target = args.ContextMenuTarget()?;
                target.IsEditable(&mut is_field)?;
                target.HasSelection(&mut has_selection)?;
                if is_field.as_bool() && !has_selection.as_bool() {
                    args.SetHandled(true)?;
                    let _ = page.emit_to(page.label(), "ma://paste-here", ());
                }
            }
            Ok(())
        };
        let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| args.as_ref().map_or(Ok(()), &asked)));
        // SAFETY: the page keeps the handler for as long as it lives.
        let added = unsafe {
            view.controller().CoreWebView2().and_then(|core| core.cast::<ICoreWebView2_11>()).and_then(|core| core.add_ContextMenuRequested(&handler, &mut 0))
        };
        if let Err(e) = added {
            crate::boxlog::log(&format!("spelling: {e}"));
        }
    });
    if let Err(e) = done {
        crate::boxlog::log(&format!("spelling: {e}"));
    }
}
