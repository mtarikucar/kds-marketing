//! Modules do not know each other (spec #677, docs/adr/0005): a module's code asks for a type on
//! its own input and says itself; which module writes it is the map's to know. This reads the
//! use cases' source: code of one module that hands another module's name to the flow or asks
//! after it fails here.
use std::collections::BTreeSet;

use jt_archtest::{rust_sources_in, workspace_dir};
use syn::visit::Visit;

/// The use cases' files by the modules whose work they hold (the first match counts). The
/// ground in `studio/` stands under several modules; a file named nowhere here belongs to none.
const OWNERS: &[(&str, &[&str])] = &[
    ("prospects/", &["prospects"]),
    ("outreach/", &["outreach"]),
    ("calls/", &["calls"]),
    ("calls.rs", &["calls"]),
    ("sales.rs", &["sales"]),
    ("aftercare.rs", &["sales"]),
    ("order_work.rs", &["sales"]),
    ("design.rs", &["design"]),
    ("ads/", &["ads"]),
    ("social/", &["social"]),
    ("content/", &["content"]),
    ("inbox/", &["inbox"]),
    ("distribution.rs", &["inbox"]),
    ("ideas.rs", &["ideas"]),
    ("board.rs", &["ideas"]),
    ("results/", &["results"]),
    ("results.rs", &["results"]),
    ("strategy.rs", &["strategy"]),
    ("knowledge/", &["strategy"]),
    ("materials/", &["materials"]),
    (
        "studio/",
        &["content", "materials", "ideas", "social", "ads", "results"],
    ),
];

/// The map itself and what stands at every module's door: they know all modules, and why.
const MAP: &[(&str, &str)] = &[
    ("flow.rs", "the map"),
    ("modules.rs", "the catalog"),
    ("topics.rs", "the topics' own names"),
    ("places.rs", "what each module's accounts bring and carry"),
    ("intake.rs", "one handler for each module, by its own name"),
    ("work.rs", "the list of every module's waiting work"),
];

/// The names a file may use besides its own, each with why. One nobody uses any more fails too.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "social/outlook.rs",
        "content",
        "the weeks ahead say at which step a post waits, from the idea to the calendar",
    ),
    (
        "social/planner.rs",
        "content",
        "a request is opened only where an installed module can answer it",
    ),
    (
        "social/planner.rs",
        "materials",
        "a request is opened only where an installed module can answer it",
    ),
    (
        "social/planner.rs",
        "ideas",
        "a request is opened only where an installed module can answer it",
    ),
    (
        "outreach/audience.rs",
        "another's",
        "the filter reads the pool's own rows, and says who wrote them",
    ),
    (
        "ideas.rs",
        "content",
        "with no studio installed an idea is started, and made elsewhere",
    ),
    (
        "ideas.rs",
        "materials",
        "the filming list is the library's own work, kept in the idea's transaction",
    ),
    (
        "inbox/leadgen.rs",
        "ads",
        "a form lead counts as advertising's where it is installed (`speaker`)",
    ),
    (
        "inbox/public.rs",
        "writer",
        "a line from the calendar taken off before the inbox received comments itself stays off",
    ),
    (
        "inbox/replies/outcome.rs",
        "outreach",
        "a campaign's message goes out by the inbox's own way and is written as outreach's",
    ),
    (
        "results/watch.rs",
        "social",
        "a removed module has no numbers to watch",
    ),
    (
        "results/watch.rs",
        "ads",
        "a removed module has no numbers to watch",
    ),
    (
        "knowledge/notes.rs",
        "content",
        "a removed studio is asked for no post",
    ),
    (
        "results/reviews.rs",
        "strategy",
        "a removed knowledge base takes no lesson back",
    ),
];

/// The functions that take a module's name: the flow's and the registry's.
const ASKS: &[&str] = &[
    "hears",
    "hears_from",
    "refuse_if_off",
    "off",
    "arrived",
    "reaching",
    "recent_from",
    "waiting_for",
    "to_take_in",
    "brought",
    "put_builtin",
    "installed",
    "installed_in",
    "is_cut",
    "assign_from",
    "speaker",
];

/// Jeeta's own modules, the constant under which a file keeps the writer of its rows, and one
/// module's name taken from its own code (`pool::MODULE`).
const MODULES: &[&str] = &[
    "writer",
    "another's",
    "inbox",
    "strategy",
    "results",
    "ideas",
    "content",
    "social",
    "ads",
    "materials",
    "prospects",
    "outreach",
    "calls",
    "design",
    "sales",
];

#[derive(Default)]
struct Names {
    found: BTreeSet<String>,
    cuts: bool,
}

/// The modules an argument names: `modules::ADS`, `"ads"`, or either inside an `if`.
struct InArg<'a>(&'a mut BTreeSet<String>);
impl<'ast> Visit<'ast> for InArg<'_> {
    fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
        let mut names = p.path.segments.iter().rev().map(|s| s.ident.to_string());
        if let Some(id) = names.next() {
            if id == "MODULE" && names.next().is_some() {
                // The name another module's code keeps for itself.
                self.0.insert("another's".into());
            }
            if id.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
                self.0.insert(id.to_lowercase());
            }
        }
    }
    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        self.0.insert(s.value());
    }
}

impl Names {
    fn call(&mut self, name: &str, args: &syn::punctuated::Punctuated<syn::Expr, syn::Token![,]>) {
        if !ASKS.contains(&name) {
            return;
        }
        self.cuts |= name == "is_cut";
        // `put_builtin`'s fourth argument on is the record itself.
        for arg in args.iter().take(5) {
            InArg(&mut self.found).visit_expr(arg);
        }
    }
}

impl<'ast> Visit<'ast> for Names {
    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = &*c.func
            && let Some(last) = p.path.segments.last()
        {
            self.call(&last.ident.to_string(), &c.args);
        }
        syn::visit::visit_expr_call(self, c);
    }
    fn visit_expr_method_call(&mut self, c: &'ast syn::ExprMethodCall) {
        self.call(&c.method.to_string(), &c.args);
        syn::visit::visit_expr_method_call(self, c);
    }
}

fn names_in(source: &str) -> Names {
    let mut names = Names::default();
    names.visit_file(&syn::parse_file(source).unwrap());
    names.found.retain(|n| MODULES.contains(&n.as_str()));
    names
}

#[test]
fn no_module_looks_another_up_by_name() {
    let mut wrong = Vec::new();
    let mut used = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for (path, source) in rust_sources_in(&workspace_dir().join("crates/jt_app")) {
        let path = path.to_string_lossy().replace('\\', "/");
        let Some((_, file)) = path.split_once("src/usecases/") else {
            continue;
        };
        let names = names_in(&source);
        if names.cuts && !["flow.rs", "modules.rs", "topics.rs"].contains(&file) {
            wrong.push(format!("{file}: asks after a line between two modules"));
        }
        if MAP.iter().any(|(f, _)| *f == file) {
            continue;
        }
        let Some((at, own)) = OWNERS.iter().find(|(at, _)| file.starts_with(at)) else {
            if !names.found.is_empty() {
                wrong.push(format!(
                    "{file}: names {:?}, and no module is said to own it (`OWNERS`)",
                    names.found
                ));
            }
            continue;
        };
        seen.insert(*at);
        for name in names.found.iter().filter(|n| !own.contains(&n.as_str())) {
            match ALLOWED.iter().find(|(f, n, _)| *f == file && n == name) {
                Some(a) => {
                    used.insert((a.0, a.1));
                }
                None => wrong.push(format!("{file}: names the module `{name}`")),
            }
        }
    }
    wrong.extend(
        OWNERS
            .iter()
            .filter(|(at, _)| !seen.contains(at))
            .map(|(at, _)| format!("{at}: no such file")),
    );
    wrong.extend(
        ALLOWED
            .iter()
            .filter(|(f, n, _)| !used.contains(&(*f, *n)))
            .map(|(f, n, _)| format!("{f}: `{n}` is allowed and no longer named")),
    );
    assert!(
        wrong.is_empty(),
        "ask for the type on the module's own input (`flow::hears`, `flow::arrived`):\n{}",
        wrong.join("\n")
    );
}

/// The reader sees what it is meant to refuse.
#[test]
fn a_named_module_is_seen() {
    let names = names_in(
        r#"async fn f() {
            flow::hears(reg, modules::SOCIAL, kind::POST)?;
            flow::arrived(r, if a { modules::ADS } else { "inbox" }, &[], t, 1).await?;
            hears_from(r, MODULE, kind::LEAD, pool::MODULE).await?;
            registry.is_cut("ideas", "content");
            other("sales");
        }"#,
    );
    let want = ["ads", "another's", "content", "ideas", "inbox", "social"].map(str::to_owned);
    assert_eq!(names.found, BTreeSet::from(want));
    assert!(names.cuts);
}
