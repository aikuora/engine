//! `keys <folder>`: writes an installation's service keys, platform tokens' key, authority, servers'
//! certificates, request keys and the engine's own key into the folder, each unless the folder
//! already holds it.

use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [folder] = arguments.as_slice() else {
        anyhow::bail!("use `keys <folder>`");
    };
    keys::write(&PathBuf::from(folder))?;
    Ok(())
}
