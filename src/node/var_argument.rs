use std::{
	borrow::Cow,
	fmt::{
		Display,
		Write,
	},
};

use crate::{
	ArgParser,
	ArgumentKind,
	DEFAULT_DESCRIPTION,
	DispatchError,
	ExecutableNode,
	Executor,
	HeadInspect,
	Input,
	InputSource,
	InspectableNode,
	InspectionError,
	IntoDispatchError,
	NoSuggestions,
	NodeInspector,
	NodeMetadata,
	RecoverableError,
	SuggestibleNode,
	SuggestionProvider,
	WriteNode,
};

/// A terminal argument that parses one or more remaining tokens into a vector.
///
/// A failure before the first value permits sibling matching. Once a value has
/// matched, subsequent parse failures are fatal. The executor is called only
/// after every remaining token has parsed successfully.
pub struct VarArgument<const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str = "", Suggester = NoSuggestions> {
	parser: Parser,
	executor: F,
	suggester: Suggester,
}

const impl<const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str> VarArgument<NAME, Parser, F, DESCRIPTION> {
	#[inline(always)]
	pub fn new(parser: Parser, executor: F) -> Self {
		Self {
			parser,
			executor,
			suggester: NoSuggestions,
		}
	}
}

const impl<const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str, Suggester> VarArgument<NAME, Parser, F, DESCRIPTION, Suggester> {
	#[inline(always)]
	pub fn with_suggestions(parser: Parser, executor: F, suggester: Suggester) -> Self { Self { parser, executor, suggester } }
}

const impl<const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str, Suggester> Default for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>
where
	Parser: [const] Default,
	F: [const] Default,
	Suggester: [const] Default,
{
	#[inline(always)]
	fn default() -> Self { Self::with_suggestions(Parser::default(), F::default(), Suggester::default()) }
}

impl<const NAME: &'static str, Parser: ArgParser, F, const DESCRIPTION: &'static str, Suggester> NodeMetadata for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester> {
	type Inspect = HeadInspect;
	type Kind = ArgumentKind;
}

impl<const NAME: &'static str, Parser: ArgParser, F, const DESCRIPTION: &'static str, Suggester> WriteNode for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester> {
	#[inline(always)]
	fn write_node<Buf: Write>(buf: &mut Buf) -> core::fmt::Result {
		let value_type = crate::inspect::argument_type_name::<Parser::Output>();
		write!(buf, "<{NAME}: {value_type}>...: {}", if DESCRIPTION.is_empty() { DEFAULT_DESCRIPTION } else { DESCRIPTION })
	}
}

impl<const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str, Suggester> VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>
where
	Parser: ArgParser,
	Parser::Error: Display,
{
	#[inline(always)]
	fn execute_parsed_first<Ctx, Stack, Source>(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack, first: Parser::Output) -> Result<(), DispatchError<Stack>>
	where
		Source: InputSource,
		F: Executor<Ctx, (Box<[Parser::Output]>, Stack)>,
		F::Error: IntoDispatchError,
	{
		let mut values = Vec::with_capacity(input.len() - input.offset);
		values.push(first);
		input.advance(1);
		while let Some(token) = input.peek() {
			let value = self.parser.parse(token).map_err(|error| {
				DispatchError::Fatal(
					RecoverableError::InvalidArgument {
						name: NAME,
						offset: input.offset,
						error: error.to_string(),
					}
					.into_command_error(input),
				)
			})?;
			values.push(value);
			input.advance(1);
		}

		self.executor.run(ctx, (values.into_boxed_slice(), stack)).map_err(IntoDispatchError::into_fatal)
	}
}

impl<Ctx, Stack, Source, const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str, Suggester> ExecutableNode<Ctx, Stack, Source> for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>
where
	Source: InputSource,
	Parser: ArgParser,
	Parser::Error: Display,
	F: Executor<Ctx, (Box<[Parser::Output]>, Stack)>,
	F::Error: IntoDispatchError,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> {
		let Some(token) = input.peek() else {
			return Err(DispatchError::Recoverable(RecoverableError::IncompleteCommand, stack));
		};
		let first = match self.parser.parse(token) {
			Ok(value) => value,
			Err(error) => {
				return Err(DispatchError::Recoverable(
					RecoverableError::InvalidArgument {
						name: NAME,
						offset: input.offset,
						error: error.to_string(),
					},
					stack,
				))
			}
		};
		self.execute_parsed_first(ctx, input, stack, first)
	}

	#[inline(always)]
	fn execute_or_tail<Tail>(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack, tail: &Tail) -> Result<(), DispatchError<Stack>>
	where
		Tail: ExecutableNode<Ctx, Stack, Source>,
	{
		let Some(token) = input.peek() else {
			return tail.execute(ctx, input, stack);
		};
		match self.parser.parse(token) {
			Ok(first) => self.execute_parsed_first(ctx, input, stack, first),
			Err(_) => tail.execute(ctx, input, stack),
		}
	}
}

impl<Source: InputSource, const NAME: &'static str, Parser: ArgParser, F, const DESCRIPTION: &'static str, Suggester> InspectableNode<Source> for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester> {
	#[inline(always)]
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> {
		while let Some(token) = input.peek() {
			if self.parser.parse(token).is_err() {
				break;
			}
			input.advance(1);
		}
		inspector.inspect::<Self>()
	}
}

#[cfg(not(feature = "async-suggestions"))]
impl<Ctx, const NAME: &'static str, Parser: ArgParser, F, const DESCRIPTION: &'static str, Suggester: SuggestionProvider<Ctx>> SuggestibleNode<Ctx>
	for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) {
		if completed.iter().all(|token| self.parser.parse(token).is_ok()) {
			output.extend(self.suggester.suggest(context, prefix));
		}
	}
}

#[cfg(feature = "async-suggestions")]
impl<Ctx: Sync, const NAME: &'static str, Parser: ArgParser + Sync, F: Sync, const DESCRIPTION: &'static str, Suggester: SuggestionProvider<Ctx>> SuggestibleNode<Ctx>
	for VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) -> impl Future<Output = ()> + Send {
		async move {
			if completed.iter().all(|token| self.parser.parse(token).is_ok()) {
				output.extend(self.suggester.suggest(context, prefix).await);
			}
		}
	}
}
