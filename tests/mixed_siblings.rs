#![allow(incomplete_features)]
#![feature(adt_const_params, unsized_const_params)]

use std::convert::Infallible;

use command::{
	CommandError,
	ConstSuggester,
	I32Parser,
	StringParser,
	command,
};

#[test]
fn declaration_order_controls_matching_and_commitment() {
	let literals_first = command! {
		literal "all" | "every" {
			argument "reason": StringParser executes |out: &mut Vec<String>, reason: String| { out.push(reason); Ok::<(), Infallible>(()) }
		}
		argument "name": StringParser executes |out: &mut Vec<String>, name: String| { out.push(name); Ok::<(), Infallible>(()) }
	};
	let mut out = Vec::new();
	literals_first.execute(&mut out, "alice").unwrap();
	literals_first.execute(&mut out, "every reason").unwrap();
	assert!(matches!(literals_first.execute(&mut out, "all"), Err(CommandError::IncompleteCommand)));
	assert_eq!(out, ["alice", "reason"]);
	let argument_first = command! {
		argument "name": StringParser executes |out: &mut Vec<String>, name: String| { out.push(name); Ok::<(), Infallible>(()) }
		literal "all" executes |_: &mut Vec<String>| -> Result<(), Infallible> { panic!("shadowed literal") }
	};
	argument_first.execute(&mut out, "all").unwrap();
	assert_eq!(out.last().unwrap(), "all");
	assert!(matches!(argument_first.execute(&mut out, "all extra"), Err(CommandError::TrailingInput(_))));
	let numeric_first = command! {
		argument "number": I32Parser {
			literal "confirm" executes |out: &mut Vec<String>, number: i32| { out.push(number.to_string()); Ok::<(), Infallible>(()) }
		}
		literal "reset" executes |out: &mut Vec<String>| { out.push("reset".into()); Ok::<(), Infallible>(()) }
		literal "42" executes |_: &mut Vec<String>| -> Result<(), Infallible> { panic!("matched argument must commit") }
	};
	numeric_first.execute(&mut out, "reset").unwrap();
	assert!(matches!(numeric_first.execute(&mut out, "42"), Err(CommandError::IncompleteCommand)));
	numeric_first.execute(&mut out, "42 confirm").unwrap();
	assert_eq!(&out[3..], ["reset", "42"]);
}

#[test]
fn mixed_variadics_work_with_flags_and_root_executor() {
	let commands = command! {
		flags { switch "verbose"; }
		executes |out: &mut Vec<String>| { out.push("root".into()); Ok::<(), Infallible>(()) }
		literal "clear" executes |out: &mut Vec<String>| { out.push("clear".into()); Ok::<(), Infallible>(()) }
		var argument "values": I32Parser executes flags |ctx: &mut command::CommandContext<'_, Vec<String>, _>, values: Box<[i32]>| {
			let result = format!("{values:?}:{}", ctx.flag::<"verbose", _>());
			ctx.app_mut().push(result); Ok::<(), Infallible>(())
		}
		literal "reset" executes |out: &mut Vec<String>| { out.push("reset".into()); Ok::<(), Infallible>(()) }
	};
	let mut out = Vec::new();
	for input in ["", "clear", "1 --verbose 2", "reset"] {
		commands.run(&mut out, input).unwrap();
	}
	assert!(matches!(commands.run(&mut out, "1 reset"), Err(CommandError::InvalidArgument { .. })));
	assert_eq!(out, ["root", "clear", "[1, 2]:true", "reset"]);
	let help = plain(&commands.run(&mut out, "--help").unwrap().unwrap());
	assert!(help.starts_with("Usage:\n  [flags] [<command-or-argument> [<arguments>...]]\n"), "{help}");
	assert_eq!(out.len(), 4);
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
fn missing_input_inspects_each_branch_kind_including_wrappers() {
	let literal_first = command! {
		literal "config" {
			executes |_: &mut ()| Ok::<(), Infallible>(())
			literal "reset" executes |_: &mut ()| Ok::<(), Infallible>(())
			argument "key": StringParser {
				executes |_: &mut (), _: String| Ok::<(), Infallible>(())
				literal "remove" executes |_: &mut (), _: String| Ok::<(), Infallible>(())
				argument "value": StringParser executes |_: &mut (), _: String, _: String| Ok::<(), Infallible>(())
			}
		}
	};
	let argument_first = command! {
		literal "config" {
			argument "key": StringParser {
				argument "value": StringParser executes |_: &mut (), _: String, _: String| Ok::<(), Infallible>(())
				literal "remove" executes |_: &mut (), _: String| Ok::<(), Infallible>(())
				executes |_: &mut (), _: String| Ok::<(), Infallible>(())
			}
			literal "reset" executes |_: &mut ()| Ok::<(), Infallible>(())
			executes |_: &mut ()| Ok::<(), Infallible>(())
		}
	};
	let first = plain(&literal_first.inspect("").unwrap());
	assert_eq!(first, plain(&argument_first.inspect("").unwrap()));
	assert!(first.contains("  config:"));
	assert!(first.contains("    <key: String>:"));
	assert!(first.contains("      <value: String>:"));
	assert!(!first.contains("reset:"));
	assert!(!first.contains("remove:"));
	for help in [literal_first.inspect("config").unwrap(), argument_first.inspect("config").unwrap()] {
		let help = plain(&help);
		assert!(help.starts_with("Usage:\n  config <command-or-argument> [<arguments>...]\n"), "{help}");
		assert!(help.contains("    reset:"));
		assert!(help.contains("    <key: String>:"));
	}
}

#[test]
fn mixed_usage_preserves_preceding_arguments_and_ansi_styles() {
	let commands = command! {
		literal "config" {
			argument "scope": StringParser {
				literal "reset" executes |_: &mut (), _: String| Ok::<(), Infallible>(())
				argument "key": StringParser executes |_: &mut (), _: String, _: String| Ok::<(), Infallible>(())
			}
		}
	};
	let help = commands.inspect("config global").unwrap();
	let text = plain(&help);
	assert!(text.starts_with("Usage:\n  config <scope: String> <command-or-argument> [<arguments>...]\n"), "{text}");
	#[cfg(feature = "ansi")]
	assert!(help.contains("\x1b[36m<command-or-argument>\x1b[0m"));
	let root = command! {
		literal "reset" executes |_: &mut ()| Ok::<(), Infallible>(())
		argument "key": StringParser executes |_: &mut (), _: String| Ok::<(), Infallible>(())
	};
	assert!(plain(&root.inspect("").unwrap()).starts_with("Usage:\n  <command-or-argument> [<arguments>...]\n"));
	// Both matched alternatives remain visible, even though the literal wins dispatch.
	let alternatives = plain(&root.inspect("reset").unwrap());
	assert!(alternatives.contains("reset:"));
	assert!(alternatives.contains("<key: String>:"));
}

#[cfg(feature = "async-suggestions")]
fn ready<F: std::future::Future + Send>(future: F) -> F::Output {
	let mut future = std::pin::pin!(future);
	let mut context = std::task::Context::from_waker(std::task::Waker::noop());
	match future.as_mut().poll(&mut context) {
		std::task::Poll::Ready(value) => value,
		std::task::Poll::Pending => panic!("unexpected pending suggestion"),
	}
}

#[test]
fn completion_keeps_both_alternatives_even_after_overlap() {
	let commands = command! {
		literal "all" | "any" {
			literal "literal-child" executes |_: &mut ()| -> Result<(), Infallible> { panic!("completion must not execute") }
		}
		argument "name": StringParser suggestions ConstSuggester::<{ &["alice"] }>::default() {
			literal "argument-child" executes |_: &mut (), _: String| -> Result<(), Infallible> { panic!("completion must not execute") }
		}
	};
	for (input, expected) in [("a", vec!["all", "any", "alice"]), ("all ", vec!["literal-child", "argument-child"])] {
		let result = commands.suggest(&(), input);
		#[cfg(feature = "async-suggestions")]
		let result = ready(result);
		assert_eq!(result.unwrap(), expected);
	}
}
