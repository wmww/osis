//! The command tree (notes/cli.md). Help text stays terse.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// Entries a command asks for at a time. Minor: the next page follows; 0 reads nothing, past what
/// the API's page holds it holds that.
pub const PAGE: usize = 256;

#[derive(Parser, Debug)]
#[command(name = "osis", version, about = "osis from the command line: read, write, watch, share and sync things", disable_help_subcommand = true, after_help = "A thing (T) is named by its tid, osis://..., or as `home` or `root`. An actor, whoever can be granted a role, is named\nby its ID, or as `me`, `node` or `public` (`whoami` prints whom these name).")]
pub struct Cli {
    #[command(flatten)]
    pub g: Global,
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Args, Debug, Clone, Default)]
pub struct Global {
    /// Store directory [env OSIS_STORE; default $XDG_DATA_HOME/osis/default]
    #[arg(short, long, global = true, env = "OSIS_STORE", value_name = "DIR")]
    pub store: Option<PathBuf>,
    /// Machine output: one JSON document per command (JSON lines when streaming)
    #[arg(long, global = true)]
    pub json: bool,
    /// Numbered keys and ms timestamps even with a schema
    #[arg(long, global = true)]
    pub raw: bool,
    /// Use this schema too (repeatable)
    #[arg(long = "schema", global = true, value_name = "FILE")]
    pub schemas: Vec<PathBuf>,
    /// Bound for anything that waits (`30s`, `5m`; 0 = forever)
    #[arg(long, global = true, value_name = "DUR")]
    pub timeout: Option<String>,
    /// Notifications on stderr while a command that syncs runs (as `notifications --follow`)
    #[arg(short, long, global = true)]
    pub verbose: bool,
    /// Do not announce this node on the local network or look for others there
    #[arg(long = "no-lan", global = true)]
    pub no_lan: bool,
    /// A node to dial while this command runs, `URL#KEY.NAME` as `serve` prints it (repeatable): a dial candidate only,
    /// never stored; what syncs is what both nodes hold
    #[arg(long, global = true, value_name = "ADDR")]
    pub dial: Vec<String>,
    /// The most a read holds, in bytes
    #[arg(long, global = true, value_name = "BYTES")]
    pub limit: Option<usize>,
    /// Run the command at this node as a thin client (URL#KEY; needs --client-secret, no store)
    #[arg(long, global = true, value_name = "ADDR", requires = "client_secret")]
    pub node: Option<String>,
    /// The file holding the thin client's secret (64 hex digits, as `clients add` printed it)
    #[arg(long = "client-secret", global = true, value_name = "FILE", requires = "node")]
    pub client_secret: Option<PathBuf>,
}

/// When what is written expires (`create`: the thing).
#[derive(Args, Debug, Clone, Default)]
pub struct ExpiryFlags {
    /// It expires after DUR
    #[arg(long, value_name = "DUR")]
    pub expires_in: Option<String>,
    /// It expires at TS (RFC 3339 or ms)
    #[arg(long, value_name = "TS", conflicts_with = "expires_in")]
    pub expires_at: Option<String>,
}

/// Write flags of `set`, `fire`, `op`.
#[derive(Args, Debug, Clone, Default)]
pub struct WriteFlags {
    #[command(flatten)]
    pub e: ExpiryFlags,
    /// It never expires, whatever the key or the thing's setting says
    #[arg(long, conflicts_with_all = ["expires_in", "expires_at"])]
    pub no_expiry: bool,
    /// Whether it is purged once replaced, over the thing's setting
    #[arg(long, value_name = "BOOL")]
    pub purge_on_replace: Option<bool>,
    /// Who may purge it besides admins: admin|author_or_admin|writer, over the key's default (what history keeps is the thing's retention^.0 setting)
    #[arg(long, value_name = "BY")]
    pub purge_by: Option<String>,
}

/// Where `undo` and `redo` look for the last act.
#[derive(Args, Debug, Clone)]
pub struct UndoOn {
    #[arg(required_unless_present = "aspect")]
    pub t: Option<String>,
    pub ak: Option<String>,
    /// The last on any of these aspects (repeatable)
    #[arg(long, num_args = 2, value_names = ["T", "AK"], action = clap::ArgAction::Append, conflicts_with = "t")]
    pub aspect: Vec<String>,
    /// Only print the commit it would revert
    #[arg(long)]
    pub next: bool,
}

/// A page of commits, or `--follow`.
#[derive(Args, Debug, Clone, Default)]
pub struct ListArgs {
    /// Oldest first
    #[arg(long, conflicts_with_all = ["before", "after"])]
    pub oldest: bool,
    /// Older than this place (the first word of a line printed)
    #[arg(long, value_name = "PLACE", conflicts_with = "after")]
    pub before: Option<String>,
    /// Newer than this place, oldest first
    #[arg(long, value_name = "PLACE")]
    pub after: Option<String>,
    #[arg(long = "max", value_name = "N", default_value_t = PAGE)]
    pub max: usize,
    /// By this author (repeatable)
    #[arg(long, value_name = "A", allow_hyphen_values = true)]
    pub author: Vec<String>,
    /// content, revert or role (repeatable)
    #[arg(long, value_name = "KIND")]
    pub kind: Vec<String>,
    /// Only commits in effect (true) or reverted (false)
    #[arg(long, value_name = "BOOL")]
    pub in_effect: Option<bool>,
    /// Print each commit that reads otherwise from now on, until Ctrl-C; no filter applies
    #[arg(long, conflicts_with_all = ["oldest", "before", "after", "max", "author", "kind", "in_effect"])]
    pub follow: bool,
    /// With --follow: stop after N commits
    #[arg(long, requires = "follow")]
    pub count: Option<usize>,
}

/// How a role is taken away.
#[derive(Args, Debug, Clone, Default)]
pub struct SetRoleFlags {
    /// On a revoke: the revoked actor's nodes retain a read-only copy (true) or erase it (false); default: the thing's (`retention^.0`, field retain)
    #[arg(long = "retain-copy", value_name = "BOOL")]
    pub retain_copy: Option<bool>,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Create a store: a new node and account. On a store whose node acts for no account (revoked from one, or its making cut short), the account alone
    Init,
    /// Whom others grant (`me`, an actor), the thing that holds what it makes (`home`), and this node: its actor (`node`) and
    /// the thing that holds what it alone keeps (`root`)
    Whoami,
    /// Hold things on this node (a strong in its node root)
    Hold { t: Vec<String> },
    /// Stop holding things on this node
    Unhold { t: Vec<String> },
    /// Add a node to this account
    #[command(subcommand)]
    Pair(PairCmd),
    /// This account's nodes
    #[command(subcommand)]
    Node(NodeCmd),
    /// Thin clients of this node, each an actor
    #[command(subcommand)]
    Clients(ClientsCmd),
    /// Keep the store open: sync, print notifications. As a server for others: grant its `node` (`whoami`) sync on a thing,
    /// then there `link redeem --in root` the thing's locator
    Serve {
        /// Listen at this transport URL under the node's key (repeatable): other nodes sync, and
        /// clients connect, there. A line `URL#KEY.NAME` per address prints first
        #[arg(long, value_name = "URL")]
        listen: Vec<String>,
    },
    /// Create a thing, optionally setting aspects: create note:title.0 '"x"'
    Create(CreateArgs),
    /// Read an aspect (or a path in it); absent exits 3
    Get {
        t: String,
        ak: String,
        path: Option<String>,
        /// Copy a large string or blob raw to stdout
        #[arg(long)]
        stream: bool,
        /// Print the canonical size
        #[arg(long)]
        len: bool,
    },
    /// Make an aspect (or path) equal to VALUE: set T AK [PATH] VALUE
    Set(SetArgs),
    /// Fire a signal (a `~` key) with VALUE: fire T AK VALUE
    Fire(FireArgs),
    /// Remove an aspect or a map entry, set element or list element
    Rm(RmArgs),
    /// A path op: splice A..B [V..] (a text position: splice A..B S), move A..B TO, add V,
    /// edit BASE NEW (a counter: adds what NEW is above BASE)
    Op(OpArgs),
    /// Write only what changed from --base to the value on stdin ($EDITOR on a terminal)
    Edit {
        t: String,
        ak: String,
        /// What the script showed (required off a terminal)
        #[arg(long, value_name = "VALUE")]
        base: Option<String>,
    },
    /// Run a script from stdin as one commit (lines: create, set, fire, rm, op)
    Write,
    /// Every aspect of a thing and its role
    Show {
        t: String,
        /// Truncate values to N chars (0: no limit)
        #[arg(long, default_value_t = 100)]
        width: usize,
    },
    /// Things whose current values reference T, as `tid aspect` lines: every page; with --watch
    /// the first page, again on each change
    Backlinks {
        t: String,
        #[arg(long)]
        watch: bool,
        /// With --watch: stop after N changes (the first line, the page now, not counted)
        #[arg(long)]
        count: Option<usize>,
    },
    /// Print changes of a thing (or one aspect, or the value at PATH in it, as `get` reads it),
    /// initial value first, until Ctrl-C
    Watch {
        t: String,
        ak: Option<String>,
        path: Option<String>,
        /// Stop after N changes (initial lines not counted)
        #[arg(long)]
        count: Option<usize>,
    },
    /// The commits in the history of T's values, of its aspect AK (a signal's: its fires) or of several aspects, newest
    /// first, each with its parts there: one line per commit. Only what the thing's retention^.0 setting keeps. A fire its
    /// author replaced shows its newest text, with `edited=PLACE`
    History {
        #[arg(required_unless_present_any = ["aspect", "commit"])]
        t: Option<String>,
        ak: Option<String>,
        /// These aspects (repeatable)
        #[arg(long, num_args = 2, value_names = ["T", "AK"], action = clap::ArgAction::Append, conflicts_with_all = ["t", "commit"])]
        aspect: Vec<String>,
        /// Commit C, and each that replaced a fire of it, as written
        #[arg(long, value_name = "C", conflicts_with_all = ["t", "follow"])]
        commit: Option<String>,
        #[command(flatten)]
        list: ListArgs,
    },
    /// Destroy T for everyone (an admin; not undoable)
    Destroy { t: String },
    /// Purge an aspect's history, or one commit's write, each where this node may
    Purge {
        t: String,
        ak: String,
        /// Only this commit's write
        #[arg(long, value_name = "C")]
        commit: Option<String>,
    },
    /// Undo what this node did last to T, or to its aspect AK: only from history that tells what that was. To undo a write
    /// made just now, revert the commit it printed
    Undo {
        #[command(flatten)]
        on: UndoOn,
    },
    /// Make again what `undo` undid last there, unless something was done since
    Redo {
        #[command(flatten)]
        on: UndoOn,
    },
    /// Take back any one commit, whoever made it; a revert too, which makes its change again
    Revert { id: String },
    /// The roles granted on T, by actor (--watch: one line per change)
    Grants {
        t: String,
        #[arg(long)]
        watch: bool,
        /// With --watch: stop after N changes (the first line, the grants now, not counted)
        #[arg(long)]
        count: Option<usize>,
    },
    /// The actors of T: whoever has a role on T acts as them where they are granted
    Actors { t: String },
    /// Give T an actor, which can be granted roles on other things: prints it. One is enough: where T has one already it is named instead
    /// (exit 7)
    MakeActor {
        t: String,
        /// Even where T has one: each acts for whoever has a role on T
        #[arg(long)]
        another: bool,
    },
    /// Grant ACTOR ROLE (sync, read, write, admin) on T, or change the grant's --may-grant (no
    /// ROLE: as it is). Never lowers. Waits until T's other nodes hold the grant (exit 6 past --timeout: done here, it goes on as this node syncs)
    Grant {
        t: String,
        #[arg(allow_hyphen_values = true)]
        actor: String,
        role: Option<String>,
        /// ACTOR may add new actors, up to its own role
        #[arg(long = "may-grant")]
        may_grant: bool,
        /// What ACTOR reads of what was written before its first grant: from-now (the values as
        /// they stand then and what is written after, no earlier version or message), all, or as
        /// it reads now (unset; a new actor: all)
        #[arg(long, value_name = "WHAT")]
        reads: Option<String>,
    },
    /// Make ACTOR's role on T this one: sync, read, write, admin, or none to revoke. A role waits as
    /// `grant` does; a revoke waits for nothing
    SetRole {
        t: String,
        #[arg(allow_hyphen_values = true)]
        actor: String,
        role: String,
        #[command(flatten)]
        d: SetRoleFlags,
        /// Allow leaving T with no admin, for good: nobody can change its grants again
        #[arg(long = "leave-adminless")]
        leave_adminless: bool,
    },
    /// Revoke `me`'s own grant on T, or with --actor that of another actor this node is an
    /// admin behind (no catching up)
    Leave {
        t: String,
        #[arg(long, value_name = "ACTOR", allow_hyphen_values = true)]
        actor: Option<String>,
        /// Allow leaving T with no admin, for good: nobody can change its grants again
        #[arg(long = "leave-adminless")]
        leave_adminless: bool,
    },
    /// List this node's read-only copies of what it was revoked from, or erase THING's
    Retained {
        #[arg(long, value_name = "THING")]
        drop: Option<String>,
    },
    /// Share links
    #[command(subcommand)]
    Link(LinkCmd),
    /// Contacts: accounts that read each other's profile by a link, so each may grant the other
    #[command(subcommand)]
    Contact(ContactCmd),
    /// Forks: people who revoked each other or replaced an actor's keys apart, and what counts here
    #[command(subcommand)]
    Forks(ForkCmd),
    /// How everything here syncs (or T)
    Status {
        t: Option<String>,
        #[arg(long)]
        watch: bool,
    },
    /// Sync now and wait until everything (or T) is caught up with every connected node; a thing another node may hold waits for it to be connected (until --timeout)
    #[command(visible_alias = "wait")]
    Sync {
        #[arg(long, value_name = "T")]
        thing: Option<String>,
    },
    /// Engine internals (format not stable)
    #[command(subcommand)]
    Inspect(InspectCmd),
    /// The node's notifications: errors and warnings it tells its user
    Notifications {
        #[arg(long)]
        follow: bool,
    },
    /// Schemas registered with this store
    #[command(subcommand)]
    Schema(SchemaCmd),
}

#[derive(Args, Debug, Clone)]
pub struct CreateArgs {
    /// Mint admin, an actor (default: `me`). Whoever acts as it reads the new thing, and
    /// until first shared it costs less than a thing of its own
    #[arg(long, value_name = "A", allow_hyphen_values = true)]
    pub admin: Option<String>,
    /// The thing whose holds.0 holds it by a strong (default: `home`; the node root for --admin node). It is written as
    /// the same actor
    #[arg(long = "in", value_name = "H")]
    pub in_: Option<String>,
    /// Bind $NAME to the new tid (write scripts)
    #[arg(long = "as", value_name = "NAME")]
    pub as_: Option<String>,
    /// The thing ends then, whole
    #[command(flatten)]
    pub e: ExpiryFlags,
    /// AK VALUE pairs
    #[arg(value_name = "AK VALUE", allow_hyphen_values = true)]
    pub pairs: Vec<String>,
}

#[derive(Args, Debug, Clone)]
pub struct SetArgs {
    pub t: String,
    pub ak: String,
    /// [PATH] VALUE ([PATH] with --stream)
    #[arg(num_args = 0..=2, required_unless_present = "stream", value_name = "[PATH] VALUE", allow_hyphen_values = true)]
    pub rest: Vec<String>,
    /// Read stdin into a blob/string position without materializing
    #[arg(long)]
    pub stream: bool,
    #[command(flatten)]
    pub w: WriteFlags,
}

#[derive(Args, Debug, Clone)]
pub struct FireArgs {
    pub t: String,
    pub ak: String,
    #[arg(allow_hyphen_values = true)]
    pub value: String,
    /// Replace one's own fire C with VALUE (C as `fired` prints it)
    #[arg(long, value_name = "C")]
    pub replaces: Option<String>,
    #[command(flatten)]
    pub w: WriteFlags,
}

#[derive(Args, Debug, Clone)]
pub struct RmArgs {
    pub t: String,
    pub ak: String,
    pub path: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct OpArgs {
    pub t: String,
    pub ak: String,
    /// Path ('' for the whole aspect)
    pub path: String,
    pub op: String,
    #[arg(allow_hyphen_values = true)]
    pub args: Vec<String>,
    #[command(flatten)]
    pub w: WriteFlags,
}

#[derive(Subcommand, Debug)]
pub enum ForkCmd {
    /// List what was done in each: `FORK COMMIT THING|- AUTHOR ACTOR|keys [stands]` (whom it revoked on THING, or that it replaced AUTHOR's keys), then how many were left out
    Ls,
    /// Make one count: its commit, and whom it revoked or `keys`, as listed. The one of yourself, against one this node made: you are out, at every node
    Choose {
        commit: String,
        #[arg(allow_hyphen_values = true)]
        took: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum PairCmd {
    /// Print an offer and wait for a new node to join
    Offer,
    /// Join as a new node (fresh store)
    Join { offer: String },
}

#[derive(Subcommand, Debug)]
pub enum NodeCmd {
    /// List them: `NODE ROLE`
    Ls,
    /// Revoke a node from this account, listing the links it can still use (no node of it: exit 3, what an earlier revoke left undone
    /// finished all the same)
    Revoke {
        // its own id: `node` is the global `--node`'s, whose value this would become
        #[arg(id = "revoked_node", value_name = "NODE", allow_hyphen_values = true)]
        node: String,
        #[command(flatten)]
        d: SetRoleFlags,
        /// Also end the account's links: the node keeps their seeds. Without it they are listed
        #[arg(long)]
        end_links: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ClientsCmd {
    /// Registers a client: prints `ACTOR SECRET`, the secret (64 hex digits) only here. Grant
    /// the actor what it may reach
    Add {
        /// The thing it is kept on (default: `home`): this node acts for the client while it has
        /// admin on that
        #[arg(long, value_name = "T")]
        kept_on: Option<String>,
        /// When it ends
        #[arg(long, value_name = "TS")]
        until: Option<String>,
    },
    /// List them: `ACTOR UNTIL|-`
    Ls,
    /// Remove one: closes its connections, removes its grants and its
    /// entry (none: exit 3)
    Rm {
        #[arg(allow_hyphen_values = true)]
        actor: String,
    },
    /// A new secret for one (printed only here); the old one and its connections end
    Rotate {
        #[arg(allow_hyphen_values = true)]
        actor: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum LinkCmd {
    /// Make a link giving ROLE (read, write or admin) on T, and sync T if it does not yet; prints
    /// the link. It waits for no other node: the link names this node, and works while it runs
    /// (`sync` waits until T's other nodes hold it too)
    Make {
        t: String,
        role: String,
        #[arg(long, value_name = "TS")]
        until: Option<String>,
        #[arg(long)]
        single_use: bool,
    },
    /// A locator of T, which the public reads (`grant T public read`); prints it, waiting for no
    /// other node as `make`
    Locator { t: String },
    /// Join what LINK names; prints the thing
    Redeem {
        link: String,
        /// The thing whose holds.0 holds it, joined as whom this node writes that (default: `home`). On a server that
        /// keeps things for others: `root`, as they then find it by the address `serve` prints, and know it by no account
        #[arg(long = "in", value_name = "H")]
        in_: Option<String>,
    },
    /// The account's working links (of thing T)
    Ls { t: Option<String> },
    /// End link ID (a join no writer received yet is undone)
    End {
        #[arg(allow_hyphen_values = true)]
        id: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum ContactCmd {
    /// A single-use link making its redeemer a contact (read on this account's profile): prints
    /// it, waiting for no other node as `link make`. Hand it over as a secret
    Link {
        #[arg(long, value_name = "TIME")]
        until: Option<String>,
    },
    /// Redeems a contact link: prints its actor, which can then be granted roles (and which can
    /// grant this one)
    Add { link: String },
    /// Removes a contact: leaves what its link joined and lets its profile go (none: exit 3)
    Rm {
        #[arg(allow_hyphen_values = true)]
        actor: String,
    },
    /// This account's profile, a thing, or that of the contact ACTOR
    Profile {
        #[arg(allow_hyphen_values = true)]
        actor: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum InspectCmd {
    Thing { t: String },
    Commit { id: String },
}

#[derive(Subcommand, Debug)]
pub enum SchemaCmd {
    /// Register a schema file with this store
    Add { file: PathBuf },
    Rm { file: PathBuf },
    Ls,
    /// Parse and validate a schema file
    Check { file: PathBuf },
    /// Generate Rust into DIR
    Gen {
        file: PathBuf,
        #[arg(short, value_name = "DIR")]
        o: PathBuf,
    },
}

/// One line of a `write` script.
#[derive(Parser, Debug)]
#[command(name = "write-line", no_binary_name = true, disable_help_flag = true)]
pub struct ScriptLine {
    #[command(subcommand)]
    pub cmd: ScriptCmd,
}

#[derive(Subcommand, Debug)]
pub enum ScriptCmd {
    Create(CreateArgs),
    Set(SetArgs),
    Fire(FireArgs),
    Rm(RmArgs),
    Op(OpArgs),
}
