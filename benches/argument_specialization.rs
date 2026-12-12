#![allow(incomplete_features)]
#![feature(adt_const_params, test, unsized_const_params)]

extern crate test;

use std::convert::Infallible;

use command::{
	Argument,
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
fn record_argument<const N: usize>(ctx: &mut usize, value: u32) -> Result<(), Infallible> {
	*ctx = N + 1 + value as usize;
	Ok(())
}

#[inline(always)]
fn record_final(ctx: &mut usize) -> Result<(), Infallible> {
	*ctx = 999;
	Ok(())
}

macro_rules! argument_leaf {
	($n:literal) => {
		Argument::<{ concat!("arg", stringify!($n)) }, _, _>::new(U32Parser, Exec::new(record_argument::<$n> as fn(&mut usize, u32) -> Result<(), Infallible>))
	};
}

macro_rules! literal_leaf {
	($n:literal) => {
		Literal::<{ concat!("l", stringify!($n)) }, _>::new(Exec::new(record_final as fn(&mut usize) -> Result<(), Infallible>))
	};
}

macro_rules! final_leaf {
	() => {
		Literal::<"done", _>::new(Exec::new(record_final as fn(&mut usize) -> Result<(), Infallible>))
	};
}

macro_rules! argument_head {
	(specialized; $n:literal) => {
		argument_leaf!($n)
	};
	(generic; $n:literal) => {
		GenericHead(argument_leaf!($n))
	};
}

macro_rules! argument_chain {
	($mode:ident;) => { final_leaf!() };
	($mode:ident; $first:literal $(, $rest:literal)*) => {
		Choice::new(argument_head!($mode; $first), argument_chain!($mode; $($rest),*))
	};
}

macro_rules! bench_argument {
	($name:ident, $mode:ident, $token:literal, $expected:expr; $($n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(argument_chain!($mode; $($n),+));
			let input: &[&str] = &[$token];
			let mut ctx = 0usize;
			tree.execute(&mut ctx, input).unwrap();
			assert_eq!(ctx, $expected);
			b.iter(|| {
				let mut ctx = 0usize;
				let result = tree.execute(&mut ctx, black_box(input));
				black_box((result, ctx))
			});
		}
	};
}

macro_rules! mixed_head {
	(specialized; argument $n:literal) => {
		argument_leaf!($n)
	};
	(specialized; literal $n:literal) => {
		literal_leaf!($n)
	};
	(generic; argument $n:literal) => {
		GenericHead(argument_leaf!($n))
	};
	(generic; literal $n:literal) => {
		GenericHead(literal_leaf!($n))
	};
	(argument_only; argument $n:literal) => {
		argument_leaf!($n)
	};
	(argument_only; literal $n:literal) => {
		GenericHead(literal_leaf!($n))
	};
	(literal_only; argument $n:literal) => {
		GenericHead(argument_leaf!($n))
	};
	(literal_only; literal $n:literal) => {
		literal_leaf!($n)
	};
}

macro_rules! mixed_chain {
	($mode:ident;) => { final_leaf!() };
	($mode:ident; $kind:ident $n:literal $(, $rest_kind:ident $rest:literal)*) => {
		Choice::new(mixed_head!($mode; $kind $n), mixed_chain!($mode; $($rest_kind $rest),*))
	};
}

macro_rules! bench_mixed {
	($name:ident, $mode:ident; $($kind:ident $n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(mixed_chain!($mode; $($kind $n),+));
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

bench_argument!(one_reject_generic, generic, "done", 999; 0);
bench_argument!(one_reject_specialized, specialized, "done", 999; 0);
bench_argument!(eight_reject_generic, generic, "done", 999; 0, 1, 2, 3, 4, 5, 6, 7);
bench_argument!(eight_reject_specialized, specialized, "done", 999; 0, 1, 2, 3, 4, 5, 6, 7);
bench_argument!(eight_success_generic, generic, "123", 124; 0, 1, 2, 3, 4, 5, 6, 7);
bench_argument!(eight_success_specialized, specialized, "123", 124; 0, 1, 2, 3, 4, 5, 6, 7);

bench_mixed!(eight_mixed_generic, generic; argument 0, literal 1, argument 2, literal 3, argument 4, literal 5, argument 6, literal 7);
bench_mixed!(eight_mixed_argument_only, argument_only; argument 0, literal 1, argument 2, literal 3, argument 4, literal 5, argument 6, literal 7);
bench_mixed!(eight_mixed_literal_only, literal_only; argument 0, literal 1, argument 2, literal 3, argument 4, literal 5, argument 6, literal 7);
bench_mixed!(eight_mixed_specialized, specialized; argument 0, literal 1, argument 2, literal 3, argument 4, literal 5, argument 6, literal 7);
