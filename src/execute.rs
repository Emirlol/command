use command::{
	Input,
	InputSource,
	error::DispatchError,
};

pub trait Executor<Ctx, Stack> {
	type Error: std::error::Error + Send + Sync;

	fn run(&self, ctx: &mut Ctx, stack: Stack) -> Result<(), Self::Error>;
}

/// A node that can dispatch commands based on the input.
pub trait ExecutableNode<Ctx, Stack, Source>
where
	Source: InputSource,
{
	/// Dispatches the command based on the input and the current context.
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>>;

	/// Executes a literal whose name has already been checked by its parent choice.
	///
	/// This keeps the literal child bound in the `Literal` impl, since
	/// `min_specialization` cannot add that bound in the specialized `Choice` impl.
	#[doc(hidden)]
	#[inline(always)]
	fn execute_matched_literal(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> { self.execute(ctx, input, stack) }

	/// Tries the next choice branch if this node rejects the current input.
	/// Argument nodes override this to avoid formatting an error that the choice discards.
	#[doc(hidden)]
	#[inline(always)]
	fn execute_or_tail<Tail>(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack, tail: &Tail) -> Result<(), DispatchError<Stack>>
	where
		Tail: ExecutableNode<Ctx, Stack, Source>,
	{
		match self.execute(ctx, input, stack) {
			Ok(()) => Ok(()),
			Err(DispatchError::Recoverable(_, stack)) => tail.execute(ctx, input, stack),
			Err(DispatchError::Fatal(error)) => Err(DispatchError::Fatal(error)),
		}
	}
}

internal_macros::impl_executor!(25); // Support stacks up to 25 deep -- this means there can be up to 25 consecutive argument nodes in a command. If this is not enough, you're doing something weird.
