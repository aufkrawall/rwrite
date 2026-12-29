//! Keeps the open files and texts that are not saved, for the time after a crash and for the
//! next start.
//!
//! Every running program has a folder of its own with a list of the tabs and one file for each
//! text that is not saved. It also holds a lock there. So a folder that can be locked belongs to
//! a program that has ended.

use std::{
    fmt::Write as _,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::files::Stamp;
use crate::{
    settings,
    text::{
        buffer::Buffer,
        encoding::{self, CodePage, Encoding, LineEnding},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTab {
    pub path: Option<PathBuf>,
    /// The number of a text without a name.
    pub number: usize,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    pub anchor: usize,
    pub head: usize,
    pub top_line: usize,
    /// The syntax, if it was chosen by hand. Empty for plain text.
    pub language: Option<String>,
    /// The file with the text, if it is not saved.
    pub text: Option<String>,
    /// The file that the text was made from, to notice changes of other programs.
    pub stamp: Option<Stamp>,
}

/// What the list says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    /// The program has ended as intended.
    pub clean: bool,
    pub active: usize,
    pub tabs: Vec<SavedTab>,
}

pub struct Store {
    folder: PathBuf,
    lock: File,
    writer: Writer,
}

/// Writes texts on other threads. Once it is stopped, it writes nothing any more, so that an old
/// text cannot take the place of the last one.
#[derive(Clone)]
pub struct Writer {
    folder: PathBuf,
    stopped: Arc<Mutex<bool>>,
}

impl Writer {
    fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            stopped: Arc::default(),
        }
    }

    pub fn write(&self, name: &str, buffer: &Buffer) -> io::Result<()> {
        let stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        if *stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }
        write_text(&self.folder, name, buffer)
    }

    /// Waits for the text that is being written.
    fn set_stopped(&self, stop: bool) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = stop;
    }
}

fn write_text(folder: &Path, name: &str, buffer: &Buffer) -> io::Result<()> {
    let new = folder.join(format!("{name}.new"));
    let mut file = File::create(&new)?;
    encoding::write(buffer, Encoding::Utf8, LineEnding::Lf, &mut file)?;
    drop(file);
    fs::rename(new, folder.join(name))
}

const LOCK: &str = "lock";
const LIST: &str = "tabs.txt";

fn sessions() -> Option<PathBuf> {
    Some(settings::state_folder()?.join("sessions"))
}

impl Store {
    pub fn create() -> io::Result<Self> {
        let parent = sessions().ok_or(io::ErrorKind::NotFound)?;
        Self::create_in(&parent)
    }

    fn create_in(parent: &Path) -> io::Result<Self> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let folder = parent.join(format!("{time}-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        let lock = File::create(folder.join(LOCK))?;
        lock.try_lock()?;
        let writer = Writer::new(&folder);
        Ok(Self {
            folder,
            lock,
            writer,
        })
    }

    pub fn writer(&self) -> Writer {
        self.writer.clone()
    }

    #[cfg(test)]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The last state of the program: all texts, and then the list of them. If one text cannot be
    /// written, the others still are, because there may be no other chance.
    pub fn write_all(&self, session: &Session, texts: &[(String, Buffer)]) -> io::Result<()> {
        self.writer.set_stopped(true);
        let mut result = Ok(());
        for (name, buffer) in texts {
            result = result.and(write_text(&self.folder, name, buffer));
        }
        result = result.and(self.write_list(session));
        // After an error, the program goes on and needs its copies.
        result.inspect_err(|_| self.writer.set_stopped(false))
    }

    pub fn write_list(&self, session: &Session) -> io::Result<()> {
        settings::write_file(&self.folder.join(LIST), &to_text(session))
    }

    /// Ends the lock. The next start finds the folder.
    pub fn leave(self) {
        let _ = self.lock.unlock();
    }

    pub fn delete(self) {
        self.writer.set_stopped(true);
        drop(self.lock);
        delete(&self.folder);
    }
}

/// Only the files that are made here, so that nothing else can ever be lost.
fn delete(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        let extension = path.extension().and_then(|e| e.to_str());
        if path.ends_with(LOCK) || matches!(extension, Some("txt" | "new" | "tmp")) {
            let _ = fs::remove_file(path);
        }
    }
    let _ = fs::remove_dir(folder);
}

/// The session of a program that has ended.
pub struct Orphan {
    store: Store,
    pub session: Session,
}

impl Orphan {
    pub fn has_unsaved_text(&self) -> bool {
        self.session.tabs.iter().any(|tab| tab.text.is_some())
    }

    pub fn text(&self, name: &str) -> io::Result<Buffer> {
        let mut file = File::open(self.store.folder.join(name))?;
        let fallback = CodePage::Windows1252;
        let loaded = encoding::read(&mut file, Some(Encoding::Utf8), fallback, |_| true)?;
        Ok(loaded.buffer)
    }

    pub fn delete(self) {
        self.store.delete();
    }
}

/// The oldest first.
pub fn orphans() -> Vec<Orphan> {
    sessions().map_or_else(Vec::new, |parent| orphans_in(&parent))
}

fn orphans_in(parent: &Path) -> Vec<Orphan> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    folders.sort();
    let mut result = Vec::new();
    for folder in folders {
        let lock = File::options().write(true).open(folder.join(LOCK));
        let Ok(lock) = lock else { continue };
        if lock.try_lock().is_err() {
            continue; // still running
        }
        let list = match fs::read_to_string(folder.join(LIST)) {
            Ok(list) => list,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                // Such as a virus scanner that has the file open. The next start tries it again.
                crate::trace(format_args!("list of a session not read: {error}"));
                continue;
            }
        };
        if list.is_empty() && has_texts(&folder) {
            crate::trace(format_args!("texts without a list in {}", folder.display()));
            continue;
        }
        let mut session = parse(&list);
        for tab in &mut session.tabs {
            // A name from the list must not lead out of the folder.
            tab.text = tab.text.take().filter(|name| {
                name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
                    && folder.join(name).try_exists().unwrap_or(true)
            });
        }
        let orphan = Orphan {
            store: Store {
                writer: Writer::new(&folder),
                folder,
                lock,
            },
            session,
        };
        if orphan.session.tabs.is_empty() {
            orphan.delete();
        } else {
            result.push(orphan);
        }
    }
    result
}

/// Whether there are texts, which must not be deleted without a list that tells about them.
fn has_texts(folder: &Path) -> bool {
    fs::read_dir(folder).map_or(true, |entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_some_and(|e| e == "txt") && !path.ends_with(LIST)
        })
    })
}

fn to_text(session: &Session) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "clean = {}", u8::from(session.clean));
    let _ = writeln!(text, "active = {}", session.active);
    for tab in &session.tabs {
        let _ = writeln!(text, "tab = {}", tab.number);
        if let Some(path) = &tab.path {
            let _ = writeln!(text, "path = {}", path.display());
        }
        let _ = writeln!(text, "encoding = {}", tab.encoding.name());
        let _ = writeln!(text, "line-ending = {}", tab.line_ending.name());
        let _ = writeln!(
            text,
            "position = {} {} {}",
            tab.anchor, tab.head, tab.top_line
        );
        if let Some(language) = &tab.language {
            let _ = writeln!(text, "syntax = {language}");
        }
        if let Some(name) = &tab.text {
            let _ = writeln!(text, "text = {name}");
        }
        if let Some(stamp) = &tab.stamp {
            let time = stamp
                .modified
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let time = time.map_or(String::from("-"), |time| time.as_nanos().to_string());
            let _ = writeln!(text, "stamp = {} {time}", stamp.size);
        }
    }
    text
}

fn parse_stamp(text: &str) -> Option<Stamp> {
    let (size, time) = text.split_once(' ')?;
    let time = time.parse().ok().map(Duration::from_nanos_u128);
    Some(Stamp {
        modified: time.and_then(|time| UNIX_EPOCH.checked_add(time)),
        size: size.parse().ok()?,
    })
}

fn parse(text: &str) -> Session {
    let mut session = Session::default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(" =") else {
            continue;
        };
        let value = value.strip_prefix(' ').unwrap_or(value);
        if name == "tab" {
            session.tabs.push(SavedTab {
                path: None,
                number: value.parse().unwrap_or(1),
                encoding: Encoding::Utf8,
                line_ending: LineEnding::CrLf,
                anchor: 0,
                head: 0,
                top_line: 0,
                language: None,
                text: None,
                stamp: None,
            });
            continue;
        }
        match (name, session.tabs.last_mut()) {
            ("clean", _) => session.clean = value == "1",
            ("active", _) => session.active = value.parse().unwrap_or(0),
            ("path", Some(tab)) => tab.path = Some(value.into()),
            ("encoding", Some(tab)) => {
                tab.encoding = Encoding::from_name(value).unwrap_or(tab.encoding);
            }
            ("line-ending", Some(tab)) => {
                tab.line_ending = LineEnding::from_name(value).unwrap_or(tab.line_ending);
            }
            ("position", Some(tab)) => {
                let mut numbers = value.split(' ').map(|n| n.parse().unwrap_or(0));
                tab.anchor = numbers.next().unwrap_or(0);
                tab.head = numbers.next().unwrap_or(0);
                tab.top_line = numbers.next().unwrap_or(0);
            }
            ("syntax", Some(tab)) => tab.language = Some(value.to_owned()),
            ("text", Some(tab)) => tab.text = Some(value.to_owned()),
            ("stamp", Some(tab)) => tab.stamp = parse_stamp(value),
            _ => {}
        }
    }
    session
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_stay_if_the_list_cannot_be_read() {
        let name = format!("rwrite-store-list-{}", std::process::id());
        let parent = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&parent);
        let store = Store::create_in(&parent).expect("temporary folder");
        let folder = store.folder().to_owned();
        store
            .writer()
            .write("1.txt", &"draft".into())
            .expect("written");
        store.leave();
        let text = folder.join("1.txt");
        assert!(orphans_in(&parent).is_empty() && text.exists(), "no list");
        fs::write(folder.join(LIST), "").expect("written");
        assert!(orphans_in(&parent).is_empty() && text.exists(), "empty");
        let list = "clean = 1\nactive = 0\ntab = 1\ntext = 1.txt\n";
        fs::write(folder.join(LIST), list).expect("written");
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = File::options();
            let locked = options.read(true).share_mode(0).open(folder.join(LIST));
            let locked = locked.expect("exists");
            assert!(orphans_in(&parent).is_empty() && text.exists(), "locked");
            drop(locked);
        }
        let orphan = orphans_in(&parent).pop().expect("readable again");
        assert_eq!(orphan.text("1.txt").expect("exists").to_string(), "draft");
        orphan.delete();
        assert_eq!(fs::read_dir(&parent).expect("exists").count(), 0);
        let _ = fs::remove_dir(&parent);
    }

    #[test]
    fn a_session_survives_the_program() {
        let parent = std::env::temp_dir().join(format!("rwrite-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&parent);
        let store = Store::create_in(&parent).expect("temporary folder");
        let tab = SavedTab {
            path: Some(r"C:\a = b.txt".into()),
            number: 1,
            encoding: Encoding::ALL[5],
            line_ending: LineEnding::Lf,
            anchor: 3,
            head: 4,
            top_line: 2,
            language: Some(String::new()),
            text: Some("1.txt".into()),
            stamp: Some(Stamp {
                modified: Some(UNIX_EPOCH + Duration::new(1_800_000_000, 123_456_700)),
                size: 12,
            }),
        };
        let unnamed = SavedTab {
            path: None,
            number: 2,
            language: None,
            text: Some("../secret.txt".into()),
            stamp: None,
            ..tab.clone()
        };
        let session = Session {
            clean: false,
            active: 1,
            tabs: vec![tab.clone(), unnamed],
        };
        assert_eq!(parse(&to_text(&session)), session);
        let late = store.writer();
        late.write("1.txt", &"old".into()).expect("written");
        let texts = [
            ("missing/2.txt".to_owned(), "x".into()),
            ("1.txt".to_owned(), "text ä\n".into()),
        ];
        assert!(store.write_all(&session, &texts).is_err());
        let text = fs::read(store.folder().join("1.txt")).expect("exists");
        assert_eq!(text, "text ä\n".as_bytes(), "the others are written");
        store.write_all(&session, &texts[1..]).expect("written");
        let result = late.write("1.txt", &"old".into());
        assert!(result.is_err(), "an old text must not replace the last one");
        assert!(orphans_in(&parent).is_empty(), "it is still in use");
        store.leave();
        let mut found = orphans_in(&parent);
        assert_eq!(found.len(), 1);
        let orphan = found.remove(0);
        assert_eq!(orphan.session.tabs[0], tab);
        assert_eq!(orphan.session.tabs[1].text, None, "outside of the folder");
        assert!(orphan.has_unsaved_text());
        assert_eq!(
            orphan.text("1.txt").expect("exists").to_string(),
            "text ä\n"
        );
        assert!(
            orphans_in(&parent).is_empty(),
            "only one program can have it"
        );
        orphan.delete();
        assert_eq!(fs::read_dir(&parent).expect("exists").count(), 0);
        let _ = fs::remove_dir(&parent);
    }
}
