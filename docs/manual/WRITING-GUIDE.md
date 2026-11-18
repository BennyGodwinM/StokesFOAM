# StokesFOAM Manual: LaTeX writing rules (for chapter authors)

The manual is LaTeX. The master file is `docs/manual/stokesfoam-manual.tex` and all packages and
macros live in `docs/manual/preamble.tex`. Read the preamble before writing anything.

## Files
- Each chapter is one file: `docs/manual/chapters/<name>.tex`. It starts with
  `\chapter{...}\label{ch:<name>}` and contains **no** preamble, no `\documentclass`, and no
  `\begin{document}`.
- Use only packages loaded in the preamble. If you truly need another package, say so in your
  final summary instead of adding it.

## Content rules
- Document only what the code actually does. Mark anything that isn't built with `\planned` or a
  `plannedbox`.
- Quote UI strings and error messages exactly: `\uistr{...}` inline, or a `textcode` listing for
  long or multi-line text.
- Cite sources with `\src{crates/geometry/src/stl.rs:42}` (repo-relative path plus optional line).
- The manual documents `develop` at commit `6b1e62e`. When you update a chapter after code
  changes, update its "Documented as of" line too.

## Typesetting rules
- Semantic macros: `\code{}` for identifiers, `\file{}` for paths, `\cli{}` for commands, `\ui{}`
  for buttons, tabs and menus, `\menu{File > Save}`, `\kbd{Ctrl+Z}`, `\tor{TOR-..}`, `\crate{}`.
  `\code`/`\file`/`\cli` detokenize their argument, so `_`, `#`, `%`, `&` and `$` are safe inside
  them. Do **not** put them inside `\section{}` or `\caption{}`. Use plain text there, or
  `\texorpdfstring{\code{x}}{x}`.
- Never put a backslash inside `\code`/`\file`/`\cli`. `\detokenize` turns `\Users` into
  `\Users ` with a trailing space. Write Windows paths as
  `\texttt{C:\textbackslash{}foo\textbackslash{}bar}`, or put them in a listing.
- Code: `rustcode`, `tomlcode`, `foamcode` (OpenFOAM dictionaries), `pscode`, `bashcode`,
  `jsoncode`, `textcode`. A listing environment's `\end{...}` must start at column 0.
- Equations: `equation`/`align` with `\label{eq:...}`. Use `\vect{x}` for vectors, `\unitvec{n}`,
  `\norm{}`, and `\si{}`/`\SI{}{}` for units. Define every symbol on first use.
- Algorithms: `\begin{algo}[Name]\label{alg:...}` with an `enumerate` of steps.
- Diagrams: TikZ (styles `sfbox`, `sfstate`, `sfdec`, `sfarrow`, `sfdash`, `sfnote`) inside a
  `figure` with `\caption` and `\label{fig:...}`. Plots use pgfplots. Directory trees use
  `\dirtree`.
- Tables: `booktabs` (`\toprule`/`\midrule`/`\bottomrule`). Use `tabularx` with the `L` column
  type for wrapping text, and `longtable` for tables that may exceed a page.
- Callouts: `notebox`, `warningbox`, `plannedbox`, `tipbox`.
- Escape special characters in prose: `\_ \% \& \# \$ \{ \}`, `\textbackslash{}`,
  `\textasciitilde{}`. Use `--` and `---` for dashes, and ` `` ''` for quotes.
- Cross-references: `\cref{ch:...}`, `\cref{sec:...}`, `\cref{fig:...}`, `\cref{eq:...}`. Label
  prefixes are namespaced by chapter name, e.g. `sec:crate-geometry:stl`.
- Index key terms with `\index{term}`.
- Escape every Unicode symbol that pdfLaTeX can't handle (≥, →, ×, …) in prose. Use math or
  macros instead. Inside listings, the `literate` option already maps the common ones.

## Completeness
End each chapter with a `\section{Coverage}` table listing every source file in your scope and
the sections that document it. In reference chapters, list every `pub` item.
