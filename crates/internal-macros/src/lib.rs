use proc_macro::TokenStream as StdTokenStream;
use proc_macro2::{
	Ident,
	TokenStream,
};
use quote::{
	format_ident,
	quote,
};

#[proc_macro]
pub fn impl_executor(input: StdTokenStream) -> StdTokenStream {
	let int = syn::parse_macro_input!(input as syn::LitInt);
	let count = int.base10_parse::<usize>().expect("Failed to parse integer literal");
	(0..=count).map(executor_impl).collect::<TokenStream>().into()
}

fn executor_impl(arg_count: usize) -> TokenStream {
	let types = (0..arg_count).map(|i| format_ident!("T{}", i)).collect::<Vec<_>>();
	let values = types.iter().map(|ty| format_ident!("{}", ty.to_string().to_lowercase())).collect::<Vec<_>>();
	let stack = recursive_tuple(types.iter());

	if arg_count == 0 {
		return quote! {
			impl<Ctx, Func, Er> Executor<Ctx, ()> for Func
			where
				Func: Fn(&mut Ctx) -> Result<(), Er>,
				Er: std::error::Error + Send + Sync + 'static,
			{
				type Error = Er;

				#[inline(always)]
				fn run(&self, ctx: &mut Ctx, _stack: ()) -> Result<(), Self::Error> {
					self(ctx)
				}
			}
		};
	}

	let pattern = recursive_tuple(values.iter());

	quote! {
		impl<Ctx, Func, #(#types),*, Er> Executor<Ctx, #stack> for Func
		where
			Func: Fn(&mut Ctx, #(#types),*) -> Result<(), Er>,
			Er: std::error::Error + Send + Sync + 'static,
		{
			type Error = Er;

			#[inline(always)]
			fn run(&self, ctx: &mut Ctx, #pattern: #stack) -> Result<(), Self::Error> {
				self(ctx, #(#values),*)
			}
		}
	}
}

fn recursive_tuple<'a>(items: impl Iterator<Item = &'a Ident>) -> TokenStream { items.fold(quote! { () }, |tail, item| quote! { (#item, #tail) }) }

#[proc_macro]
pub fn impl_flag_tuples(input: StdTokenStream) -> StdTokenStream {
	let int = syn::parse_macro_input!(input as syn::LitInt);
	let count = int.base10_parse::<usize>().unwrap();
	(1..=count).map(flag_tuple_impl).collect::<TokenStream>().into()
}

fn flag_tuple_impl(count: usize) -> TokenStream {
	let tys: Vec<_> = (0..count).map(|i| format_ident!("F{i}")).collect();
	let slots: Vec<_> = (0..count).map(syn::Index::from).collect();
	let getters = (0..count).map(|i| {
		let others: Vec<_> = tys.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| t).collect();
		let members = tys.iter().enumerate().map(|(j, t)| if i == j { quote!(FlagValue<NAME, T>) } else { quote!(#t) });
		let slot = &slots[i];
		quote! {
			const impl<const NAME: &'static str, T, #(#others),*> FlagGet<NAME, FlagIndex<#i>> for (#(#members,)*) {
				type Value = T;
				#[inline(always)]
				fn get(&self) -> &T { &self.#slot.0 }
			}
		}
	});
	let completions = [false, true].into_iter().map(|asynchronous| {
		let cfg = if asynchronous {
			quote!(#[cfg(feature = "async-suggestions")])
		} else {
			quote!(#[cfg(not(feature = "async-suggestions"))])
		};
		let ctx = if asynchronous { quote!(Ctx: Sync) } else { quote!(Ctx) };
		let state_bounds = if asynchronous { quote!(#(#tys::State: Send,)*) } else { quote!() };
		let await_token = if asynchronous { quote!(.await) } else { quote!() };
		let body = quote! {
			#(match self.#slots.try_complete(ctx, flag, next, value_prefix, &mut state.#slots)#await_token? {
				FlagCompletionResult::Unmatched => {},
				result => return Ok(result),
			})*
			Ok(FlagCompletionResult::Unmatched)
		};
		let (result, body) = if asynchronous {
			(
				quote!(impl std::future::Future<Output = Result<FlagCompletionResult<'c>, CommandError>> + Send),
				quote!(async move { #body }),
			)
		} else {
			(quote!(Result<FlagCompletionResult<'c>, CommandError>), body)
		};
		quote! {
			#cfg
			impl<#ctx, #(#tys: FlagCompletion<Ctx>),*> FlagCompletion<Ctx> for (#(#tys,)*) where #state_bounds {
				#[inline(always)]
				fn try_complete<'c>(&'c self, ctx: &'c Ctx, flag: FlagToken<'_>, next: Option<&str>, value_prefix: Option<&str>, state: &mut Self::State) -> #result { #body }
				
				#[inline(always)]
				fn suggest_names(&self, state: &Self::State, prefix: &str, output: &mut Vec<std::borrow::Cow<'_, str>>) {
					#(self.#slots.suggest_names(&state.#slots, prefix, output);)*
				}
			}
		}
	});
	quote! {
		impl<#(#tys: FlagParser),*> FlagParser for (#(#tys,)*) {
			type State = (#(#tys::State,)*);
			type Values = (#(#tys::Values,)*);
			
			#[inline(always)]
			fn initial_state(&self) -> Self::State { (#(self.#slots.initial_state(),)*) }
			
			#[inline(always)]
			fn try_parse(&self, flag: FlagToken<'_>, next: Option<&str>, state: &mut Self::State) -> Result<Option<usize>, CommandError> {
				#(if let Some(consumed) = self.#slots.try_parse(flag, next, &mut state.#slots)? { return Ok(Some(consumed)); })*
				Ok(None)
			}
			
			#[inline(always)]
			fn finish(&self, state: Self::State) -> Self::Values { (#(self.#slots.finish(state.#slots),)*) }
			
			#[inline(always)]
			fn write_help(&self, output: &mut String) { #(self.#slots.write_help(output);)* }
		}
		#(#completions)*
		#(#getters)*
	}
}
