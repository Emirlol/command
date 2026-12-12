A command parser library in rust. Name is not fully decided yet, may change in the future.

This library is meant for command trees that will be fully defined at compile time.

## How It Works

Every node in the tree is defined using the type system, starting from `Root`:

```rust,ignore
let command: Root< // The root node with the convenience methods to execute and inspect the command tree
	Choice< // A choice node, which will try to parse the input with the first child, and if it fails, will try the second child
		Literal< // A literal node that will match a literal string input
			"hello", // The literal string to match
			WithExec< // A node that has both an executor and children, meaning the children of the node in this node are optional and may be omitted (in which case, this WithExec's executor will run)
				Argument< // An Argument node that will parse an argument with a parser type
					"name", // The name of the argument being expected, for help output & general convenience
					StringParser, // The parser type to use for this argument, which will parse the input into a value of the type that the parser returns. Custom argument parsers can be defined by implementing the `ArgParser` trait.
					Exec< // Executor wrapper node to not pollute the type system for functions for any node trait impls
						// The executor function of this node. For executors, the first parameter is always the context for the command tree, which may hold state, mpsc channels, or anything else you want to pass into the executor.
						// The context will be passed in at the root, and will be available on any executor node.
						// The rest of the parameters are the arguments that have been parsed from the parent `Argument` nodes in the execution path, in the order of the nodes in the tree.
						// This means a node has access to the arguments of its parent nodes, but not its children.
						fn(&mut (), String) -> Result<(), Infallible>,
					>,
				>,
				fn(&mut ()) -> Result<(), Infallible>, // The executor of this `WithExec`
			>,
		>,
		Choice< // Choice nodes can be chained to create a tree of sibling nodes
			Literal<"hello2", Argument<"name", StringParser, Exec<fn(&mut (), String) -> Result<(), Infallible>>>>,
			Literal<
				"test",
				Argument<
					"arg1",
					StringParser,
					WithExec<
						Argument<"arg2", StringParser, Argument<"arg3", StringParser, Exec<fn(&mut (), String, String, String) -> Result<(), Infallible>>>>,
						fn(&mut (), String) -> Result<(), Infallible>,
					>,
				>,
			>,
		>,
	>,
> = command! { /*...*/ }
```

(This is the type for the [basics.rs](./examples/basics.rs) example, you should check it out for the full example.)

An explanation of the node types are available in the above snippet.
The only exception is that, strictly speaking, executors are child nodes of the node they are defined in, but they are not part of the tree structure and are not considered when parsing inputs or inspecting the tree. They are only called when the node is reached during execution.

---

Naturally, this is very verbose and does not help much. The tree is intended to be generated with the `command!` macro, which will create the tree for you and you can store the tree in a variable by relying on type inference.

The type is only needed if you want to use it as a generic parameter, or need to store the command tree as a `const` variable (in which case, you'll also need your custom `ArgParser`s to const-impl `Default` - if you don't have any, you're good to go as it's already const-impl for all basic parsers).

If you _do_ need to do one of these, use your IDE to check the type and just copy it from there (and optionally type-alias it to something more suitable), as there doesn't seem to be an intended way to get/build macro outputs' types otherwise.

## `command!`

This is the intended way to define a command tree, and has a mini-DSL.

This macro will return a command tree that stems from a `Root` node, and can be executed with the `.execute` method.
This method has 2 parameters, a context and the string input to parse. The context can be anything, and will be passed into the child nodes' executors during execution. If you don't need to pass any state or context to the child nodes, use `&mut ()` as the type.

There are a few rules to the macro:

- Each scope defines a node. There are two types of nodes: `literal` and `argument`.
  - ```rust,ignore
    literal "name" {
        // children
    }

    argument "name": ParserType {
        // children
    }
    ```
- Each scope can optionally add an execution function with the `executes` keyword. This can be a closure expr or a function path. The expected method signature is `(&mut ContextType, {args*}) -> Result<(), {Any error type}>`.
  The args in a node will depend on the parent `argument` nodes in the execution path.

  The root of the macro might also have an executor, which will be called in the case of an empty input or input with only flags. The root executor will receive the context and no arguments, as it has no parent nodes.

  Nodes that do not have executors can still parse inputs and delegate to the child nodes it has, but will return an `Err(CommandError::IncompleteCommand)` if it's called by itself without any trailing input or children.
  - ```rust,ignore
    literal "name" {
        executes |context: &mut ContextType| {
            // ...
        }
    }

    // Alternatively for leaf nodes:
    literal "name" executes |context: &mut ContextType| {
        // ...
    }

    // With the function path:
    literal "name" executes my_function // Where my_function: fn(&mut ContextType) -> Result<(), {Any error type}>

    // With aliases - this node will match any of the names in the list, and will execute the same executor for all of them, or delegate to the children if there are any.
    // Prefer this over defining multiple literal nodes with the same executor, as it will reduce the size of the command tree and improve performance.
    // The compiler will most likely also help make the dispatch faster as it can see what the possible inputs are at compile time, as they are implemented as a const array of string slices.
    literal "name1" | "name2" | "name3" executes |context: &mut ContextType| {
        // ...
    }
    ```

  - ```rust,ignore
    // Arguments are collected in a stack, passed onto the node that has the executor.
     argument "arg1": StringParser {
         executes |context: &mut ContextType, arg1: String| { // arg1 from this node's arguments will be fed to this executor after being parsed
             // ...
         }

         argument "arg2": I32Parser {
             executes |context: &mut ContextType, arg1: String, arg2: i32| { // arg1 string from the parent node will be parsed, and arg2 from this node will also be parsed, both of which will be fed into this executor
                 // ...
             }
         }
     }
    ```

- Nodes may define descriptions for the help page with the `description` keyword. This is optional, and if not defined, `No description provided.` will be printed instead.
  - The description can be any expression that evaluates to a const &'static str. This includes string literals, `concat!` expressions, r#...# raw string literals, names of const variables, etc. Preferably, the description should be a single line.
  - ```rust,ignore
    literal "name1" description "This is a description for the help page." {
        // ...
    }

    literal "name2" {
        description {
            concat!("This is a ", "description expression.")
        }
        // ...
    }

    literal "name3" description "This is a description for the help page." executes |context: &mut ContextType| {
        // ...
    }


    argument "arg1": StringParser description "This is a description for the help page." {
        // ...
    }

    argument "arg2": StringParser description "This is a description for the help page." executes |context: &mut ContextType, arg1: String| {
        // ...
    }
    ```
- Literal, argument, and variadic argument nodes can be siblings. Duplicate literal spellings (including aliases) and duplicate argument names are rejected separately, but a literal may share an argument's metadata name as argument names aren't used for matching.
- Siblings are tried in declaration order. 
  This means that if argument and literal nodes are siblings, depending on the parser type, the literal nodes might not be accessible; e.g., if the type is `StringParser` or another parser that accepts any string, the literal nodes will be shadowed by the argument node.

	It's recommended to always put literal nodes at the top of the sibling list, then argument nodes at the bottom, sorted in the order that you want them to be tried. If there's an argument parser that is more expensive than others, you can also put it last to avoid unnecessary parsing attempts to help performance in the average case (presuming that the different argument nodes are all equally likely to be used).

  This is also useful for performance reasons: literal nodes are very cheap to match against (literally 1 string comparison), while argument nodes require parsing and are more expensive. It might also help to put the more common literal nodes higher in the sibling list, though there are no guarantees as it depends on the compiler.
- Help and completion expose alternatives even when declaration order shadows them during execution.

### Variadic arguments

Use `var argument` to parse **one or more** remaining positional tokens into a `Box<[Parser::Output]>`. A variadic node is terminal: it must declare an executor and cannot have child nodes.

```rust,ignore
let commands = command! {
    literal "sum" {
        var argument "values": I32Parser
            description "Numbers to add"
            executes |_: &mut (), values: Box<[i32]>| {
                println!("{}", values.iter().sum::<i32>());
                Ok::<(), std::convert::Infallible>(())
            }
    }
};
commands.run(&mut (), "sum 1 2 3")?;
```

Missing values produce `IncompleteCommand`. Failure to parse the first token permits another sibling argument to match; after the first successful value, a later parse failure stops execution immediately. A parent or root executor can handle the no-value case. As flags are removed before dispatch, flags can be between var arg tokens, and `--` allows subsequent values to begin with a dash.

## Examples

Example command tree definitions can be found in [examples](./examples).

## Help

`Root::run` handles the `help` command and the `--help` flag and returns its formatted help page as `Ok(Some(String))`. For ordinary commands it returns `Ok(None)` after running the executor. `run` does not write to stdout or stderr; executors control their own side effects.

If this kind of auto-help is not desired, you can use `Root::execute` to directly match and execute commands, or `Root::inspect` to get the help page for a specific command without executing it (without the `help` keyword).

```rust,ignore
let help = command.inspect("")?;
let command_help = command.inspect("user ban")?;
```

Use the returned `Some(help)` from `run` to print, transmit, or otherwise handle the built-in help response. Executors still return `Result<(), _>` and manage any output or other side effects themselves.

The help page includes a usage line, command descriptions, and positional arguments indented beneath the commands that take them. Enable the opt-in `ansi` feature to add ANSI styling. When enabled, escape codes are included in strings returned by `inspect`.

## Global flags

Add one `flags` block at the root of a `command!` tree. Flags can appear before, between, or after command tokens. The scanner removes them before command dispatch, while keeping the original token strings in their input source.

```rust,ignore
let commands = command! {
  flags {
      option "format" | 'f': StringParser {
          description "Output format";
          default "text";
          suggestions ConstSuggester::<{ &["text", "json"] }>::default();
      }
      switch "verbose" | 'v' description "Show details";
  }
  literal "show" executes flags |ctx: &mut CommandContext<'_, App, _>| {
      let format: &String = ctx.flag::<"format", _>();
      let verbose: &bool = ctx.flag::<"verbose", _>();
      // ctx.app() and ctx.app_mut() access the application context.
      Ok::<(), Infallible>(())
  }
};
```

There are 2 types of flags: `option` and `switch`.

- `option` flag needs a value to be provided, which will be parsed via the provided `ArgParser`, and can customize its default value if the flag is not present.
  - Macro declaration:
    - `option "name" | 'n': ParserType;`
    - Attributes can be defined inline:
      `option "name" | 'n': ParserType default DefaultExpression description "Description of the option" suggestions ProviderExpression;`
      If you want to use the `Default` impl of the value type instead of providing an expression, you can end the attributes with `default;`. It has to be the last attribute in this case.
    - Or in a block:
      ```rust,ignore
      option "name" | 'n': ParserType {
        // For options that have a default value provider:
        default DefaultExpression;
        // Or alternatively, to use the `Default` impl of the value type:
        default;
        description "Description of the option";
        suggestions ProviderExpression;
      }
      ```
  - Expected flag syntax:
    - `--name=value` or `--name value` for long names
    - `-n=value` or `-n value` for short names
    - Values starting with `-` must use the `--name=value` or `-n=value` syntax, such as `--count=-5`.
- `switch` flag is to indicate the presence of a flag, and will be set to `true` if the flag is present, and `false` if it is not.
  - Macro declaration:
    - `switch "name" | 'n' description "Description of the switch";`
  - Expected flag syntax:
    - `--name` for long names
    - `-n` for short names

Short names are optional, and can be omitted if not needed. The `| 'n'` part can be left out in the macro declaration.

`--` ends flag parsing; subsequent tokens go to the command tree.

Flags are optional for executors, unlike the context. An executor can opt-in to flags by adding the `flags` keyword (`executes flags ...`) to receive a `&mut CommandContext<'_, <Ctx>, _>` as the first argument instead of the usual `&mut <Ctx>`, which holds both the app context and the parsed flag values together. A plain `executes` function only receives the app context as `&mut <Ctx>` and works in the same tree as other `executes flags` nodes - the distinction is made at the executor level and different executors do not touch each other.
The macro fills the final `_` in an inline `CommandContext` type with the generated flag value tuple.

Supplying a flag twice is an error, including through its short alias.

Use `default;` without a following expression to use the parser output's Rust `Default` implementation. It is supported inline (`option "count": U32Parser default;`) and in a block (`option "name": StringParser { default; description "Name"; }`). The semicolon is required, and it can't be followed by any other attributes. This produces `Parser::Output` and requires that type to implement `Default`.

An option without a `default` has the type `Option<Parser::Output>` in the context. A default expression is converted into the parser output type and evaluated only when its flag is absent, after successful flag parsing for execution. Help and completion do not evaluate defaults. `Root::run` accepts `--help` anywhere before `--` and shows help for the remaining command path; `Root::execute` treats it as an unknown flag. Help pages include the root flags, and suggestions include unused flag names and values from an option's `suggestions` provider.

Flag specs live in the `Root` node, as `Root<Children, Flags>`.

## Suggestions

`Root::suggest` treats the last input token as the prefix being completed:

```rust,ignore
let candidates = command.suggest(&context, &["user", "ad"]);
```

Literal names and aliases that start with the prefix are returned. This can also with flag names.

The values of argument nodes and option-type flags can also be completed via the use of a `SuggestionProvider` implementation. This can be done via the `suggestions ProviderExpression;` clause to provide finite or context-dependent candidates.

For a synchronous provider, `ProviderExpression` can be a closure taking the context and the current prefix, and returning any `IntoIterator` of `String`, `&str`, or `Cow<str>` values. This example returns the first matching user:

```rust,ignore
argument "user": StringParser
    suggestions |users: &Vec<String>, prefix: &str| {
        users.iter().find(|user| user.starts_with(prefix)).cloned().into_iter()
    }
    executes |_: &mut (), _: String| Ok::<(), std::convert::Infallible>(())
```

With `async-suggestions`, use an async closure. The provider future is awaited before its iterator is added to the candidate list:

```rust,ignore
argument "user": StringParser
    suggestions async |users: &Vec<String>, prefix: &str| {
        fetch_names(users, prefix).await.into_iter()
    }
    executes |_: &mut (), _: String| Ok::<(), std::convert::Infallible>(())
```

Async closures must be `Send + Sync`, and their returned futures must be `Send`.

To return a lazy iterator borrowing from the context, give a function an explicit context lifetime. `fn_suggestions` checks that it satisfies the same signature as `SuggestionProvider`:

```rust,ignore
fn matching_users<'c>(users: &'c Vec<String>, prefix: &str)
    -> impl Iterator<Item = std::borrow::Cow<'c, str>>
{
    users.iter()
        .filter(move |user| user.starts_with(prefix))
        .map(|user| std::borrow::Cow::Borrowed(user.as_str()))
}

argument "user": StringParser
    suggestions fn_suggestions(matching_users)
    executes |_: &mut (), _: String| Ok::<(), std::convert::Infallible>(())
```

The borrowed candidates remain valid for the lifetime of the context passed to `Root::suggest`.
With `async-suggestions`, make `matching_users` an `async fn` with the same parameters and iterator return type.

By default, argument nodes and option-type flags have no suggestions, and will return an empty list of candidates.

Suggestion providers receive immutable application context for possible use in generating the suggestions (e.g., database queries, API calls, table lookups) and must not cause side effects.

By default, providers and traversal are synchronous. Enable the `async-suggestions` feature to use async providers and await `Root::suggest`.
Async flag completion retains parsed values while awaiting a provider, so those values must be `Send`, and the flag specs must be `Sync`.
The caller is responsible for tokenization, cursor handling, and deciding how to display candidates.

There are some convenience suggesters that are implemented for you to use, such as:

- `ConstSuggester` which has a const slice of candidates, e.g. `ConstSuggestions::<{ &["one", "two", "three"] }> {}`.
- `BoolSuggester` for `true`/`false` values (which is just sugar for `ConstSuggestions::<{ &["true", "false"] }> {}`).
- `PathSuggester` for paths, which is strictly synchronous-only to not require a new dependency as `std::fs` is inherently synchronous.
  It uses `std::fs` to read the filesystem and return candidates that match the prefix.
  Note that it has no filters or sanitization, so it will have access to the entire filesystem the executable has access to.
  Use with caution, and consider implementing your own `SuggestionProvider` that wraps `PathSuggester` to filter or sanitize the results.
  The same goes for async `PathSuggester` as well - implement your own if needed.

If your use case is not covered, you can implement `SuggestionProvider` for your own suggestion provider. If you believe there's a very commonly-used suggestion provider but missing from the library, please open an issue.

## Features

- `argv`: Adds support for argv crate, which allows iterating over the commandline arguments via an `Iterator<Item = &'static OsStr>` implementation. This is mainly for convenience, as it allows you to put in `argv::iter()` as the command input, which will convert the OsStr references into str references for you. This will skip the first argument, which is the executable itself.
- `ansi`: Adds ANSI styling to generated help output. It is disabled by default and adds no dependency.
- `async-suggestions`: Makes suggestion providers and `Root::suggest` asynchronous. Disabled by default as it's meant to be mutually exclusive with synchronous suggestion providers, which is the default.
