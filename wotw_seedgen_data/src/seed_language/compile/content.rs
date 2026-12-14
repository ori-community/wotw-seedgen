use super::{Compile, SnippetCompiler};
use crate::seed_language::{
    ast::{self, TriggerBinding},
    compile::error::type_error,
    output::{
        Command, CommandVoid, Literal, TriggerCondition, UberStateEvent, UberStateTrigger,
        VariableValue,
    },
    types::Type,
};
use wotw_seedgen_parse::{Error, Span};

impl<'source> Compile<'source> for ast::Content<'source> {
    type Output = ();

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        match self {
            ast::Content::Event(_, event) => {
                event.compile(compiler);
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

impl<'source> Compile<'source> for ast::Event<'source> {
    type Output = ();

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        let span = self.action.span();
        let command = self
            .action
            .compile(compiler)
            .flatten()
            .and_then(|command| command.expect_void(compiler, span));

        match self.trigger {
            ast::Trigger::Client(client_trigger) => {
                if let Some(command) = command {
                    compiler.global.output.commands.events[client_trigger.data].push(command);
                }
            }
            ast::Trigger::UberState(event_trigger) => {
                let trigger = event_trigger.compile(compiler);

                if let (Some(trigger), Some(command)) = (trigger, command) {
                    let events = &mut compiler.global.output.commands.events;
                    events
                        .uber_state
                        .insert(UberStateEvent { trigger, command });
                }
            }
        }
    }
}

impl<'source> Compile<'source> for ast::UberStateTrigger<'source> {
    type Output = Option<UberStateTrigger>;

    fn compile(self, compiler: &mut SnippetCompiler<'source, '_, '_, '_, '_>) -> Self::Output {
        match self {
            ast::UberStateTrigger::Binding(_, binding) => {
                let binding = binding.value.into_option()?;

                let span = binding.span();

                let uber_state = match binding {
                    TriggerBinding::UberIdentifier(uber_identifier) => {
                        uber_identifier.compile(compiler)?
                    }
                    TriggerBinding::Identifier(identifier) => {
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
                    Some(UberStateTrigger::Binding(uber_state.uber_identifier))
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
            ast::UberStateTrigger::Condition(expression) => expression
                .compile_into(compiler)
                .map(TriggerCondition::new)
                .map(UberStateTrigger::Condition),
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
