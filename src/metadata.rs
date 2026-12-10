use crate::{
	InspectCapability,
	NodeKind,
};

pub trait WithMetadata {
	type Metadata: NodeMetadata;
}

pub trait NodeMetadata {
	/// Whether this position can invoke an executor without consuming input.
	///
	/// Used by help formatting; dispatch remains implemented by the node types.
	const EXECUTABLE_WITHOUT_INPUT: bool = false;

	type Inspect: InspectCapability;
	type Kind: NodeKind;
}

pub(crate) const DEFAULT_DESCRIPTION: &'static str = "No description provided.";
