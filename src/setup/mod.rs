//! Installs, updates and removes the program.
//!
//! `rwrite-<version>-windows-x64-setup.exe` is the program with the documents appended by
//! `build.py`. A program that finds such an attachment on itself is the setup, and installs
//! itself without the attachment. The installed program removes itself with `--uninstall`.
//!
//! The window runs with the rights of the user. For an installation for all users, it starts
//! itself again without a window and with the rights of an administrator.

mod window;

use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
};

use crate::{
    i18n::text,
    platform::{
        self,
        registry::{self, Root},
    },
};

const PROGRAM: &str = "rwrite.exe";
const SHORTCUT: &str = "rWrite.lnk";
/// All other files. Uninstalling removes exactly these.
const DOCUMENTS: [&str; 3] = ["README.md", "LICENSE", "THIRD-PARTY-LICENSES.txt"];

/// At the end of a setup file, behind the size of the program and of each document as 64-bit
/// numbers. `build.py` writes the same.
const MARK: &[u8; 16] = b"rWrite setup 001";
const SIZES: usize = 1 + DOCUMENTS.len();
const FOOTER: usize = SIZES * 8 + MARK.len();

/// Offered for these types of files.
const TYPES: &[&str] = &[
    "bat",
    "c",
    "cc",
    "cfg",
    "cmake",
    "cmd",
    "conf",
    "cpp",
    "cs",
    "css",
    "csv",
    "cxx",
    "diff",
    "editorconfig",
    "env",
    "gitattributes",
    "gitignore",
    "go",
    "gradle",
    "h",
    "hpp",
    "htm",
    "html",
    "inf",
    "ini",
    "java",
    "js",
    "json",
    "jsonc",
    "jsx",
    "kt",
    "less",
    "log",
    "lua",
    "markdown",
    "md",
    "mjs",
    "nfo",
    "patch",
    "php",
    "pl",
    "properties",
    "ps1",
    "psd1",
    "psm1",
    "py",
    "pyw",
    "rb",
    "reg",
    "rs",
    "scss",
    "sh",
    "sql",
    "srt",
    "svg",
    "swift",
    "tex",
    "toml",
    "ts",
    "tsv",
    "tsx",
    "txt",
    "vbs",
    "vue",
    "xaml",
    "xml",
    "yaml",
    "yml",
    "zig",
];
/// Of these, the ones that Windows runs with a double click. The program is not among the default
/// apps for them: as the default, it would only show their text. Explorer has no "Open with" in
/// their menus, only [`EDIT`].
const RUN_BY_WINDOWS: [&str; 4] = ["bat", "cmd", "reg", "vbs"];
const TYPE: &str = "rWrite.Text";
/// The entry in the menus of Explorer.
const EDIT: &str = "rWrite.Edit";

const ERROR_SHARING_VIOLATION: u16 = 32;
const ERROR_CANCELLED: u16 = 1223;

/// What failed. The number is a part of the exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Arguments = 1,
    ReadSetup,
    FindFolders,
    CheckRunning,
    WriteFiles,
    Register,
    Shortcuts,
    RemoveFiles,
    Permission,
}

impl Step {
    const ALL: [Self; 9] = [
        Self::Arguments,
        Self::ReadSetup,
        Self::FindFolders,
        Self::CheckRunning,
        Self::WriteFiles,
        Self::Register,
        Self::Shortcuts,
        Self::RemoveFiles,
        Self::Permission,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Failure {
    step: Step,
    /// The number of the error in Windows, or 0.
    code: u16,
}

impl Failure {
    fn new(step: Step, error: &io::Error) -> Self {
        // Errors of the shell have the number in their lower half.
        let code = error.raw_os_error().unwrap_or(0) as u16;
        Self { step, code }
    }

    fn exit_code(self) -> i32 {
        (self.step as i32) << 16 | i32::from(self.code)
    }

    fn from_exit_code(code: i32) -> Option<Self> {
        let step = Step::ALL.into_iter().find(|s| *s as i32 == code >> 16)?;
        Some(Self {
            step,
            code: code as u16,
        })
    }

    fn is_cancelled(self) -> bool {
        self.step == Step::Permission && self.code == ERROR_CANCELLED
    }

    fn text(self) -> String {
        let texts = text();
        match self.step {
            Step::CheckRunning if self.code == ERROR_SHARING_VIOLATION => {
                return texts.setup_running.to_owned();
            }
            Step::ReadSetup => return texts.setup_damaged.to_owned(),
            _ => {}
        }
        let step = format!("({:?})", self.step);
        if self.code == 0 {
            return step;
        }
        let error = io::Error::from_raw_os_error(self.code.into());
        format!("{error} {step}")
    }
}

/// Adds the step to an error.
trait During<T> {
    fn during(self, step: Step) -> Result<T, Failure>;
}

impl<T> During<T> for io::Result<T> {
    fn during(self, step: Step) -> Result<T, Failure> {
        self.map_err(|error| Failure::new(step, &error))
    }
}

/// The running setup file. While it is open, nobody can replace it, for example before it is
/// started with more rights.
struct SetupFile {
    file: File,
    sizes: [u64; SIZES],
}

impl SetupFile {
    /// `None` if the file is not a setup.
    fn open(path: &Path) -> Option<Self> {
        const SHARE_READ: u32 = 1;
        let mut options = File::options();
        let mut file = options.read(true).share_mode(SHARE_READ).open(path).ok()?;
        let end = file.seek(SeekFrom::End(-(FOOTER as i64))).ok()?;
        let mut footer = [0; FOOTER];
        file.read_exact(&mut footer).ok()?;
        let numbers = footer.strip_suffix(MARK)?;
        let mut sizes = [0; SIZES];
        for (size, bytes) in sizes.iter_mut().zip(numbers.as_chunks::<8>().0) {
            *size = u64::from_le_bytes(*bytes);
        }
        let total = sizes.iter().try_fold(0u64, |sum, s| sum.checked_add(*s));
        (total == Some(end)).then_some(Self { file, sizes })
    }

    /// The program and the documents.
    fn contents(&mut self) -> io::Result<Vec<Vec<u8>>> {
        self.file.rewind()?;
        let mut contents = Vec::new();
        for size in self.sizes {
            // `open` has compared the sizes with that of the file.
            let mut bytes = vec![0; size as usize];
            self.file.read_exact(&mut bytes)?;
            contents.push(bytes);
        }
        Ok(contents)
    }
}

/// Where everything goes.
#[derive(Clone, Debug)]
struct Places {
    folder: PathBuf,
    start_menu: PathBuf,
    desktop: PathBuf,
    root: Root,
    /// What comes before all keys of the registry, other than `Software\` only in tests.
    software: String,
}

impl Places {
    fn find(all_users: bool) -> Result<Self, Failure> {
        let folders = platform::install_folders(all_users);
        let folders = folders.ok_or(io::Error::from(io::ErrorKind::NotFound));
        let folders = folders.during(Step::FindFolders)?;
        Ok(Self {
            folder: folders.programs.join("rWrite"),
            start_menu: folders.start_menu,
            desktop: folders.desktop,
            root: if all_users { Root::Machine } else { Root::User },
            software: r"Software\".to_owned(),
        })
    }

    fn program(&self) -> PathBuf {
        self.folder.join(PROGRAM)
    }

    fn key(&self, name: &str) -> String {
        format!("{}{name}", self.software)
    }

    /// The entry in the list of installed apps.
    fn entry(&self) -> String {
        self.key(r"Microsoft\Windows\CurrentVersion\Uninstall\rWrite")
    }

    fn installed_version(&self) -> Option<String> {
        registry::string(self.root, &self.entry(), "DisplayVersion")
    }

    fn has_file_types(&self) -> bool {
        let key = self.key("RegisteredApplications");
        registry::string(self.root, &key, "rWrite").is_some()
    }

    fn check_not_running(&self) -> Result<(), Failure> {
        // Windows does not open a running program for writing.
        match File::options().write(true).open(self.program()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
        .during(Step::CheckRunning)
    }

    fn register(&self, size: usize) -> io::Result<()> {
        let entry = self.entry();
        let program = self.program().display().to_string();
        let all = if self.root == Root::Machine {
            " --all-users"
        } else {
            ""
        };
        let uninstall = format!("\"{program}\" --uninstall{all}");
        for (name, value) in [
            ("DisplayName", "rWrite"),
            ("DisplayVersion", env!("CARGO_PKG_VERSION")),
            ("Publisher", "aufkrawall"),
            ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY")),
            ("DisplayIcon", &program),
            ("InstallLocation", &self.folder.display().to_string()),
            ("UninstallString", &uninstall),
            ("QuietUninstallString", &format!("{uninstall} /S")),
        ] {
            registry::set_string(self.root, &entry, name, value)?;
        }
        let size = (size / 1024) as u32;
        for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", size)] {
            registry::set_number(self.root, &entry, name, value)?;
        }
        // So that "rwrite" works in the dialog of Windows+R.
        let path = self.key(r"Microsoft\Windows\CurrentVersion\App Paths\rwrite.exe");
        registry::set_string(self.root, &path, "", &program)
    }

    /// Offers the program in "Open with" and in the settings for default apps. It does not
    /// become the default by itself.
    fn register_types(&self) -> io::Result<()> {
        let program = self.program().display().to_string();
        let open = format!("\"{program}\" \"%1\"");
        let icon = format!("{program},0");
        let set = |key: &str, name: &str, value: &str| {
            registry::set_string(self.root, &self.key(key), name, value)
        };
        // Without a name of its own, Windows names each type by its ending. With one, all types
        // have the same name, also in the menu "New" of Explorer.
        registry::remove_value(self.root, &self.key(&format!(r"Classes\{TYPE}")), "")?;
        set(&format!(r"Classes\{TYPE}\DefaultIcon"), "", &icon)?;
        set(&format!(r"Classes\{TYPE}\shell\open\command"), "", &open)?;
        let application = r"Classes\Applications\rwrite.exe";
        set(application, "FriendlyAppName", "rWrite")?;
        set(&format!(r"{application}\shell\open\command"), "", &open)?;
        let capabilities = r"rWrite\Capabilities";
        set(capabilities, "ApplicationName", "rWrite")?;
        set(capabilities, "ApplicationDescription", text().description)?;
        set(capabilities, "ApplicationIcon", &icon)?;
        for name in TYPES {
            set(
                &format!(r"{application}\SupportedTypes"),
                &format!(".{name}"),
                "",
            )?;
            let default_apps = self.key(&format!(r"{capabilities}\FileAssociations"));
            let open_with = self.key(&format!(r"Classes\.{name}\OpenWithProgids"));
            let ending = format!(".{name}");
            if RUN_BY_WINDOWS.contains(name) {
                // Older versions have registered them.
                registry::remove_value(self.root, &default_apps, &ending)?;
                registry::remove_value(self.root, &open_with, TYPE)?;
            } else {
                registry::set_string(self.root, &default_apps, &ending, TYPE)?;
                registry::set_empty(self.root, &open_with, TYPE)?;
            }
        }
        let path = self.key(capabilities);
        set("RegisteredApplications", "rWrite", &path)
    }

    fn unregister_types(&self) -> io::Result<()> {
        let key = self.key("RegisteredApplications");
        registry::remove_value(self.root, &key, "rWrite")?;
        for name in TYPES {
            // Other programs have their entries in the same key.
            let key = self.key(&format!(r"Classes\.{name}\OpenWithProgids"));
            registry::remove_value(self.root, &key, TYPE)?;
        }
        for key in [
            format!(r"Classes\{TYPE}"),
            r"Classes\Applications\rwrite.exe".to_owned(),
            "rWrite".to_owned(),
        ] {
            registry::remove_key(self.root, &self.key(&key))?;
        }
        Ok(())
    }

    fn offer_types(&self, wanted: bool) -> io::Result<()> {
        if wanted {
            self.register_types()
        } else {
            self.unregister_types()
        }
    }

    fn edit_key(&self, name: &str) -> String {
        // Is there whatever the default app is.
        let class = format!(r"Classes\SystemFileAssociations\.{name}");
        self.key(&format!(r"{class}\shell\{EDIT}"))
    }

    fn has_edit_menu(&self) -> bool {
        registry::string(self.root, &self.edit_key("txt"), "").is_some()
    }

    /// The entry "Edit with rWrite" in the menus of Explorer.
    fn set_edit_menu(&self, wanted: bool) -> io::Result<()> {
        let program = self.program().display().to_string();
        for name in TYPES {
            let key = self.edit_key(name);
            if !wanted {
                registry::remove_key(self.root, &key)?;
                continue;
            }
            for (name, value) in [
                ("", text().edit_with),
                ("Icon", &format!("{program},0")),
                // A double click must not do this for types without a default app.
                ("NeverDefault", ""),
            ] {
                registry::set_string(self.root, &key, name, value)?;
            }
            let command = format!("\"{program}\" \"%1\"");
            registry::set_string(self.root, &format!(r"{key}\command"), "", &command)?;
        }
        Ok(())
    }

    fn set_desktop_shortcut(&self, wanted: bool) -> io::Result<()> {
        let path = self.desktop.join(SHORTCUT);
        if wanted {
            platform::write_shortcut(&path, &self.program(), text().description)
        } else {
            remove_if_present(&path)
        }
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Options {
    all_users: bool,
    open_with: bool,
    edit_menu: bool,
    desktop: bool,
}

impl Options {
    /// An update keeps what was chosen before.
    fn suggested(places: &Places, all_users: bool) -> Self {
        let is_update = places.installed_version().is_some();
        Self {
            all_users,
            open_with: !is_update || places.has_file_types(),
            edit_menu: !is_update || places.has_edit_menu(),
            desktop: is_update && places.desktop.join(SHORTCUT).exists(),
        }
    }
}

fn install(setup: &mut SetupFile, places: &Places, options: Options) -> Result<(), Failure> {
    let is_update = places.installed_version().is_some();
    let result = install_files(setup, places, options);
    if result.is_err() && !is_update {
        // Nothing useful is left of a first installation that has failed.
        let _ = remove(places);
    }
    result
}

fn install_files(setup: &mut SetupFile, places: &Places, options: Options) -> Result<(), Failure> {
    let contents = setup.contents().during(Step::ReadSetup)?;
    places.check_not_running()?;
    fs::create_dir_all(&places.folder).during(Step::WriteFiles)?;
    for (name, bytes) in [PROGRAM].iter().chain(&DOCUMENTS).zip(&contents) {
        // Complete before it takes the place of the old file.
        let new = places.folder.join(format!("{name}.new"));
        fs::write(&new, bytes)
            .and_then(|()| fs::rename(&new, places.folder.join(name)))
            .inspect_err(|_| drop(fs::remove_file(&new)))
            .during(Step::WriteFiles)?;
    }
    let size = contents.iter().map(Vec::len).sum();
    let register = || {
        places.register(size)?;
        places.offer_types(options.open_with)?;
        places.set_edit_menu(options.edit_menu)
    };
    register().during(Step::Register)?;
    let link = || {
        fs::create_dir_all(&places.start_menu)?;
        let path = places.start_menu.join(SHORTCUT);
        platform::write_shortcut(&path, &places.program(), text().description)?;
        places.set_desktop_shortcut(options.desktop)
    };
    link().during(Step::Shortcuts)?;
    platform::file_types_changed();
    Ok(())
}

/// Removes what [`install`] has made. Other files in the folder stay.
fn remove(places: &Places) -> Result<(), Failure> {
    let running = remove_program(places).during(Step::RemoveFiles)?;
    remove_if_present(&places.start_menu.join(SHORTCUT))
        .and_then(|()| places.set_desktop_shortcut(false))
        .during(Step::Shortcuts)?;
    for name in DOCUMENTS {
        remove_if_present(&places.folder.join(name)).during(Step::RemoveFiles)?;
    }
    let _ = fs::remove_dir(&places.folder);
    let unregister = || {
        places.unregister_types()?;
        places.set_edit_menu(false)?;
        let path = places.key(r"Microsoft\Windows\CurrentVersion\App Paths\rwrite.exe");
        registry::remove_key(places.root, &path)?;
        // Last, so that a failed attempt can be repeated.
        registry::remove_key(places.root, &places.entry())
    };
    unregister().during(Step::Register)?;
    platform::file_types_changed();
    if let Some(path) = running {
        delete_later(&path);
    }
    Ok(())
}

/// The program that uninstalls is the installed one. Windows does not delete a running program,
/// but it can get another place. Returns that place.
fn remove_program(places: &Places) -> io::Result<Option<PathBuf>> {
    let program = places.program();
    if remove_if_present(&program).is_ok() {
        return Ok(None);
    }
    let mut moved = places.folder.clone();
    moved.set_extension(format!("{}.old", std::process::id()));
    fs::rename(&program, &moved)?;
    Ok(Some(moved))
}

/// Deletes a program a few seconds after it has ended.
fn delete_later(path: &Path) {
    const NO_WINDOW: u32 = 0x0800_0000;
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let system = Path::new(&windows).join("System32");
    // Tries it several times, because nobody knows when the program ends.
    let script = format!(
        "for /l %i in (1,1,60) do @if exist \"{path}\" (del \"{path}\" 2>nul & \
         \"{ping}\" -n 2 127.0.0.1 >nul)",
        path = path.display(),
        ping = system.join("ping.exe").display(),
    );
    // If it does not work, only an unused file stays.
    let _ = std::process::Command::new(system.join("cmd.exe"))
        .current_dir(&system)
        .raw_arg(format!("/d /s /c \"{script}\""))
        .creation_flags(NO_WINDOW)
        .spawn();
}

/// Settings and texts for recovery of this user.
fn delete_settings() {
    for folder in [platform::config_folder(), platform::state_folder()] {
        if let Some(folder) = folder.filter(|folder| folder.ends_with("rWrite")) {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Arguments {
    uninstall: bool,
    file_types: bool,
    silent: bool,
    all_users: Option<bool>,
    open_with: Option<bool>,
    edit_menu: Option<bool>,
    desktop: Option<bool>,
    delete_settings: bool,
    help: bool,
}

impl Arguments {
    fn read(arguments: &[OsString]) -> Option<Self> {
        let mut result = Self::default();
        for argument in arguments {
            match argument.to_str()?.to_ascii_lowercase().as_str() {
                "--uninstall" => result.uninstall = true,
                "--file-types" => result.file_types = true,
                "/s" | "--silent" => result.silent = true,
                "--all-users" => result.all_users = Some(true),
                "--this-user" => result.all_users = Some(false),
                "--open-with" => result.open_with = Some(true),
                "--no-open-with" => result.open_with = Some(false),
                "--edit-menu" => result.edit_menu = Some(true),
                "--no-edit-menu" => result.edit_menu = Some(false),
                "--desktop" => result.desktop = Some(true),
                "--no-desktop" => result.desktop = Some(false),
                "--delete-settings" => result.delete_settings = true,
                "/?" | "-h" | "--help" => result.help = true,
                _ => return None,
            }
        }
        Some(result)
    }
}

/// Where Windows offers the program, and whether it is to do that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    OpenWith(bool),
    EditMenu(bool),
}

enum Task {
    Install(SetupFile, Options),
    Uninstall {
        all_users: bool,
    },
    /// Only changes where Windows offers the installed program.
    FileTypes {
        all_users: bool,
        change: Change,
    },
}

impl Task {
    fn all_users(&self) -> bool {
        match self {
            Self::Install(_, options) => options.all_users,
            Self::Uninstall { all_users } | Self::FileTypes { all_users, .. } => *all_users,
        }
    }

    /// Runs in the process that the user has started, and asks for more rights if needed.
    fn run(&mut self) -> Result<(), Failure> {
        let places = Places::find(self.all_users())?;
        if !self.all_users() || platform::is_administrator() {
            return match self {
                Self::Install(setup, options) => install(setup, &places, *options),
                Self::Uninstall { .. } => remove(&places),
                Self::FileTypes { change, .. } => {
                    match *change {
                        Change::OpenWith(wanted) => places.offer_types(wanted),
                        Change::EditMenu(wanted) => places.set_edit_menu(wanted),
                    }
                    .during(Step::Register)?;
                    platform::file_types_changed();
                    Ok(())
                }
            };
        }
        let arguments = self.arguments();
        let arguments: Vec<&OsStr> = arguments.iter().map(OsStr::new).collect();
        platform::run_as_administrator(&arguments).map_err(|error| {
            let failure = error.raw_os_error().and_then(Failure::from_exit_code);
            failure.unwrap_or_else(|| Failure::new(Step::Permission, &error))
        })
    }

    fn arguments(&self) -> Vec<&'static str> {
        match self {
            Self::Install(_, options) => vec![
                "/S",
                "--all-users",
                ["--no-open-with", "--open-with"][usize::from(options.open_with)],
                ["--no-edit-menu", "--edit-menu"][usize::from(options.edit_menu)],
                ["--no-desktop", "--desktop"][usize::from(options.desktop)],
            ],
            Self::Uninstall { .. } => vec!["/S", "--uninstall", "--all-users"],
            Self::FileTypes { change, .. } => vec![
                "--file-types",
                "--all-users",
                match change {
                    Change::OpenWith(true) => "--open-with",
                    Change::OpenWith(false) => "--no-open-with",
                    Change::EditMenu(true) => "--edit-menu",
                    Change::EditMenu(false) => "--no-edit-menu",
                },
            ],
        }
    }
}

/// How the running program is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Installation {
    pub all_users: bool,
    /// Whether it is offered for text files.
    pub file_types: bool,
    pub edit_menu: bool,
}

/// `None` for the portable program, which leaves no traces in the system.
pub fn installation() -> Option<Installation> {
    let running = fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    [false, true].into_iter().find_map(|all_users| {
        let places = Places::find(all_users).ok()?;
        places.installed_version()?;
        let is_running = fs::canonicalize(places.program()).ok()? == running;
        is_running.then(|| Installation {
            all_users,
            file_types: places.has_file_types(),
            edit_menu: places.has_edit_menu(),
        })
    })
}

/// Changes where Windows offers the installed program. For all users, this asks for the rights of
/// an administrator and waits. An error is a text for the user.
pub fn change_file_types(all_users: bool, change: Change) -> Result<(), String> {
    match (Task::FileTypes { all_users, change }).run() {
        Err(failure) if !failure.is_cancelled() => Err(failure.text()),
        _ => Ok(()),
    }
}

/// Runs the setup if this program is one, or if it was called to change or remove its
/// installation. Returns the exit code then, and `None` if the editor is to start.
pub fn run(arguments: &[OsString]) -> Option<i32> {
    let installed = ["--uninstall", "--file-types"];
    let is_task = |argument: &OsString| installed.iter().any(|task| argument == task);
    let changes_itself = arguments.iter().any(is_task);
    let setup = std::env::current_exe()
        .ok()
        .and_then(|path| SetupFile::open(&path));
    if !changes_itself && setup.is_none() {
        return None;
    }
    crate::app::set_language(&crate::settings::Settings::default());
    Some(match run_with(arguments, setup) {
        Ok(()) => 0,
        Err(failure) => failure.exit_code(),
    })
}

fn run_with(arguments: &[OsString], setup: Option<SetupFile>) -> Result<(), Failure> {
    let wrong = Failure {
        step: Step::Arguments,
        code: 0,
    };
    let arguments = Arguments::read(arguments).filter(|arguments| !arguments.help);
    let arguments = arguments.ok_or(wrong)?;
    // An existing installation is updated where it is.
    let is_installed = |all| Places::find(all).is_ok_and(|p| p.installed_version().is_some());
    let all_users = arguments
        .all_users
        .unwrap_or_else(|| !is_installed(false) && is_installed(true));
    if arguments.file_types {
        let change = match (arguments.open_with, arguments.edit_menu) {
            (Some(wanted), None) => Change::OpenWith(wanted),
            (None, Some(wanted)) => Change::EditMenu(wanted),
            _ => return Err(wrong),
        };
        return Task::FileTypes { all_users, change }.run();
    }
    let mut task = match setup {
        Some(setup) if !arguments.uninstall => {
            let suggested = Options::suggested(&Places::find(all_users)?, all_users);
            let options = Options {
                all_users,
                open_with: arguments.open_with.unwrap_or(suggested.open_with),
                edit_menu: arguments.edit_menu.unwrap_or(suggested.edit_menu),
                desktop: arguments.desktop.unwrap_or(suggested.desktop),
            };
            Task::Install(setup, options)
        }
        _ => Task::Uninstall { all_users },
    };
    if arguments.silent {
        task.run()?;
        if arguments.delete_settings {
            delete_settings();
        }
        return Ok(());
    }
    window::show(task);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder and a key in the registry that are removed at the end.
    struct Sandbox {
        root: PathBuf,
        key: String,
        places: Places,
    }

    impl Sandbox {
        fn new(name: &str) -> Self {
            let name = format!("rwrite-setup-{name}-{}", std::process::id());
            let root = std::env::temp_dir().join(&name);
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("Desktop")).expect("temporary folder");
            let key = format!(r"Software\{name}");
            let places = Places {
                folder: root.join("Programs").join("rWrite"),
                start_menu: root.join("Start menu"),
                desktop: root.join("Desktop"),
                root: Root::User,
                software: format!(r"{key}\"),
            };
            Self { root, key, places }
        }

        fn setup(&self, program: &[u8]) -> SetupFile {
            let mut bytes = program.to_vec();
            for name in DOCUMENTS {
                bytes.extend(name.as_bytes());
            }
            let sizes = std::iter::once(program.len()).chain(DOCUMENTS.map(str::len));
            bytes.extend(sizes.flat_map(|size| (size as u64).to_le_bytes()));
            bytes.extend(MARK);
            let path = self.root.join("setup.exe");
            fs::write(&path, bytes).expect("written");
            SetupFile::open(&path).expect("a setup")
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
            let _ = registry::remove_key(Root::User, &self.key);
        }
    }

    const EVERYTHING: Options = Options {
        all_users: false,
        open_with: true,
        edit_menu: true,
        desktop: true,
    };

    #[test]
    fn installs_updates_and_removes_without_leftovers() {
        let sandbox = Sandbox::new("cycle");
        let places = &sandbox.places;
        let first = Options::suggested(places, false);
        assert!(first.open_with && first.edit_menu && !first.desktop);
        install(&mut sandbox.setup(b"old program"), places, EVERYTHING).expect("installed");
        assert_eq!(fs::read(places.program()).expect("exists"), b"old program");
        for name in DOCUMENTS {
            let text = fs::read_to_string(places.folder.join(name)).expect("exists");
            assert_eq!(text, name);
        }
        let version = places.installed_version();
        assert_eq!(version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert!(places.start_menu.join(SHORTCUT).exists());
        assert!(places.desktop.join(SHORTCUT).exists());
        let command = places.key(&format!(r"Classes\{TYPE}\shell\open\command"));
        let command = registry::string(Root::User, &command, "").expect("registered");
        assert_eq!(
            command,
            format!("\"{}\" \"%1\"", places.program().display())
        );

        // Named by Windows, so that types can be told apart.
        let class = places.key(&format!(r"Classes\{TYPE}"));
        assert_eq!(registry::string(Root::User, &class, ""), None);
        registry::set_string(Root::User, &class, "", "Old name").expect("written");

        // The user has removed one shortcut. An update must not bring it back.
        fs::remove_file(places.desktop.join(SHORTCUT)).expect("exists");
        let update = Options::suggested(places, false);
        assert!(update.open_with && update.edit_menu && !update.desktop);
        install(&mut sandbox.setup(b"new"), places, update).expect("updated");
        assert_eq!(fs::read(places.program()).expect("exists"), b"new");
        assert_eq!(registry::string(Root::User, &class, ""), None);
        assert_eq!(fs::read_dir(&places.folder).expect("exists").count(), SIZES);

        // Another program is registered for the same type.
        let shared = places.key(r"Classes\.txt\OpenWithProgids");
        registry::set_empty(Root::User, &shared, "Other").expect("written");
        remove(places).expect("removed");
        assert!(!places.folder.exists());
        assert!(!places.start_menu.join(SHORTCUT).exists());
        assert_eq!(places.installed_version(), None);
        assert!(!places.has_file_types() && !places.has_edit_menu());
        assert!(registry::bytes(Root::User, &shared, TYPE).is_none());
        assert!(registry::bytes(Root::User, &shared, "Other").is_some());
        remove(places).expect("nothing to remove is no error");
    }

    #[test]
    fn programs_of_windows_are_not_taken_over() {
        let sandbox = Sandbox::new("types");
        let places = &sandbox.places;
        let offered = |name: &str| {
            let default_apps = places.key(r"rWrite\Capabilities\FileAssociations");
            let open_with = places.key(&format!(r"Classes\.{name}\OpenWithProgids"));
            let supported = places.key(r"Classes\Applications\rwrite.exe\SupportedTypes");
            let ending = format!(".{name}");
            [
                registry::bytes(Root::User, &default_apps, &ending).is_some(),
                registry::bytes(Root::User, &open_with, TYPE).is_some(),
                registry::bytes(Root::User, &supported, &ending).is_some(),
            ]
        };
        // As an older version has left it.
        let old = places.key(r"Classes\.bat\OpenWithProgids");
        registry::set_empty(Root::User, &old, TYPE).expect("written");
        let old = places.key(r"rWrite\Capabilities\FileAssociations");
        registry::set_string(Root::User, &old, ".bat", TYPE).expect("written");

        places.offer_types(true).expect("registered");
        assert!(places.has_file_types());
        assert_eq!(offered("txt"), [true; 3]);
        for name in RUN_BY_WINDOWS {
            assert!(TYPES.contains(&name));
            assert_eq!(offered(name), [false, false, true], "{name}");
            // What a double click does stays with Windows.
            let class = places.key(&format!(r"Classes\.{name}"));
            assert_eq!(registry::string(Root::User, &class, ""), None);
        }
        places.offer_types(false).expect("removed");
        assert!(!places.has_file_types());
        assert_eq!(offered("txt"), [false; 3]);
        assert_eq!(offered("bat"), [false; 3]);
    }

    #[test]
    fn the_menu_of_explorer_has_an_entry_on_request() {
        let sandbox = Sandbox::new("edit");
        let places = &sandbox.places;
        let key = places.edit_key("bat");
        places.set_edit_menu(true).expect("registered");
        assert!(places.has_edit_menu());
        let value = |key: &str, name: &str| registry::string(Root::User, key, name);
        assert_eq!(value(&key, "").as_deref(), Some(text().edit_with));
        assert!(value(&key, "NeverDefault").is_some());
        let command = format!("\"{}\" \"%1\"", places.program().display());
        assert_eq!(value(&format!(r"{key}\command"), ""), Some(command));

        // Other programs have their entries beside it.
        let other = places.key(r"Classes\SystemFileAssociations\.bat\shell\other");
        registry::set_string(Root::User, &other, "", "Other").expect("written");
        let update = Options {
            edit_menu: false,
            ..EVERYTHING
        };
        install(&mut sandbox.setup(b"program"), places, update).expect("installed");
        assert!(!places.has_edit_menu() && value(&key, "").is_none());
        assert!(value(&other, "").is_some());
        // An update does not bring it back.
        assert!(!Options::suggested(places, false).edit_menu);
    }

    #[test]
    fn files_of_the_user_stay() {
        let sandbox = Sandbox::new("own-files");
        let places = &sandbox.places;
        install(&mut sandbox.setup(b"program"), places, EVERYTHING).expect("installed");
        let own = places.folder.join("notes.txt");
        fs::write(&own, "mine").expect("written");
        remove(places).expect("removed");
        let left: Vec<PathBuf> = fs::read_dir(&places.folder)
            .expect("exists")
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(left, [own]);
    }

    /// With a real program that runs: a copy of a small one from Windows.
    #[test]
    fn a_running_program_is_not_replaced_but_can_be_removed() {
        let sandbox = Sandbox::new("running");
        let places = &sandbox.places;
        let windows = std::env::var("SystemRoot").expect("set");
        let program = Path::new(&windows).join(r"System32\sort.exe");
        let program = fs::read(program).expect("part of Windows");
        install(&mut sandbox.setup(&program), places, EVERYTHING).expect("installed");
        let mut running = std::process::Command::new(places.program())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("started");
        let update = install(&mut sandbox.setup(b"new"), places, EVERYTHING);
        let unchanged = fs::read(places.program()).expect("exists") == program;
        let removed = remove(places);
        drop(running.stdin.take()); // it waits for the end of its input
        running.wait().expect("ends");
        let failure = update.expect_err("it runs");
        assert_eq!(failure.text(), text().setup_running);
        assert!(unchanged);
        assert_eq!(removed, Ok(()));
        assert!(!places.folder.exists());
        // The moved program disappears by itself.
        let parent = places.folder.parent().expect("has one");
        let is_empty = || fs::read_dir(parent).expect("exists").count() == 0;
        for _ in 0..80 {
            if is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(is_empty());
    }

    #[test]
    fn a_failed_first_installation_leaves_nothing() {
        let sandbox = Sandbox::new("failed");
        let places = &sandbox.places;
        // A file where the folder for the shortcut should be.
        fs::write(&places.start_menu, "").expect("written");
        let result = install(&mut sandbox.setup(b"program"), places, EVERYTHING);
        assert_eq!(result.expect_err("impossible").step, Step::Shortcuts);
        fs::remove_file(&places.start_menu).expect("exists");
        remove(places).expect("removed");
        assert!(!places.folder.exists());
        assert_eq!(places.installed_version(), None);
    }

    #[test]
    fn only_complete_setup_files_are_accepted() {
        let sandbox = Sandbox::new("format");
        drop(sandbox.setup(b"program"));
        let path = sandbox.root.join("setup.exe");
        let good = fs::read(&path).expect("exists");
        let mut longer = good.clone();
        longer.insert(0, 0);
        let mut overflow = good.clone();
        let at = good.len() - FOOTER;
        overflow[at..at + 8].fill(0xFF);
        let shorter = &good[..good.len() - 1];
        for bad in [&longer[..], &overflow, &good[1..], shorter, b"", b"MZ"] {
            fs::write(&path, bad).expect("written");
            assert!(SetupFile::open(&path).is_none());
        }
    }

    #[test]
    fn arguments_and_exit_codes() {
        let read = |list: &[&str]| {
            let list: Vec<OsString> = list.iter().map(OsString::from).collect();
            Arguments::read(&list)
        };
        assert_eq!(read(&[]), Some(Arguments::default()));
        assert_eq!(read(&["/S", "--nonsense"]), None);
        let found = read(&["/s", "--all-users", "--no-open-with"]).expect("valid");
        assert!(found.silent && found.all_users == Some(true));
        assert_eq!((found.open_with, found.desktop), (Some(false), None));
        for wanted in [false, true] {
            for (change, expected) in [
                (Change::OpenWith(wanted), (Some(wanted), None)),
                (Change::EditMenu(wanted), (None, Some(wanted))),
            ] {
                let all_users = true;
                let task = Task::FileTypes { all_users, change };
                let found = read(&task.arguments()).expect("valid");
                assert!(found.file_types && found.all_users == Some(true));
                assert_eq!((found.open_with, found.edit_menu), expected);
            }
        }
        for step in Step::ALL {
            let failure = Failure { step, code: 1223 };
            assert_eq!(Failure::from_exit_code(failure.exit_code()), Some(failure));
        }
        // An error of Windows is not one of the setup.
        assert_eq!(Failure::from_exit_code(0x8007_04C7_u32 as i32), None);
        let cancelled = io::Error::from_raw_os_error(0x8007_04C7_u32 as i32);
        assert!(Failure::new(Step::Permission, &cancelled).is_cancelled());
    }
}
