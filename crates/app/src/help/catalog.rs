//! The help topics (BAS-13, UIX-04, UIX-22): structured content in
//! `crates/app/resources/help/*.toml`, parsed once on first use and shared for the life of the
//! process.
//!
//! UIX-04 asks each help text for four parts — what the option is, what it does, what values
//! are normal, and the risk of a wrong value. They are `summary`, `effect`, `typical` and `risk`,
//! all required. `how_to_choose`, `values` (a typical-values table), `theory` and `dictionary`
//! (the OpenFOAM dictionary entry the value is written to) are the help panel's deeper layers.
//! `guide` names the user-guide section, as `<chapter file stem>#<heading id>`
//! (`21-s02-mesh#s02-mesh-base-cell-size`). The id is the one the guide build gives the heading:
//! an explicit `{#id}` as written, else the chapter slug, a hyphen and the slugged heading text
//! (`docs/user-guide/site/filters/guide.lua`). `test_every_guide_ref_names_a_real_heading` checks
//! every reference against the chapter sources.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The resource files, embedded at build time so the shipped binary cannot lose them. Each is
/// still a plain TOML file a writer edits without touching Rust.
pub const SOURCES: &[(&str, &str)] = &[
    (
        "screens.toml",
        include_str!("../../resources/help/screens.toml"),
    ),
    (
        "geometry.toml",
        include_str!("../../resources/help/geometry.toml"),
    ),
    ("mesh.toml", include_str!("../../resources/help/mesh.toml")),
    (
        "quality.toml",
        include_str!("../../resources/help/quality.toml"),
    ),
    (
        "case_setup.toml",
        include_str!("../../resources/help/case_setup.toml"),
    ),
    ("run.toml", include_str!("../../resources/help/run.toml")),
    ("post.toml", include_str!("../../resources/help/post.toml")),
    (
        "trust.toml",
        include_str!("../../resources/help/trust.toml"),
    ),
];

/// The user-guide chapters a `guide` reference may name (file stems in
/// `docs/user-guide/src/`). A reference to any other chapter is a broken link.
pub const GUIDE_CHAPTERS: &[&str] = &[
    "03-quickstart",
    "04-interface-tour",
    "10-cfd-fundamentals",
    "11-turbulence-and-rans",
    "20-s01-geometry",
    "21-s02-mesh",
    "22-s03-case-setup",
    "23-s04-run-monitoring",
    "24-s05-post-processing",
    "25-s06-history-trust",
];

/// One help topic.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HelpTopic {
    pub id: String,
    pub title: String,
    /// What the option is: one to three plain sentences.
    pub summary: String,
    /// The unit, or "dimensionless", or "—" for a choice.
    #[serde(default)]
    pub unit: String,
    /// The normal values.
    pub typical: String,
    /// What the option does to the mesh, the case or the result.
    pub effect: String,
    /// What goes wrong with a wrong value.
    pub risk: String,
    #[serde(default)]
    pub how_to_choose: String,
    /// The typical-values table: (case, value) rows.
    #[serde(default)]
    pub values: Vec<[String; 2]>,
    /// Equations in text form, one per line.
    #[serde(default)]
    pub theory: String,
    /// The OpenFOAM dictionary entry, e.g. `snappyHexMeshDict › addLayersControls.expansionRatio`.
    #[serde(default)]
    pub dictionary: String,
    /// `true` for an option that UIX-37's advanced list holds (shown only with Show advanced or
    /// Expert on).
    #[serde(default)]
    pub advanced: bool,
    /// Topics listed under "Related" in the help panel (a screen topic lists its fields).
    #[serde(default)]
    pub related: Vec<String>,
    pub guide: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TopicFile {
    #[serde(default)]
    topic: Vec<HelpTopic>,
}

/// Every topic, by id.
#[derive(Debug, Default)]
pub struct HelpCatalog {
    topics: BTreeMap<String, HelpTopic>,
}

/// A problem with a help resource file: which file and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogError {
    pub file: String,
    pub message: String,
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "help file {}: {}", self.file, self.message)
    }
}

impl HelpCatalog {
    /// Parses `sources` ((file name, TOML text) pairs). A duplicate id is an error.
    pub fn parse(sources: &[(&str, &str)]) -> Result<Self, CatalogError> {
        let mut topics = BTreeMap::new();
        for (file, text) in sources {
            let parsed: TopicFile = toml::from_str(text).map_err(|e| CatalogError {
                file: file.to_string(),
                message: e.to_string(),
            })?;
            for topic in parsed.topic {
                if topics.contains_key(&topic.id) {
                    return Err(CatalogError {
                        file: file.to_string(),
                        message: format!("topic id '{}' is defined twice", topic.id),
                    });
                }
                topics.insert(topic.id.clone(), topic);
            }
        }
        Ok(Self { topics })
    }

    pub fn get(&self, id: &str) -> Option<&HelpTopic> {
        self.topics.get(id)
    }

    pub fn topics(&self) -> impl Iterator<Item = &HelpTopic> {
        self.topics.values()
    }

    pub fn len(&self) -> usize {
        self.topics.len()
    }

    pub fn is_empty(&self) -> bool {
        self.topics.is_empty()
    }

    /// Topics whose title, id or dictionary entry contains `query` (case-insensitive), title
    /// matches first. UIX-37: a panel search finds an option by name.
    pub fn search(&self, query: &str) -> Vec<&HelpTopic> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(u8, &HelpTopic)> = self
            .topics
            .values()
            .filter_map(|t| {
                if t.title.to_lowercase().contains(&q) {
                    Some((0, t))
                } else if t.id.to_lowercase().contains(&q)
                    || t.dictionary.to_lowercase().contains(&q)
                {
                    Some((1, t))
                } else if t.summary.to_lowercase().contains(&q) {
                    Some((2, t))
                } else {
                    None
                }
            })
            .collect();
        hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.title.cmp(&b.1.title)));
        hits.into_iter().map(|(_, t)| t).collect()
    }
}

/// The catalog built from `SOURCES`. The embedded files are checked by
/// `test_every_help_file_parses`, so a parse failure here is a build defect; it is logged and the
/// app runs with no help rather than not at all.
pub fn catalog() -> &'static HelpCatalog {
    static CATALOG: OnceLock<HelpCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| match HelpCatalog::parse(SOURCES) {
        Ok(catalog) => catalog,
        Err(e) => {
            tracing::error!("{e}; help is unavailable");
            HelpCatalog::default()
        }
    })
}

/// Whether `guide` is `<known chapter>#<anchor>`, the anchor in lower-case words joined by
/// hyphens, or an explicit id such as `sec:tour-units` (the guide build's heading ids).
pub fn guide_ref_problem(guide: &str) -> Option<String> {
    let Some((chapter, anchor)) = guide.split_once('#') else {
        return Some(format!("'{guide}' has no '#anchor'"));
    };
    if !GUIDE_CHAPTERS.contains(&chapter) {
        return Some(format!("'{chapter}' is not a user-guide chapter"));
    }
    let words_ok = !anchor.is_empty()
        && anchor.split(['-', ':']).all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
    if !words_ok {
        return Some(format!(
            "anchor '{anchor}' must be lower-case letters and digits joined by '-'"
        ));
    }
    None
}

/// The guide page for `guide` (`21-s02-mesh#s02-mesh-base-cell-size` →
/// `s02-mesh.html#s02-mesh-base-cell-size`): the guide build names each page after its chapter
/// file with the number prefix dropped. The anchor is the heading's id, used as written.
pub fn guide_page(guide: &str) -> String {
    let (chapter, anchor) = guide.split_once('#').unwrap_or((guide, ""));
    let slug = chapter
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches('-');
    if anchor.is_empty() {
        format!("{slug}.html")
    } else {
        format!("{slug}.html#{anchor}")
    }
}

/// The published guide, used only when the user clicks "Learn more" and no local copy exists.
pub const GUIDE_SITE: &str = "https://bennygodwinm.github.io/StokesFOAM/";

/// Where the installer puts the offline guide, relative to the executable's folder
/// (requirements A.5: the wiki ships as local HTML files that open without a server).
pub const LOCAL_GUIDE_DIR: &str = "guide";

/// The URL "Learn more" opens: the bundled guide at `<exe dir>/guide/` when its `index.html` is
/// there, else the published site. Nothing is fetched until the user clicks.
pub fn guide_url(guide: &str, exe_dir: Option<&std::path::Path>) -> String {
    let page = guide_page(guide);
    if let Some(dir) = exe_dir.map(|d| d.join(LOCAL_GUIDE_DIR)) {
        if dir.join("index.html").is_file() {
            // path-ok: a file:// URL handed to the browser, never shown as a message
            let path = dir.to_string_lossy().replace('\\', "/");
            let path = path.trim_start_matches('/');
            return format!("file:///{path}/{page}");
        }
    }
    format!("{GUIDE_SITE}{page}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_every_help_file_parses() {
        let catalog = HelpCatalog::parse(SOURCES).expect("every help file parses");
        assert!(catalog.len() >= 60, "only {} topics", catalog.len());
    }

    /// UIX-04: every help text has its four parts, and every guide reference is well formed.
    #[test]
    fn test_uix_04_every_topic_has_four_parts_and_a_valid_guide_ref() {
        let catalog = HelpCatalog::parse(SOURCES).unwrap();
        for t in catalog.topics() {
            for (part, text) in [
                ("title", &t.title),
                ("summary", &t.summary),
                ("typical", &t.typical),
                ("effect", &t.effect),
                ("risk", &t.risk),
            ] {
                assert!(
                    !text.trim().is_empty(),
                    "topic {} has an empty {part}",
                    t.id
                );
            }
            assert!(
                t.summary.split_whitespace().count() <= 60,
                "topic {}: the summary is the 1-3 line tooltip; keep it under 60 words",
                t.id
            );
            if let Some(problem) = guide_ref_problem(&t.guide) {
                panic!("topic {}: {problem}", t.id);
            }
            for related in &t.related {
                assert!(
                    catalog.get(related).is_some(),
                    "topic {} lists unknown related topic {related}",
                    t.id
                );
            }
        }
    }

    /// The brand voice (docs/design/brand.md): no "simply", "just" or "easy" in help text.
    #[test]
    fn test_help_text_avoids_filler_words() {
        let catalog = HelpCatalog::parse(SOURCES).unwrap();
        for t in catalog.topics() {
            let all = format!(
                "{} {} {} {} {} {} {}",
                t.summary, t.typical, t.effect, t.risk, t.how_to_choose, t.theory, t.title
            )
            .to_lowercase();
            for word in ["simply", "just ", "easy", "easily"] {
                assert!(!all.contains(word), "topic {} uses '{word}'", t.id);
            }
        }
    }

    #[test]
    fn test_duplicate_ids_are_a_named_error() {
        let text = "[[topic]]\nid='a'\ntitle='A'\nsummary='s'\ntypical='t'\neffect='e'\nrisk='r'\nguide='21-s02-mesh#purpose'\n";
        let err = HelpCatalog::parse(&[("x.toml", text), ("y.toml", text)]).unwrap_err();
        assert_eq!(err.file, "y.toml");
        assert!(err.message.contains("'a' is defined twice"));
    }

    #[test]
    fn test_guide_ref_format() {
        assert_eq!(
            guide_ref_problem("21-s02-mesh#s02-mesh-base-cell-size"),
            None
        );
        assert_eq!(guide_ref_problem("04-interface-tour#sec:tour-units"), None);
        assert!(guide_ref_problem("21-s02-mesh").is_some());
        assert!(guide_ref_problem("99-nowhere#x").is_some());
        assert!(guide_ref_problem("21-s02-mesh#Base Cell").is_some());
    }

    /// The page slug the guide build gives a chapter file (`_slug_from_file` in
    /// `docs/user-guide/site/guide_build/common.py`): the number prefix dropped, the rest
    /// lower-cased with non-alphanumeric runs as one hyphen.
    fn chapter_slug(stem: &str) -> String {
        let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = rest.trim_start_matches(['-', '_']);
        let rest = if rest.is_empty() { stem } else { rest };
        slugify(rest)
    }

    /// `slugify` in `docs/user-guide/site/filters/guide.lua`: ASCII lower case, every run of
    /// characters other than ASCII letters and digits one hyphen, no hyphen at either end.
    fn slugify(text: &str) -> String {
        let mut out = String::new();
        for c in text.chars() {
            if c.is_ascii_alphanumeric() {
                out.push(c.to_ascii_lowercase());
            } else if !out.ends_with('-') {
                out.push('-');
            }
        }
        let out = out.trim_matches('-').to_string();
        if out.is_empty() {
            "section".into()
        } else {
            out
        }
    }

    /// The plain text pandoc's `stringify` gives an ATX heading's inline Markdown, to the extent
    /// the id rule can see it: link targets, raw HTML tags and `{...}` attribute blocks drop out;
    /// the other markup characters are not letters or digits, so `slugify` turns them into
    /// hyphens anyway.
    fn heading_text(inline: &str) -> String {
        let mut out = String::new();
        let mut chars = inline.chars().peekable();
        let mut in_code = false;
        while let Some(c) = chars.next() {
            if c == '`' {
                in_code = !in_code;
                out.push(c);
                continue;
            }
            if in_code {
                // A code span is heading text as written.
                out.push(c);
                continue;
            }
            match c {
                '{' => {
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                    }
                }
                // Raw inline HTML (<name> outside a code span) is not heading text.
                '<' if chars
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == '/') =>
                {
                    for c in chars.by_ref() {
                        if c == '>' {
                            break;
                        }
                    }
                }
                ']' if chars.peek() == Some(&'(') => {
                    let mut depth = 0;
                    for c in chars.by_ref() {
                        match c {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// The HTML ids the guide build gives the headings of every chapter in
    /// `docs/user-guide/src`, keyed by chapter file stem: `pass_a_header` in
    /// `docs/user-guide/site/filters/guide.lua`. A heading's explicit `{#id}` is kept; any other
    /// heading gets `<chapter slug>-<slugified text>`, with `-2`, `-3`, ... on a repeat. A
    /// chapter's leading `# Title` is dropped (the chapter title replaces it), and the chapter
    /// title itself carries the chapter slug.
    fn guide_heading_ids() -> BTreeMap<String, std::collections::BTreeSet<String>> {
        let src =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/user-guide/src");
        let mut files: Vec<_> = std::fs::read_dir(&src)
            .expect("docs/user-guide/src is readable")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "md"))
            .collect();
        files.sort();
        let mut used = std::collections::BTreeSet::new();
        let mut by_chapter = BTreeMap::new();
        for path in files {
            let stem = path.file_stem().unwrap().to_string_lossy().to_string();
            let slug = chapter_slug(&stem);
            let text = std::fs::read_to_string(&path).unwrap();
            let mut ids = std::collections::BTreeSet::from([slug.clone()]);
            used.insert(slug.clone());
            let mut lines = text.lines().peekable();
            // YAML front matter
            if lines.peek() == Some(&"---") {
                lines.next();
                for l in lines.by_ref() {
                    if l == "---" || l == "..." {
                        break;
                    }
                }
            }
            let mut fence: Option<String> = None;
            let mut in_comment = false;
            let mut seen_content = false;
            for line in lines {
                let trimmed = line.trim_start();
                if let Some(f) = &fence {
                    if trimmed.starts_with(f.as_str()) {
                        fence = None;
                    }
                    continue;
                }
                if in_comment {
                    if line.contains("-->") {
                        in_comment = false;
                    }
                    continue;
                }
                if trimmed.starts_with("<!--") {
                    in_comment = !trimmed.contains("-->");
                    continue;
                }
                if line.len() - trimmed.len() < 4
                    && (trimmed.starts_with("```") || trimmed.starts_with("~~~"))
                {
                    let ch = trimmed.chars().next().unwrap();
                    let n = trimmed.chars().take_while(|&c| c == ch).count();
                    fence = Some(std::iter::repeat_n(ch, n).collect());
                    seen_content = true;
                    continue;
                }
                if line.trim().is_empty() {
                    continue;
                }
                let level = line.chars().take_while(|&c| c == '#').count();
                let is_heading = (1..=6).contains(&level) && line[level..].starts_with(' ');
                if !is_heading {
                    seen_content = true;
                    continue;
                }
                let first = !seen_content;
                seen_content = true;
                if first && level == 1 {
                    continue; // replaced by the chapter title
                }
                let mut body = line[level..].trim().to_string();
                let mut explicit = None;
                if body.ends_with('}') {
                    if let Some(open) = body.rfind('{') {
                        explicit = body[open + 1..body.len() - 1]
                            .split_whitespace()
                            .find_map(|a| a.strip_prefix('#'))
                            .map(str::to_string);
                        body.truncate(open);
                    }
                }
                let body = body.trim().trim_end_matches('#').trim();
                let base =
                    explicit.unwrap_or_else(|| format!("{slug}-{}", slugify(&heading_text(body))));
                let mut id = base.clone();
                let mut n = 1;
                while used.contains(&id) {
                    n += 1;
                    id = format!("{base}-{n}");
                }
                used.insert(id.clone());
                ids.insert(id);
            }
            by_chapter.insert(stem, ids);
        }
        by_chapter
    }

    /// Every "Learn more" link lands on a heading that exists in the user guide, so a renamed
    /// heading fails here rather than opening the page at its top.
    #[test]
    fn test_every_guide_ref_names_a_real_heading() {
        let ids = guide_heading_ids();
        assert!(
            ids.get("21-s02-mesh")
                .is_some_and(|s| s.contains("s02-mesh-base-cell-size")),
            "the heading-id rule no longer matches the guide build"
        );
        let catalog = HelpCatalog::parse(SOURCES).unwrap();
        let mut broken = Vec::new();
        for t in catalog.topics() {
            let (chapter, anchor) = t.guide.split_once('#').unwrap_or((&t.guide, ""));
            if !ids.get(chapter).is_some_and(|s| s.contains(anchor)) {
                broken.push(format!("{} -> {}", t.id, t.guide));
            }
        }
        assert!(
            broken.is_empty(),
            "help topics link to guide headings that do not exist:\n{}",
            broken.join("\n")
        );
    }

    /// Writes the computed ids when `STOKESFOAM_DUMP_GUIDE_IDS` names a file (to compare the
    /// rule with a real guide build).
    #[test]
    fn dump_guide_ids_for_comparison() {
        if let Ok(out) = std::env::var("STOKESFOAM_DUMP_GUIDE_IDS") {
            let mut s = String::new();
            for (stem, ids) in guide_heading_ids() {
                for id in ids {
                    s.push_str(&format!("{} {id}\n", chapter_slug(&stem)));
                }
            }
            std::fs::write(out, s).unwrap();
        }
    }

    #[test]
    fn test_guide_page_and_url() {
        assert_eq!(
            guide_page("21-s02-mesh#s02-mesh-base-cell-size"),
            "s02-mesh.html#s02-mesh-base-cell-size"
        );
        assert_eq!(
            guide_url("10-cfd-fundamentals#cfd-fundamentals-reynolds-number-and-flow-regimes", None),
            "https://bennygodwinm.github.io/StokesFOAM/cfd-fundamentals.html#cfd-fundamentals-reynolds-number-and-flow-regimes"
        );
        let dir = std::env::temp_dir().join(format!("stokesfoam-guide-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(LOCAL_GUIDE_DIR)).unwrap();
        std::fs::write(
            dir.join(LOCAL_GUIDE_DIR).join("index.html"),
            "<html></html>",
        )
        .unwrap();
        let url = guide_url("21-s02-mesh#s02-mesh-boundary-layers", Some(&dir));
        assert!(url.starts_with("file:///"), "{url}");
        assert!(
            url.ends_with("/guide/s02-mesh.html#s02-mesh-boundary-layers"),
            "{url}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_search_finds_by_title_and_dictionary_name() {
        let catalog = HelpCatalog::parse(SOURCES).unwrap();
        let hits = catalog.search("expansion");
        assert!(hits.iter().any(|t| t.id == "mesh.expansion_ratio"));
        let hits = catalog.search("maxGlobalCells");
        assert!(hits.iter().any(|t| t.id == "mesh.max_global_cells"));
        assert!(catalog.search("   ").is_empty());
    }
}
