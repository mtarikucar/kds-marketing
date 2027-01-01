//! Agent-written JavaScript in QuickJS over one workspace's records in SQLite, inside the closed
//! process ([`crate::cage`]).
//!
//! The code has no clock of its own to wait on, no network, no files and no other workspace: only
//! the two functions given to it here, `__sql` (its own records) and `__jeeta` (a Jeeta tool its
//! owner approved, read only). It runs under a time and a memory limit, so a loop that never ends
//! ends here. What a run may keep is the caller's decision: nothing is committed by this file.

use std::cell::{Cell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::{AT, Module as Boxed, Step};
use rquickjs::loader::{BuiltinLoader, BuiltinResolver};
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx as Js, Function, Module, Runtime};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value, json};

use crate::job::{ASKS, MAX_DATA, TIME, Table};

const RUNNER: &str = include_str!("runner.js");
const MEMORY: usize = 64 << 20;
/// As WebAssembly every call also stands on the stack of the engine outside, which is smaller.
const STACK: usize = if cfg!(target_os = "wasi") {
    96 << 10
} else {
    1 << 20
};
/// What SQLite may take: the records twice over, for while they grow.
const HEAP: usize = 3 * MAX_DATA;
const PAGE: usize = 4096;
const MAX_ROWS: usize = 5_000;
/// The table that remembers which steps built the records; agent code cannot touch it, nor any
/// table whose name starts with `_`.
const STEPS: &str =
    "create table if not exists _migrations(id text primary key, sql text not null)";

/// Asks Jeeta for something on the running code's behalf (`module`, tool, arguments); blocks until
/// it is answered.
pub type Reader = Rc<dyn Fn(&str, &str, Value) -> Result<Value, String>>;

/// No Jeeta behind the box: for reading code and for its tests.
pub fn no_reader() -> Reader {
    Rc::new(|_, _, _| Err("Jeeta cannot be read here".into()))
}

/// The records of a workspace's modules.
pub struct Records(Rc<RefCell<Connection>>);

impl Records {
    /// The records kept as `data`; empty: of a workspace whose modules have written nothing.
    pub fn load(data: &[u8]) -> Result<Records, String> {
        let open = || -> rusqlite::Result<Connection> {
            let mut conn = Connection::open_in_memory()?;
            if !data.is_empty() {
                conn.deserialize_read_exact(rusqlite::MAIN_DB, data, data.len(), false)?;
            }
            conn.execute_batch(&format!(
                "pragma hard_heap_limit={HEAP}; pragma max_page_count={}; pragma trusted_schema=off; pragma temp_store=memory;{STEPS}",
                MAX_DATA / PAGE
            ))?;
            Ok(conn)
        };
        open()
            .map(|conn| Records(Rc::new(RefCell::new(conn))))
            .map_err(|e| format!("The records could not be opened: {e}"))
    }

    /// What moves when anything here is written.
    pub fn mark(&self) -> Result<(u64, i64), String> {
        let conn = self.0.borrow();
        let schema = conn.query_row("pragma schema_version", [], |r| r.get(0));
        Ok((conn.total_changes(), schema.map_err(|e| e.to_string())?))
    }

    /// The records as they are now, to be kept.
    pub fn dump(&self) -> Result<Vec<u8>, String> {
        let mut conn = self.0.borrow_mut();
        let data = conn
            .serialize(rusqlite::MAIN_DB)
            .map_err(|e| e.to_string())?;
        Ok(data.to_vec())
    }

    /// Runs `work` and keeps what it wrote only when it succeeds and `keep` says so.
    pub fn within<T>(
        &self,
        keep: bool,
        work: impl FnOnce(&Records) -> Result<T, String>,
    ) -> Result<T, String> {
        let sql = |text: &str| {
            self.0
                .borrow()
                .execute_batch(text)
                .map_err(|e| e.to_string())
        };
        sql("begin immediate")?;
        let out = work(self);
        // SQLite ends the transaction itself when the records are full, also when the code went
        // on as if nothing had happened.
        if self.0.borrow().is_autocommit() {
            return out.and(Err(
                "The space kept for records is full (database is full)".into()
            ));
        }
        sql(if keep && out.is_ok() {
            "commit"
        } else {
            "rollback"
        })?;
        out
    }

    /// Applies the steps that have not run, inside the caller's transaction.
    pub fn migrate(&self, key: &str, steps: &[Step]) -> Result<Vec<String>, String> {
        let mut ran = Vec::new();
        for step in steps {
            if !step.id.starts_with(&format!("{key}-")) {
                return Err(format!(
                    "A step's id must start with \"{key}-\": {}",
                    step.id
                ));
            }
            let old: Option<String> = self
                .0
                .borrow()
                .query_row("select sql from _migrations where id=?", [&step.id], |r| {
                    r.get(0)
                })
                .ok();
            match old {
                Some(sql) if sql == step.sql => continue,
                Some(_) => {
                    return Err(format!(
                        "A step that has run cannot be changed, add a new one: {}",
                        step.id
                    ));
                }
                None => {}
            }
            self.guarded(|c| c.execute_batch(&step.sql))
                .map_err(|e| format!("{}: {e}", step.id))?;
            self.0
                .borrow()
                .execute("insert into _migrations values(?,?)", [&step.id, &step.sql])
                .map_err(|e| e.to_string())?;
            ran.push(step.id.clone());
        }
        Ok(ran)
    }

    fn guarded<T>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        guard(&self.0)?;
        let out = work(&self.0.borrow());
        unguard(&self.0)?;
        out.map_err(|e| e.to_string())
    }

    /// Every table with its columns and how many rows it has.
    pub fn shape(&self) -> Result<Vec<Table>, String> {
        let read = || -> rusqlite::Result<_> {
            let names: Vec<String> = self.0.borrow().prepare("select name from sqlite_master where type='table' and substr(name,1,1)<>'_' and substr(name,1,7)<>'sqlite_' order by name")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            names
                .into_iter()
                .map(|name| {
                    let quoted = quoted(&name);
                    let columns = self
                        .0
                        .borrow()
                        .prepare(&format!("pragma table_info({quoted})"))?
                        .query_map([], |r| r.get(1))?
                        .collect::<Result<Vec<String>, _>>()?;
                    let rows = self.0.borrow().query_row(
                        &format!("select count(*) from {quoted}"),
                        [],
                        |r| r.get(0),
                    )?;
                    Ok((name, columns, rows))
                })
                .collect()
        };
        read().map_err(|e| e.to_string())
    }

    /// A mark of every row of `tables`, sorted, table by table.
    pub fn rows(&self, tables: &[Table]) -> Result<Vec<Vec<u64>>, String> {
        let conn = self.0.borrow();
        let read = |(name, columns, _): &Table| -> rusqlite::Result<Vec<u64>> {
            let columns: Vec<String> = columns.iter().map(|c| quoted(c)).collect();
            let text = format!("select {} from {}", columns.join(","), quoted(name));
            let mut statement = conn.prepare(&text)?;
            let mut rows = statement.query([])?;
            let mut marks = Vec::new();
            while let Some(row) = rows.next()? {
                let mut mark = DefaultHasher::new();
                for i in 0..columns.len() {
                    match row.get_ref(i)? {
                        ValueRef::Null => 0_u8.hash(&mut mark),
                        ValueRef::Integer(n) => (1_u8, n).hash(&mut mark),
                        ValueRef::Real(n) => (2_u8, n.to_bits()).hash(&mut mark),
                        ValueRef::Text(t) => (3_u8, t).hash(&mut mark),
                        ValueRef::Blob(b) => (4_u8, b).hash(&mut mark),
                    }
                }
                marks.push(mark.finish());
            }
            marks.sort_unstable();
            Ok(marks)
        };
        tables
            .iter()
            .map(|t| read(t).map_err(|e| e.to_string()))
            .collect()
    }

    /// The tables of `before`, still there with all their columns, of whose `rows` some are not
    /// as they were; and how many.
    pub fn changed(
        &self,
        before: &[Table],
        after: &[Table],
        rows: &[Vec<u64>],
    ) -> Result<Vec<(String, usize)>, String> {
        let stands = |t: &Table| {
            let now = after.iter().find(|(name, ..)| *name == t.0);
            now.is_some_and(|(_, columns, _)| t.1.iter().all(|c| columns.contains(c)))
        };
        let (tables, rows): (Vec<Table>, Vec<&Vec<u64>>) = before
            .iter()
            .cloned()
            .zip(rows)
            .filter(|(t, _)| stands(t))
            .unzip();
        let now = self.rows(&tables)?;
        let gone = |old: &[u64], now: &[u64]| {
            let mut now = now.iter().peekable();
            let there = |mark: &&u64| -> bool {
                while now.next_if(|n| n < mark).is_some() {}
                now.next_if(|n| n == mark).is_some()
            };
            old.len() - old.iter().filter(there).count()
        };
        Ok(tables
            .into_iter()
            .zip(rows.into_iter().zip(&now))
            .map(|((name, ..), (old, now))| (name, gone(old, now)))
            .filter(|(_, n)| *n > 0)
            .collect())
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Agent SQL reaches its own tables and nothing else: no other file, no settings, no ending the
/// transaction it runs in, no table of ours.
fn allowed(ctx: AuthContext<'_>) -> Authorization {
    let ours = |table: &str| table.starts_with('_');
    let refuse = match ctx.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::CreateVtable { .. }
        // What would go on acting after the step or the run that made it.
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::Unknown { .. } => true,
        AuthAction::Insert { table_name }
        | AuthAction::Delete { table_name }
        | AuthAction::Update { table_name, .. }
        | AuthAction::Read { table_name, .. }
        | AuthAction::CreateTable { table_name }
        | AuthAction::DropTable { table_name }
        | AuthAction::AlterTable { table_name, .. } => ours(table_name),
        AuthAction::CreateView { view_name } | AuthAction::DropView { view_name } => {
            ours(view_name)
        }
        AuthAction::Function { function_name } => {
            matches!(
                function_name,
                "load_extension" | "writefile" | "readfile" | "randomblob" | "zeroblob"
            )
        }
        _ => false,
    };
    if refuse {
        Authorization::Deny
    } else {
        Authorization::Allow
    }
}
/// Agent-written SQL runs only between these two; a guard that could not be set stops the run.
fn guard(conn: &RefCell<Connection>) -> Result<(), String> {
    let set = conn.borrow_mut().authorizer(Some(allowed));
    set.map_err(|e| e.to_string())
}
fn unguard(conn: &RefCell<Connection>) -> Result<(), String> {
    let set = conn
        .borrow_mut()
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    set.map_err(|e| e.to_string())
}

fn bind(value: &Value) -> Result<Sql, String> {
    Ok(match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0)), Sql::Integer),
        Value::String(s) => Sql::Text(s.clone()),
        _ => return Err("SQL takes no object or list; write it with JSON.stringify".into()),
    })
}

fn query(conn: &Connection, mode: &str, text: &str, args: &str) -> Result<Value, String> {
    let args: Vec<Value> = serde_json::from_str(args).map_err(|e| e.to_string())?;
    let args = args.iter().map(bind).collect::<Result<Vec<_>, _>>()?;
    let run = || -> rusqlite::Result<Value> {
        let mut statement = conn.prepare(text)?;
        if mode != "all" {
            // A write that also answers rows (`returning`) is stepped to its end.
            let changed = if statement.column_count() > 0 {
                let mut rows = statement.query(params_from_iter(args))?;
                while rows.next()?.is_some() {}
                drop(rows);
                conn.changes() as usize
            } else {
                statement.execute(params_from_iter(args))?
            };
            return Ok(if mode == "insert" {
                json!(conn.last_insert_rowid())
            } else {
                json!(changed)
            });
        }
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let mut rows = statement.query(params_from_iter(args))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            if out.len() >= MAX_ROWS {
                break;
            }
            let mut item = Map::new();
            for (i, name) in names.iter().enumerate() {
                item.insert(
                    name.clone(),
                    match row.get_ref(i)? {
                        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                        ValueRef::Integer(n) => json!(n),
                        ValueRef::Real(n) => json!(n),
                        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    },
                );
            }
            out.push(Value::Object(item));
        }
        Ok(Value::Array(out))
    };
    run().map_err(|e| e.to_string())
}

/// Every module of the workspace as one piece of source: the list the runner walks.
fn sources(modules: &[Boxed], with_tests: bool) -> (Vec<(String, String)>, String) {
    let mut files = Vec::new();
    let (mut head, mut list, mut tests) = (String::new(), String::new(), String::new());
    for (i, m) in modules.iter().enumerate() {
        files.push((format!("box:module{i}"), m.code.clone()));
        head += &format!("import m{i} from \"box:module{i}\";\n");
        list += &format!("[{}, m{i}],", json!(m.key));
        if with_tests && !m.tests.trim().is_empty() {
            files.push((format!("box:tests{i}"), m.tests.clone()));
            head += &format!("import * as t{i} from \"box:tests{i}\";\n");
            tests += &format!(
                "...Object.entries(t{i}).map(([n, f]) => [{}, n, f]),",
                json!(m.key)
            );
        }
    }
    (
        files,
        format!("{head}export const list = [{list}];\nexport const tests = [{tests}];\n"),
    )
}

/// Runs one operation of the runner over `modules` with `records`. Whatever it wrote is still in
/// the caller's transaction.
pub fn operate(
    records: &Records,
    modules: &[Boxed],
    with_tests: bool,
    op: &str,
    args: &Value,
    reader: &Reader,
) -> Result<Value, String> {
    let begun = Instant::now();
    let until = Arc::new(AtomicU64::new(TIME.as_millis() as u64));
    let late = {
        let until = Arc::clone(&until);
        move || begun.elapsed().as_millis() as u64 > until.load(Ordering::Relaxed)
    };
    let conn = &records.0;
    conn.borrow_mut()
        .progress_handler(2_000, Some(late.clone()))
        .map_err(|e| e.to_string())?;
    guard(conn)?;
    let done = engine(
        conn,
        modules,
        with_tests,
        op,
        args,
        reader,
        &until,
        late.clone(),
    );
    unguard(conn)?;
    conn.borrow_mut()
        .progress_handler(0, None::<fn() -> bool>)
        .map_err(|e| e.to_string())?;
    if late() {
        return Err(format!(
            "The code did not finish in {} seconds and was stopped",
            TIME.as_secs()
        ));
    }
    done
}

#[allow(clippy::too_many_arguments)]
fn engine(
    conn: &Rc<RefCell<Connection>>,
    modules: &[Boxed],
    with_tests: bool,
    op: &str,
    args: &Value,
    reader: &Reader,
    until: &Arc<AtomicU64>,
    late: impl Fn() -> bool + Send + 'static,
) -> Result<Value, String> {
    let ours = |e: rquickjs::Error| format!("The code could not be run: {e}");
    let runtime = Runtime::new().map_err(ours)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    runtime.set_interrupt_handler(Some(Box::new(late)));
    let (files, list) = sources(modules, with_tests);
    let (mut resolver, mut loader) = (BuiltinResolver::default(), BuiltinLoader::default());
    for (name, code) in files.into_iter().chain([("box:code".to_owned(), list)]) {
        resolver.add_module(name.clone());
        loader.add_module(name, code);
    }
    runtime.set_loader(resolver, loader);
    let context = Context::full(&runtime).map_err(ours)?;
    context.with(|js: Js<'_>| {
        let globals = js.globals();
        let conn = Rc::clone(conn);
        let sql = Function::new(
            js.clone(),
            move |js: Js<'_>, mode: String, text: String, args: String| {
                answer(&js, query(&conn.borrow(), &mode, &text, &args))
            },
        )
        .map_err(ours)?;
        let (reader, until, asked) = (Rc::clone(reader), Arc::clone(until), Cell::new(0));
        let jeeta = Function::new(
            js.clone(),
            move |js: Js<'_>, module: String, tool: String, args: String| {
                asked.set(asked.get() + 1);
                if asked.get() > ASKS {
                    return answer(
                        &js,
                        Err(format!("One run may read Jeeta at most {ASKS} times")),
                    );
                }
                let begun = Instant::now();
                let read = serde_json::from_str(&args)
                    .map_err(|e| e.to_string())
                    .and_then(|args| reader(&module, &tool, args));
                until.fetch_add(begun.elapsed().as_millis() as u64, Ordering::Relaxed);
                answer(&js, read)
            },
        )
        .map_err(ours)?;
        globals.set("__sql", sql).map_err(ours)?;
        globals.set("__jeeta", jeeta).map_err(ours)?;
        let run = || -> rquickjs::Result<String> {
            Module::evaluate(js.clone(), "box:runner", RUNNER)?.finish::<()>()?;
            let call: Function = globals.get("__op")?;
            call.call((op, args.to_string()))
        };
        let out = run().catch(&js).map_err(|e| said(&e))?;
        serde_json::from_str(&out).map_err(|e| e.to_string())
    })
}

/// A host function's answer: JSON text, or an error thrown inside the code with these words.
fn answer(js: &Js<'_>, out: Result<Value, String>) -> rquickjs::Result<String> {
    out.map(|v| v.to_string())
        .map_err(|e| rquickjs::Exception::throw_message(js, &e))
}

/// An error in the words of the code that threw it, with where it was thrown.
fn said(e: &CaughtError<'_>) -> String {
    match e {
        CaughtError::Exception(x) => {
            let at = x.stack().and_then(|s| {
                s.lines()
                    .find(|l| l.contains("box:module") || l.contains("box:tests"))
                    .map(|l| l.trim().trim_start_matches("at ").to_owned())
            });
            let message = x.message().unwrap_or_else(|| "unknown error".into());
            at.map_or(message.clone(), |at| format!("{message}{AT}{at}"))
        }
        // With no memory left even for the error, the engine throws null.
        CaughtError::Value(v) if v.is_null() => "out of memory, or null was thrown".into(),
        other => other.to_string(),
    }
}
