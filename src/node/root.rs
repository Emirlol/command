use std::borrow::Cow;

use crate::{
	CommandContext,
	CommandError,
	DispatchError,
	ExecutableNode,
	FlagCompletion,
	FlagCompletionResult,
	FlagParser,
	FlagToken,
	Input,
	InputSource,
	InspectableNode,
	InspectionError,
	IntoInputSource,
	NodeInspector,
	SuggestDispatch,
	SuggestibleNode,
	flags::{
		HELP_FLAG,
		strip_flags,
	},
};

/// The root of a command tree.
pub struct Root<Children, Specs = ()> {
	children: Children,
	specs: Specs,
}

const impl<Children> Root<Children, ()> {
	#[inline(always)]
	pub fn new(children: Children) -> Self { Self { children, specs: () } }
}

const impl<Children, Specs> Root<Children, Specs> {
	#[inline(always)]
	pub fn with_flags(children: Children, specs: Specs) -> Self { Self { children, specs } }
}

const impl<Children> Default for Root<Children>
where
	Children: [const] Default,
{
	#[inline(always)]
	fn default() -> Self { Self::new(Children::default()) }
}

impl<Children> Root<Children, ()> {
	/// Executes input, returning formatted help text when the input is the built-in `help` command.
	///
	/// Normal command executors still control their own side effects and return `Ok(None)` here.
	/// `run` itself does not write to stdout or stderr.
	#[inline(always)]
	pub fn run<Ctx, I>(&self, ctx: &mut Ctx, input: I) -> Result<Option<String>, CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		Children: ExecutableNode<Ctx, (), I::Source> + InspectableNode<I::Source>,
	{
		let mut input = Input::new(input.into_input_source()?);
		if input.peek() == Some("help") {
			input.advance(1);
			let mut inspector = NodeInspector::new();
			self.children.inspect(&mut inspector, &mut input).map_err(|error| error.into_command_error(&input))?;
			
			let path = input.remaining_tokens_at(1).map(|tokens| tokens.into_iter().collect::<Vec<_>>()).unwrap_or_default();
			let output = crate::inspect::format_help_output(&inspector.output, &path, Children::EXECUTABLE_WITHOUT_INPUT, false);
			Ok(Some(output))
		} else {
			match self.children.execute(ctx, &mut input, ()) {
				Ok(()) => Ok(None),
				Err(DispatchError::Recoverable(error, _)) => Err(error.into_command_error(&input)),
				Err(DispatchError::Fatal(error)) => Err(error),
			}
		}
	}

	/// Executes the command tree with the given context and input source.
	///
	/// If there's no context to pass to the executor, you can alternatively use [`execute_no_context`] which will use `()` as the context type.
	///
	/// See [IntoInputSource] for supported input types.
	#[inline(always)]
	pub fn execute<Ctx, I>(&self, ctx: &mut Ctx, input: I) -> Result<(), CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		Children: ExecutableNode<Ctx, (), I::Source>,
	{
		let mut input = Input::new(input.into_input_source()?);
		match self.children.execute(ctx, &mut input, ()) {
			Ok(()) => Ok(()),
			Err(DispatchError::Recoverable(error, _)) => Err(error.into_command_error(&input)),
			Err(DispatchError::Fatal(error)) => Err(error),
		}
	}

	/// Executes the command tree with the given input source and `()` as the context.
	///
	/// See [IntoInputSource] for supported input types.
	#[inline(always)]
	pub fn execute_no_context<I>(&self, input: I) -> Result<(), CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		Children: ExecutableNode<(), (), I::Source>,
	{
		self.execute(&mut (), input)
	}

	#[inline(always)]
	pub fn inspect<I>(&self, input: I) -> Result<String, InspectionError>
	where
		I: IntoInputSource,
		InspectionError: From<I::Error>,
		Children: InspectableNode<I::Source>,
	{
		let mut input = Input::new(input.into_input_source()?);

		let mut inspector = NodeInspector::new();
		self.children.inspect(&mut inspector, &mut input)?;
		let path = input.remaining_tokens_at(0).map(|tokens| tokens.into_iter().collect::<Vec<_>>()).unwrap_or_default();
		Ok(crate::inspect::format_help_output(&inspector.output, &path, Children::EXECUTABLE_WITHOUT_INPUT, false))
	}

	// The suggest methods are generic over the error of the IntoInputSource because that's the only possible error point.
	// A suggestion failing just means there are no suggestions, so there are no errors created for that reason.
	// If the `IntoInputSource` impl is infallible, inlining gives us the benefit of the result simply not being a thing, so it's basically a Vec<String> return type.
	#[cfg(not(feature = "async-suggestions"))]
	#[inline(always)]
	pub fn suggest<'c, Ctx, I>(&'c self, context: &'c Ctx, input: I) -> Result<Vec<Cow<'c, str>>, I::Error>
	where
		I: IntoInputSource,
		<I::Source as InputSource>::Type: SuggestDispatch<I::Source>,
		Children: SuggestibleNode<Ctx>,
	{
		input
			.into_suggestion_source()
			.map(|s| <<I::Source as InputSource>::Type as SuggestDispatch<I::Source>>::suggest(&s, context, &self.children))
	}

	#[cfg(feature = "async-suggestions")]
	#[inline(always)]
	pub async fn suggest<'c, Ctx, I>(&'c self, context: &'c Ctx, input: I) -> Result<Vec<Cow<'c, str>>, I::Error>
	where
		I: IntoInputSource,
		<I::Source as InputSource>::Type: SuggestDispatch<I::Source>,
		Ctx: Sync,
		Children: SuggestibleNode<Ctx>,
	{
		// Can't use stupid .map because the borrow checker is too dumb to understand that the closure doesn't capture `source`.
		match input.into_suggestion_source() {
			Ok(source) => Ok(<<I::Source as InputSource>::Type as SuggestDispatch<I::Source>>::suggest(&source, context, &self.children).await),
			Err(e) => Err(e),
		}
	}
}

impl<Children, Specs: FlagParser> Root<Children, Specs> {
	/// Parse global flags, then dispatch with a context borrowing their values.
	#[inline(always)]
	pub fn execute<Ctx, I>(&self, ctx: &mut Ctx, input: I) -> Result<(), CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		for<'c, 's> Children: ExecutableNode<CommandContext<'c, Ctx, Specs::Values>, (), Vec<&'s str>>,
	{
		let source = input.into_input_source()?;
		let mut state = self.specs.initial_state();
		let remaining = strip_flags(&self.specs, &source, &mut state)?;
		self.execute_parsed(ctx, remaining, state)
	}

	#[inline(always)]
	fn execute_parsed<'s, Ctx>(&self, ctx: &mut Ctx, remaining: Vec<&'s str>, state: Specs::State) -> Result<(), CommandError>
	where
		for<'c> Children: ExecutableNode<CommandContext<'c, Ctx, Specs::Values>, (), Vec<&'s str>>,
	{
		let values = self.specs.finish(state);
		let mut context = CommandContext::new(ctx, &values);
		let mut input = Input::new(remaining);
		self.children.execute(&mut context, &mut input, ()).map_err(|error| match error {
			DispatchError::Recoverable(error, _) => error.into_command_error(&input),
			DispatchError::Fatal(error) => error,
		})
	}

	#[inline(always)]
	pub fn execute_no_context<I>(&self, input: I) -> Result<(), CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		for<'c, 's> Children: ExecutableNode<CommandContext<'c, (), Specs::Values>, (), Vec<&'s str>>,
	{
		self.execute(&mut (), input)
	}

	/// Recognizes `help` and the global `--help` switch without running defaults or executors.
	#[inline(always)]
	pub fn run<Ctx, I>(&self, ctx: &mut Ctx, input: I) -> Result<Option<String>, CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		for<'c, 's> Children: ExecutableNode<CommandContext<'c, Ctx, Specs::Values>, (), Vec<&'s str>>,
		for<'s> Children: InspectableNode<Vec<&'s str>>,
	{
		let source = input.into_input_source()?;
		
		let specs = (&self.specs, &HELP_FLAG);
		let mut state = specs.initial_state();
		let remaining = strip_flags(&specs, &source, &mut state)?;
		
		let mut input = Input::new(remaining);
		let help_command = input.peek() == Some("help");
		if help_command || state.1 {
			if help_command {
				input.advance(1);
			}
			let output = self.inspect_parsed(&mut input).map_err(|error| error.into_command_error(&input))?;
			Ok(Some(output))
		} else {
			self.execute_parsed(ctx, input.into_source(), state.0).map(|()| None)
		}
	}

	#[inline(always)]
	pub fn inspect<I>(&self, input: I) -> Result<String, InspectionError>
	where
		I: IntoInputSource,
		InspectionError: From<I::Error>,
		for<'s> Children: InspectableNode<Vec<&'s str>>,
	{
		let source = input.into_input_source()?;
		let specs = (&self.specs, &HELP_FLAG);
		let mut state = specs.initial_state();
		let remaining = strip_flags(&specs, &source, &mut state).map_err(InspectionError::Flag)?;
		self.inspect_parsed(&mut Input::new(remaining))
	}

	#[inline(always)]
	fn inspect_parsed<'s>(&self, input: &mut Input<Vec<&'s str>>) -> Result<String, InspectionError>
	where
		Children: InspectableNode<Vec<&'s str>>,
	{
		let path_start = input.offset;
		let mut inspector = NodeInspector::new();
		self.children.inspect(&mut inspector, input)?;

		let path = input.remaining_tokens_at(path_start).map(|tokens| tokens.into_iter().collect::<Vec<_>>()).unwrap_or_default();
		let mut output = crate::inspect::format_help_output(&inspector.output, &path, Children::EXECUTABLE_WITHOUT_INPUT, true);

		crate::inspect::write_flags_help(&mut output, &(&self.specs, &HELP_FLAG));
		Ok(output)
	}

	#[cfg(not(feature = "async-suggestions"))]
	/// Complete flags and command tokens, returning the first malformed flag error.
	pub fn suggest<'c, Ctx, I>(&'c self, context: &'c Ctx, input: I) -> Result<Vec<Cow<'c, str>>, CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		Specs: FlagCompletion<Ctx>,
		Children: SuggestibleNode<Ctx>,
	{
		let source = input.into_suggestion_source()?;
		let end = source.len().saturating_sub(1);
		let prefix = source.get(end).unwrap_or("");
		let mut completed = Vec::new();
		let mut state = self.specs.initial_state();
		let mut help_seen = false;
		let mut index = 0;
		while index < end {
			let token = source.get(index).expect("token within source length");
			if token == "--" {
				index += 1;
				while index < end {
					completed.push(source.get(index).expect("token within source length"));
					index += 1;
				}
				let mut output = Vec::new();
				self.children.suggest(context, &completed, prefix, &mut output);
				return Ok(output);
			}
			if let Some(flag) = FlagToken::new(token) {
				let value_prefix = (flag.inline.is_none() && index + 1 == end).then_some(prefix);
				match self.complete_occurrence(context, flag, source.get(index + 1), value_prefix, &mut state, &mut help_seen)? {
					FlagCompletionResult::Consumed(count) => index += count,
					FlagCompletionResult::Candidates(values) => return Ok(values),
					FlagCompletionResult::Unmatched => return Err(CommandError::UnknownFlag(token.to_owned())),
				}
			} else {
				completed.push(token);
				index += 1;
			}
		}
		if let Some(flag) = FlagToken::new(prefix).filter(|flag| flag.inline.is_some()) {
			return match self.complete_occurrence(context, flag, None, flag.inline, &mut state, &mut help_seen)? {
				FlagCompletionResult::Candidates(values) => Ok(values),
				_ => Err(CommandError::UnknownFlag(prefix.to_owned())),
			};
		}
		let mut output = Vec::new();
		if prefix.is_empty() || prefix.starts_with('-') {
			self.specs.suggest_names(&state, prefix, &mut output);
			<crate::SwitchFlag<"help", b'\0'> as FlagCompletion<Ctx>>::suggest_names(&HELP_FLAG, &help_seen, prefix, &mut output);
		}
		if !prefix.starts_with('-') {
			self.children.suggest(context, &completed, prefix, &mut output);
		}
		Ok(output)
	}

	#[cfg(not(feature = "async-suggestions"))]
	#[inline(always)]
	fn complete_occurrence<'c, Ctx>(
		&'c self,
		context: &'c Ctx,
		flag: FlagToken<'_>,
		next: Option<&str>,
		value_prefix: Option<&str>,
		state: &mut Specs::State,
		help_seen: &mut bool,
	) -> Result<FlagCompletionResult<'c>, CommandError>
	where
		Specs: FlagCompletion<Ctx>,
	{
		match self.specs.try_complete(context, flag, next, value_prefix, state)? {
			FlagCompletionResult::Unmatched => HELP_FLAG.try_complete(context, flag, next, value_prefix, help_seen),
			result => Ok(result),
		}
	}

	#[cfg(feature = "async-suggestions")]
	/// Complete flags and command tokens, returning the first malformed flag error.
	pub async fn suggest<'c, Ctx, I>(&'c self, context: &'c Ctx, input: I) -> Result<Vec<Cow<'c, str>>, CommandError>
	where
		I: IntoInputSource,
		CommandError: From<I::Error>,
		Specs: FlagCompletion<Ctx>,
		Children: SuggestibleNode<Ctx>,
		Ctx: Sync,
	{
		let source = input.into_suggestion_source()?;
		let end = source.len().saturating_sub(1);
		let prefix = source.get(end).unwrap_or("");
		let mut completed = Vec::new();
		let mut state = self.specs.initial_state();
		let mut help_seen = false;
		let mut index = 0;
		while index < end {
			let token = source.get(index).expect("token within source length");
			if token == "--" {
				index += 1;
				while index < end {
					completed.push(source.get(index).expect("token within source length"));
					index += 1;
				}
				let mut output = Vec::new();
				self.children.suggest(context, &completed, prefix, &mut output).await;
				return Ok(output);
			}
			if let Some(flag) = FlagToken::new(token) {
				let value_prefix = (flag.inline.is_none() && index + 1 == end).then_some(prefix);
				match self.complete_occurrence(context, flag, source.get(index + 1), value_prefix, &mut state, &mut help_seen).await? {
					FlagCompletionResult::Consumed(count) => index += count,
					FlagCompletionResult::Candidates(values) => return Ok(values),
					FlagCompletionResult::Unmatched => return Err(CommandError::UnknownFlag(token.to_owned())),
				}
			} else {
				completed.push(token);
				index += 1;
			}
		}
		if let Some(flag) = FlagToken::new(prefix).filter(|flag| flag.inline.is_some()) {
			return match self.complete_occurrence(context, flag, None, flag.inline, &mut state, &mut help_seen).await? {
				FlagCompletionResult::Candidates(values) => Ok(values),
				_ => Err(CommandError::UnknownFlag(prefix.to_owned())),
			};
		}
		let mut output = Vec::new();
		if prefix.is_empty() || prefix.starts_with('-') {
			self.specs.suggest_names(&state, prefix, &mut output);
			<crate::SwitchFlag<"help", b'\0'> as FlagCompletion<Ctx>>::suggest_names(&HELP_FLAG, &help_seen, prefix, &mut output);
		}
		if !prefix.starts_with('-') {
			self.children.suggest(context, &completed, prefix, &mut output).await;
		}
		Ok(output)
	}

	#[cfg(feature = "async-suggestions")]
	#[inline(always)]
	async fn complete_occurrence<'c, Ctx>(
		&'c self,
		context: &'c Ctx,
		flag: FlagToken<'_>,
		next: Option<&str>,
		value_prefix: Option<&str>,
		state: &mut Specs::State,
		help_seen: &mut bool,
	) -> Result<FlagCompletionResult<'c>, CommandError>
	where
		Specs: FlagCompletion<Ctx>,
		Ctx: Sync,
	{
		match self.specs.try_complete(context, flag, next, value_prefix, state).await? {
			FlagCompletionResult::Unmatched => HELP_FLAG.try_complete(context, flag, next, value_prefix, help_seen).await,
			result => Ok(result),
		}
	}
}

#[cfg(test)]
mod tests {
	use std::convert::Infallible;

	use macros::command;

	use crate::{
		BoolParser,
		StringParser,
	};

	#[test]
	fn root_executor_runs_without_positional_input() {
		let commands = command! {
			executes |calls: &mut usize| { *calls += 1; Ok::<(), Infallible>(()) }
		};
		let mut calls = 0;
		commands.execute(&mut calls, "").unwrap();
		assert_eq!(commands.run(&mut calls, Vec::<String>::new()).unwrap(), None);
		assert_eq!(calls, 2);
		for input in ["unexpected", "one two"] {
			assert!(matches!(commands.execute(&mut calls, input), Err(crate::CommandError::TrailingInput(_))));
			assert!(matches!(commands.run(&mut calls, input), Err(crate::CommandError::TrailingInput(_))));
		}
		assert_eq!(calls, 2);
		let help = commands.run(&mut calls, "help").unwrap().unwrap();
		assert_eq!(plain_output(help), "Usage:\n  (no arguments)\n\n");
		assert_eq!(calls, 2);
		assert!(matches!(commands.inspect("unknown"), Err(crate::InspectionError::UnknownCommand { offset: 0 })));
		assert!(matches!(commands.run(&mut calls, "help unknown"), Err(crate::CommandError::UnknownCommand(_))));
	}

	#[test]
	fn root_executor_with_flags_receives_defaults_and_explicit_values() {
		let commands = command! {
			// Root executors can precede the flags declaration.
			executes flags |ctx: &mut crate::CommandContext<'_, Vec<String>, _>| {
				let ip = ctx.flag::<"ip", _>().clone();
				ctx.app_mut().push(ip);
				Ok::<(), Infallible>(())
			}
			flags { option "ip" | 'i': StringParser default "0.0.0.0"; }
		};
		let mut output = Vec::new();
		commands.execute(&mut output, "").unwrap();
		commands.run(&mut output, "").unwrap();
		commands.execute(&mut output, ["--ip=192.168.1.15"]).unwrap();
		commands.run(&mut output, vec!["-i".to_owned(), "127.0.0.1".to_owned()]).unwrap();
		commands.run(&mut output, "--").unwrap();
		assert_eq!(output, ["0.0.0.0", "0.0.0.0", "192.168.1.15", "127.0.0.1", "0.0.0.0"]);
		assert!(matches!(commands.run(&mut output, "--ip"), Err(crate::CommandError::MissingFlagValue(_))));
		assert!(matches!(commands.run(&mut output, "--unknown"), Err(crate::CommandError::UnknownFlag(_))));
		assert!(matches!(commands.run(&mut output, "--ip=a -i=b"), Err(crate::CommandError::DuplicateFlag(_))));
		assert!(matches!(commands.run(&mut output, "--ip=a extra"), Err(crate::CommandError::TrailingInput(_))));
		assert!(matches!(commands.execute(&mut output, "--help"), Err(crate::CommandError::UnknownFlag(_))));
		assert_eq!(output.len(), 5);
	}

	#[test]
	fn root_and_child_executors_dispatch_without_fallback() {
		let commands = command! {
			literal "child" executes |calls: &mut Vec<&'static str>| { calls.push("child"); Ok::<(), Infallible>(()) }
			executes |calls: &mut Vec<&'static str>| { calls.push("root"); Ok::<(), Infallible>(()) }
		};
		let mut calls = Vec::new();
		commands.execute(&mut calls, "").unwrap();
		commands.run(&mut calls, "").unwrap();
		commands.execute(&mut calls, "child").unwrap();
		commands.run(&mut calls, "child").unwrap();
		for input in ["unknown", "child extra"] {
			assert!(commands.execute(&mut calls, input).is_err());
			assert!(commands.run(&mut calls, input).is_err());
		}
		assert_eq!(calls, ["root", "root", "child", "child"]);
		assert!(plain_output(commands.inspect("").unwrap()).starts_with("Usage:\n  [<command> [<arguments>...]]\n"));
		assert!(plain_output(commands.inspect("child").unwrap()).starts_with("Usage:\n  child\n"));

		let arguments = command! {
			executes |values: &mut Vec<i32>| { values.push(0); Ok::<(), Infallible>(()) }
			argument "number": crate::I32Parser executes |values: &mut Vec<i32>, number: i32| { values.push(number); Ok::<(), Infallible>(()) }
		};
		let mut values = Vec::new();
		arguments.run(&mut values, "").unwrap();
		arguments.run(&mut values, "42").unwrap();
		assert!(matches!(arguments.run(&mut values, "bad"), Err(crate::CommandError::InvalidArgument { .. })));
		assert_eq!(values, [0, 42]);
	}

	#[test]
	fn flagged_root_can_ignore_flags_and_have_children() {
		let commands = command! {
			flags { switch "verbose" | 'v'; }
			executes |calls: &mut Vec<bool>| { calls.push(false); Ok::<(), Infallible>(()) }
			literal "child" executes flags |ctx: &mut crate::CommandContext<'_, Vec<bool>, _>| {
				let verbose = *ctx.flag::<"verbose", _>();
				ctx.app_mut().push(verbose);
				Ok::<(), Infallible>(())
			}
		};
		let mut calls = Vec::new();
		commands.execute(&mut calls, "-v").unwrap();
		commands.run(&mut calls, "").unwrap();
		commands.run(&mut calls, "child -v").unwrap();
		assert!(commands.run(&mut calls, "-v unknown").is_err());
		assert_eq!(calls, [false, false, true]);
		let help = plain_output(commands.run(&mut calls, "--help").unwrap().unwrap());
		assert!(help.starts_with("Usage:\n  [flags] [<command> [<arguments>...]]\n"));
		assert!(help.contains("child:"));
		for input in ["--help child", "child --help", "help child"] {
			let help = plain_output(commands.run(&mut calls, input).unwrap().unwrap());
			assert!(help.starts_with("Usage:\n  child\n"));
		}
		assert_eq!(calls, [false, false, true]);
	}

	#[test]
	fn root_help_and_suggestions_do_not_execute_or_evaluate_defaults() {
		fn forbidden_default() -> String { panic!("help and completion must not evaluate defaults") }
		let commands = command! {
			flags {
				option "name": StringParser {
					default forbidden_default();
					suggestions crate::ConstSuggester::<{ &["alice"] }>::default();
				}
			}
			executes |_: &mut ()| -> Result<(), Infallible> { panic!("help and completion must not execute") }
		};
		let inspected = commands.inspect("").unwrap();
		assert!(plain_output(inspected.clone()).starts_with("Usage:\n  [flags]\n"));
		assert!(!plain_output(inspected.clone()).contains("Commands:"));
		#[cfg(feature = "ansi")]
		assert!(inspected.contains("\x1b[1;32mUsage:"));
		for input in ["help", "--help", "--name=alice --help", "--help --name=alice"] {
			assert_eq!(commands.run(&mut (), input).unwrap().unwrap(), inspected);
		}
		assert!(commands.run(&mut (), "--unknown --help").is_err());
		assert!(commands.run(&mut (), "--help unknown").is_err());

		#[cfg(feature = "async-suggestions")]
		fn ready<F: std::future::Future>(future: F) -> F::Output {
			let mut future = std::pin::pin!(future);
			let mut context = std::task::Context::from_waker(std::task::Waker::noop());
			match future.as_mut().poll(&mut context) {
				std::task::Poll::Ready(value) => value,
				std::task::Poll::Pending => panic!("unexpected pending suggestion"),
			}
		}
		let names = commands.suggest(&(), "--");
		#[cfg(feature = "async-suggestions")]
		let names = ready(names);
		assert!(names.unwrap().iter().any(|name| name == "--name"));
		let values = commands.suggest(&(), "--name=a");
		#[cfg(feature = "async-suggestions")]
		let values = ready(values);
		assert_eq!(values.unwrap(), ["--name=alice"]);

		let children = command! {
			executes |_: &mut ()| -> Result<(), Infallible> { panic!("completion must not execute") }
			literal "child" executes |_: &mut ()| Ok::<(), Infallible>(())
		};
		let suggestions = children.suggest(&(), "ch");
		#[cfg(feature = "async-suggestions")]
		let suggestions = ready(suggestions);
		assert_eq!(suggestions.unwrap(), ["child"]);
	}

	#[test]
	fn root_executor_types_support_const_construction() {
		fn noop(_: &mut ()) -> Result<(), Infallible> { Ok(()) }
		type ExecFn = fn(&mut ()) -> Result<(), Infallible>;
		const LEAF: crate::Root<crate::Exec<ExecFn>> = command! { executes noop as ExecFn };
		const BRANCH: crate::Root<crate::WithExec<crate::Literal<"child", crate::Exec<ExecFn>>, ExecFn>> = command! {
			literal "child" executes noop as ExecFn
			executes noop as ExecFn
		};
		const FLAGGED: crate::Root<crate::Exec<crate::AppOnly<ExecFn>>, (crate::SwitchFlag<"verbose", b'v'>,)> = command! {
			flags { switch "verbose" | 'v'; }
			executes noop as ExecFn
		};
		LEAF.execute_no_context("").unwrap();
		BRANCH.execute_no_context("").unwrap();
		BRANCH.execute_no_context("child").unwrap();
		FLAGGED.execute_no_context("-v").unwrap();
	}

	#[test]
	fn root_executor_errors_and_missing_executors_propagate() {
		let commands = command! { executes |_: &mut ()| Err::<(), _>(crate::CommandError::Execution("failed".into())) };
		assert!(matches!(commands.run(&mut (), ""), Err(crate::CommandError::Execution(message)) if message == "failed"));
		let empty = command! {};
		assert!(matches!(empty.run(&mut (), ""), Err(crate::CommandError::IncompleteCommand)));
		let flagged = command! { flags { switch "verbose"; } };
		assert!(matches!(flagged.run(&mut (), "--verbose"), Err(crate::CommandError::IncompleteCommand)));
		let children = command! { literal "child" executes |_: &mut ()| Ok::<(), Infallible>(()) };
		assert!(matches!(children.run(&mut (), ""), Err(crate::CommandError::IncompleteCommand)));
	}

	#[test]
	fn flags_are_global_and_available_by_name() {
		let commands = command! {
			flags {
				option "name" | 'n': StringParser { description "Name"; default "default"; }
				switch "verbose" | 'v' description "Verbose";
			}
			literal "show" executes flags |ctx: &mut crate::CommandContext<'_, Vec<String>, _>| {
				let name = ctx.flag::<"name", _>().clone();
				let verbose = *ctx.flag::<"verbose", _>();
				ctx.app_mut().push(format!("{name}:{verbose}"));
				Ok::<(), Infallible>(())
			}
		};
		let mut output = Vec::new();
		commands.execute(&mut output, ["--verbose", "show", "-n=alice"]).unwrap();
		commands.execute(&mut output, "show --verbose -n bob").unwrap();
		commands.execute(&mut output, ["show"]).unwrap();
		assert_eq!(output, ["alice:true", "bob:true", "default:false"]);
	}

	#[test]
	fn flags_errors_help_and_plain_executors() {
		let commands = command! {
			flags {
				option "count" | 'c': crate::I32Parser description "Count";
				switch "quiet" | 'q';
			}
			literal "run" executes |output: &mut Vec<i32>| { output.push(7); Ok::<(), Infallible>(()) }
		};
		let mut output = Vec::new();
		commands.execute(&mut output, ["-c", "3", "run"]).unwrap();
		assert_eq!(output, [7]);
		assert!(matches!(commands.execute(&mut output, ["run", "--count"]), Err(crate::CommandError::MissingFlagValue(_))));
		assert!(matches!(commands.execute(&mut output, ["--count=bad", "run"]), Err(crate::CommandError::InvalidFlagValue { .. })));
		assert!(matches!(commands.execute(&mut output, ["--quiet=true", "run"]), Err(crate::CommandError::UnexpectedFlagValue(_))));
		assert!(matches!(commands.execute(&mut output, ["--quiet", "-q", "run"]), Err(crate::CommandError::DuplicateFlag(_))));
		assert!(matches!(commands.execute(&mut output, ["--unknown", "run"]), Err(crate::CommandError::UnknownFlag(_))));
		assert!(matches!(commands.inspect(["--unknown", "run"]), Err(crate::InspectionError::Flag(crate::CommandError::UnknownFlag(_)))));
		let help = plain_output(commands.run(&mut output, ["--help", "run"]).unwrap().unwrap());
		assert!(help.contains("Usage:\n  run"));
		assert!(help.contains("--count, -c <value: i32>: Count"));
		assert!(matches!(commands.execute(&mut output, ["--help", "run"]), Err(crate::CommandError::UnknownFlag(_))));
	}

	#[test]
	fn optional_flag_and_terminator_reach_positional_argument() {
		let commands = command! {
			flags { option "count" | 'c': crate::I32Parser; }
			literal "show" {
				argument "token": StringParser executes flags |ctx: &mut crate::CommandContext<'_, Vec<String>, _>, token: String| {
					let count: &Option<i32> = ctx.flag::<"count", _>();
					let text = format!("{count:?}:{token}");
					ctx.app_mut().push(text);
					Ok::<(), Infallible>(())
				}
			}
		};
		let mut output = Vec::new();
		commands.execute(&mut output, ["--count=-5", "show", "--", "-x"]).unwrap();
		commands.execute(&mut output, ["show", "x"]).unwrap();
		assert_eq!(output, ["Some(-5):-x", "None:x"]);
	}

	#[test]
	fn flagged_tree_can_be_const() {
		fn noop(_: &mut ()) -> Result<(), Infallible> { Ok(()) }
		type ExecFn = fn(&mut ()) -> Result<(), Infallible>;
		type Tree = crate::Root<crate::Literal<"run", crate::Exec<crate::AppOnly<ExecFn>>>, (crate::SwitchFlag<"verbose", b'v'>,)>;
		const TREE: Tree = command! {
			flags { switch "verbose" | 'v'; }
			literal "run" executes noop as ExecFn
		};
		TREE.execute(&mut (), ["-v", "run"]).unwrap();
	}

	#[cfg(not(feature = "async-suggestions"))]
	#[test]
	fn flag_suggestions_include_names_and_values() {
		let commands = command! {
			flags {
				option "format" | 'f': StringParser {
					suggestions crate::ConstSuggester::<{ &["json", "yaml"] }>::default();
				}
				switch "verbose" | 'v';
			}
			literal "show" executes |_: &mut ()| Ok::<(), Infallible>(())
		};
		let names = commands.suggest(&(), "show --").unwrap();
		assert!(names.contains(&std::borrow::Cow::Borrowed("--format")));
		assert!(names.contains(&std::borrow::Cow::Borrowed("--verbose")));
		let values = commands.suggest(&(), "show --format=j").unwrap();
		assert_eq!(values, ["--format=json"]);
		let separate = commands.suggest(&(), "show -f y").unwrap();
		assert_eq!(separate, ["yaml"]);
	}

	#[cfg(feature = "async-suggestions")]
	#[test]
	fn async_flag_suggestions_include_values() {
		use std::{
			future::Future,
			task::{
				Context,
				Poll,
				Waker,
			},
		};
		fn ready<F: Future>(future: F) -> F::Output {
			let mut future = std::pin::pin!(future);
			let mut context = Context::from_waker(Waker::noop());
			match future.as_mut().poll(&mut context) {
				Poll::Ready(value) => value,
				Poll::Pending => panic!("unexpected pending suggestion"),
			}
		}
		let commands = command! {
			flags { option "format" | 'f': StringParser suggestions crate::ConstSuggester::<{ &["json", "yaml"] }>::default(); }
			literal "show" executes |_: &mut ()| Ok::<(), Infallible>(())
		};
		assert_eq!(ready(commands.suggest(&(), "show --format=j")).unwrap(), ["--format=json"]);
	}

	fn plain_output(output: String) -> String {
		#[cfg(feature = "ansi")]
		{
			let mut plain = String::with_capacity(output.len());
			let mut chars = output.chars().peekable();
			while let Some(ch) = chars.next() {
				if ch == '\x1b' && chars.peek() == Some(&'[') {
					chars.next();
					for code in chars.by_ref() {
						if code == 'm' {
							break;
						}
					}
				} else {
					plain.push(ch);
				}
			}
			plain
		}
		#[cfg(not(feature = "ansi"))]
		{
			output
		}
	}

	#[test]
	fn help_at_root_lists_only_first_layer() {
		let commands = command! {
			literal "ban" description "Ban a user" {
				argument "user": StringParser description "The user to ban" executes |_: &mut (), _: String| Ok::<(), Infallible>(())
			}
			literal "kick" description "Kick a user" executes |_: &mut ()| Ok::<(), Infallible>(())
		};

		assert_eq!(
			plain_output(commands.inspect("").unwrap()),
			"Usage:\n  <command> [<arguments>...]\n\nCommands:\n  ban: Ban a user\n    <user: String>: The user to ban\n  kick: Kick a user\n\n",
		);
	}

	#[test]
	fn description_blocks_are_parsed_for_literal_and_argument_nodes() {
		let commands = command! {
			literal "find" {
				description {
					concat!("Find", " a record")
				}
				argument "query": StringParser {
					description {
						concat!("Text", " to search for")
					}
					executes |_: &mut (), _: String| Ok::<(), Infallible>(())
				}
			}
		};

		let output = plain_output(commands.inspect("").unwrap());
		assert!(output.contains("find: Find a record"));
		assert!(output.contains("<query: String>: Text to search for"));
	}

	#[test]
	fn help_keeps_nested_arguments_under_their_command() {
		let commands = command! {
			literal "ban" description "Description" {
				argument "user": StringParser description "Description" {
					argument "reason": StringParser description "Description" executes |_: &mut (), _: String, _: String| Ok::<(), Infallible>(())
				}
			}
		};

		assert_eq!(
			plain_output(commands.inspect("ban").unwrap()),
			"Usage:\n  ban <user: String> <reason: String>\n\nCommands:\n  ban: Description\n    <user: String>: Description\n      <reason: String>: Description\n\n",
		);
	}

	#[test]
	fn help_for_a_command_lists_its_next_layer() {
		let commands = command! {
			literal "run" | "stop" description "Choose an action" {
				literal "server" description "Server target" executes |_: &mut ()| Ok::<(), Infallible>(())
				literal "client" description "Client target" executes |_: &mut ()| Ok::<(), Infallible>(())
			}
		};

		assert_eq!(
			plain_output(commands.inspect("run").unwrap()),
			"Usage:\n  run <command>\n\nCommands:\n  run | stop: Choose an action\n    server: Server target\n    client: Client target\n\n",
		);
	}

	#[test]
	fn help_at_an_invalid_argument_shows_the_argument_node() {
		let commands = command! {
			literal "set" description "Set a value" {
				argument "enabled": BoolParser description "Whether to enable it" executes |_: &mut (), _: bool| Ok::<(), Infallible>(())
			}
		};

		assert_eq!(
			plain_output(commands.inspect("set invalid").unwrap()),
			"Usage:\n  set <enabled: bool>\n\nCommands:\n  set: Set a value\n    <enabled: bool>: Whether to enable it\n\n",
		);
	}

	#[test]
	fn help_lists_a_leaf_command_only_once() {
		let commands = command! {
			literal "user" {
				literal "list" executes |_: &mut ()| Ok::<(), Infallible>(())
			}
		};

		let output = plain_output(commands.inspect("user list").unwrap());
		assert_eq!(output.matches("list:").count(), 1);
		assert!(output.starts_with("Usage:\n  user list\n"));
	}

	#[test]
	fn help_styling_matches_the_ansi_feature() {
		let commands = command! {
			literal "find" description "Find a record" {
				argument "query": StringParser description "Search text" executes |_: &mut (), _: String| Ok::<(), Infallible>(())
			}
		};
		let output = commands.inspect("").unwrap();

		#[cfg(feature = "ansi")]
		{
			assert!(output.contains("\x1b[1;32mUsage:\x1b[0m"));
			assert!(output.contains("\x1b[1;34mfind\x1b[0m"));
			assert!(output.contains("\x1b[36m<query: \x1b[0m\x1b[1;33mString\x1b[0m\x1b[36m>\x1b[0m"));
			let command_help = commands.inspect("find").unwrap();
			assert!(command_help.contains("\x1b[1;32mfind \x1b[0m\x1b[36m<query: \x1b[0m\x1b[1;33mString\x1b[0m\x1b[36m>\x1b[0m"));
		}
		#[cfg(not(feature = "ansi"))]
		assert!(!output.contains('\x1b'));
	}

	#[test]
	fn flag_help_uses_shared_styles_for_every_help_entry_point() {
		let commands = command! {
			flags {
				option "count" | 'c': crate::U32Parser description "Number of results";
				option "output": StringParser;
				switch "verbose" | 'v' description "Show details";
				switch "quiet";
			}
			literal "find" executes |_: &mut ()| Ok::<(), Infallible>(())
		};
		let plain = concat!(
			"Flags:\n",
			"  --count, -c <value: u32>: Number of results\n",
			"  --output <value: String>\n",
			"  --verbose, -v: Show details\n",
			"  --quiet\n",
			"  --help: Show help for the selected command\n\n",
		);
		#[cfg(feature = "ansi")]
		let expected = concat!(
			"\x1b[1;32mFlags:\x1b[0m\n",
			"  \x1b[1;34m--count\x1b[0m, \x1b[1;34m-c\x1b[0m \x1b[36m<value: \x1b[0m\x1b[1;33mu32\x1b[0m\x1b[36m>\x1b[0m: Number of results\n",
			"  \x1b[1;34m--output\x1b[0m \x1b[36m<value: \x1b[0m\x1b[1;33mString\x1b[0m\x1b[36m>\x1b[0m\n",
			"  \x1b[1;34m--verbose\x1b[0m, \x1b[1;34m-v\x1b[0m: Show details\n",
			"  \x1b[1;34m--quiet\x1b[0m\n",
			"  \x1b[1;34m--help\x1b[0m: Show help for the selected command\n\n",
		);
		#[cfg(not(feature = "ansi"))]
		let expected = plain;
		for output in [
			commands.inspect("").unwrap(),
			commands.inspect("find").unwrap(),
			commands.run(&mut (), "help find").unwrap().unwrap(),
			commands.run(&mut (), "--help find").unwrap().unwrap(),
			commands.run(&mut (), "find --help").unwrap().unwrap(),
		] {
			assert!(output.ends_with(expected), "{output:?}");
			#[cfg(not(feature = "ansi"))]
			assert!(!output.contains('\x1b'));
			assert!(plain_output(output).ends_with(plain));
		}
	}

	#[test]
	fn run_returns_help_output_and_no_output_for_executed_commands() {
		let commands = command! {
			literal "ping" executes |_: &mut ()| Ok::<(), Infallible>(())
		};

		let help = commands.run(&mut (), "help").unwrap().unwrap();
		assert!(plain_output(help).contains("ping: No description provided."));
		assert_eq!(commands.run(&mut (), "ping").unwrap(), None);
	}
}
