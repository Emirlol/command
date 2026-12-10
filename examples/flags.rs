//! Run the built-in tour with `cargo run --example flags`, or supply a command:
//! `cargo run --example flags -- greet Alex --uppercase -n=2 --title=Dr.`
//! `cargo run --example flags -- --help greet`

use std::convert::Infallible;

// The macro uses crate-relative paths in examples belonging to this package.
use command::{
	AppOnly,
	ArgParser,
	Argument,
	Choice,
	CommandContext,
	CommandError,
	ConstSuggester,
	Exec,
	FlagValue,
	Literal,
	NoDefault,
	NoSuggestions,
	OptionFlag,
	Root,
	RustDefault,
	StringParser,
	SwitchFlag,
	U32Parser,
};
use macros::command;

#[derive(Default)]
struct App {
	greetings: u32,
}

fn main() -> Result<(), CommandError> {
	let commands = command! {
		flags {
			switch "uppercase" | 'u' description "Uppercase the greeting";
			// An explicit default produces u32, rather than Option<u32>.
			option "repeat" | 'n': U32Parser description "Number of greetings" default 1u32;
			// `default;` uses String::default(), producing an empty prefix.
			option "prefix" | 'p': StringParser {
				default;
				description "Text to prepend to each greeting";
			}
			// No default produces Option<String>. The provider completes values.
			option "title" | 't': StringParser {
				description "Optional title before the name";
				suggestions ConstSuggester::<{ &["Dr.", "Prof."] }>::default();
			}
		}
		literal "greet" description "Greet someone using the global flags" {
			argument "name": StringParser
				description "The name to greet"
				executes flags |ctx: &mut CommandContext<'_, App, _>, name: String|
			{
				let repeat: u32 = *ctx.flag::<"repeat", _>();
				let prefix: &String = ctx.flag::<"prefix", _>();
				let title: &Option<String> = ctx.flag::<"title", _>();
				let name = match title {
					Some(title) => format!("{title} {name}"),
					None => name,
				};
				let mut greeting = format!("{prefix}Hello, {name}!");
				if *ctx.flag::<"uppercase", _>() {
					greeting = greeting.to_uppercase();
				}
				for _ in 0..repeat {
					println!("{greeting}");
					ctx.app_mut().greetings += 1;
				}
				Ok::<(), Infallible>(())
			}
		}
		// An executor that does not need flags still takes the application context.
		literal "status" 
			description "Show how many greetings were printed" 
			executes |app: &mut App| 
		{
			println!("Greetings printed: {}", app.greetings);
			Ok::<(), Infallible>(())
		}
	};
	let mut app = App::default();

	if std::env::args().len() > 1 {
		// IntoInputSource skips the executable name for std::env::Args.
		if let Some(help) = commands.run(&mut app, std::env::args())? {
			print!("{help}");
		}
		return Ok(());
	}

	for input in [
		"greet Alex",
		"--uppercase greet Alex -n=2 --title=Dr.",
		"greet --prefix=[demo] Sam",
		"status",
		// The terminator lets a positional argument start with a dash.
		"greet -- --guest",
		// Help resolves the remaining command path, regardless of flag position.
		"--help greet",
	] {
		println!("\n> {input}");
		if let Some(help) = commands.run(&mut app, input)? {
			print!("{help}");
		}
	}

	// With async-suggestions enabled, call this method with `.await` instead.
	#[cfg(not(feature = "async-suggestions"))]
	println!("Title completions: {:?}", commands.suggest(&app, "greet Alex --title=P")?);
	Ok(())
}
