# VS Code Seti file icons

The original font and theme are vendored from [VS Code's bundled Seti icon theme](https://github.com/microsoft/vscode/tree/9dc0872ed482e3b8d4f07f06568722a074381e9e/extensions/theme-seti), pinned to commit `9dc0872ed482e3b8d4f07f06568722a074381e9e`.

- `seti.woff`: upstream Git blob `6a8a3da7cf05b57901a2d75bfc7acf7067438f07`, 37,284 bytes.
- `vscode-seti.json`: upstream theme associations, glyphs and dark/light colors. No glyphs or colors are redrawn.
- `public/third-party/vscode-seti-LICENSE.txt`: Microsoft MIT license and Seti UI third-party notices, copied into the built app.

The UI reserves 16 px in file trees and 18 px in search/header. Font sizing follows the theme's original 150% glyph scale. The icons are decorative; existing filenames and navigation labels remain unchanged. All resources load locally.
