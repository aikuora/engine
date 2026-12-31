//! Building one version: take it, compile its bundle, read its manifest twice, keep what it compiled
//! when the version is kept, and report the verdict with the component it judged.

use super::domain::{Build, Outcome, not_compiled, verdict};
use super::ports::{BuildSource, Compiler, ComponentKeeper, ManifestReader, PortError};

/// The ports a build needs, apart so the use case takes them as one.
pub struct Ports<S, C, R, K> {
    pub builds: S,
    pub compiler: C,
    pub reader: R,
    pub keeper: K,
}

/// Builds the next version, if any; `true` when there was one.
///
/// Whatever stops the build refuses the version, so a build handed out is always reported.
pub async fn build_next<S, C, R, K>(ports: &Ports<S, C, R, K>) -> Result<bool, PortError>
where
    S: BuildSource,
    C: Compiler,
    R: ManifestReader,
    K: ComponentKeeper<R::Compiled>,
{
    let Some(build) = ports.builds.next().await? else {
        return Ok(false);
    };
    let outcome = built(ports, &build).await;
    ports.builds.report(&build.version_id, outcome).await?;
    Ok(true)
}

/// How `build` ended. A kept version's compiled component is kept before its result leaves, so
/// the run that follows finds it.
async fn built<S, C, R, K>(ports: &Ports<S, C, R, K>, build: &Build) -> Outcome
where
    C: Compiler,
    R: ManifestReader,
    K: ComponentKeeper<R::Compiled>,
{
    let component = match ports.compiler.compile(build).await {
        Ok(component) => component,
        Err(reason) => return not_compiled(&reason),
    };
    let read = match ports.reader.read_twice(component.clone()).await {
        Ok(read) => read,
        Err(reason) => {
            return Outcome::Refused(format!("the component could not be loaded: {reason}"));
        }
    };
    let outcome = verdict(component, read.answers);
    if let Outcome::Manifest { component, .. } = &outcome {
        ports.keeper.keep(component, read.compiled).await;
    }
    outcome
}

#[cfg(test)]
mod tests;
