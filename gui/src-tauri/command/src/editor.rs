//! Bind a declared UI command to the local editor pipe. Only ordinary
//! arguments deserialize from the page. The transport supplies handles,
//! session state and push channels, exactly once per invocation.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::{Attribute, FnArg, GenericArgument, ItemFn, Pat, Path, PathArguments, ReturnType, Token, Type};

fn argument_name(name: &str) -> String {
    let mut words = name.trim_start_matches('_').split('_');
    let mut camel = words.next().unwrap_or_default().to_owned();
    for word in words {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            camel.push(first.to_ascii_uppercase());
            camel.push_str(chars.as_str());
        }
    }
    camel
}

fn leaf(ty: &Type) -> syn::Result<&syn::PathSegment> {
    let Type::Path(path) = ty else { return Err(syn::Error::new_spanned(ty, "expected a named type")) };
    Ok(path.path.segments.last().expect("nonempty type path"))
}

pub fn command(function: ItemFn) -> syn::Result<TokenStream> {
    let mut read = Vec::new();
    let mut arguments = Vec::new();
    for argument in &function.sig.inputs {
        let FnArg::Typed(arg) = argument else { return Err(syn::Error::new_spanned(argument, "unexpected receiver")) };
        let Pat::Ident(pattern) = arg.pat.as_ref() else {
            return Err(syn::Error::new_spanned(arg, "expected a parameter name"));
        };
        let name = &pattern.ident;
        let field = argument_name(&name.to_string());
        let ty = &arg.ty;
        let source = match leaf(ty)?.ident.to_string().as_str() {
            "State" => quote!(__request.state()),
            "Channel" => quote!(__request.channel(__args.take(#field)?)),
            "Webview" | "WebviewWindow" | "AppHandle" => quote!(__request.handle()),
            _ => quote!(__args.take(#field)?),
        };
        read.push(quote!(let #name: #ty = #source;));
        arguments.push(name);
    }
    let name = &function.sig.ident;
    let entry = format_ident!("__editor_{}", name);
    let wait = function.sig.asyncness.map(|_| quote!(.await));
    let mut respond = quote!(__request.send("reply", &__result));
    if let ReturnType::Type(_, ty) = &function.sig.output
        && let Ok(result) = leaf(ty)
        && result.ident == "Result"
        && let PathArguments::AngleBracketed(parameters) = &result.arguments
    {
        let binary = matches!(parameters.args.first(), Some(GenericArgument::Type(ty))
            if leaf(ty).is_ok_and(|s| s.ident == "Response"));
        let success =
            if binary { quote!(__request.binary(value).await) } else { quote!(__request.send("reply", &value)) };
        respond = quote!(match __result {
            Ok(value) => #success,
            Err(failure) => __request.send("error", &failure),
        });
    }
    Ok(quote! {
        #function

        pub(crate) fn #entry(mut __request: crate::port::Invocation) -> crate::port::Task {
            Box::pin(async move {
                let mut __args = __request.arguments();
                #(#read)*
                __args.finish()?;
                let __result = self::#name(#(#arguments),*)#wait;
                #respond
            })
        }
    })
}

struct Entry {
    conditions: Vec<Attribute>,
    path: Path,
}
impl Parse for Entry {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self { conditions: Attribute::parse_outer(input)?, path: input.parse()? })
    }
}

pub fn registry(list: TokenStream) -> syn::Result<TokenStream> {
    let commands = Punctuated::<Entry, Token![,]>::parse_terminated.parse2(list)?;
    let arms = commands.into_iter().map(|Entry { conditions, mut path }| {
        let last = &mut path.segments.last_mut().expect("nonempty command path").ident;
        let name = last.to_string();
        *last = format_ident!("__editor_{}", last);
        quote!(#(#conditions)* #name => Some(#path as crate::port::Handler),)
    });
    Ok(quote! {
        |command: &str| match command {
            #(#arms)*
            _ => None,
        }
    })
}
