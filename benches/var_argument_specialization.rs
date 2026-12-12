#![allow(incomplete_features)]
#![feature(adt_const_params, test, unsized_const_params)]

extern crate test;

use std::convert::Infallible;

use command::{
	Choice,
	DispatchError,
	Exec,
	ExecutableNode,
	Input,
	InputSource,
	Literal,
	NodeMetadata,
	Root,
	U32Parser,
	VarArgument,
};
use test::{
	Bencher,
	black_box,
};

// A transparent wrapper forces Choice to use its generic implementation.
#[repr(transparent)]
struct GenericHead<T>(T);

impl<T: NodeMetadata> NodeMetadata for GenericHead<T> {
	type Inspect = T::Inspect;
	type Kind = T::Kind;

	const EXECUTABLE_WITHOUT_INPUT: bool = T::EXECUTABLE_WITHOUT_INPUT;
}

impl<Ctx, Stack, Source, T> ExecutableNode<Ctx, Stack, Source> for GenericHead<T>
where
	Source: InputSource,
	T: ExecutableNode<Ctx, Stack, Source>,
{
	#[inline(always)]
	fn execute(&self, ctx: &mut Ctx, input: &mut Input<Source>, stack: Stack) -> Result<(), DispatchError<Stack>> { self.0.execute(ctx, input, stack) }
}

#[inline(always)]
fn record_variadic(ctx: &mut usize, values: Box<[u32]>) -> Result<(), Infallible> {
	*ctx = values.iter().map(|&value| value as usize).sum();
	Ok(())
}

#[inline(always)]
fn record_final(ctx: &mut usize) -> Result<(), Infallible> {
	*ctx = 999;
	Ok(())
}

macro_rules! variadic_leaf {
	($n:literal) => {
		VarArgument::<{ concat!("values", stringify!($n)) }, _, _>::new(U32Parser, record_variadic as fn(&mut usize, Box<[u32]>) -> Result<(), Infallible>)
	};
}

macro_rules! variadic_head {
	(specialized; $n:literal) => {
		variadic_leaf!($n)
	};
	(generic; $n:literal) => {
		GenericHead(variadic_leaf!($n))
	};
}

macro_rules! variadic_chain {
	($mode:ident;) => { Literal::<"done", _>::new(Exec::new(record_final as fn(&mut usize) -> Result<(), Infallible>)) };
	($mode:ident; $first:literal $(, $rest:literal)*) => {
		Choice::new(variadic_head!($mode; $first), variadic_chain!($mode; $($rest),*))
	};
}

macro_rules! bench_rejection {
	($name:ident, $mode:ident; $($n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(variadic_chain!($mode; $($n),+));
			let input: &[&str] = &["done"];
			let mut ctx = 0usize;
			tree.execute(&mut ctx, input).unwrap();
			assert_eq!(ctx, 999);
			b.iter(|| {
				let mut ctx = 0usize;
				let result = tree.execute(&mut ctx, black_box(input));
				black_box((result, ctx))
			});
		}
	};
}

macro_rules! bench_committed {
	($name:ident, $mode:ident, $input:expr, $succeeds:expr) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(variadic_chain!($mode; 0));
			let input: &[&str] = $input;
			let mut ctx = 0usize;
			let result = tree.execute(&mut ctx, input);
			assert_eq!(result.is_ok(), $succeeds);
			if $succeeds { assert_eq!(ctx, 46); }
			b.iter(|| {
				let mut ctx = 0usize;
				let result = tree.execute(&mut ctx, black_box(input));
				black_box((result, ctx))
			});
		}
	};
}

bench_rejection!(one_reject_generic, generic; 0);
bench_rejection!(one_reject_specialized, specialized; 0);
bench_rejection!(four_reject_generic, generic; 0, 1, 2, 3);
bench_rejection!(four_reject_specialized, specialized; 0, 1, 2, 3);
bench_committed!(two_values_generic, generic, &["12", "34"], true);
bench_committed!(two_values_specialized, specialized, &["12", "34"], true);
bench_committed!(later_error_generic, generic, &["12", "bad"], false);
bench_committed!(later_error_specialized, specialized, &["12", "bad"], false);
