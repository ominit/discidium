use std::io::{self, BufReader, Read, Write, pipe, stdin, stdout};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use crate::ahead::{CHECK, answer};
use crate::engine::Compile;
use crate::gleam::{self, Modules, Source};
use crate::host::host;

const HOST: &str = "--plugin-process";
const COMPILER: &str = "--plugin-compiler";
const LONGEST_COMPILE: Duration = Duration::from_secs(30);

pub type Launch = Arc<dyn Fn() -> io::Result<Link> + Send + Sync>;

pub struct Link {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn Read + Send>,
    pub process: Option<Child>,
}

pub fn run_if_asked() -> bool {
    match std::env::args_os().nth(1) {
        Some(asked) if asked == HOST => {
            let compile: Compile = Arc::new(compile_elsewhere);
            let ended = host(BufReader::new(stdin()), Box::new(stdout()), &compile);
            std::process::exit(i32::from(ended.is_err()));
        }
        Some(asked) if asked == COMPILER => {
            end_in_time();
            let _ = compile_here();
            true
        }
        Some(asked) if asked == CHECK => {
            end_in_time();
            let _ = answer();
            true
        }
        Some(_) | None => false,
    }
}

fn end_in_time() {
    std::thread::spawn(|| {
        std::thread::sleep(LONGEST_COMPILE);
        std::process::exit(1);
    });
}

fn compile_here() -> io::Result<()> {
    let sources: Vec<Source> = serde_json::from_reader(stdin().lock())?;
    let compiled = gleam::compile(&sources);
    serde_json::to_writer(stdout().lock(), &compiled)?;
    Ok(())
}

pub fn this_program() -> Launch {
    Arc::new(move || {
        let mut process = start(program()?, HOST)?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        Ok(Link {
            input: Box::new(input),
            output: Box::new(output),
            process: Some(process),
        })
    })
}

pub fn on_a_thread() -> Launch {
    Arc::new(|| {
        let (input, orders) = pipe()?;
        let (reports, output) = pipe()?;
        std::thread::spawn(move || {
            let compile: Compile = Arc::new(gleam::compile);
            host(BufReader::new(input), Box::new(output), &compile)
        });
        Ok(Link {
            input: Box::new(orders),
            output: Box::new(reports),
            process: None,
        })
    })
}

fn program() -> io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    if cfg!(target_os = "linux") && !path.exists() {
        return Ok("/proc/self/exe".into());
    }
    Ok(path)
}

fn start(program: PathBuf, asked: &str) -> io::Result<Child> {
    let mut command = Command::new(program);
    command
        .arg(asked)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    without_window(&mut command);
    command.spawn()
}

#[cfg(windows)]
pub fn without_window(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub const fn without_window(_command: &mut Command) {}

fn compile_elsewhere(sources: &[Source]) -> Result<Modules, String> {
    let ask = || -> io::Result<Result<Modules, String>> {
        let mut process = start(program()?, COMPILER)?;
        if let Some(mut input) = process.stdin.take() {
            serde_json::to_writer(&mut input, sources)?;
        }
        let answer = process.wait_with_output()?;
        Ok(serde_json::from_slice(&answer.stdout)?)
    };
    ask().unwrap_or_else(|error| Err(format!("Gleam's compiler stopped early: {error}")))
}
