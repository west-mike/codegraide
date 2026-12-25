use proc_macro::TokenStream;
#[proc_macro_attribute]
pub fn rename(_: TokenStream, item: TokenStream) -> TokenStream {
    item.to_string().replace("choose", "renamed").parse().unwrap()
}
