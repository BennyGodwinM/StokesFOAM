# StokesFOAM Manual (LaTeX)

This is the complete user, reference, theory and developer manual for StokesFOAM v0.1.0 as
built on `develop` at commit `d42498d`. It runs to about 400 pages, with TikZ/pgfplots figures and labelled equations. The source
is LaTeX: [`stokesfoam-manual.tex`](stokesfoam-manual.tex) is the master file,
[`preamble.tex`](preamble.tex) holds all packages and macros, and each chapter is a file in
[`chapters/`](chapters/).

## Building the PDF

Use any one of these engines. Each needs only the packages a standard TeX Live or MiKTeX
install ships.

```powershell
tectonic -X compile stokesfoam-manual.tex
```

```powershell
latexmk -pdf stokesfoam-manual.tex
```

Tectonic is a single binary that downloads the packages it needs on first use. Get it from
<https://github.com/tectonic-typesetting/tectonic/releases>; it is not on winget. The manual
builds with no errors and no undefined references.

## Contents

| Part | Chapters (`chapters/*.tex`) |
| --- | --- |
| I. Using StokesFOAM | `introduction`, `getting-started`, `user-interface`, `user-geometry`, `user-mesh`, `user-case-setup`, `user-run`, `user-post`, `user-reliability`, `tutorial`, `troubleshooting` |
| II. Reference | `cli-reference`, `file-formats` |
| III. Theory and Numerical Methods | `theory` (RANS/k–ε, SIMPLE, residuals and convergence, force coefficients and monitored-quantity convergence, mesh-quality metrics, first-cell height for a target y+, geometry algorithms incl. surface wrap and material-point tests, post-processing derived fields and forces) |
| IV. Developer Manual | `developer-guide`, then one chapter per crate: `crate-app`, `crate-geometry`, `crate-meshing`, `crate-case-writer`, `crate-run-control`, `crate-post-processing`, `crate-project-store`, `crate-change-history`, `crate-wsl2-bridge`, `crate-stub-backend` |
| Appendices | `glossary`, `coverage` (generated: every source file and every `pub` item mapped to the chapters that document it) |

## Maintaining it

- Read [WRITING-GUIDE.md](WRITING-GUIDE.md) before editing. It defines the semantic macros
  (`\code`, `\file`, `\ui`, `\uistr`, `\src`, …), the listing environments, and the figure styles.
- The manual describes the code as built. When an epic lands, update the affected chapters, mark
  newly built features (remove the `\planned` markers), and regenerate `chapters/coverage.tex`.
- Each chapter ends with a hand-written Coverage section. The appendix is a mechanical
  whole-word check across all chapters.
