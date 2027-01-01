//! A module's code stands under its own name (#777). Where one module reaches into another's is a
//! list that may only get shorter, and so is the list of files too long to read in one sitting.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use jt_archtest::{rust_sources_in, workspace_dir};
use proc_macro2::{TokenStream, TokenTree};
use syn::{Item, UseTree, visit::Visit};

/// Each module and what is its own directly under `usecases`. What no module is named for (the
/// strategy chain and the brake in `studio/`, the gate, the jobs) is ground all of them stand on.
const MODULES: &[(&str, &[&str])] = &[
    ("ads", &["ads"]),
    ("calls", &["calls"]),
    ("content", &["content"]),
    ("design", &["design"]),
    ("ideas", &["ideas", "board"]),
    ("inbox", &["inbox", "distribution"]),
    ("materials", &["materials"]),
    ("outreach", &["outreach"]),
    ("prospects", &["prospects", "research"]),
    ("results", &["results"]),
    ("sales", &["sales", "aftercare", "order_work"]),
    ("social", &["social"]),
    ("strategy", &["strategy", "knowledge"]),
];

/// (module, the part of another module it uses). A link that is gone leaves the list too.
const LINKS: &[(&str, &str)] = &[
    ("ads", "content::delivery"),
    ("ads", "content::projects"),
    ("ads", "inbox::replies"),
    ("ads", "materials::files"),
    ("ads", "materials::gate"),
    ("ads", "materials::library"),
    ("ads", "results::facts"),
    ("ads", "results::measure"),
    ("calls", "distribution"),
    ("calls", "inbox::consumer"),
    ("calls", "inbox::people"),
    ("calls", "outreach::hooks"),
    ("content", "board"),
    ("content", "ideas"),
    ("content", "knowledge::read"),
    ("content", "materials::files"),
    ("content", "materials::gate"),
    ("content", "materials::library"),
    ("content", "social::approval"),
    ("content", "social::planner"),
    ("content", "social::posts"),
    ("content", "social::publish"),
    ("content", "social::ready"),
    ("content", "social::schedule"),
    ("content", "social::tiktok"),
    ("content", "social::watch"),
    ("ideas", "content::posts"),
    ("ideas", "content::projects"),
    ("ideas", "materials::library"),
    ("ideas", "results::reviews"),
    ("ideas", "social::posts"),
    ("inbox", "ads::budget"),
    ("inbox", "calls"),
    ("inbox", "calls::inbound"),
    ("inbox", "calls::line"),
    ("inbox", "content::owner_request"),
    ("inbox", "knowledge::read"),
    ("inbox", "materials::files"),
    ("inbox", "materials::library"),
    ("inbox", "outreach::country"),
    ("inbox", "outreach::dispatch"),
    ("inbox", "outreach::hooks"),
    ("inbox", "outreach::links"),
    ("inbox", "outreach::settings"),
    ("inbox", "outreach::test_send"),
    ("inbox", "prospects"),
    ("inbox", "prospects::blocklist"),
    ("inbox", "prospects::promote"),
    ("inbox", "social::weekly_report"),
    ("materials", "content"),
    ("materials", "content::compose"),
    ("materials", "content::pending"),
    ("materials", "content::posts"),
    ("materials", "ideas"),
    ("materials", "inbox::erasure"),
    ("materials", "inbox::notices"),
    ("materials", "social::posts"),
    ("materials", "social::weekly_report"),
    ("outreach", "inbox"),
    ("outreach", "inbox::consent"),
    ("outreach", "inbox::people"),
    ("outreach", "inbox::replies"),
    ("outreach", "prospects"),
    ("outreach", "prospects::blocklist"),
    ("outreach", "prospects::dedupe"),
    ("outreach", "prospects::promote"),
    ("prospects", "distribution"),
    ("prospects", "inbox"),
    ("prospects", "inbox::erasure"),
    ("prospects", "inbox::journeys"),
    ("prospects", "inbox::people"),
    ("prospects", "knowledge::read"),
    ("results", "ads::budget"),
    ("results", "ads::report"),
    ("results", "ads::sets"),
    ("results", "board"),
    ("results", "content::posts"),
    ("results", "inbox::notices"),
    ("results", "knowledge::checks"),
    ("results", "knowledge::notes"),
    ("results", "social::accounts"),
    ("results", "social::planner"),
    ("results", "social::posts"),
    ("results", "social::weekly_report"),
    ("sales", "inbox::dictionaries"),
    ("sales", "inbox::journeys"),
    ("sales", "inbox::people"),
    ("sales", "inbox::touches"),
    ("sales", "materials::library"),
    ("social", "ads::budget"),
    ("social", "board"),
    ("social", "content"),
    ("social", "content::areas"),
    ("social", "content::delivery"),
    ("social", "content::owner_request"),
    ("social", "content::pieces"),
    ("social", "content::posts"),
    ("social", "content::projects"),
    ("social", "content::studio"),
    ("social", "ideas"),
    ("social", "inbox::notices"),
    ("social", "knowledge::read"),
    ("social", "materials::files"),
    ("social", "materials::gate"),
    ("social", "materials::library"),
    ("social", "results::facts"),
    ("social", "results::measure"),
    ("strategy", "ads::budget"),
    ("strategy", "ads::watch"),
    ("strategy", "board"),
    ("strategy", "content::compose"),
    ("strategy", "content::owner_request"),
    ("strategy", "inbox::autoreply"),
    ("strategy", "inbox::notices"),
    ("strategy", "research"),
    ("strategy", "social::planner"),
    ("strategy", "social::posts"),
];

/// The longest a file of `usecases` may be.
const LINES: usize = 2000;

/// How much shorter one may be than the list says before the list follows it down.
const SLACK: usize = 200;

/// Those over it, and how long each was when the rule came: none may grow.
const LONG: &[(&str, usize)] = &[
    ("board.rs", 2537),
    ("calls.rs", 2540),
    ("connector.rs", 4301),
    ("content/posts.rs", 2850),
    ("content/studio/graph.rs", 2380),
    ("flow.rs", 2900),
    ("inbox/autoreply.rs", 8000),
    ("inbox/consumer.rs", 3749),
    ("inbox/media.rs", 3072),
    ("inbox/replies.rs", 3304),
    ("jobs.rs", 3663),
    ("mcp_oauth.rs", 2816),
    ("showcase.rs", 2039),
    ("work.rs", 3077),
];

type Parts = Vec<String>;

fn module_of(part: &str) -> Option<&'static str> {
    MODULES
        .iter()
        .find(|(_, own)| own.contains(&part))
        .map(|(module, _)| *module)
}

fn usecases() -> PathBuf {
    workspace_dir().join("crates/jt_app/src/usecases")
}

/// The shipped files of the use cases, each by its path under `usecases`.
fn files() -> Vec<(String, String)> {
    rust_sources_in(&workspace_dir().join("crates/jt_app"))
        .into_iter()
        .filter_map(|(path, source)| {
            let path = path.strip_prefix(usecases()).ok()?;
            Some((path.to_string_lossy().into_owned(), source))
        })
        .collect()
}

/// `social/publish.rs` is `usecases::social::publish`.
fn place(file: &str) -> Parts {
    let mut parts = vec!["usecases".to_owned()];
    parts.extend(
        Path::new(file.trim_end_matches(".rs"))
            .iter()
            .map(|p| p.to_string_lossy().into_owned()),
    );
    if parts.last().is_some_and(|p| p == "mod") {
        parts.pop();
    }
    parts
}

/// The path from the crate's root, or nothing where it starts at a name of another crate's.
fn from_root(path: &[String], here: &[String], names: &HashMap<String, Parts>) -> Option<Parts> {
    let mut at = match path.first()?.as_str() {
        "crate" => Vec::new(),
        "self" => here.to_vec(),
        "super" => here[..here.len().saturating_sub(1)].to_vec(),
        name => names.get(name)?.clone(),
    };
    for part in &path[1..] {
        match part.as_str() {
            "super" => {
                at.pop();
            }
            "self" => {}
            part => at.push(part.to_owned()),
        }
    }
    Some(at)
}

/// Every path of a `use`, with the name it is called by here.
fn leaves(tree: &UseTree, before: &[String], out: &mut Vec<(Parts, String)>) {
    let with = |name: String| [before, &[name]].concat();
    match tree {
        UseTree::Path(p) => leaves(&p.tree, &with(p.ident.to_string()), out),
        UseTree::Group(g) => g.items.iter().for_each(|t| leaves(t, before, out)),
        UseTree::Name(n) if n.ident == "self" => {
            let name = before.last().cloned().unwrap_or_default();
            out.push((before.to_vec(), name));
        }
        UseTree::Name(n) => out.push((with(n.ident.to_string()), n.ident.to_string())),
        UseTree::Rename(r) if r.ident == "self" => {
            out.push((before.to_vec(), r.rename.to_string()));
        }
        UseTree::Rename(r) => out.push((with(r.ident.to_string()), r.rename.to_string())),
        UseTree::Glob(_) => out.push((before.to_vec(), String::new())),
    }
}

/// Every `a::b::c` in the code.
#[derive(Default)]
struct Written(Vec<Parts>);

impl<'ast> Visit<'ast> for Written {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let parts = path.segments.iter().map(|s| s.ident.to_string());
        self.0.push(parts.collect());
        syn::visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        self.tokens(called.tokens.clone());
    }
}

impl Written {
    /// A macro's arguments are not parsed: a path there is names with `::` between them.
    fn tokens(&mut self, tokens: TokenStream) {
        let mut path = Parts::new();
        let mut colons = 0;
        for token in tokens {
            match token {
                TokenTree::Punct(p) if p.as_char() == ':' => {
                    colons += 1;
                    continue;
                }
                TokenTree::Ident(name) => {
                    if colons != 2 {
                        self.0.push(std::mem::take(&mut path));
                    }
                    path.push(name.to_string());
                }
                TokenTree::Group(group) => {
                    self.0.push(std::mem::take(&mut path));
                    self.tokens(group.stream());
                }
                _ => self.0.push(std::mem::take(&mut path)),
            }
            colons = 0;
        }
        self.0.push(path);
    }
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Ident>()
                .is_ok_and(|name| name == "test")
    })
}

/// Every `use` of an item, in the bodies of its functions too.
#[derive(Default)]
struct Uses(Vec<(Parts, String)>);

impl<'ast> Visit<'ast> for Uses {
    fn visit_item_use(&mut self, used: &'ast syn::ItemUse) {
        leaves(&used.tree, &[], &mut self.0);
    }

    // A module inside has names of its own.
    fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}
}

/// The names `items` at `here` are written with, `above` being those of the module around it.
fn names_of(
    items: &[Item],
    here: &[String],
    above: &HashMap<String, Parts>,
) -> HashMap<String, Parts> {
    let mut uses = Uses::default();
    items.iter().for_each(|item| uses.visit_item(item));
    let mut names = HashMap::new();
    if uses
        .0
        .iter()
        .any(|(path, name)| name.is_empty() && *path == ["super"])
    {
        names.clone_from(above);
    }
    // Twice: a `use` may start at a name another one brings.
    for _ in 0..2 {
        for (path, name) in &uses.0 {
            if let Some(at) = from_root(path, here, &names) {
                names.insert(name.clone(), at);
            }
        }
    }
    names
}

/// What `items` at `here` name, from the crate's root.
fn named(
    items: &[Item],
    here: &[String],
    above: &HashMap<String, Parts>,
    out: &mut BTreeSet<Parts>,
) {
    let names = names_of(items, here, above);
    let mut uses = Uses::default();
    items.iter().for_each(|item| uses.visit_item(item));
    // `use usecases::social` reaches nothing yet: what is called through it does.
    out.extend(
        uses.0
            .iter()
            .filter_map(|(path, _)| from_root(path, here, &names))
            .filter(|at| at.len() > 2),
    );
    for item in items {
        match item {
            Item::Use(_) => {}
            Item::Mod(m) if is_test(&m.attrs) => {}
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    named(inner, &[here, &[m.ident.to_string()]].concat(), &names, out);
                }
            }
            item => {
                let mut written = Written::default();
                written.visit_item(item);
                out.extend(
                    written
                        .0
                        .iter()
                        .filter(|p| p.len() > 1)
                        .filter_map(|p| from_root(p, here, &names)),
                );
            }
        }
    }
}

/// The names of the file around the one at `here`, for its `use super::*`.
fn names_above(here: &[String]) -> HashMap<String, Parts> {
    let above = &here[..here.len() - 1];
    if above.len() < 2 {
        return HashMap::new();
    }
    let at = usecases().join(above[1..].join("/"));
    let source = std::fs::read_to_string(at.with_extension("rs"))
        .or_else(|_| std::fs::read_to_string(at.join("mod.rs")))
        .unwrap_or_default();
    names_of(
        &syn::parse_file(&source).unwrap().items,
        above,
        &HashMap::new(),
    )
}

/// The other modules' parts the code of a file at `here` uses: `social::publish`, or `ideas` where
/// the module is one file.
fn links(here: &[String], source: &str) -> BTreeSet<(String, String)> {
    let Some(module) = here.get(1).and_then(|part| module_of(part)) else {
        return BTreeSet::new();
    };
    let ast = syn::parse_file(source).unwrap();
    let mut paths = BTreeSet::new();
    named(&ast.items, here, &names_above(here), &mut paths);
    paths
        .into_iter()
        .filter(|p| p.first().is_some_and(|root| root == "usecases"))
        .filter(|p| {
            p.get(1)
                .and_then(|part| module_of(part))
                .is_some_and(|other| other != module)
        })
        .map(|p| {
            let inside = p.get(2).filter(|part| is_file(&p[1], part));
            let part = inside.map_or_else(|| p[1].clone(), |part| format!("{}::{part}", p[1]));
            (module.to_owned(), part)
        })
        .collect()
}

fn is_file(module: &str, part: &str) -> bool {
    let dir = usecases().join(module);
    dir.join(format!("{part}.rs")).is_file() || dir.join(part).is_dir()
}

#[test]
fn a_module_reaches_into_another_only_where_the_list_says() {
    let found: BTreeSet<_> = files()
        .iter()
        .flat_map(|(file, source)| links(&place(file), source))
        .collect();
    let listed: BTreeSet<_> = LINKS
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect();
    let new: Vec<_> = found.difference(&listed).collect();
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        new.is_empty(),
        "one module uses another's inside where it did not: {new:#?}\n\
         Ask for it through a topic, a service or the ground in `studio/` instead."
    );
    assert!(gone.is_empty(), "take these off LINKS: {gone:#?}");
}

#[test]
fn no_file_grows_past_what_can_be_read() {
    let long: BTreeMap<_, _> = files()
        .into_iter()
        .map(|(file, source)| (file, source.lines().count()))
        .filter(|(_, lines)| *lines > LINES)
        .collect();
    let listed: BTreeMap<_, _> = LONG.iter().map(|(f, n)| ((*f).to_owned(), *n)).collect();
    for (file, lines) in &long {
        let most = listed.get(file).copied().unwrap_or(LINES);
        assert!(
            *lines <= most,
            "{file} is {lines} lines, at most {most}: split it"
        );
    }
    for (file, most) in listed {
        let lines = long.get(&file).copied().unwrap_or_default();
        assert!(lines > LINES, "take {file} off LONG");
        assert!(
            lines + SLACK >= most,
            "{file} is down to {lines}: say so in LONG"
        );
    }
}

#[test]
fn a_link_is_seen_however_it_is_written() {
    let here = place("ads/book.rs");
    for source in [
        "use crate::usecases::social::publish::publish_due;",
        "use super::super::social::{publish::{self as out}};",
        "use crate::usecases::social; fn f() { social::publish::publish_due() }",
        "fn f() { crate::usecases::social::publish::publish_due() }",
        "fn f() { assert!(super::super::social::publish::ready()) }",
        "fn f() { use crate::usecases::social::publish; publish::publish_due() }",
        "use crate::usecases::social; use social::publish; fn f() { publish::publish_due() }",
        "use crate::usecases::social; mod inner { use super::*; fn f() { social::publish::g() } }",
        "mod inner { fn f() { super::super::super::social::publish::ready() } }",
    ] {
        let found: Vec<_> = links(&here, source).into_iter().collect();
        let publish = ("ads".to_owned(), "social::publish".to_owned());
        assert_eq!(found, [publish], "{source}");
    }
    for source in [
        "// crate::usecases::social::publish",
        "use crate::usecases::studio::chain; fn f() { super::plan::g() }",
        "#[cfg(test)] mod tests { use crate::usecases::social::publish; }",
        "fn f() { jt_social::publish::ready() }",
    ] {
        assert!(links(&here, source).is_empty(), "{source}");
    }
}
