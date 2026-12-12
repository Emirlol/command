use proc_macro_crate::crate_name;
use proc_macro2::TokenStream;
use quote::{
	ToTokens,
	format_ident,
	quote,
};
use syn::{
	Expr,
	LitChar,
	LitStr,
	Token,
	braced,
	parse::{
		Parse,
		ParseStream,
	},
	parse_macro_input,
	token::{
		Brace,
		Colon,
		Or,
	},
};

mod kw {
	use syn::custom_keyword;

	custom_keyword!(literal);
	custom_keyword!(argument);
	custom_keyword!(var);
	custom_keyword!(executes);
	custom_keyword!(flags);
	custom_keyword!(option);
	custom_keyword!(switch);
	custom_keyword!(default);
	custom_keyword!(description);
	custom_keyword!(suggestions);
}

const MAIN_CRATE_NAME: &str = "command";

fn crate_path() -> TokenStream {
	match crate_name(MAIN_CRATE_NAME).expect("Could not find crate") {
		proc_macro_crate::FoundCrate::Itself => quote!(crate),
		proc_macro_crate::FoundCrate::Name(name) => {
			let ident = format_ident!("{name}");
			quote!(::#ident)
		}
	}
}

#[proc_macro]
pub fn command(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
	let mut tree = parse_macro_input!(input as CommandTree);
	if let Err(error) = tree.validate_executors(!tree.flags.is_empty()) {
		return error.to_compile_error().into();
	}
	if !tree.flags.is_empty() {
		let crate_path = crate_path();
		let value_types = tree.flags.iter().map(|flag| {
			let long = &flag.long;
			let value = if flag.is_switch {
				quote!(bool)
			} else {
				let parser = flag.parser_type.as_ref().unwrap();
				let output = quote!(<#parser as #crate_path::ArgParser>::Output);
				if flag.default.is_some() { output } else { quote!(Option<#output>) }
			};
			quote!(#crate_path::FlagValue<#long, #value>)
		});
		let values = quote!((#(#value_types,)*));
		tree.mark_flagged(&values);
	}
	let crate_path = crate_path();
	let result = if tree.flags.is_empty() {
		quote!(#crate_path::Root::new(#tree))
	} else {
		let flags = tree.flags.iter().map(FlagNode::to_token_stream);
		quote!(#crate_path::Root::with_flags(#tree, (#(#flags,)*)))
	};
	result.into_token_stream().into()
}

// region CommandTree
struct CommandTree {
	root_nodes: Vec<CommandNode>,
	flags: Vec<FlagNode>,
	executor: Option<Executor>,
}

impl CommandTree {
	fn validate_executors(&self, flagged: bool) -> syn::Result<()> {
		if let Some(executor) = &self.executor {
			if executor.use_flags && !flagged {
				return Err(syn::Error::new_spanned(&executor.expr, "`executes flags` requires a root `flags` block"));
			}
		}
		for node in &self.root_nodes {
			match node {
				CommandNode::Literal { children, executor, .. } | CommandNode::Argument { children, executor, .. } => {
					if let Some(executor) = executor {
						if executor.use_flags && !flagged {
							return Err(syn::Error::new_spanned(&executor.expr, "`executes flags` requires a root `flags` block"));
						}
					}
					children.validate_executors(flagged)?;
				}
			}
		}
		Ok(())
	}

	fn mark_flagged(&mut self, values: &TokenStream) {
		if let Some(executor) = &mut self.executor {
			executor.flagged = true;
			executor.values_type = Some(values.clone());
		}
		for node in &mut self.root_nodes {
			match node {
				CommandNode::Literal { children, executor, .. } | CommandNode::Argument { children, executor, .. } => {
					if let Some(executor) = executor {
						executor.flagged = true;
						executor.values_type = Some(values.clone());
					}
					children.mark_flagged(values);
				}
			}
		}
	}

	fn validate_nodes(&self) -> syn::Result<()> {
		let mut literals = std::collections::HashSet::new();
		let mut arguments = std::collections::HashSet::new();
		for node in &self.root_nodes {
			match node {
				CommandNode::Literal { names, .. } => {
					for name in names {
						if !literals.insert(name.value()) {
							return Err(syn::Error::new_spanned(name, "Duplicate literal name"));
						}
					}
				}
				CommandNode::Argument { name, .. } => {
					if !arguments.insert(name.value()) {
						return Err(syn::Error::new_spanned(name, "Duplicate argument name"));
					}
				}
			}
		}
		Ok(())
	}
}

impl Parse for CommandTree {
	fn parse(input: ParseStream) -> syn::Result<Self> {
		let mut root_nodes = Vec::new();
		let mut flags = None;
		let mut executor = None;

		loop {
			if input.peek(kw::literal) || input.peek(kw::argument) || input.peek(kw::var) {
				root_nodes.push(input.parse()?);
			} else if input.peek(kw::executes) {
				if executor.is_some() {
					return Err(input.error("Multiple root `executes` expressions are not allowed"));
				}
				executor = Some(input.parse()?);
			} else if input.peek(kw::flags) {
				if flags.is_some() {
					return Err(input.error("Multiple `flags` blocks are not allowed"));
				}
				_ = input.parse::<kw::flags>()?;
				let content;
				braced!(content in input);
				let mut flag_nodes = Vec::new();
				while !content.is_empty() {
					flag_nodes.push(content.parse()?);
				}
				flags = Some(flag_nodes);
			} else {
				break;
			}
		}

		let tree = CommandTree {
			root_nodes,
			flags: flags.unwrap_or_default(),
			executor,
		};
		if tree.flags.len() > 25 {
			return Err(input.error("At most 25 flags are supported"));
		}
		let mut long = std::collections::HashSet::new();
		let mut short = std::collections::HashSet::new();
		for flag in &tree.flags {
			if !long.insert(flag.long.value()) {
				return Err(syn::Error::new_spanned(&flag.long, "Duplicate long flag name"));
			}
			if let Some(value) = &flag.short {
				if !short.insert(value.value()) {
					return Err(syn::Error::new_spanned(value, "Duplicate short flag name"));
				}
			}
		}
		tree.validate_nodes()?;
		Ok(tree)
	}
}

impl ToTokens for CommandTree {
	fn to_tokens(&self, tokens: &mut TokenStream) {
		let crate_path = crate_path();
		if self.root_nodes.is_empty() {
			if let Some(executor) = &self.executor {
				executor.to_tokens(tokens);
			} else {
				tokens.extend(quote!(#crate_path::Nil));
			}
			return;
		}

		let mut nodes = self.root_nodes.iter().rev();
		let mut children = nodes.next().unwrap().to_token_stream();
		for node in nodes {
			children = quote!(#crate_path::Choice::new(#node, #children));
		}
		if let Some(executor) = &self.executor {
			let expr = executor.expr_tokens();
			tokens.extend(quote!(#crate_path::WithExec::new(#children, #expr)));
		} else {
			tokens.extend(children);
		}
	}
}
// endregion

// region Flags

enum FlagDefault {
	Rust,
	Expression(Expr),
}

struct FlagNode {
	is_switch: bool,
	long: LitStr,
	short: Option<LitChar>,
	description: Option<Expr>,
	suggestions: Option<Expr>,
	parser_type: Option<syn::Type>,
	default: Option<FlagDefault>,
}

impl Parse for FlagNode {
	fn parse(input: ParseStream) -> syn::Result<Self> {
		let long: LitStr;
		let mut short: Option<LitChar> = None;
		let mut description: Option<Expr> = None;
		let mut suggestions: Option<Expr> = None;
		let parser_type: Option<syn::Type>;
		let mut default: Option<FlagDefault> = None;
		let is_switch;

		if input.peek(kw::option) {
			is_switch = false;
			_ = input.parse::<kw::option>()?;
			long = input.parse()?;
			if input.peek(Or) {
				_ = input.parse::<Or>()?;
				short = Some(input.parse()?);
			}
			_ = input.parse::<Colon>()?;
			parser_type = Some(input.parse()?);
		} else if input.peek(kw::switch) {
			is_switch = true;
			_ = input.parse::<kw::switch>()?;
			long = input.parse()?;
			if input.peek(Or) {
				_ = input.parse::<Or>()?;
				short = Some(input.parse()?);
			}
			parser_type = None;
		} else {
			return Err(input.error("Expected `option` or `switch`"));
		}
		let name = long.value();
		if name.is_empty() || name == "help" || !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') {
			return Err(syn::Error::new_spanned(&long, "Invalid or reserved flag name"));
		}
		if let Some(short) = &short {
			if !short.value().is_ascii_alphanumeric() {
				return Err(syn::Error::new_spanned(short, "Short flag must be an ASCII letter or digit"));
			}
		}
		let content;
		let attrs = if input.peek(Brace) {
			braced!(content in input);
			Some(&content)
		} else {
			None
		};
		let source = attrs.unwrap_or(input);
		loop {
			if source.peek(kw::description) {
				if description.is_some() {
					return Err(source.error("Duplicate description"));
				}
				_ = source.parse::<kw::description>()?;
				description = Some(source.parse()?);
			} else if source.peek(kw::default) {
				if is_switch {
					return Err(source.error("Switches cannot have defaults"));
				}
				if default.is_some() {
					return Err(source.error("Duplicate default"));
				}
				_ = source.parse::<kw::default>()?;
				default = Some(if source.peek(Token![;]) { FlagDefault::Rust } else { FlagDefault::Expression(source.parse()?) });
			} else if source.peek(kw::suggestions) {
				if is_switch {
					return Err(source.error("Switches do not have value suggestions"));
				}
				if suggestions.is_some() {
					return Err(source.error("Duplicate suggestions"));
				}
				_ = source.parse::<kw::suggestions>()?;
				suggestions = Some(source.parse()?);
			} else {
				break;
			}
			if source.peek(Token![;]) {
				_ = source.parse::<Token![;]>()?;
				if attrs.is_none() {
					break;
				}
			}
		}
		if attrs.is_none() && source.peek(Token![;]) {
			_ = source.parse::<Token![;]>()?;
		}
		if attrs.is_some() && !source.is_empty() {
			return Err(source.error("Unexpected flag attribute"));
		}
		Ok(Self {
			is_switch,
			long,
			short,
			description,
			suggestions,
			parser_type,
			default,
		})
	}
}

impl ToTokens for FlagNode {
	fn to_tokens(&self, tokens: &mut TokenStream) {
		let path = crate_path();
		let long = &self.long;
		let short = self
			.short
			.as_ref()
			.map_or_else(|| syn::LitByte::new(0, long.span()), |short| syn::LitByte::new(short.value() as u8, short.span()));
		let desc = self.description.as_ref().map(ToTokens::to_token_stream).unwrap_or_else(|| quote!(""));
		let result = if self.is_switch {
			quote!(#path::SwitchFlag::<#long, #short>::new(#desc))
		} else {
			let parser = self.parser_type.as_ref().unwrap();
			let default = match &self.default {
				None => quote!(#path::NoDefault),
				Some(FlagDefault::Rust) => quote!(#path::RustDefault),
				Some(FlagDefault::Expression(default)) => quote!(|| -> <#parser as #path::ArgParser>::Output { (#default).into() }),
			};
			let suggestions = self.suggestions.as_ref().map(ToTokens::to_token_stream).unwrap_or_else(|| quote!(#path::NoSuggestions));
			quote!(#path::OptionFlag::<#long, #short, #parser, _, _>::new_full(<#parser as Default>::default(), #desc, #default, #suggestions))
		};
		tokens.extend(result);
	}
}

// endregion

// region CommandNode
enum CommandNode {
	Literal {
		names: Vec<LitStr>,
		description: Expr,
		children: CommandTree,
		executor: Option<Executor>,
	},
	Argument {
		variadic: bool,
		name: LitStr,
		description: Expr,
		suggestions: Option<Expr>,
		parser_type: syn::Type,
		children: CommandTree,
		executor: Option<Executor>,
	},
}

impl Parse for CommandNode {
	fn parse(input: ParseStream) -> syn::Result<Self> {
		if input.peek(kw::literal) {
			let _literal: kw::literal = input.parse()?;
			let mut names: Vec<LitStr> = Vec::new();
			names.push(input.parse()?); // Enforces at least one name

			while input.peek(Or) && input.peek2(LitStr) {
				let _or: Or = input.parse()?;
				names.push(input.parse()?);
			}

			let mut executor: Option<Executor> = None;
			let mut description: Option<Expr> = None;
			let mut children: Vec<CommandNode> = Vec::new();
			if input.peek(kw::description) {
				let _description: kw::description = input.parse()?;
				description = Some(input.parse()?);
			}
			// not else if, we want to allow chaining
			if input.peek(kw::executes) {
				executor = Some(input.parse()?);
			} else {
				let content;
				braced!(content in input);

				loop {
					if content.peek(kw::literal) || content.peek(kw::argument) || content.peek(kw::var) {
						children.push(content.parse()?);
					} else if content.peek(kw::description) {
						if description.is_some() {
							return Err(content.error("Multiple `description` expressions are not allowed"));
						}
						let _description: kw::description = content.parse()?;
						if content.peek(Brace) {
							let desc_content;
							braced!(desc_content in content);
							description = Some(desc_content.parse()?);
						} else {
							description = Some(content.parse()?);
							_ = content.parse::<Token![;]>()?;
						}
					} else if content.peek(kw::executes) {
						if executor.is_some() {
							return Err(content.error("Multiple `executes` blocks are not allowed"));
						}
						executor = Some(content.parse()?);
					} else {
						break;
					}
				}
			}

			if children.is_empty() && executor.is_none() {
				return Err(input.error("Literal node must have either an executor via `executes` or child nodes"));
			}

			let children = CommandTree {
				root_nodes: children,
				flags: Vec::new(),
				executor: None,
			};
			children.validate_nodes()?;

			Ok(CommandNode::Literal {
				names,
				description: description.unwrap_or_else(|| syn::parse_quote! { "" }),
				children,
				executor,
			})
		} else if input.peek(kw::argument) || input.peek(kw::var) {
			let variadic = input.peek(kw::var);
			if variadic {
				input.parse::<kw::var>()?;
			}
			let _argument: kw::argument = input.parse()?;
			let name: LitStr = input.parse()?;
			let _colon: Colon = input.parse()?;
			let parser_type: syn::Type = input.parse()?;
			let mut description: Option<Expr> = None;
			let mut suggestions: Option<Expr> = None;
			let mut executor: Option<Executor> = None;
			let mut children: Vec<CommandNode> = Vec::new();
			if input.peek(kw::description) {
				let _description: kw::description = input.parse()?;
				description = Some(input.parse()?);
			}
			if input.peek(kw::suggestions) {
				let _: kw::suggestions = input.parse()?;
				suggestions = Some(input.parse()?);
			}
			// not else if, we want to allow chaining
			if input.peek(kw::executes) {
				executor = Some(input.parse()?);
			} else {
				let content;
				braced!(content in input);

				loop {
					if content.peek(kw::literal) || content.peek(kw::argument) || content.peek(kw::var) {
						children.push(content.parse()?);
					} else if content.peek(kw::description) {
						if description.is_some() {
							return Err(content.error("Multiple `description` expressions are not allowed"));
						}
						let _description: kw::description = content.parse()?;
						if content.peek(Brace) {
							let desc_content;
							braced!(desc_content in content);
							description = Some(desc_content.parse()?);
						} else {
							description = Some(content.parse()?);
							_ = content.parse::<Token![;]>()?;
						}
					} else if content.peek(kw::suggestions) {
						if suggestions.is_some() {
							return Err(content.error("Multiple `suggestions` expressions are not allowed"));
						}
						let _: kw::suggestions = content.parse()?;
						suggestions = Some(content.parse()?);
					} else if content.peek(kw::executes) {
						if executor.is_some() {
							return Err(content.error("Multiple `executes` blocks are not allowed"));
						}
						executor = Some(content.parse()?);
					} else {
						break;
					}
				}
				if variadic && !content.is_empty() {
					return Err(content.error("Expected `description`, `suggestions`, or `executes` in a variadic argument"));
				}
			}

			if variadic {
				if !children.is_empty() {
					return Err(input.error("Variadic arguments are terminal and cannot have child nodes"));
				}
				if executor.is_none() {
					return Err(input.error("Variadic arguments require an executor via `executes`"));
				}
			}

			if children.is_empty() && executor.is_none() {
				return Err(input.error("Argument node must have either an executor via `executes` or child nodes"));
			}

			let children = CommandTree {
				root_nodes: children,
				flags: Vec::new(),
				executor: None,
			};
			children.validate_nodes()?;

			Ok(CommandNode::Argument {
				variadic,
				name,
				description: description.unwrap_or_else(|| syn::parse_quote! { "" }),
				suggestions,
				parser_type,
				children,
				executor,
			})
		} else {
			Err(input.error("Expected `literal` or `argument` or `var argument`"))
		}
	}
}

impl ToTokens for CommandNode {
	fn to_tokens(&self, tokens: &mut TokenStream) {
		let crate_path = crate_path();
		let node_tokens = match self {
			CommandNode::Literal {
				names,
				description,
				children,
				executor,
			} => {
				let ty = match names.len() {
					0 => unreachable!("Literal node must have at least one name"),
					1 => {
						let name = &names[0];
						quote! { #crate_path::Literal::<#name, _, { #description }> }
					}
					_ => quote! { #crate_path::LiteralAliases::<{ &[#(#names),*] }, _, { #description }>},
				};
				match executor {
					Some(executor) => match children.root_nodes.len() {
						0 => quote! { #ty::new(#executor) },
						_ => {
							let executor_fn = executor.expr_tokens();
							quote! { #ty::new(#crate_path::WithExec::new(#children, #executor_fn)) }
						}
					},
					// `children` is guaranteed to be more than 0 if `executor` is None via parse-time validation, so this is safe
					None => quote! { #ty::new(#children) },
				}
			}
			CommandNode::Argument {
				variadic,
				name,
				description,
				suggestions,
				parser_type,
				children,
				executor,
			} => {
				let parser_default = quote! { <#parser_type as Default>::default() };

				if *variadic {
					let expr = executor.as_ref().expect("variadic executor validated during parsing").expr_tokens();
					let node = match suggestions {
						Some(suggester) => quote! { #crate_path::VarArgument::<#name, #parser_type, _, { #description }, _>::with_suggestions(#parser_default, #expr, #suggester) },
						None => quote! { #crate_path::VarArgument::<#name, #parser_type, _, { #description }>::new(#parser_default, #expr) },
					};
					tokens.extend(node);
					return;
				}
				let child = match executor {
					Some(executor) => match children.root_nodes.len() {
						0 => quote! { #executor },
						_ => {
							let executor_fn = executor.expr_tokens();
							quote! { #crate_path::WithExec::new(#children, #executor_fn) }
						}
					},
					// `children` is guaranteed to be more than 0 if `executor` is None via parse-time validation, so this is safe
					None => quote! { #children },
				};
				match suggestions {
					Some(suggester) => quote! { #crate_path::Argument::<#name, #parser_type, _, { #description }, _>::with_suggestions(#parser_default, #child, #suggester) },
					None => quote! { #crate_path::Argument::<#name, #parser_type, _, { #description }>::new(#parser_default, #child) },
				}
			}
		};

		tokens.extend(node_tokens);
	}
}
// endregion

// region Executor
struct Executor {
	expr: Expr,
	use_flags: bool,
	flagged: bool,
	values_type: Option<TokenStream>,
}

impl Executor {
	fn expr_tokens(&self) -> TokenStream {
		let mut expr = self.expr.clone();
		if self.use_flags && self.flagged {
			if let (Expr::Closure(closure), Some(values)) = (&mut expr, &self.values_type) {
				if let Some(syn::Pat::Type(pat)) = closure.inputs.first_mut() {
					if let syn::Type::Reference(reference) = &mut *pat.ty {
						if let syn::Type::Path(path) = &mut *reference.elem {
							if let Some(segment) = path.path.segments.last_mut() {
								if let syn::PathArguments::AngleBracketed(args) = &mut segment.arguments {
									if let Some(syn::GenericArgument::Type(ty @ syn::Type::Infer(_))) = args.args.last_mut() {
										*ty = syn::parse2(values.clone()).unwrap();
									}
								}
							}
						}
					}
				}
			}
		}
		if self.flagged && !self.use_flags {
			let path = crate_path();
			quote!(#path::AppOnly::new(#expr))
		} else {
			quote!(#expr)
		}
	}
}

impl Parse for Executor {
	fn parse(input: ParseStream) -> syn::Result<Self> {
		let _executes: kw::executes = input.parse()?;
		let use_flags = if input.peek(kw::flags) {
			_ = input.parse::<kw::flags>()?;
			true
		} else {
			false
		};
		// Function name or closure start
		if input.peek(syn::Ident) || input.peek(Or) || input.peek(syn::token::Move) || input.peek(syn::token::Async) {
			let expr = input.parse()?;
			Ok(Executor {
				expr,
				use_flags,
				flagged: false,
				values_type: None,
			})
		} else {
			Err(input.error("Expected function name or closure"))
		}
	}
}

impl ToTokens for Executor {
	fn to_tokens(&self, tokens: &mut TokenStream) {
		let expr = self.expr_tokens();
		let crate_path = crate_path();
		tokens.extend(quote! {
			#crate_path::Exec::new(#expr)
		});
	}
}
// endregion

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn mixed_siblings_keep_separate_duplicate_checks() {
		syn::parse2::<CommandTree>(quote! {
			literal "name" executes run
			argument "name": StringParser executes run
			literal "reset" executes run
			var argument "values": I32Parser executes run
		})
		.unwrap();
		for invalid in [
			quote! { literal "a" executes run argument "x": StringParser executes run literal "a" executes run },
			quote! { literal "a" | "alias" executes run argument "x": StringParser executes run literal "alias" executes run },
			quote! { argument "x": StringParser executes run literal "a" executes run var argument "x": StringParser executes run },
			quote! { literal "parent" { argument "x": StringParser executes run literal "a" executes run argument "x": I32Parser executes run } },
		] {
			assert!(syn::parse2::<CommandTree>(invalid).is_err());
		}
	}

	#[test]
	fn variadic_nodes_require_an_executor_and_reject_children() {
		for invalid in [
			quote! { var argument "items": StringParser {} },
			quote! { var argument "items": StringParser { description "Items"; } },
			quote! { var argument "items": StringParser { literal "child" executes run } },
			quote! { var argument "items": StringParser { executes run argument "child": StringParser executes run } },
			quote! { var argument "items": StringParser { executes run var argument "child": StringParser executes run } },
			quote! { var literal "items" executes run },
			quote! { var var argument "items": StringParser executes run },
		] {
			assert!(syn::parse2::<CommandTree>(invalid).is_err());
		}
		let missing = syn::parse2::<CommandTree>(quote! { var argument "items": StringParser {} }).err().unwrap();
		assert!(missing.to_string().contains("require an executor"));
		let tree = syn::parse2::<CommandTree>(quote! { var argument "items": StringParser executes flags run }).unwrap();
		assert!(tree.validate_executors(false).is_err());
		assert!(
			syn::parse2::<CommandTree>(quote! {
				argument "items": StringParser executes run
				var argument "items": StringParser executes run
			})
			.is_err()
		);
	}

	#[test]
	fn root_executor_parsing_and_validation() {
		for input in [
			quote! { executes run flags { switch "verbose"; } literal "child" executes child },
			quote! { flags { switch "verbose"; } executes flags run literal "child" executes child },
			quote! { literal "child" executes child flags { switch "verbose"; } executes flags run },
		] {
			let mut tree = syn::parse2::<CommandTree>(input).unwrap();
			assert!(tree.executor.is_some());
			tree.validate_executors(true).unwrap();
			tree.mark_flagged(&quote!((FlagValue<"verbose", bool>,)));
			let executor = tree.executor.as_ref().unwrap();
			assert!(executor.flagged);
			assert!(executor.values_type.is_some());
		}
		let duplicate = syn::parse2::<CommandTree>(quote! { executes first executes second });
		assert!(duplicate.err().unwrap().to_string().contains("Multiple root"));
		let tree = syn::parse2::<CommandTree>(quote! { executes flags run }).unwrap();
		assert!(tree.validate_executors(false).is_err());
	}

	#[test]
	fn rejects_duplicate_flag_spellings() {
		let duplicate_long = syn::parse2::<CommandTree>(quote! {
			flags { switch "verbose"; option "verbose": StringParser; }
			literal "run" executes run
		});
		assert!(duplicate_long.is_err());
		let duplicate_short = syn::parse2::<CommandTree>(quote! {
			flags { switch "verbose" | 'v'; switch "version" | 'v'; }
			literal "run" executes run
		});
		assert!(duplicate_short.is_err());
	}

	#[test]
	fn rust_default_requires_a_semicolon_and_cannot_be_repeated() {
		for invalid in [
			quote! { option "count": U32Parser { default } },
			quote! { option "count": U32Parser default },
			quote! { option "count": U32Parser { default; default 1; } },
			quote! { option "count": U32Parser { default 1; default; } },
			quote! { switch "verbose" default; },
		] {
			assert!(syn::parse2::<FlagNode>(invalid).is_err());
		}
	}

	#[test]
	fn rejects_flag_executor_without_root_flags() {
		let tree = syn::parse2::<CommandTree>(quote! { literal "run" executes flags run }).unwrap();
		assert!(tree.validate_executors(false).is_err());
	}
}
