use std::borrow::Cow;

use crate::{
	ChoiceKind,
	DispatchError,
	ExecutableNode,
	Executor,
	Input,
	InputSource,
	InspectMissingChild,
	InspectableNode,
	InspectionError,
	IntoDispatchError,
	NodeInspector,
	NodeMetadata,
	SuggestibleNode,
};

/// A node with an executor for when no input remains at this position.
///
/// With remaining input, dispatch proceeds through the child node. Child errors
/// propagate directly; they never fall back to this executor.
/// This supports optional subcommands and arguments, including at the root.
pub struct WithExec<Node, F> {
	node: Node,
	executor: F,
}

const impl<Node, F> WithExec<Node, F> {
	#[inline(always)]
	pub fn new(node: Node, executor: F) -> Self {
		Self { node, executor }
	}
}

const impl<Node, F> Default for WithExec<Node, F>
where
	Node: [const] Default,
	F: [const] Default,
{
	#[inline(always)]
	fn default() -> Self {
		Self::new(Node::default(), F::default())
	}
}

impl<Ctx, Stack, Node, F, Source> ExecutableNode<Ctx, Stack, Source> for WithExec<Node, F>
where
	Source: InputSource,
	Node: ExecutableNode<Ctx, Stack, Source>,
	F: Executor<Ctx, Stack>,
	F::Error: IntoDispatchError,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> {
		if input.has_remaining() {
			self.node.execute(ctx, input, stack)
		} else {
			self.executor.run(ctx, stack).map_err(IntoDispatchError::into_fatal)
		}
	}
}

// Delegating impl to the child node since the executors aren't counted as actual nodes in the command tree.
impl<Node, F> NodeMetadata for WithExec<Node, F>
where
	Node: NodeMetadata,
{
	type Inspect = <Node as NodeMetadata>::Inspect;
	type Kind = <Node as NodeMetadata>::Kind;

	const EXECUTABLE_WITHOUT_INPUT: bool = true;
}

impl<Node, F, Source> InspectMissingChild<WithExec<Node, F>, Source> for ChoiceKind
where
	Source: InputSource,
	ChoiceKind: InspectMissingChild<Node, Source>,
{
	#[inline(always)]
	fn inspect_missing(child: &WithExec<Node, F>, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> { Self::inspect_missing(&child.node, inspector, input) }
}

impl<Node, F, Source> InspectableNode<Source> for WithExec<Node, F>
where
	Source: InputSource,
	Node: InspectableNode<Source>,
{
	#[inline(always)]
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> {
		self.node.inspect(inspector, input)
	}
}

#[cfg(not(feature = "async-suggestions"))]
impl<Ctx, Node, F> SuggestibleNode<Ctx> for WithExec<Node, F>
where
	Node: SuggestibleNode<Ctx>,
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) {
		self.node.suggest(context, completed, prefix, output);
	}
}

#[cfg(feature = "async-suggestions")]
impl<Ctx, Node, F> SuggestibleNode<Ctx> for WithExec<Node, F>
where
	Node: SuggestibleNode<Ctx> + Sync,
	F: Sync,
	Ctx: Sync,
{
	#[inline(always)]
	fn suggest<'c>(&'c self, context: &'c Ctx, completed: &[&str], prefix: &str, output: &mut Vec<Cow<'c, str>>) -> impl Future<Output = ()> + Send {
		self.node.suggest(context, completed, prefix, output)
	}
}
