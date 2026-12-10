### The vocabulary file

The wheel now carries `pietto/vocabulary.json`, which
`importlib.resources.files("pietto").joinpath("vocabulary.json")` reads:
the token and rule names of the generated lexer and parser and the
built-in function, type, aggregate and window function names. The Pietto
extension for VS Code reads it in place of `pietto.generated` and the
semantic modules, which `0.2.4` retires. It is alpha and for the editor
extension only: its name, location and format may change in any release,
as [editor support](../../editor-lsp.md#the-vocabulary-file-alpha)
states.
