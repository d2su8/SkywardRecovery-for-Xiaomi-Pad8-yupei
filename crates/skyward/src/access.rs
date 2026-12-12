//! The same challenge guards startup and changes in Settings. Cancelling
//! at any step leaves the old credential in place.

use anyhow::{Context, Result, ensure};
use skyward_crypto::access::{Kind, Lock};
use skyward_ui::app::{Answer, Change, Keys, Prompt};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// On a mounted filesystem only a missing record means first use. In
/// particular, a broken link cannot stand in for an absent record.
pub fn read(file: &Path) -> Result<Lock> {
    let folder = file.parent().context("recovery lock has no parent")?;
    for path in [folder, file] {
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Lock::off()),
            Err(e) => return Err(e).context("stat recovery lock"),
            Ok(meta) if path == folder => ensure!(meta.is_dir(), "invalid recovery lock folder"),
            Ok(meta) => ensure!(meta.is_file() && meta.len() <= 1024, "invalid recovery lock file"),
        }
    }
    Lock::read(&fs::read_to_string(file).context("read recovery lock")?)
}

fn keys(kind: Kind) -> Keys {
    match kind {
        Kind::Pin => Keys::Digits,
        Kind::Pattern => Keys::Pattern,
    }
}

/// With no change requested, true alone admits the caller to recovery.
/// Otherwise true means the change has been saved.
pub fn run(
    mut lock: Lock,
    change: Option<Change>,
    mut ask: impl FnMut(Prompt, Keys, bool, u64) -> Result<Option<Answer>>,
    save: impl Fn(&Lock) -> Result<()>,
) -> Result<bool> {
    if let Some(kind) = lock.kind() {
        let prompt = if change.is_none() { Prompt::Start } else { Prompt::Current };
        let mut wrong = false;
        loop {
            let Some(answer) = ask(prompt, keys(kind), wrong, lock.delay_ms())? else { return Ok(false) };
            if lock.verify(&answer.0, &save)? {
                break;
            }
            wrong = true;
        }
    }
    let kind = match change {
        None => return Ok(true),
        Some(Change::Off) => {
            save(&Lock::off())?;
            return Ok(true);
        }
        Some(Change::Pin) => Kind::Pin,
        Some(Change::Pattern) => Kind::Pattern,
    };
    let mut wrong = false;
    loop {
        let Some(first) = ask(Prompt::New, keys(kind), wrong, 0)? else { return Ok(false) };
        wrong = false;
        if kind.accepts(&first.0) {
            let Some(second) = ask(Prompt::Repeat, keys(kind), false, 0)? else { return Ok(false) };
            if first == second {
                save(&Lock::new(kind, &first.0)?)?;
                return Ok(true);
            }
            wrong = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn answer(code: &str) -> Option<Answer> {
        Some(Answer(code.to_owned().into()))
    }

    #[test]
    fn a_missing_record_is_distinct_from_an_unreadable_one() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("access.json");
        assert!(read(&file)?.kind().is_none());
        fs::write(&file, "")?;
        assert!(read(&file).is_err());
        fs::write(&file, " ".repeat(1024) + &Lock::off().text()?)?;
        assert!(read(&file).is_err());
        #[cfg(unix)]
        {
            let link = folder.path().join("link");
            std::os::unix::fs::symlink("missing", &link)?;
            assert!(read(&link).is_err());
            assert!(read(&link.join("access.json")).is_err());
        }
        Ok(())
    }

    #[test]
    fn first_start_needs_no_input_or_write() -> Result<()> {
        assert!(run(Lock::off(), None, |_, _, _, _| panic!(), |_| panic!())?);
        Ok(())
    }

    #[test]
    fn mismatched_or_cancelled_setup_writes_nothing() -> Result<()> {
        for change in [Change::Pin, Change::Pattern] {
            let mut steps = [Prompt::New, Prompt::Repeat, Prompt::New].into_iter();
            let mut replies = [answer("1236"), answer("1235"), None].into_iter();
            assert!(!run(Lock::off(), Some(change), |prompt, _, _, _| {
                assert_eq!(Some(prompt), steps.next());
                Ok(replies.next().unwrap())
            }, |_| panic!())?);
        }
        Ok(())
    }

    #[test]
    fn changing_or_removing_the_lock_requires_the_current_answer() -> Result<()> {
        let text = RefCell::new(String::new());
        let save = |lock: &Lock| { text.replace(lock.text()?); Ok(()) };
        assert!(run(Lock::off(), Some(Change::Pattern), |_, _, _, _| Ok(answer("1236")), save)?);
        for change in [None, Some(Change::Pin), Some(Change::Off)] {
            let lock = Lock::read(&text.borrow())?;
            assert!(!run(lock, change, |prompt, control, _, _| {
                assert_eq!(prompt, if change.is_some() { Prompt::Current } else { Prompt::Start });
                assert_eq!(control, Keys::Pattern);
                Ok(None)
            }, save)?);
        }
        let lock = Lock::read(&text.borrow())?;
        assert!(run(lock, Some(Change::Off), |_, _, _, _| Ok(answer("1236")), save)?);
        assert!(Lock::read(&text.borrow())?.kind().is_none());
        Ok(())
    }
}
