# Own languages

rWrite reads all files in the folder `languages` beside the [settings file](settings.md). A language there takes precedence over a built-in one with the same name. Restart rWrite after a change.

```ini
[Example]
files = *.example Examplefile
first line = example
comment = //
block = /* */ nested
string = """ """ multiline
string = " " \
preprocessor = #
attribute = @( )
variables = $ @
keywords = if else while return
types = int text
constants = true false
indent after = :
```

| Name | Meaning |
| --- | --- |
| `[Name]` | Begins a language. One file can have several |
| `files` | Names or endings of files, separated by spaces |
| `first line` | Programs in a first line like `#!/usr/bin/env example`, for files without an ending |
| `comment` | What begins a comment until the end of the line. "Toggle comment" adds the first one and removes all of them |
| `block` | Begin and end of a longer comment. Add `nested` if such comments can contain each other |
| `string` | Begin and end of a string. Optional: the character that escapes the next one, `multiline` if it can span lines, `char` for a single character |
| `preprocessor` | What begins a line for the preprocessor |
| `attribute` | Begin and end of an attribute |
| `variables` | Characters that begin a variable |
| `word characters` | More characters that belong to words, such as `-` |
| `keywords`, `types`, `constants` | Words with a color of their own. Each name can be used several times |
| `ignore case` | Capital and small letters are the same. Has no value |
| `tabs` | Indents with tabs. Has no value |
| `indent after` | A character at the end of a line that indents the next one |
| `kind` | A special structure: `markup`, `css`, `keys`, `ini`, `markdown`, `diff` or `log` |

Lines that begin with `#` are comments. `block`, `string` and `attribute` can be repeated.

The [built-in languages](../src/syntax/languages.txt) use the same format and are good examples.
