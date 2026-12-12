use std::borrow::Cow;

use crate::{
	Argument,
	BothInspect,
	Checkpoint,
	CombineInspect,
	DispatchError,
	ExecutableNode,
	HeadInspect,
	Input,
	InputSource,
	InspectMissingChild,
	InspectableNode,
	InspectionError,
	Literal,
	LiteralAliases,
	NodeInspector,
	NodeKind,
	NodeMetadata,
	NoneInspect,
	SuggestibleNode,
	TailInspect,
	VarArgument,
};

/// A node that has 2 child nodes.
///
/// This is the main building block of a command tree, allowing for branching between different command paths.
pub struct Choice<Head, Tail> {
	head: Head,
	tail: Tail,
}

const impl<Head, Tail> Choice<Head, Tail>
where
	Head: NodeMetadata,
	Tail: NodeMetadata,
{
	#[inline(always)]
	pub fn new(head: Head, tail: Tail) -> Self { Self { head, tail } }
}

const impl<Head, Tail> Default for Choice<Head, Tail>
where
	Head: [const] Default + NodeMetadata,
	Tail: [const] Default + NodeMetadata,
{
	#[inline(always)]
	fn default() -> Self { Self::new(Head::default(), Tail::default()) }
}

impl<Head, Tail> NodeMetadata for Choice<Head, Tail>
where
	Head: NodeMetadata,
	Tail: NodeMetadata,
	<Head as NodeMetadata>::Inspect: CombineInspect<<Tail as NodeMetadata>::Inspect>,
{
	type Inspect = <<Head as NodeMetadata>::Inspect as CombineInspect<<Tail as NodeMetadata>::Inspect>>::Output;
	type Kind = ChoiceKind;

	const EXECUTABLE_WITHOUT_INPUT: bool = Head::EXECUTABLE_WITHOUT_INPUT || Tail::EXECUTABLE_WITHOUT_INPUT;
}

/// A choice whose missing-input inspection follows each branch's own kind.
pub struct ChoiceKind;

impl NodeKind for ChoiceKind {}

impl<Head, Tail, Source> InspectMissingChild<Choice<Head, Tail>, Source> for ChoiceKind
where
	Source: InputSource,
	Head: NodeMetadata,
	Tail: NodeMetadata,
	Head::Kind: InspectMissingChild<Head, Source>,
	Tail::Kind: InspectMissingChild<Tail, Source>,
{
	#[inline(always)]
	fn inspect_missing(child: &Choice<Head, Tail>, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> {
		Head::Kind::inspect_missing(&child.head, inspector, input)?;
		Tail::Kind::inspect_missing(&child.tail, inspector, input)
	}
}

impl<Ctx, Stack, Source, Head, Tail> ExecutableNode<Ctx, Stack, Source> for Choice<Head, Tail>
where
	Source: InputSource,
	Head: ExecutableNode<Ctx, Stack, Source>,
	Tail: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	default fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> {
		match self.head.execute(ctx, input, stack) {
			Ok(()) => Ok(()),
			Err(DispatchError::Recoverable(_, stack)) => self.tail.execute(ctx, input, stack),
			Err(DispatchError::Fatal(error)) => Err(DispatchError::Fatal(error)),
		}
	}
}

/// A specialized impl of `Choice` for when the head is a `Literal` node, allowing for better optimization of literal sibling matching.
/// This works recursively as well with the help of inlining, so Choice<Literal, Choice<Literal, Choice<Literal, ...>>> will be optimized as best as possible.
impl<Ctx, Stack, Source, const NAME: &'static str, Children, const DESCRIPTION: &'static str, Tail> ExecutableNode<Ctx, Stack, Source> for Choice<Literal<NAME, Children, DESCRIPTION>, Tail>
where
	Source: InputSource,
	Literal<NAME, Children, DESCRIPTION>: ExecutableNode<Ctx, Stack, Source>,
	Tail: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> {
		match input.peek() {
			Some(token) if token == NAME => self.head.execute_matched_literal(ctx, input, stack),
			_ => self.tail.execute(ctx, input, stack),
		}
	}
}

/// A specialized impl of `Choice` for when the head is a `LiteralAliases` node, allowing for better optimization of literal sibling matching.
/// This works recursively as well with the help of inlining, so Choice<LiteralAliases, Choice<LiteralAliases, Choice<LiteralAliases, ...>>> will be optimized as best as possible.
impl<Ctx, Stack, Source, const NAMES: &'static [&'static str], Children, const DESCRIPTION: &'static str, Tail> ExecutableNode<Ctx, Stack, Source>
	for Choice<LiteralAliases<NAMES, Children, DESCRIPTION>, Tail>
where
	Source: InputSource,
	LiteralAliases<NAMES, Children, DESCRIPTION>: ExecutableNode<Ctx, Stack, Source>,
	Tail: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> {
		match input.peek() {
			Some(ref token) if NAMES.contains(token) => self.head.execute_matched_literal(ctx, input, stack),
			_ => self.tail.execute(ctx, input, stack),
		}
	}
}

/// Rejecting an argument tries the tail without constructing an error that would be discarded.
impl<Ctx, Stack, Source, const NAME: &'static str, Parser, Children, const DESCRIPTION: &'static str, Suggester, Tail> ExecutableNode<Ctx, Stack, Source>
	for Choice<Argument<NAME, Parser, Children, DESCRIPTION, Suggester>, Tail>
where
	Source: InputSource,
	Argument<NAME, Parser, Children, DESCRIPTION, Suggester>: ExecutableNode<Ctx, Stack, Source>,
	Tail: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> { self.head.execute_or_tail(ctx, input, stack, &self.tail) }
}

/// Only the first parse can reject a variadic argument and try the tail.
impl<Ctx, Stack, Source, const NAME: &'static str, Parser, F, const DESCRIPTION: &'static str, Suggester, Tail> ExecutableNode<Ctx, Stack, Source>
	for Choice<VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>, Tail>
where
	Source: InputSource,
	VarArgument<NAME, Parser, F, DESCRIPTION, Suggester>: ExecutableNode<Ctx, Stack, Source>,
	Tail: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> { self.head.execute_or_tail(ctx, input, stack, &self.tail) }
}

impl<Source, Head, Tail> InspectableNode<Source, NoneInspect> for Choice<Head, Tail>
where
	Source: InputSource,
	Head: NodeMetadata,
	Tail: NodeMetadata,
	<Head as NodeMetadata>::Inspect: CombineInspect<<Tail as NodeMetadata>::Inspect>,
{
	#[inline(always)]
	fn inspect(&self, _inspector: &mut NodeInspector, _input: &mut Input<Source>) -> Result<(), InspectionError> { Ok(()) }
}

impl<Source, Head, Tail> InspectableNode<Source, HeadInspect> for Choice<Head, Tail>
where
	Source: InputSource,
	Head: InspectableNode<Source> + NodeMetadata,
	Tail: NodeMetadata,
	<Head as NodeMetadata>::Inspect: CombineInspect<<Tail as NodeMetadata>::Inspect>,
{
	#[inline(always)]
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> { self.head.inspect(inspector, input) }
}

impl<Source, Head, Tail> InspectableNode<Source, TailInspect> for Choice<Head, Tail>
where
	Source: InputSource,
	Tail: InspectableNode<Source> + NodeMetadata,
	Head: NodeMetadata,
	<Head as NodeMetadata>::Inspect: CombineInspect<<Tail as NodeMetadata>::Inspect>,
{
	#[inline(always)]
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> { self.tail.inspect(inspector, input) }
}

impl<Source, Head, Tail> InspectableNode<Source, BothInspect> for Choice<Head, Tail>
where
	Source: InputSource,
	Head: InspectableNode<Source> + NodeMetadata,
	Tail: InspectableNode<Source> + NodeMetadata,
	<Head as NodeMetadata>::Inspect: CombineInspect<<Tail as NodeMetadata>::Inspect>,
{
	#[inline(always)]
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> {
		let start = input.checkpoint();
		let mut head_inspector = inspector.branch();
		let head_result = self.head.inspect(&mut head_inspector, input);
		let head_offset = input.offset;

		input.restore(start);
		let mut tail_inspector = inspector.branch();
		let tail_result = self.tail.inspect(&mut tail_inspector, input);
		let tail_offset = input.offset;

		match (head_result, tail_result) {
			(Ok(()), Ok(())) => {
				inspector.append(head_inspector);
				inspector.append(tail_inspector);
				input.restore(if head_offset >= tail_offset {
					Checkpoint { offset: head_offset }
				} else {
					Checkpoint { offset: tail_offset }
				});
				Ok(())
			}
			(Ok(()), Err(_)) => {
				inspector.append(head_inspector);
				input.restore(Checkpoint { offset: head_offset });
				Ok(())
			}
			(Err(_), Ok(())) => {
				inspector.append(tail_inspector);
				input.restore(Checkpoint { offset: tail_offset });
				Ok(())
			}
			(Err(head_error), Err(tail_error)) => {
				input.restore(start);
				match (head_error, tail_error) {
					(InspectionError::UnknownCommand { offset: a }, InspectionError::UnknownCommand { offset: b }) => Err(InspectionError::UnknownCommand { offset: a.max(b) }),
					(InspectionError::UnknownCommand { offset }, _) | (_, InspectionError::UnknownCommand { offset }) => Err(InspectionError::UnknownCommand { offset }),
					(InspectionError::Input(error), _) | (_, InspectionError::Input(error)) => Err(InspectionError::Input(error)),
					_ => Err(InspectionError::IncompleteCommand),
				}
			}
		}
	}
}

#[cfg(not(feature = "async-suggestions"))]
impl<Ctx, Head, Tail> SuggestibleNode<Ctx> for Choice<Head, Tail>
where
	Head: SuggestibleNode<Ctx>,
	Tail: SuggestibleNode<Ctx>,
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) {
		self.head.suggest(context, completed, prefix, output);
		self.tail.suggest(context, completed, prefix, output);
	}
}

#[cfg(test)]
mod tests {
	use std::{
		cell::Cell,
		convert::Infallible,
		fmt,
		rc::Rc,
	};

	use crate::{
		ArgParser,
		Argument,
		Choice,
		Exec,
		Literal,
		Root,
		VarArgument,
	};

	#[test]
	fn literal_head_still_tries_tail_without_input() {
		let tree = Root::new(Choice::new(
			Literal::<"run", _>::new(Exec::new(|out: &mut Vec<&'static str>| {
				out.push("run");
				Ok::<(), Infallible>(())
			})),
			Exec::new(|out: &mut Vec<&'static str>| {
				out.push("default");
				Ok::<(), Infallible>(())
			}),
		));
		let mut out = Vec::new();
		tree.execute(&mut out, &[] as &[&str]).unwrap();
		tree.execute(&mut out, &["run"] as &[&str]).unwrap();
		assert_eq!(out, ["default", "run"]);
	}

	#[test]
	fn rejected_argument_is_parsed_once_without_formatting_discarded_error() {
		struct Reject {
			parses: Rc<Cell<usize>>,
			displays: Rc<Cell<usize>>,
		}

		struct Rejection(Rc<Cell<usize>>);

		impl fmt::Display for Rejection {
			fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
				self.0.set(self.0.get() + 1);
				f.write_str("rejected")
			}
		}

		impl ArgParser for Reject {
			type Error = Rejection;
			type Output = u32;

			fn parse(&self, _input: &str) -> Result<Self::Output, Self::Error> {
				self.parses.set(self.parses.get() + 1);
				Err(Rejection(Rc::clone(&self.displays)))
			}
		}

		let parses = Rc::new(Cell::new(0));
		let displays = Rc::new(Cell::new(0));
		let tree = Root::new(Choice::new(
			Argument::<"value", _, _>::new(
				Reject {
					parses: Rc::clone(&parses),
					displays: Rc::clone(&displays),
				},
				Exec::new(|_: &mut usize, _: u32| Ok::<(), Infallible>(())),
			),
			Literal::<"done", _>::new(Exec::new(|out: &mut usize| {
				*out = 1;
				Ok::<(), Infallible>(())
			})),
		));
		let mut out = 0;
		tree.execute(&mut out, &["done"] as &[&str]).unwrap();
		assert_eq!(out, 1);
		assert_eq!(parses.get(), 1);
		assert_eq!(displays.get(), 0);
	}

	#[test]
	fn variadic_argument_formats_only_a_committed_parse_error() {
		struct CountingParser(Rc<Cell<usize>>);
		struct Rejection(Rc<Cell<usize>>);

		impl fmt::Display for Rejection {
			fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
				self.0.set(self.0.get() + 1);
				f.write_str("rejected")
			}
		}

		impl ArgParser for CountingParser {
			type Error = Rejection;
			type Output = u32;

			fn parse(&self, input: &str) -> Result<Self::Output, Self::Error> { input.parse().map_err(|_| Rejection(Rc::clone(&self.0))) }
		}

		let displays = Rc::new(Cell::new(0));
		let tree = Root::new(Choice::new(
			VarArgument::<"numbers", _, _>::new(CountingParser(Rc::clone(&displays)), |out: &mut Vec<&'static str>, _: Box<[u32]>| {
				out.push("numbers");
				Ok::<(), Infallible>(())
			}),
			Literal::<"done", _>::new(Exec::new(|out: &mut Vec<&'static str>| {
				out.push("done");
				Ok::<(), Infallible>(())
			})),
		));
		let mut out = Vec::new();
		tree.execute(&mut out, &["done"] as &[&str]).unwrap();
		assert_eq!(displays.get(), 0);
		assert!(tree.execute(&mut out, &["1", "bad"] as &[&str]).is_err());
		assert_eq!(displays.get(), 1);
		tree.execute(&mut out, &["1", "2"] as &[&str]).unwrap();
		assert_eq!(out, ["done", "numbers"]);
	}
}

#[cfg(feature = "async-suggestions")]
impl<Ctx, Head, Tail> SuggestibleNode<Ctx> for Choice<Head, Tail>
where
	Head: SuggestibleNode<Ctx>,
	Tail: SuggestibleNode<Ctx>,
	Ctx: Sync,
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) -> impl Future<Output = ()> + Send {
		async move {
			self.head.suggest(context, completed, prefix, output).await;
			self.tail.suggest(context, completed, prefix, output).await;
		}
	}
}
