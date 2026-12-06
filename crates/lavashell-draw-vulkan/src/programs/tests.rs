// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::shader_groups::tests::every_group;
use lavashell_draw::{ProgramLayer, ReadsCoverage, ReadsLayer, register_program};
use lavashell_store::Store;
use lavashell_test_vulkan::{SpirvValError, UnreadableSpirv, validate_with_spirv_val};
use lavashell_vulkan::ShaderError;
use naga::{
    BinaryOperator, Block, Expression, Function, Handle, Literal, LocalVariable, Module, Statement,
    UnaryOperator,
};
use std::collections::{HashMap, HashSet};
use std::ops::BitOr;

fn called_functions(block: &Block) -> Vec<Handle<Function>> {
    block
        .iter()
        .flat_map(|statement| match statement {
            Statement::Call { function, .. } => vec![*function],
            Statement::Block(inner) => called_functions(inner),
            Statement::If { accept, reject, .. } => {
                [called_functions(accept), called_functions(reject)].concat()
            }
            Statement::Switch { cases, .. } => cases
                .iter()
                .flat_map(|case| called_functions(&case.body))
                .collect(),
            Statement::Loop {
                body, continuing, ..
            } => [called_functions(body), called_functions(continuing)].concat(),
            _ => Vec::new(),
        })
        .collect()
}

fn count_call_paths(
    module: &Module,
    body: &Block,
    paths_to_body: usize,
    paths: &mut HashMap<Handle<Function>, usize>,
) {
    for callee in called_functions(body) {
        *paths.entry(callee).or_default() += paths_to_body;
        count_call_paths(module, &module.functions[callee].body, paths_to_body, paths);
    }
}

fn computed_from(expression: &Expression) -> Option<Vec<Handle<Expression>>> {
    match *expression {
        Expression::Literal(_)
        | Expression::Constant(_)
        | Expression::Override(_)
        | Expression::ZeroValue(_) => Some(Vec::new()),
        Expression::Compose { ref components, .. } => Some(components.clone()),
        Expression::Access { base, index } => Some(vec![base, index]),
        Expression::AccessIndex { base, .. } => Some(vec![base]),
        Expression::Splat { value, .. } => Some(vec![value]),
        Expression::Swizzle { vector, .. } => Some(vec![vector]),
        Expression::Load { pointer } => Some(vec![pointer]),
        Expression::Unary { expr, .. }
        | Expression::Derivative { expr, .. }
        | Expression::As { expr, .. } => Some(vec![expr]),
        Expression::Binary { left, right, .. } => Some(vec![left, right]),
        Expression::Select {
            condition,
            accept,
            reject,
        } => Some(vec![condition, accept, reject]),
        Expression::Relational { argument, .. } => Some(vec![argument]),
        Expression::Math {
            arg,
            arg1,
            arg2,
            arg3,
            ..
        } => Some(
            [Some(arg), arg1, arg2, arg3]
                .into_iter()
                .flatten()
                .collect(),
        ),
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct DataControlledJumps {
    breaks: bool,
    continues: bool,
    returns: bool,
}

impl BitOr for DataControlledJumps {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self {
            breaks: self.breaks || other.breaks,
            continues: self.continues || other.continues,
            returns: self.returns || other.returns,
        }
    }
}

#[derive(Default)]
struct DataFlowFacts {
    data_locals: HashSet<Handle<LocalVariable>>,
    has_data_bounded_loop: bool,
}

struct DataFlow<'a> {
    function: &'a Function,
    data_expressions: Vec<bool>,
}

impl<'a> DataFlow<'a> {
    fn given(function: &'a Function, data_locals: &HashSet<Handle<LocalVariable>>) -> Self {
        let mut data_expressions = Vec::with_capacity(function.expressions.len());
        for (_, expression) in function.expressions.iter() {
            let is_data = match *expression {
                Expression::LocalVariable(local) => data_locals.contains(&local),
                ref computed => computed_from(computed).is_none_or(|operands| {
                    operands
                        .iter()
                        .any(|operand| data_expressions[operand.index()])
                }),
            };
            data_expressions.push(is_data);
        }
        Self {
            function,
            data_expressions,
        }
    }

    fn is_data(&self, expression: Handle<Expression>) -> bool {
        self.data_expressions[expression.index()]
    }

    fn root_local(&self, pointer: Handle<Expression>) -> Option<Handle<LocalVariable>> {
        match self.function.expressions[pointer] {
            Expression::LocalVariable(local) => Some(local),
            Expression::Access { base, .. } | Expression::AccessIndex { base, .. } => {
                self.root_local(base)
            }
            _ => None,
        }
    }

    fn walk(
        &self,
        block: &Block,
        under_data: bool,
        facts: &mut DataFlowFacts,
    ) -> DataControlledJumps {
        let mut under_data = under_data;
        let mut jumps = DataControlledJumps::default();
        for statement in block {
            let reached = self.walk_statement(statement, under_data, facts);
            under_data = under_data || reached.breaks || reached.continues;
            jumps = jumps | reached;
        }
        jumps
    }

    fn walk_statement(
        &self,
        statement: &Statement,
        under_data: bool,
        facts: &mut DataFlowFacts,
    ) -> DataControlledJumps {
        let none = DataControlledJumps::default();
        match *statement {
            Statement::Break => DataControlledJumps {
                breaks: under_data,
                ..none
            },
            Statement::Continue => DataControlledJumps {
                continues: under_data,
                ..none
            },
            Statement::Return { .. } | Statement::Kill => DataControlledJumps {
                returns: under_data,
                ..none
            },
            Statement::Store { pointer, value } => {
                if under_data || self.is_data(pointer) || self.is_data(value) {
                    facts.data_locals.extend(self.root_local(pointer));
                }
                none
            }
            Statement::Call { ref arguments, .. } => {
                facts.data_locals.extend(
                    arguments
                        .iter()
                        .filter_map(|&argument| self.root_local(argument)),
                );
                none
            }
            Statement::Block(ref inner) => self.walk(inner, under_data, facts),
            Statement::If {
                condition,
                ref accept,
                ref reject,
            } => {
                let under_data = under_data || self.is_data(condition);
                self.walk(accept, under_data, facts) | self.walk(reject, under_data, facts)
            }
            Statement::Switch {
                selector,
                ref cases,
            } => {
                let under_data = under_data || self.is_data(selector);
                let jumps = cases.iter().fold(none, |jumps, case| {
                    jumps | self.walk(&case.body, under_data, facts)
                });
                DataControlledJumps {
                    breaks: false,
                    ..jumps
                }
            }
            Statement::Loop {
                ref body,
                ref continuing,
                break_if,
            } => {
                let inside = self.walk(body, false, facts) | self.walk(continuing, false, facts);
                let bounded_by_data = inside.breaks
                    || inside.returns
                    || break_if.is_some_and(|condition| self.is_data(condition));
                let repeated_under_data = under_data || bounded_by_data;
                let outside = self.walk(body, repeated_under_data, facts)
                    | self.walk(continuing, repeated_under_data, facts);
                facts.has_data_bounded_loop |= bounded_by_data;
                DataControlledJumps {
                    returns: outside.returns,
                    ..none
                }
            }
            _ => none,
        }
    }
}

fn has_data_bounded_loop(function: &Function) -> bool {
    let mut data_locals = HashSet::new();
    loop {
        let mut facts = DataFlowFacts::default();
        let _exits_of_the_whole_function =
            DataFlow::given(function, &data_locals).walk(&function.body, false, &mut facts);
        if facts.data_locals == data_locals {
            return facts.has_data_bounded_loop;
        }
        data_locals = facts.data_locals;
    }
}

struct ConstantCoverage;

impl lavashell_draw::Program for ConstantCoverage {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

struct ConstantLayer;

impl lavashell_draw::Program for ConstantLayer {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsLayer;
}

const CONSTANT_PROGRAM_BODY: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(local, 0.0, 1.0);
}
";

fn data_bounded_loops_with_several_call_paths(
    module: &Module,
) -> Vec<(String, Option<String>, usize)> {
    let mut repeated = Vec::new();
    for entry in
        (module.entry_points.iter()).filter(|entry| entry.stage == naga::ShaderStage::Fragment)
    {
        let mut paths = HashMap::new();
        count_call_paths(module, &entry.function.body, 1, &mut paths);
        repeated.extend(
            (paths.into_iter())
                .filter(|&(function, count)| {
                    count > 1 && has_data_bounded_loop(&module.functions[function])
                })
                .map(|(function, count)| {
                    let name = module.functions[function].name.clone();
                    (entry.name.clone(), name, count)
                }),
        );
    }
    repeated.sort();
    repeated
}

fn parse_registered_programs(
    register: impl FnOnce(&mut Store),
) -> Result<Vec<Program>, EntryPointWordsFailure> {
    let mut registered = Store::default();
    register(&mut registered);
    let programs = ProgramLayer::registered_in(&registered)?;
    Ok((programs.programs())
        .map(|(id, program)| Program::parse_registered(id, program.wgsl(), program.input()))
        .collect::<Result<_, _>>()?)
}

fn constant_programs() -> Result<Vec<Program>, EntryPointWordsFailure> {
    parse_registered_programs(|registered| {
        register_program::<ConstantCoverage>(registered, CONSTANT_PROGRAM_BODY);
        register_program::<ConstantLayer>(registered, CONSTANT_PROGRAM_BODY);
    })
}

#[test]
fn every_function_with_a_data_bounded_loop_has_one_call_path_from_each_draw_fragment_entry()
-> Result<(), EntryPointWordsFailure> {
    let programs = composed_draws()?.into_iter().chain(constant_programs()?);
    for program in programs {
        assert_eq!(
            data_bounded_loops_with_several_call_paths(&program.module),
            Vec::new()
        );
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
enum EntryPointWordsFailure {
    #[error(transparent)]
    Program(#[from] VulkanDrawError),
    #[error(transparent)]
    Registry(#[from] lavashell_draw::ProgramRegisteredTwice),
    #[error("the entry point {entry} does not compile into words")]
    Compile {
        entry: String,
        #[source]
        source: ShaderError,
    },
    #[error("the entry point {entry} runs in a stage no pipeline has")]
    Stage { entry: String },
    #[error("the glass crate registers no programs")]
    NoGlassPrograms,
    #[error("spirv-val refuses the words of the entry point {entry}")]
    SpirvVal {
        entry: String,
        #[source]
        source: SpirvValError,
    },
    #[error("the size queries of the entry point {entry} cannot be read")]
    SizeQueries {
        entry: String,
        #[source]
        source: UnreadableSpirv,
    },
}

fn composed_draws() -> Result<Vec<Program>, VulkanDrawError> {
    every_group().map(Program::parse_draw).collect()
}

fn every_program() -> Result<Vec<Program>, EntryPointWordsFailure> {
    let glass = parse_registered_programs(lavashell_draw_glass::register::register)?;
    if glass.is_empty() {
        return Err(EntryPointWordsFailure::NoGlassPrograms);
    }
    let built_in = [
        Program::parse_external(),
        Program::parse_blur(),
        Program::parse_encode(),
        Program::parse_decode(),
        Program::parse_copy(),
        Program::parse_levels(),
    ]
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    Ok(built_in
        .into_iter()
        .chain(composed_draws()?)
        .chain(constant_programs()?)
        .chain(glass)
        .collect())
}

fn entry_point_words(
    program: &Program,
) -> impl Iterator<Item = Result<(&str, ValidatedShaderWords), EntryPointWordsFailure>> {
    program.module.entry_points.iter().map(|entry| {
        let stage = match entry.stage {
            naga::ShaderStage::Vertex => ShaderStage::Vertex,
            naga::ShaderStage::Fragment => ShaderStage::Fragment,
            _ => {
                return Err(EntryPointWordsFailure::Stage {
                    entry: entry.name.clone(),
                });
            }
        };
        let words = ValidatedShaderWords::compile(&program.module, stage, &entry.name).map_err(
            |source| EntryPointWordsFailure::Compile {
                entry: entry.name.clone(),
                source,
            },
        )?;
        Ok((entry.name.as_str(), words))
    })
}

fn validate_every_entry_point(program: &Program) -> Result<(), EntryPointWordsFailure> {
    for compiled in entry_point_words(program) {
        let (entry, words) = compiled?;
        validate_with_spirv_val(&words).map_err(|source| EntryPointWordsFailure::SpirvVal {
            entry: entry.to_owned(),
            source,
        })?;
    }
    Ok(())
}

#[test]
fn every_entry_point_of_every_program_compiles_into_words_spirv_val_accepts()
-> Result<(), EntryPointWordsFailure> {
    every_program()?
        .iter()
        .try_for_each(validate_every_entry_point)
}

#[test]
fn every_external_fragment_entry_with_its_sampler_combined_passes_spirv_val()
-> Result<(), EntryPointWordsFailure> {
    use crate::external_layouts::EXTERNAL_PAIR;
    let routes: HashSet<_> = (BlendMode::ALL.iter())
        .flat_map(|&mode| {
            Coverage::ALL.into_iter().flat_map(move |coverage| {
                DualSourceBlending::ALL.map(|dual_source| dual_source.route(mode, coverage))
            })
        })
        .collect();
    let entries: HashSet<_> = (ExternalBrushing::ALL.into_iter())
        .flat_map(|brushing| {
            routes
                .iter()
                .map(move |&route| brushing.fragment_entry(route))
        })
        .collect();
    let external = Program::parse_external()?;
    for entry in entries {
        validate_with_spirv_val(&external.combined_words(entry, EXTERNAL_PAIR)?).map_err(
            |source| EntryPointWordsFailure::SpirvVal {
                entry: entry.to_owned(),
                source,
            },
        )?;
    }
    Ok(())
}

#[test]
fn a_covered_program_draws_single_source_over_with_and_without_dual_source_blending() {
    for dual_source in DualSourceBlending::ALL {
        assert_eq!(
            ProgramBrushing::Covered.route(dual_source),
            BlendRoute::SingleSource(BlendMode::SrcOver)
        );
    }
}

#[derive(Clone, Copy)]
enum BreakTaken {
    WhenTrue,
    WhenFalse,
}

impl BreakTaken {
    const fn flipped(self) -> Self {
        match self {
            Self::WhenTrue => Self::WhenFalse,
            Self::WhenFalse => Self::WhenTrue,
        }
    }
}

struct LoopCounters<'a> {
    function: &'a Function,
}

impl LoopCounters<'_> {
    fn variable_at(&self, pointer: Handle<Expression>) -> Option<Handle<LocalVariable>> {
        match self.function.expressions[pointer] {
            Expression::LocalVariable(variable) => Some(variable),
            _ => None,
        }
    }

    fn loaded_variable(&self, expression: Handle<Expression>) -> Option<Handle<LocalVariable>> {
        match self.function.expressions[expression] {
            Expression::Load { pointer } => self.variable_at(pointer),
            _ => None,
        }
    }

    fn steps_by_a_nonzero_integer(
        &self,
        value: Handle<Expression>,
        variable: Handle<LocalVariable>,
    ) -> bool {
        match self.function.expressions[value] {
            Expression::Binary {
                op: BinaryOperator::Add | BinaryOperator::Subtract,
                left,
                right,
            } => {
                self.loaded_variable(left) == Some(variable)
                    && matches!(
                        self.function.expressions[right],
                        Expression::Literal(Literal::U32(1..) | Literal::I32(..=-1 | 1..))
                    )
            }
            _ => false,
        }
    }

    fn stepped_by(&self, continuing: &Block) -> HashSet<Handle<LocalVariable>> {
        (continuing.iter())
            .filter_map(|statement| match *statement {
                Statement::Store { pointer, value } => self
                    .variable_at(pointer)
                    .filter(|&variable| self.steps_by_a_nonzero_integer(value, variable)),
                _ => None,
            })
            .collect()
    }

    fn orders_a_counter_to_break(
        &self,
        condition: Handle<Expression>,
        taken: BreakTaken,
        counters: &HashSet<Handle<LocalVariable>>,
    ) -> bool {
        match self.function.expressions[condition] {
            Expression::Unary {
                op: UnaryOperator::LogicalNot,
                expr,
            } => self.orders_a_counter_to_break(expr, taken.flipped(), counters),
            Expression::Binary { op, left, right } => match (op, taken) {
                (BinaryOperator::LogicalAnd, BreakTaken::WhenFalse)
                | (BinaryOperator::LogicalOr, BreakTaken::WhenTrue) => {
                    self.orders_a_counter_to_break(left, taken, counters)
                        || self.orders_a_counter_to_break(right, taken, counters)
                }
                (
                    BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual,
                    _,
                ) => [left, right].into_iter().any(|side| {
                    (self.loaded_variable(side)).is_some_and(|counter| counters.contains(&counter))
                }),
                _ => false,
            },
            _ => false,
        }
    }

    fn breaks_on_a_counter(&self, body: &Block, counters: &HashSet<Handle<LocalVariable>>) -> bool {
        body.iter().any(|statement| match *statement {
            Statement::If {
                condition,
                ref accept,
                ref reject,
            } => {
                let breaks =
                    |block: &Block| block.iter().any(|inner| matches!(inner, Statement::Break));
                (breaks(accept)
                    && self.orders_a_counter_to_break(condition, BreakTaken::WhenTrue, counters))
                    || (breaks(reject)
                        && self.orders_a_counter_to_break(
                            condition,
                            BreakTaken::WhenFalse,
                            counters,
                        ))
            }
            Statement::Block(ref inner) => self.breaks_on_a_counter(inner, counters),
            _ => false,
        })
    }

    fn loops_without_a_counted_exit(&self, block: &Block) -> usize {
        block
            .iter()
            .map(|statement| match *statement {
                Statement::Loop {
                    ref body,
                    ref continuing,
                    break_if,
                } => {
                    let counters = self.stepped_by(continuing);
                    let counted = self.breaks_on_a_counter(body, &counters)
                        || break_if.is_some_and(|condition| {
                            self.orders_a_counter_to_break(
                                condition,
                                BreakTaken::WhenTrue,
                                &counters,
                            )
                        });
                    usize::from(!counted)
                        + self.loops_without_a_counted_exit(body)
                        + self.loops_without_a_counted_exit(continuing)
                }
                Statement::Block(ref inner) => self.loops_without_a_counted_exit(inner),
                Statement::If {
                    ref accept,
                    ref reject,
                    ..
                } => {
                    self.loops_without_a_counted_exit(accept)
                        + self.loops_without_a_counted_exit(reject)
                }
                Statement::Switch { ref cases, .. } => (cases.iter())
                    .map(|case| self.loops_without_a_counted_exit(&case.body))
                    .sum(),
                _ => 0,
            })
            .sum()
    }
}

fn functions_with_a_loop_without_a_counted_exit(module: &Module) -> Vec<Option<&str>> {
    let functions = (module.functions.iter()).map(|(_, function)| function);
    let entries = (module.entry_points.iter()).map(|entry| &entry.function);
    functions
        .chain(entries)
        .filter(|&function| {
            LoopCounters { function }.loops_without_a_counted_exit(&function.body) > 0
        })
        .map(|function| function.name.as_deref())
        .collect()
}

#[test]
fn every_loop_of_every_program_breaks_on_ordering_a_counter_its_continuing_block_steps()
-> Result<(), EntryPointWordsFailure> {
    for program in every_program()? {
        assert_eq!(
            functions_with_a_loop_without_a_counted_exit(&program.module),
            Vec::<Option<&str>>::new()
        );
    }
    Ok(())
}

mod composed_draws;
mod instance_layout;
mod size_queries;
