use std::fmt::Write as _;

use crate::{
	FlagParser,
	Input,
	InputError,
	InputSource,
	NodeMetadata,
	WriteNode,
};

#[derive(Clone, Copy)]
enum HelpStyle {
	Heading,
	Literal,
	Placeholder,
	ArgumentType,
}

#[inline(always)]
fn push_styled(output: &mut String, text: impl std::fmt::Display, style: HelpStyle) {
	#[cfg(feature = "ansi")]
	{
		let code = match style {
			HelpStyle::Heading => "1;32",
			HelpStyle::Literal => "1;34",
			HelpStyle::Placeholder => "36",
			HelpStyle::ArgumentType => "1;33",
		};
		let _ = write!(output, "\x1b[{code}m{text}\x1b[0m");
	}
	#[cfg(not(feature = "ansi"))]
	{
		let _ = style;
		let _ = write!(output, "{text}");
	}
}

/// Appends a flags section using the same styles as inspected command nodes.
pub(crate) fn write_flags_help<F: FlagParser>(output: &mut String, flags: &F) {
	push_styled(output, "Flags:", HelpStyle::Heading);
	output.push('\n');
	flags.write_help(output);
	output.push('\n');
}

pub(crate) fn write_flag_help<const NAME: &'static str, const SHORT: u8>(output: &mut String, value_type: Option<&str>, description: &str) {
	output.push_str("  ");
	push_styled(output, format_args!("--{NAME}"), HelpStyle::Literal);
	if SHORT != 0 {
		output.push_str(", ");
		push_styled(output, format_args!("-{}", char::from(SHORT)), HelpStyle::Literal);
	}
	if let Some(value_type) = value_type {
		output.push(' ');
		push_typed_placeholder(output, "<value: ", value_type);
	}
	if !description.is_empty() {
		output.push_str(": ");
		output.push_str(description);
	}
	output.push('\n');
}

#[inline(always)]
pub(crate) fn argument_type_name<T>() -> &'static str {
	let name = std::any::type_name::<T>();
	if let Some((_, tail)) = name.rsplit_once("::") { tail } else { name }
}

#[inline(always)]
fn push_typed_placeholder(output: &mut String, prefix: &str, value_type: &str) {
	push_styled(output, prefix, HelpStyle::Placeholder);
	push_styled(output, value_type, HelpStyle::ArgumentType);
	push_styled(output, ">", HelpStyle::Placeholder);
}

#[inline(always)]
fn push_argument_placeholder(output: &mut String, placeholder: &str) {
	if let Some(single) = placeholder.strip_suffix("...") {
		push_argument_placeholder(output, single);
		push_styled(output, "...", HelpStyle::Placeholder);
		return;
	}
	if let Some((name, value_type)) = placeholder.strip_prefix('<').and_then(|inner| inner.strip_suffix('>')).and_then(|inner| inner.split_once(": ")) {
		let prefix_len = name.len() + 3;
		push_typed_placeholder(output, &placeholder[..prefix_len], value_type);
	} else {
		push_styled(output, placeholder, HelpStyle::Placeholder);
	}
}

#[inline(always)]
fn push_styled_usage(output: &mut String, usage: &str) {
	let mut remaining = usage;
	while let Some(start) = remaining.find('<') {
		push_styled(output, &remaining[..start], HelpStyle::Heading);
		let placeholder = &remaining[start..];
		let Some(end) = placeholder.find('>') else {
			push_styled(output, placeholder, HelpStyle::Heading);
			return;
		};
		let end = end + 1 + if placeholder[end + 1..].starts_with("...") { 3 } else { 0 };
		push_argument_placeholder(output, &placeholder[..end]);
		remaining = &placeholder[end..];
	}
	push_styled(output, remaining, HelpStyle::Heading);
}

/// Separates a typed argument placeholder (including repetition) from its description.
fn split_argument_help(line: &str) -> Option<(&str, &str)> {
	if !line.starts_with('<') {
		return None;
	}
	line.match_indices('>').find_map(|(end, _)| {
		if line[end..].starts_with(">...: ") {
			Some((&line[..end + 4], &line[end + 6..]))
		} else if line[end..].starts_with(">: ") {
			Some((&line[..end + 1], &line[end + 3..]))
		} else {
			None
		}
	})
}

const MIXED_USAGE: &str = "<command-or-argument> [<arguments>...]";

/// Check only the immediate children, ignoring their descendants.
fn has_mixed_layer<'a>(lines: impl Iterator<Item = &'a str>, parent_indent: usize) -> bool {
	let mut child_indent = None;
	let mut literal = false;
	let mut argument = false;
	for line in lines {
		let content = line.trim_start();
		let indent = line.len() - content.len();
		if indent <= parent_indent {
			break;
		}
		let level = *child_indent.get_or_insert(indent);
		if indent != level {
			continue;
		}
		if content.starts_with('<') {
			argument = true;
		} else {
			literal = true;
		}
		if literal && argument {
			return true;
		}
	}
	false
}

/// Formats inspected command metadata as a concise help page.
///
/// The `path` is the command path selected after the `help` command. With the
/// `ansi` feature enabled, the returned string contains ANSI escape codes.
pub(crate) fn format_help_output(tree_output: &str, path: &[&str], executable_without_input: bool, has_flags: bool) -> String {
	let mut output = String::with_capacity(tree_output.len() + 64);
	push_styled(&mut output, "Usage:", HelpStyle::Heading);
	output.push('\n');
	output.push_str("  ");
	let root_variadic = if tree_output.lines().count() == 1 {
		split_argument_help(tree_output.trim())
			.map(|(placeholder, _)| placeholder)
			.filter(|placeholder| placeholder.ends_with("..."))
	} else {
		None
	};
	let usage = if path.is_empty() && has_mixed_layer(tree_output.lines(), 0) {
		let positional = if executable_without_input { format!("[{MIXED_USAGE}]") } else { MIXED_USAGE.to_owned() };
		if has_flags { format!("[flags] {positional}") } else { positional }
	} else if let Some(placeholder) = root_variadic {
		let mut usage = if has_flags { "[flags] ".to_owned() } else { String::new() };
		if executable_without_input {
			usage.push('[');
		}
		usage.push_str(placeholder);
		if executable_without_input {
			usage.push(']');
		}
		usage
	} else if path.is_empty() && executable_without_input {
		match (tree_output.is_empty(), has_flags) {
			(true, false) => "(no arguments)".to_owned(),
			(true, true) => "[flags]".to_owned(),
			(false, false) => "[<command> [<arguments>...]]".to_owned(),
			(false, true) => "[flags] [<command> [<arguments>...]]".to_owned(),
		}
	} else {
		format_usage(tree_output, path)
	};
	push_styled_usage(&mut output, &usage);
	output.push_str("\n\n");

	if !tree_output.is_empty() {
		push_styled(&mut output, "Commands:", HelpStyle::Heading);
		output.push('\n');
		for line in tree_output.lines() {
			let indent = &line[..line.len() - line.trim_start().len()];
			let content = line.trim_start();
			output.push_str(indent);
			if content.starts_with('<') {
				if let Some((placeholder, description)) = split_argument_help(content) {
					push_argument_placeholder(&mut output, placeholder);
					output.push_str(": ");
					output.push_str(description);
				} else {
					output.push_str(content);
				}
			} else if let Some((literal, description)) = content.split_once(": ") {
				push_styled(&mut output, literal, HelpStyle::Literal);
				output.push_str(": ");
				output.push_str(description);
			} else {
				output.push_str(content);
			}
			output.push('\n');
		}
		output.push('\n');
	}

	output
}

#[inline(always)]
fn format_usage(tree_output: &str, path: &[&str]) -> String {
	if path.is_empty() {
		return "<command> [<arguments>...]".to_owned();
	}

	let known_literals: Vec<Vec<&str>> = tree_output
		.lines()
		.filter_map(|line| line.trim_start().split_once(": ").map(|(name, _)| name))
		.filter(|name| !name.starts_with('<'))
		.map(|name| name.split(" | ").collect())
		.collect();
	let command_path: Vec<&str> = path.iter().copied().filter(|token| known_literals.iter().any(|aliases| aliases.contains(token))).collect();
	if command_path.is_empty() {
		return "<command> [<arguments>...]".to_owned();
	}

	let mut ancestors: Vec<(usize, Vec<&str>)> = Vec::new();
	let mut target = None;
	for (index, line) in tree_output.lines().enumerate() {
		let indent = line.len() - line.trim_start().len();
		let content = line.trim_start();
		while ancestors.last().is_some_and(|(parent_indent, _)| *parent_indent >= indent) {
			ancestors.pop();
		}
		let Some((name, _)) = content.split_once(": ") else {
			continue;
		};
		if name.starts_with('<') {
			continue;
		}

		let aliases: Vec<&str> = name.split(" | ").collect();
		let matches_path = ancestors.len() + 1 == command_path.len()
			&& ancestors.iter().zip(&command_path).all(|((_, parent_aliases), token)| parent_aliases.contains(token))
			&& aliases.contains(command_path.last().unwrap());
		if matches_path {
			target = Some((index, indent));
		}
		ancestors.push((indent, aliases));
	}

	let mut usage = command_path.join(" ");
	if let Some((target_index, target_indent)) = target {
		let mut argument_indent = target_indent;
		let mut has_child_command = false;
		for (index, line) in tree_output.lines().enumerate().skip(target_index + 1) {
			let indent = line.len() - line.trim_start().len();
			let content = line.trim_start();
			if indent <= target_indent {
				break;
			}
			if indent > argument_indent && has_mixed_layer(tree_output.lines().skip(index), argument_indent) {
				usage.push(' ');
				usage.push_str(MIXED_USAGE);
				return usage;
			}
			if content.starts_with('<') {
				if indent <= argument_indent {
					break;
				}
				if let Some((placeholder, _)) = split_argument_help(content) {
					usage.push(' ');
					usage.push_str(placeholder);
					argument_indent = indent;
				}
			} else {
				has_child_command = true;
				break;
			}
		}
		if has_child_command && usage == command_path.join(" ") {
			usage.push_str(" <command>");
		}
	}

	usage
}

/// A visitor that collects metadata about nodes. This is used to generate the /help command.
pub struct NodeInspector {
	pub output: String,
	depth: usize,
}

impl NodeInspector {
	#[inline(always)]
	pub fn new() -> Self {
		Self {
			output: String::with_capacity(256),
			depth: 0,
		}
	}

	#[inline(always)]
	pub fn reset(&mut self) {
		self.output.clear();
		self.depth = 0;
	}

	#[inline(always)]
	pub fn inspect<Node>(&mut self) -> Result<(), InspectionError>
	where
		Node: WriteNode,
	{
		let indent = "  ".repeat(self.depth + 1);
		self.output.push_str(&indent);
		Node::write_node(&mut self.output).map_err(|_| InspectionError::IncompleteCommand)?;
		self.output.push('\n');

		Ok(())
	}

	#[inline(always)]
	pub(crate) fn branch(&self) -> Self {
		Self {
			output: String::with_capacity(256),
			depth: self.depth,
		}
	}

	#[inline(always)]
	pub(crate) fn at_child<F>(&mut self, inspect: F) -> Result<(), InspectionError>
	where
		F: FnOnce(&mut Self) -> Result<(), InspectionError>,
	{
		self.depth += 1;
		let result = inspect(self);
		self.depth -= 1;
		result
	}

	#[inline(always)]
	pub(crate) fn append(&mut self, other: Self) { self.output.push_str(&other.output); }
}

/// Nodes that can be inspected. This is used to generate the /help command.
pub trait InspectableNode<Source, Inspectability = <Self as NodeMetadata>::Inspect>
where
	Source: InputSource,
	Inspectability: InspectCapability,
	Self: NodeMetadata,
{
	fn inspect(&self, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError>;
}

#[derive(Debug, thiserror::Error)]
pub enum InspectionError {
	#[error("Unknown command at input offset {offset}")]
	UnknownCommand { offset: usize },
	#[error("Incomplete command")]
	IncompleteCommand,
	#[error(transparent)]
	Input(#[from] InputError),
	#[error(transparent)]
	Flag(#[from] crate::CommandError),
}

impl From<!> for InspectionError {
	#[inline(always)]
	fn from(never: !) -> Self { match never {} }
}

impl InspectionError {
	#[inline(always)]
	pub(crate) fn into_command_error<Source>(self, input: &Input<Source>) -> crate::CommandError
	where
		Source: InputSource,
	{
		match self {
			InspectionError::UnknownCommand { offset } => input
				.get(offset)
				.map(|token| crate::CommandError::UnknownCommand(token.to_owned()))
				.unwrap_or(crate::CommandError::IncompleteCommand),
			InspectionError::IncompleteCommand => crate::CommandError::IncompleteCommand,
			InspectionError::Input(error) => crate::CommandError::InputError(error),
			InspectionError::Flag(error) => error,
		}
	}
}

/// Sum type for the inspection capabilities of a node
pub trait CombineInspect<Rhs> {
	type Output: InspectCapability;
}

impl CombineInspect<NoneInspect> for NoneInspect {
	type Output = NoneInspect;
}
impl CombineInspect<HeadInspect> for NoneInspect {
	type Output = HeadInspect;
}
impl CombineInspect<TailInspect> for NoneInspect {
	type Output = TailInspect;
}
impl CombineInspect<BothInspect> for NoneInspect {
	type Output = BothInspect;
}

impl CombineInspect<NoneInspect> for HeadInspect {
	type Output = HeadInspect;
}
impl CombineInspect<HeadInspect> for HeadInspect {
	type Output = BothInspect;
}
impl CombineInspect<TailInspect> for HeadInspect {
	type Output = BothInspect;
}
impl CombineInspect<BothInspect> for HeadInspect {
	type Output = BothInspect;
}

impl CombineInspect<NoneInspect> for TailInspect {
	type Output = TailInspect;
}
impl CombineInspect<HeadInspect> for TailInspect {
	type Output = BothInspect;
}
impl CombineInspect<TailInspect> for TailInspect {
	type Output = BothInspect;
}
impl CombineInspect<BothInspect> for TailInspect {
	type Output = BothInspect;
}

impl CombineInspect<NoneInspect> for BothInspect {
	type Output = BothInspect;
}
impl CombineInspect<HeadInspect> for BothInspect {
	type Output = BothInspect;
}
impl CombineInspect<TailInspect> for BothInspect {
	type Output = BothInspect;
}
impl CombineInspect<BothInspect> for BothInspect {
	type Output = BothInspect;
}

/// This node has no metadata suggestions of its own. Parent nodes can use this capability to skip inspecting it.
pub struct NoneInspect;
/// Only the head contributes inspection suggestions when capabilities are combined.
pub struct HeadInspect;
/// Only the tail contributes inspection suggestions when capabilities are combined.
pub struct TailInspect;
/// Both head and tail contribute inspection suggestions when capabilities are combined.
pub struct BothInspect;

pub trait InspectCapability {}
impl InspectCapability for NoneInspect {}
impl InspectCapability for HeadInspect {}
impl InspectCapability for TailInspect {}
impl InspectCapability for BothInspect {}

/// Dispatches inspection based on the child's compile-time capability.
/// `NoneInspect` skips the child completely; the other capabilities inspect it and
/// fall back to the parent metadata when the child has no more specific result.
#[doc(hidden)]
pub trait InspectChild<Child, Source, Parent>
where
	Source: InputSource,
	Parent: NodeMetadata,
{
	fn inspect_child(child: &Child, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError>;
}

/// Handles child traversal when no token is available yet.
#[doc(hidden)]
pub trait InspectMissingChild<Child, Source>
where
	Source: InputSource,
{
	fn inspect_missing(child: &Child, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError>;
}

impl<Child, Source, Parent> InspectChild<Child, Source, Parent> for NoneInspect
where
	Source: InputSource,
	Parent: NodeMetadata,
{
	#[inline(always)]
	fn inspect_child(_child: &Child, _inspector: &mut NodeInspector, _input: &mut Input<Source>) -> Result<(), InspectionError> { Ok(()) }
}

macro_rules! impl_inspect_child {
	($capability:ty) => {
		impl<Child, Source, Parent> InspectChild<Child, Source, Parent> for $capability
		where
			Source: InputSource,
			Parent: NodeMetadata + WriteNode,
			Child: InspectableNode<Source>,
		{
			#[inline(always)]
			fn inspect_child(child: &Child, inspector: &mut NodeInspector, input: &mut Input<Source>) -> Result<(), InspectionError> {
				let _ = inspector.at_child(|inspector| child.inspect(inspector, input));
				Ok(())
			}
		}
	};
}

impl_inspect_child!(HeadInspect);
impl_inspect_child!(TailInspect);
impl_inspect_child!(BothInspect);
