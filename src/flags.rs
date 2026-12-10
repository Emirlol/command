//! Global flags, parsed before command tree dispatch.
use std::borrow::Cow;
#[cfg(feature = "async-suggestions")]
use std::future::Future;

use crate::{
	ArgParser,
	CommandError,
	Executor,
	InputSource,
	NoSuggestions,
	SuggestionProvider,
};

const NO_SHORT: u8 = 0;

/// Temporary executor context for a tree with root flags.
///
/// The application context remains owned by the caller;
/// parsed flag values live only for the current dispatch call.
pub struct CommandContext<'a, App, Values> {
	app: &'a mut App,
	flags: &'a Values,
}

const impl<'a, App, Values> CommandContext<'a, App, Values> {
	#[inline(always)]
	pub fn new(app: &'a mut App, flags: &'a Values) -> Self { Self { app, flags } }

	#[inline(always)]
	pub fn app(&self) -> &App { self.app }

	#[inline(always)]
	pub fn app_mut(&mut self) -> &mut App { self.app }

	/// Borrows the application context and flag values at the same time.
	#[inline(always)]
	pub fn split(&mut self) -> (&mut App, &Values) { (self.app, self.flags) }

	/// Gets a flag by its long name. The second generic argument is inferred.
	#[inline(always)]
	pub fn flag<const NAME: &'static str, Index>(&self) -> &<Values as FlagGet<NAME, Index>>::Value
	where
		Values: [const] FlagGet<NAME, Index>,
	{
		self.flags.get()
	}
}

pub struct AppOnly<F>(pub F);

const impl<F> AppOnly<F> {
	pub fn new(inner: F) -> Self { Self(inner) }
}

impl<App, Values, Stack, F> Executor<CommandContext<'_, App, Values>, Stack> for AppOnly<F>
where
	F: Executor<App, Stack>,
{
	type Error = F::Error;

	fn run(&self, ctx: &mut CommandContext<'_, App, Values>, stack: Stack) -> Result<(), Self::Error> { self.0.run(ctx.app_mut(), stack) }
}

pub struct FlagValue<const NAME: &'static str, T>(pub T);

/// Helper trait to statically get a flag value by its long name without doing a runtime search.
pub const trait FlagGet<const NAME: &'static str, Index> {
	/// The type of the value this Flag holds.
	///
	/// This is generally:
	/// - `Option<T>` for optional flags without defaults,
	/// - `T` for flags with defaults, or
	/// - `bool` for switches.
	type Value;

	/// Gets the value of the flag with the given long name.
	fn get(&self) -> &Self::Value;
}

/// Marker type for flags that have no default value.
///
/// This means the type itself is `Option<T>` and will default to `None` if not present.
pub struct NoDefault;

/// Trait for flags to specify how their defaults will be handled.
pub const trait FlagDefault<T> {
	/// The output type of the flag after parsing and default handling.
	type Value;

	/// Decides how to handle a parsed value, or the lack thereof.
	fn finish(&self, parsed: Option<T>) -> Self::Value;
}

const impl<T> FlagDefault<T> for NoDefault {
	type Value = Option<T>;

	#[inline(always)]
	fn finish(&self, parsed: Option<T>) -> Self::Value { parsed }
}

/// Implementation for flags that have a default value provided by a function.
const impl<T, F> FlagDefault<T> for F
where
	F: [const] Fn() -> T,
{
	type Value = T;

	#[inline(always)]
	fn finish(&self, parsed: Option<T>) -> Self::Value { parsed.unwrap_or_else(self) }
}

/// Marker type for flags that have a default value provided by the `Default` trait if not present.
pub struct RustDefault;

const impl<T> FlagDefault<T> for RustDefault
where
	T: [const] Default,
{
	type Value = T;

	#[inline(always)]
	fn finish(&self, parsed: Option<T>) -> Self::Value { parsed.unwrap_or_default() }
}

/// A flag that takes a parsable value.
pub struct OptionFlag<const NAME: &'static str, const SHORT: u8, P, D = NoDefault, S = NoSuggestions> {
	pub parser: P,
	pub default: D,
	pub description: &'static str,
	pub suggestions: S,
}

const impl<const NAME: &'static str, const SHORT: u8, P> OptionFlag<NAME, SHORT, P> {
	#[inline(always)]
	pub fn new(parser: P, description: &'static str) -> Self {
		Self {
			parser,
			default: NoDefault,
			description,
			suggestions: NoSuggestions,
		}
	}

	#[inline(always)]
	pub fn with_default<D>(parser: P, description: &'static str, default: D) -> OptionFlag<NAME, SHORT, P, D>
	where
		P: ArgParser,
		D: Fn() -> P::Output,
	{
		OptionFlag {
			parser,
			default,
			description,
			suggestions: NoSuggestions,
		}
	}
}

const impl<const NAME: &'static str, const SHORT: u8, P, D, S> OptionFlag<NAME, SHORT, P, D, S> {
	#[inline(always)]
	pub fn new_full(parser: P, description: &'static str, default: D, suggestions: S) -> Self {
		Self {
			parser,
			default,
			description,
			suggestions,
		}
	}
}

/// A flag that is either present or absent, in the form of `--name` or `-n`.
pub struct SwitchFlag<const NAME: &'static str, const SHORT: u8> {
	pub description: &'static str,
}

const impl<const NAME: &'static str, const SHORT: u8> SwitchFlag<NAME, SHORT> {
	pub fn new(description: &'static str) -> Self { Self { description } }
}

/// A flag spelling from the input. Constructed once, before matching the specs.
#[derive(Clone, Copy)]
pub struct FlagToken<'a> {
	/// The original token from the input, including leading dashes and any inline value.
	pub token: &'a str,
	/// The flag name, without the leading dashes or any inline value.
	pub name: &'a str,
	/// The unparsed inline value for flags of the form `--name=value` or `-n=value`.
	pub inline: Option<&'a str>,
	/// Whether the flag was spelled with a single dash (short) or double dash (long).
	pub short: bool,
}

impl<'a> FlagToken<'a> {
	#[inline(always)]
	pub fn new(token: &'a str) -> Option<Self> {
		let (name, short) = token.strip_prefix("--").map(|s| (s, false)).or_else(|| token.strip_prefix('-').map(|s| (s, true)))?;
		if name.is_empty() {
			return None;
		}
		let (name, inline) = name.split_once('=').map_or((name, None), |(n, v)| (n, Some(v)));
		Some(Self { token, name, inline, short })
	}

	#[inline(always)]
	const fn matches<const NAME: &'static str, const SHORT: u8>(self) -> bool {
		if self.short {
			SHORT != NO_SHORT && self.name.len() == 1 && self.name.as_bytes()[0] == SHORT
		} else {
			self.name == NAME
		}
	}

	#[inline(always)]
	fn duplicate(self) -> CommandError { CommandError::DuplicateFlag(self.token.to_owned()) }

	#[inline(always)]
	fn missing(self) -> CommandError { CommandError::MissingFlagValue(self.token.to_owned()) }
}

// region FlagParser

/// Parsing for an individual flag or a nonempty tuple of flags.
///
/// `try_parse` returns the consumed token count on a spelling match. Only a
/// spelling mismatch returns `None`; errors from a matched flag are terminal.
pub const trait FlagParser {
	type State;
	type Values;

	/// Returns the initial state for parsing this flag or tuple of flags.
	fn initial_state(&self) -> Self::State;

	/// Attempts to parse a flag spelling and its optional value, updating the state.
	fn try_parse(&self, flag: FlagToken<'_>, next: Option<&str>, state: &mut Self::State) -> Result<Option<usize>, CommandError>;

	/// Finalizes the state into the output values after all flags have been parsed.
	fn finish(&self, state: Self::State) -> Self::Values;

	/// Writes the help text for this flag or tuple of flags into the output string.
	fn write_help(&self, output: &mut String);
}

/// Delegating implementation for references.
const impl<F> FlagParser for &F
where
	F: [const] FlagParser,
{
	type State = F::State;
	type Values = F::Values;

	#[inline(always)]
	fn initial_state(&self) -> Self::State { (**self).initial_state() }

	#[inline(always)]
	fn try_parse(&self, flag: FlagToken<'_>, next: Option<&str>, state: &mut Self::State) -> Result<Option<usize>, CommandError> { (**self).try_parse(flag, next, state) }

	#[inline(always)]
	fn finish(&self, state: Self::State) -> Self::Values { (**self).finish(state) }

	#[inline(always)]
	fn write_help(&self, output: &mut String) { (**self).write_help(output) }
}

impl<const NAME: &'static str, const SHORT: u8, P, D, S> FlagParser for OptionFlag<NAME, SHORT, P, D, S>
where
	P: ArgParser,
	P::Error: std::fmt::Display,
	D: FlagDefault<P::Output>,
{
	type State = Option<P::Output>;
	type Values = FlagValue<NAME, D::Value>;

	#[inline(always)]
	fn initial_state(&self) -> Self::State { None }

	#[inline(always)]
	fn try_parse(&self, flag: FlagToken<'_>, next: Option<&str>, state: &mut Self::State) -> Result<Option<usize>, CommandError> {
		if !flag.matches::<NAME, SHORT>() {
			return Ok(None);
		}
		if state.is_some() {
			return Err(flag.duplicate());
		}
		let (value, consumed) = match flag.inline {
			Some(value) => (value, 1),
			None => (next.filter(|value| !value.starts_with('-')).ok_or_else(|| flag.missing())?, 2),
		};
		*state = Some(self.parser.parse(value).map_err(|error| CommandError::InvalidFlagValue {
			name: NAME,
			value: value.to_owned(),
			reason: error.to_string(),
		})?);
		Ok(Some(consumed))
	}

	#[inline(always)]
	fn finish(&self, state: Self::State) -> Self::Values { FlagValue(self.default.finish(state)) }

	#[inline(always)]
	fn write_help(&self, output: &mut String) { crate::inspect::write_flag_help::<NAME, SHORT>(output, Some(crate::inspect::argument_type_name::<P::Output>()), self.description); }
}

impl<const NAME: &'static str, const SHORT: u8> FlagParser for SwitchFlag<NAME, SHORT> {
	type State = bool;
	type Values = FlagValue<NAME, bool>;

	#[inline(always)]
	fn initial_state(&self) -> bool { false }

	#[inline(always)]
	fn try_parse(&self, flag: FlagToken<'_>, _: Option<&str>, state: &mut bool) -> Result<Option<usize>, CommandError> {
		if !flag.matches::<NAME, SHORT>() {
			return Ok(None);
		}
		if *state {
			return Err(flag.duplicate());
		}
		if flag.inline.is_some() {
			return Err(CommandError::UnexpectedFlagValue(flag.token.to_owned()));
		}
		*state = true;
		Ok(Some(1))
	}

	#[inline(always)]
	fn finish(&self, state: bool) -> Self::Values { FlagValue(state) }

	#[inline(always)]
	fn write_help(&self, output: &mut String) { crate::inspect::write_flag_help::<NAME, SHORT>(output, None, self.description); }
}

// endregion

pub(crate) const HELP_FLAG: SwitchFlag<"help", b'\0'> = SwitchFlag::new("Show help for the selected command");

/// Borrow retained tokens; the source and parsing state remain owned by Root.
pub(crate) fn strip_flags<'a, S, F>(flags: &F, source: &'a S, state: &mut F::State) -> Result<Vec<&'a str>, CommandError>
where
	S: InputSource,
	F: FlagParser,
{
	let mut remaining = Vec::with_capacity(source.len());
	let mut index = 0;
	while let Some(token) = source.get(index) {
		if token == "--" {
			index += 1;
			while let Some(token) = source.get(index) {
				remaining.push(token);
				index += 1;
			}
			break;
		}
		if let Some(flag) = FlagToken::new(token) {
			index += flags.try_parse(flag, source.get(index + 1), state)?.ok_or_else(|| CommandError::UnknownFlag(token.to_owned()))?;
		} else {
			remaining.push(token);
			index += 1;
		}
	}
	Ok(remaining)
}

/// Control flow for completing one flag occurrence.
pub enum FlagCompletionResult<'a> {
	Unmatched,
	Consumed(usize),
	Candidates(Vec<Cow<'a, str>>),
}

fn suggest_flag_names<const NAME: &'static str, const SHORT: u8>(prefix: &str, output: &mut Vec<Cow<'_, str>>) {
	let long = format!("--{NAME}");
	if long.starts_with(prefix) {
		output.push(Cow::Owned(long));
	}

	if SHORT != NO_SHORT {
		let short = format!("-{}", char::from(SHORT));
		if short.starts_with(prefix) {
			output.push(Cow::Owned(short));
		}
	}
}

// region FlagCompletion

#[cfg(not(feature = "async-suggestions"))]
/// Completion of a flag occurrence.
///
/// Completed values are parsed immediately; only `value_prefix` is unfinished and may invoke a suggestion provider.
pub trait FlagCompletion<Ctx>: FlagParser {
	/// Attempts to complete a flag spelling, its optional value and any suggestions, updating the state.
	fn try_complete<'c>(&'c self, ctx: &'c Ctx, flag: FlagToken<'_>, next: Option<&str>, value_prefix: Option<&str>, state: &mut Self::State) -> Result<FlagCompletionResult<'c>, CommandError>;

	/// Suggests flag names for this flag or tuple of flags, if the state indicates the flag has not been parsed yet.
	fn suggest_names(&self, state: &Self::State, prefix: &str, output: &mut Vec<Cow<'_, str>>);
}

#[cfg(not(feature = "async-suggestions"))]
impl<Ctx, const NAME: &'static str, const SHORT: u8, P, D, S> FlagCompletion<Ctx> for OptionFlag<NAME, SHORT, P, D, S>
where
	P: ArgParser,
	P::Error: std::fmt::Display,
	D: FlagDefault<P::Output>,
	S: SuggestionProvider<Ctx>,
{
	#[inline(always)]
	fn try_complete<'c>(&'c self, ctx: &'c Ctx, flag: FlagToken<'_>, next: Option<&str>, value_prefix: Option<&str>, state: &mut Self::State) -> Result<FlagCompletionResult<'c>, CommandError> {
		if !flag.matches::<NAME, SHORT>() {
			return Ok(FlagCompletionResult::Unmatched);
		}

		if state.is_some() {
			return Err(flag.duplicate());
		}

		if let Some(prefix) = value_prefix {
			if flag.inline.is_none() && prefix.starts_with('-') {
				return Err(flag.missing());
			}

			let values = self.suggestions.suggest(ctx, prefix);
			let values = values.into_iter().filter(|value| value.starts_with(prefix));

			let candidates = if flag.inline.is_some() {
				let spelling = flag.token.split_once('=').expect("inline value has an equals sign").0;
				values.map(|value| Cow::Owned(format!("{spelling}={value}"))).collect()
			} else {
				values.collect()
			};
			return Ok(FlagCompletionResult::Candidates(candidates));
		}

		self.try_parse(flag, next, state).map(|consumed| match consumed {
			Some(consumed) => FlagCompletionResult::Consumed(consumed),
			None => FlagCompletionResult::Unmatched,
		})
	}

	#[inline(always)]
	fn suggest_names(&self, state: &Self::State, prefix: &str, output: &mut Vec<Cow<'_, str>>) {
		if state.is_none() {
			suggest_flag_names::<NAME, SHORT>(prefix, output);
		}
	}
}

#[cfg(not(feature = "async-suggestions"))]
impl<Ctx, const NAME: &'static str, const SHORT: u8> FlagCompletion<Ctx> for SwitchFlag<NAME, SHORT> {
	#[inline(always)]
	fn try_complete<'c>(&'c self, _: &'c Ctx, flag: FlagToken<'_>, next: Option<&str>, _: Option<&str>, state: &mut Self::State) -> Result<FlagCompletionResult<'c>, CommandError> {
		self.try_parse(flag, next, state).map(|consumed| match consumed {
			Some(consumed) => FlagCompletionResult::Consumed(consumed),
			None => FlagCompletionResult::Unmatched,
		})
	}

	#[inline(always)]
	fn suggest_names(&self, state: &bool, prefix: &str, output: &mut Vec<Cow<'_, str>>) {
		if !state {
			suggest_flag_names::<NAME, SHORT>(prefix, output);
		}
	}
}

#[cfg(feature = "async-suggestions")]
/// Completion of a flag occurrence.
///
/// Completed values are parsed immediately; only `value_prefix` is unfinished and may invoke a suggestion provider.
pub trait FlagCompletion<Ctx>: FlagParser + Sync
where
	Ctx: Sync,
{
	/// Attempts to complete a flag spelling, its optional value and any suggestions, updating the state.
	fn try_complete<'c>(
		&'c self,
		ctx: &'c Ctx,
		flag: FlagToken<'_>,
		next: Option<&str>,
		value_prefix: Option<&str>,
		state: &mut Self::State,
	) -> impl Future<Output = Result<FlagCompletionResult<'c>, CommandError>> + Send;

	/// Suggests flag names for this flag or tuple of flags, if the state indicates the flag has not been parsed yet.
	fn suggest_names(&self, state: &Self::State, prefix: &str, output: &mut Vec<Cow<'_, str>>);
}

#[cfg(feature = "async-suggestions")]
impl<Ctx, const NAME: &'static str, const SHORT: u8, P, D, S> FlagCompletion<Ctx> for OptionFlag<NAME, SHORT, P, D, S>
where
	P: ArgParser + Sync,
	P::Output: Send,
	P::Error: std::fmt::Display,
	D: FlagDefault<P::Output> + Sync,
	S: SuggestionProvider<Ctx>,
	Ctx: Sync,
{
	#[inline(always)]
	fn try_complete<'c>(
		&'c self,
		ctx: &'c Ctx,
		flag: FlagToken<'_>,
		next: Option<&str>,
		value_prefix: Option<&str>,
		state: &mut Self::State,
	) -> impl Future<Output = Result<FlagCompletionResult<'c>, CommandError>> + Send {
		async move {
			if !flag.matches::<NAME, SHORT>() {
				return Ok(FlagCompletionResult::Unmatched);
			}

			if state.is_some() {
				return Err(flag.duplicate());
			}

			if let Some(prefix) = value_prefix {
				if flag.inline.is_none() && prefix.starts_with('-') {
					return Err(flag.missing());
				}
				let values = self.suggestions.suggest(ctx, prefix).await;
				let values = values.into_iter().filter(|value| value.starts_with(prefix));
				let candidates = if flag.inline.is_some() {
					let spelling = flag.token.split_once('=').expect("inline value has an equals sign").0;
					values.map(|value| Cow::Owned(format!("{spelling}={value}"))).collect()
				} else {
					values.collect()
				};
				return Ok(FlagCompletionResult::Candidates(candidates));
			}

			self.try_parse(flag, next, state).map(|consumed| match consumed {
				Some(consumed) => FlagCompletionResult::Consumed(consumed),
				None => FlagCompletionResult::Unmatched,
			})
		}
	}

	#[inline(always)]
	fn suggest_names(&self, state: &Self::State, prefix: &str, output: &mut Vec<Cow<'_, str>>) {
		if state.is_none() {
			suggest_flag_names::<NAME, SHORT>(prefix, output);
		}
	}
}

#[cfg(feature = "async-suggestions")]
impl<Ctx, const NAME: &'static str, const SHORT: u8> FlagCompletion<Ctx> for SwitchFlag<NAME, SHORT>
where
	Ctx: Sync,
{
	#[inline(always)]
	fn try_complete<'c>(
		&'c self,
		_: &'c Ctx,
		flag: FlagToken<'_>,
		next: Option<&str>,
		_: Option<&str>,
		state: &mut Self::State,
	) -> impl Future<Output = Result<FlagCompletionResult<'c>, CommandError>> + Send {
		async move {
			self.try_parse(flag, next, state).map(|consumed| match consumed {
				Some(consumed) => FlagCompletionResult::Consumed(consumed),
				None => FlagCompletionResult::Unmatched,
			})
		}
	}

	#[inline(always)]
	fn suggest_names(&self, state: &bool, prefix: &str, output: &mut Vec<Cow<'_, str>>) {
		if !state {
			suggest_flag_names::<NAME, SHORT>(prefix, output);
		}
	}
}

// endregion FlagCompletion

pub struct FlagIndex<const N: usize>;
internal_macros::impl_flag_tuples!(25);

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn retained_tokens_borrow_the_original_storage() {
		let source = ["first".to_owned(), "--verbose".to_owned(), "".to_owned(), "--".to_owned(), "--literal".to_owned()];
		let flags = (SwitchFlag::<"verbose", b'v'>::new(""),);
		let mut state = flags.initial_state();
		let remaining = strip_flags(&flags, &source, &mut state).unwrap();
		assert_eq!(remaining, ["first", "", "--literal"]);
		for (token, index) in remaining.iter().zip([0, 2, 4]) {
			assert_eq!(token.as_ptr(), source[index].as_ptr());
		}
		assert!(state.0);
	}
}
