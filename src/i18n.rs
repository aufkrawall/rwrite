//! The texts of the user interface in English and German.
//!
//! In menus, `&` stands before the letter that opens an entry together with Alt.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::actions::Action;

macro_rules! texts {
    ($($name:ident: $english:literal | $german:literal;)*) => {
        pub struct Texts { $(pub $name: &'static str),* }
        static ENGLISH: Texts = Texts { $($name: $english),* };
        static GERMAN: Texts = Texts { $($name: $german),* };
    };
}

texts! {
    file: "&File" | "&Datei";
    edit: "&Edit" | "&Bearbeiten";
    view: "&View" | "&Ansicht";
    tools: "&Tools" | "E&xtras";
    help: "&Help" | "&Hilfe";
    recent: "Open &recent" | "&Zuletzt geöffnet";
    no_recent: "No recent files" | "Keine zuletzt geöffneten Dateien";
    clear_recent: "&Clear list" | "Liste &leeren";
    open_with: "Open with &encoding" | "Mit &Codierung öffnen";
    lines: "L&ines" | "Ze&ilen";
    selection: "Se&lection" | "A&uswahl";
    bookmarks: "Book&marks" | "Lesezei&chen";
    folding: "&Folding" | "&Einklappen";
    letter_case: "Upper and lower ca&se" | "Groß- und Kleinschrei&bung";
    zoom: "&Zoom" | "&Zoom";
    language: "&Syntax" | "&Syntax";
    plain_text: "Plain text" | "Nur Text";
    encoding: "&Encoding" | "&Codierung";
    line_endings: "Line en&dings" | "Zeilen&enden";
    indentation: "&Indentation" | "Einrück&ung";
    reset: "Reset" | "Zurücksetzen";
    all_files: "All files" | "Alle Dateien";
    automatic: "Automatic" | "Automatisch";
    read_as: "Read the file again as" | "Datei neu lesen als";
    check_now_menu: "Check for &updates" | "Nach &Updates suchen";
    project_page_menu: "&Project page" | "&Projektseite";
    no_suggestions: "No suggestions" | "Keine Vorschläge";
    add_word: "Add to dictionary" | "Zum Wörterbuch hinzufügen";
    save_first: "Save your changes first" | "Speichern Sie zuerst Ihre Änderungen";
    save_elsewhere: "Save as…" | "Speichern unter …";
    open_elsewhere: "{} is open in another tab." | "{} ist in einem anderen Tab geöffnet.";
    reload_loses: "Your unsaved changes are replaced with the file on the disk. You can undo this." | "Ihre nicht gespeicherten Änderungen werden durch die Datei auf dem Datenträger ersetzt. Das lässt sich rückgängig machen.";
    spell_languages: "Languages of the spell checking" | "Sprachen der Rechtschreibprüfung";

    untitled: "Untitled" | "Unbenannt";
    line_column: "Ln {}, Col {}" | "Z. {}, Sp. {}";
    selected: "{} selected" | "{} ausgewählt";
    cursors: "{} cursors" | "{} Cursor";
    overwrite: "OVR" | "ÜB";
    read_only: "Read-only" | "Schreibgeschützt";
    spaces: "Spaces: {}" | "Leerzeichen: {}";
    tabs: "Tabs: {}" | "Tabulatoren: {}";
    use_spaces: "Indent with spaces" | "Mit Leerzeichen einrücken";
    use_tabs: "Indent with tabs" | "Mit Tabulatoren einrücken";
    width: "Width {}" | "Breite {}";
    loading: "Loading… {} %" | "Wird geladen … {} %";
    saving: "Saving…" | "Wird gespeichert …";
    saved: "Saved" | "Gespeichert";

    find: "Find" | "Suchen";
    replace_with: "Replace with" | "Ersetzen durch";
    match_case: "Match case" | "Groß-/Kleinschreibung beachten";
    whole_words: "Whole words" | "Nur ganze Wörter";
    wildcards: "Wildcards: * for any text, ? for one character" | "Platzhalter: * für beliebigen Text, ? für ein Zeichen";
    regex: "Regular expression" | "Regulärer Ausdruck";
    in_selection: "Only in selection" | "Nur in der Auswahl";
    replace: "Replace" | "Ersetzen";
    replace_all: "Replace all" | "Alle ersetzen";
    select_all_found: "Select all matches" | "Alle Treffer auswählen";
    no_comments: "This type of file has no comments" | "Dieser Dateityp kennt keine Kommentare";
    no_results: "No results" | "Keine Treffer";
    of_results: "{} of {}" | "{} von {}";
    results: "{} results" | "{} Treffer";
    replaced: "{} replaced" | "{} ersetzt";
    search_wrapped: "Continued from the other end" | "Am anderen Ende fortgesetzt";
    too_complex: "The expression is too complex" | "Der Ausdruck ist zu aufwendig";
    previous: "Previous match" | "Vorheriger Treffer";
    next: "Next match" | "Nächster Treffer";
    close: "Close" | "Schließen";
    unclosed_group: "A parenthesis is not closed" | "Eine Klammer ist nicht geschlossen";
    unopened_group: "A parenthesis was not opened" | "Eine Klammer wurde nicht geöffnet";
    unclosed_class: "A square bracket is not closed" | "Eine eckige Klammer ist nicht geschlossen";
    nothing_to_repeat: "There is nothing to repeat before *, + or ?" | "Vor *, + oder ? steht nichts zum Wiederholen";
    bad_repetition: "The numbers in { } are in the wrong order" | "Die Zahlen in { } sind vertauscht";
    bad_escape: "Unknown character after \\" | "Unbekanntes Zeichen nach \\";
    bad_range: "A range in [ ] is in the wrong order" | "Ein Bereich in [ ] ist vertauscht";
    unknown_group: "A group with this number does not exist" | "Eine Gruppe mit dieser Nummer gibt es nicht";
    pattern_too_large: "The expression is too long" | "Der Ausdruck ist zu lang";

    go_to_line: "Go to line" | "Gehe zu Zeile";
    go: "Go" | "Los";
    line_hint: "Line, or line:column (1 to {})" | "Zeile oder Zeile:Spalte (1 bis {})";

    save_changes: "Save changes?" | "Änderungen speichern?";
    save_question: "Do you want to save the changes to {}?" | "Möchten Sie die Änderungen an {} speichern?";
    save_question_many: "{} files have unsaved changes:" | "{} Dateien haben nicht gespeicherte Änderungen:";
    save: "Save" | "Speichern";
    save_all: "Save all" | "Alle speichern";
    do_not_save: "Don't save" | "Nicht speichern";
    cancel: "Cancel" | "Abbrechen";
    ok: "OK" | "OK";
    more: "and {} more" | "und {} weitere";

    cannot_open: "{} could not be opened." | "{} konnte nicht geöffnet werden.";
    cannot_save: "{} could not be saved." | "{} konnte nicht gespeichert werden.";
    not_found_create: "{} does not exist yet. It is created when you save." | "{} existiert noch nicht. Die Datei wird beim Speichern angelegt.";
    changed_on_disk: "Another program has changed this file." | "Ein anderes Programm hat diese Datei geändert.";
    deleted_on_disk: "This file has been deleted or moved." | "Diese Datei wurde gelöscht oder verschoben.";
    old_content: "The previous content is in {}." | "Der bisherige Inhalt ist in {}.";
    not_kept: "Unsaved text could not be kept for the next start." | "Nicht gespeicherter Text konnte nicht für den nächsten Start aufbewahrt werden.";
    reload: "Reload" | "Neu laden";
    keep_mine: "Keep my version" | "Meine Version behalten";
    changed_while_editing: "The file has changed since it was opened. Saving overwrites the changes of the other program." | "Die Datei wurde seit dem Öffnen geändert. Beim Speichern werden die Änderungen des anderen Programms überschrieben.";
    overwrite_file: "Overwrite" | "Überschreiben";
    mixed_endings: "The file has different line endings. Saving changes all of them to {}." | "Die Datei hat unterschiedliche Zeilenenden. Beim Speichern werden alle zu {}.";
    lossy: "Some bytes are not valid in {}. Saving would lose them." | "Einige Bytes sind in {} ungültig. Beim Speichern gingen sie verloren.";
    binary: "This does not look like a text file." | "Das scheint keine Textdatei zu sein.";
    unsupported_characters: "{} does not have the character “{}” in line {}." | "{} enthält das Zeichen „{}“ in Zeile {} nicht.";
    save_as_utf8: "Save as UTF-8" | "Als UTF-8 speichern";
    save_anyway: "Save with ?" | "Mit ? speichern";
    needs_admin: "You don't have permission to change this file." | "Sie haben keine Berechtigung, diese Datei zu ändern.";
    save_as_admin: "Save as administrator" | "Als Administrator speichern";
    recovered: "rWrite was not closed properly. Unsaved text from the last time is available." | "rWrite wurde nicht richtig beendet. Es gibt nicht gespeicherten Text vom letzten Mal.";
    restore: "Restore" | "Wiederherstellen";
    discard: "Discard" | "Verwerfen";
    update_available: "Version {} is available." | "Version {} ist verfügbar.";
    show_release: "Show" | "Anzeigen";
    make_editable: "Edit anyway" | "Trotzdem bearbeiten";

    statistics: "Statistics" | "Statistik";
    whole_text: "Text" | "Text";
    selection_column: "Selection" | "Auswahl";
    count_lines: "Lines" | "Zeilen";
    count_words: "Words" | "Wörter";
    count_characters: "Characters" | "Zeichen";
    count_no_spaces: "Without spaces" | "Ohne Leerzeichen";
    count_bytes: "Bytes in UTF-8" | "Bytes in UTF-8";

    about: "About rWrite" | "Über rWrite";
    version: "Version {}" | "Version {}";
    description: "A small, fast text and code editor." | "Ein kleiner, schneller Text- und Code-Editor.";
    license: "MIT License. Copyright (c) 2026 aufkrawall" | "MIT-Lizenz. Copyright (c) 2026 aufkrawall";
    project_page: "Project page" | "Projektseite";
    up_to_date: "rWrite is up to date." | "rWrite ist aktuell.";
    checking: "Checking for updates…" | "Suche nach Updates …";
    check_failed: "The update check did not work." | "Die Suche nach Updates hat nicht funktioniert.";
    check_now: "Check for updates" | "Nach Updates suchen";

    back: "Back" | "Zurück";
    appearance: "Appearance" | "Darstellung";
    text_area: "Text area" | "Textbereich";
    editing: "Editing" | "Bearbeitung";
    files: "Files" | "Dateien";
    application: "Application" | "Programm";
    shortcuts: "Shortcuts" | "Tastenkürzel";
    app_theme: "App theme" | "App-Design";
    theme_system: "Use system setting" | "Systemeinstellung verwenden";
    theme_light: "Light" | "Hell";
    theme_dark: "Dark" | "Dunkel";
    colors: "Colors" | "Farben";
    colors_hint: "Colors of the text and its background" | "Farben des Textes und seines Hintergrunds";
    brightness: "Brightness of the background" | "Helligkeit des Hintergrunds";
    brightness_hint: "In percent, from 0 to 200. The text keeps its contrast" | "In Prozent, von 0 bis 200. Der Text behält seinen Kontrast";
    contrast: "Contrast of the text" | "Kontrast des Textes";
    contrast_hint: "In percent, from 50 to 200" | "In Prozent, von 50 bis 200";
    mica: "Mica" | "Mica";
    mica_hint: "The wallpaper shines through the bars at the top. Needs the transparency effects of Windows 11" | "Der Desktophintergrund scheint durch die oberen Leisten. Benötigt die Transparenzeffekte von Windows 11";
    window_style: "Window style" | "Fensterstil";
    window_style_hint: "Where tabs and buttons are" | "Wo Tabs und Schaltflächen sind";
    style_classic: "Classic: title bar, menu and toolbar" | "Klassisch: Titelleiste, Menü und Symbolleiste";
    style_compact: "Compact: tabs in the title bar" | "Kompakt: Tabs in der Titelleiste";
    show_toolbar: "Toolbar" | "Symbolleiste";
    show_toolbar_hint: "Right-click it to choose its buttons" | "Mit einem Rechtsklick darauf lassen sich ihre Schaltflächen wählen";
    toolbar_size: "Size of the symbols in the toolbar" | "Größe der Symbole in der Symbolleiste";
    toolbar_size_hint: "In percent, from 50 to 200" | "In Prozent, von 50 bis 200";
    show_status_bar: "Status bar" | "Statusleiste";
    always_show_tabs: "Show tabs for a single file" | "Tabs auch bei nur einer Datei anzeigen";
    ui_language: "Language" | "Sprache";
    font: "Font" | "Schriftart";
    font_size: "Size" | "Größe";
    line_spacing: "Line spacing" | "Zeilenabstand";
    word_wrap: "Word wrap" | "Zeilenumbruch";
    line_numbers: "Line numbers" | "Zeilennummern";
    whitespace: "Show spaces and tabs" | "Leerzeichen und Tabulatoren anzeigen";
    guides: "Indentation guides" | "Einrückungslinien";
    current_line: "Highlight the current line" | "Aktuelle Zeile hervorheben";
    occurrences: "Highlight other occurrences of the selected word" | "Andere Vorkommen des ausgewählten Wortes hervorheben";
    fold_marks: "Arrows for folding" | "Pfeile zum Einklappen";
    change_marks: "Mark changed lines" | "Geänderte Zeilen markieren";
    minimap: "Preview of the text in the scroll bar" | "Vorschau des Textes in der Bildlaufleiste";
    minimap_hint: "Not in narrow windows" | "Nicht in schmalen Fenstern";
    past_end: "Scroll past the end" | "Über das Ende hinaus scrollen";
    smooth: "Smooth scrolling" | "Weiches Scrollen";
    ruler: "Line at column" | "Linie bei Spalte";
    ruler_hint: "0 turns it off" | "0 schaltet sie aus";
    tab_width: "Width of a tab" | "Breite eines Tabulators";
    indent_width: "Width of an indentation" | "Breite einer Einrückung";
    indent_tabs: "Indent with tabs" | "Mit Tabulatoren einrücken";
    detect_indent: "Adopt the indentation of the file" | "Einrückung der Datei übernehmen";
    detect_indent_hint: "Also reads .editorconfig files" | "Liest auch .editorconfig-Dateien";
    auto_indent: "Indent new lines automatically" | "Neue Zeilen automatisch einrücken";
    auto_close: "Close brackets and quotes automatically" | "Klammern und Anführungszeichen automatisch schließen";
    spell_check: "Spell checking" | "Rechtschreibprüfung";
    spell_check_hint: "Uses the languages that are installed in Windows" | "Verwendet die in Windows installierten Sprachen";
    trim: "Remove trailing spaces when saving" | "Leerzeichen am Zeilenende beim Speichern entfernen";
    final_break: "End files with a line break" | "Dateien mit einem Zeilenumbruch beenden";
    new_encoding: "Encoding of new files" | "Codierung neuer Dateien";
    new_endings: "Line endings of new files" | "Zeilenenden neuer Dateien";
    restore_session: "Reopen files at the start" | "Dateien beim Start wieder öffnen";
    restore_session_hint: "Unsaved text is kept as well, without asking when closing" | "Auch nicht gespeicherter Text bleibt erhalten, ohne Frage beim Schließen";
    one_window: "Open files in the existing window" | "Dateien im vorhandenen Fenster öffnen";
    new_tabs: "Open new tabs" | "Neue Tabs öffnen";
    new_tabs_next: "Next to the current tab" | "Neben dem aktuellen Tab";
    new_tabs_end: "At the end of the tab bar" | "Am Ende der Tableiste";
    background: "Keep ready in the background" | "Im Hintergrund bereithalten";
    background_hint: "Opens even faster, for a few MB of memory" | "Öffnet noch schneller, für ein paar MB Arbeitsspeicher";
    updates: "Check for updates at the start" | "Beim Start nach Updates suchen";
    updates_hint: "Asks GitHub for the latest version and downloads nothing" | "Fragt GitHub nach der neuesten Version und lädt nichts herunter";
    settings_file: "Settings file" | "Einstellungsdatei";
    show_in_folder: "Show in folder" | "Im Ordner anzeigen";
    press_keys: "Press keys, Esc to cancel" | "Tasten drücken, Esc zum Abbrechen";
    no_shortcut: "None" | "Keines";
    change: "Change" | "Ändern";
    remove: "Remove" | "Entfernen";
    default_value: "Default" | "Standard";

    setup_title: "rWrite Setup" | "rWrite-Setup";
    setup_install: "Install" | "Installieren";
    setup_update: "Update" | "Aktualisieren";
    setup_welcome: "Install rWrite {}" | "rWrite {} installieren";
    setup_welcome_update: "Update rWrite {} to {}" | "rWrite {} auf {} aktualisieren";
    setup_for_me: "Only for me" | "Nur für mich";
    setup_for_me_hint: "Needs no administrator rights" | "Benötigt keine Administratorrechte";
    setup_for_all: "For all users" | "Für alle Benutzer";
    setup_for_all_hint: "Needs administrator rights" | "Benötigt Administratorrechte";
    setup_open_with: "Offer rWrite for text files in “Open with” and “Default apps”" | "rWrite bei Textdateien unter „Öffnen mit“ und „Standard-Apps“ anbieten";
    setup_edit_menu: "“Edit with rWrite” in the context menu of Explorer" | "„Mit rWrite bearbeiten“ im Kontextmenü des Explorers";
    setup_desktop: "Shortcut on the desktop" | "Verknüpfung auf dem Desktop";
    setup_working: "Installing…" | "Wird installiert …";
    setup_done: "rWrite is installed." | "rWrite ist installiert.";
    setup_start: "Start rWrite" | "rWrite starten";
    preview: "Preview" | "Vorschau";
    preview_too_large: "The text is too long for the preview" | "Der Text ist zu lang für die Vorschau";
    link_leads_nowhere: "This link leads to no file" | "Dieser Link führt zu keiner Datei";
    file_types: "Offer rWrite for text files" | "rWrite für Textdateien anbieten";
    file_types_hint: "In “Open with” and “Default apps” of Windows" | "In „Öffnen mit“ und „Standard-Apps“ von Windows";
    file_types_hint_all: "In “Open with” and “Default apps” of Windows, for all users. Needs administrator rights" | "In „Öffnen mit“ und „Standard-Apps“ von Windows, für alle Benutzer. Benötigt Administratorrechte";
    edit_menu: "“Edit with rWrite” in Explorer" | "„Mit rWrite bearbeiten“ im Explorer";
    edit_menu_hint: "In the context menu of text files, on Windows 11 under “Show more options”" | "Im Kontextmenü von Textdateien, bei Windows 11 unter „Weitere Optionen anzeigen“";
    edit_menu_hint_all: "In the context menu of text files, on Windows 11 under “Show more options”. For all users, needs administrator rights" | "Im Kontextmenü von Textdateien, bei Windows 11 unter „Weitere Optionen anzeigen“. Für alle Benutzer, benötigt Administratorrechte";
    edit_with: "Edit with rWrite" | "Mit rWrite bearbeiten";
    default_apps: "Default apps" | "Standard-Apps";
    default_apps_hint: "Which files open in rWrite with a double click is chosen in Windows" | "Welche Dateien ein Doppelklick in rWrite öffnet, wird in Windows ausgewählt";
    choose: "Choose" | "Auswählen";
    setup_default_apps: "Choose default apps" | "Standard-Apps auswählen";
    setup_remove_title: "Uninstall rWrite" | "rWrite deinstallieren";
    setup_remove_question: "Do you want to remove rWrite from this PC?" | "Möchten Sie rWrite von diesem PC entfernen?";
    setup_remove_settings: "Also delete my settings and recovery files" | "Auch meine Einstellungen und Wiederherstellungsdateien löschen";
    setup_remove: "Uninstall" | "Deinstallieren";
    setup_removed: "rWrite has been removed." | "rWrite wurde entfernt.";
    setup_failed: "The setup did not finish." | "Das Setup wurde nicht abgeschlossen.";
    setup_running: "rWrite is still running. Close it and try again." | "rWrite läuft noch. Beenden Sie es und versuchen Sie es erneut.";
    setup_retry: "Try again" | "Erneut versuchen";
    setup_damaged: "The setup file is damaged. Download it again." | "Die Setup-Datei ist beschädigt. Laden Sie sie erneut herunter.";
    setup_folder: "Folder" | "Ordner";
}

#[cfg(not(test))]
static IS_GERMAN: AtomicBool = AtomicBool::new(false);

// Tests run at the same time on threads of one process, and some change the language.
#[cfg(test)]
thread_local! {
    static IS_GERMAN: AtomicBool = const { AtomicBool::new(false) };
}

pub fn set_german(german: bool) {
    #[cfg(not(test))]
    IS_GERMAN.store(german, Ordering::Relaxed);
    #[cfg(test)]
    IS_GERMAN.with(|is_german| is_german.store(german, Ordering::Relaxed));
}

pub fn is_german() -> bool {
    #[cfg(not(test))]
    return IS_GERMAN.load(Ordering::Relaxed);
    #[cfg(test)]
    IS_GERMAN.with(|is_german| is_german.load(Ordering::Relaxed))
}

pub fn text() -> &'static Texts {
    if is_german() { &GERMAN } else { &ENGLISH }
}

/// Puts values into the `{}` of a text.
pub fn fill(text: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut parts = text.split("{}");
    let mut result = parts.next().unwrap_or_default().to_owned();
    for (index, part) in parts.enumerate() {
        if let Some(value) = values.get(index) {
            result.push_str(&value.to_string());
        }
        result.push_str(part);
    }
    result
}

/// The name of an action as an entry of a menu.
pub fn action(action: Action) -> &'static str {
    use Action::*;
    let (english, german) = match action {
        New => ("&New", "&Neu"),
        NewWindow => ("New &window", "N&eues Fenster"),
        Open => ("&Open…", "Ö&ffnen …"),
        Save => ("&Save", "&Speichern"),
        SaveAs => ("Save &as…", "Speichern &unter …"),
        SaveAll => ("Save a&ll", "A&lle speichern"),
        Reload => ("Reloa&d", "Neu la&den"),
        Print => ("&Print…", "Druc&ken …"),
        CopyPath => ("Cop&y path", "&Pfad kopieren"),
        ShowInFolder => ("Show in &folder", "Im &Ordner anzeigen"),
        CloseTab => ("&Close", "Schl&ießen"),
        CloseOthers => ("Close ot&hers", "&Andere schließen"),
        ReopenTab => ("Reopen closed &tab", "Geschlossenen &Tab wieder öffnen"),
        Quit => ("&Quit", "&Beenden"),
        Undo => ("&Undo", "&Rückgängig"),
        Redo => ("&Redo", "&Wiederholen"),
        Cut => ("Cu&t", "&Ausschneiden"),
        Copy => ("&Copy", "&Kopieren"),
        Paste => ("&Paste", "&Einfügen"),
        PasteMarkdown => ("Paste as &Markdown", "Als &Markdown einfügen"),
        SelectAll => ("Select &all", "Alle&s auswählen"),
        Find => ("&Find…", "Suc&hen …"),
        Replace => ("R&eplace…", "Erset&zen …"),
        FindNext => ("Find &next", "Wei&tersuchen"),
        FindPrevious => ("Find pre&vious", "&Vorheriges suchen"),
        GoToLine => ("&Go to line…", "&Gehe zu Zeile …"),
        AddNextOccurrence => ("Add &next occurrence", "&Nächstes Vorkommen hinzufügen"),
        SelectOccurrences => ("Select all &occurrences", "Alle &Vorkommen auswählen"),
        AddCaretAbove => ("Add cursor &above", "Cursor &darüber hinzufügen"),
        AddCaretBelow => ("Add cursor &below", "Cursor dar&unter hinzufügen"),
        SelectLine => ("Select &line", "&Zeile auswählen"),
        DuplicateLines => ("&Duplicate", "&Duplizieren"),
        DeleteLines => ("D&elete", "&Löschen"),
        MoveLinesUp => ("Move &up", "Nach &oben"),
        MoveLinesDown => ("Move do&wn", "Nach &unten"),
        JoinLines => ("&Join", "&Verbinden"),
        Indent => ("&Indent", "&Einrücken"),
        Outdent => ("&Outdent", "&Ausrücken"),
        ToggleComment => ("Toggle &comment", "&Kommentar ein/aus"),
        SortLines => ("&Sort", "&Sortieren"),
        SortLinesDescending => ("Sort des&cending", "A&bsteigend sortieren"),
        RemoveDuplicateLines => ("&Remove duplicates", "Do&ppelte entfernen"),
        RemoveEmptyLines => ("Re&move empty lines", "Leere Zeilen entfer&nen"),
        TrimTrailing => (
            "Remove &trailing spaces",
            "Leer&zeichen am Zeilenende entfernen",
        ),
        Uppercase => ("&UPPERCASE", "&GROSSBUCHSTABEN"),
        Lowercase => ("&lowercase", "&kleinbuchstaben"),
        Capitalize => ("&Capitalize Words", "&Wortanfänge groß"),
        TabsToSpaces => (
            "Convert tabs to s&paces",
            "Tabulatoren in &Leerzeichen umwandeln",
        ),
        SpacesToTabs => (
            "Convert spaces to &tabs",
            "Leerzeichen in &Tabulatoren umwandeln",
        ),
        InsertDateTime => ("Insert &date and time", "&Datum und Uhrzeit einfügen"),
        CompleteWord => ("Complete &word", "Wort vervo&llständigen"),
        GoToBracket => ("Go to matching brac&ket", "Zur zugehörigen &Klammer"),
        ToggleBookmark => ("&Toggle bookmark", "Lesezeichen &ein/aus"),
        NextBookmark => ("&Next bookmark", "&Nächstes Lesezeichen"),
        PreviousBookmark => ("&Previous bookmark", "&Vorheriges Lesezeichen"),
        ClearBookmarks => ("&Clear bookmarks", "Alle &löschen"),
        ToggleFold => ("&Toggle block", "&Block ein-/ausklappen"),
        FoldAll => ("&Fold all", "Alle &einklappen"),
        UnfoldAll => ("&Unfold all", "Alle &ausklappen"),
        ToggleWrap => ("&Word wrap", "Zeilen&umbruch"),
        ToggleLineNumbers => ("&Line numbers", "Zeilen&nummern"),
        ToggleWhitespace => ("Spaces and &tabs", "&Leerzeichen und Tabulatoren"),
        Preview => ("P&review", "V&orschau"),
        ZoomIn => ("Zoom &in", "Ver&größern"),
        ZoomOut => ("Zoom &out", "Ver&kleinern"),
        ZoomReset => ("&Reset", "&Zurücksetzen"),
        FullScreen => ("F&ull screen", "&Vollbild"),
        AlwaysOnTop => ("&Always on top", "&Immer im Vordergrund"),
        ToggleToolbar => ("Tool&bar", "&Symbolleiste"),
        ToggleStatusBar => ("&Status bar", "St&atusleiste"),
        NextTab => ("Ne&xt tab", "Nächster &Tab"),
        PreviousTab => ("&Previous tab", "Vo&rheriger Tab"),
        ReadOnly => ("Read-&only", "Schreibges&chützt"),
        SpellCheck => ("S&pell checking", "&Rechtschreibprüfung"),
        Statistics => ("S&tatistics…", "Stat&istik …"),
        Settings => ("Settin&gs…", "Einste&llungen …"),
        About => ("&About rWrite", "&Über rWrite"),
    };
    if is_german() { german } else { english }
}

/// Without the mark for the Alt key and without dots, for tooltips and lists.
pub fn plain(text: &str) -> String {
    text.replace('&', "")
        .trim_end_matches('…')
        .trim_end()
        .to_owned()
}

/// Names of keys as they are printed on the keyboard.
pub fn shortcut(shortcut: crate::actions::Shortcut) -> String {
    use egui::Key;
    let german = is_german();
    let mut text = String::new();
    if shortcut.ctrl {
        text.push_str(if german { "Strg+" } else { "Ctrl+" });
    }
    if shortcut.alt {
        text.push_str("Alt+");
    }
    if shortcut.shift {
        text.push_str(if german { "Umschalt+" } else { "Shift+" });
    }
    text.push_str(match (shortcut.key, german) {
        (Key::ArrowUp, true) => "Nach oben",
        (Key::ArrowDown, true) => "Nach unten",
        (Key::ArrowLeft, true) => "Links",
        (Key::ArrowRight, true) => "Rechts",
        (Key::ArrowUp, false) => "Up",
        (Key::ArrowDown, false) => "Down",
        (Key::ArrowLeft, false) => "Left",
        (Key::ArrowRight, false) => "Right",
        (Key::PageUp, true) => "Bild auf",
        (Key::PageDown, true) => "Bild ab",
        (Key::PageUp, false) => "Page Up",
        (Key::PageDown, false) => "Page Down",
        (Key::Delete, true) => "Entf",
        (Key::Insert, true) => "Einfg",
        (Key::Home, true) => "Pos1",
        (Key::End, true) => "Ende",
        (Key::Space, true) => "Leertaste",
        (Key::Backspace, true) => "Rücktaste",
        (Key::Enter, true) => "Eingabe",
        // The same key has another sign on a German keyboard.
        (Key::Slash, true) => "#",
        (Key::Slash, false) => "/",
        (Key::Comma, _) => ",",
        (Key::Period, _) => ".",
        (Key::Plus, _) => "+",
        (Key::Minus, _) => "-",
        (key, _) => key.name(),
    });
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_filled_in() {
        assert_eq!(fill("{} of {}", &[&3, &"x"]), "3 of x");
        assert_eq!(fill("nothing", &[&1]), "nothing");
        assert_eq!(fill("{}%", &[]), "%");
        assert_eq!(plain("Save &as…"), "Save as");
    }

    #[test]
    fn the_language_of_one_test_does_not_reach_the_others() {
        set_german(true);
        let other = std::thread::spawn(is_german).join().expect("no panic");
        assert!(is_german() && !other);
    }

    #[test]
    fn both_languages_have_the_same_values() {
        // The macro makes sure that every text exists. This checks the ones with values.
        for (english, german) in [
            (ENGLISH.line_column, GERMAN.line_column),
            (ENGLISH.of_results, GERMAN.of_results),
            (
                ENGLISH.unsupported_characters,
                GERMAN.unsupported_characters,
            ),
            (ENGLISH.setup_welcome_update, GERMAN.setup_welcome_update),
        ] {
            assert_eq!(english.matches("{}").count(), german.matches("{}").count());
        }
    }
}
