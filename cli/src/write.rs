//! Write commands (notes/cli.md One call): each applies to a `Write`, so a
//! single command and a `write` script line share one implementation.

use crate::args::{CreateArgs, ExpiryFlags, FireArgs, OpArgs, RmArgs, ScriptCmd, ScriptLine, SetArgs, WriteFlags};
use crate::text::{self, PStep};
use crate::{Ctx, parse_dur, parse_ts, usage};
use clap::Parser;
use osis::{AnyKey, Aspect, Key, Path, PurgeBy, Shape, Step, Tid, Time, Value, WriteAt};
use std::ops::Range;

/// What a write command produced.
#[derive(Default)]
pub struct Did {
    /// Tids bound by `create` (name, tid); the unnamed one of a single command is "".
    pub created: Vec<(String, Tid)>,
}

/// Parses a path (empty: the whole aspect). `[n]` on an untyped position: for a read, a list index if the saved value
/// there is a list, else a map key; for a write (`write: true`), a map key, and an error when
/// the saved value there is a list (untyped lists take no index writes) or when this script
/// already wrote the aspect (its pending state is invisible, so the saved one cannot decide).
pub fn path(ctx: &mut Ctx<'_>, t: Tid, key: &Aspect<Value>, s: &str, write: bool) -> anyhow::Result<Path> {
    let al = |w: &str| ctx.alias(w);
    let ty = type_of(&AnyKey::Aspect(key.clone()));
    let steps = text::parse_path(s, ty.as_ref(), &al).map_err(|e| usage(format!("bad path {s:?}: {e}")))?;
    let mut out = Vec::new();
    let mut cur: Option<Option<Value>> = None;
    for st in steps {
        let step = match st {
            PStep::Step(s) => s,
            PStep::IndexOrKey(i) => {
                if write && (ctx.pending.contains(&(t, key.name().as_str().to_string())) || ctx.pending.contains(&(t, String::new()))) {
                    return Err(usage(format!("[{i}] on untyped {} written earlier in this script: list index or map key is unknown (register a schema, or write in a separate step)", key.name().as_str())));
                }
                if cur.is_none() {
                    let AnyKey::Aspect(untyped) = AnyKey::untyped(&key.name()) else { return Err(usage("a signal has no value")) };
                    cur = Some(ctx.db.at(t, untyped).get()?);
                }
                let here = cur.as_ref().and_then(|v| v.as_ref()).and_then(|v| osis_schema::value_at(v, &Path(out.clone())));
                match here {
                    Some(Value::List(_)) if write => return Err(usage(format!("[{i}]: {} is an untyped list; index writes need a schema (--schema)", key.name().as_str()))),
                    Some(Value::List(_)) => Step::Index(usize::try_from(i).map_err(|_| usage("bad index"))?),
                    _ => Step::Key(Value::Int(i)),
                }
            }
        };
        out.push(step);
    }
    Ok(Path(out))
}

/// The type a registered schema gives `key`'s values.
pub fn type_of(key: &AnyKey) -> Option<Shape> {
    key.value_type().map(|t| t.shape())
}

/// The type it gives what is at a path in them.
pub fn type_at(key: &AnyKey, p: &Path) -> Option<Shape> {
    key.value_type()?.at(p).map(|t| t.shape())
}

fn ends(e: &ExpiryFlags) -> anyhow::Result<Option<Time>> {
    Ok(match (&e.expires_in, &e.expires_at) {
        (Some(d), _) => Some(crate::in_time(parse_dur(d)?)),
        (_, Some(t)) => Some(Time(parse_ts(t)?)),
        _ => None,
    })
}

fn with_flags<'w, 'd, K: Key>(mut a: WriteAt<'w, 'd, K>, f: &WriteFlags) -> anyhow::Result<WriteAt<'w, 'd, K>> {
    if let Some(v) = &f.purge_by {
        a = a.purge_by(purge_by(v)?);
    }
    let e = ends(&f.e)?;
    if e.is_some() || f.no_expiry {
        a = a.ends(e);
    }
    if let Some(on) = f.purge_on_replace {
        a = a.purge_on_replace(on);
    }
    Ok(a)
}

/// A `--purge-by` word.
pub fn purge_by(v: &str) -> anyhow::Result<PurgeBy> {
    PurgeBy::ALL.into_iter().find(|p| p.name() == v).ok_or_else(|| usage(format!("--purge-by: one of {} (got {v:?})", PurgeBy::ALL.map(PurgeBy::name).join(", "))))
}

fn range(s: &str) -> anyhow::Result<Range<usize>> {
    let (a, b) = s.split_once("..").ok_or_else(|| usage(format!("expected a range A..B, got {s:?}")))?;
    let n = |x: &str| x.parse::<usize>().map_err(|_| usage(format!("bad range {s:?}")));
    let (a, b) = (n(a)?, n(b)?);
    if b < a {
        return Err(usage(format!("bad range {s:?}")));
    }
    Ok(a..b)
}

pub fn create(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, a: &CreateArgs, did: &mut Did) -> anyhow::Result<()> {
    let admin = match &a.admin {
        Some(o) => ctx.actor(o)?,
        None => ctx.me()?,
    };
    if !a.pairs.len().is_multiple_of(2) {
        return Err(usage("create takes AK VALUE pairs"));
    }
    let place = match &a.in_ {
        Some(h) => ctx.tid(h)?,
        None if ctx.node().is_ok_and(|n| n == admin) => ctx.db.node_root(),
        None => ctx.home()?,
    };
    let t = w.create(admin, ends(&a.e)?)?;
    // a thing is minted only where something holds it (spec/sync-set.md §2 Minting a thing)
    w.at(place, osis::core::HOLDS).add(&osis::Strong(t))?;
    for pair in a.pairs.chunks(2) {
        let key = ctx.aspect_key(&pair[0])?;
        let v = ctx.value(&pair[1], type_of(&AnyKey::Aspect(key.clone())).as_ref())?;
        w.at(t, key).set(&v)?;
    }
    if let Some(n) = &a.as_ {
        ctx.vars.insert(n.clone(), t);
    }
    did.created.push((a.as_.clone().unwrap_or_default(), t));
    Ok(())
}

fn set(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, a: &SetArgs) -> anyhow::Result<()> {
    let t = ctx.tid(&a.t)?;
    let key = ctx.aspect_key(&a.ak)?;
    if a.stream {
        let p = match a.rest.as_slice() {
            [] => Path::root(),
            [p] => path(ctx, t, &key, p, true)?,
            _ => return Err(usage("--stream takes [PATH] and the value on stdin")),
        };
        let mut b = Vec::new();
        ctx.stdin.read_to_end(&mut b)?;
        let v = match type_at(&AnyKey::Aspect(key.clone()), &p) {
            Some(Shape::Text | Shape::String) => Value::Str(String::from_utf8(b).map_err(|_| usage("not UTF-8"))?),
            _ => Value::Bytes(b),
        };
        with_flags(w.at(t, key.clone()), &a.w)?.path::<Value>(p).set(&v)?;
        return Ok(());
    }
    let (p, val) = match a.rest.as_slice() {
        [v] => (Path::root(), v),
        [p, v] => (path(ctx, t, &key, p, true)?, v),
        _ => return Err(usage("expected [PATH] VALUE")),
    };
    let pt = type_at(&AnyKey::Aspect(key.clone()), &p);
    let v = ctx.value(val, pt.as_ref())?;
    with_flags(w.at(t, key.clone()), &a.w)?.path::<Value>(p).set(&v)?;
    Ok(())
}

fn fire(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, a: &FireArgs) -> anyhow::Result<()> {
    let t = ctx.tid(&a.t)?;
    let key = ctx.signal_key(&a.ak)?;
    let v = ctx.value(&a.value, type_of(&AnyKey::Signal(key.clone())).as_ref())?;
    let at = with_flags(w.at(t, key.clone()), &a.w)?;
    match &a.replaces {
        Some(c) => at.replace(crate::cmd::parse_id(c)?, &v)?,
        None => at.fire(&v)?,
    }
    Ok(())
}

fn rm(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, a: &RmArgs) -> anyhow::Result<()> {
    let t = ctx.tid(&a.t)?;
    let key = ctx.aspect_key(&a.ak)?;
    let p = path(ctx, t, &key, a.path.as_deref().unwrap_or(""), true)?;
    w.at(t, key).path::<Value>(p).remove()?;
    Ok(())
}

fn op(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, a: &OpArgs) -> anyhow::Result<()> {
    let t = ctx.tid(&a.t)?;
    let key = ctx.aspect_key(&a.ak)?;
    let p = path(ctx, t, &key, &a.path, true)?;
    let pt = type_at(&AnyKey::Aspect(key.clone()), &p);
    let et = pt.as_ref().and_then(text::element_type);
    let ety = et.as_ref();
    let args = &a.args;
    let n = |k: usize| -> anyhow::Result<()> {
        if args.len() == k { Ok(()) } else { Err(usage(format!("{} takes {k} argument(s)", a.op))) }
    };
    let pw = with_flags(w.at(t, key.clone()), &a.w)?.path::<Value>(p);
    match a.op.as_str() {
        "move" => {
            n(2)?;
            pw.move_range(range(&args[0])?, args[1].parse().map_err(|_| usage(format!("bad index {:?}", args[1])))?)?
        }
        "splice" => {
            if args.is_empty() {
                return Err(usage("splice A..B [V...]"));
            }
            let r = range(&args[0])?;
            if args.len() == 1 {
                pw.splice(r, &if matches!(pt, Some(Shape::Text)) { Value::Str(String::new()) } else { Value::List(Vec::new()) })?
            } else if matches!(pt, Some(Shape::Text)) {
                n(2)?;
                let s = ctx.arg_text(&args[1])?;
                let s = if s.starts_with('"') {
                    match text::parse(&s, None, &text::no_aliases) {
                        Ok(Value::Str(s)) => s,
                        _ => return Err(usage("splice text: a string")),
                    }
                } else {
                    s
                };
                pw.splice(r, &Value::Str(s))?
            } else {
                let vs = args[1..].iter().map(|v| ctx.value(v, ety)).collect::<anyhow::Result<Vec<_>>>()?;
                pw.splice(r, &Value::List(vs))?
            }
        }
        "add" => {
            n(1)?;
            pw.add(&ctx.value(&args[0], ety)?)?
        }
        other => return Err(usage(format!("unknown op {other:?}"))),
    }
    Ok(())
}

/// Applies one write command to the `Write`.
pub fn apply(ctx: &mut Ctx<'_>, w: &mut osis::Write<'_>, c: &ScriptCmd, did: &mut Did) -> anyhow::Result<()> {
    match c {
        ScriptCmd::Create(a) => create(ctx, w, a, did),
        ScriptCmd::Set(a) => set(ctx, w, a),
        ScriptCmd::Fire(a) => fire(ctx, w, a),
        ScriptCmd::Rm(a) => rm(ctx, w, a),
        ScriptCmd::Op(a) => op(ctx, w, a),
    }?;
    // Record what this script wrote (path resolution must not trust the saved state there).
    let touched = match c {
        ScriptCmd::Set(SetArgs { t, ak, .. }) | ScriptCmd::Rm(RmArgs { t, ak, .. }) | ScriptCmd::Op(OpArgs { t, ak, .. }) => {
            Some((ctx.tid(t)?, ak.clone()))
        }
        ScriptCmd::Create(_) => did.created.last().map(|(_, t)| (*t, String::new())),
        _ => None,
    };
    ctx.pending.extend(touched);
    Ok(())
}

/// Splits a script line into arguments: whitespace separates, except inside quotes and
/// brackets, so a value is one argument with its quotes kept (`set $a x:y.0 {a: "b c"}`). A
/// token wholly in single quotes loses them (`''` is the empty path).
pub fn split_line(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut depth, mut in_str, mut esc, mut in_single, mut started) = (0usize, false, false, false, false);
    for c in line.chars() {
        if in_str {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        if in_single {
            cur.push(c);
            if c == '\'' {
                in_single = false;
            }
            continue;
        }
        match c {
            c if c.is_whitespace() && depth == 0 => {
                if started {
                    out.push(unquote_single(std::mem::take(&mut cur)));
                    started = false;
                }
                continue;
            }
            '"' => in_str = true,
            '\'' => in_single = true,
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        cur.push(c);
        started = true;
    }
    if in_str || in_single || depth > 0 {
        return Err("unbalanced quotes or brackets".into());
    }
    if started {
        out.push(unquote_single(cur));
    }
    Ok(out)
}

fn unquote_single(s: String) -> String {
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') && s.matches('\'').count() == 2 { s[1..s.len() - 1].to_string() } else { s }
}

/// Parses a `write` script: one command per line, `#` comments, blank lines skipped.
pub fn script(text: &str) -> anyhow::Result<Vec<(usize, ScriptCmd)>> {
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let words = split_line(l).map_err(|e| usage(format!("line {}: {e}", i + 1)))?;
        let parsed = ScriptLine::try_parse_from(words).map_err(|e| usage(format!("line {}: {}", i + 1, e.render().to_string().lines().next().unwrap_or("").trim_start_matches("error: "))))?;
        out.push((i + 1, parsed.cmd));
    }
    Ok(out)
}
