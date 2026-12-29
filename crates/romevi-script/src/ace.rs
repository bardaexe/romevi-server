// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Access control entries: who (a principal) may do what (an object).
//!
//! `add_ace group.admin command allow` lets members of `group.admin` run every command;
//! `add_principal identifier.account:3f2a group.admin` makes a portal account a member.
//! Principals inherit from their parents, and everyone is `builtin.everyone`. An object covers
//! the objects below it (`command` covers `command.kick`), and a deny beats any allow.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

/// One store for the server, its console and every resource.
pub type Aces = Arc<RwLock<Permissions>>;

/// Everyone, player or resource, has this principal.
pub const EVERYONE: &str = "builtin.everyone";
/// The admins' group: the server's owner is always in it.
pub const ADMINS: &str = "group.admin";

/// How a resource's principal starts.
const RESOURCES: &str = "resource.";
const MAX_ENTRIES: usize = 4096;
/// The longest principal or object.
const MAX_ACE_NAME: usize = 128;

/// `add_ace <principal> <object> allow`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ace {
    pub principal: String,
    pub object: String,
    pub allow: bool,
}

#[derive(Clone)]
pub struct Permissions {
    aces: BTreeSet<Ace>,
    /// child → its parents (`add_principal child parent`).
    parents: BTreeMap<String, BTreeSet<String>>,
    /// The portal account that holds the license: always in `group.admin`.
    owner: Option<String>,
    /// What a player from the game needs an ACE of its own for, by every name it is asked by, with
    /// the object its ACE names ([`Permissions::from_game`]). The program's, not the owner's.
    guarded: Arc<BTreeMap<String, String>>,
    /// Taken anew from [`REVISIONS`] when the permissions are made and at every change: what
    /// was read from them is current while it is the same ([`Permissions::revision`]).
    revision: u64,
    /// The store's count of changes, shared by its copies and kept when other permissions are
    /// put in its place ([`Permissions::replace`]): read without the store's lock
    /// ([`Permissions::changes`]).
    changes: Arc<AtomicU64>,
}

/// The source of every [`Permissions::revision`]: never the same number twice in a process,
/// so permissions put in place of others never repeat a revision already handed out.
static REVISIONS: AtomicU64 = AtomicU64::new(0);

/// A revision no permissions had before.
fn next_revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::AcqRel)
}

/// What the permissions hold; not their revision or count of changes, numbers of the process
/// and not of their content.
impl std::fmt::Debug for Permissions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Permissions")
            .field("aces", &self.aces)
            .field("parents", &self.parents)
            .field("owner", &self.owner)
            .finish()
    }
}

impl Default for Permissions {
    /// What every server starts with: admins may run every command.
    fn default() -> Self {
        let mut permissions = Self {
            aces: BTreeSet::new(),
            parents: BTreeMap::new(),
            owner: None,
            guarded: Arc::default(),
            revision: next_revision(),
            changes: Arc::default(),
        };
        permissions.aces.insert(Ace {
            principal: ADMINS.into(),
            object: "command".into(),
            allow: true,
        });
        permissions
    }
}

/// A change to the permissions, as a command line says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    AddAce(Ace),
    RemoveAce(Ace),
    AddPrincipal { child: String, parent: String },
    RemovePrincipal { child: String, parent: String },
}

/// The commands that change permissions.
pub const COMMANDS: [&str; 4] = ["add_ace", "remove_ace", "add_principal", "remove_principal"];

/// Checks a principal: `kind.value`, such as `group.admin`, `identifier.account:3f2a`,
/// `resource.chat`, `player.3` or `builtin.everyone`.
pub fn check_principal(principal: &str) -> Result<(), String> {
    let Some((kind, value)) = principal.split_once('.') else {
        return Err(format!(
            "`{principal}` is not a principal; principals are written kind.name: group.admin, \
             identifier.account:<portal account id>, resource.<name>, player.<id> or \
             builtin.everyone"
        ));
    };
    if kind.is_empty()
        || !kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        || value.is_empty()
        || principal.len() > MAX_ACE_NAME
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:@".contains(&b))
    {
        return Err(format!(
            "`{principal}` is not a principal: a lowercase kind, a dot, then up to 128 letters, \
             digits, _ - . : or @ (group.admin, identifier.account:3f2a-77)"
        ));
    }
    Ok(())
}

/// Checks an object: `command`, `command.kick`, `myresource.feature` (dots nest).
pub fn check_object(object: &str) -> Result<(), String> {
    if object.is_empty()
        || object.len() > MAX_ACE_NAME
        || object.starts_with('.')
        || object.ends_with('.')
        || object.contains("..")
        || !object
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        return Err(format!(
            "`{object}` is not an object: up to 128 letters, digits, _ - and :, with dots between \
             levels (command, command.kick)"
        ));
    }
    Ok(())
}

impl Change {
    /// Reads `add_ace group.admin command allow` and the like. None: not a permission command.
    pub fn parse(line: &str) -> Option<Result<Self, String>> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (name, args) = words.split_first()?;
        let name = name.trim_start_matches('/').to_ascii_lowercase();
        let change = match name.as_str() {
            "add_ace" | "remove_ace" => (|| {
                let [principal, object, decision] = args else {
                    return Err(format!(
                        "{name} takes a principal, an object and allow or deny: \
                         {name} group.admin command.kick allow"
                    ));
                };
                check_principal(principal)?;
                check_object(object)?;
                let allow = match decision.to_ascii_lowercase().as_str() {
                    "allow" => true,
                    "deny" => false,
                    other => {
                        return Err(format!("{name} ends with allow or deny, not `{other}`"));
                    }
                };
                let ace = Ace {
                    principal: (*principal).to_owned(),
                    object: object.to_ascii_lowercase(),
                    allow,
                };
                Ok(if name == "add_ace" {
                    Self::AddAce(ace)
                } else {
                    Self::RemoveAce(ace)
                })
            })(),
            "add_principal" | "remove_principal" => (|| {
                let [child, parent] = args else {
                    return Err(format!(
                        "{name} takes a principal and the principal it joins: \
                         {name} identifier.account:<portal account id> group.admin"
                    ));
                };
                check_principal(child)?;
                check_principal(parent)?;
                if child == parent {
                    return Err(format!("{child} cannot inherit from itself"));
                }
                let (child, parent) = ((*child).to_owned(), (*parent).to_owned());
                Ok(if name == "add_principal" {
                    Self::AddPrincipal { child, parent }
                } else {
                    Self::RemovePrincipal { child, parent }
                })
            })(),
            _ => return None,
        };
        Some(change)
    }

    /// The command's name: `add_ace`, ... (the object `command.<name>` guards it).
    pub fn command(&self) -> &'static str {
        match self {
            Self::AddAce(_) => "add_ace",
            Self::RemoveAce(_) => "remove_ace",
            Self::AddPrincipal { .. } => "add_principal",
            Self::RemovePrincipal { .. } => "remove_principal",
        }
    }
}

impl Permissions {
    /// Applies a change; what it did, in words, or why it did nothing.
    pub fn apply(&mut self, change: &Change) -> Result<String, String> {
        self.changed();
        self.change(change)
    }

    /// A new revision, and one more change counted.
    fn changed(&mut self) {
        self.revision = next_revision();
        self.changes.fetch_add(1, Ordering::Release);
    }

    /// Put `with`'s ACEs and principals' links in place of these. The owner and what is guarded
    /// stay, and so does the store's count of changes, which goes up: what reads it sees the change.
    pub fn replace(&mut self, with: Permissions) {
        self.aces = with.aces;
        self.parents = with.parents;
        self.changed();
    }

    /// The store's count of changes: it goes up at every change, read without the store's lock
    /// (what was read under the lock is current while it is the same).
    pub fn changes(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.changes)
    }

    /// [`Permissions::apply`] but the revision.
    fn change(&mut self, change: &Change) -> Result<String, String> {
        match change {
            Change::AddAce(ace) => {
                if self.aces.len() >= MAX_ENTRIES {
                    return Err(format!("at most {MAX_ENTRIES} ACEs"));
                }
                let opposite = Ace {
                    allow: !ace.allow,
                    ..ace.clone()
                };
                let note = if self.aces.contains(&opposite) {
                    format!(" (it is also {}; deny wins)", decision(!ace.allow))
                } else {
                    String::new()
                };
                if self.aces.insert(ace.clone()) {
                    Ok(format!(
                        "{} is {} {}{note}",
                        ace.principal,
                        if ace.allow { "allowed" } else { "denied" },
                        ace.object
                    ))
                } else {
                    Err(format!(
                        "{} already has {} {}",
                        ace.principal,
                        ace.object,
                        decision(ace.allow)
                    ))
                }
            }
            Change::RemoveAce(ace) => {
                if self.aces.remove(ace) {
                    Ok(format!(
                        "{} no longer has {} {}",
                        ace.principal,
                        ace.object,
                        decision(ace.allow)
                    ))
                } else {
                    Err(format!(
                        "{} has no ACE {} {} to remove",
                        ace.principal,
                        ace.object,
                        decision(ace.allow)
                    ))
                }
            }
            Change::AddPrincipal { child, parent } => {
                if self.parents.values().map(BTreeSet::len).sum::<usize>() >= MAX_ENTRIES {
                    return Err(format!("at most {MAX_ENTRIES} principal links"));
                }
                if self
                    .parents
                    .entry(child.clone())
                    .or_default()
                    .insert(parent.clone())
                {
                    Ok(format!("{child} inherits from {parent}"))
                } else {
                    Err(format!("{child} already inherits from {parent}"))
                }
            }
            Change::RemovePrincipal { child, parent } => {
                let removed = self
                    .parents
                    .get_mut(child)
                    .is_some_and(|parents| parents.remove(parent));
                self.parents.retain(|_, parents| !parents.is_empty());
                if removed {
                    Ok(format!("{child} no longer inherits from {parent}"))
                } else {
                    Err(format!("{child} does not inherit from {parent}"))
                }
            }
        }
    }

    /// The server's owner, always an admin (from the license).
    pub fn set_owner(&mut self, account: Option<String>) {
        self.changed();
        self.owner = account;
    }

    /// Changes at every change to the ACEs, the principals' links or the owner (an attempt
    /// that changed nothing may change it too): a membership read from the permissions is
    /// current while their revision is the same.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    /// `principals`, everything they inherit from, and `builtin.everyone`.
    pub fn expand(&self, principals: &[String]) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut next: Vec<String> = principals.to_vec();
        next.push(EVERYONE.to_owned());
        while let Some(principal) = next.pop() {
            if !seen.insert(principal.clone()) {
                continue;
            }
            if let Some(owner) = &self.owner
                && principal == format!("identifier.account:{owner}")
                && !seen.contains(ADMINS)
            {
                next.push(ADMINS.into());
            }
            if let Some(parents) = self.parents.get(&principal) {
                next.extend(parents.iter().filter(|p| !seen.contains(*p)).cloned());
            }
        }
        seen
    }

    /// What the ACEs say about `principals` and `object`: Some(false) when any denies it,
    /// Some(true) when one allows it and none denies, None when none mention it.
    pub fn decision(&self, principals: &[String], object: &str) -> Option<bool> {
        let object = object.to_ascii_lowercase();
        let everyone = self.expand(principals);
        let mut verdict = None;
        for ace in &self.aces {
            if everyone.contains(&ace.principal) && covers(&ace.object, &object) {
                if !ace.allow {
                    return Some(false);
                }
                verdict = Some(true);
            }
        }
        verdict
    }

    /// `principals` are allowed `object`: an ACE allows it and none denies it.
    pub fn allowed(&self, principals: &[String], object: &str) -> bool {
        self.decision(principals, object) == Some(true)
    }

    /// `principals` are allowed `object` by its own name, not only by a level above it, and no ACE
    /// denies it.
    pub fn granted(&self, principals: &[String], object: &str) -> bool {
        let object = object.to_ascii_lowercase();
        let everyone = self.expand(principals);
        let mut named = self.aces.iter().filter(|ace| ace.object == object);
        self.allowed(principals, &object)
            && named.any(|ace| ace.allow && everyone.contains(&ace.principal))
    }

    /// Each name of `objects` needs an ACE for the object beside it, not only for a level above, in
    /// [`Permissions::from_game`]: the server's own commands that change it.
    pub fn guard(&mut self, objects: impl IntoIterator<Item = (String, String)>) {
        self.changed();
        self.guarded = Arc::new(objects.into_iter().collect());
    }

    /// Whether `principals`, a player's or a group's, are allowed `object` from the game:
    /// [`Permissions::granted`] for what is guarded, [`Permissions::allowed`] for all else.
    pub fn from_game(&self, principals: &[String], object: &str) -> bool {
        match self.guarded.get(&object.to_ascii_lowercase()) {
            Some(own) => self.granted(principals, own),
            None => self.allowed(principals, object),
        }
    }

    /// What a script that asks about `principal` by its name is told: a resource's rights are its
    /// ACEs, anyone else's what they may do from the game.
    pub fn named(&self, principal: String, object: &str) -> bool {
        let resource = principal.starts_with(RESOURCES);
        let principals = [principal];
        if resource {
            self.allowed(&principals, object)
        } else {
            self.from_game(&principals, object)
        }
    }

    /// `principals` are in `group`, directly or through their parents.
    pub fn member(&self, principals: &[String], group: &str) -> bool {
        self.expand(principals).contains(group)
    }

    /// Every ACE, for listing.
    pub fn aces(&self) -> impl Iterator<Item = &Ace> {
        self.aces.iter()
    }

    /// Every `child → parent` link, for listing.
    pub fn links(&self) -> impl Iterator<Item = (&String, &String)> {
        self.parents
            .iter()
            .flat_map(|(child, parents)| parents.iter().map(move |parent| (child, parent)))
    }
}

/// `rule` is `object` or one of the levels above it (`command` covers `command.kick`).
fn covers(rule: &str, object: &str) -> bool {
    object == rule
        || (object.len() > rule.len()
            && object.starts_with(rule)
            && object.as_bytes()[rule.len()] == b'.')
}

fn decision(allow: bool) -> &'static str {
    if allow { "allow" } else { "deny" }
}

/// The principals of a player: their server id and their identifiers.
pub fn player_principals(player: &crate::ScriptPlayer) -> Vec<String> {
    let mut list = vec![format!("player.{}", player.id)];
    list.extend(identifier_principals(&player.identifiers()));
    list
}

/// The principals of `identifiers` (`account:3f2a`, `romevi:77`): `identifier.` and each. Someone
/// who connects has these before they have a server id.
pub fn identifier_principals(identifiers: &[String]) -> Vec<String> {
    identifiers
        .iter()
        .map(|identifier| format!("identifier.{identifier}"))
        .collect()
}

/// A resource's principal.
pub fn resource_principal(resource: &str) -> String {
    format!("{RESOURCES}{resource}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(permissions: &mut Permissions, line: &str) -> Result<String, String> {
        permissions.apply(&Change::parse(line).expect("a permission command")?)
    }

    fn who(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn a_grant_names_the_object_itself() {
        let mut permissions = Permissions::default();
        let admin = who(&["identifier.account:a1"]);
        let mut say = |line: &str| apply(&mut permissions, line).map(|_| permissions.clone());
        say("add_principal identifier.account:a1 group.admin").unwrap();
        let wide = say("add_ace group.admin command allow").unwrap();
        assert!(wide.allowed(&admin, "command.quit") && !wide.granted(&admin, "command.quit"));
        let own = say("add_ace group.admin command.quit allow").unwrap();
        assert!(own.granted(&admin, "command.QUIT") && !own.granted(&admin, "command.set"));
        let denied = say("add_ace group.admin command deny").unwrap();
        assert!(!denied.granted(&admin, "command.quit"));
    }

    #[test]
    fn objects_cover_what_is_below_them_and_deny_wins() {
        let mut permissions = Permissions::default();
        let admin = who(&["identifier.account:a1"]);
        assert!(!permissions.allowed(&admin, "command.kick"));
        apply(
            &mut permissions,
            "add_principal identifier.account:a1 group.admin",
        )
        .unwrap();
        assert!(permissions.allowed(&admin, "command.kick"), "default ACE");
        assert!(permissions.allowed(&admin, "command"));
        assert!(
            !permissions.allowed(&admin, "commander"),
            "dots, not letters"
        );
        assert!(!permissions.allowed(&admin, "vehicle.spawn"));
        apply(&mut permissions, "add_ace group.admin command.quit deny").unwrap();
        assert!(!permissions.allowed(&admin, "command.quit"));
        assert!(permissions.allowed(&admin, "command.kick"));
        // A deny of a level above beats an allow below it.
        apply(&mut permissions, "add_ace group.mod vehicle deny").unwrap();
        apply(&mut permissions, "add_ace group.mod vehicle.spawn allow").unwrap();
        apply(&mut permissions, "add_principal group.admin group.mod").unwrap();
        assert!(!permissions.allowed(&admin, "vehicle.spawn"));
        assert_eq!(permissions.decision(&admin, "vehicle.spawn"), Some(false));
        assert_eq!(permissions.decision(&who(&["player.9"]), "vehicle"), None);
        // builtin.everyone is everyone's.
        apply(&mut permissions, "add_ace builtin.everyone chat.talk allow").unwrap();
        assert!(permissions.allowed(&who(&["player.9"]), "chat.talk"));
        apply(&mut permissions, "remove_principal group.admin group.mod").unwrap();
        assert!(!permissions.allowed(&admin, "vehicle.spawn"));
        apply(&mut permissions, "remove_ace group.admin command.quit deny").unwrap();
        assert!(permissions.allowed(&admin, "command.quit"));
    }

    #[test]
    fn inheritance_is_transitive_survives_cycles_and_the_owner_is_an_admin() {
        let mut permissions = Permissions::default();
        apply(&mut permissions, "add_principal player.3 group.vip").unwrap();
        apply(&mut permissions, "add_principal group.vip group.admin").unwrap();
        apply(&mut permissions, "add_principal group.admin group.vip").unwrap();
        assert!(permissions.member(&who(&["player.3"]), ADMINS));
        assert!(permissions.allowed(&who(&["player.3"]), "command.ban"));
        let owner = who(&["identifier.account:owner-1"]);
        assert!(!permissions.member(&owner, ADMINS));
        permissions.set_owner(Some("owner-1".into()));
        assert!(permissions.member(&owner, ADMINS));
        assert!(permissions.allowed(&owner, "command.kick"));
    }

    /// What a list made from the permissions is checked by: every change, and every value put
    /// in place of another, shows a revision not seen before.
    #[test]
    fn every_change_and_every_new_value_has_a_revision_of_its_own() {
        let mut permissions = Permissions::default();
        let mut seen = BTreeSet::from([permissions.revision()]);
        apply(&mut permissions, "add_principal player.3 group.admin").unwrap();
        assert!(seen.insert(permissions.revision()), "a principal added");
        apply(&mut permissions, "remove_principal player.3 group.admin").unwrap();
        assert!(seen.insert(permissions.revision()), "a principal removed");
        apply(&mut permissions, "add_ace group.admin command.quit deny").unwrap();
        assert!(seen.insert(permissions.revision()), "an ACE added");
        permissions.set_owner(Some("owner-1".into()));
        assert!(seen.insert(permissions.revision()), "the owner set");
        let replacement = Permissions::default();
        assert!(seen.insert(replacement.revision()), "permissions made anew");
        let copy = permissions.clone();
        assert_eq!(
            copy.revision(),
            permissions.revision(),
            "a copy is the same"
        );
        // Put in place of others: a revision of its own, the owner and the count kept.
        let changes = permissions.changes();
        let counted = changes.load(Ordering::Acquire);
        permissions.replace(Permissions::default());
        assert!(
            seen.insert(permissions.revision()),
            "permissions put in place"
        );
        assert_eq!(permissions.owner(), Some("owner-1"));
        assert_eq!(changes.load(Ordering::Acquire), counted + 1);
        assert!(Arc::ptr_eq(&changes, &permissions.changes()));
    }

    #[test]
    fn commands_are_read_with_reasons_for_what_is_wrong() {
        assert_eq!(Change::parse("say hello"), None);
        let error = |line: &str| Change::parse(line).unwrap().unwrap_err();
        assert!(error("add_ace group.admin command maybe").contains("allow or deny, not `maybe`"));
        assert!(error("add_ace admin command allow").contains("not a principal"));
        assert!(error("add_ace group.admin").contains("takes a principal, an object"));
        assert!(error("add_ace group.admin command. allow").contains("not an object"));
        assert!(error("add_principal group.a group.a").contains("itself"));
        let mut permissions = Permissions::default();
        assert_eq!(
            apply(
                &mut permissions,
                "add_ace resource.ox_lib command.add_ace allow"
            ),
            Ok("resource.ox_lib is allowed command.add_ace".to_owned())
        );
        assert!(
            apply(
                &mut permissions,
                "add_ace resource.ox_lib command.add_ace allow"
            )
            .is_err()
        );
        assert!(
            apply(
                &mut permissions,
                "remove_ace resource.ox_lib command.add_ace deny"
            )
            .is_err()
        );
        assert!(apply(&mut permissions, "remove_principal player.1 group.admin").is_err());
    }

    #[test]
    fn a_guarded_object_needs_an_ace_of_its_own_from_the_game() {
        let mut permissions = Permissions::default();
        let quit = "command.quit";
        permissions.guard(["command.quit", "command.exit"].map(|name| (name.into(), quit.into())));
        let admin = [ADMINS.to_owned()];
        assert!(permissions.allowed(&admin, quit), "the console's own rule");
        assert!(!permissions.from_game(&admin, quit));
        assert!(!permissions.from_game(&admin, "Command.Exit"));
        assert!(permissions.from_game(&admin, "command.kick"));
        // Other permissions put in place keep the guard.
        permissions.replace(Permissions::default());
        assert!(!permissions.named(ADMINS.into(), quit));
        apply(&mut permissions, "add_ace resource.panel command allow").unwrap();
        assert!(permissions.named("resource.panel".into(), quit));
        apply(&mut permissions, "add_ace group.admin command.quit allow").unwrap();
        assert!(permissions.from_game(&admin, "command.exit"));
        apply(&mut permissions, "add_ace group.admin command.quit deny").unwrap();
        assert!(!permissions.from_game(&admin, quit));
    }
}
