use convert_case::{Case, Casing};
use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::Span;
use quote::quote;
use syn::{
    Attribute, Ident, Item, ItemMod, LitInt, Path, Token, parse::Parse, parse_macro_input,
    parse_quote,
};

fn crate_qualifier(name: &str) -> proc_macro2::TokenStream {
    return match crate_name(name).unwrap() {
        FoundCrate::Itself => quote! { crate },
        FoundCrate::Name(name) => {
            let ident = Ident::new(&name, Span::call_site().into());
            quote! ( ::#ident )
        }
    };
}

struct VersionedArgs {
    latest: Path,
    serialize: bool,
    deserialize: bool,
}

impl Parse for VersionedArgs {
    fn parse(input: syn::parse::ParseStream) -> Result<Self, syn::Error> {
        let mut latest = None;
        let mut serialize = false;
        let mut deserialize = false;

        while !input.is_empty() {
            let key: Ident = input.parse()?;

            match key.to_string().as_str() {
                "latest" => {
                    input.parse::<Token![=]>()?;
                    latest = Some(input.parse()?);
                }
                "serialize" => serialize = true,
                "deserialize" => deserialize = true,
                other => {
                    return Err(syn::Error::new_spanned(
                        key,
                        format!("unknown argument: {}", other),
                    ));
                }
            }

            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            } else {
                break;
            }
        }

        Ok(Self {
            latest: latest.ok_or_else(|| syn::Error::new(input.span(), "missing `latest`"))?,
            serialize,
            deserialize,
        })
    }
}

fn parse_version(attr: &Attribute) -> LitInt {
    return attr.parse_args().expect("invalid version");
}

#[proc_macro_attribute]
pub fn versioned(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as VersionedArgs);
    let latest = args.latest;
    let mut item = parse_macro_input!(item as ItemMod);

    let mod_pascal = item.ident.to_string().to_case(Case::Pascal);

    let schema_name = Ident::new(&mod_pascal, item.ident.span());
    let latest_name = Ident::new(&format!("Latest{}", mod_pascal), item.ident.span());

    let Some((brace, mod_items)) = item.content.clone() else {
        return quote! { #item }.into();
    };

    let mut items = vec![];
    let mut names = vec![];
    let mut versions = vec![];

    items.push(parse_quote! {
        pub type #latest_name = #latest;
    });

    let resolved = crate_qualifier("versioned-serde");

    for item in mod_items {
        match item {
            Item::Struct(mut item) => {
                let attrs: Vec<_> = item
                    .attrs
                    .into_iter()
                    .filter(|attr| {
                        if attr.path().is_ident("version") {
                            let version = parse_version(attr);

                            names.push(item.ident.clone());
                            versions.push(version.to_string());

                            let name = item.ident.clone();

                            let versioned_impl: Item = parse_quote! {
                                impl #resolved::Versioned for #name {
                                    const VERSION: usize = #version;
                                    type Latest = #latest;
                                }
                            };

                            items.push(versioned_impl);

                            return false;
                        } else {
                            true
                        }
                    })
                    .collect();

                item.attrs = attrs;

                items.push(Item::Struct(item));
            }

            Item::Enum(mut item) => {
                let attrs: Vec<_> = item
                    .attrs
                    .into_iter()
                    .filter(|attr| {
                        if attr.path().is_ident("version") {
                            let version = parse_version(attr);

                            names.push(item.ident.clone());

                            let name = item.ident.clone();

                            let versioned_impl: Item = parse_quote! {
                                impl #resolved::Versioned for #name {
                                    const VERSION: usize = #version;
                                    type Latest = #latest;
                                }
                            };

                            items.push(versioned_impl);

                            false
                        } else {
                            true
                        }
                    })
                    .collect();

                item.attrs = attrs;

                items.push(Item::Enum(item));
            }

            _ => {
                items.push(item);
            }
        }
    }

    let mut derive: Vec<Ident> = vec![];
    if args.serialize {
        derive.push(parse_quote!(Serialize));
    }
    if args.deserialize {
        derive.push(parse_quote!(Deserialize));
    }

    let has_serde = args.serialize | args.deserialize;

    let tag = if has_serde {
        quote! { #[serde(tag = "schema_version")] }
    } else {
        quote! {}
    };

    let flatten = if has_serde {
        quote! { #[serde(flatten)] }
    } else {
        quote! {}
    };

    let versions = versions
        .into_iter()
        .map(|it| {
            if has_serde {
                quote! {#[serde(rename = #it)]}
            } else {
                quote! {}
            }
        })
        .collect::<Vec<_>>();

    items.push(parse_quote! {
        #[derive(#(#derive),*)]
        #tag
        pub enum #schema_name {
            #(
                #versions
                #names {
                    #flatten
                    value: #names
                },
            )*
        }
    });

    items.push(parse_quote! {
        impl Into<#latest> for #schema_name {
            fn into(self) -> #latest {
                return match self {
                    #(
                        Self::#names { value } => value.into()
                    ),*
                };
            }
        }
    });

    item.content = Some((brace, items));

    return quote! { #item }.into();
}
