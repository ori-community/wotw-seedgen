use super::{Compile, SnippetCompiler};
use crate::{
    seed_language::{
        ast::{self, UberStateChangeEvent},
        compile::error::type_error,
        output::{
            Command, CommandVoid, Literal, UberStateCondition, UberStateEvent,
            UberStateEventBinding, VariableValue,
        },
        types::Type,
    },
    WheelItemPosition,
};
use wotw_seedgen_parse::{Error, Span};

impl<'source> Compile<'source> for ast::Content<'source> {
    type Output = ();

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        match self {
            ast::Content::EventBinding(_, event_binding) => {
                event_binding.compile(compiler);
            }
            ast::Content::Function(_, function) => {
                function.compile(compiler);
            }
            ast::Content::Command(_, command) => {
                command.compile(compiler);
            }
            ast::Content::Annotation(_, annotation) => {
                annotation.compile(compiler);
            }
        }
    }
}

impl<'source> Compile<'source> for ast::EventBinding<'source> {
    type Output = ();

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        let span = self.action.span();
        let command = self
            .action
            .compile(compiler)
            .flatten()
            .and_then(|command| command.expect_void(compiler, span));

        match self.event {
            ast::Event::Game(game_event) => {
                if let Some(command) = command {
                    compiler.global.output.commands.event_bindings[game_event.data].push(command);
                }
            }
            ast::Event::Shape(kind, shape_event) => {
                let id = shape_event.compile(compiler);

                if let (Some(id), Some(command)) = (id, command) {
                    let commands = compiler.global.output.commands.event_bindings.shape(id);

                    match kind.data {
                        ast::ShapeEventKind::EnterShape => commands.enter.push(command),
                        ast::ShapeEventKind::LeaveShape => commands.leave.push(command),
                    }
                }
            }
            ast::Event::Wheel(kind, wheel_event) => {
                let wheel_event = wheel_event.compile(compiler);

                if let (Some(Some((id, position))), Some(command)) = (wheel_event, command) {
                    let commands = compiler
                        .global
                        .output
                        .commands
                        .event_bindings
                        .wheel(id, position);

                    match kind.data {
                        ast::WheelEventKind::Wheel => {
                            // TODO this would benefit from a dedup at a later stage or from a generated lookup command
                            // which I think we're not allowed to do due to open index assumptions
                            commands.ability_1.push(command.clone());
                            commands.ability_2.push(command.clone());
                            commands.ability_3.push(command);
                        }
                        ast::WheelEventKind::WheelAbility1 => commands.ability_1.push(command),
                        ast::WheelEventKind::WheelAbility2 => commands.ability_2.push(command),
                        ast::WheelEventKind::WheelAbility3 => commands.ability_3.push(command),
                    }
                }
            }
            ast::Event::UberState(event) => {
                let event = event.compile(compiler);

                if let (Some(event), Some(action)) = (event, command) {
                    let event_bindings = &mut compiler.global.output.commands.event_bindings;
                    event_bindings
                        .uber_state
                        .insert(UberStateEventBinding { event, action });
                }
            }
        }
    }
}

impl<'source> Compile<'source> for ast::ShapeEvent<'source> {
    type Output = usize;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        compiler
            .global
            .read_shape_id(self.id.data.to_string(), self.id.span)
    }
}

impl<'source> Compile<'source> for ast::WheelEvent<'source> {
    type Output = Option<(usize, WheelItemPosition)>;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        let id = compiler.global.id_resolver.wheel.try_id(
            self.id.data.to_string(),
            &mut compiler.errors,
            self.id.span,
        );

        let position = self.position.compile_into(compiler);

        Some((id, position?))
    }
}

impl<'source> Compile<'source> for ast::UberStateEvent<'source> {
    type Output = Option<UberStateEvent>;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        match self {
            ast::UberStateEvent::Change(_, binding) => {
                let binding = binding.value.into_option()?;

                let span = binding.span();

                let uber_state = match binding {
                    UberStateChangeEvent::UberIdentifier(uber_identifier) => {
                        uber_identifier.compile(compiler)?
                    }
                    UberStateChangeEvent::Identifier(identifier) => {
                        match compiler.resolve_variable(&identifier)? {
                            VariableValue::Literal(Literal::UberIdentifier(uber_state)) => {
                                uber_state.clone()
                            }
                            other => {
                                let found = other.ty();
                                compiler.errors.push(type_error(
                                    found,
                                    Type::UberIdentifier,
                                    identifier.span,
                                ));

                                return None;
                            }
                        }
                    }
                };

                if uber_state.value.is_none() {
                    Some(UberStateEvent::Change(uber_state.uber_identifier))
                } else {
                    let mut error = Error::error(
                        "cannot bind to an alias which resolves to an integer comparison"
                            .to_string(),
                        span,
                    );

                    if let Some(entry) = compiler
                        .global
                        .uber_state_data
                        .id_lookup
                        .get(&uber_state.uber_identifier)
                    {
                        error = error.with_help(format!(
                            "maybe you can use the underlying quest state {}?",
                            entry.preferred_name()
                        ));
                    }

                    compiler.errors.push(error);

                    None
                }
            }
            ast::UberStateEvent::Condition(expression) => expression
                .compile_into(compiler)
                .map(UberStateCondition::new)
                .map(UberStateEvent::Condition),
        }
    }
}

impl<'source> Compile<'source> for ast::FunctionDefinition<'source> {
    type Output = ();

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        let function = compiler
            .preprocessed
            .functions
            .get(self.identifier.data.0)
            .unwrap();

        compiler.scopes.push_function(&function.signature);
        let index = function.index;

        let commands = self
            .actions
            .content
            .into_iter()
            .flatten()
            .filter_map(|action| {
                let span = action.span();
                action.compile(compiler)?.expect_void(compiler, span)
            })
            .collect();

        compiler.scopes.pop();

        compiler.global.output.commands.lookup[index] = CommandVoid::Multi { commands };
    }
}

impl<'source> Compile<'source> for ast::Action<'source> {
    type Output = Option<Command>;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        match self {
            ast::Action::Function(function_call) => function_call.compile(compiler),
            ast::Action::Condition(_, condition) => condition.compile(compiler),
            ast::Action::Multi(actions) => {
                let commands = actions
                    .content
                    .into_iter()
                    .flatten()
                    .filter_map(|action| {
                        let span = action.span();
                        action.compile(compiler)?.expect_void(compiler, span)
                    })
                    .collect();

                Some(Command::Void(CommandVoid::Multi { commands }))
            }
        }
    }
}

impl<'source> Compile<'source> for ast::ActionCondition<'source> {
    type Output = Option<Command>;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        let condition = self.condition.compile_into(compiler);
        let span = self.action.span();
        let command = self.action.compile(compiler);

        Some(Command::Void(CommandVoid::If {
            condition: condition?,
            command: Box::new(command??.expect_void(compiler, span)?),
        }))
    }
}

impl<'source> Compile<'source> for ast::Annotation<'source> {
    type Output = ();

    fn compile(self, _compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {}
}
