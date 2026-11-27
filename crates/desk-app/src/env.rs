//! A site's `.env` as the window's editor shows it (the daemon's `GET /sites/<site>/env`): each variable with SHADE's
//! description, none of the secrets' values, Desk's block read only, and what SHADE finds wrong.

use desk_core::env_editor;
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnvVariable {
    pub name: String,
    /// SHADE's description; null for a variable SHADE's API does not read.
    pub description: Option<String>,
    pub secret: bool,
    pub required: bool,
    /// The file sets it.
    pub set: bool,
    /// Its value; never a secret's (`env_value` asks for one).
    pub value: Option<String>,
    /// Its value spans several lines (a PEM key): shown, but changed in the developer's editor.
    pub multiline: bool,
    /// Desk gives the site its own value while it runs under Desk.
    pub desk: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnvProblem {
    /// Null for a problem of the whole file.
    pub name: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SiteEnv {
    pub path: String,
    pub variables: Vec<EnvVariable>,
    /// Desk's block, its password hidden.
    pub block: Vec<String>,
    pub problems: Vec<EnvProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnvSaved {
    /// False when SHADE found problems and saving was not forced.
    pub saved: bool,
    pub problems: Vec<EnvProblem>,
    /// Where the file as it was is kept.
    pub backup: Option<String>,
}

fn problems(problems: Vec<env_editor::Problem>) -> Vec<EnvProblem> {
    problems
        .into_iter()
        .map(|problem| EnvProblem {
            name: problem.name,
            message: problem.message,
        })
        .collect()
}

impl From<env_editor::Env> for SiteEnv {
    fn from(env: env_editor::Env) -> SiteEnv {
        SiteEnv {
            path: env.path,
            variables: env
                .variables
                .into_iter()
                .map(|variable| EnvVariable {
                    name: variable.name,
                    description: variable.description,
                    secret: variable.secret,
                    required: variable.required,
                    set: variable.set,
                    value: variable.value,
                    multiline: variable.multiline,
                    desk: variable.desk,
                })
                .collect(),
            block: env.block,
            problems: problems(env.problems),
        }
    }
}

impl From<env_editor::Saved> for EnvSaved {
    fn from(saved: env_editor::Saved) -> EnvSaved {
        EnvSaved {
            saved: saved.saved,
            problems: problems(saved.problems),
            backup: saved.backup,
        }
    }
}
