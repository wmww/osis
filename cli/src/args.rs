//! The command tree (notes/cli.md). Help text stays terse.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// Entries a command asks for at a time. Minor: the next page follows; 0 reads nothing, past what
/// the API's page holds it holds that.
pub const PAGE: usize = 256;

#[derive(Parser, Debug)]
#[command(name = "osis", version, about = "osis from the command line: read, write, watch, share and sync things", disable_help_subcommand = true)]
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
    /// Only errors
    #[arg(short, long, global = true)]
    pub quiet: bool,
    /// Diagnostics on stderr while a command that syncs runs (as `diag --follow`)
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,
    /// Do not announce this node on the local network or look for others there
    #[arg(long = "no-lan", global = true)]
    pub no_lan: bool,
    /// A node to dial while this command runs, `URL#KEY` (repeatable): a dial candidate only,
    /// never stored; what syncs is what both nodes hold
    #[arg(long, global = true, value_name = "ADDR")]
    pub dial: Vec<String>,
    /// Materialization bound in bytes
    #[arg(long, global = true, value_name = "BYTES")]
    pub limit: Option<usize>,
    /// Run the command at this node as a thin client (URL#KEY; needs --client-secret, no store)
    #[arg(long, global = true, value_name = "ADDR", requires = "client_secret")]
    pub node: Option<String>,
    /// The file holding the thin client's secret (64 hex digits, as `clients add` printed it)
    #[arg(long = "client-secret", global = true, value_name = "FILE", requires = "node")]
    pub client_secret: Option<PathBuf>,
    /// Beside this store, connect to this node as its client (URL#KEY; needs --connect-secret):
    /// for the sync units whose `source` it is
    #[arg(long, global = true, value_name = "ADDR", requires = "connect_secret", conflicts_with = "node")]
    pub connect: Option<String>,
    /// The file holding that client's secret (64 hex digits)
    #[arg(long = "connect-secret", global = true, value_name = "FILE", requires = "connect")]
    pub connect_secret: Option<PathBuf>,
}

/// When the commit expires (the write flags).
#[derive(Args, Debug, Clone, Default)]
pub struct ExpiryFlags {
    /// The commit expires after DUR
    #[arg(long, value_name = "DUR")]
    pub expires_in: Option<String>,
    /// The commit expires at TS (RFC 3339 or ms)
    #[arg(long, value_name = "TS", conflicts_with = "expires_in")]
    pub expires_at: Option<String>,
}

/// Write flags of `set`, `overwrite`, `fire`, `op`.
#[derive(Args, Debug, Clone, Default)]
pub struct WriteFlags {
    #[command(flatten)]
    pub e: ExpiryFlags,
    /// Who may purge it besides admins: admin|author_or_admin|writer, over the key's default (what history keeps is the thing's retention^.0 setting)
    #[arg(long, value_name = "BY")]
    pub purge_by: Option<String>,
}

/// Where commits are listed, and undo's scope.
#[derive(Args, Debug, Clone, Default)]
pub struct Scope {
    /// Every aspect of a thing
    #[arg(long, value_name = "T")]
    pub thing: Option<String>,
    /// These aspects (repeatable)
    #[arg(long, num_args = 2, value_names = ["T", "AK"], action = clap::ArgAction::Append)]
    pub aspect: Vec<String>,
}

/// A page of commits and its filters, or `--follow`.
#[derive(Args, Debug, Clone, Default)]
pub struct ListArgs {
    /// Oldest first
    #[arg(long, conflicts_with_all = ["before", "after"])]
    pub oldest: bool,
    /// Older than this place (`pos` of a line printed)
    #[arg(long, value_name = "POS", conflicts_with = "after")]
    pub before: Option<String>,
    /// Newer than this place, oldest first
    #[arg(long, value_name = "POS")]
    pub after: Option<String>,
    #[arg(long = "max", value_name = "N", default_value_t = PAGE)]
    pub max: usize,
    /// By this author (repeatable)
    #[arg(long, value_name = "A")]
    pub author: Vec<String>,
    /// content, revert, role or snapshot (repeatable)
    #[arg(long, value_name = "KIND")]
    pub kind: Vec<String>,
    /// Reverts of commit C
    #[arg(long, value_name = "C")]
    pub reverts: Option<String>,
    /// The commit C reverts
    #[arg(long, value_name = "C")]
    pub reverted_by: Option<String>,
    /// Only commits in effect (true) or reverted (false)
    #[arg(long, value_name = "BOOL")]
    pub in_effect: Option<bool>,
    /// Print each commit that reads otherwise from now on, until Ctrl-C
    #[arg(long, conflicts_with_all = ["oldest", "before", "after"])]
    pub follow: bool,
    /// With --follow: stop after N commits
    #[arg(long, requires = "follow")]
    pub count: Option<usize>,
}

/// How a role is taken away.
#[derive(Args, Debug, Clone, Default)]
pub struct SetRoleFlags {
    /// On a removal: the removed holder's nodes retain a read-only copy (true) or erase it (false); default: the thing's (`retention^.0`, field retain)
    #[arg(long = "retain-copy", value_name = "BOOL")]
    pub retain_copy: Option<bool>,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Create a store: a new node and account
    Init,
    /// This store's account and node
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
    /// Thin clients of this node, each with a thing of its own
    #[command(subcommand)]
    Clients(ClientsCmd),
    /// Keep the store open: sync, print diagnostics
    Serve {
        /// Listen at this transport URL under the node's key (repeatable): other nodes sync, and
        /// clients connect, there. A line `URL#KEY` per address prints first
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
    /// Write VALUE whole, always, in place of what is there: overwrite T AK [PATH] VALUE
    Overwrite(SetArgs),
    /// Fire a signal (a `~` key) with VALUE: fire T AK VALUE
    Fire(FireArgs),
    /// Let anyone fire external signal AK (an `@` key) on T, not only T's writers: gives AK an
    /// entry in T's retention^.0 (an admin), each fire kept --keep DUR after it is fired (a fire is
    /// history: one kept for no time could not be written, only sealed by a node that cannot read T)
    Enable {
        t: String,
        ak: String,
        #[arg(long, value_name = "DUR")]
        keep: String,
    },
    /// Let only T's writers fire external signal AK: drops its entry from T's retention^.0 (an
    /// admin). Others' fires not yet taken go
    Disable { t: String, ak: String },
    /// Remove an aspect or a map entry, set element or list element
    Rm(RmArgs),
    /// A path op: splice A..B [V..] (a text position: splice A..B S), move A..B TO, undelete A..B,
    /// add V, contribute N
    Op(OpArgs),
    /// Write only what changed from --base to the value on stdin ($EDITOR on a terminal)
    Edit {
        t: String,
        ak: String,
        path: Option<String>,
        /// What the script showed (required off a terminal)
        #[arg(long, value_name = "VALUE")]
        base: Option<String>,
    },
    /// Run a script from stdin as one commit (lines: create, set, overwrite, rm, op)
    Write,
    /// Every aspect of a thing and its role
    Show {
        t: String,
        /// Truncate values to N chars (0: no limit)
        #[arg(long, default_value_t = 100)]
        width: usize,
    },
    /// Aspect keys of a thing
    Aspects { t: String },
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
    /// Commits listed at an address (a value aspect `T AK`, or a scope), newest first, each with
    /// its parts: one line per commit
    Writes {
        /// The thing of one value aspect (with AK)
        t: Option<String>,
        ak: Option<String>,
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        list: ListArgs,
        /// Only the commit `undo` or `redo` in scope would revert now (needs a scope)
        #[arg(long, value_name = "undo|redo", conflicts_with = "follow")]
        next: Option<String>,
    },
    /// Fires of the signal AK of T, newest first, each with its parts: one line per commit. A fire
    /// its author replaced shows its newest text, with `edited=POS`
    Fired {
        t: String,
        ak: String,
        #[command(flatten)]
        list: ListArgs,
        /// The versions of fire C instead, each as written: C first, then its replacements
        #[arg(long, value_name = "C", conflicts_with = "follow")]
        versions_of: Option<String>,
    },
    /// Purge an aspect's history, one commit's write or an author's writes, each where this node
    /// may; with no AK, destroy T for everyone (an admin; not undoable)
    Purge {
        t: String,
        ak: Option<String>,
        /// Only this commit's write
        #[arg(long, value_name = "C", conflicts_with = "author")]
        commit: Option<String>,
        /// Only this author's writes stamped before now, also those arriving later
        #[arg(long, value_name = "A")]
        author: Option<String>,
    },
    /// Undo this author's newest commit in scope
    Undo {
        #[command(flatten)]
        scope: Scope,
    },
    /// Redo this author's newest undo in scope
    Redo {
        #[command(flatten)]
        scope: Scope,
    },
    /// Revert any commit by its id
    Revert { id: String },
    /// The roles granted on T, by holder (--watch: one line per change)
    Grants {
        t: String,
        #[arg(long)]
        watch: bool,
        /// With --watch: stop after N changes (the first line, the grants now, not counted)
        #[arg(long)]
        count: Option<usize>,
    },
    /// This node's role on T
    Role { t: String },
    /// Everyone holding a role on T, directly or through another thing: holder, kind, role, when it
    /// ends, and the things in between, one line per grant that makes it a holder
    Holders { t: String },
    /// This node's clock
    Now,
    /// Grant HOLDER ROLE (read, write, admin) on T, or change the grant's --until and --may-grant (no
    /// ROLE: as it is). Never lowers. Waits until T's other holders hold the grant (exit 6 past --timeout: done here, it goes on as this node syncs)
    Grant {
        t: String,
        holder: String,
        role: Option<String>,
        #[arg(long, value_name = "TS")]
        until: Option<String>,
        /// HOLDER may add new holders, up to its own role
        #[arg(long = "may-grant")]
        may_grant: bool,
        /// What HOLDER reads of what was written before its first grant: from-now (the values as
        /// they stand then and what is written after, no earlier version or message), all, or as
        /// it reads now (unset; a new holder: all)
        #[arg(long, value_name = "WHAT")]
        reads: Option<String>,
        /// Allow an --until on T's last admin: T may then be left with no admin, for good
        #[arg(long = "leave-adminless")]
        leave_adminless: bool,
    },
    /// Make HOLDER's role on T this one: read, write, admin, or none to remove. A role waits as
    /// `grant` does; a removal waits for nothing
    SetRole {
        t: String,
        holder: String,
        role: String,
        #[command(flatten)]
        d: SetRoleFlags,
        /// Allow leaving T with no admin, for good: nobody can change its grants again
        #[arg(long = "leave-adminless")]
        leave_adminless: bool,
    },
    /// Remove this account's own grant on T, or with --holder that of a thing this node is an
    /// admin of (no catching up)
    Leave {
        t: String,
        #[arg(long, value_name = "HOLDER")]
        holder: Option<String>,
        /// Allow leaving T with no admin, for good: nobody can change its grants again
        #[arg(long = "leave-adminless")]
        leave_adminless: bool,
    },
    /// List this node's read-only copies of what it was removed from, or erase THING's
    Retained {
        #[arg(long, value_name = "THING")]
        drop: Option<String>,
    },
    /// Share links
    #[command(subcommand)]
    Link(LinkCmd),
    /// Contact cards: a locator of an account's profile, which gives its keys
    #[command(subcommand)]
    Contact(ContactCmd),
    /// Cards: a thing's keys put on another thing, so whoever reads that one can grant it roles;
    /// and a thing's inbox, where those grants go
    #[command(subcommand)]
    Card(CardCmd),
    /// Group chat
    #[command(subcommand)]
    Chat(ChatCmd),
    /// Admin disputes: fights this node settles for itself
    #[command(subcommand)]
    Disputes(DisputeCmd),
    /// Sync connections up, then how each sync unit's sync stands
    Status {
        #[arg(long)]
        watch: bool,
    },
    /// Sync now and wait until everything (or T) is caught up with every connected node; a sync ID another node may hold waits for it to be connected (until --timeout)
    #[command(visible_alias = "wait")]
    Sync {
        #[arg(long, value_name = "T")]
        thing: Option<String>,
    },
    /// Where sync unit T's calls go: shows it, or moves it to TO: `local`, or ADDR (URL#KEY) of
    /// the node connected by --connect; held in the store. Local: this store syncs it, and it is
    /// caught up before calls come back here
    Source { t: String, to: Option<String> },
    /// Engine internals (format not stable)
    #[command(subcommand)]
    Inspect(InspectCmd),
    /// Diagnostics
    Diag {
        #[arg(long)]
        follow: bool,
    },
    /// Schemas registered with this store
    #[command(subcommand)]
    Schema(SchemaCmd),
}

#[derive(Args, Debug, Clone)]
pub struct CreateArgs {
    /// Mint admin (default: `me`, the account). Its readers read the new thing, and until first
    /// shared directly it costs less than a thing of its own
    #[arg(long, value_name = "A")]
    pub admin: Option<String>,
    /// The thing whose holds.0 holds it by a strong (default: the --admin thing)
    #[arg(long = "in", value_name = "H")]
    pub in_: Option<String>,
    /// Bind $NAME to the new tid (write scripts)
    #[arg(long = "as", value_name = "NAME")]
    pub as_: Option<String>,
    /// The thing ends then, whole, and its commit with it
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
    /// Replace this actor's fire C with VALUE (C as `fired` prints it)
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
pub enum DisputeCmd {
    /// List them: `ID TARGET AUTHOR HOLDER SIDE [chosen]`, then how many removals were not examined
    Ls,
    /// Take a side of a removal: `author` (it counts) or `holder` (it does not)
    Choose { id: String, side: String },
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
    /// Remove a node from this account, listing the links it can still use
    Rm {
        // its own id: `node` is the global `--node`'s, whose value this would become
        #[arg(id = "removed_node", value_name = "NODE")]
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
    /// Registers a client: prints `THING SECRET`, the secret (64 hex digits) only here. Grant
    /// the thing what it may reach
    Add {
        /// The thing's admin (default: `me`, the account): the client acts for it, through this
        /// node, while this node administers it
        #[arg(long, value_name = "A")]
        admin: Option<String>,
        /// When it ends (as `grant --until`)
        #[arg(long)]
        until: Option<String>,
    },
    /// List them: `THING UNTIL|-`
    Ls,
    /// Remove one: closes its connections, removes its grants and its
    /// entry (none: exit 3)
    Rm { thing: String },
    /// A new secret for one (printed only here); the old one and its connections end
    Rotate { thing: String },
}

#[derive(Subcommand, Debug)]
pub enum LinkCmd {
    /// Make a link giving ROLE (read, write or admin) on T, and sync T if it does not yet; prints
    /// the link. It waits for no other node: the link names this node, and works while it runs
    /// (`sync` waits until T's other holders hold it too)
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
    Redeem { link: String },
    /// The account's working links (of thing T)
    Ls { t: Option<String> },
    /// End link ID (a join no writer received yet is undone)
    End { id: String },
}

#[derive(Subcommand, Debug)]
pub enum ChatCmd {
    /// A new chat, this account its admin: prints its tid
    Create {
        /// Its name (default: none)
        #[arg(long)]
        name: Option<String>,
        /// Who deletes besides admins: author_or_admin, admin (admins only), writer (anyone in it);
        /// default: a chat's (osis-chat `Options`)
        #[arg(long, value_name = "BY")]
        purge_by: Option<String>,
        /// What an edit does to the old text: purge, keep, off; default: a chat's
        #[arg(long)]
        edit: Option<String>,
        /// Messages disappear after DUR
        #[arg(long, value_name = "DUR")]
        disappear: Option<String>,
        /// A kicked participant erases what it holds, unless the kick says otherwise
        #[arg(long)]
        no_retain_copy: bool,
    },
    /// Adds an account (a tid from `contact import`); waits as `grant` does
    Add {
        chat: String,
        account: String,
        #[arg(long, default_value = "write")]
        role: String,
    },
    /// A link to join by: prints it, as `link make`
    Link {
        chat: String,
        #[arg(long, default_value = "write")]
        role: String,
        #[arg(long)]
        single_use: bool,
    },
    /// Joins by link: prints the chat's tid
    Join { link: String },
    /// Lets ACCOUNT's nodes carry the chat without reading it: sync on it and on the K of each of
    /// its links that works (joiners redeem a link where K syncs). Prints what it granted. A link made later needs `relay` again. Waits as `grant` does
    Relay { chat: String, account: String },
    /// Removes a participant
    Kick {
        chat: String,
        account: String,
        /// They erase what they hold, whatever the chat's default
        #[arg(long)]
        erase: bool,
        /// They retain a read-only copy, whatever the chat's default
        #[arg(long, conflicts_with = "erase")]
        retain_copy: bool,
        /// Also erase everything they sent
        #[arg(long)]
        purge: bool,
    },
    /// Sends a message (TEXT, `@FILE`, or `-` for stdin): prints its id
    Post {
        chat: String,
        text: String,
        /// A first line before the text
        #[arg(long)]
        subject: Option<String>,
        /// The name to show
        #[arg(long = "from", env = "OSIS_CHAT_NAME")]
        from: Option<String>,
        /// The message it answers
        #[arg(long, value_name = "ID")]
        reply_to: Option<String>,
    },
    /// Messages, oldest first; the newest MAX, or those after a cursor
    Read {
        chat: String,
        #[arg(long, default_value_t = 50)]
        max: usize,
        /// Only older than this message
        #[arg(long, value_name = "ID", conflicts_with = "after")]
        before: Option<String>,
        /// Only what arrived here after this cursor (printed last, as `cursor CURSOR`; empty for
        /// a `null` one: everything)
        #[arg(long, value_name = "CURSOR")]
        after: Option<String>,
    },
    /// Changes as they come: first what lies after `--after`, then new ones
    Watch {
        chat: String,
        /// Stop after N
        #[arg(long)]
        count: Option<usize>,
        /// As `read --after`
        #[arg(long, value_name = "CURSOR")]
        after: Option<String>,
    },
    /// Replaces one's own message (its id stays)
    Edit { chat: String, id: String, text: String },
    /// Sends one's own undelivered message again
    Resend { chat: String, id: String },
    /// Deletes a message for everyone
    Delete { chat: String, id: String },
    Leave { chat: String },
    /// Who takes part in what role (a link joiner: via its link), the links that work, and the chat's settings
    Participants { chat: String },
    /// The disappearing timer: DUR, or `off`
    Disappear { chat: String, after: String },
}

#[derive(Subcommand, Debug)]
pub enum ContactCmd {
    /// This account's contact card (a locator of its profile): prints it, waiting for no other
    /// node as `link make`
    Show,
    /// Imports a contact card: prints its account, which can then be granted roles
    Import { card: String },
    /// This account's profile thing, or the profile a contact import brought for ACCOUNT
    Profile { account: Option<String> },
}

#[derive(Subcommand, Debug)]
pub enum CardCmd {
    /// Puts OF's card on ON; needs write on ON through OF
    Put { on: String, of: String },
    /// Removes this node's entry in OF's card on ON (the card goes with its last entry); needs
    /// write on ON through OF
    Rm { on: String, of: String },
    /// Makes INBOX (a thing other than OF, taking its inbox signals) where grants to OF from
    /// outside go, on every card of OF; needs admin on OF
    Inbox { of: String, inbox: String },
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
    Overwrite(SetArgs),
    Fire(FireArgs),
    Rm(RmArgs),
    Op(OpArgs),
}
