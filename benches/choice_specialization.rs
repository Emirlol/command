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
	LiteralAliases,
	NodeMetadata,
	Root,
};
use test::{
	Bencher,
	black_box,
};

// This zero-cost wrapper makes the head type differ from Literal, selecting
// Choice's generic impl while leaving the command and executor unchanged.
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
fn record<const N: usize>(ctx: &mut usize) -> Result<(), Infallible> {
	*ctx = N + 1;
	Ok(())
}

macro_rules! leaf {
	($n:literal) => {
		Literal::<{ concat!("l", stringify!($n)) }, _>::new(Exec::new(record::<$n> as fn(&mut usize) -> Result<(), Infallible>))
	};
}

macro_rules! branch {
	(literal $n:literal) => {
		leaf!($n)
	};
	(alias $n:literal) => {
		LiteralAliases::<{ &[concat!("l", stringify!($n)), concat!("a", stringify!($n))] }, _>::new(Exec::new(record::<$n> as fn(&mut usize) -> Result<(), Infallible>))
	};
}

macro_rules! branch_token {
	(literal $n:literal) => {
		concat!("l", stringify!($n))
	};
	(alias $n:literal) => {
		concat!("a", stringify!($n))
	};
}

macro_rules! branch_chain {
	($mode:ident; $last_kind:ident $last:literal) => { branch!($last_kind $last) };
	($mode:ident; $first_kind:ident $first:literal, $($rest_kind:ident $rest:literal),+) => {
		Choice::new(branch_head!($mode; $first_kind $first), branch_chain!($mode; $($rest_kind $rest),+))
	};
}

macro_rules! branch_head {
	(specialized; $kind:ident $n:literal) => {
branch!($kind $n)
	};
	(generic; $kind:ident $n:literal) => {
GenericHead(branch!($kind $n))
	};
	(alias_only; alias $n:literal) => {
branch!(alias $n)
	};
	(alias_only; literal $n:literal) => {
GenericHead(branch!(literal $n))
	};
	(literal_only; alias $n:literal) => {
GenericHead(branch!(alias $n))
	};
	(literal_only; literal $n:literal) => {
branch!(literal $n)
	};
}

macro_rules! chain {
	($mode:ident; $last:literal) => { leaf!($last) };
	(specialized; $first:literal, $($rest:literal),+) => {
		Choice::new(leaf!($first), chain!(specialized; $($rest),+))
	};
	(generic; $first:literal, $($rest:literal),+) => {
		Choice::new(GenericHead(leaf!($first)), chain!(generic; $($rest),+))
	};
}

macro_rules! bench_mixed {
	($name:ident, $mode:ident; $($n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(chain!($mode; $($n),+));
			let tokens: &[&str] = &[$(concat!("l", stringify!($n))),+];
			assert!(tokens.len().is_power_of_two());
			for (index, &token) in tokens.iter().enumerate() {
				let mut ctx = 0usize;
				tree.execute(&mut ctx, &[token][..]).unwrap();
				assert_eq!(ctx, index + 1);
			}

			let mut index = 0usize;
			b.iter(|| {
				index = (index + 5) & (tokens.len() - 1);
				let input = [black_box(tokens[index])];
				let mut ctx = 0usize;
				let result = tree.execute(&mut ctx, black_box(&input[..]));
				black_box((result, ctx))
			});
		}
	};
}

macro_rules! bench_mixed_pair {
	($specialized:ident, $generic:ident; $($n:literal),+) => {
		bench_mixed!($specialized, specialized; $($n),+);
		bench_mixed!($generic, generic; $($n),+);
	};
}

macro_rules! bench_fixed {
	($name:ident, $mode:ident, $token:literal, $expected:expr; $($n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(chain!($mode; $($n),+));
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

macro_rules! bench_branch_mixed {
	($name:ident, $mode:ident; $($kind:ident $n:literal),+) => {
		#[bench]
		fn $name(b: &mut Bencher) {
			let tree = Root::new(branch_chain!($mode; $($kind $n),+));
			let tokens: &[&str] = &[$(branch_token!($kind $n)),+];
			assert!(tokens.len().is_power_of_two());
			for (index, &token) in tokens.iter().enumerate() {
				let mut ctx = 0usize;
				tree.execute(&mut ctx, &[token][..]).unwrap();
				assert_eq!(ctx, index + 1);
			}

			let mut index = 0usize;
			b.iter(|| {
				index = (index + 5) & (tokens.len() - 1);
				let input = [black_box(tokens[index])];
				let mut ctx = 0usize;
				let result = tree.execute(&mut ctx, black_box(&input[..]));
				black_box((result, ctx))
			});
		}
	};
}

macro_rules! bench_branch_pair {
	($specialized:ident, $generic:ident; $($kind:ident $n:literal),+) => {
		bench_branch_mixed!($specialized, specialized; $($kind $n),+);
		bench_branch_mixed!($generic, generic; $($kind $n),+);
	};
}

bench_mixed_pair!(four_mixed_specialized, four_mixed_generic; 0, 1, 2, 3);
bench_mixed_pair!(eight_mixed_specialized, eight_mixed_generic; 0, 1, 2, 3, 4, 5, 6, 7);
bench_mixed_pair!(sixteen_mixed_specialized, sixteen_mixed_generic; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
bench_mixed_pair!(thirty_two_mixed_specialized, thirty_two_mixed_generic; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31);
bench_mixed_pair!(sixty_four_mixed_specialized, sixty_four_mixed_generic; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63);
bench_fixed!(sixteen_first_specialized, specialized, "l0", 1; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
bench_fixed!(sixteen_first_generic, generic, "l0", 1; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
bench_fixed!(sixteen_last_specialized, specialized, "l15", 16; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);
bench_fixed!(sixteen_last_generic, generic, "l15", 16; 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15);

bench_branch_pair!(eight_alias_specialized, eight_alias_generic; alias 0, alias 1, alias 2, alias 3, alias 4, alias 5, alias 6, alias 7);
bench_branch_pair!(sixteen_alias_specialized, sixteen_alias_generic; alias 0, alias 1, alias 2, alias 3, alias 4, alias 5, alias 6, alias 7, alias 8, alias 9, alias 10, alias 11, alias 12, alias 13, alias 14, alias 15);
bench_branch_pair!(thirty_two_alias_specialized, thirty_two_alias_generic; alias 0, alias 1, alias 2, alias 3, alias 4, alias 5, alias 6, alias 7, alias 8, alias 9, alias 10, alias 11, alias 12, alias 13, alias 14, alias 15, alias 16, alias 17, alias 18, alias 19, alias 20, alias 21, alias 22, alias 23, alias 24, alias 25, alias 26, alias 27, alias 28, alias 29, alias 30, alias 31);
bench_branch_pair!(eight_alias_literal_specialized, eight_alias_literal_generic; alias 0, literal 1, alias 2, literal 3, alias 4, literal 5, alias 6, literal 7);
bench_branch_pair!(sixteen_alias_literal_specialized, sixteen_alias_literal_generic; alias 0, literal 1, alias 2, literal 3, alias 4, literal 5, alias 6, literal 7, alias 8, literal 9, alias 10, literal 11, alias 12, literal 13, alias 14, literal 15);
bench_branch_pair!(thirty_two_alias_literal_specialized, thirty_two_alias_literal_generic; alias 0, literal 1, alias 2, literal 3, alias 4, literal 5, alias 6, literal 7, alias 8, literal 9, alias 10, literal 11, alias 12, literal 13, alias 14, literal 15, alias 16, literal 17, alias 18, literal 19, alias 20, literal 21, alias 22, literal 23, alias 24, literal 25, alias 26, literal 27, alias 28, literal 29, alias 30, literal 31);
bench_branch_mixed!(thirty_two_alias_literal_alias_only, alias_only; alias 0, literal 1, alias 2, literal 3, alias 4, literal 5, alias 6, literal 7, alias 8, literal 9, alias 10, literal 11, alias 12, literal 13, alias 14, literal 15, alias 16, literal 17, alias 18, literal 19, alias 20, literal 21, alias 22, literal 23, alias 24, literal 25, alias 26, literal 27, alias 28, literal 29, alias 30, literal 31);
bench_branch_mixed!(thirty_two_alias_literal_literal_only, literal_only; alias 0, literal 1, alias 2, literal 3, alias 4, literal 5, alias 6, literal 7, alias 8, literal 9, alias 10, literal 11, alias 12, literal 13, alias 14, literal 15, alias 16, literal 17, alias 18, literal 19, alias 20, literal 21, alias 22, literal 23, alias 24, literal 25, alias 26, literal 27, alias 28, literal 29, alias 30, literal 31);
