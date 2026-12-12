#![allow(incomplete_features)]
#![feature(adt_const_params, unsized_const_params, const_trait_impl, const_default)]

use std::{
	borrow::Cow,
	convert::Infallible,
	sync::atomic::{
		AtomicUsize,
		Ordering,
	},
};

use command::{
	ArgParser,
	CommandContext,
	CommandError,
	ConstSuggester,
	I32Parser,
	Root,
	StringParser,
	SuggestionProvider,
	VarArgument,
	command,
};

#[test]
fn variadic_requires_input_and_preserves_order_and_parent_arguments() {
	let commands = command! {
		literal "collect" {
			argument "label": StringParser {
				var argument "values": I32Parser executes |out: &mut Vec<(String, Box<[i32]>)>, label: String, values: Box<[i32]>| {
					out.push((label, values)); Ok::<(), Infallible>(())
				}
			}
		}
	};
	let mut out = Vec::new();
	assert!(matches!(commands.run(&mut out, "collect label"), Err(CommandError::IncompleteCommand)));
	commands.execute(&mut out, "collect single 7").unwrap();
	commands.run(&mut out, ["collect", "many", "1", "-2", "3"]).unwrap();
	commands.execute(&mut out, vec!["collect".to_owned(), "owned".to_owned(), "4".to_owned()]).unwrap();
	assert_eq!(
		out,
		[
			("single".into(), vec![7].into_boxed_slice()),
			("many".into(), vec![1, -2, 3].into_boxed_slice()),
			("owned".into(), vec![4].into_boxed_slice())
		]
	);
}

#[test]
fn variadic_sibling_matching_commits_after_first_value() {
	let commands = command! {
		var argument "numbers": I32Parser executes |out: &mut Vec<String>, values: Box<[i32]>| {
			out.push(format!("{values:?}")); Ok::<(), Infallible>(())
		}
		argument "word": StringParser executes |out: &mut Vec<String>, word: String| {
			out.push(word); Ok::<(), Infallible>(())
		}
	};
	let mut out = Vec::new();
	commands.execute(&mut out, "word").unwrap();
	commands.run(&mut out, "1 2").unwrap();
	assert!(matches!(commands.execute(&mut out, "1 bad 3"), Err(CommandError::InvalidArgument { name: "numbers", value, .. }) if value == "bad"));
	assert_eq!(out, ["word", "[1, 2]"]);
}

struct Item(i32); // Deliberately not Clone.
struct CountingParser<'a>(&'a AtomicUsize);
impl ArgParser for CountingParser<'_> {
	type Error = std::num::ParseIntError;
	type Output = Item;

	fn parse(&self, input: &str) -> Result<Item, Self::Error> {
		self.0.fetch_add(1, Ordering::Relaxed);
		input.parse().map(Item)
	}
}

#[test]
fn parsing_stops_at_first_error_and_executor_errors_propagate() {
	let count = AtomicUsize::new(0);
	let commands = Root::new(VarArgument::<"items", _, _>::new(CountingParser(&count), |out: &mut Vec<i32>, values: Box<[Item]>| {
		out.extend(values.into_iter().map(|item| item.0));
		Ok::<(), Infallible>(())
	}));
	let mut out = Vec::new();
	assert!(commands.execute(&mut out, "1 bad 3").is_err());
	assert_eq!(count.load(Ordering::Relaxed), 2);
	assert!(out.is_empty());
	commands.execute(&mut out, ["4", "5"]).unwrap();
	assert_eq!(out, [4, 5]);
	let failing = command! { var argument "items": I32Parser executes |_: &mut (), _: Box<[i32]>| Err::<(), _>(CommandError::Execution("failed".into())) };
	assert!(matches!(failing.run(&mut (), "1 2"), Err(CommandError::Execution(message)) if message == "failed"));
}

#[test]
fn flags_and_terminator_work_with_variadics() {
	let commands = command! {
		flags { switch "verbose" | 'v'; }
		var argument "items": StringParser executes flags |ctx: &mut CommandContext<'_, Vec<(bool, Box<[String]>)>, _>, items: Box<[String]>| {
			let verbose = *ctx.flag::<"verbose", _>();
			ctx.app_mut().push((verbose, items)); Ok::<(), Infallible>(())
		}
	};
	let mut out = Vec::new();
	commands.run(&mut out, "one -v two -- --literal").unwrap();
	commands.execute(&mut out, ["", "two words"]).unwrap();
	assert_eq!(
		out,
		[
			(true, vec!["one".into(), "two".into(), "--literal".into()].into_boxed_slice()),
			(false, vec!["".into(), "two words".into()].into_boxed_slice())
		]
	);
	assert!(matches!(commands.run(&mut out, "--verbose"), Err(CommandError::IncompleteCommand)));
	assert!(matches!(commands.run(&mut out, "one --unknown two"), Err(CommandError::UnknownFlag(_))));
	assert_eq!(out.len(), 2);
	let plain = command! {
		flags { switch "verbose"; }
		var argument "values": I32Parser executes |out: &mut Vec<i32>, values: Box<[i32]>| { out.extend(values); Ok::<(), Infallible>(()) }
	};
	let mut values = Vec::new();
	plain.execute(&mut values, "1 --verbose 2 -- -3").unwrap();
	assert_eq!(values, [1, 2, -3]);
}

#[test]
fn root_and_parent_executors_handle_empty_input() {
	let root = command! {
		executes |out: &mut Vec<i32>| { out.push(0); Ok::<(), Infallible>(()) }
		var argument "values": I32Parser executes |out: &mut Vec<i32>, values: Box<[i32]>| { out.extend(values); Ok::<(), Infallible>(()) }
	};
	let mut out = Vec::new();
	root.run(&mut out, "").unwrap();
	root.run(&mut out, "1 2").unwrap();
	assert!(root.run(&mut out, "bad").is_err());
	assert_eq!(out, [0, 1, 2]);
	assert!(plain(&root.inspect("").unwrap()).starts_with("Usage:\n  [<values: i32>...]\n"));
	let parent = command! {
		literal "sum" {
			executes |out: &mut Vec<i32>| { out.push(0); Ok::<(), Infallible>(()) }
			var argument "values": I32Parser executes |out: &mut Vec<i32>, values: Box<[i32]>| { out.push(values.into_iter().sum()); Ok::<(), Infallible>(()) }
		}
	};
	parent.run(&mut out, "sum").unwrap();
	parent.run(&mut out, "sum 4 5").unwrap();
	assert_eq!(out, [0, 1, 2, 0, 9]);
}

fn plain(text: &str) -> String {
	let mut result = String::new();
	let mut chars = text.chars();
	while let Some(ch) = chars.next() {
		if ch == '\x1b' {
			for code in chars.by_ref() {
				if code == 'm' {
					break;
				}
			}
		} else {
			result.push(ch);
		}
	}
	result
}

#[test]
fn help_shows_repetition_and_element_type_without_executing() {
	let commands = command! {
		literal "sum" {
			var argument "values": I32Parser {
				description { "Numbers to add" }
				executes |_: &mut (), _: Box<[i32]>| -> Result<(), Infallible> { panic!("help must not execute") }
			}
		}
	};
	for input in ["sum", "sum 1 2", "sum bad"] {
		let help = commands.inspect(input).unwrap();
		let text = plain(&help);
		assert!(text.starts_with("Usage:\n  sum <values: i32>...\n"), "{text}");
		assert!(text.contains("<values: i32>...: Numbers to add"));
		assert!(!text.contains("Vec"));
		#[cfg(feature = "ansi")]
		assert!(help.contains("\x1b[36m...\x1b[0m"));
	}
	let flagged = command! {
		flags { switch "verbose"; }
		var argument "items": I32Parser executes |_: &mut (), _: Box<[i32]>| -> Result<(), Infallible> { panic!("help must not execute") }
	};
	for input in ["--help", "help", "1 --help 2"] {
		assert!(plain(&flagged.run(&mut (), input).unwrap().unwrap()).starts_with("Usage:\n  [flags] <items: i32>...\n"));
	}
	let root = command! { var argument "items": I32Parser executes |_: &mut (), _: Box<[i32]>| Ok::<(), Infallible>(()) };
	assert!(plain(&root.inspect("").unwrap()).starts_with("Usage:\n  <items: i32>...\n"));
}

struct CountingSuggestions<'a>(&'a AtomicUsize);
#[cfg(not(feature = "async-suggestions"))]
impl SuggestionProvider<()> for CountingSuggestions<'_> {
	fn suggest<'c>(&'c self, _: &'c (), _: &str) -> impl IntoIterator<Item = Cow<'c, str>> {
		self.0.fetch_add(1, Ordering::Relaxed);
		vec![Cow::Borrowed("12")]
	}
}
#[cfg(feature = "async-suggestions")]
impl SuggestionProvider<()> for CountingSuggestions<'_> {
	async fn suggest<'c>(&'c self, _: &'c (), _: &str) -> impl IntoIterator<Item = Cow<'c, str>> {
		self.0.fetch_add(1, Ordering::Relaxed);
		vec![Cow::Borrowed("12")]
	}
}
#[cfg(feature = "async-suggestions")]
fn ready<F: std::future::Future + Send>(future: F) -> F::Output {
	let mut future = std::pin::pin!(future);
	let mut context = std::task::Context::from_waker(std::task::Waker::noop());
	match future.as_mut().poll(&mut context) {
		std::task::Poll::Ready(result) => result,
		std::task::Poll::Pending => panic!("unexpected pending suggestion"),
	}
}

#[test]
fn completion_repeats_and_stops_at_invalid_completed_values() {
	let parses = AtomicUsize::new(0);
	let suggestions = AtomicUsize::new(0);
	let commands = Root::new(VarArgument::<"items", _, _, "", _>::with_suggestions(
		CountingParser(&parses),
		|_: &mut (), _: Box<[Item]>| -> Result<(), Infallible> { panic!("completion must not execute") },
		CountingSuggestions(&suggestions),
	));
	for input in ["", "1 ", "1 2 1", "1 2 3 "] {
		let result = commands.suggest(&(), input);
		#[cfg(feature = "async-suggestions")]
		let result = ready(result);
		assert_eq!(result.unwrap(), ["12"]);
	}
	assert_eq!(suggestions.load(Ordering::Relaxed), 4);
	parses.store(0, Ordering::Relaxed);
	let result = commands.suggest(&(), "1 bad 3 ");
	#[cfg(feature = "async-suggestions")]
	let result = ready(result);
	assert!(result.unwrap().is_empty());
	assert_eq!(parses.load(Ordering::Relaxed), 2);
	assert_eq!(suggestions.load(Ordering::Relaxed), 4);
	let nested = command! {
		literal "pick" {
			var argument "items": StringParser {
				suggestions ConstSuggester::<{ &["alpha", "beta"] }>::default()
				executes |_: &mut (), _: Box<[String]>| Ok::<(), Infallible>(())
			}
		}
	};
	let result = nested.suggest(&(), "pick alpha b");
	#[cfg(feature = "async-suggestions")]
	let result = ready(result);
	assert_eq!(result.unwrap(), ["beta"]);
}

#[test]
fn variadic_tree_can_be_const() {
	type Run = fn(&mut Vec<i32>, Box<[i32]>) -> Result<(), Infallible>;

	fn collect(out: &mut Vec<i32>, values: Box<[i32]>) -> Result<(), Infallible> {
		out.extend(values);
		Ok(())
	}

	const TREE: Root<VarArgument<"values", I32Parser, Run>> = command! {
		var argument "values": I32Parser executes collect as Run
	};

	let mut out = Vec::new();
	TREE.execute(&mut out, "1 2 3").unwrap();
	assert_eq!(out, [1, 2, 3]);
}
