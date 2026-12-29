//! Loads and saves files on other threads, so that the window never waits for a disk.

use std::{
    fs::{self, File},
    io::{self, Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Weak, mpsc::Sender},
    time::SystemTime,
};

use super::Job;
use crate::{
    i18n::{fill, text},
    platform, settings,
    text::{
        buffer::Buffer,
        encoding::{self, CodePage, Encoding, LineEnding, Loaded},
    },
};

/// Tells whether a file has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub modified: Option<SystemTime>,
    pub size: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> io::Result<Self> {
        let data = fs::metadata(path)?;
        Ok(Self {
            modified: data.modified().ok(),
            size: data.len(),
        })
    }
}

pub struct Read_ {
    pub loaded: Loaded,
    pub stamp: Stamp,
    /// The file must not be written.
    pub read_only: bool,
}

/// Files above this size show their beginning before the rest is there.
const LARGE: u64 = 8 << 20;
const PREVIEW: usize = 128 << 10;

fn fallback() -> CodePage {
    CodePage::from_windows(platform::code_page()).unwrap_or(CodePage::Windows1252)
}

/// `is_wanted` ends when nobody waits for the file any more.
pub fn load(
    path: &Path,
    encoding: Option<Encoding>,
    is_wanted: &Weak<()>,
    mut report: impl FnMut(Job),
    tab: u64,
) -> io::Result<Read_> {
    let mut file = File::open(path)?;
    let data = file.metadata()?;
    if data.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let size = data.len();
    if LARGE < size {
        let mut start = vec![0; PREVIEW];
        let length = file.read(&mut start)?;
        file.rewind()?;
        // The last line is probably not complete.
        let end = start[..length].iter().rposition(|b| *b == b'\n');
        start.truncate(end.unwrap_or(length));
        let part = encoding::read(&mut Cursor::new(start), encoding, fallback(), |_| true)?;
        report(Job::Preview(tab, part.buffer));
    }
    let mut shown = 0;
    let loaded = encoding::read(&mut file, encoding, fallback(), |position| {
        let percent = position as u64 * 100 / size.max(1);
        if LARGE < size && shown != percent {
            shown = percent;
            report(Job::Progress(tab, percent.min(100) as u8));
        }
        is_wanted.strong_count() != 0
    })?;
    // Of the time before reading, so that a change in the meantime is noticed.
    let stamp = Stamp {
        modified: data.modified().ok(),
        size,
    };
    let read_only = data.permissions().readonly();
    Ok(Read_ {
        loaded,
        stamp,
        read_only,
    })
}

/// What must be at the place of a file, so that saving does not destroy the work of others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    /// The user has agreed to overwrite whatever is there.
    Anything,
    /// The file did not exist.
    Missing,
    /// The file as it was read.
    Version(Stamp),
}

impl Expected {
    /// For a file that exists.
    fn check(self, target: &Path) -> Result<(), SaveProblem> {
        let is_expected = match self {
            Self::Anything => true,
            Self::Missing => false,
            Self::Version(stamp) => stamp == Stamp::of(target)?,
        };
        is_expected.then_some(()).ok_or(SaveProblem::Changed)
    }
}

#[derive(Clone)]
pub struct SaveRequest {
    pub path: PathBuf,
    pub buffer: Buffer,
    /// Of the document that is saved.
    pub state: u64,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    pub expected: Expected,
    /// Characters that the encoding does not have become question marks.
    pub allow_loss: bool,
}

#[derive(Debug)]
pub enum SaveProblem {
    Io(io::Error),
    /// Another program has changed the file.
    Changed,
    /// The encoding does not have this character, which is at this position.
    Unsupported(usize, char),
}

impl From<io::Error> for SaveProblem {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn save(request: &SaveRequest) -> Result<Stamp, SaveProblem> {
    if !request.allow_loss
        && let Some((position, char)) =
            encoding::first_unsupported(&request.buffer, request.encoding)
    {
        return Err(SaveProblem::Unsupported(position, char));
    }
    // Writes to where a link leads, and does not replace the link.
    let is_link = fs::symlink_metadata(&request.path).is_ok_and(|data| data.is_symlink());
    let target = if is_link {
        fs::canonicalize(&request.path)?
    } else {
        request.path.clone()
    };
    let before = fs::metadata(&target).ok();
    if let Some(data) = &before {
        request.expected.check(&target)?;
        if data.permissions().readonly() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
    }
    write(request, &target, before.is_some())?;
    Ok(Stamp::of(&target)?)
}

/// The old file stays until the new one is complete.
fn write(request: &SaveRequest, target: &Path, exists: bool) -> Result<(), SaveProblem> {
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let new = target.with_file_name(name);
    let write_to = |file: &mut File| {
        encoding::write(&request.buffer, request.encoding, request.line_ending, file)
    };
    let created = File::options().write(true).create_new(true).open(&new);
    let mut file = match created {
        Ok(file) => file,
        // Nothing can be added to some folders, but the file itself can be written.
        Err(_) if exists => return Ok(rewrite(target, write_to)?),
        Err(error) => return Err(error.into()),
    };
    let result = write_to(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let result = result.map_err(SaveProblem::from).and_then(|()| {
        if !exists {
            return place_new(&new, target);
        }
        // Writing a large file takes a while.
        if target.exists() {
            request.expected.check(target)?;
        }
        // Another program may have the file open, so that it can be written, but not replaced.
        platform::replace_file(&new, target).or_else(|error| {
            crate::trace(format_args!("not replaced, writing in place: {error}"));
            if target.exists() {
                Ok(rewrite(target, write_to)?)
            } else {
                place_new(&new, target) // Windows has stopped halfway
            }
        })
    });
    // If the old file is gone, this is the only copy.
    if new.exists() && (target.exists() || !exists) {
        let _ = fs::remove_file(&new);
    }
    result
}

/// Gives a complete file its name, but never takes the place of a file that another program has
/// created in the meantime. Renaming would do that without a word.
fn place_new(new: &Path, target: &Path) -> Result<(), SaveProblem> {
    let taken = |error: io::Error| match error.kind() {
        io::ErrorKind::AlreadyExists => SaveProblem::Changed,
        _ => SaveProblem::Io(error),
    };
    match fs::hard_link(new, target) {
        Ok(()) => return Ok(fs::remove_file(new)?),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(taken(error)),
        // Some drives, such as USB sticks with FAT, have no links.
        Err(error) => crate::trace(format_args!("no link, copying: {error}")),
    }
    copy_new(new, target).map_err(taken)
}

fn copy_new(new: &Path, target: &Path) -> io::Result<()> {
    let mut from = File::open(new)?;
    let mut file = File::options().write(true).create_new(true).open(target)?;
    let result = io::copy(&mut from, &mut file).and_then(|_| file.sync_all());
    drop(file);
    result.inspect_err(|_| {
        let _ = fs::remove_file(target); // it was made here and is not complete
    })
}

/// Writes into a file that cannot be replaced. A copy of the old content brings it back if that
/// fails, and stays on the disk if even this is not possible.
pub fn rewrite(
    target: &Path,
    write_to: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    // Without truncating, so that the old content always has its space on the disk.
    let mut file = File::options().write(true).open(target)?;
    let copy = copy_aside(target)?;
    let finish = |file: &mut File| {
        let end = file.stream_position()?;
        file.set_len(end)?;
        file.sync_all()
    };
    let result = write_to(&mut file).and_then(|()| finish(&mut file));
    if let Err(error) = result {
        let mut restore = || {
            file.rewind()?;
            io::copy(&mut File::open(&copy)?, &mut file)?;
            finish(&mut file)
        };
        if let Err(second) = restore() {
            crate::trace(format_args!("old content not restored: {second}"));
            let place = fill(text().old_content, &[&copy.display()]);
            return Err(io::Error::other(format!("{place} {error}")));
        }
        let _ = fs::remove_file(&copy);
        return Err(error);
    }
    let _ = fs::remove_file(&copy);
    Ok(())
}

/// Beside the file, or in the folder of the program if nothing can be added there.
fn copy_aside(target: &Path) -> io::Result<PathBuf> {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let mut name = target.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{time}.bak"));
    let copy_to = |path: PathBuf| {
        let mut from = File::open(target)?;
        let mut copy = File::options().write(true).create_new(true).open(&path)?;
        let result = io::copy(&mut from, &mut copy).and_then(|_| copy.sync_all());
        drop(copy);
        if let Err(error) = result {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    };
    copy_to(target.with_file_name(&name)).or_else(|error| {
        let folder = settings::state_folder().ok_or(error)?;
        fs::create_dir_all(&folder)?;
        copy_to(folder.join(&name))
    })
}

/// For the part of the program that runs as administrator.
pub fn write_bytes(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if target.exists() {
        return rewrite(target, |file| file.write_all(bytes));
    }
    let mut file = File::options().write(true).create_new(true).open(target)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Runs on another thread and wakes the window up afterwards.
pub fn spawn(
    jobs: &Sender<Job>,
    context: &egui::Context,
    work: impl FnOnce(&dyn Fn(Job)) + Send + 'static,
) {
    let (jobs, context) = (jobs.clone(), context.clone());
    let started = std::thread::Builder::new().spawn(move || {
        work(&|job| {
            // The program may have ended.
            if jobs.send(job).is_ok() {
                context.request_repaint();
            }
        });
    });
    if let Err(error) = started {
        crate::trace(format_args!("no thread: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let name = format!("rwrite-test-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).expect("temporary folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn request(path: PathBuf, text: &str) -> SaveRequest {
        SaveRequest {
            path,
            buffer: text.into(),
            state: 0,
            encoding: Encoding::Utf8,
            line_ending: LineEnding::CrLf,
            expected: Expected::Anything,
            allow_loss: false,
        }
    }

    #[test]
    fn files_are_replaced_completely() {
        let folder = Folder::new("save");
        let path = folder.0.join("a b.txt");
        let stamp = save(&request(path.clone(), "one\ntwo\n")).expect("saved");
        assert_eq!(fs::read(&path).expect("exists"), b"one\r\ntwo\r\n");
        assert_eq!(stamp.size, 10);
        let again = SaveRequest {
            expected: Expected::Version(stamp),
            ..request(path.clone(), "x")
        };
        save(&again).expect("saved");
        assert_eq!(fs::read(&path).expect("exists"), b"x");
        assert!(matches!(save(&again), Err(SaveProblem::Changed)));
        let count = fs::read_dir(&folder.0).expect("exists").count();
        assert_eq!(count, 1, "nothing is left behind");
        let new = SaveRequest {
            expected: Expected::Missing,
            ..request(path.clone(), "y")
        };
        assert!(matches!(save(&new), Err(SaveProblem::Changed)));
        assert_eq!(fs::read(&path).expect("exists"), b"x");
    }

    #[test]
    fn a_file_that_appears_while_saving_is_not_overwritten() {
        let folder = Folder::new("appears");
        let path = folder.0.join("a.txt");
        fs::write(&path, "theirs").expect("written");
        let request = SaveRequest {
            expected: Expected::Missing,
            ..request(path.clone(), "mine")
        };
        // As if the file was not there yet when saving began.
        let result = write(&request, &path, false);
        assert!(matches!(result, Err(SaveProblem::Changed)));
        // The way for drives without links.
        let other = folder.0.join("b.txt");
        fs::write(&other, "mine").expect("written");
        let kind = copy_new(&other, &path).expect_err("exists").kind();
        assert_eq!(kind, io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).expect("exists"), b"theirs");
        copy_new(&other, &folder.0.join("c.txt")).expect("copied");
        assert_eq!(fs::read(folder.0.join("c.txt")).expect("exists"), b"mine");
        assert_eq!(fs::read_dir(&folder.0).expect("exists").count(), 3);
    }

    #[test]
    fn a_change_during_a_long_save_is_noticed() {
        let folder = Folder::new("during");
        let path = folder.0.join("a.txt");
        fs::write(&path, "old").expect("written");
        let stamp = Stamp::of(&path).expect("exists");
        fs::write(&path, "theirs").expect("written");
        let request = SaveRequest {
            expected: Expected::Version(stamp),
            ..request(path.clone(), "mine")
        };
        // As if the first check had still found the old file.
        let result = write(&request, &path, true);
        assert!(matches!(result, Err(SaveProblem::Changed)));
        assert_eq!(fs::read(&path).expect("exists"), b"theirs");
        assert_eq!(fs::read_dir(&folder.0).expect("exists").count(), 1);
    }

    #[test]
    fn writing_in_place_brings_the_old_content_back() {
        let folder = Folder::new("in-place");
        let path = folder.0.join("a.txt");
        fs::write(&path, "the old text").expect("written");
        for part in ["new", "a new text that is longer than the old one"] {
            let result = rewrite(&path, |file| {
                file.write_all(part.as_bytes())?;
                Err(io::ErrorKind::StorageFull.into())
            });
            let kind = result.expect_err("disk is full").kind();
            assert_eq!(kind, io::ErrorKind::StorageFull);
            assert_eq!(fs::read(&path).expect("exists"), b"the old text");
        }
        write_bytes(&path, b"short").expect("written");
        assert_eq!(fs::read(&path).expect("exists"), b"short");
        assert_eq!(fs::read_dir(&folder.0).expect("exists").count(), 1);
    }

    #[test]
    fn write_protected_files_stay_as_they_are() {
        let folder = Folder::new("protected");
        let path = folder.0.join("a.txt");
        fs::write(&path, "old").expect("written");
        let mut permissions = fs::metadata(&path).expect("exists").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).expect("allowed");
        let result = save(&request(path.clone(), "new"));
        assert!(
            matches!(&result, Err(SaveProblem::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(fs::read(&path).expect("exists"), b"old");
        #[expect(clippy::permissions_set_readonly_false, reason = "for deleting it")]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).expect("allowed");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_has_open_is_written() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_WRITE: u32 = 3;
        let folder = Folder::new("open");
        let path = folder.0.join("a.txt");
        fs::write(&path, "a longer old text").expect("written");
        let mut options = File::options();
        let open = options.read(true).share_mode(SHARE_READ_AND_WRITE);
        let open = open.open(&path).expect("exists");
        save(&request(path.clone(), "new")).expect("saved");
        drop(open);
        assert_eq!(fs::read(&path).expect("exists"), b"new");
        assert_eq!(fs::read_dir(&folder.0).expect("exists").count(), 1);
    }

    #[test]
    fn unsupported_characters_are_not_lost_silently() {
        let folder = Folder::new("unsupported");
        let path = folder.0.join("a.txt");
        let mut request = SaveRequest {
            encoding: Encoding::Single(CodePage::Windows1252),
            ..request(path.clone(), "ä→")
        };
        assert!(matches!(
            save(&request),
            Err(SaveProblem::Unsupported(2, '→'))
        ));
        assert!(!path.exists());
        request.allow_loss = true;
        save(&request).expect("saved");
        assert_eq!(fs::read(&path).expect("exists"), b"\xE4?");
    }

    #[test]
    fn large_files_show_their_beginning_first() {
        let folder = Folder::new("large");
        let path = folder.0.join("a.txt");
        let line = "0123456789 0123456789 0123456789\n";
        fs::write(&path, line.repeat(300_000)).expect("written");
        let wanted = std::sync::Arc::new(());
        let mut jobs = Vec::new();
        let watch = std::sync::Arc::downgrade(&wanted);
        let read = load(&path, None, &watch, |job| jobs.push(job), 7).expect("read");
        assert_eq!(read.loaded.buffer.line_count(), 300_001);
        let Job::Preview(7, preview) = &jobs[0] else {
            panic!("no preview")
        };
        assert!(1000 < preview.line_count());
        assert!(preview.to_string().ends_with("89"));
        assert!(matches!(jobs[1], Job::Progress(7, _)));
        drop(wanted);
        assert!(load(&path, None, &watch, |_| {}, 7).is_err(), "not wanted");
    }
}
