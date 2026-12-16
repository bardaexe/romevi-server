// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One class's annotations.

use super::*;
use crate::{
    docs::{Param, Return},
    model::Class,
};
use std::fmt::Write;

/// A class, a group or a value type of the API. A class or a value type is two LuaLS classes:
/// its objects' (`Player`: properties and methods, on a local table `Player_methods`) and its
/// global's (`romevi.class.Player`: functions, hooks and the call). A group is only its
/// global, under its own name. Members of another side are left out.
pub(crate) fn new_class(out: &mut String, class: &Class, side: &str) {
    let here = |sides: &[String]| sides.iter().any(|s| s == side);
    let group = class.kind == "group";
    if !group {
        words(
            out,
            &class.summary,
            &class.description,
            &class.examples,
            &class.see,
        );
        let parent = class
            .extends
            .as_ref()
            .map(|p| format!(" : {p}"))
            .unwrap_or_default();
        let _ = writeln!(out, "---@class {}{parent}", class.name);
        for property in class.properties.iter().filter(|p| here(&p.sides)) {
            let _ = writeln!(
                out,
                "---@field {} {} {}",
                property.name,
                property.kind,
                one_line(&property.summary)
            );
        }
        for operator in &class.operators {
            match &operator.with {
                Some(with) => {
                    let _ = writeln!(
                        out,
                        "---@operator {}({with}): {}",
                        operator.op, operator.returns
                    );
                }
                None => {
                    let _ = writeln!(out, "---@operator {}: {}", operator.op, operator.returns);
                }
            }
        }
        let _ = writeln!(out, "local {}_methods = {{}}\n", class.name);
        for method in class.methods.iter().filter(|m| here(&m.sides)) {
            words(
                out,
                &method.summary,
                &method.description,
                &method.examples,
                &method.see,
            );
            let names = typed(out, &method.params, &method.returns);
            let _ = writeln!(
                out,
                "function {}_methods:{}({}) end\n",
                class.name,
                method.name,
                names.join(", ")
            );
        }
    }
    if !class.global {
        return;
    }
    if group {
        words(
            out,
            &class.summary,
            &class.description,
            &class.examples,
            &class.see,
        );
        let _ = writeln!(out, "---@class {}", class.name);
        for property in class.properties.iter().filter(|p| here(&p.sides)) {
            let _ = writeln!(
                out,
                "---@field {} {} {}",
                property.name,
                property.kind,
                one_line(&property.summary)
            );
        }
    } else {
        comment(out, &class.summary);
        let _ = writeln!(out, "---@class romevi.class.{}", class.name);
    }
    if let Some(call) = class.call.as_ref().filter(|c| here(&c.sides)) {
        let returns: Vec<String> = call.returns.iter().map(|r| r.kind.clone()).collect();
        let _ = writeln!(out, "---@overload {}", fun_type(&call.params, &returns));
    }
    let _ = writeln!(out, "{} = {{}}\n", class.name);
    for function in class.functions.iter().filter(|f| here(&f.sides)) {
        words(
            out,
            &function.summary,
            &function.description,
            &function.examples,
            &function.see,
        );
        let names = typed(out, &function.params, &function.returns);
        let _ = writeln!(
            out,
            "function {}.{}({}) end\n",
            class.name,
            function.name,
            names.join(", ")
        );
    }
    for hook in class.hooks.iter().filter(|h| here(&h.sides)) {
        words(
            out,
            &hook.summary,
            &hook.description,
            &hook.examples,
            &hook.see,
        );
        let answer = if hook.asks {
            vec!["boolean?".to_owned()]
        } else {
            Vec::new()
        };
        let handler = Param {
            name: "fn".into(),
            kind: fun_type(&hook.args, &answer),
            doc: if hook.asks {
                "The handler: return false to refuse.".into()
            } else {
                "The handler.".into()
            },
            ..Param::default()
        };
        let mut params = hook.params.clone();
        params.push(handler);
        let names = typed(
            out,
            &params,
            &[Return {
                kind: "Handler".into(),
                name: None,
                doc: "Remove it with `handler:Remove()`.".into(),
            }],
        );
        let _ = writeln!(
            out,
            "function {}.{}({}) end\n",
            class.name,
            hook.name,
            names.join(", ")
        );
    }
}
