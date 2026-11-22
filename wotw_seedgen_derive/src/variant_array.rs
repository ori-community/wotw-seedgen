use crate::Result;
use quote::quote;

const ONLY_UNIT_ENUMS_MESSAGE: &str = "Can only derive VariantArray on enums with unit variants";

pub fn variant_array_impl(input: syn::DeriveInput) -> Result<proc_macro::TokenStream> {
    let syn::DeriveInput { data, ident, .. } = &input;

    let syn::Data::Enum(data) = &data else {
        return Err(syn::Error::new_spanned(input, ONLY_UNIT_ENUMS_MESSAGE));
    };

    let variants = data
        .variants
        .iter()
        .map(|variant| {
            let syn::Variant { ident, fields, .. } = variant;

            if !fields.is_empty() {
                return Err(syn::Error::new_spanned(variant, ONLY_UNIT_ENUMS_MESSAGE));
            }

            Ok(ident.clone())
        })
        .collect::<Result<Vec<_>>>()?;
    let len = variants.len();

    Ok(quote! {
        #[automatically_derived]
        impl #ident {
            pub const VARIANTS: [Self; #len] = [#(#ident::#variants),*];
        }

        impl ::strum::VariantArray for #ident {
            const VARIANTS: &'static [Self] = &Self::VARIANTS;
        }
    }
    .into())
}
