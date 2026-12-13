use std::env::{
	Args,
	ArgsOs,
};

use crate::{
	IntoDispatchError,
	error::InputError,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
	pub offset: usize,
}

/// Command input from a source of tokens.
#[derive(Debug)]
pub struct Input<Source>
where
	Source: InputSource,
{
	source: Source,
	pub offset: usize,
}

impl<Source: InputSource> Input<Source> {
	pub fn into_source(self) -> Source { self.source }
}

const impl<Source> Input<Source>
where
	Source: [const] InputSource,
{
	#[inline(always)]
	pub fn new(source: Source) -> Self { Self { source, offset: 0 } }

	/// Returns a checkpoint of the current input offset, which can be used to restore the offset later.
	#[inline(always)]
	pub fn checkpoint(&self) -> Checkpoint { Checkpoint { offset: self.offset } }

	/// Restores the input offset to a previously saved checkpoint.
	#[inline(always)]
	pub fn restore(&mut self, checkpoint: Checkpoint) { self.offset = checkpoint.offset; }

	/// Returns whether there are remaining tokens in the input source from the current offset.
	#[inline(always)]
	pub fn has_remaining(&self) -> bool { self.source.has_remaining(self.offset) }

	/// Returns whether the input source has no tokens. This is different from `has_remaining`, as it checks the entire input source, not just the range `[current_offset..]`.
	#[inline(always)]
	pub fn is_empty(&self) -> bool { self.source.is_empty() }

	/// Returns the token at the given offset, or `None` if the offset is out of bounds.
	#[inline(always)]
	pub fn get(&self, offset: usize) -> Option<&str> { self.source.get(offset) }

	/// Returns the next token in the input source, or `None` if there are no more tokens.
	#[inline(always)]
	pub fn peek<'a, 'b>(&'a self) -> Option<&'b str>
	where
		'a: 'b,
	{
		self.source.get(self.offset)
	}

	/// Returns the remaining tokens from the current offset, or `None` if there are no more tokens.
	#[inline(always)]
	pub fn remaining_tokens(&self) -> Option<impl IntoIterator<Item = &str>> { self.remaining_tokens_at(self.offset) }

	/// Returns the remaining tokens from the given offset, or `None` if there are no more tokens.
	#[inline(always)]
	pub fn remaining_tokens_at(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> {
		// The impl is left to the source, as the source may have more efficient ways to get the remaining rather than just iterating over offset..len and calling get on each
		self.source.remaining_tokens(offset)
	}

	/// Returns the number of tokens in the input source.
	#[inline(always)]
	pub fn len(&self) -> usize { self.source.len() }

	/// Advances the current offset by the given count.
	#[inline(always)]
	pub fn advance(&mut self, count: usize) { self.offset += count; }

	/// Advances the offset and returns the next token, or `None` if there are no more tokens.
	#[inline(always)]
	pub fn next_token(&mut self) -> Option<&str> {
		let token = self.source.get(self.offset);
		if token.is_some() {
			self.offset += 1;
		}
		token
	}
}

pub const trait SourceType {}

pub struct SliceLike;
const impl SourceType for SliceLike {}
pub struct Unknown;
const impl SourceType for Unknown {}

struct RemainingTokens<'a, S: InputSource + ?Sized> {
	source: &'a S,
	offset: usize,
	end: usize,
}

impl<'a, S: InputSource + ?Sized> Iterator for RemainingTokens<'a, S> {
	type Item = &'a str;

	#[inline(always)]
	fn next(&mut self) -> Option<Self::Item> {
		while self.offset < self.end {
			let offset = self.offset;
			self.offset += 1;
			if let Some(token) = self.source.get(offset) {
				return Some(token);
			}
		}
		None
	}
}

/// Represents a source of input for the command parser.
/// The input source needs to allow for retrieving tokens at a given offset (random access) and the len of inputs.
/// The input source impl may be the owner, or simply a reference to the underlying data.
/// The input source is expected to be immutable, and the parser will maintain its own offset into the input source.
pub const trait InputSource {
	type Type: SourceType = Unknown;

	/// Returns the token at the given offset, or `None` if the offset is out of bounds.
	fn get(&self, offset: usize) -> Option<&str>;

	/// Returns the number of tokens in the input source.
	fn len(&self) -> usize;

	/// Returns the tokens at the given offset until the end of the input source, or `None` if the offset is out of bounds.
	#[inline(always)]
	fn remaining_tokens(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> {
		if self.has_remaining(offset) {
			Some(RemainingTokens {
				source: self,
				offset,
				end: self.len(),
			})
		} else {
			None
		}
	}

	/// Whether the input source has no tokens.
	#[inline(always)]
	fn is_empty(&self) -> bool { self.len() == 0 }

	/// Returns the next token in the input source, or `None` if there are no more tokens.
	#[inline(always)]
	fn has_remaining(&self, offset: usize) -> bool { offset < self.len() }
}

/// Represents an input source that can be converted into a slice of string slices (`&[&str]`).
/// This is mainly for optimization purposes in suggestions, as it allows the parser to work with a slice of string slices directly, rather than having to construct an iterator and collect into a vec to have access to a range of tokens.
///
/// Since most of the default InputSources use a Vec or slice of `&str`, this trait is implemented for those types. String-based input sources have to go through the default iterator-based impl.
pub const trait SliceInputSource: InputSource<Type = SliceLike> {
	fn as_slice(&self) -> &[&str];
}

const impl SliceInputSource for [&str] {
	#[inline(always)]
	fn as_slice(&self) -> &[&str] { &self }
}

const impl SliceInputSource for Vec<&str> {
	#[inline(always)]
	fn as_slice(&self) -> &[&str] { self.as_slice() }
}

const impl<const N: usize> SliceInputSource for [&str; N] {
	#[inline(always)]
	fn as_slice(&self) -> &[&str] { self.as_slice() }
}

// Reference impl
const impl<T> SliceInputSource for &T
where
	T: [const] SliceInputSource,
{
	#[inline(always)]
	fn as_slice(&self) -> &[&str] { (**self).as_slice() }
}

// region InputSource impls
const impl<T, const N: usize> InputSource for [T; N]
where
	T: [const] AsRef<str>,
	for<'a> &'a [T]: [const] IntoIterator<Item = &'a T>,
	for<'a> <&'a [T] as IntoIterator>::IntoIter: [const] Iterator,
{
	type Type = SliceLike;

	#[inline(always)]
	fn get(&self, offset: usize) -> Option<&str> { InputSource::get(self.as_slice(), offset) }

	#[inline(always)]
	fn len(&self) -> usize { N }

	#[inline(always)]
	fn remaining_tokens(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> { InputSource::remaining_tokens(self.as_slice(), offset) }
}

const impl<T> InputSource for [T]
where
	T: [const] AsRef<str>,
	for<'a> &'a [T]: [const] IntoIterator<Item = &'a T>,
	for<'a> <&'a [T] as IntoIterator>::IntoIter: [const] Iterator,
{
	type Type = SliceLike;

	#[inline(always)]
	fn get(&self, offset: usize) -> Option<&str> { <[T]>::get(self, offset).map(AsRef::as_ref) }

	#[inline(always)]
	fn len(&self) -> usize { <[T]>::len(self) }

	#[inline(always)]
	fn remaining_tokens(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> {
		if offset >= self.len() {
			None
		} else {
			match <[T]>::get(self, offset..) {
				Some(s) => Some(s.into_iter().map(AsRef::as_ref)),
				None => None,
			}
		}
	}
}

const impl<T> InputSource for Vec<T>
where
	T: [const] AsRef<str>,
	for<'a> &'a [T]: [const] IntoIterator<Item = &'a T>,
	for<'a> <&'a [T] as IntoIterator>::IntoIter: [const] Iterator,
{
	type Type = SliceLike;

	#[inline(always)]
	fn get(&self, offset: usize) -> Option<&str> { InputSource::get(self.as_slice(), offset) }

	#[inline(always)]
	fn len(&self) -> usize { Vec::len(self) }

	#[inline(always)]
	fn remaining_tokens(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> { InputSource::remaining_tokens(self.as_slice(), offset) }
}

// Reference impl
const impl<T> InputSource for &T
where
	T: [const] InputSource + ?Sized,
{
	type Type = T::Type;

	#[inline(always)]
	fn get(&self, offset: usize) -> Option<&str> { (**self).get(offset) }

	#[inline(always)]
	fn len(&self) -> usize { (**self).len() }

	#[inline(always)]
	fn remaining_tokens(&self, offset: usize) -> Option<impl IntoIterator<Item = &str>> { (**self).remaining_tokens(offset) }
}
// endregion

/// Convenience trait for types that can be converted into an input source.
///
/// Implementation strategies:
/// - Direct String or &str inputs are split on whitespace and collected into a Vec<String> or Vec<&str> respectively.
/// - Vec and slice inputs with AsRef<str> items are passed through as-is, as they already implement InputSource.
/// - **In the case of command-line arguments, the first argument is skipped as it is the application's name and not considered part of the command input.**
pub const trait IntoInputSource {
	type Source: [const] InputSource;
	type Error: IntoDispatchError;

	/// Converts the input into an input source, which can be used by the command parser.
	fn into_input_source(self) -> Result<Self::Source, Self::Error>;

	/// Converts input for suggestions, preserving an empty current token after trailing whitespace.
	/// By default, pre-tokenized inputs use the same tokens as command dispatch.
	#[inline(always)]
	fn into_suggestion_source(self) -> Result<Self::Source, Self::Error>
	where
		Self: Sized,
	{
		self.into_input_source()
	}
}

// region  IntoInputSource impls

// Command-line argument impls
impl IntoInputSource for Args {
	type Error = !;
	type Source = Vec<String>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Vec<String>, Self::Error> { Ok(self.skip(1).collect()) }
}

impl IntoInputSource for ArgsOs {
	type Error = InputError;
	type Source = Vec<String>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Self::Source, Self::Error> { self.skip(1).map(|s| s.into_string().map_err(InputError::InvalidUtf8)).collect() }
}

#[cfg(feature = "argv")]
impl IntoInputSource for argv::Iter {
	type Error = InputError;
	type Source = Vec<&'static str>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Self::Source, Self::Error> { self.skip(1).map(|s| s.to_str().ok_or_else(|| InputError::InvalidUtf8(s.to_owned()))).collect() }
}

// Whitespace-splitting impls
impl IntoInputSource for String {
	type Error = !;
	type Source = Vec<String>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Vec<String>, Self::Error> { Ok(self.split_ascii_whitespace().map(|s| s.to_string()).collect()) }

	#[inline(always)]
	fn into_suggestion_source(self) -> Result<Self::Source, Self::Error> {
		let trailing_whitespace = self.chars().last().is_some_and(char::is_whitespace);
		let mut tokens: Vec<String> = self.split_ascii_whitespace().map(str::to_owned).collect();
		if trailing_whitespace {
			tokens.push(String::new());
		}
		Ok(tokens)
	}
}

impl<'a> IntoInputSource for &'a String {
	type Error = !;
	type Source = Vec<&'a str>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Self::Source, Self::Error> { Ok(self.split_ascii_whitespace().collect()) }

	#[inline(always)]
	fn into_suggestion_source(self) -> Result<Self::Source, Self::Error> { Ok(suggestion_tokens(self)) }
}

impl<'a> IntoInputSource for &'a str {
	type Error = !;
	type Source = Vec<&'a str>;

	#[inline(always)]
	fn into_input_source(self) -> Result<Self::Source, Self::Error> { Ok(self.split_ascii_whitespace().collect()) }

	#[inline(always)]
	fn into_suggestion_source(self) -> Result<Self::Source, Self::Error> { Ok(suggestion_tokens(self)) }
}

#[inline(always)]
fn suggestion_tokens(input: &str) -> Vec<&str> {
	let mut tokens: Vec<&str> = input.split_ascii_whitespace().collect();
	if input.as_bytes().last().is_some_and(u8::is_ascii_whitespace) {
		tokens.push("");
	}
	tokens
}

// Reflexive impl for any type that implements InputSource, so that it can be used directly as an input source.
impl<T> IntoInputSource for T
where
	T: InputSource,
{
	type Error = !;
	type Source = T;

	#[inline(always)]
	fn into_input_source(self) -> Result<Self::Source, Self::Error> { Ok(self) }
}

// endregion
