use std::{
	convert::Infallible,
	num::{
		NonZeroI8,
		NonZeroI16,
		NonZeroI32,
		NonZeroI64,
		NonZeroI128,
		NonZeroIsize,
		NonZeroU8,
		NonZeroU16,
		NonZeroU32,
		NonZeroU64,
		NonZeroU128,
		NonZeroUsize,
	},
	path::PathBuf,
};

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
	#[error("failed to parse integer: {0}")]
	ParseIntError(#[from] std::num::ParseIntError),
	#[error("failed to parse float: {0}")]
	ParseFloatError(#[from] std::num::ParseFloatError),
	#[error("expected 'true' or 'false', got '{0}'")]
	InvalidBool(String),
	#[error("invalid value: {0}")]
	InvalidValue(String),
}

pub trait ArgParser {
	type Error;
	type Output;

	fn parse(&self, input: &str) -> Result<Self::Output, Self::Error>;
}

pub struct StringParser;

const impl Default for StringParser {
	#[inline(always)]
	fn default() -> Self { Self }
}

impl ArgParser for StringParser {
	type Error = Infallible;
	type Output = String;

	#[inline(always)]
	fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> { Ok(input.to_owned()) }
}

macro_rules! impl_int_parser {
    ($($ty:ty => $name:ident),* $(,)?) => {
        $(
			#[doc = concat!("Strict parser for `", stringify!($ty), "`.")]
            pub struct $name;

            const impl Default for $name {
	            #[inline(always)]
				fn default() -> Self { Self }
            }

            impl ArgParser for $name {
                type Output = $ty;
                type Error = ParseError;

                #[inline(always)]
                fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> {
                    input.parse().map_err(ParseError::ParseIntError)
                }
            }
        )*
    };
}

impl_int_parser!(
	i8 => I8Parser,
	i16 => I16Parser,
	i32 => I32Parser,
	i64 => I64Parser,
	i128 => I128Parser,
	isize => IsizeParser,
	u8 => U8Parser,
	u16 => U16Parser,
	u32 => U32Parser,
	u64 => U64Parser,
	u128 => U128Parser,
	usize => UsizeParser,
	NonZeroU8 => NonZeroU8Parser,
	NonZeroU16 => NonZeroU16Parser,
	NonZeroU32 => NonZeroU32Parser,
	NonZeroU64 => NonZeroU64Parser,
	NonZeroU128 => NonZeroU128Parser,
	NonZeroUsize => NonZeroUsizeParser,
	NonZeroI8 => NonZeroI8Parser,
	NonZeroI16 => NonZeroI16Parser,
	NonZeroI32 => NonZeroI32Parser,
	NonZeroI64 => NonZeroI64Parser,
	NonZeroI128 => NonZeroI128Parser,
	NonZeroIsize => NonZeroIsizeParser,
);

macro_rules! impl_float_parser {
    ($($ty:ty => $name:ident),* $(,)?) => {
        $(
			#[doc = concat!("Strict parser for `", stringify!($ty), "`.")]
            pub struct $name;

            const impl Default for $name {
	            #[inline(always)]
				fn default() -> Self { $name }
			}

            impl ArgParser for $name {
                type Output = $ty;
                type Error = ParseError;

                #[inline(always)]
                fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> {
                    input.parse().map_err(ParseError::ParseFloatError)
                }
            }
        )*
    };
}

impl_float_parser!(
	f32 => F32Parser,
	f64 => F64Parser,
);

/// Strict, case-sensitive parser for `bool` values.
///
/// `true` and `false` are the only valid inputs. Any other input will result in an error.
pub struct BoolParser;

const impl Default for BoolParser {
	#[inline(always)]
	fn default() -> Self { Self }
}

impl ArgParser for BoolParser {
	type Error = ParseError;
	type Output = bool;

	#[inline(always)]
	fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> {
		match input {
			"true" => Ok(true),
			"false" => Ok(false),
			value => Err(ParseError::InvalidBool(value.to_owned())),
		}
	}
}

/// Strict parser for single `char`s.
///
/// Returns an error if the input contains less or more than one character.
pub struct CharParser;

const impl Default for CharParser {
	#[inline(always)]
	fn default() -> Self { Self }
}

impl ArgParser for CharParser {
	type Error = ParseError;
	type Output = char;

	#[inline(always)]
	fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> {
		let mut chars = input.chars();
		match chars.next() {
			Some(c) => match chars.next() {
				None => Ok(c),
				Some(_) => Err(ParseError::InvalidValue(input.to_owned())),
			},
			None => Err(ParseError::InvalidValue(input.to_owned())),
		}
	}
}

/// Basic `PathBuf` parser that does not perform any validation or normalization.
///
/// The file at the path may or may not exist, and the path may be relative or absolute.
///
/// Create your own parser if you need to validate or normalize the path.
pub struct PathParser;

const impl Default for PathParser {
	#[inline(always)]
	fn default() -> Self { Self }
}

impl ArgParser for PathParser {
	type Error = Infallible;
	type Output = PathBuf;

	#[inline(always)]
	fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> { Ok(PathBuf::from(input)) }
}
