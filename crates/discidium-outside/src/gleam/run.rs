use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rquickjs::context::intrinsic::{
    Date, Eval, Json, MapSet, Promise as Promises, RegExp, RegExpCompiler, TypedArrays, WeakRef,
};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Exception, Function, Module, Persistent, Runtime,
    Value,
};
use unicode_segmentation::UnicodeSegmentation;

use super::compile::{ENTRY, Modules};
use crate::engine::{Engine, LONGEST_RUN, MEMORY};

const SCRIPT_STACK: usize = 1024 * 1024;
const GLOBALS: &str = include_str!("globals.js");

type Needed = (
    Date,
    Eval,
    Json,
    MapSet,
    Promises,
    RegExp,
    RegExpCompiler,
    TypedArrays,
    WeakRef,
);

#[derive(Default)]
struct Clock {
    due: Cell<Option<Instant>>,
    overdue: Cell<bool>,
}

impl Clock {
    fn is_over(&self) -> bool {
        let over = self.due.get().is_some_and(|due| Instant::now() >= due);
        if over {
            self.overdue.set(true);
        }
        over
    }
}

pub struct Gleam {
    give: Persistent<Function<'static>>,
    context: Context,
    clock: Rc<Clock>,
}

impl Gleam {
    pub fn new(modules: Modules, stopped: Arc<AtomicBool>) -> Result<Self, String> {
        let broken = |error: rquickjs::Error| format!("it could not be loaded: {error}");
        let runtime = Runtime::new().map_err(broken)?;
        runtime.set_memory_limit(MEMORY);
        runtime.set_max_stack_size(SCRIPT_STACK);
        let clock = Rc::new(Clock::default());
        runtime.set_interrupt_handler(Some(Box::new({
            let clock = Rc::clone(&clock);
            move || stopped.load(Ordering::Relaxed) || clock.is_over()
        })));
        runtime.set_loader(Names, Texts(modules));
        let context = Context::custom::<Needed>(&runtime).map_err(broken)?;
        let give = timed(&clock, || {
            context.with(|ctx| load(&ctx).catch(&ctx).map_err(|error| describe(&error)))
        })?;
        Ok(Self {
            give,
            context,
            clock,
        })
    }
}

fn load(ctx: &Ctx<'_>) -> rquickjs::Result<Persistent<Function<'static>>> {
    ctx.globals().set(
        "graphemeLength",
        Function::new(ctx.clone(), grapheme_length)?,
    )?;
    ctx.eval::<(), _>(GLOBALS)?;
    let entry = Module::declare(
        ctx.clone(),
        "start",
        format!("export {{ give }} from \"{ENTRY}\";"),
    )?;
    let (entry, loaded) = entry.eval()?;
    loaded.finish::<()>()?;
    let give: Function<'_> = entry.get("give")?;
    Ok(Persistent::save(ctx, give))
}

fn grapheme_length(text: rquickjs::String<'_>) -> rquickjs::Result<usize> {
    let text = text.to_string()?;
    let first = text.graphemes(true).next().unwrap_or(&text);
    Ok(first.encode_utf16().count().max(1))
}

fn timed<T>(clock: &Clock, act: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    clock.due.set(Some(Instant::now() + LONGEST_RUN));
    let done = act();
    clock.due.set(None);
    if clock.overdue.get() {
        return Err(format!(
            "it ran for more than {} seconds without a break",
            LONGEST_RUN.as_secs()
        ));
    }
    done
}

impl Engine for Gleam {
    fn give(&mut self, job: &str) -> Result<String, String> {
        timed(&self.clock, || {
            self.context.with(|ctx| {
                self.give
                    .clone()
                    .restore(&ctx)
                    .and_then(|give| give.call((job,)))
                    .catch(&ctx)
                    .map_err(|error| describe(&error))
            })
        })
    }
}

fn describe(error: &CaughtError<'_>) -> String {
    match error {
        CaughtError::Exception(exception) => describe_value(exception.as_object().as_value()),
        CaughtError::Value(value) => describe_value(value),
        CaughtError::Error(error) => error.to_string(),
    }
}

fn describe_value(thrown: &Value<'_>) -> String {
    let message = thrown
        .clone()
        .into_object()
        .and_then(Exception::from_object)
        .and_then(|exception| exception.message());
    match message {
        Some(message) if message != "out of memory" => message,
        Some(_) => out_of_memory(),
        None if thrown.is_null() => out_of_memory(),
        None => "it failed without saying why".to_owned(),
    }
}

fn out_of_memory() -> String {
    format!("it used more than {} MB of memory", MEMORY / 1024 / 1024)
}

struct Names;

impl Resolver for Names {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        _base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        Ok(name.to_owned())
    }
}

struct Texts(Modules);

impl Loader for Texts {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let code = self
            .0
            .remove(name)
            .ok_or_else(|| rquickjs::Error::new_loading(name))?;
        Module::declare(ctx.clone(), name, code)
    }
}

#[cfg(test)]
mod tests;
