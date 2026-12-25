use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckMethod {
    Totp,
    Sms,
    Backup,
    Password,
}

impl CheckMethod {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::Sms => "sms",
            Self::Backup => "backup",
            Self::Password => "password",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Totp, Self::Sms, Self::Backup, Self::Password]
            .into_iter()
            .find(|method| method.name() == name)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Check {
    pub ticket: String,
    pub methods: Vec<CheckMethod>,
}

impl std::fmt::Debug for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Check")
            .field("methods", &self.methods)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Required {
    mfa: Request,
}

#[derive(Deserialize)]
struct Request {
    ticket: String,
    #[serde(default)]
    methods: Vec<Offered>,
}

#[derive(Deserialize)]
struct Offered {
    #[serde(rename = "type")]
    name: String,
    #[serde(default)]
    backup_codes_allowed: bool,
}

impl Check {
    pub(crate) fn required(body: &str) -> Option<Self> {
        let request = serde_json::from_str::<Required>(body).ok()?.mfa;
        let mut methods = Vec::new();
        for offered in &request.methods {
            let backup = offered.backup_codes_allowed.then_some(CheckMethod::Backup);
            for method in CheckMethod::named(&offered.name).into_iter().chain(backup) {
                if !methods.contains(&method) {
                    methods.push(method);
                }
            }
        }
        Some(Self {
            ticket: request.ticket,
            methods,
        })
    }
}
