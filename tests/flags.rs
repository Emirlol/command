#![allow(incomplete_features)]
#![feature(adt_const_params, unsized_const_params, const_trait_impl, const_default)]

use std::{
	borrow::Cow,
	sync::atomic::{
		AtomicUsize,
		Ordering,
	},
};

use command::{
	AppOnly,
	ArgParser,
	CommandError,
	Exec,
	I32Parser,
	Literal,
	NoDefault,
	OptionFlag,
	Root,
	SuggestionProvider,
	SwitchFlag,
	command,
};

struct CountingParser<'a>(&'a AtomicUsize);
impl ArgParser for CountingParser<'_> {
	type Error = std::num::ParseIntError;
	type Output = i32;

	fn parse(&self, input: &str) -> Result<i32, Self::Error> {
		self.0.fetch_add(1, Ordering::Relaxed);
		input.parse()
	}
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
	use std::task::{
		Context,
		Poll,
		Waker,
	};
	let mut future = std::pin::pin!(future);
	match future.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
		Poll::Ready(result) => result,
		Poll::Pending => panic!("test provider unexpectedly suspended"),
	}
}
#[cfg(feature = "async-suggestions")]
macro_rules! complete {
	($expression:expr) => {
		ready($expression)
	};
}
#[cfg(not(feature = "async-suggestions"))]
macro_rules! complete {
	($expression:expr) => {
		$expression
	};
}

#[test]
fn failures_stop_before_later_parsers_defaults_and_executors() {
	let first = AtomicUsize::new(0);
	let second = AtomicUsize::new(0);
	let defaults = AtomicUsize::new(0);
	let tree = Root::with_flags(
		Literal::<"run", _>::new(Exec::new(AppOnly::new(|calls: &mut usize| {
			*calls += 1;
			Ok::<(), CommandError>(())
		}))),
		(
			OptionFlag::<"first", b'f', _>::with_default(CountingParser(&first), "", || {
				defaults.fetch_add(1, Ordering::Relaxed);
				1
			}),
			OptionFlag::<"second", b's', _>::with_default(CountingParser(&second), "", || {
				defaults.fetch_add(1, Ordering::Relaxed);
				2
			}),
		),
	);
	let mut calls = 0;
	assert!(matches!(tree.execute(&mut calls, "--first=bad --second=2 run"), Err(CommandError::InvalidFlagValue { .. })));
	assert_eq!(first.load(Ordering::Relaxed), 1);
	assert_eq!(second.load(Ordering::Relaxed), 0);
	assert_eq!(defaults.load(Ordering::Relaxed), 0);
	assert_eq!(calls, 0);

	assert!(matches!(tree.execute(&mut calls, "--unknown --first=3 run"), Err(CommandError::UnknownFlag(_))));
	assert_eq!(first.load(Ordering::Relaxed), 1);
	assert!(matches!(tree.execute(&mut calls, "--first=1 -f=2 --second=3 run"), Err(CommandError::DuplicateFlag(_))));
	assert_eq!(first.load(Ordering::Relaxed), 2);
	assert_eq!(second.load(Ordering::Relaxed), 0);
	assert_eq!(defaults.load(Ordering::Relaxed), 0);
	assert_eq!(calls, 0);

	assert!(tree.run(&mut calls, "--help run").unwrap().is_some());
	assert!(tree.run(&mut calls, "run --help").unwrap().is_some());
	tree.inspect("run").unwrap();
	assert!(!complete!(tree.suggest(&(), "run ")).unwrap().is_empty());
	assert_eq!(defaults.load(Ordering::Relaxed), 0);
	assert_eq!(calls, 0);
	assert!(matches!(tree.run(&mut calls, "--help --first=bad run"), Err(CommandError::InvalidFlagValue { .. })));
	assert!(matches!(tree.run(&mut calls, "--help --help run"), Err(CommandError::DuplicateFlag(_))));
	assert!(matches!(tree.run(&mut calls, "--help=yes run"), Err(CommandError::UnexpectedFlagValue(_))));
	assert_eq!(defaults.load(Ordering::Relaxed), 0);

	tree.execute(&mut calls, "run").unwrap();
	assert_eq!(defaults.load(Ordering::Relaxed), 2);
	assert_eq!(calls, 1);
}

#[test]
fn completion_validates_completed_flags_and_stops_before_providers() {
	let parsed = AtomicUsize::new(0);
	let suggested = AtomicUsize::new(0);
	let tree = Root::with_flags(
		Literal::<"run", _>::new(Exec::new(AppOnly::new(|_: &mut ()| Ok::<(), CommandError>(())))),
		(
			OptionFlag::<"count", b'c', _, _, _>::new_full(CountingParser(&parsed), "", NoDefault, CountingSuggestions(&suggested)),
			SwitchFlag::<"verbose", b'v'>::new(""),
		),
	);
	for (input, expected) in [
		("--count --verbose ", "missing"),
		("--count=bad --count=1", "invalid"),
		("--unknown --count=1", "unknown"),
		("--verbose -v --count=1", "duplicate"),
		("--verbose=yes --count=1", "unexpected"),
		("--help --help --count=1", "duplicate"),
		("--unknown=1", "unknown"),
		("--verbose=yes", "unexpected"),
		("--count=1 -c=2", "duplicate"),
	] {
		let error = complete!(tree.suggest(&(), input)).unwrap_err();
		assert!(
			matches!(
				(expected, error),
				("missing", CommandError::MissingFlagValue(_))
					| ("invalid", CommandError::InvalidFlagValue { .. })
					| ("unknown", CommandError::UnknownFlag(_))
					| ("duplicate", CommandError::DuplicateFlag(_))
					| ("unexpected", CommandError::UnexpectedFlagValue(_))
			),
			"{input}"
		);
	}
	assert_eq!(suggested.load(Ordering::Relaxed), 0);
	let before = parsed.load(Ordering::Relaxed);
	assert_eq!(complete!(tree.suggest(&(), "--count=1")).unwrap(), ["--count=12"]);
	assert_eq!(complete!(tree.suggest(&(), "-c 1")).unwrap(), ["12"]);
	assert_eq!(complete!(tree.suggest(&(), "-c ")).unwrap(), ["12"]);
	assert_eq!(parsed.load(Ordering::Relaxed), before);
	assert_eq!(suggested.load(Ordering::Relaxed), 3);
	let candidates = complete!(tree.suggest(&(), "--count=1 ")).unwrap();
	assert_eq!(parsed.load(Ordering::Relaxed), before + 1);
	assert!(candidates.iter().any(|s| s == "run"));
	assert!(!candidates.iter().any(|s| s == "--count" || s == "-c"));
	assert_eq!(complete!(tree.suggest(&(), "-- r")).unwrap(), ["run"]);
	assert!(complete!(tree.suggest(&(), "-- --count=bad ")).unwrap().is_empty());
}

#[test]
fn owned_and_borrowed_sources_reach_flagged_dispatch() {
	let tree = command! {
		flags {
			option "number" | 'n': I32Parser {
				default 7;
				suggestions command::ConstSuggester::<{ &["7", "8"] }>::default();
			}
		}
		literal "run" executes flags |ctx: &mut command::CommandContext<'_, Vec<i32>, _>| {
			let number = *ctx.flag::<"number", _>();
			ctx.app_mut().push(number);
			Ok::<(), CommandError>(())
		}
	};
	let mut output = Vec::new();
	tree.execute(&mut output, "run -n=1".to_owned()).unwrap();
	tree.execute(&mut output, vec!["run".to_owned(), "-n=2".to_owned()]).unwrap();
	let tokens = ["run".to_owned(), "-n=3".to_owned()];
	tree.execute(&mut output, tokens.as_slice()).unwrap();
	tree.execute(&mut output, &tokens).unwrap();
	tree.execute(&mut output, ["run"]).unwrap();
	assert_eq!(output, [1, 2, 3, 3, 7]);
	assert_eq!(complete!(tree.suggest(&(), "--number=")).unwrap(), ["--number=7", "--number=8"]);
}

#[test]
fn twenty_five_flags_support_named_access_help_and_completion() {
	let tree = command! {
		flags {
			switch "f0";
			switch "f1";
			switch "f2";
			switch "f3";
			switch "f4";
			switch "f5";
			switch "f6";
			switch "f7";
			switch "f8";
			switch "f9";
			switch "f10";
			switch "f11";
			switch "f12";
			switch "f13";
			switch "f14";
			switch "f15";
			switch "f16";
			switch "f17";
			switch "f18";
			switch "f19";
			switch "f20";
			switch "f21";
			switch "f22";
			switch "f23";
			switch "f24";

		}
		literal "run" executes flags |ctx: &mut command::CommandContext<'_, (), _>| {
			assert!(*ctx.flag::<"f0", _>());
			assert!(*ctx.flag::<"f24", _>());
			assert!(!*ctx.flag::<"f12", _>());
			Ok::<(), CommandError>(())
		}
	};
	tree.execute_no_context("--f24 run --f0").unwrap();
	assert!(tree.run(&mut (), "run --help").unwrap().unwrap().contains("--f24"));
	assert_eq!(complete!(tree.suggest(&(), "--f24")).unwrap(), ["--f24"]);
}

#[test]
fn rust_defaults_work_inline_and_in_blocks() {
	let tree = command! {
		flags {
			option "count": command::U32Parser default;
			option "text": command::StringParser {
				default;
				description "Text";
				suggestions command::ConstSuggester::<{ &["hello"] }>::default();
			}
			option "optional": command::U32Parser;
		}
		literal "run" executes flags |ctx: &mut command::CommandContext<'_, Vec<(u32, String, Option<u32>)>, _>| {
			let count: u32 = *ctx.flag::<"count", _>();
			let text: String = ctx.flag::<"text", _>().clone();
			let optional: Option<u32> = *ctx.flag::<"optional", _>();
			ctx.app_mut().push((count, text, optional));
			Ok::<(), CommandError>(())
		}
	};
	let mut output = Vec::new();
	tree.execute(&mut output, "run").unwrap();
	tree.execute(&mut output, "run --count=5 --text=hello --optional=9").unwrap();
	assert_eq!(output, [(0, String::new(), None), (5, "hello".to_owned(), Some(9))]);
	assert_eq!(complete!(tree.suggest(&(), "--text=h")).unwrap(), ["--text=hello"]);
}

#[test]
fn rust_default_is_lazy_and_skipped_for_help_and_completion() {
	static DEFAULTS: AtomicUsize = AtomicUsize::new(0);
	struct Value;
	impl Default for Value {
		fn default() -> Self {
			DEFAULTS.fetch_add(1, Ordering::Relaxed);
			Value
		}
	}
	#[derive(Default)]
	struct Parser;
	impl ArgParser for Parser {
		type Error = &'static str;
		type Output = Value;

		fn parse(&self, input: &str) -> Result<Value, Self::Error> { if input == "valid" { Ok(Value) } else { Err("invalid") } }
	}
	let tree = command! {
		flags { option "value": Parser default; }
		literal "run" executes |_: &mut ()| Ok::<(), CommandError>(())
	};
	tree.execute_no_context("run --value=valid").unwrap();
	assert!(tree.execute_no_context("run --value=invalid").is_err());
	tree.run(&mut (), "run --help").unwrap();
	tree.inspect("run").unwrap();
	complete!(tree.suggest(&(), "run ")).unwrap();
	assert_eq!(DEFAULTS.load(Ordering::Relaxed), 0);
	tree.execute_no_context("run").unwrap();
	assert_eq!(DEFAULTS.load(Ordering::Relaxed), 1);
}

#[test]
fn rust_default_tree_can_be_const() {
	fn noop(_: &mut ()) -> Result<(), CommandError> { Ok(()) }
	type ExecFn = fn(&mut ()) -> Result<(), CommandError>;
	type Tree = Root<Literal<"run", Exec<AppOnly<ExecFn>>>, (OptionFlag<"count", 0, I32Parser, command::RustDefault>,)>;
	const TREE: Tree = command! {
		flags { option "count": I32Parser default; }
		literal "run" executes noop as ExecFn
	};
	TREE.execute_no_context("run").unwrap();
}
