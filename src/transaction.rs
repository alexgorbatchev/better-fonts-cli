use crate::{Error, Result, invalid, process::check};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};
use tokio_util::sync::CancellationToken;
/// Copies a bundle for staging. Apple's copier also carries access control
/// lists and the protected attributes that other programs cannot set.
#[cfg(target_os = "macos")]
pub(crate) fn copy_bundle(
    source: &Path,
    destination: &Path,
    cache: &Path,
    token: &CancellationToken,
) -> Result<()> {
    use crate::process::{SystemRunner, run};
    let runner = SystemRunner {
        scratch: cache.join("process"),
    };
    run(
        &runner,
        "/usr/bin/ditto",
        &[source.as_os_str().into(), destination.as_os_str().into()],
        token,
    )?;
    Ok(())
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn copy_bundle(
    source: &Path,
    destination: &Path,
    _cache: &Path,
    token: &CancellationToken,
) -> Result<()> {
    copy_tree(source, destination, token)
}
/// Preserves extended attributes, except the ones only macOS may assign.
#[cfg(unix)]
pub(crate) fn copy_attributes(source: &Path, destination: &Path) -> std::io::Result<()> {
    for attribute in xattr::list(source)? {
        if let Some(value) = xattr::get(source, &attribute)? {
            match xattr::set(destination, &attribute, &value) {
                Err(_) if attribute == "com.apple.provenance" || attribute == "com.apple.macl" => {}
                result => result?,
            }
        }
    }
    Ok(())
}
#[cfg(not(unix))]
pub(crate) fn copy_attributes(_: &Path, _: &Path) -> std::io::Result<()> {
    Ok(())
}
/// Identifies a bundle directory, to notice that an updater replaced it.
#[cfg(unix)]
pub(crate) fn identity(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}
#[cfg(not(unix))]
pub(crate) fn identity(path: &Path) -> std::io::Result<(u64, u64)> {
    fs::metadata(path).map(|_| (0, 0))
}
#[cfg(not(target_os = "macos"))]
fn copy_tree(source: &Path, destination: &Path, token: &CancellationToken) -> Result<()> {
    check(token)?;
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(source)?, destination)?;
        #[cfg(not(unix))]
        return Err(invalid("application symlinks require Unix"));
    } else if metadata.is_dir() {
        fs::create_dir(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &destination.join(entry.file_name()), token)?;
        }
        fs::set_permissions(destination, metadata.permissions())?;
    } else if metadata.is_file() {
        fs::copy(source, destination)?;
    } else {
        return Err(invalid(
            "application contains unsupported special filesystem object",
        ));
    }
    copy_attributes(source, destination)?;
    Ok(())
}
/// Releases the advisory lock explicitly on drop so concurrent `fork()`-to-`exec()`
/// windows holding an inherited `O_CLOEXEC` duplicate of the open file description
/// cannot keep the lock held after the owner finishes.
pub(crate) struct Lock(File);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
pub(crate) fn lock(path: &Path) -> Result<Lock> {
    let key = crate::sha256_hex(path.as_os_str().as_encoded_bytes());
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    // Keep the lock inode beside the bundle across publication and cache changes.
    // Removing it after unlocking would let a waiter lock an obsolete inode.
    let file = options.open(crate::parent(path).join(format!(".better-fonts-{key}.lock")))?;
    file.try_lock()
        .map_err(|e| invalid(format!("application is busy or cannot be locked: {e}")))?;
    Ok(Lock(file))
}
pub(crate) fn replace(
    original: &Path,
    staged: &Path,
    expected: &(u64, u64),
    token: &CancellationToken,
) -> Result<()> {
    check(token)?;
    if identity(original)? != *expected {
        return Err(invalid(format!(
            "{} was replaced while preparing the patch",
            original.display()
        )));
    }
    let backup = tempfile::Builder::new()
        .prefix(".better-fonts-backup-")
        .tempdir_in(
            original
                .parent()
                .ok_or_else(|| invalid("app has no parent directory"))?,
        )?;
    let preserved = backup.path().join("original.app");
    fs::rename(original, &preserved)?;
    if let Err(error) = fs::rename(staged, original) {
        if let Err(restore) = fs::rename(&preserved, original) {
            let saved = backup.keep();
            return Err(invalid(format!(
                "publication failed: {error}; rollback failed: {restore}; original preserved at {}",
                saved.display()
            )));
        }
        return Err(error.into());
    }
    backup
        .close()
        .map_err(|e| Error::Committed(format!("backup cleanup failed: {e}")))?;
    Ok(())
}
