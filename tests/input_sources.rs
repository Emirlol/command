#![allow(incomplete_features)]
#![feature(adt_const_params, const_index, const_trait_impl, unsized_const_params)]

use command::{
	Argument,
	Choice,
	CommandError,
	Exec,
	I32Parser,
	Input,
	InputSource,
	IntoInputSource,
	Literal,
	Nil,
	Root,
	StringParser,
};

fn assert_dispatch<I>(input: I)
where
	I: IntoInputSource,
	CommandError: From<I::Error>,
{
	let command = Root::new(Choice::new(
		Literal::<"stop", _>::new(Nil),
		Literal::<"echo", _>::new(Argument::<"value", _, _>::new(
			StringParser,
			Exec::new(|ctx: &mut Vec<String>, value: String| {
				ctx.push(value);
				Ok::<_, CommandError>(())
			}),
		)),
	));
	let mut calls = Vec::new();
	command.execute(&mut calls, input).unwrap();
	assert_eq!(calls, ["hello"]);
}

#[test]
fn supported_sources_execute_after_restoring_a_literal_mismatch() {
	let text = " \techo hello\n".to_owned();
	assert_dispatch(text.as_str());
	assert_dispatch(&text);
	assert_dispatch(text);
	let array = ["echo", "hello"];
	assert_dispatch(array);
	assert_dispatch(&array);
	assert_dispatch(array.as_slice());
	assert_dispatch(vec!["echo", "hello"]);
	let owned = array.map(str::to_owned);
	assert_dispatch(owned.as_slice());
	assert_dispatch(owned);
	let owned = vec!["echo".to_owned(), "hello".to_owned()];
	assert_dispatch(&owned);
	assert_dispatch(owned);
}

#[test]
fn token_sources_preserve_empty_and_whitespace_containing_arguments() {
	let command = Root::new(Argument::<"first", _, _>::new(
		StringParser,
		Argument::<"second", _, _>::new(
			StringParser,
			Exec::new(|ctx: &mut Vec<String>, first: String, second: String| {
				ctx.extend([first, second]);
				Ok::<_, CommandError>(())
			}),
		),
	));
	let mut calls = Vec::new();
	command.execute(&mut calls, ["", "hello world"]).unwrap();
	assert_eq!(calls, ["", "hello world"]);
}

#[test]
fn failed_argument_parser_restores_token_for_next_branch() {
	let command = Root::new(Choice::new(
		Argument::<"number", _, _>::new(
			I32Parser,
			Exec::new(|_: &mut Vec<String>, _: i32| -> Result<(), CommandError> { panic!("unexpected integer executor") }),
		),
		Argument::<"text", _, _>::new(
			StringParser,
			Exec::new(|ctx: &mut Vec<String>, text: String| {
				ctx.push(text);
				Ok::<_, CommandError>(())
			}),
		),
	));
	let mut calls = Vec::new();
	command.execute(&mut calls, vec!["hello world".to_owned()]).unwrap();
	assert_eq!(calls, ["hello world"]);
}

fn assert_empty<I>(input: I)
where
	I: IntoInputSource,
	CommandError: From<I::Error>,
{
	let command = Root::new(Nil);
	assert!(matches!(command.execute_no_context(input), Err(CommandError::IncompleteCommand)));
}

#[test]
fn empty_sources_report_incomplete_commands() {
	assert_empty("");
	assert_empty(" \t\n");
	assert_empty(String::new());
	assert_empty(&String::new());
	let empty: [&str; 0] = [];
	assert_empty(empty);
	assert_empty(empty.as_slice());
	assert_empty(Vec::<String>::new());
}

fn assert_cursor(source: impl InputSource) {
	assert_eq!(source.remaining_tokens(source.len()).map(|i| i.into_iter().collect::<Vec<_>>()), None);
	assert_eq!(source.remaining_tokens(source.len() + 1).map(|i| i.into_iter().collect::<Vec<_>>()), None);
	let mut input = Input::new(source);
	let start = input.checkpoint();
	assert_eq!(input.next_token(), Some(""));
	assert_eq!(input.remaining_tokens().map(|i| i.into_iter().collect::<Vec<_>>()), Some(vec!["hello world"]));
	assert_eq!(input.next_token(), Some("hello world"));
	assert!(!input.has_remaining());
	assert_eq!(input.remaining_tokens().map(|i| i.into_iter().collect::<Vec<_>>()), None);
	assert_eq!(input.next_token(), None);
	assert_eq!(input.next_token(), None);
	input.restore(start);
	assert!(input.has_remaining());
	assert_eq!(input.next_token(), Some(""));
}

#[test]
fn cursors_restore_after_exhaustion() {
	let tokens = ["", "hello world"];
	assert_cursor(tokens);
	assert_cursor(tokens.as_slice());
	assert_cursor(tokens.map(str::to_owned).to_vec());
}

struct SparseInput([Option<&'static str>; 3]);

const impl InputSource for SparseInput {
	fn get(&self, offset: usize) -> Option<&str> { self.0.get(offset).copied().flatten() }

	fn len(&self) -> usize { self.0.len() }
}

#[test]
fn default_remaining_tokens_skips_missing_entries() {
	let source = SparseInput([Some("first"), None, Some("last")]);
	assert_eq!(source.remaining_tokens(0).unwrap().into_iter().collect::<Vec<_>>(), ["first", "last"]);
	assert_eq!(source.remaining_tokens(1).unwrap().into_iter().collect::<Vec<_>>(), ["last"]);
	assert!(source.remaining_tokens(3).is_none());
}

#[test]
fn empty_trailing_argument_is_not_end_of_input() {
	let command = Root::new(Literal::<"stop", _>::new(Exec::new(|_: &mut ()| -> Result<(), CommandError> {
		panic!("executor must not run with trailing input")
	})));
	assert!(matches!(command.execute_no_context(["stop", ""]), Err(CommandError::TrailingInput(value)) if value.is_empty()));
}

#[test]
fn trailing_whitespace_in_text_does_not_add_dispatch_argument() {
	let command = Root::new(Literal::<"stop", _>::new(Exec::new(|calls: &mut usize| -> Result<(), CommandError> {
		*calls += 1;
		Ok(())
	})));
	let mut calls = 0;
	command.execute(&mut calls, "stop ").unwrap();
	command.execute(&mut calls, "stop\t".to_owned()).unwrap();
	assert_eq!(calls, 2);
}
