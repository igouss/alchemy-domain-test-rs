//! `#[story]`: a literal written where its place declares its type is
//! written as that type, through `alchemy_domain_test::story`'s trait for
//! its kind.

use proc_macro2::{Ident, TokenStream};
use quote::{ToTokens, quote};
use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};
use syn::{
    Expr, ExprCall, ExprConst, ExprRepeat, ExprStruct, GenericArgument, ImplItemConst, Item,
    ItemConst, ItemStatic, Lit, Macro, Token, TraitItemConst, Type, UnOp, Variant,
    parse_quote_spanned,
};

/// The macros of `std` whose arguments are expressions: their struct
/// literals and constructors are rewritten as anywhere else.
const EXPRESSION_MACROS: [&str; 7] = [
    "vec",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
];

/// The item, its literals rewritten. An item that does not parse is left as
/// written, for the compiler to say why, and so is one given arguments.
pub(crate) fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    if let Some(arg) = args.into_iter().next() {
        let mut refused =
            syn::Error::new(arg.span(), "#[story] takes no arguments").to_compile_error();
        refused.extend(item);
        return refused;
    }
    match syn::parse2::<Item>(item.clone()) {
        Ok(mut parsed) => {
            Literals.visit_item_mut(&mut parsed);
            parsed.into_token_stream()
        }
        Err(_) => item,
    }
}

struct Literals;

impl VisitMut for Literals {
    fn visit_expr_struct_mut(&mut self, node: &mut ExprStruct) {
        visit_mut::visit_expr_struct_mut(self, node);
        for field in &mut node.fields {
            if field.colon_token.is_some() {
                value(&mut field.expr);
            }
        }
    }

    fn visit_expr_call_mut(&mut self, node: &mut ExprCall) {
        visit_mut::visit_expr_call_mut(self, node);
        if constructor(&node.func) {
            node.args.iter_mut().for_each(value);
        }
    }

    fn visit_macro_mut(&mut self, mac: &mut Macro) {
        if named(mac, &EXPRESSION_MACROS) {
            edit_arguments(mac, |argument| self.visit_expr_mut(argument));
        }
    }

    // Const contexts cannot call the conversion, a trait's method: consts,
    // statics, const blocks, array lengths (in types too), const generic
    // arguments and discriminants are left as written.
    fn visit_expr_repeat_mut(&mut self, node: &mut ExprRepeat) {
        self.visit_expr_mut(&mut node.expr);
    }
    fn visit_item_const_mut(&mut self, _: &mut ItemConst) {}
    fn visit_item_static_mut(&mut self, _: &mut ItemStatic) {}
    fn visit_impl_item_const_mut(&mut self, _: &mut ImplItemConst) {}
    fn visit_trait_item_const_mut(&mut self, _: &mut TraitItemConst) {}
    fn visit_expr_const_mut(&mut self, _: &mut ExprConst) {}
    fn visit_type_mut(&mut self, _: &mut Type) {}
    fn visit_generic_argument_mut(&mut self, _: &mut GenericArgument) {}
    fn visit_variant_mut(&mut self, _: &mut Variant) {}
}

/// A call of a tuple struct or a tuple variant: its last segment is `CamelCase`.
fn constructor(func: &Expr) -> bool {
    let Expr::Path(path) = func else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|last| last.ident.to_string().starts_with(char::is_uppercase))
}

/// Whether the macro is one of these, by the last segment of its path.
fn named(mac: &Macro, names: &[&str]) -> bool {
    mac.path.segments.last().is_some_and(|last| names.iter().any(|name| last.ident == name))
}

/// Edit each argument of an expression macro; one whose arguments do not
/// parse as expressions is left as written.
fn edit_arguments(mac: &mut Macro, mut edit: impl FnMut(&mut Expr)) {
    if named(mac, &["vec"]) {
        edit_vec(mac, edit);
    } else if let Ok(mut arguments) =
        mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
    {
        arguments.iter_mut().for_each(&mut edit);
        mac.tokens = arguments.into_token_stream();
    }
}

/// Edit `vec![a, b]` or `vec![a; n]` as the array it builds.
fn edit_vec(mac: &mut Macro, edit: impl FnOnce(&mut Expr)) {
    let tokens = &mac.tokens;
    let Ok(mut array) = syn::parse2::<Expr>(quote!([#tokens])) else {
        return;
    };
    edit(&mut array);
    match array {
        Expr::Array(array) => mac.tokens = array.elems.into_token_stream(),
        Expr::Repeat(repeat) => {
            let (element, semi, len) = (repeat.expr, repeat.semi_token, repeat.len);
            mac.tokens = quote!(#element #semi #len);
        }
        _ => {}
    }
}

/// Rewrite a value its place types: a literal, a negated one, an array (as
/// the collection its place declares, its elements each a value), or each
/// element of a tuple, a `vec![..]`, a parenthesised value or a reference.
fn value(expr: &mut Expr) {
    match expr {
        Expr::Array(array) => {
            array.elems.iter_mut().for_each(value);
            let span = array.bracket_token.span.join();
            *expr = parse_quote_spanned!(span=> ::alchemy_domain_test::story::ArrayLiteral::from_literal(#array));
        }
        Expr::Reference(reference) => elements(&mut reference.expr),
        Expr::Lit(lit) => {
            if let Some(converted) = converted(&lit.lit, None) {
                *expr = converted;
            }
        }
        Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => {
            if let Expr::Lit(lit) = &*unary.expr
                && let Some(converted) = converted(&lit.lit, Some(&unary.op))
            {
                *expr = converted;
            }
        }
        Expr::Tuple(tuple) => tuple.elems.iter_mut().for_each(value),
        Expr::Repeat(repeat) => value(&mut repeat.expr),
        Expr::Paren(paren) => value(&mut paren.expr),
        Expr::Group(group) => value(&mut group.expr),
        Expr::Macro(mac) if named(&mac.mac, &["vec"]) => edit_vec(&mut mac.mac, elements),
        _ => {}
    }
}

/// Rewrite the elements of an array that stays one (behind a reference, or
/// in a `vec![..]`), or any other value as [`value`] does.
fn elements(expr: &mut Expr) {
    match expr {
        Expr::Array(array) => array.elems.iter_mut().for_each(value),
        _ => value(expr),
    }
}

/// The literal, written as the type its place expects, every token spanned
/// at the literal so an error points at it. A suffixed literal (`5_u8`)
/// already says its type, and is left as written.
fn converted(lit: &Lit, minus: Option<&UnOp>) -> Option<Expr> {
    let kind = match lit {
        Lit::Int(int) if int.suffix().is_empty() => "IntLiteral",
        Lit::Float(float) if float.suffix().is_empty() => "FloatLiteral",
        Lit::Str(str) if str.suffix().is_empty() && minus.is_none() => "StrLiteral",
        _ => return None,
    };
    let span = lit.span();
    let kind = Ident::new(kind, span);
    Some(
        parse_quote_spanned!(span=> ::alchemy_domain_test::story::#kind::from_literal(#minus #lit)),
    )
}
