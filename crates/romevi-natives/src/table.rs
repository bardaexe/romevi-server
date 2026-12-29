// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The table of the supported build's natives (`data/natives.tsv`) and its domains.

use super::call::RESULT_CELLS;
use super::kinds::{Kind, Native, Parameter};
use super::known::{IdHasher, Known};
use super::layout::{OUT_BYTES, parse_column};
use super::pools::{self, PoolHandle};
use super::search::squash;
use std::{collections::HashMap, hash::BuildHasherDefault, sync::LazyLock};

pub struct Table {
    pub(super) natives: Vec<Native>,
    pub(super) by_hash: HashMap<u64, usize, BuildHasherDefault<IdHasher>>,
    pub(super) by_name: HashMap<String, usize>,
    /// The callable natives by their one name, exactly as the table writes it.
    pub(super) by_exact: HashMap<&'static str, usize>,
    /// The domains: the namespace's Lua name (`Ped`), the namespace (`PED`), and its callable
    /// natives, in the table's order.
    pub(super) domains: Vec<Domain>,
}

/// One of the game's namespaces as scripts name it: `Native.Ped`.
pub struct Domain {
    /// `Ped`: the namespace with its first letter in upper case and the rest in lower case.
    pub name: String,
    /// `PED`, as the table writes it.
    pub namespace: &'static str,
    pub(super) natives: Vec<usize>,
}

/// The Lua name of a namespace: `PED` is `Ped`, `SHAPETEST` is `Shapetest`.
pub fn domain_name(namespace: &str) -> String {
    let lower = namespace.to_ascii_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

impl Domain {
    /// Its callable natives.
    pub fn natives<'a>(&'a self, table: &'a Table) -> impl Iterator<Item = &'a Native> + 'a {
        self.natives.iter().map(|index| &table.natives[*index])
    }
}

/// One line of `natives.tsv`, read; `bad` says which line was wrong.
fn read_line(line: &'static str, bad: &dyn Fn(&str) -> String) -> Result<Native, String> {
    let mut fields: Vec<&'static str> = line.split('\t').collect();
    // The pools column is written only on rows that have entries.
    if fields.len() == TEN_COLUMNS {
        fields.push("");
    }
    let [
        hash,
        offset,
        namespace,
        name,
        confidence,
        returns,
        parameters,
        aliases,
        flags,
        layouts,
        pool_column,
    ] = fields[..]
    else {
        return Err(bad("ten or eleven columns are expected"));
    };
    if !FLAGS.contains(&flags) {
        return Err(bad("the flags: empty, `deny` or `framework-only`"));
    }
    let hash = u64::from_str_radix(hash, 16).map_err(|_| bad("the hash"))?;
    let offset = u64::from_str_radix(offset, 16).map_err(|_| bad("the handler"))?;
    let mut parameters = parameters
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|parameter| {
            let (name, written) = parameter.split_once(':')?;
            Some(Parameter {
                name,
                written,
                kind: Kind::of(written),
                layout: None,
            })
        })
        .collect::<Option<Vec<Parameter>>>()
        .ok_or_else(|| bad("a parameter"))?;
    give_layouts(&mut parameters, layouts, bad)?;
    let pools = pool_handles(&parameters, pool_column, bad)?;
    let (kind, cells) = match returns.split_once('/') {
        Some((kind, cells)) => (kind, Some(cells.parse().map_err(|_| bad("the result"))?)),
        None => (returns, None),
    };
    let result = (kind != "void").then(|| Kind::of(kind));
    let result_cells = cells.unwrap_or(result.map_or(0, Kind::cells));
    if result_cells > RESULT_CELLS {
        return Err(bad("more result cells than a call has"));
    }
    Ok(Native {
        hash,
        offset,
        namespace,
        name,
        confidence,
        parameters,
        returns,
        result,
        result_cells,
        aliases: aliases.split(',').filter(|a| !a.is_empty()).collect(),
        denied: flags == "deny",
        framework_only: flags == "framework-only",
        plain_cells: 0,
        pools,
        known: Known::default(),
    })
}

/// What the flags column may hold.
const FLAGS: [&str; 3] = ["", "deny", "framework-only"];

/// A row's columns without the pools column.
const TEN_COLUMNS: usize = 10;

/// The pools column's entries, each checked against its parameter: a name the native lacks, a
/// handle that is not a one-cell whole number, an offset on a parameter that is not a pointer
/// with a layout or past its buffer, or a parameter and offset named twice is refused.
fn pool_handles(
    parameters: &[Parameter],
    column: &str,
    bad: &dyn Fn(&str) -> String,
) -> Result<Vec<PoolHandle>, String> {
    let mut entries: Vec<PoolHandle> = Vec::new();
    for pools::Written {
        name,
        offset,
        pool,
        live,
    } in pools::parse_column(column).map_err(|why| bad(&format!("the pools: {why}")))?
    {
        let index = parameters
            .iter()
            .position(|parameter| parameter.name == name)
            .ok_or_else(|| bad(&format!("the pools name `{name}`, which it does not take")))?;
        let parameter = &parameters[index];
        let fits = match offset {
            None => matches!(parameter.kind, Kind::Int | Kind::Int32 | Kind::Hash),
            Some(at) => {
                matches!(parameter.kind, Kind::Pointer(_))
                    && parameter.layout.is_some()
                    && at + size_of::<u32>() <= OUT_BYTES
            }
        };
        if !fits {
            return Err(bad(&format!(
                "the pool of `{name}`: a one-cell whole number, or a field of a laid-out buffer"
            )));
        }
        if entries
            .iter()
            .any(|entry| entry.parameter == index && entry.offset == offset)
        {
            return Err(bad(&format!("the pools name `{name}` twice")));
        }
        entries.push(PoolHandle {
            parameter: index,
            offset,
            pool,
            live,
        });
    }
    Ok(entries)
}

/// The layout column's entries given to their parameters: a name the native lacks, a parameter
/// that is not a pointer, or one named twice is refused.
fn give_layouts(
    parameters: &mut [Parameter],
    column: &str,
    bad: &dyn Fn(&str) -> String,
) -> Result<(), String> {
    for (name, layout) in parse_column(column).map_err(|why| bad(&format!("the layout: {why}")))? {
        let parameter = parameters
            .iter_mut()
            .find(|parameter| parameter.name == name)
            .ok_or_else(|| {
                bad(&format!(
                    "the layout names `{name}`, which it does not take"
                ))
            })?;
        if !matches!(parameter.kind, Kind::Pointer(_)) {
            return Err(bad(&format!("the layout of `{name}`: not a pointer")));
        }
        if parameter.layout.replace(layout).is_some() {
            return Err(bad(&format!("the layout names `{name}` twice")));
        }
    }
    Ok(())
}

pub(super) static SOURCE: &str = include_str!("../data/natives.tsv");
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    #[cfg(test)]
    PARSES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut table = Table::parse(SOURCE).expect("the built-in native table");
    super::plain::mark(&mut table.natives, super::plain::SOURCE);
    table
});

/// How often [`TABLE`] was parsed: once at most.
#[cfg(test)]
pub(super) static PARSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The supported build's natives, parsed on first use unless [`load`] parsed them already.
pub fn table() -> &'static Table {
    &TABLE
}

/// Parse the table now, so every later [`table`] only reads it. The game's client calls it at
/// attach, off the game's frame thread, so its first native does not wait for the parse; calling
/// it again, or after [`table`], does nothing.
pub fn load() {
    LazyLock::force(&TABLE);
}

impl Table {
    pub(super) fn parse(source: &'static str) -> Result<Self, String> {
        let mut table = Self {
            natives: Vec::new(),
            by_hash: HashMap::default(),
            by_name: HashMap::new(),
            by_exact: HashMap::new(),
            domains: Vec::new(),
        };
        for (number, line) in source.lines().enumerate() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let bad = |what: &str| format!("natives.tsv line {}: {what}", number + 1);
            let native = read_line(line, &bad)?;
            table.add(native, &bad)?;
        }
        table.index_domains()?;
        Ok(table)
    }

    /// Adds a native read from a line: its hash and every name it answers to are its own.
    fn add(&mut self, native: Native, bad: &dyn Fn(&str) -> String) -> Result<(), String> {
        let index = self.natives.len();
        if self.by_hash.insert(native.hash, index).is_some() {
            return Err(bad("the hash is there twice"));
        }
        for known in std::iter::once(native.name).chain(native.aliases.iter().copied()) {
            if self.by_name.insert(squash(known), index).is_some() {
                return Err(bad("two natives answer to one name"));
            }
        }
        self.natives.push(native);
        Ok(())
    }

    /// Indexes the callable natives by exact name and by domain, the domains sorted by name.
    fn index_domains(&mut self) -> Result<(), String> {
        for (index, native) in self.natives.iter().enumerate() {
            if native.refusal().is_some() {
                continue;
            }
            if self.by_exact.insert(native.name, index).is_some() {
                return Err(format!(
                    "natives.tsv: two natives are named {}",
                    native.name
                ));
            }
            let name = domain_name(native.namespace);
            if let Some(domain) = self
                .domains
                .iter_mut()
                .find(|d| d.namespace == native.namespace)
            {
                domain.natives.push(index);
            } else if self.domains.iter().any(|d| d.name == name) {
                return Err(format!("natives.tsv: two namespaces are called {name}"));
            } else {
                self.domains.push(Domain {
                    name,
                    namespace: native.namespace,
                    natives: vec![index],
                });
            }
        }
        self.domains.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(())
    }

    /// The domains, by name.
    pub fn domains(&self) -> &[Domain] {
        &self.domains
    }

    /// The domain scripts call `Native.<name>`.
    pub fn domain(&self, name: &str) -> Option<&Domain> {
        self.domains.iter().find(|d| d.name == name)
    }

    pub fn all(&self) -> &[Native] {
        &self.natives
    }

    pub fn by_hash(&self, hash: u64) -> Option<&Native> {
        self.by_hash.get(&hash).map(|index| &self.natives[*index])
    }
}
