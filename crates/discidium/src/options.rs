use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub replay: Option<PathBuf>,
    pub record: Option<PathBuf>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let slot = match arg.as_str() {
                "--replay" => &mut options.replay,
                "--record" => &mut options.record,
                other => return Err(format!("unknown argument `{other}`")),
            };
            let Some(path) = args.next() else {
                return Err(format!("`{arg}` needs a file path"));
            };
            *slot = Some(PathBuf::from(path));
        }
        if options.replay.is_some() && options.record.is_some() {
            return Err("`--replay` and `--record` can't be used together".to_owned());
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests;
