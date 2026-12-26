//! `goby-server backup` and `goby-server export`, which work while the server runs, or doesn't.

use crate::api::is_image_name;
use crate::config::Config;
use crate::store::Store;
use crate::{db, documents};
use std::error::Error;
use std::fs;
use std::path::Path;

/// A consistent copy of the database, and the images, in one tar file.
pub fn backup(config: &Config, file: &Path) -> Result<(), Box<dyn Error>> {
    // Beside the backup, where there's to be room for it, and only its own part of it: the server's data may be there.
    let named = |end: &str| { let mut name = file.as_os_str().to_owned(); name.push(end); std::path::PathBuf::from(name) };
    let (copy, part) = (named(".db.part"), named(".part"));
    let written = (|| {
        if let Some(folder) = file.parent() { fs::create_dir_all(folder)?; }
        let _ = fs::remove_file(&copy); // left by one that was interrupted
        db::copy(&db::open(&config.data)?, &copy)?;
        let mut tar = tar::Builder::new(fs::File::create(&part)?);
        tar.append_path_with_name(&copy, "goby.db")?;
        // Listed after the database was copied, so every image it knows of is there.
        tar.append_dir("images", config.images())?;
        for image in fs::read_dir(config.images())? {
            let name = image?.file_name();
            // Not one still being uploaded, which may be gone before it's read.
            if name.to_str().is_some_and(is_image_name) { tar.append_path_with_name(config.images().join(&name), Path::new("images").join(&name))?; }
        }
        tar.into_inner()?.sync_all()?;
        // Last, so there's never half a backup under its name, nor one lost to a worse one.
        fs::rename(&part, file)?;
        Ok(())
    })();
    let _ = fs::remove_file(&copy);
    if written.is_err() { let _ = fs::remove_file(&part); }
    written
}

/// A user's notes as ordinary note files and images, readable by any Goby without the server: how many of each.
pub fn export(config: &Config, username: &str, folder: &Path) -> Result<(usize, usize), Box<dyn Error>> {
    let store = Store { db: db::open(&config.data)? };
    let user = store.user_named(username)?.ok_or_else(|| format!("There's no user named “{username}”."))?;
    let images = folder.join("Images");
    fs::create_dir_all(&images)?;
    let (mut notes, mut copied) = (0, 0);
    for m in store.memberships(user.id)? {
        let Some(document) = store.note(&m.note)?.map(|n| n.document) else { continue };
        // Registered, but its device hasn't sent it yet.
        let Some(shared) = documents::read(&store.db, &document)? else { continue };
        let personal = documents::read(&store.db, &m.personal)?;
        let Some(note) = documents::note(&shared, personal.as_ref()) else {
            eprintln!("Left out {}: its document isn't a note.", m.note);
            continue;
        };
        fs::write(folder.join(format!("{}.json", m.note)), goby_core::note::save(&note))?;
        notes += 1;
        for image in documents::images(&note).iter().filter(|i| is_image_name(i)) {
            let (from, to) = (config.images().join(image), images.join(image));
            if from.exists() && !to.exists() { fs::copy(from, to)?; copied += 1; }
        }
    }
    Ok((notes, copied))
}
