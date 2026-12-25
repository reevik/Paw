use proc_macro::TokenStream;

/// `#[tauri::command]`: there's no window to call it, so the function stays as it is.
#[proc_macro_attribute]
pub fn command(_args: TokenStream, item: TokenStream) -> TokenStream {
    item
}
